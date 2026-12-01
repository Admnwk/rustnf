// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O transporte Streamable HTTP (`POST /mcp`): o Bearer, os cabecalhos que espelham o corpo e a traducao do resultado
//! do nucleo em status HTTP. Pagina do transporte:
//! <https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http>.

use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use rustnf_app::trilha::Solicitante;
use serde_json::Value;

use super::nucleo::{divergencia, nao_suportada, processar, Envelope, Era, Saida, Situacao};
use super::{VERSAO_LEGADA, VERSAO_MODERNA};
use crate::erro::{Erro, ErroHttp};
use crate::http::auth::bearer;
use crate::http::{resposta_json, Estado};

/// Os cabecalhos de uma requisicao `POST /mcp`.
struct Cabecalhos<'a>(&'a HeaderMap);

fn cabecalho<'a>(h: &'a HeaderMap, nome: &str) -> Option<&'a str> {
    h.get(nome).and_then(|v| v.to_str().ok())
}

/// `Mcp-Name` pode vir em Base64 (`=?base64?...?=`) quando o valor nao cabe em ASCII simples.
fn decodificar_nome(valor: &str) -> Option<String> {
    match valor
        .strip_prefix("=?base64?")
        .and_then(|r| r.strip_suffix("?="))
    {
        Some(b64) => {
            let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
            String::from_utf8(bytes).ok()
        }
        None => Some(valor.to_string()),
    }
}

impl Envelope for Cabecalhos<'_> {
    fn transporte(&self) -> &'static str {
        "http"
    }

    fn declara_moderna(&self) -> bool {
        cabecalho(self.0, "mcp-protocol-version") == Some(VERSAO_MODERNA)
    }

    fn conferir_versao(&self, versao: &str, id: &Value) -> Result<(), Saida> {
        match cabecalho(self.0, "mcp-protocol-version") {
            None => Err(divergencia(
                id,
                "Header mismatch: MCP-Protocol-Version ausente",
            )),
            Some(c) if c != versao => Err(divergencia(
                id,
                "Header mismatch: MCP-Protocol-Version difere do _meta do corpo",
            )),
            Some(_) => Ok(()),
        }
    }

    fn conferir_metodo(
        &self,
        metodo: &str,
        params: Option<&Value>,
        id: &Value,
    ) -> Result<(), Saida> {
        if cabecalho(self.0, "mcp-method") != Some(metodo) {
            return Err(divergencia(
                id,
                "Header mismatch: Mcp-Method ausente ou difere do corpo",
            ));
        }
        if metodo == "tools/call" {
            let nome = params.and_then(|p| p.get("name")).and_then(Value::as_str);
            let enviado = cabecalho(self.0, "mcp-name").and_then(decodificar_nome);
            if nome.is_none() || enviado.as_deref() != nome {
                return Err(divergencia(
                    id,
                    "Header mismatch: Mcp-Name ausente ou difere do corpo",
                ));
            }
        }
        Ok(())
    }

    /// A revisao anterior: so' a versao do cabecalho, quando ele vem.
    fn conferir_legada(&self, _metodo: &str, id: &Value) -> Result<(), Saida> {
        match cabecalho(self.0, "mcp-protocol-version") {
            Some(v) if v == VERSAO_LEGADA => Ok(()),
            outra => Err(nao_suportada(id, outra)),
        }
    }

    fn solicitante_do_envelope(&self) -> Solicitante {
        crate::acesso::solicitante_dos(self.0)
    }

    /// Sem estado: cada requisicao e' independente.
    fn solicitante_da_sessao(&self) -> Solicitante {
        Solicitante::declarado("")
    }

    fn iniciou(&self, _cliente: Solicitante) {}

    fn recusa(&self, _era: Era, _id: &Value, erro: Erro) -> Saida {
        Saida::Recusa(erro)
    }
}

fn status(s: Situacao) -> StatusCode {
    match s {
        Situacao::Ok => StatusCode::OK,
        Situacao::Invalida => StatusCode::BAD_REQUEST,
        Situacao::Inexistente => StatusCode::NOT_FOUND,
    }
}

/// Trata uma requisicao `POST /mcp` ja com o corpo lido.
pub async fn tratar(estado: &Estado, cabecalhos: &HeaderMap, corpo: &[u8]) -> Response {
    // Bearer presente e errado e' 401; ausente so' esconde as ferramentas que pedem token.
    let mut perfil = None;
    if let Some(em) = &estado.emissao {
        if cabecalhos.contains_key(AUTHORIZATION) {
            match bearer(cabecalhos).and_then(|t| em.tokens.perfil(t)) {
                Some(p) => perfil = Some(p),
                None => return ErroHttp(Erro::NaoAutorizado).into_response(),
            }
        }
    }
    match processar(estado, &Cabecalhos(cabecalhos), corpo, perfil).await {
        Saida::Aceito => StatusCode::ACCEPTED.into_response(),
        Saida::Rpc(situacao, corpo) => resposta_json(status(situacao), &corpo),
        Saida::Recusa(e) => ErroHttp(e).into_response(),
    }
}
