// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As notas EMITIDAS dentro do servidor: o que as rotas `/notas` e `/certificado` e as ferramentas do MCP compartilham. Cada
//! metodo chama a MESMA funcao de `rustnf_app::emitidas`; nenhum usa a rede.
//!
//! Todas exigem a emissao ligada e o Bearer: a lista e' de dado de cliente.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::State;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rustnf_app::emitidas::{self, PedidoLista, PedidoMes, PedidoNumeros};
use rustnf_app::notas::PacoteMontado;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::nfe_recebidas::sem_codificacao;
use super::rotas::exigir_token;
use super::{resposta_json, Estado};
use crate::erro::{Erro, ErroHttp};

type Resposta = Result<Response, ErroHttp>;

/// O pedido que veio na query (`?mes=2026-11&por=emissao`). Parametro que o pedido nao conhece, ou repetido, e' recusado:
/// um filtro de nome errado ignorado devolveria as notas de todo mundo como se fossem as pedidas. `inteiros` sao os campos
/// numericos.
fn da_query<T: DeserializeOwned>(uri: &Uri, inteiros: &[&str]) -> Result<T, Erro> {
    let mut campos = Map::new();
    for par in uri
        .query()
        // CALADO-OK: sem query valem os padroes do pedido, e o campo obrigatorio que falta e' 400
        .unwrap_or("")
        .split('&')
        .filter(|p| !p.is_empty())
    {
        let (nome, valor) = par.split_once('=').unwrap_or((par, ""));
        let (nome, valor) = (sem_codificacao(nome), sem_codificacao(valor));
        let valor = if inteiros.contains(&nome.as_str()) {
            let n: u64 = valor
                .parse()
                .map_err(|_| Erro::Entrada(format!("{nome}: numero inteiro")))?;
            Value::from(n)
        } else {
            Value::from(valor)
        };
        if campos.insert(nome.clone(), valor).is_some() {
            return Err(Erro::Entrada(format!("{nome}: parametro repetido")));
        }
    }
    serde_json::from_value(Value::Object(campos)).map_err(|e| Erro::Entrada(da_url(&e.to_string())))
}

/// O erro da leitura dito para quem escreveu uma URL: nao ha' JSON nenhum no pedido dele.
fn da_url(erro: &str) -> String {
    [
        ("unknown field", "parametro desconhecido:"),
        ("unknown variant", "valor desconhecido:"),
        ("missing field", "falta o parametro"),
        (", expected one of ", "; use "),
        (", expected ", "; use "),
        (" or `", " ou `"),
    ]
    .iter()
    .fold(erro.to_string(), |s, (de, para)| s.replace(de, para))
}

/// Le a pasta fora da tarefa do servidor: o mes le o XML de cada nota.
async fn fora<T: Send + 'static>(
    trabalho: impl FnOnce() -> Result<T, Erro> + Send + 'static,
) -> Result<T, Erro> {
    tokio::task::spawn_blocking(trabalho)
        .await
        .map_err(|_| Erro::Interno)?
}

impl Estado {
    fn raiz_das_notas(&self) -> Result<PathBuf, Erro> {
        self.notas
            .as_ref()
            .map(|n| n.pasta().to_path_buf())
            .ok_or_else(|| {
                Erro::Uso(
                    "sem pasta de notas: configure [notas].pasta no arquivo ou RUSTNF_NOTAS_PASTA"
                        .into(),
                )
            })
    }

    /// Uma pagina das notas emitidas.
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] sem pasta de notas; os de [`emitidas::listar`].
    pub(crate) async fn listar_notas(&self, p: PedidoLista) -> Result<Value, Erro> {
        let raiz = self.raiz_das_notas()?;
        fora(move || emitidas::listar(&raiz, &p)).await
    }

    /// Os totais do mes.
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] sem pasta de notas; os de [`emitidas::totais`].
    pub(crate) async fn totais_do_mes(&self, p: PedidoMes) -> Result<Value, Erro> {
        let (raiz, em_teste) = (self.raiz_das_notas()?, self.em_teste);
        fora(move || emitidas::totais(&raiz, &p, em_teste)).await
    }

    /// O pacote do mes na memoria, com o nome do arquivo.
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] sem pasta de notas; os de [`emitidas::pacote`].
    pub(crate) async fn pacote_do_mes(
        &self,
        p: PedidoMes,
    ) -> Result<(String, PacoteMontado), Erro> {
        let (raiz, em_teste) = (self.raiz_das_notas()?, self.em_teste);
        fora(move || emitidas::pacote(&raiz, &p, em_teste)).await
    }

    /// Grava o pacote do mes na pasta de notas do servidor.
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] sem pasta de notas; os de [`emitidas::guardar_pacote`].
    pub(crate) async fn guardar_pacote(&self, p: PedidoMes) -> Result<Value, Erro> {
        let (raiz, em_teste) = (self.raiz_das_notas()?, self.em_teste);
        fora(move || emitidas::guardar_pacote(&raiz, &p, em_teste)).await
    }

    /// O proximo numero de cada modelo e os pulados.
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] sem pasta de notas; os de [`emitidas::numeros`].
    pub(crate) async fn numeros_das_notas(&self, p: PedidoNumeros) -> Result<Value, Erro> {
        let raiz = self.raiz_das_notas()?;
        let emitente = self.emitente.clone();
        let (nfe, nfce) = (self.nfe.config.clone(), self.nfce.config.clone());
        fora(move || emitidas::numeros(&raiz, &p, &emitente, &nfe, &nfce)).await
    }

    /// De quem e' o certificado do servidor, ate' quando vale e se assina hoje. Nunca leva a chave nem a senha.
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] se o servidor nao tem o certificado.
    pub(crate) fn mostrar_certificado(&self) -> Result<Value, Erro> {
        let certificado = self
            .certificado
            .as_ref()
            .ok_or_else(|| Erro::Uso("o servidor nao foi iniciado com um certificado A1".into()))?;
        let documento = [self.emitente.cnpj.as_str(), self.emitente.cpf.as_str()]
            .into_iter()
            .find(|d| !d.is_empty());
        Ok(serde_json::to_value(
            certificado.resumo_de_agora(documento),
        )?)
    }
}

pub(super) async fn listar(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    cabecalhos: HeaderMap,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let p = da_query(&uri, &["limite", "pular"])?;
    Ok(resposta_json(
        StatusCode::OK,
        &estado.listar_notas(p).await?,
    ))
}

pub(super) async fn totais(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    cabecalhos: HeaderMap,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let p = da_query(&uri, &[])?;
    Ok(resposta_json(
        StatusCode::OK,
        &estado.totais_do_mes(p).await?,
    ))
}

pub(super) async fn pacote(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    cabecalhos: HeaderMap,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let p = da_query(&uri, &[])?;
    let (nome, pacote) = estado.pacote_do_mes(p).await?;
    let anexo = HeaderValue::from_str(&format!("attachment; filename=\"{nome}\""))
        .map_err(|_| Erro::Interno)?;
    Ok((
        StatusCode::OK,
        [
            (CONTENT_TYPE, HeaderValue::from_static("application/zip")),
            (CONTENT_DISPOSITION, anexo),
        ],
        pacote.bytes,
    )
        .into_response())
}

pub(super) async fn numeros(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    cabecalhos: HeaderMap,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let p = da_query(&uri, &[])?;
    Ok(resposta_json(
        StatusCode::OK,
        &estado.numeros_das_notas(p).await?,
    ))
}

pub(super) async fn certificado(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    Ok(resposta_json(
        StatusCode::OK,
        &estado.mostrar_certificado()?,
    ))
}
