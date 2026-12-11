// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A resposta do ADN (`LoteDistribuicaoNSUResponse`) e o desfecho que o corpo diz. As respostas 200, 400 e 404 usam o
//! MESMO esquema: quem decide e' o `StatusProcessamento` do corpo, nao o codigo HTTP (Manual dos Contribuintes, secao
//! 1.1.2; esquema do swagger de producao restrita).

use serde_json::Value;

use super::super::leitura::{mensagens, Mensagem};
use super::documento::ItemAdn;
use super::{CODIGOS_CERTIFICADO, CODIGOS_NENHUM_DOCUMENTO};

/// O que o corpo da resposta diz, antes de abrir os documentos.
pub(super) enum Corpo {
    /// `DOCUMENTOS_LOCALIZADOS` com o lote.
    Localizados(Vec<ItemAdn>),
    /// Nenhum documento (E2220, E2215, E2230, ou o status sem codigo).
    Nenhum { codigo: String },
    /// Recusa por causa do certificado (E2210 a E2214).
    Certificado,
    /// Recusa da consulta (qualquer outro erro, ou `REJEICAO` sem codigo).
    Rejeitada,
    /// `DOCUMENTOS_LOCALIZADOS` de `GET /DFe/PrimeiroNSU/{data}`: o primeiro NSU gerado na data.
    Primeiro(u64),
    /// O corpo nao e' o esquema (HTML de proxy, texto, lote torto): nada a concluir.
    Ilegivel(String),
}

/// A resposta lida.
pub(super) struct Resposta {
    pub(super) corpo: Corpo,
    pub(super) erros: Vec<Mensagem>,
    pub(super) alertas: Vec<Mensagem>,
    pub(super) tipo_consulta: String,
}

/// O valor da primeira chave presente (o ADN escreve em PascalCase; aceita camelCase).
fn campo<'a>(v: &'a Value, chaves: &[&str]) -> Option<&'a Value> {
    chaves
        .iter()
        .find_map(|k| v.get(*k))
        .filter(|x| !x.is_null())
}

fn texto(v: &Value, chaves: &[&str]) -> String {
    match campo(v, chaves) {
        Some(Value::String(s)) => s.trim().to_string(),
        _ => String::new(),
    }
}

/// O NSU do item: inteiro, ou texto so' de algarismos. Qualquer outra coisa nao serve para seguir a sequencia.
fn nsu(v: &Value) -> Option<u64> {
    match campo(v, &["NSU", "nsu", "Nsu"])? {
        Value::Number(n) => n.as_u64(),
        Value::String(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => {
            s.parse().ok()
        }
        _ => None,
    }
}

fn item(v: &Value) -> Option<ItemAdn> {
    if !v.is_object() {
        return None;
    }
    Some(ItemAdn {
        nsu: nsu(v)?,
        chave: texto(v, &["ChaveAcesso", "chaveAcesso"])
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect(),
        tipo: texto(v, &["TipoDocumento", "tipoDocumento"]),
        tipo_evento: Some(texto(v, &["TipoEvento", "tipoEvento"])).filter(|t| !t.is_empty()),
        gerado_em: texto(v, &["DataHoraGeracao", "dataHoraGeracao"]),
        arquivo: texto(v, &["ArquivoXml", "arquivoXml"]),
    })
}

fn tem_codigo(erros: &[Mensagem], lista: &[&str]) -> bool {
    erros
        .iter()
        .any(|e| lista.contains(&e.codigo.trim().to_ascii_uppercase().as_str()))
}

/// Le o corpo (ja JSON, objeto) e decide pelo `StatusProcessamento`.
pub(super) fn ler(corpo: &Value) -> Resposta {
    ler_com(corpo, lote)
}

/// Le a resposta de `GET /DFe/PrimeiroNSU/{data}`: o mesmo `StatusProcessamento`, e no lugar do lote o `PrimeiroNSU`
/// (inteiro, ou texto so' de algarismos, maior que zero).
pub(super) fn ler_primeiro(corpo: &Value) -> Resposta {
    ler_com(corpo, |c| {
        match campo(c, &["PrimeiroNSU", "primeiroNSU", "primeiroNsu"]) {
            Some(Value::Number(n)) => n.as_u64().filter(|n| *n > 0).map_or_else(
                || Corpo::Ilegivel("PrimeiroNSU invalido".into()),
                Corpo::Primeiro,
            ),
            Some(Value::String(s)) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => {
                s.parse().ok().filter(|n| *n > 0).map_or_else(
                    || Corpo::Ilegivel("PrimeiroNSU invalido".into()),
                    Corpo::Primeiro,
                )
            }
            _ => Corpo::Ilegivel("DOCUMENTOS_LOCALIZADOS sem PrimeiroNSU".into()),
        }
    })
}

fn ler_com(corpo: &Value, localizados: impl Fn(&Value) -> Corpo) -> Resposta {
    let (erros, alertas) = mensagens(corpo);
    let tipo_consulta = texto(corpo, &["TipoConsulta", "tipoConsulta"]);
    let status = texto(corpo, &["StatusProcessamento", "statusProcessamento"]).to_ascii_uppercase();
    let c = match status.as_str() {
        "DOCUMENTOS_LOCALIZADOS" => localizados(corpo),
        "NENHUM_DOCUMENTO_LOCALIZADO" => nenhum(&erros),
        "REJEICAO" => recusa(&erros),
        "" if !erros.is_empty() => recusa(&erros),
        "" => Corpo::Ilegivel("resposta sem StatusProcessamento".into()),
        outro => Corpo::Ilegivel(format!(
            "StatusProcessamento desconhecido: {}",
            outro.chars().take(40).collect::<String>()
        )),
    };
    Resposta {
        corpo: c,
        erros,
        alertas,
        tipo_consulta,
    }
}

fn nenhum(erros: &[Mensagem]) -> Corpo {
    Corpo::Nenhum {
        codigo: erros
            .first()
            .map(|e| e.codigo.trim().to_string())
            .unwrap_or_default(),
    }
}

/// `REJEICAO`: o 404 "nenhum documento" tambem pode vir assim, com o codigo; o certificado e' dito como tal.
fn recusa(erros: &[Mensagem]) -> Corpo {
    if tem_codigo(erros, &CODIGOS_NENHUM_DOCUMENTO) {
        nenhum(erros)
    } else if tem_codigo(erros, &CODIGOS_CERTIFICADO) {
        Corpo::Certificado
    } else {
        Corpo::Rejeitada
    }
}

fn lote(corpo: &Value) -> Corpo {
    let Some(Value::Array(itens)) = campo(corpo, &["LoteDFe", "loteDFe"]) else {
        return Corpo::Ilegivel("DOCUMENTOS_LOCALIZADOS sem LoteDFe".into());
    };
    if itens.is_empty() {
        return Corpo::Ilegivel("DOCUMENTOS_LOCALIZADOS com o lote vazio".into());
    }
    let lidos: Vec<ItemAdn> = itens.iter().filter_map(item).collect();
    if lidos.len() != itens.len() {
        // item sem NSU: nao ha como seguir a sequencia; nada anda
        return Corpo::Ilegivel("item do lote sem NSU valido".into());
    }
    Corpo::Localizados(lidos)
}
