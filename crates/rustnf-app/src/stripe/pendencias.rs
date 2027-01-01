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

use std::collections::BTreeSet;
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use chrono::Utc;

use super::nfse::PREFIXO_CHAVE;
use crate::agente::Quem;
use crate::aguardando::{Armazem, Estado};
use crate::atomico;
use crate::erro::Erro;
use crate::notas::trava::{self, Trava};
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

/// A venda que alguem esta' resolvendo agora: o aviso do Stripe, ou a pessoa no "Ja resolvi".
const NO_AR: [&str; 2] = ["stripe", "no_ar"];

/// Uma venda resolvida por um de cada vez, neste e nos outros processos, ate' sair do escopo: a nota automatica e o "Ja resolvi" da
/// pessoa ao mesmo tempo dariam duas notas.
#[derive(Debug)]
pub struct VendaNoAr {
    raiz: PathBuf,
    caminho: PathBuf,
    arquivo: Option<File>,
}

impl VendaNoAr {
    /// Toma a venda `chave`. `None` = outro esta' com ela.
    ///
    /// # Errors
    ///
    /// A chave fora da forma `stripe-<id>`, ou a pasta de notas ocupada ou que nao grava.
    pub fn tomar(pasta: &Path, chave: &str) -> io::Result<Option<Self>> {
        let caminho = trava_da_venda(pasta, chave)?;
        if let Some(dir) = caminho.parent() {
            crate::disco::create_dir_all(dir)?;
        }
        // aberta e travada sob a trava da pasta, onde o `Drop` a apaga: ninguem fica com o arquivo velho enquanto outro cria o novo
        let _pasta = Trava::obter(pasta).map_err(io::Error::other)?;
        let arquivo = trava::abrir(&caminho).map_err(io::Error::other)?;
        match arquivo.try_lock() {
            Ok(()) => Ok(Some(Self {
                raiz: pasta.to_path_buf(),
                caminho,
                arquivo: Some(arquivo),
            })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }
}

/// Quantas vezes o "Ja resolvi" espera por quem esta' com a venda, e a espera entre elas: outro "Ja resolvi" solta em milissegundos, e
/// so' a emissao demora mais do que isso.
const ESPERAS: u32 = 20;
const ENTRE_ESPERAS: std::time::Duration = std::time::Duration::from_millis(100);

/// [`VendaNoAr::tomar`], com uma espera curta.
fn tomar_em_seguida(pasta: &Path, chave: &str) -> io::Result<Option<VendaNoAr>> {
    for _ in 0..ESPERAS {
        if let Some(v) = VendaNoAr::tomar(pasta, chave)? {
            return Ok(Some(v));
        }
        std::thread::sleep(ENTRE_ESPERAS);
    }
    VendaNoAr::tomar(pasta, chave)
}

impl Drop for VendaNoAr {
    fn drop(&mut self) {
        // so' se apaga sob a trava da pasta, sem esperar por ela (ocupada, o arquivo vazio fica)
        let pasta = Trava::se_livre(&self.raiz);
        drop(self.arquivo.take());
        if pasta.is_some() {
            // CALADO-OK: o arquivo vazio que fica nao trava nada
            let _ = crate::disco::remove_file(&self.caminho);
        }
    }
}

fn trava_da_venda(pasta: &Path, chave: &str) -> io::Result<PathBuf> {
    let nome = nome_do_arquivo(chave)?;
    Ok(pasta
        .join(NO_AR[0])
        .join(NO_AR[1])
        .join(format!("{nome}.trava")))
}

/// Alguem esta' com a venda `chave`? Quem pergunta segura a trava da pasta: ninguem a toma enquanto isso.
fn no_ar(pasta: &Path, chave: &str) -> io::Result<bool> {
    let caminho = trava_da_venda(pasta, chave)?;
    let Some(arquivo) = crate::disco::abrir_se_ha(&caminho)? else {
        return Ok(false);
    };
    match arquivo.try_lock() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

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

/// O que se leu de um arquivo de `esperando`.
enum Marcador {
    Espera(Esperando),
    /// Nao e' mais o JSON que se gravou: a venda deste codigo nao sabe mais qual e' o pedido dela.
    Estragado(String),
}

/// Os arquivos de `esperando`; o que sumiu no meio da leitura ja' foi resolvido por outro.
fn marcadores(pasta: &Path) -> io::Result<Vec<(PathBuf, Marcador)>> {
    let dir = pasta.join(ESPERANDO[0]).join(ESPERANDO[1]);
    let Some(entradas) = crate::disco::se_ha(&dir, |d| crate::disco::read_dir(d))? else {
        return Ok(Vec::new());
    };
    let mut lista = Vec::new();
    for entrada in entradas {
        let caminho = entrada?.path();
        // o temporario de uma gravacao interrompida nao e' marcador
        if caminho.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Some(m) = marcador(&caminho)? {
            lista.push((caminho, m));
        }
    }
    Ok(lista)
}

fn marcador(caminho: &Path) -> io::Result<Option<Marcador>> {
    let Some(bytes) = ler_se_ha(caminho)? else {
        return Ok(None);
    };
    Ok(Some(serde_json::from_slice(&bytes).map_or_else(
        |_| Marcador::Estragado(codigo_no_nome(caminho)),
        Marcador::Espera,
    )))
}

/// [`crate::disco::bytes_se_ha`], insistindo: no Windows, o arquivo que outro apaga neste instante responde "Acesso negado", e uma venda
/// resolvida a' parte escondia a lista inteira.
fn ler_se_ha(caminho: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut faltam = if cfg!(windows) { 20 } else { 0 };
    loop {
        match crate::disco::bytes_se_ha(caminho) {
            Err(e) if faltam > 0 && e.kind() == io::ErrorKind::PermissionDenied => {
                faltam -= 1;
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            r => return r,
        }
    }
}

fn codigo_no_nome(caminho: &Path) -> String {
    // CALADO-OK: arquivo com .json no nome sempre tem nome
    let nome = caminho.file_stem().unwrap_or_default();
    nome.to_string_lossy().into_owned()
}

/// Os pedidos que alguma venda do Stripe ainda espera: a limpeza nao os apaga antes de a venda ter desfecho.
pub(crate) fn pedidos_esperados(pasta: &Path) -> io::Result<BTreeSet<String>> {
    Ok(marcadores(pasta)?
        .into_iter()
        .filter_map(|(_, m)| match m {
            Marcador::Espera(e) => Some(e.pedido),
            Marcador::Estragado(_) => None,
        })
        .collect())
}

/// O pedido acabou? `Some(Some(motivo))` = sem nota, e a venda volta para a lista; `Some(None)` = com o desfecho que a pessoa deu;
/// `None` = ainda nao, ou nao se sabe agora.
fn como_acabou(pasta: &Path, pedido: &str) -> Option<Option<&'static str>> {
    match Armazem::abrir(pasta).estado_agora(pedido, Utc::now()) {
        Ok(Estado::Aguardando | Estado::Executando) => None,
        Ok(Estado::Confirmado | Estado::Recusado) => Some(None),
        Ok(Estado::Expirado) => Some(Some("o pedido venceu sem ninguem confirmar")),
        Ok(Estado::Falhou) => Some(Some(
            "o pedido foi confirmado e falhou: confira em Pedidos o que houve",
        )),
        Err(Erro::NaoEncontrada(_)) => Some(Some("o pedido desta venda nao esta mais na pasta")),
        // ilegivel ou pasta em uso: na proxima leitura
        Err(_) => None,
    }
}

/// O pedido que venceu, foi limpo ou falhou sem nota devolve a venda para a lista: o Stripe ja' recebeu o "ok" e nao avisa de novo.
/// Devolve as vendas cujo arquivo esta' estragado.
fn devolver_as_vencidas(pasta: &Path) -> io::Result<Vec<String>> {
    let mut estragados = Vec::new();
    for (caminho, m) in marcadores(pasta)? {
        let lido = match m {
            Marcador::Espera(e) => e,
            Marcador::Estragado(codigo) => {
                // CALADO-OK: na duvida a venda aparece na lista como arquivo estragado, e a pessoa decide
                if resolvida(pasta, &codigo).unwrap_or(false) {
                    apagar_se_ha(&caminho)?;
                } else {
                    estragados.push(codigo);
                }
                continue;
            }
        };
        if como_acabou(pasta, &lido.pedido).is_none() {
            continue;
        }
        // um de cada vez, e com a venda como esta' agora: enquanto se lia, outra leitura pode te-la devolvido, e o aviso repetido do
        // Stripe pode ter emitido a nota ou criado outro pedido
        let _pasta = Trava::obter(pasta).map_err(io::Error::other)?;
        let Some(Marcador::Espera(e)) = marcador(&caminho)? else {
            continue;
        };
        let Some(motivo) = como_acabou(pasta, &e.pedido) else {
            continue;
        };
        if no_ar(pasta, &e.chave)? {
            continue;
        }
        // a que a pessoa ja' resolveu nao volta
        if let Some(motivo) = motivo {
            if !resolvida(pasta, &e.chave)? {
                let p = Pendencia {
                    chave: e.chave,
                    quando: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                    valor: e.valor,
                    motivos: vec![motivo.into()],
                };
                gravar(pasta, &p)?;
            }
        }
        apagar_se_ha(&caminho)?;
    }
    Ok(estragados)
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
    let estragados = devolver_as_vencidas(pasta)?;
    let dir = pasta_das(pasta);
    let entradas = crate::disco::se_ha(&dir, |d| crate::disco::read_dir(d))?;
    let mut lista: Vec<Pendencia> = Vec::new();
    for entrada in entradas.into_iter().flatten() {
        let caminho = entrada?.path();
        if caminho.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        // resolvida enquanto se lia a pasta
        let Some(bytes) = ler_se_ha(&caminho)? else {
            continue;
        };
        lista.push(serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            estragada(
                codigo_no_nome(&caminho),
                "o arquivo desta pendencia esta estragado: procure a venda no painel do Stripe por este codigo",
            )
        }));
    }
    for codigo in estragados {
        if !lista.iter().any(|p| p.chave == codigo) {
            lista.push(estragada(
                codigo,
                "o arquivo que liga esta venda ao pedido dela esta estragado: confira em Pedidos se ela ja saiu, e procure a venda no painel do Stripe por este codigo",
            ));
        }
    }
    lista.sort_by(|a, b| a.quando.cmp(&b.quando).then_with(|| a.chave.cmp(&b.chave)));
    Ok(lista)
}

fn estragada(chave: String, motivo: &str) -> Pendencia {
    Pendencia {
        chave,
        quando: String::new(),
        valor: None,
        motivos: vec![motivo.into()],
    }
}

/// A pessoa resolveu a venda por fora: tira a pendencia da pasta, com a linha no registro (quem, qual venda) ANTES de
/// apagar, como toda decisao. Devolve se havia; a que nao existe nao muda nada nem vai ao registro.
///
/// # Errors
///
/// [`Erro::Entrada`] com a chave fora da forma `stripe-<id>`; [`Erro::Conflito`] com a nota desta venda sendo emitida agora;
/// [`Erro::Interno`] se o registro ou a pasta nao responderem (sem a linha no registro, a pendencia fica).
pub fn resolver(pasta: &Path, chave: &str, quem: &Quem) -> Result<bool, Erro> {
    let destino = arquivo(pasta, chave).map_err(|_| {
        Erro::Entrada(
            "a pendencia se identifica pela chave stripe-<id da sessao do Checkout>, como a lista mostra".into(),
        )
    })?;
    // com o aviso do Stripe emitindo esta venda agora, a marca chegaria tarde e a pessoa ficaria com duas notas
    let Some(_venda) = tomar_em_seguida(pasta, chave).map_err(|_| Erro::Interno)? else {
        return Err(Erro::Conflito(
            "esta venda esta sendo resolvida agora, e a nota dela pode estar saindo: espere um minuto, atualize a lista e confira".into(),
        ));
    };
    let espera = (pasta.join(ESPERANDO[0]).join(ESPERANDO[1]))
        .join(nome_do_arquivo(chave).map_err(|_| Erro::Interno)?);
    let estragado = matches!(
        marcador(&espera).map_err(|_| Erro::Interno)?,
        Some(Marcador::Estragado(_))
    );
    if !crate::disco::ha(&destino).map_err(|_| Erro::Interno)? && !estragado {
        return Ok(false);
    }
    let trilha = Trilha::abrir(pasta);
    let linha = quem.linha("resolver_pendencia_stripe").com_alvo(chave);
    trilha.registrar(&linha)?;
    // a marca antes de apagar: se o programa cair no meio, a venda nao sai de novo
    let marca = marca_de_resolvida(pasta, chave).map_err(|_| Erro::Interno)?;
    let quando = serde_json::json!({"quando": Utc::now().to_rfc3339()}).to_string();
    atomico::gravar(&marca, quando.as_bytes()).map_err(|_| Erro::Interno)?;
    let mut apagou = apagar(pasta, chave).map_err(|_| Erro::Interno)?;
    if estragado {
        apagou |= apagar_se_ha(&espera).map_err(|_| Erro::Interno)?;
    }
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

    fn quem() -> Quem {
        Quem::janela(crate::trilha::Solicitante::declarado("maria"))
    }

    /// Com o aviso do Stripe emitindo a venda, o pedido que venceu nao a devolve para a lista, e o "Ja resolvi" e' recusado dizendo por que.
    #[test]
    fn a_venda_no_ar_nao_volta_para_a_lista_nem_se_resolve() {
        let p = PastaTemporaria::nova("stripe-no-ar");
        let chave = "stripe-cs_test_no_ar";
        esperar(p.caminho(), chave, "00112233aabbccdd", None).unwrap();
        let venda = VendaNoAr::tomar(p.caminho(), chave).unwrap().unwrap();
        assert!(VendaNoAr::tomar(p.caminho(), chave).unwrap().is_none());
        assert!(listar(p.caminho()).unwrap().is_empty());
        assert!(matches!(
            resolver(p.caminho(), chave, &quem()),
            Err(Erro::Conflito(_))
        ));
        assert!(!resolvida(p.caminho(), chave).unwrap());
        drop(venda);
        assert_eq!(listar(p.caminho()).unwrap().len(), 1);
        assert!(resolver(p.caminho(), chave, &quem()).unwrap());
        assert!(listar(p.caminho()).unwrap().is_empty());
        // a trava nao deixa lixo na pasta
        let trava = trava_da_venda(p.caminho(), chave).unwrap();
        assert!(!trava.exists());
    }

    /// O arquivo que liga a venda ao pedido se estragou: ela aparece na lista, em vez de sumir com o pedido, e a pessoa pode tira-la.
    #[test]
    fn o_marcador_estragado_aparece_na_lista() {
        let p = PastaTemporaria::nova("stripe-marcador");
        let chave = "stripe-cs_test_ruim";
        esperar(p.caminho(), chave, "00112233aabbccdd", None).unwrap();
        let dir = p.caminho().join(ESPERANDO[0]).join(ESPERANDO[1]);
        std::fs::write(dir.join(format!("{chave}.json")), b"{\"chave\":").unwrap();
        // o temporario de uma gravacao interrompida nao e' venda
        std::fs::write(dir.join(".stripe-cs_x.json.1.1.tmp"), b"{").unwrap();
        for _ in 0..2 {
            let lista = listar(p.caminho()).unwrap();
            assert_eq!(lista.len(), 1, "{lista:?}");
            assert_eq!(lista[0].chave, chave);
            assert!(lista[0].motivos[0].contains("estragado"));
        }
        assert!(resolver(p.caminho(), chave, &quem()).unwrap());
        assert!(listar(p.caminho()).unwrap().is_empty());
        assert!(!resolver(p.caminho(), chave, &quem()).unwrap());
    }

    /// Uma lista lida enquanto outra pessoa resolve vendas nao falha inteira.
    #[test]
    fn a_lista_nao_falha_com_uma_venda_saindo() {
        let p = PastaTemporaria::nova("stripe-saindo");
        let venda = Pendencia {
            chave: "stripe-cs_test_sai".into(),
            quando: "2026-10-03T12:00:00Z".into(),
            valor: None,
            motivos: vec!["ensaio".into()],
        };
        let fim = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| {
                    while !fim.load(std::sync::atomic::Ordering::Relaxed) {
                        assert!(listar(p.caminho()).unwrap().len() <= 1);
                    }
                });
            }
            for _ in 0..300 {
                gravar(p.caminho(), &venda).unwrap();
                apagar(p.caminho(), &venda.chave).unwrap();
            }
            fim.store(true, std::sync::atomic::Ordering::Relaxed);
        });
    }

    /// A limpeza nao apaga o pedido que uma venda ainda espera: apagado depois de confirmado, a venda voltaria como se estivesse sem nota.
    #[test]
    fn o_pedido_que_uma_venda_espera_e_conhecido() {
        let p = PastaTemporaria::nova("stripe-esperados");
        assert!(pedidos_esperados(p.caminho()).unwrap().is_empty());
        esperar(p.caminho(), "stripe-cs_test_1", "00112233aabbccdd", None).unwrap();
        assert!(pedidos_esperados(p.caminho())
            .unwrap()
            .contains("00112233aabbccdd"));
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
