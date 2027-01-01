// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `inputSchema` (JSON Schema 2020-12) das ferramentas das notas emitidas.

use rustnf_app::emitidas::{LIMITE_MAXIMO, LIMITE_PADRAO};
use serde_json::{json, Value};

fn texto(descricao: &str) -> Value {
    json!({"type": "string", "description": descricao})
}

/// Schema de `listar_notas`.
#[must_use]
pub fn lista() -> Value {
    json!({
        "type": "object",
        "properties": {
            "modelo": {
                "type": "string",
                "enum": ["nfse", "nfe", "nfce"],
                "description": "nfse: nota de servico; nfe: NF-e (modelo 55); nfce: NFC-e (modelo 65)."
            },
            "de": texto("So' as emitidas a partir deste dia, AAAA-MM-DD (inclusive)."),
            "ate": texto("So' as emitidas ate este dia, AAAA-MM-DD (inclusive)."),
            "situacao": {
                "type": "string",
                "enum": ["autorizada", "cancelada", "substituida", "analise_fiscal", "denegada", "pendente", "epec", "inutilizada"],
                "description": "So' as notas nesta situacao. nfse: autorizada, cancelada, substituida, analise_fiscal. nfe e nfce: autorizada, cancelada, denegada, pendente, epec, inutilizada (esta devolve as faixas de numeros)."
            },
            "busca": texto("So' as que casam com o texto: nome do cliente (sem acento), CPF/CNPJ dele, numero ou chave."),
            "limite": {"type": "integer", "minimum": 1, "maximum": LIMITE_MAXIMO, "description": format!("Quantas notas trazer; padrao {LIMITE_PADRAO}.")},
            "pular": {"type": "integer", "minimum": 0, "description": "Quantas pular do comeco, para a pagina seguinte."},
            "depois_de": {"type": "string", "description": "No lugar de pular: a chave da ultima nota da pagina anterior. A nota emitida no meio tempo nao repete nenhuma. Com situacao inutilizada, use pular: a faixa nao tem chave."}
        },
        "required": ["modelo"],
        "additionalProperties": false
    })
}

/// Schema de `totais_do_mes` e de `pacote_do_mes`.
#[must_use]
pub fn mes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "mes": texto("O mes, AAAA-MM; sem ele, o mes de hoje."),
            "por": {
                "type": "string",
                "enum": ["competencia", "emissao"],
                "description": "Por qual data a nota de servico e' do mes: competencia (o padrao, como o contador fecha) ou emissao."
            }
        },
        "additionalProperties": false
    })
}

/// Schema de `numeros_das_notas`.
#[must_use]
pub fn numeros() -> Value {
    json!({
        "type": "object",
        "properties": {
            "modelo": {
                "type": "string",
                "enum": ["nfse", "nfe", "nfce"],
                "description": "So' este modelo; sem ele, os tres."
            },
            "serie": texto("A serie; sem ela, a da configuracao de cada modelo.")
        },
        "additionalProperties": false
    })
}

/// Schema de `mostrar_certificado`: sem argumentos.
#[must_use]
pub fn nada() -> Value {
    json!({"type": "object", "properties": {}, "additionalProperties": false})
}
