// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Varios emissores no mesmo servidor (`rustnf serve --emissores PASTA`): cada um tem o seu [`Estado`] inteiro
//! (certificado, numeracao, pasta de notas, tokens, limites e fila), atendido em `/emissores/{apelido}/...` pelas mesmas
//! rotas do servidor de um emissor so'.
//!
//! O token de um nunca abre o outro, e quem nao tem o token de um apelido recebe a MESMA resposta do apelido que nao existe:
//! a API nao diz quem sao os clientes do servidor. Quem os ve e' o token de administracao, em `GET /emissores`.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::auth::bearer;
use super::{
    openapi, recusa_da_origem, resposta_json, rotas, roteador_de, Acao, Estado, FimDasRequisicoes,
    Token,
};
use crate::erro::{Erro, ErroHttp};

/// Os emissores de um servidor.
#[derive(Default)]
pub struct Emissores {
    prontos: Vec<(String, Arc<Estado>)>,
    fora_do_ar: Vec<(String, String)>,
    administracao: Option<Token>,
    origens_permitidas: Vec<String>,
}

impl Emissores {
    /// Nenhum emissor ainda. `administracao` = o token de `GET /emissores` (sem ele a rota nao existe);
    /// `origens_permitidas` = o `Origin` aceito nas rotas que nao sao de um emissor.
    #[must_use]
    pub fn novo(administracao: Option<Token>, origens_permitidas: Vec<String>) -> Self {
        Self {
            administracao,
            origens_permitidas,
            ..Self::default()
        }
    }

    /// Um emissor que atende em `/emissores/{apelido}`.
    pub fn pronto(&mut self, apelido: &str, estado: Estado) {
        let estado = Arc::new(estado.com_apelido(apelido.to_string()));
        self.prontos.push((apelido.to_string(), estado));
    }

    /// Um emissor que nao subiu, e por que.
    pub fn fora_do_ar(&mut self, apelido: &str, motivo: String) {
        self.fora_do_ar.push((apelido.to_string(), motivo));
    }

    /// Quantos atendem.
    #[must_use]
    pub fn quantos_prontos(&self) -> usize {
        self.prontos.len()
    }

    /// Quantos nao subiram.
    #[must_use]
    pub fn quantos_fora_do_ar(&self) -> usize {
        self.fora_do_ar.len()
    }

    /// O que o servidor espera ao parar, um por emissor.
    #[must_use]
    pub fn fim_das_requisicoes(&self) -> Vec<FimDasRequisicoes> {
        self.prontos
            .iter()
            .map(|(_, e)| e.fim_das_requisicoes())
            .collect()
    }

    /// A lista de `GET /emissores`, por apelido. A validade do certificado e' a de agora, e nao a da subida.
    fn listar(&self) -> Value {
        let mut lista: Vec<(&str, Value)> = self
            .prontos
            .iter()
            .map(|(apelido, e)| {
                let v = json!({
                    "apelido": apelido,
                    "situacao": "pronto",
                    "nfe": e.nfe.pronta(),
                    "nfce": e.nfce.pronta(),
                    "certificado": e.mostrar_certificado().unwrap_or(Value::Null),
                });
                (apelido.as_str(), v)
            })
            .collect();
        lista.extend(self.fora_do_ar.iter().map(|(apelido, motivo)| {
            let v = json!({"apelido": apelido, "situacao": "fora_do_ar", "motivo": motivo});
            (apelido.as_str(), v)
        }));
        lista.sort_by_key(|(apelido, _)| *apelido);
        json!({"emissores": lista.into_iter().map(|(_, v)| v).collect::<Vec<_>>()})
    }
}

/// O estado e o roteador de cada emissor pronto.
type PorApelido = Arc<HashMap<String, (Arc<Estado>, Router)>>;

/// O roteador do servidor com varios emissores.
pub fn roteador_dos_emissores(emissores: Emissores) -> Router {
    let por_apelido: PorApelido = Arc::new(
        emissores
            .prontos
            .iter()
            .map(|(apelido, e)| (apelido.clone(), (e.clone(), roteador_de(e.clone()))))
            .collect(),
    );
    let com_administracao = emissores.administracao.is_some();
    let comum = Arc::new(emissores);
    let mut r = Router::new()
        .route("/health", get(health))
        .route("/openapi.json", get(contrato));
    if com_administracao {
        r = r.route("/emissores", get(listar));
    }
    // o `layer` so' cobre as rotas ja' registradas: cada emissor confere o `Origin` com as origens dele
    r.layer(middleware::from_fn_with_state(
        comum.clone(),
        validar_origem,
    ))
    .with_state(comum)
    .fallback(move |req: Request| despachar(por_apelido.clone(), req))
}

/// Entrega `/emissores/{apelido}/...` ao roteador do emissor, sem o prefixo, so' com um token DELE. O apelido que nao existe e
/// o token que nao confere saem pela MESMA linha: nem um cabecalho (o `Allow` do metodo errado, por exemplo) diz qual dos dois
/// foi. Vale para toda rota, inclusive as que o servidor de um emissor so' deixa livres (`/health`, `/calcular`).
async fn despachar(por_apelido: PorApelido, mut req: Request) -> Response {
    let caminho = req.uri().path();
    let alvo = caminho.strip_prefix("/emissores/").map(|resto| {
        let (apelido, _) = resto.split_once('/').unwrap_or((resto, ""));
        (apelido, &resto[apelido.len()..])
    });
    let achado = alvo.and_then(|(apelido, rota)| Some((por_apelido.get(apelido)?, rota)));
    let liberado = achado
        .filter(|((estado, _), _)| estado.autenticado(req.headers()))
        .and_then(|((_, roteador), rota)| {
            Some((roteador.clone(), uri_do_emissor(req.uri(), rota)?))
        });
    let Some((roteador, uri)) = liberado else {
        // o apelido de fora nao vai para o registro: pode ser qualquer texto
        let quem = achado
            .and_then(|((estado, _), _)| estado.apelido.as_deref())
            .unwrap_or("{apelido que nao existe}");
        if alvo.is_some() {
            eprintln!(
                "{} /emissores/{quem} 404 (sem o token do emissor)",
                req.method()
            );
        }
        return rotas::nao_encontrado().await.into_response();
    };
    *req.uri_mut() = uri;
    match roteador.oneshot(req).await {
        Ok(resposta) => resposta,
        Err(nunca) => match nunca {},
    }
}

impl Estado {
    /// Num servidor com varios emissores, o pedido so' emite em nome DESTE emissor e no ambiente dele. O pedido vence a
    /// configuracao (`prestador.documento`, `emit.documento`, `tp_amb`), e a matriz que emitisse pela filial, ou o emissor de
    /// teste em producao, numeraria na pasta dele uma serie que e' de outro. No servidor de um emissor nada muda.
    ///
    /// # Errors
    ///
    /// [`Erro::Recusa`] com o campo, antes de reservar numero e de qualquer envio.
    pub(super) fn recusar_o_de_outro_emissor(&self, acao: Acao, args: &Value) -> Result<(), Erro> {
        if self.apelido.is_none() || !acao.emite_documento() {
            return Ok(());
        }
        let config = match acao {
            Acao::EmitirNfse => {
                // `tpEmit`: quem emite a DPS pode ser o tomador (2) ou o intermediario (3)
                let quem = match numero(&args["emitente"]) {
                    Some(2) => "tomador",
                    Some(3) => "intermediario",
                    _ => "prestador",
                };
                // o ambiente da NFS-e e' sempre o do servidor
                return self.conferir_documento(&args[quem]["documento"], quem);
            }
            Acao::EmitirNfce => &self.nfce.config,
            _ => &self.nfe.config,
        };
        let pedido = &args["pedido"];
        self.conferir_documento(&pedido["emit"]["documento"], "emit")?;
        let tp_amb = &pedido["tp_amb"];
        if !vazio(tp_amb) && numero(tp_amb) != Some(u64::from(config.nfe.tp_amb())) {
            return Err(Erro::recusa(
                "tp_amb",
                "o ambiente do pedido nao e' o deste emissor: tire o tp_amb, e vale o da configuracao dele",
            ));
        }
        Ok(())
    }

    fn conferir_documento(&self, documento: &Value, quem: &str) -> Result<(), Erro> {
        let do_emissor = if self.emitente.cnpj.is_empty() {
            &self.emitente.cpf
        } else {
            &self.emitente.cnpj
        };
        let igual = match documento {
            Value::String(s) => so_alfanumericos(s) == so_alfanumericos(do_emissor),
            Value::Number(n) => n.to_string() == *do_emissor,
            _ => false,
        };
        if vazio(documento) || igual {
            return Ok(());
        }
        Err(Erro::recusa(
            format!("{quem}.documento"),
            "o CNPJ ou CPF de quem emite nao e' o deste emissor: cada empresa emite pelo apelido dela",
        ))
    }
}

/// Ausente, nulo ou em branco: a configuracao do emissor completa.
fn vazio(v: &Value) -> bool {
    v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty())
}

/// O numero, como numero ou como texto; o que nao se le e' `None`.
fn numero(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn so_alfanumericos(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// O endereco sem o prefixo do emissor, com a mesma query.
fn uri_do_emissor(uri: &Uri, rota: &str) -> Option<Uri> {
    let rota = if rota.is_empty() { "/" } else { rota };
    match uri.query() {
        Some(q) => format!("{rota}?{q}").parse().ok(),
        None => rota.parse().ok(),
    }
}

async fn health() -> Response {
    resposta_json(
        StatusCode::OK,
        &json!({"status": "ok", "versao": env!("CARGO_PKG_VERSION"), "varios_emissores": true}),
    )
}

async fn contrato() -> Response {
    resposta_json(StatusCode::OK, &openapi::documento_do_emissor(None))
}

async fn listar(State(e): State<Arc<Emissores>>, cabecalhos: HeaderMap) -> Response {
    let passa = match (&e.administracao, bearer(&cabecalhos)) {
        (Some(token), Some(apresentado)) => token.confere(apresentado),
        _ => false,
    };
    if !passa {
        return ErroHttp(Erro::NaoAutorizado).into_response();
    }
    resposta_json(StatusCode::OK, &e.listar())
}

async fn validar_origem(State(e): State<Arc<Emissores>>, req: Request, next: Next) -> Response {
    match recusa_da_origem(&req, &e.origens_permitidas) {
        Some(recusa) => recusa,
        None => next.run(req).await,
    }
}
