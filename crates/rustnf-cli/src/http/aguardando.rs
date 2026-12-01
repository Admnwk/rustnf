// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os pedidos aguardando e o registro, por HTTP. Listar e mostrar sao do perfil `leitura` para cima; confirmar,
//! recusar e ler o registro sao so' do perfil `emitir` (o portao ja recusou os outros). Nenhuma ferramenta MCP
//! confirma ou recusa: quem confirma e' uma pessoa, aqui ou na linha de comando.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use chrono::Utc;
use rustnf_app::aguardando::Aguardando;
use rustnf_app::trilha::{self, Trilha};
use serde::Deserialize;
use serde_json::{json, Value};

use super::rotas::{json_de, ler_corpo, parametro};
use super::rotas_nfe::saida;
use super::{resposta_json, Estado};
use crate::erro::{Erro, ErroHttp};
use rustnf_app::agente::corpo_do_pedido;

type Resposta = Result<Response, ErroHttp>;

/// A linha de um pedido na lista: o essencial, sem a previa inteira.
#[must_use]
pub fn resumo(a: &Aguardando) -> Value {
    json!({
        "id": a.id,
        "acao": a.acao,
        "estado": a.estado.texto(),
        "documento": a.previa.get("documento").cloned().unwrap_or(Value::Null),
        "valor_total": a.previa.get("valor_total").cloned().unwrap_or(Value::Null),
        "ambiente": a.ambiente,
        "criado_em": a.criado_em,
        "valido_ate": a.valido_ate,
        "solicitante_declarado": a.pediu.solicitante,
    })
}

pub(super) async fn listar(State(estado): State<Arc<Estado>>, cabecalhos: HeaderMap) -> Resposta {
    let ctx = estado.contexto(&cabecalhos);
    let lista: Vec<Value> = estado.listar_aguardando(&ctx)?.iter().map(resumo).collect();
    Ok(resposta_json(StatusCode::OK, &json!({"aguardando": lista})))
}

pub(super) async fn mostrar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    Path(id): Path<String>,
) -> Resposta {
    let ctx = estado.contexto(&cabecalhos);
    let a = estado.mostrar_aguardando(&ctx, &id)?;
    Ok(resposta_json(StatusCode::OK, &corpo_do_pedido(&a)))
}

pub(super) async fn confirmar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    Path(id): Path<String>,
) -> Resposta {
    let ctx = estado.contexto(&cabecalhos);
    let (a, mut s) = estado.confirmar(&ctx, &id).await?;
    if let Some(o) = s.corpo.as_object_mut() {
        o.insert(
            "aguardando".into(),
            json!({"id": a.id, "estado": a.estado.texto()}),
        );
    }
    Ok(saida(&s))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoRecusa {
    motivo: String,
}

pub(super) async fn recusar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    Path(id): Path<String>,
    corpo: Body,
) -> Resposta {
    let ctx = estado.contexto(&cabecalhos);
    let bytes = ler_corpo(&cabecalhos, corpo, estado.config.limite_corpo).await?;
    let p: PedidoRecusa = json_de(&bytes)?;
    if p.motivo.trim().is_empty() {
        return Err(Erro::Entrada("informe o motivo da recusa".into()).into());
    }
    let a = estado.recusar_aguardando(&ctx, &id, &p.motivo)?;
    Ok(resposta_json(StatusCode::OK, &corpo_do_pedido(&a)))
}

pub(super) async fn trilha(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    _cabecalhos: HeaderMap,
) -> Resposta {
    let raiz = estado
        .raiz()
        .ok_or_else(|| Erro::Uso("o servidor nao tem pasta de notas: nao ha registro".into()))?;
    let agora = Utc::now();
    let mes = parametro(&uri, "mes");
    let linhas = Trilha::abrir(raiz).ler(mes, agora)?;
    let mes = mes.map_or_else(|| agora.format("%Y-%m").to_string(), str::to_string);
    Ok(resposta_json(
        StatusCode::OK,
        &trilha::como_json(&mes, linhas),
    ))
}
