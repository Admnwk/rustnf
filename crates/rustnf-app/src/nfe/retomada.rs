// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A retomada do que ficou sem resultado: a varredura do limbo da biblioteca sobre a pasta de notas.
//!
//! A nota pendente e' consultada pela MESMA chave; se a SEFAZ diz que nao a recebeu, a MESMA NF-e assinada, que esta na pasta,
//! e' reenviada. Em nenhum caminho nasce outra nota. A nota em EPEC e' transmitida a SEFAZ da UF (o MOC 7.00, Visao Geral,
//! 3.3.6, da 168 horas depois do EPEC).
//!
//! A pendente SUBSTITUIDA (a venda dela saiu em outro EPEC, [`super::epec_substituindo`]) e' so' CONSULTADA, nunca reenviada:
//! reenvia-la poderia deixar duas notas autorizadas para uma venda. O Manual de Contingencia da NF-e (MOC 7.00, Anexo III,
//! item 2.3.3) manda, quando a operacao normal volta, CANCELAR a pendente que saiu autorizada e INUTILIZAR a numeracao da que
//! nao foi autorizada nem denegada; a retomada diz qual dos dois e' o caso.

use rustnf::nfe::sefaz::limbo::{self, Acao, Estado, NotaLocal, Politica};
use rustnf::nfe::sefaz::{Desfecho, Transporte};
use serde_json::{json, Value};

use super::emissao::aplicar_resultado;
use super::resposta::{json_do_resultado, nome_do_desfecho};
use super::Contexto;
use crate::erro::Erro;
use crate::notas::nfe::{NotasNfe, Registro, Situacao};

/// O que a retomada fez com uma nota.
#[derive(Debug, Clone)]
pub struct Retomada {
    /// Chave da nota.
    pub chave: String,
    /// Serie.
    pub serie: String,
    /// Numero.
    pub numero: String,
    /// `consultou`, `reenviou`, `transmitiu` (a nota em EPEC) ou `nada` (nem chegou a rede).
    pub acao: &'static str,
    /// O resultado da SEFAZ, em JSON (`status`, `frase`, `cstat`...); `Null` se nao chegou a rede.
    pub resultado: Value,
    /// A situacao da nota na pasta depois da retomada; `None` = foi rejeitada e saiu da pasta.
    pub situacao: Option<Situacao>,
    /// Aviso para a pessoa, se houver.
    pub aviso: Option<String>,
    /// O nome do desfecho (`autorizada`, `sem_resposta`...), vazio se nao chegou a rede.
    pub status: &'static str,
}

impl Retomada {
    /// A nota que nao andou, so' com o aviso: a situacao fica a da pasta.
    fn so_aviso(r: &Registro, acao: &'static str, aviso: String) -> Self {
        Self {
            chave: r.chave.clone(),
            serie: r.serie.clone(),
            numero: r.numero.clone(),
            acao,
            resultado: Value::Null,
            situacao: Some(r.situacao),
            aviso: Some(aviso),
            status: "",
        }
    }

    /// O `a_fazer` da nota de que a SEFAZ tem o EPEC, com a venda tambem em outro EPEC.
    pub const COM_O_CONTADOR: &str = "falar_com_o_contador";

    /// A chave do EPEC que substituiu esta nota (vazio = nao foi substituida). Vai no `resultado` da consulta.
    #[must_use]
    pub fn substituida_por(&self) -> &str {
        self.resultado
            .get("substituida_por")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// O que a pessoa tem de fazer com a nota substituida, pela norma (MOC 7.00, Anexo III, item 2.3.3): `cancelar` (a SEFAZ
    /// a autorizou), `inutilizar` (a SEFAZ nao a tem) ou [`Retomada::COM_O_CONTADOR`] (a SEFAZ tem o EPEC dela e o da nota
    /// que a substituiu); vazio = nada. Vai no `resultado` da consulta.
    #[must_use]
    pub fn a_fazer(&self) -> &str {
        self.resultado
            .get("a_fazer")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// O JSON: `chave`, `serie`, `numero`, `acao`, `status`, `situacao`, `aviso` e `resultado`; e, na nota substituida,
    /// `substituida_por` e `a_fazer`.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let mut v = json!({
            "chave": self.chave,
            "serie": self.serie,
            "numero": self.numero,
            "acao": self.acao,
            "status": self.status,
            "situacao": self.situacao.map(Situacao::texto),
            "aviso": self.aviso,
            "resultado": self.resultado,
        });
        if !self.substituida_por().is_empty() {
            v["substituida_por"] = json!(self.substituida_por());
        }
        if !self.a_fazer().is_empty() {
            v["a_fazer"] = json!(self.a_fazer());
        }
        v
    }
}

fn local(r: &Registro, nfe_assinada: String) -> NotaLocal {
    NotaLocal {
        chave: r.chave.clone(),
        estado: Estado::Pendente,
        desde: r.desde,
        tentativas: r.tentativas,
        ultima: r.ultima,
        nfe_assinada,
    }
}

/// Retoma TODAS as notas pendentes e em EPEC da pasta, uma a uma: a pendente e' consultada (e reenviada, se a SEFAZ diz que
/// nao a recebeu); a em EPEC e' transmitida, e tambem a pendente de que a SEFAZ so' tem o EPEC (124). A pessoa pede a retomada, entao a espera entre as consultas e' so' a de 1
/// segundo, o minimo que a biblioteca admite.
///
/// # Errors
///
/// [`Erro::Uso`] sem pasta de notas, ou a pasta que nao le. Falha de uma nota (rede, erro de uso, a pasta que nao
/// grava o resultado dela) nao interrompe as outras: volta no `aviso` dela. O que a SEFAZ respondeu e a pasta nao
/// gravou se recupera na proxima retomada (a consulta devolve o mesmo resultado).
pub async fn retomar<T: Transporte>(ctx: &Contexto<'_, T>) -> Result<Vec<Retomada>, Erro> {
    let notas = ctx.pasta()?;
    // so' a NFC-e tem correcao da off-line, que troca o XML: as duas nao mandam a mesma chave ao mesmo tempo
    let _vez = (notas.modelo() == "65")
        .then(|| notas.vez_da_offline())
        .transpose()?;
    let todas = notas.a_resolver()?;
    let agora = ctx.segundos();
    // a substituida so' e' consultada (abaixo): fora desta lista a biblioteca nunca a recebe, e so' ela reenvia
    // (em qualquer situacao: a que estivesse em EPEC, transmitida, seria a segunda nota da venda)
    let (substituidas, demais): (Vec<&Registro>, Vec<&Registro>) =
        todas.iter().partition(|r| !r.substituida_por.is_empty());
    let (comuns, em_epec): (Vec<&Registro>, Vec<&Registro>) = demais
        .into_iter()
        .partition(|r| r.situacao == Situacao::Pendente);
    let pendentes: Vec<NotaLocal> = comuns
        .iter()
        .map(|r| {
            local(
                r,
                notas
                    .ler_assinada(&r.chave)
                    .ok()
                    .flatten()
                    .unwrap_or_default(),
            )
        })
        .collect();
    let politica = Politica {
        primeira_apos: 1,
        espera_inicial: 1,
        fator: 1,
        espera_max: 1,
        aviso_apos: 1800,
        max_por_rodada: pendentes.len().max(1),
    };
    let mut saida = Vec::new();
    // as em EPEC, mais a pendente cujo EPEC a SEFAZ tem e a pasta nao sabia: as duas so' falta transmitir
    let mut a_transmitir: Vec<Registro> = em_epec.into_iter().cloned().collect();
    for passo in limbo::varrer(ctx.cliente, &pendentes, agora, &politica).await {
        let Some(r) = todas.iter().find(|r| r.chave == passo.chave) else {
            continue;
        };
        if let Some(Desfecho::SoEpec { .. }) = passo.resultado.as_ref().map(|x| &x.desfecho) {
            match notas.marcar_epec(&r.chave) {
                Ok(r) if r.situacao == Situacao::Epec => a_transmitir.push(r),
                // outra janela a resolveu (ou a trocou) enquanto a SEFAZ respondia: vale o que ela gravou
                Ok(r) => {
                    let aviso = format!(
                        "Nota {}: mudou enquanto a SEFAZ respondia; se ela ainda estiver na lista, retome de novo",
                        r.chave
                    );
                    saida.push(Retomada::so_aviso(&r, "consultou", aviso));
                }
                Err(e) => saida.push(Retomada::so_aviso(r, "consultou", nao_gravou(&r.chave, &e))),
            }
            continue;
        }
        let mut aviso = passo.aviso;
        let (situacao, resultado, status) = match &passo.resultado {
            Some(res) => (
                aplicar_resultado(notas, r, res).unwrap_or_else(|e| {
                    aviso = Some(nao_gravou(&r.chave, &e));
                    Some(r.situacao)
                }),
                json_do_resultado(res),
                nome_do_desfecho(&res.desfecho),
            ),
            None => (Some(r.situacao), Value::Null, ""),
        };
        if situacao == Some(Situacao::Pendente) {
            if let Err(e) = notas.marcar_tentativa(&r.chave, agora) {
                aviso.get_or_insert_with(|| nao_gravou(&r.chave, &e));
            }
        }
        saida.push(Retomada {
            chave: r.chave.clone(),
            serie: r.serie.clone(),
            numero: r.numero.clone(),
            acao: match passo.acao {
                Acao::Consultou => "consultou",
                Acao::Reenviou => "reenviou",
                _ => "nada",
            },
            resultado,
            situacao,
            aviso,
            status,
        });
    }
    for r in substituidas {
        match consultar_substituida(ctx, r, agora, &politica).await {
            Ok(feito) => saida.extend(feito),
            Err(e) => saida.push(Retomada::so_aviso(r, "consultou", nao_gravou(&r.chave, &e))),
        }
    }
    for r in &a_transmitir {
        match transmitir(ctx, r).await {
            Ok(feito) => saida.push(feito),
            Err(e) => saida.push(Retomada::so_aviso(
                r,
                "transmitiu",
                nao_gravou(&r.chave, &e),
            )),
        }
    }
    Ok(saida)
}

/// O aviso da nota com EPEC na SEFAZ cuja venda ja saiu em outro EPEC.
fn dois_epec(notas: &NotasNfe, r: &Registro) -> String {
    let outra = notas
        .registro(&r.substituida_por)
        .map_or_else(|_| r.substituida_por.clone(), |e| e.numero);
    format!(
        "a SEFAZ tem um EPEC desta nota, e a venda tambem saiu na NF-e {outra}: so' uma das duas pode ser transmitida. Fale \
         com o contador"
    )
}

/// O aviso da nota cujo resultado a pasta nao gravou.
fn nao_gravou(chave: &str, e: &dyn std::fmt::Display) -> String {
    format!(
        "Nota {chave}: a pasta de notas nao gravou o resultado ({e}); a nota segue como estava, retome de novo"
    )
}

/// Consulta a pendente substituida pela chave, SEM reenvia-la, e diz o que a norma manda fazer com ela. A NF-e assinada so'
/// vai para a consulta montar o `nfeProc` se a SEFAZ a autorizou. `None` = ainda nao e' a hora da proxima consulta.
async fn consultar_substituida<T: Transporte>(
    ctx: &Contexto<'_, T>,
    r: &Registro,
    agora: i64,
    politica: &Politica,
) -> Result<Option<Retomada>, Erro> {
    let notas = ctx.pasta()?;
    if limbo::devidas(&[local(r, String::new())], agora, politica).is_empty() {
        return Ok(None);
    }
    let base = Retomada {
        chave: r.chave.clone(),
        serie: r.serie.clone(),
        numero: r.numero.clone(),
        acao: "consultou",
        resultado: Value::Null,
        situacao: Some(r.situacao),
        aviso: None,
        status: "",
    };
    let assinada = notas.ler_assinada(&r.chave).ok().flatten();
    let res = match ctx.cliente.consultar(&r.chave, assinada.as_deref()).await {
        Ok(res) => res,
        Err(e) => {
            notas.marcar_tentativa(&r.chave, agora)?;
            return Ok(Some(Retomada {
                acao: "nada",
                aviso: Some(format!("Nota {}: {e}", r.chave)),
                ..base
            }));
        }
    };
    let epec = notas
        .registro(&r.substituida_por)
        .map_or_else(|_| r.substituida_por.clone(), |e| e.numero);
    let nao_consta = res.desfecho == Desfecho::NaoRecebida;
    let situacao = if nao_consta {
        Some(r.situacao)
    } else {
        aplicar_resultado(notas, r, &res)?
    };
    if matches!(situacao, Some(Situacao::Pendente | Situacao::Epec)) {
        // o 217 anotado e' o que libera a inutilizacao; qualquer outra resposta o desfaz
        let cstat = if nao_consta {
            Registro::CSTAT_NAO_CONSTA
        } else {
            ""
        };
        notas.anotar_consulta(&r.chave, cstat)?;
        notas.marcar_tentativa(&r.chave, agora)?;
    }
    let (a_fazer, aviso) = match (&res.desfecho, situacao) {
        (_, Some(Situacao::Autorizada)) => (
            "cancelar",
            Some(format!(
                "a venda ja esta na NF-e {epec}: cancele esta nota (MOC 7.00, Anexo III, item 2.3.3)"
            )),
        ),
        (_, Some(Situacao::Denegada)) => (
            "",
            Some(format!(
                "a SEFAZ denegou esta nota: o numero {} fica consumido e a venda esta na NF-e {epec}",
                r.numero
            )),
        ),
        // o EPEC desta nota existe: o numero nao se inutiliza, e transmiti-la seria a segunda nota da venda
        (Desfecho::SoEpec { .. }, _) | (Desfecho::NaoRecebida, Some(Situacao::Epec)) => {
            (Retomada::COM_O_CONTADOR, Some(dois_epec(notas, r)))
        }
        (Desfecho::NaoRecebida, _) => (
            "inutilizar",
            Some(format!(
                "a SEFAZ nao tem esta nota: inutilize o numero {} (MOC 7.00, Anexo III, item 2.3.3)",
                r.numero
            )),
        ),
        // a recusa e' do pedido de consulta: ainda nao se sabe se a SEFAZ tem a nota, entao nem cancelar nem inutilizar
        (Desfecho::ConsultaRecusada { cstat, motivo }, _) => (
            "",
            Some(limbo::aviso_da_consulta_recusada(&r.chave, cstat, motivo)),
        ),
        _ => ("", None),
    };
    let mut resultado = json_do_resultado(&res);
    resultado["substituida_por"] = json!(r.substituida_por);
    if !a_fazer.is_empty() {
        resultado["a_fazer"] = json!(a_fazer);
    }
    Ok(Some(Retomada {
        resultado,
        situacao,
        aviso,
        status: nome_do_desfecho(&res.desfecho),
        ..base
    }))
}

/// Transmite a NF-e em EPEC a SEFAZ da UF, a MESMA que o EPEC registrou.
async fn transmitir<T: Transporte>(ctx: &Contexto<'_, T>, r: &Registro) -> Result<Retomada, Erro> {
    let notas = ctx.pasta()?;
    let base = Retomada {
        chave: r.chave.clone(),
        serie: r.serie.clone(),
        numero: r.numero.clone(),
        acao: "transmitiu",
        resultado: Value::Null,
        situacao: Some(r.situacao),
        aviso: None,
        status: "",
    };
    let Some(assinada) = notas.ler_assinada(&r.chave)? else {
        return Ok(Retomada {
            aviso: Some(
                "a NF-e assinada do EPEC nao esta na pasta: nao ha o que transmitir".into(),
            ),
            ..base
        });
    };
    match ctx.cliente.autorizar(&assinada).await {
        Ok(res) => {
            let situacao = aplicar_resultado(notas, r, &res)?;
            Ok(Retomada {
                aviso: (situacao == Some(Situacao::Epec)
                    && r.protocolo_epec.is_empty()
                    && !matches!(
                        res.desfecho,
                        Desfecho::Rejeitada { .. } | Desfecho::NumeroJaUsado { .. }
                    ))
                .then(
                    || {
                        format!(
                            "Nota {}: a SEFAZ tem o EPEC dela, mas o protocolo do EPEC se perdeu com a resposta: o DANFE \
                             so' sai depois da NF-e autorizada. Retome de novo ate' ela ser autorizada",
                            r.chave
                        )
                    },
                ),
                situacao,
                resultado: json_do_resultado(&res),
                status: nome_do_desfecho(&res.desfecho),
                ..base
            })
        }
        Err(e) => Ok(Retomada {
            aviso: Some(e.to_string()),
            acao: "nada",
            ..base
        }),
    }
}

/// A lista de pendentes em JSON: a linha do indice de cada nota e, na pendente substituida, o que falta fazer (`a_fazer`).
///
/// # Errors
///
/// Erro de serializacao da linha do indice.
pub fn pendentes_json(lista: &[Registro]) -> Result<Value, Erro> {
    let mut saida = Vec::with_capacity(lista.len());
    for r in lista {
        let mut v = serde_json::to_value(r)?;
        if !r.a_fazer().is_empty() {
            v["a_fazer"] = json!(r.a_fazer());
        }
        saida.push(v);
    }
    Ok(Value::Array(saida))
}

/// O erro do lote retomado, ou `None` se tudo se resolveu: notas que seguem sem resultado sao falha de rede (nao emita outra
/// no lugar); notas que a SEFAZ recusou ou denegou sao recusa de regra.
#[must_use]
pub fn erro_da_retomada(feitos: &[Retomada]) -> Option<Erro> {
    // a substituida que a SEFAZ nao tem espera a inutilizacao, e a que tem dois EPEC, o contador: nao outra tentativa
    let sem = feitos
        .iter()
        .filter(|f| matches!(f.situacao, Some(Situacao::Pendente | Situacao::Epec)))
        .filter(|f| !matches!(f.a_fazer(), "inutilizar" | Retomada::COM_O_CONTADOR))
        .count();
    if sem > 0 {
        return Some(Erro::Rede(format!(
            "{} sem resultado: tente de novo mais tarde e nao emita outra no lugar",
            rustnf::texto::quantas(sem, "nota segue", "notas seguem")
        )));
    }
    let recusadas = feitos
        .iter()
        .filter(|f| matches!(f.status, "rejeitada" | "denegada" | "numero_ja_usado"))
        .count();
    (recusadas > 0).then(|| {
        Erro::recusa(
            "",
            format!(
                "{} pela SEFAZ",
                rustnf::texto::quantas(
                    recusadas,
                    "nota foi recusada ou denegada",
                    "notas foram recusadas ou denegadas"
                )
            ),
        )
    })
}
