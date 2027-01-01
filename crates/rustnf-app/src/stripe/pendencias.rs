// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As vendas pagas no Stripe que nao viraram nota sozinhas: ficam para a pessoa emitir pela tela.
//!
//! Uma por sessao, em `<pasta de notas>/stripe/pendencias/<chave>.json`, gravada de forma atomica: o mesmo pagamento
//! avisado de novo troca a pendencia, nunca duplica. A pendencia leva a chave (`stripe-<id da sessao>`, para achar a
//! venda no painel do Stripe), o instante, o valor pago e os motivos, que nunca trazem o documento inteiro. Resolvida
//! (a nota saiu num aviso seguinte), sai da pasta; a pessoa que resolveu por fora (emitiu a nota pela tela, ou a venda
//! nao pede nota) a tira com [`resolver`], que deixa no registro quem foi.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use chrono::Utc;

use super::nfse::PREFIXO_CHAVE;
use crate::agente::Quem;
use crate::aguardando::{Armazem, Estado};
use crate::atomico;
use crate::erro::Erro;
use crate::trilha::{Desfecho, Trilha};

/// A pasta das pendencias dentro da pasta de notas.
pub const PASTA: [&str; 2] = ["stripe", "pendencias"];

/// Uma venda paga que ficou para a pessoa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pendencia {
    /// `stripe-<id da sessao>`.
    pub chave: String,
    /// Quando o aviso chegou, UTC, RFC 3339.
    pub quando: String,
    /// O valor pago em reais (`"150.00"`), quando a sessao diz.
    pub valor: Option<String>,
    /// Por que a nota nao saiu sozinha.
    pub motivos: Vec<String>,
}

/// A pasta das vendas que a pessoa resolveu por fora: o aviso repetido do Stripe as le.
const RESOLVIDAS: [&str; 2] = ["stripe", "resolvidas"];

/// As vendas que viraram pedido aguardando: se ele vence, a venda paga volta para a lista.
const ESPERANDO: [&str; 2] = ["stripe", "esperando"];

/// A venda que espera a confirmacao de uma pessoa.
#[derive(Debug, Serialize, Deserialize)]
struct Esperando {
    chave: String,
    pedido: String,
    valor: Option<String>,
}

/// A venda `chave` virou o pedido aguardando `pedido`: fica anotada ate' ele ter desfecho.
///
/// # Errors
///
/// A chave fora da forma `stripe-<id>`, ou o erro de gravar.
pub fn esperar(pasta: &Path, chave: &str, pedido: &str, valor: Option<String>) -> io::Result<()> {
    let destino = pasta
        .join(ESPERANDO[0])
        .join(ESPERANDO[1])
        .join(nome_do_arquivo(chave)?);
    let e = Esperando {
        chave: chave.to_string(),
        pedido: pedido.to_string(),
        valor,
    };
    atomico::gravar(&destino, &serde_json::to_vec(&e).map_err(io::Error::other)?)
}

/// O pedido que venceu, foi limpo ou falhou sem nota devolve a venda para a lista: o Stripe ja' recebeu o "ok" e nao avisa de novo.
fn devolver_as_vencidas(pasta: &Path) -> io::Result<()> {
    let dir = pasta.join(ESPERANDO[0]).join(ESPERANDO[1]);
    let Some(entradas) = crate::disco::se_ha(&dir, |d| crate::disco::read_dir(d))? else {
        return Ok(());
    };
    let armazem = Armazem::abrir(pasta);
    for entrada in entradas {
        let caminho = entrada?.path();
        let Some(bytes) = crate::disco::bytes_se_ha(&caminho)? else {
            continue;
        };
        let Ok(e) = serde_json::from_slice::<Esperando>(&bytes) else {
            continue; // CALADO-OK: arquivo que nao e' desta lista; o pedido dele continua na aba Pedidos
        };
        let motivo = match armazem.estado_agora(&e.pedido, Utc::now()) {
            Ok(estado) => match estado {
                Estado::Aguardando | Estado::Executando => continue,
                Estado::Confirmado | Estado::Recusado => None,
                Estado::Expirado => Some("o pedido venceu sem ninguem confirmar"),
                Estado::Falhou => {
                    Some("o pedido foi confirmado e falhou: confira em Pedidos o que houve")
                }
            },
            Err(Erro::NaoEncontrada(_)) => Some("o pedido desta venda nao esta mais na pasta"),
            // ilegivel ou pasta em uso: na proxima leitura
            Err(_) => continue,
        };
        // a que a pessoa ja' resolveu nao volta
        let volta = match motivo {
            Some(m) if !resolvida(pasta, &e.chave)? => Some(m),
            _ => None,
        };
        if let Some(motivo) = volta {
            let destino = arquivo(pasta, &e.chave)?;
            let p = Pendencia {
                chave: e.chave,
                quando: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                valor: e.valor,
                motivos: vec![motivo.into()],
            };
            // outra leitura pode estar gravando a mesma, e o Windows recusa uma das duas: vale a que estiver la'
            if let Err(erro) = gravar(pasta, &p) {
                if !crate::disco::ha(&destino)? {
                    return Err(erro);
                }
            }
        }
        apagar_se_ha(&caminho)?;
    }
    Ok(())
}

/// Apaga o arquivo e diz se havia. Outra leitura pode te-lo apagado antes; a pasta que sumiu tambem responde "nao existe", e essa e' erro.
fn apagar_se_ha(caminho: &Path) -> io::Result<bool> {
    match crate::disco::remove_file(caminho) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound && !crate::disco::ha(caminho)? => Ok(false),
        Err(e) => Err(e),
    }
}

/// A nota da venda `chave` saiu por outro caminho: o pedido que a esperava, quando vencer, nao a devolve para a lista.
///
/// # Errors
///
/// A chave fora da forma `stripe-<id>`, ou o erro de apagar.
pub fn esquecer_espera(pasta: &Path, chave: &str) -> io::Result<()> {
    let alvo = (pasta.join(ESPERANDO[0]).join(ESPERANDO[1])).join(nome_do_arquivo(chave)?);
    apagar_se_ha(&alvo).map(|_| ())
}

fn pasta_das(pasta: &Path) -> PathBuf {
    PASTA
        .iter()
        .fold(pasta.to_path_buf(), |p, parte| p.join(parte))
}

/// O arquivo da pendencia, so' para chave na forma `stripe-<id>` (letras, digitos e `_`): nunca vira outro caminho.
fn arquivo(pasta: &Path, chave: &str) -> io::Result<PathBuf> {
    nome_do_arquivo(chave).map(|n| pasta_das(pasta).join(n))
}

fn marca_de_resolvida(pasta: &Path, chave: &str) -> io::Result<PathBuf> {
    nome_do_arquivo(chave).map(|n| pasta.join(RESOLVIDAS[0]).join(RESOLVIDAS[1]).join(n))
}

/// A pessoa ja' resolveu esta venda por fora ([`resolver`])? O Stripe repete o aviso por dias, e sem esta marca a venda emitida a'
/// mao saia de novo.
///
/// # Errors
///
/// A chave fora da forma `stripe-<id>`, ou a pasta que nao responde (nunca "nao" por falta de resposta).
pub fn resolvida(pasta: &Path, chave: &str) -> io::Result<bool> {
    crate::disco::ha(&marca_de_resolvida(pasta, chave)?)
}

fn nome_do_arquivo(chave: &str) -> io::Result<String> {
    let forma = chave.strip_prefix(PREFIXO_CHAVE).is_some_and(|id| {
        !id.is_empty()
            && id.len() <= 200
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    });
    if forma {
        Ok(format!("{chave}.json"))
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "chave de pendencia fora da forma stripe-<id>",
        ))
    }
}

/// Grava (ou troca) a pendencia da sessao.
///
/// # Errors
///
/// A chave fora da forma `stripe-<id>`, ou o erro de gravar.
pub fn gravar(pasta: &Path, p: &Pendencia) -> io::Result<()> {
    let destino = arquivo(pasta, &p.chave)?;
    let bytes = serde_json::to_vec_pretty(p).map_err(io::Error::other)?;
    atomico::gravar(&destino, &bytes)
}

/// Tira a pendencia da sessao (a nota saiu). Devolve se havia.
///
/// # Errors
///
/// A chave fora da forma `stripe-<id>`, ou o erro de apagar.
pub fn apagar(pasta: &Path, chave: &str) -> io::Result<bool> {
    apagar_se_ha(&arquivo(pasta, chave)?)
}

/// As pendencias, da mais antiga para a mais nova.
///
/// # Errors
///
/// O erro de ler a pasta. O arquivo que nao se le como pendencia nao esconde as outras nem some: entra na lista com o nome dele
/// e o motivo.
pub fn listar(pasta: &Path) -> io::Result<Vec<Pendencia>> {
    devolver_as_vencidas(pasta)?;
    let dir = pasta_das(pasta);
    let Some(entradas) = crate::disco::se_ha(&dir, |d| crate::disco::read_dir(d))? else {
        return Ok(Vec::new());
    };
    let mut lista = Vec::new();
    for entrada in entradas {
        let caminho = entrada?.path();
        if caminho.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let bytes = std::fs::read(&caminho)?;
        lista.push(serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            // CALADO-OK: arquivo com .json no nome sempre tem nome
            let nome = caminho.file_stem().unwrap_or_default();
            Pendencia {
                chave: nome.to_string_lossy().into_owned(),
                quando: String::new(),
                valor: None,
                motivos: vec![
                    "o arquivo desta pendencia esta estragado: procure a venda no painel do Stripe por este codigo".into(),
                ],
            }
        }));
    }
    lista.sort_by(|a, b| a.quando.cmp(&b.quando).then_with(|| a.chave.cmp(&b.chave)));
    Ok(lista)
}

/// A pessoa resolveu a venda por fora: tira a pendencia da pasta, com a linha no registro (quem, qual venda) ANTES de
/// apagar, como toda decisao. Devolve se havia; a que nao existe nao muda nada nem vai ao registro.
///
/// # Errors
///
/// [`Erro::Entrada`] com a chave fora da forma `stripe-<id>`; [`Erro::Interno`] se o registro ou a pasta nao
/// responderem (sem a linha no registro, a pendencia fica).
pub fn resolver(pasta: &Path, chave: &str, quem: &Quem) -> Result<bool, Erro> {
    let destino = arquivo(pasta, chave).map_err(|_| {
        Erro::Entrada(
            "a pendencia se identifica pela chave stripe-<id da sessao do Checkout>, como a lista mostra".into(),
        )
    })?;
    if !crate::disco::ha(&destino).map_err(|_| Erro::Interno)? {
        return Ok(false);
    }
    let trilha = Trilha::abrir(pasta);
    let linha = quem.linha("resolver_pendencia_stripe").com_alvo(chave);
    trilha.registrar(&linha)?;
    // a marca antes de apagar: se o programa cair no meio, a venda nao sai de novo
    let marca = marca_de_resolvida(pasta, chave).map_err(|_| Erro::Interno)?;
    let quando = serde_json::json!({"quando": Utc::now().to_rfc3339()}).to_string();
    // outro "Ja resolvi" pode estar gravando a mesma marca, e o Windows recusa um dos dois: vale a que estiver la'
    if atomico::gravar(&marca, quando.as_bytes()).is_err()
        && !crate::disco::ha(&marca).map_err(|_| Erro::Interno)?
    {
        return Err(Erro::Interno);
    }
    // dois "Ja resolvi" ao mesmo tempo passam os dois pela conferencia acima e registram o pedido (os dois pediram);
    // so' quem apagou fica com o desfecho "ok", o outro com o de recusado: a venda resolvida uma vez so' no registro
    let apagou = apagar(pasta, chave).map_err(|_| Erro::Interno)?;
    let desfecho = if apagou {
        linha.desfecho(Utc::now(), Desfecho::Ok, None)
    } else {
        linha.desfecho(Utc::now(), Desfecho::Recusado, Some("ja_resolvida"))
    };
    // CALADO-OK: o desfecho que nao grava nao desfaz nada; a linha do pedido ja esta no registro
    let _ = trilha.registrar(&desfecho);
    Ok(apagou)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::disco::falha::{desligar, ligar, Defeito};
    use crate::testes_comuns::PastaTemporaria;

    /// O Stripe recebeu o "ok" quando o pedido foi criado e nao avisa de novo; o pedido que vence sem
    /// ninguem confirmar levava a venda paga embora.
    #[test]
    fn o_pedido_que_vence_devolve_a_venda_paga_para_a_lista() {
        let p = PastaTemporaria::nova("stripe-venceu");
        let pedido = |horas: u32| {
            Armazem::abrir(p.caminho())
                .criar(
                    crate::aguardando::Novo {
                        acao: "emitir_nfse".into(),
                        argumentos: serde_json::json!({}),
                        ambiente: "restrita".into(),
                        emissor: serde_json::Value::Null,
                        previa: serde_json::json!({}),
                        pediu: crate::aguardando::Origem {
                            face: "http".into(),
                            perfil: "preparar".into(),
                            solicitante: "stripe".into(),
                        },
                    },
                    horas,
                    Utc::now(),
                )
                .unwrap()
                .id
        };
        let (vivo, vencido) = (pedido(24), pedido(0));
        esperar(p.caminho(), "stripe-cs_test_viva", &vivo, None).unwrap();
        esperar(
            p.caminho(),
            "stripe-cs_test_vencida",
            &vencido,
            Some("150.00".into()),
        )
        .unwrap();
        for _ in 0..2 {
            let lista = listar(p.caminho()).unwrap();
            assert_eq!(lista.len(), 1, "{lista:?}");
            assert_eq!(lista[0].chave, "stripe-cs_test_vencida");
            assert_eq!(lista[0].valor.as_deref(), Some("150.00"));
            assert!(lista[0].motivos[0].contains("venceu"));
        }
        // quem grava o vencimento e o leva ao registro e' a lista dos pedidos
        let (_, vencidos) = Armazem::abrir(p.caminho()).listar(Utc::now()).unwrap();
        assert_eq!(vencidos.len(), 1);
    }

    /// Limpar os pedidos antigos nao faz a venda ja' confirmada voltar como se estivesse sem nota.
    #[test]
    fn limpar_o_pedido_confirmado_nao_devolve_a_venda() {
        let p = PastaTemporaria::nova("stripe-limpo");
        let armazem = Armazem::abrir(p.caminho());
        let novo = crate::aguardando::Novo {
            acao: "emitir_nfse".into(),
            argumentos: serde_json::json!({}),
            ambiente: "restrita".into(),
            emissor: serde_json::Value::Null,
            previa: serde_json::json!({}),
            pediu: crate::aguardando::Origem {
                face: "http".into(),
                perfil: "preparar".into(),
                solicitante: "stripe".into(),
            },
        };
        let id = armazem.criar(novo, 24, Utc::now()).unwrap().id;
        esperar(p.caminho(), "stripe-cs_test_ok", &id, None).unwrap();
        armazem
            .recusar(&id, "ensaio", "janela", Utc::now())
            .unwrap();
        let depois = Utc::now() + chrono::Duration::days(60);
        assert_eq!(armazem.limpar(30, depois).unwrap(), 1);
        assert!(listar(p.caminho()).unwrap().is_empty());
    }

    #[test]
    fn a_pasta_que_some_nao_diz_que_a_venda_ja_foi_resolvida() {
        let p = PastaTemporaria::nova("stripe-sumiu");
        let venda = Pendencia {
            chave: "stripe-cs_test_1".into(),
            quando: "2026-10-03T12:00:00Z".into(),
            valor: None,
            motivos: vec!["ensaio".into()],
        };
        gravar(p.caminho(), &venda).unwrap();
        for defeito in [Defeito::Sumiu, Defeito::Piscou] {
            ligar(defeito, 1);
            let apagou = apagar(p.caminho(), &venda.chave);
            let lista = listar(p.caminho());
            assert!(desligar().is_some());
            assert!(apagou.is_err(), "{defeito:?}: {apagou:?}");
            assert!(lista.is_err() || lista.unwrap().len() == 1);
        }
        // um arquivo estragado nao esconde as vendas boas
        std::fs::write(
            pasta_das(p.caminho()).join("stripe-cs_test_ruim.json"),
            b"{\"chave\":",
        )
        .unwrap();
        let lista = listar(p.caminho()).unwrap();
        let chaves: Vec<&str> = lista.iter().map(|v| v.chave.as_str()).collect();
        assert_eq!(chaves, ["stripe-cs_test_ruim", "stripe-cs_test_1"]);
        assert!(lista[0].motivos[0].contains("estragado"));
        assert!(apagar(p.caminho(), &venda.chave).unwrap());
        assert!(!apagar(p.caminho(), &venda.chave).unwrap());
    }
}
