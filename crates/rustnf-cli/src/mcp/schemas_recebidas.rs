// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `inputSchema` (JSON Schema 2020-12) das ferramentas das NFS-e recebidas.

use serde_json::{json, Value};

fn texto(descricao: &str) -> Value {
    json!({"type": "string", "description": descricao})
}

/// Schema de `sincronizar_nfse_recebidas`.
#[must_use]
pub fn sincronizacao() -> Value {
    json!({
        "type": "object",
        "properties": {
            "lotes": {"type": "integer", "minimum": 1, "maximum": 200, "description": "No maximo quantos lotes ler; padrao 20."},
            "desde": {"type": "string", "description": "AAAA-MM-DD. So' na PRIMEIRA sincronizacao: comeca no primeiro documento que o ADN gerou nessa data, sem baixar o historico de antes. Com o cursor ja andando, e' recusado (o cursor nunca volta)."}
        },
        "additionalProperties": false
    })
}

/// Schema de `listar_nfse_recebidas`.
#[must_use]
pub fn lista() -> Value {
    json!({
        "type": "object",
        "properties": {
            "papel": {
                "type": "string",
                "enum": ["emitente", "tomador", "intermediario"],
                "description": "So' as notas em que a empresa tem este papel."
            },
            "situacao": {
                "type": "string",
                "enum": ["autorizada", "cancelada", "substituida"],
                "description": "So' as notas nesta situacao."
            },
            "de": texto("So' as notas de competencia a partir deste mes, AAAA-MM (inclusive)."),
            "ate": texto("So' as notas de competencia ate este mes, AAAA-MM (inclusive)."),
            "busca": texto("So' as que casam com o texto: nome do emitente ou do tomador (sem acento), CPF/CNPJ ou chave.")
        },
        "additionalProperties": false
    })
}

/// Schema de `mostrar_nfse_recebida`.
#[must_use]
pub fn chave() -> Value {
    json!({
        "type": "object",
        "properties": {
            "chave": texto("Chave de acesso da NFS-e (50 posicoes).")
        },
        "required": ["chave"],
        "additionalProperties": false
    })
}
