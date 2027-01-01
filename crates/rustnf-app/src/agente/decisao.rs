// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os passos de um pedido aguardando que nao dependem de transporte: guardar, listar, confirmar, recusar, conferir os
//! limites e deixar cada passo no registro. HTTP, MCP, linha de comando e janela chamam estas funcoes; so' o
//! [`Quem`] muda.
//!
//! A confirmacao: le o pedido (o vencido expira), confere os limites DE NOVO (outras notas podem ter saido), reserva
//! o pedido como `executando` ANTES de chamar a rede, executa uma vez pelo [`executar`](super::executar) e fecha o
//! pedido como `confirmado` ou `falhou`.

use chrono::Utc;
use serde_json::{json, Map, Value};

use super::previa::{self, Previa};
use super::{executar, Acao, Motor, Saida};
use crate::aguardando::{Aguardando, Armazem, Estado, Novo, Origem, Reserva};
use crate::erro::Erro;
use crate::limites::{self, Consumo};
use crate::trilha::{Desfecho, Face, Linha, Solicitante, Trilha};

const FRASE: &str = "aguardando a confirmacao de uma pessoa";

/// Quem esta pedindo ou decidindo, e por onde.
#[derive(Debug, Clone)]
pub struct Quem {
    /// Por onde chegou.
    pub face: Face,
    /// `leitura`, `preparar`, `emitir` ou `local`; nunca o token.
    pub perfil: &'static str,
    /// Quem pediu, como declarado.
    pub solicitante: Solicitante,
    /// So' na confirmacao por quem esta na maquina (linha de comando e janela): a pessoa passa por cima dos limites.
    pub acima_do_limite: bool,
    /// So' na face `mcp`: `http` ou `stdio`.
    pub transporte: Option<&'static str>,
}

impl Quem {
    /// A pessoa diante da janela: perfil `local`, o usuario do sistema como solicitante declarado.
    #[must_use]
    pub fn janela(solicitante: Solicitante) -> Self {
        Self {
            face: Face::Janela,
            perfil: "local",
            solicitante,
            acima_do_limite: false,
            transporte: None,
        }
    }

    /// A linha de intencao (fase `pedido`) de `acao`, agora.
    #[must_use]
    pub fn linha(&self, acao: &str) -> Linha {
        Linha::pedido(Utc::now(), self.face, self.perfil, &self.solicitante, acao)
            .com_transporte(self.transporte)
    }
}

/// Em que se transforma um erro no registro: o desfecho e o codigo curto.
#[must_use]
pub fn codigo_do_erro(e: &Erro) -> (Desfecho, &'static str) {
    match e {
        Erro::Recusa { campo, .. } if campo == "limites" => (Desfecho::Recusado, "limite"),
        Erro::Recusa { .. } | Erro::Entrada(_) | Erro::Uso(_) => (Desfecho::Recusado, "recusa"),
        Erro::SemPermissao(_) | Erro::NaoAutorizado => (Desfecho::Recusado, "perfil"),
        Erro::Conflito(_) => (Desfecho::Recusado, "conflito"),
        outro => (Desfecho::Erro, outro.codigo()),
    }
}

/// Grava uma linha no registro. Sem pasta de notas nao ha registro (nada a gravar).
///
/// # Errors
///
/// [`Erro::Interno`] se nao der para gravar: quem chama NAO executa a acao.
pub fn registrar<M: Motor>(m: &M, linha: &Linha) -> Result<(), Erro> {
    match m.raiz() {
        Some(raiz) => Trilha::abrir(raiz).registrar(linha),
        None => Ok(()),
    }
}

/// Como [`registrar`], para o desfecho (que nao desfaz nada se falhar). Diz se gravou: quem responde a alguem poe o
/// aviso na resposta ([`AVISO_DESFECHO`]); o stderr sozinho so' quem cuida do servidor via.
pub fn registrar_desfecho<M: Motor>(m: &M, linha: &Linha) -> bool {
    let gravou = registrar(m, linha).is_ok();
    if !gravou {
        eprintln!("rustnf: nao foi possivel gravar o desfecho no registro (trilha)");
    }
    gravou
}

/// O aviso da resposta quando o desfecho nao foi gravado no registro.
pub const AVISO_DESFECHO: &str =
    "o resultado acima vale, mas o registro (trilha) nao gravou o desfecho: confira a pasta \
     de notas; o registro mostra so' a intencao deste pedido";

fn armazem<M: Motor>(m: &M) -> Result<Armazem, Erro> {
    m.raiz().map(Armazem::abrir).ok_or_else(|| {
        Erro::Uso("preparar precisa da pasta de notas para guardar os pedidos".into())
    })
}

/// Com limite ligado, o pedido cujo valor a previa nao le e' recusado: antes ele passava sem conferencia nenhuma (o
/// limite existe justamente para o pedido que ninguem conferiu).
fn sem_valor() -> Erro {
    Erro::recusa(
        "limites",
        "nao foi possivel ler o valor deste pedido para conferir os limites: confira o valor e peca de novo",
    )
}

/// O limite confere? `valor` em centavos.
///
/// # Errors
///
/// [`Erro::Recusa`] (campo `limites`) dizendo qual limite estoura.
pub fn conferir_limites<M: Motor>(m: &M, valor: Option<i128>) -> Result<(), Erro> {
    let Some(raiz) = m.raiz() else {
        return Ok(());
    };
    if !m.limites().ativo() {
        return Ok(());
    }
    let valor = valor.ok_or_else(sem_valor)?;
    let ja = limites::consumo_do_dia(raiz, &limites::hoje())?;
    m.limites().conferir(valor, ja)
}

/// Confere o limite e reserva o valor no mesmo passo, entre processos ([`limites::reservar`]); a reserva vale ate' sair
/// do escopo (a emissao terminou). Sem valor, sem pasta ou sem limite ligado: nada a reservar. `repete` = o documento que se manda
/// de novo.
///
/// # Errors
///
/// [`Erro::Recusa`] (campo `limites`) se nao cabe; os de ler a pasta.
pub fn reservar_limite<M: Motor>(
    m: &M,
    valor: Option<i128>,
    por_cima: bool,
    repete: Option<&str>,
) -> Result<Option<limites::Reserva>, Erro> {
    let Some(raiz) = m.raiz() else {
        return Ok(None);
    };
    if !m.limites().ativo() {
        return Ok(None);
    }
    let valor = valor.ok_or_else(sem_valor)?;
    limites::reservar(raiz, m.limites(), valor, por_cima, repete, Utc::now()).map(Some)
}

/// Acrescenta a previa o que os limites dizem desta nota (so' com limite configurado).
pub fn anotar_limites<M: Motor>(m: &M, previa: &mut Previa) {
    let (Some(valor), Some(raiz)) = (previa.valor, m.raiz()) else {
        return;
    };
    if !m.limites().ativo() {
        return;
    }
    // o consumo que nao se le nao vira "nada saiu hoje" na previa: ela diz que nao deu para conferir (a confirmacao
    // confere de novo e recusa, fail-closed)
    let Ok(ja) = limites::consumo_do_dia(raiz, &limites::hoje()) else {
        previa.corpo["limites"] = json!({
            "aviso": "nao foi possivel ler o que ja saiu hoje na pasta de notas; a confirmacao confere de novo",
        });
        return;
    };
    let ja: Consumo = ja;
    previa.corpo["limites"] = json!({
        "ja_saiu_hoje": format!("R$ {}", limites::reais(ja.centavos)),
        "notas_hoje": ja.notas,
        "depois_desta_nota": format!("R$ {}", limites::reais(ja.centavos + valor)),
        "esta_nota_cabe": true,
    });
}

/// A previa do pedido, sem rede e sem gastar numero.
///
/// # Errors
///
/// A recusa da conferencia, como na emissao direta.
pub fn previa_do_pedido<M: Motor>(m: &M, acao: Acao, args: &Value) -> Result<Previa, Erro> {
    previa::montar(acao, args, &m.fontes()?)
}

/// Guarda o pedido aguardando e devolve o corpo que se mostra.
///
/// # Errors
///
/// [`Erro::Uso`] sem pasta de notas; [`Erro::Interno`] se nao der para gravar.
pub fn guardar<M: Motor>(
    m: &M,
    quem: &Quem,
    acao: Acao,
    args: Value,
    previa: Previa,
) -> Result<(Aguardando, Value), Erro> {
    let a = armazem(m)?.criar(
        Novo {
            acao: acao.nome().into(),
            argumentos: args,
            ambiente: previa.ambiente,
            emissor: previa.emissor,
            previa: previa.corpo,
            pediu: Origem {
                face: quem.face.texto().into(),
                perfil: quem.perfil.into(),
                solicitante: quem.solicitante.nome.clone(),
            },
        },
        m.validade_horas(),
        Utc::now(),
    )?;
    let corpo = corpo_do_pedido(&a);
    Ok((a, corpo))
}

/// Os pedidos aguardando, do mais novo ao mais antigo (os vencidos viram `expirado` e vao ao registro).
///
/// # Errors
///
/// [`Erro::Uso`] sem pasta de notas.
pub fn listar<M: Motor>(m: &M, quem: &Quem) -> Result<Vec<Aguardando>, Erro> {
    let (todos, expirados) = armazem(m)?.listar(Utc::now())?;
    registrar_expirados(m, quem, &expirados);
    Ok(todos)
}

/// Um pedido aguardando.
///
/// # Errors
///
/// [`Erro::NaoEncontrada`] sem o pedido.
pub fn mostrar<M: Motor>(m: &M, quem: &Quem, id: &str) -> Result<Aguardando, Erro> {
    let (a, acabou) = armazem(m)?.ler(id, Utc::now())?;
    if acabou {
        registrar_expirados(m, quem, std::slice::from_ref(&a));
    }
    Ok(a)
}

fn registrar_expirados<M: Motor>(m: &M, quem: &Quem, expirados: &[Aguardando]) {
    for a in expirados {
        let l = quem.linha("expirar_aguardando").com_alvo(&a.id);
        registrar_desfecho(m, &l.desfecho(Utc::now(), Desfecho::Ok, Some("expirado")));
    }
}

/// Recusa um pedido aguardando (a pessoa decidiu que nao).
///
/// # Errors
///
/// Em palavras: ja decidido, expirado, sem pedido.
pub fn recusar<M: Motor>(m: &M, quem: &Quem, id: &str, motivo: &str) -> Result<Aguardando, Erro> {
    let linha = quem.linha("recusar_aguardando").com_alvo(id);
    registrar(m, &linha)?;
    let r = armazem(m)?.recusar(id, motivo, &quem.solicitante.nome, Utc::now());
    let (d, c) = match &r {
        Ok(_) => (Desfecho::Ok, None),
        Err(e) => {
            let (d, c) = codigo_do_erro(e);
            (d, Some(c))
        }
    };
    registrar_desfecho(m, &linha.desfecho(Utc::now(), d, c));
    r
}

/// A pessoa confirma o pedido: confere os limites de novo (outras notas podem ter saido), grava `executando` ANTES
/// de chamar a rede e executa o que ficou guardado pelo mesmo caminho da emissao direta, uma vez so'.
///
/// # Errors
///
/// Em palavras: expirado, recusado, ja confirmado, em andamento, limite; ou o erro da execucao.
pub async fn confirmar<M: Motor>(
    m: &M,
    quem: &Quem,
    id: &str,
) -> Result<(Aguardando, Saida), Erro> {
    let z = armazem(m)?;
    let (a, acabou) = z.ler(id, Utc::now())?;
    if acabou {
        registrar_expirados(m, quem, std::slice::from_ref(&a));
    }
    let acao = Acao::de_nome(&a.acao).ok_or(Erro::Interno)?;
    let mut linha = quem.linha("confirmar_aguardando").com_alvo(id);
    let mudou = if a.estado.encerrado() {
        None
    } else {
        match ambiente_mudou(m, acao, &a)? {
            Some(e) => Some((e, "ambiente")),
            None => outra_nota(m, acao, &a).map(|e| (e, "configuracao")),
        }
    };
    if let Some((e, codigo)) = mudou {
        registrar(m, &linha)?;
        registrar_desfecho(
            m,
            &linha.desfecho(Utc::now(), Desfecho::Recusado, Some(codigo)),
        );
        return Err(e);
    }
    // a reserva no limite do dia vale ate' o fim da emissao (sai do escopo no fim desta funcao)
    let mut _reserva = None;
    if acao.emite_documento() && m.limites().ativo() && !a.estado.encerrado() {
        let previa = previa_do_pedido(m, acao, &a.argumentos)?;
        let valor = previa.valor;
        if let Some(v) = valor {
            linha = linha.com_valor(limites::reais(v));
        }
        // a confirmacao que caiu no meio manda a MESMA DPS, com o numero ja gravado no pedido
        let repete = (a.estado == Estado::Executando)
            .then(|| crate::pedido::numero_do_pedido(&a.argumentos))
            .flatten()
            // CALADO-OK: a previa da NFS-e sempre traz a serie; sem ela, a repeticao so' nao se desconta do limite
            .map(|n| limites::nome_da_dps(previa.corpo["serie"].as_str().unwrap_or_default(), n));
        match reservar_limite(m, valor, false, repete.as_deref()) {
            Ok(r) => _reserva = r,
            Err(e) => {
                if !quem.acima_do_limite {
                    registrar(m, &linha)?;
                    registrar_desfecho(
                        m,
                        &linha.desfecho(Utc::now(), Desfecho::Recusado, Some("limite")),
                    );
                    return Err(e);
                }
                // a pessoa decidiu passar por cima: fica no registro, e a nota conta para as outras
                let por_cima = quem.linha("acima_do_limite").com_alvo(id);
                registrar(m, &por_cima)?;
                _reserva = reservar_limite(m, valor, true, repete.as_deref())?;
            }
        }
    }
    registrar(m, &linha)?;
    let execucao = Box::pin(confirmar_reservado(m, &z, quem, id, acao));
    let r = match &_reserva {
        Some(r) => r.valer_durante(execucao).await,
        None => execucao.await,
    };
    let (d, c) = match &r {
        Ok((_, s)) => s.erro.as_ref().map_or((Desfecho::Ok, None), |e| {
            let (d, c) = codigo_do_erro(e);
            (d, Some(c))
        }),
        Err(e) => {
            let (d, c) = codigo_do_erro(e);
            (d, Some(c))
        }
    };
    registrar_desfecho(m, &linha.desfecho(Utc::now(), d, c));
    r
}

/// O pedido se executa no ambiente que a pessoa viu na previa: trocar a configuracao de teste para producao com um pedido a
/// espera faria a nota de teste sair valendo. Devolve a recusa, se o ambiente mudou; o pedido fica como esta. Pedido sem o
/// ambiente gravado nao tem o que comparar.
///
/// A NFS-e interrompida no meio pode ter saido: segue `executando`, com o numero de DPS dela, para se repetir no ambiente de
/// antes. As outras acoes interrompidas nao se repetem em ambiente nenhum, e quem responde por elas e' a reserva.
fn ambiente_mudou<M: Motor>(m: &M, acao: Acao, a: &Aguardando) -> Result<Option<Erro>, Erro> {
    let agora = previa::ambiente_da_acao(acao, &a.argumentos, &m.fontes()?);
    if a.ambiente.is_empty() || a.ambiente == agora {
        return Ok(None);
    }
    let (antes, hoje) = if agora == previa::ambiente_em_palavras(true) {
        ("de testes", "de produção")
    } else {
        ("de produção", "de testes")
    };
    if a.estado == Estado::Aguardando {
        return Ok(Some(Erro::Conflito(format!(
            "este pedido foi conferido no ambiente {antes}, e agora o programa está no {hoje}: nada foi enviado. Recuse este pedido e peça de novo, ou volte a configuração para confirmá-lo"
        ))));
    }
    if acao == Acao::EmitirNfse {
        return Ok(Some(Erro::Conflito(format!(
            "a confirmação deste pedido começou no ambiente {antes} e não terminou, e agora o programa está no {hoje}: a nota pode ter saído. Volte a configuração para o ambiente {antes} e confirme de novo: vai a mesma nota, e não outra"
        ))));
    }
    Ok(None)
}

/// O que a pessoa le na previa e decide a nota: com a configuracao de agora, algum destes sairia diferente?
const O_QUE_SE_CONFERE: [(&str, &str); 4] = [
    ("serie", "a série"),
    ("valor_total", "o valor"),
    ("valores", "os valores"),
    ("tributos", "os tributos"),
];

/// O que as duas previas tem e difere. O campo que so' uma tem (a previa gravada por outra versao) nao conta.
fn difere(antes: &Value, agora: &Value) -> bool {
    match (antes, agora) {
        (Value::Object(a), Value::Object(b)) => a
            .iter()
            .any(|(k, v)| b.get(k).is_some_and(|outro| difere(v, outro))),
        (Value::Null, _) | (_, Value::Null) => false,
        (a, b) => a != b,
    }
}

/// O pedido se executa como a pessoa o viu: a configuracao completa o emitente, a serie e o regime na hora de emitir, e
/// troca-la com um pedido a' espera faria sair a nota de outra empresa, de outra serie ou com outro imposto. Refaz a previa
/// e compara. Devolve a recusa, se mudou; o pedido fica como esta.
///
/// Da NFS-e interrompida no meio so' o emitente e a serie contam: sao eles que fazem a mesma DPS. As outras acoes
/// interrompidas nao se repetem, e quem responde por elas e' a reserva.
fn outra_nota<M: Motor>(m: &M, acao: Acao, a: &Aguardando) -> Option<Erro> {
    let esperando = a.estado == Estado::Aguardando;
    if !esperando && acao != Acao::EmitirNfse {
        return None;
    }
    // CALADO-OK: a previa que nao se monta agora e' a recusa da propria execucao, que a diz em palavras
    let agora = previa_do_pedido(m, acao, &a.argumentos).ok()?;
    // o pedido de antes do campo `emissor` se compara pelo documento mascarado da previa
    let outro_emitente = if a.emissor.is_null() {
        difere(
            &a.previa["emitente"]["documento"],
            &agora.corpo["emitente"]["documento"],
        )
    } else {
        a.emissor["documento"] != agora.emissor["documento"]
    };
    let mut mudou = Vec::new();
    if outro_emitente {
        mudou.push("o emitente");
    } else if esperando && a.emissor != agora.emissor && !a.emissor.is_null() {
        mudou.push("os dados do emitente (regime, inscrição ou endereço)");
    }
    for (campo, nome) in O_QUE_SE_CONFERE {
        if (esperando || campo == "serie") && difere(&a.previa[campo], &agora.corpo[campo]) {
            mudou.push(nome);
        }
    }
    if mudou.is_empty() {
        return None;
    }
    let mudou = mudou.join(", ");
    Some(Erro::Conflito(if esperando {
        format!(
            "a configuração mudou depois que este pedido foi conferido, e a nota sairia diferente ({mudou}): nada foi enviado. Recuse este pedido e peça de novo, ou volte a configuração para confirmá-lo"
        )
    } else {
        format!(
            "a confirmação deste pedido começou e não terminou, e a configuração mudou ({mudou}): a nota pode ter saído. Volte a configuração de antes e confirme de novo: vai a mesma nota, e não outra"
        )
    }))
}

/// O que liga o erro ao aviso do pedido preso ([`aviso_do_pedido_preso`]).
const E_O_PEDIDO: &str = "e o pedido ";

fn sem_registro_da_falha(id: &str, f: &Erro) -> String {
    format!(
        "{id} ficou em execucao sem registro da falha ({})",
        f.mensagem()
    )
}

/// O que a confirmacao diz do pedido que ela nao conseguiu fechar na pasta. `None` = ele fechou.
#[must_use]
pub fn aviso_do_pedido_preso(r: &Result<(Aguardando, Saida), Erro>) -> Option<String> {
    match r {
        Ok((_, s)) => s.corpo["pedido_nao_fechado"].as_str().map(str::to_string),
        Err(e) => {
            let texto = e.mensagem();
            let (_, pedido) = texto.rsplit_once(&format!("; {E_O_PEDIDO}"))?;
            Some(format!("o pedido {pedido}"))
        }
    }
}

/// O erro de quando nem `falhar` grava: o pedido ficou `executando` sem ter executado, e a pessoa precisa saber. O
/// `Interno` nao leva texto (`com_mais` o deixaria como esta e o aviso sumia): vira `Conflito`, o estado que a repeticao
/// do pedido vai encontrar.
pub(super) fn pedido_preso(e: Erro, id: &str, f: &Erro) -> Erro {
    let mais = format!("{E_O_PEDIDO}{}", sem_registro_da_falha(id, f));
    match e {
        Erro::Interno => Erro::Conflito(format!("{}; {mais}", Erro::Interno.mensagem())),
        outro => outro.com_mais(&mais),
    }
}

async fn confirmar_reservado<M: Motor>(
    m: &M,
    z: &Armazem,
    quem: &Quem,
    id: &str,
    acao: Acao,
) -> Result<(Aguardando, Saida), Erro> {
    // so' a emissao da NFS-e se repete sem risco: a Sefin devolve a nota que ja existe para o mesmo numero de DPS
    let reserva = z.reservar(
        id,
        &quem.solicitante.nome,
        acao == Acao::EmitirNfse,
        Utc::now(),
    )?;
    let repetida = matches!(reserva, Reserva::Repetida(_));
    let (Reserva::Nova(a) | Reserva::Repetida(a)) = reserva;
    let (argumentos, reserva) = if acao == Acao::EmitirNfse {
        match fixar_numero_da_dps(m, z, &a, repetida) {
            Ok(fixado) => fixado,
            Err(e) => {
                // o pedido nao fica `executando` sem ter executado (a repeticao o acharia sem numero); se nem isso
                // grava, a pessoa sabe que o pedido ficou preso (antes o erro de `falhar` sumia calado)
                return Err(match z.falhar(id, &e.mensagem()) {
                    Ok(_) => e,
                    Err(f) => pedido_preso(e, id, &f),
                });
            }
        }
    } else {
        (a.argumentos.clone(), None)
    };
    let chave = a.chave_do_pedido.clone();
    let execucao = crate::idempotencia::com_a_chave_do_pedido(chave, executar(m, acao, argumentos));
    let feito = match &reserva {
        Some(r) => r.valer_durante(execucao).await,
        None => execucao.await,
    };
    drop(reserva);
    match feito {
        Ok(mut saida) => match &saida.erro {
            None => {
                let documento = ["chave", "numero", "numero_nfse"]
                    .iter()
                    .find_map(|k| saida.corpo.get(k).and_then(Value::as_str))
                    .map(str::to_string);
                match z.concluir(id, saida.corpo.clone(), documento) {
                    Ok(a) => Ok((a, saida)),
                    // o documento SAIU: a resposta e' ele, com o aviso (so' o erro da pasta fazia a pessoa pedir a venda de novo)
                    Err(e) => {
                        saida.corpo["pedido_nao_fechado"] = json!(format!(
                            "o documento saiu, mas o pedido {id} nao foi fechado na pasta ({}): nao confirme nem peca de novo",
                            e.mensagem()
                        ));
                        Ok((a, saida))
                    }
                }
            }
            Some(e) => match z.falhar(id, &e.mensagem()) {
                Ok(a) => Ok((a, saida)),
                // a resposta do orgao e' o que a pessoa precisa saber: o erro da pasta sozinho a esconderia
                Err(f) => {
                    saida.corpo["pedido_nao_fechado"] =
                        json!(format!("o pedido {}", sem_registro_da_falha(id, &f)));
                    Ok((a, saida))
                }
            },
        },
        Err(e) => Err(match z.falhar(id, &e.mensagem()) {
            Ok(_) => e,
            Err(f) => pedido_preso(e, id, &f),
        }),
    }
}

/// A NFS-e do pedido vai a Sefin com o numero de DPS ja' gravado no pedido: se a confirmacao cair no meio (o processo
/// morre, a gravacao do resultado falha) e for repetida, a repeticao manda a MESMA DPS e a Sefin devolve a nota que ja'
/// existe, em vez de autorizar outra com o numero seguinte. O pedido que nasceu com chave de idempotencia pula o numero que
/// outra chave enviou e ainda nao sabe se virou nota: sao duas vendas.
fn fixar_numero_da_dps<M: Motor>(
    m: &M,
    z: &Armazem,
    a: &Aguardando,
    repetida: bool,
) -> Result<(Value, Option<crate::notas::NumeroReservado>), Erro> {
    let mut args = a.argumentos.clone();
    if !crate::pedido::ausente(&args, "numero") {
        return Ok((args, None));
    }
    let Some(raiz) = m.raiz() else {
        return Ok((args, None));
    };
    if repetida {
        // pedido interrompido sem o numero guardado: nao ha como saber qual DPS saiu
        return Err(Erro::Entrada(
            "a confirmação anterior foi interrompida no meio; confira a situação do documento (consulta) antes de pedir outro"
                .into(),
        ));
    }
    let notas = crate::notas::Notas::abrir(raiz)?;
    // o numero e' da serie em que a nota sai: sem serie no pedido, a do `[emitente]`
    let mut completo = args.clone();
    crate::config::aplicar_emitente(&mut completo, m.fontes()?.emitente);
    let serie = crate::pedido::serie_do_pedido(&completo);
    let do_pedido = (m.fontes()?.ambiente_nfse, a.chave_do_pedido.as_str());
    let reserva = notas.reservar_numero_do_pedido(&serie, Some(do_pedido))?;
    args["numero"] = json!(reserva.numero);
    args["serie"] = json!(serie);
    z.fixar_argumentos(&a.id, &args)?;
    // a reserva segue com quem chamou ate' o fim da emissao (`NumeroReservado::valer_durante`)
    Ok((args, Some(reserva)))
}

fn objeto_de(v: &Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

/// O corpo de um pedido aguardando: a previa e o que a pessoa e o agente precisam saber.
#[must_use]
pub fn corpo_do_pedido(a: &Aguardando) -> Value {
    let mut v = objeto_de(&a.previa);
    v.insert("estado".into(), json!(a.estado.texto()));
    let aguardando = a.estado == Estado::Aguardando;
    v.insert(
        "mensagem".into(),
        json!(if aguardando { FRASE } else { a.estado.texto() }),
    );
    v.insert("id".into(), json!(a.id));
    v.insert("acao".into(), json!(a.acao));
    v.insert("ambiente".into(), json!(a.ambiente));
    v.insert("criado_em".into(), json!(a.criado_em));
    v.insert("valido_ate".into(), json!(a.valido_ate));
    v.insert(
        "pediu".into(),
        json!({
            "face": a.pediu.face,
            "perfil": a.pediu.perfil,
            "solicitante_declarado": a.pediu.solicitante,
        }),
    );
    for (k, valor) in [
        ("motivo", &a.motivo),
        ("decidido_por", &a.decidido_por),
        ("decidido_em", &a.decidido_em),
        ("erro", &a.erro),
        ("documento", &a.documento),
    ] {
        if let Some(t) = valor {
            v.insert(k.into(), json!(t));
        }
    }
    if let Some(r) = &a.resultado {
        v.insert("resultado".into(), r.clone());
    }
    Value::Object(v)
}
