// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As rotas `/nfe/`: ler o corpo, chamar [`ServidorNfe`](super::ServidorNfe), escrever a resposta. O que a SEFAZ nao
//! autorizou volta com o JSON completo (chave, cStat, situacao na pasta) e o envelope `erro` junto, no status HTTP do erro.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rustnf_app::impresso::Impresso;
use rustnf_app::nfe::{explicar_json, ncm_do_pedido, NCM_LIMITE_MAXIMO};
use serde_json::Value;

use super::nfe::Saida;
use super::nfe_recebidas::{sem_codificacao, situacao_do_filtro, PedidoBaixar, PedidoSincronizar};
use super::rotas::{estrito, exigir_token, json_de, ler_corpo, parametro};
use super::{resposta_json, Acao, Efeito, Estado};
use crate::erro::{Erro, ErroHttp, StatusHttp};

type Resposta = Result<Response, ErroHttp>;

/// As rotas fixas de `/nfe/`: tudo o mais abaixo de `/nfe/` e' a chave de uma nota.
const FIXAS: [&str; 13] = [
    "conferir",
    "ncm",
    "explicar",
    "montar",
    "danfe",
    "emitir",
    "epec",
    "cancelar",
    "corrigir",
    "inutilizar",
    "status",
    "pendentes",
    "recebidas",
];

/// O caminho e' a consulta de uma nota (`/nfe/{chave}`)? A chave nao vai para o registro do servidor.
pub(super) fn e_consulta_de_nota(caminho: &str) -> bool {
    caminho
        .strip_prefix("/nfe/")
        .is_some_and(|resto| !resto.is_empty() && !resto.contains('/') && !FIXAS.contains(&resto))
}

/// A resposta de um efeito: o pedido que ficou aguardando e' 202 (nada foi executado); o resto, como a saida.
pub(super) fn do_efeito(e: &Efeito) -> Response {
    if e.aguardando {
        resposta_json(StatusCode::ACCEPTED, &e.saida.corpo)
    } else {
        saida(&e.saida)
    }
}

pub(super) fn saida(s: &Saida) -> Response {
    let status = s.erro.as_ref().map_or(200, StatusHttp::status_http);
    resposta_json(
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        &s.corpo_com_erro(),
    )
}

/// `?nome=true|false`; ausente = `None`.
pub(super) fn booleano(uri: &Uri, nome: &str) -> Result<Option<bool>, Erro> {
    match parametro(uri, nome) {
        None => Ok(None),
        Some("true") => Ok(Some(true)),
        Some("false") => Ok(Some(false)),
        Some(_) => Err(Erro::Entrada(format!("{nome}: use true ou false"))),
    }
}

pub(super) async fn corpo_json<T: serde::de::DeserializeOwned>(
    estado: &Estado,
    cabecalhos: &HeaderMap,
    corpo: Body,
) -> Result<T, Erro> {
    let bytes = ler_corpo(cabecalhos, corpo, estado.config.limite_corpo).await?;
    json_de(&bytes)
}

pub(super) async fn conferir(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    let mut pedido: Value = corpo_json(&estado, &cabecalhos, corpo).await?;
    let usados = estado.cliente_da_nfe(estado.autenticado(&cabecalhos), &mut pedido, 55)?;
    let mut s = estado.nfe.conferir(pedido, estrito(&uri, true)?);
    usados.acrescentar_a(&mut s.corpo);
    Ok(saida(&s))
}

pub(super) async fn montar(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    let mut pedido: Value = corpo_json(&estado, &cabecalhos, corpo).await?;
    let usados = estado.cliente_da_nfe(estado.autenticado(&cabecalhos), &mut pedido, 55)?;
    let mut v = estado.nfe.montar(pedido, estrito(&uri, true)?)?;
    usados.acrescentar_a(&mut v);
    Ok(resposta_json(StatusCode::OK, &v))
}

/// O aviso do DANFE e do DANFC-e: o corpo da resposta e' o arquivo, entao ele vai neste cabecalho.
const CABECALHO_AVISO: HeaderName = HeaderName::from_static("x-rustnf-aviso");

/// O arquivo com o tipo, o nome e, se houver, o aviso em [`CABECALHO_AVISO`].
pub(super) fn arquivo(
    impresso: Impresso,
    tipo: &'static str,
    disposicao: &'static str,
) -> Response {
    let mut r = (
        StatusCode::OK,
        [
            (CONTENT_TYPE, HeaderValue::from_static(tipo)),
            (CONTENT_DISPOSITION, HeaderValue::from_static(disposicao)),
        ],
        impresso.bytes,
    )
        .into_response();
    if let Some(a) = impresso.aviso {
        r.headers_mut()
            .insert(CABECALHO_AVISO, HeaderValue::from_static(a));
    }
    r
}

pub(super) async fn danfe(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    let canhoto = booleano(&uri, "canhoto")?;
    let cancelada = booleano(&uri, "cancelada")?.unwrap_or(false);
    let bytes = ler_corpo(&cabecalhos, corpo, estado.config.limite_corpo).await?;
    let xml = String::from_utf8(bytes)
        .map_err(|_| Erro::Entrada("o corpo deve ser o XML da NF-e (nfeProc) em UTF-8".into()))?;
    let impresso = estado.nfe.danfe(xml, canhoto, cancelada).await?;
    Ok(arquivo(
        impresso,
        "application/pdf",
        "inline; filename=\"danfe.pdf\"",
    ))
}

/// `GET /nfe/ncm?texto=&data=&limite=`: o NCM pela descricao do produto ou pelo codigo, na tabela oficial embutida;
/// sem rede e sem token.
pub(super) async fn ncm(uri: Uri) -> Resposta {
    // CALADO-OK: sem texto, ncm_do_pedido responde 400 "texto: informe palavras da descricao do produto ou o codigo"
    let texto = sem_codificacao(parametro(&uri, "texto").unwrap_or(""));
    let data = parametro(&uri, "data").map(sem_codificacao);
    let limite = match parametro(&uri, "limite") {
        None => None,
        Some(l) => Some(l.parse::<usize>().map_err(|_| {
            Erro::Entrada(format!("limite: use um numero de 1 a {NCM_LIMITE_MAXIMO}"))
        })?),
    };
    let v = ncm_do_pedido(&texto, data.as_deref(), limite)?;
    Ok(resposta_json(StatusCode::OK, &v))
}

/// `GET /nfe/explicar/{cstat}?motivo=`: o que houve com a nota e o que fazer, para um codigo de retorno da SEFAZ; sem
/// rede e sem token.
pub(super) async fn explicar(uri: Uri, Path(cstat): Path<String>) -> Resposta {
    // CALADO-OK: o motivo e' opcional; sem ele a orientacao vem so' pelo cStat
    let motivo = sem_codificacao(parametro(&uri, "motivo").unwrap_or(""));
    Ok(resposta_json(
        StatusCode::OK,
        &explicar_json(&cstat, &motivo)?,
    ))
}

async fn emitir_ou_epec(
    estado: Arc<Estado>,
    uri: Uri,
    cabecalhos: HeaderMap,
    corpo: Body,
    epec: bool,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let ctx = estado.contexto(&cabecalhos);
    let mut pedido: Value = corpo_json(&estado, &cabecalhos, corpo).await?;
    let usados = estado.cliente_da_nfe(true, &mut pedido, 55)?;
    // por padrao o campo desconhecido recusa o pedido antes de qualquer envio; `?estrito=false` o ignora
    let acao = if epec { Acao::EpecNfe } else { Acao::EmitirNfe };
    let args = serde_json::json!({"pedido": pedido, "estrito": estrito(&uri, true)?});
    let mut e = estado.efeito(&ctx, acao, args).await?;
    usados.acrescentar_a(&mut e.saida.corpo);
    Ok(do_efeito(&e))
}

pub(super) async fn emitir(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    emitir_ou_epec(estado, uri, cabecalhos, corpo, false).await
}

pub(super) async fn epec(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    emitir_ou_epec(estado, uri, cabecalhos, corpo, true).await
}

pub(super) async fn cancelar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let ctx = estado.contexto(&cabecalhos);
    let args: Value = corpo_json(&estado, &cabecalhos, corpo).await?;
    Ok(do_efeito(
        &estado.efeito(&ctx, Acao::CancelarNfe, args).await?,
    ))
}

pub(super) async fn corrigir(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let ctx = estado.contexto(&cabecalhos);
    let args: Value = corpo_json(&estado, &cabecalhos, corpo).await?;
    Ok(do_efeito(
        &estado.efeito(&ctx, Acao::CorrigirNfe, args).await?,
    ))
}

async fn entrega(estado: &Estado, cabecalhos: &HeaderMap, corpo: Body, acao: Acao) -> Resposta {
    exigir_token(estado, cabecalhos)?;
    let ctx = estado.contexto(cabecalhos);
    let args: Value = corpo_json(estado, cabecalhos, corpo).await?;
    Ok(do_efeito(&estado.efeito(&ctx, acao, args).await?))
}

pub(super) async fn entrega_comprovar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    entrega(&estado, &cabecalhos, corpo, Acao::ComprovarEntregaNfe).await
}

pub(super) async fn entrega_insucesso(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    entrega(&estado, &cabecalhos, corpo, Acao::InsucessoEntregaNfe).await
}

pub(super) async fn entrega_cancelar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    entrega(&estado, &cabecalhos, corpo, Acao::CancelarEntregaNfe).await
}

pub(super) async fn inutilizar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let ctx = estado.contexto(&cabecalhos);
    let args: Value = corpo_json(&estado, &cabecalhos, corpo).await?;
    Ok(do_efeito(
        &estado.efeito(&ctx, Acao::InutilizarNfe, args).await?,
    ))
}

pub(super) async fn consultar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    Path(chave): Path<String>,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    Ok(saida(&estado.nfe.consultar(&chave).await?))
}

pub(super) async fn status(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    cabecalhos: HeaderMap,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let svc = booleano(&uri, "svc")?.unwrap_or(false);
    Ok(saida(&estado.nfe.status(svc).await?))
}

pub(super) async fn pendentes(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    Ok(resposta_json(StatusCode::OK, &estado.nfe.pendentes()?))
}

pub(super) async fn retomar(State(estado): State<Arc<Estado>>, cabecalhos: HeaderMap) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let ctx = estado.contexto(&cabecalhos);
    let e = estado
        .efeito(&ctx, Acao::RetomarNfe, serde_json::json!({}))
        .await?;
    Ok(do_efeito(&e))
}

// ---------------------------------------------------------------------------------------- documentos recebidos

pub(super) async fn recebidas_sincronizar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    // o corpo e' opcional: sem ele vale o padrao
    let bytes = ler_corpo(&cabecalhos, corpo, estado.config.limite_corpo).await?;
    let p: PedidoSincronizar = if bytes.iter().all(u8::is_ascii_whitespace) {
        PedidoSincronizar::default()
    } else {
        json_de(&bytes)?
    };
    Ok(saida(&estado.nfe.sincronizar_recebidas(&p).await?))
}

pub(super) async fn recebidas_baixar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let ctx = estado.contexto(&cabecalhos);
    let args: Value = corpo_json(&estado, &cabecalhos, corpo).await?;
    let p: PedidoBaixar = serde_json::from_value(args.clone()).map_err(Erro::from)?;
    if p.ciencia {
        // com a ciencia e' efeito fiscal (evento 210210): pela mesma porta de todo efeito
        return Ok(do_efeito(
            &estado.efeito(&ctx, Acao::BaixarComCiencia, args).await?,
        ));
    }
    Ok(saida(&estado.nfe.baixar_recebida(&p).await?))
}

pub(super) async fn recebidas_manifestar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let ctx = estado.contexto(&cabecalhos);
    let args: Value = corpo_json(&estado, &cabecalhos, corpo).await?;
    Ok(do_efeito(
        &estado.efeito(&ctx, Acao::ManifestarRecebida, args).await?,
    ))
}

pub(super) async fn recebidas_listar(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    cabecalhos: HeaderMap,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let situacao = situacao_do_filtro(parametro(&uri, "situacao"))?;
    let v = estado.nfe.listar_recebidas(
        situacao,
        &sem_codificacao(parametro(&uri, "busca").unwrap_or("")),
    )?;
    Ok(resposta_json(StatusCode::OK, &v))
}

pub(super) async fn recebidas_cursor(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    Ok(resposta_json(
        StatusCode::OK,
        &estado.nfe.cursor_recebidas()?,
    ))
}
