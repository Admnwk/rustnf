// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As ferramentas para ACOMPANHAR os pedidos que esperam a confirmacao de uma pessoa. Nao existe ferramenta que
//! confirme ou recuse, em perfil nenhum: quem decide e' uma pessoa, pela linha de comando ou pelo HTTP com o token de
//! emitir.

use serde::Deserialize;
use serde_json::{json, Value};

use super::ferramentas::{argumentos, resultado_estruturado, Ferramenta, Uso};
use crate::acesso::{Classe, Contexto};
use crate::erro::Erro;
use crate::http::{corpo_do_pedido, Estado};

fn sem_argumentos() -> Value {
    json!({"type": "object", "properties": {}, "additionalProperties": false})
}

fn com_id() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "O id que a ferramenta de emissao devolveu junto com a previa."}
        },
        "required": ["id"],
        "additionalProperties": false
    })
}

pub(super) const FERRAMENTAS: [Ferramenta; 2] = [
    Ferramenta {
        nome: "listar_aguardando",
        titulo: "Listar os pedidos aguardando confirmacao",
        descricao: "Lista os pedidos de emissao, cancelamento e afins que esperam a confirmacao de uma pessoa (id, acao, estado, documento, valor, validade). Estados: aguardando, executando, confirmado, recusado, expirado, falhou. Nao confirma nada: quem confirma e' uma pessoa, pelo programa.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: sem_argumentos,
    },
    Ferramenta {
        nome: "mostrar_aguardando",
        titulo: "Mostrar um pedido aguardando confirmacao",
        descricao: "Mostra um pedido pelo id: a previa, o estado e, depois da decisao da pessoa, o resultado, o motivo da recusa ou o erro. Use para acompanhar o que o programa respondeu. Nao confirma nada.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: com_id,
    },
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoId {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SemArgumentos {}

pub(super) fn rodar(
    nome: &str,
    estado: &Estado,
    ctx: &Contexto,
    args: Value,
) -> Result<Value, Erro> {
    match nome {
        "listar_aguardando" => {
            let SemArgumentos {} = argumentos(args)?;
            let lista: Vec<Value> = estado
                .listar_aguardando(ctx)?
                .iter()
                .map(crate::http::resumo_do_pedido)
                .collect();
            Ok(resultado_estruturado(json!({"aguardando": lista}), false))
        }
        "mostrar_aguardando" => {
            let p: PedidoId = argumentos(args)?;
            let a = estado.mostrar_aguardando(ctx, &p.id)?;
            Ok(resultado_estruturado(corpo_do_pedido(&a), false))
        }
        _ => Err(Erro::Interno),
    }
}
