// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As NFS-e RECEBIDAS dentro do servidor: o que as rotas `/recebidas` e as ferramentas do MCP compartilham. Cada metodo
//! chama a MESMA funcao de `rustnf_app::recebidas` que a linha de comando chama. So' `sincronizar` fala com o ADN, e so'
//! LE (nenhum evento e' registrado); `listar`, `mostrar` e `cursor` so' leem a pasta de notas do servidor.
//!
//! Todas exigem a emissao ligada e o Bearer, como as rotas que falam com a Sefin: a lista e' de dado de cliente.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use rustnf_app::notas::recebidas::{Papel, SituacaoRecebida};
use rustnf_app::recebidas::{self, FiltroRecebidas};
use serde::Deserialize;
use serde_json::{json, Value};

use super::nfe::Saida;
use super::nfe_recebidas::sem_codificacao;
use super::rotas::{exigir_token, json_de, ler_corpo, parametro};
use super::rotas_nfe::saida;
use super::{resposta_json, Emissao, Estado};
use crate::acesso::Perfil;
use crate::erro::{Erro, ErroHttp};

type Resposta = Result<Response, ErroHttp>;

/// As rotas fixas de `/recebidas/`: tudo o mais abaixo dela e' a chave de uma nota.
const FIXAS: [&str; 2] = ["cursor", "sincronizar"];

/// O caminho e' a consulta de uma nota (`/recebidas/{chave}`)? A chave nao vai para o registro do servidor.
pub(super) fn e_consulta_de_nota(caminho: &str) -> bool {
    caminho
        .strip_prefix("/recebidas/")
        .is_some_and(|resto| !resto.is_empty() && !resto.contains('/') && !FIXAS.contains(&resto))
}

/// `sincronizar_nfse_recebidas` / `POST /recebidas/sincronizar`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoSincronizar {
    /// No maximo quantos lotes ler; sem ele, 20.
    #[serde(default)]
    pub lotes: Option<usize>,
    /// `AAAA-MM-DD`: na primeira sincronizacao, comeca no primeiro documento gerado nessa data.
    #[serde(default)]
    pub desde: Option<String>,
}

/// O filtro de `listar_nfse_recebidas` / `GET /recebidas`: os mesmos nomes da linha de comando.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoLista {
    /// `emitente`, `tomador` ou `intermediario`.
    #[serde(default)]
    pub papel: Option<String>,
    /// `autorizada`, `cancelada` ou `substituida`.
    #[serde(default)]
    pub situacao: Option<String>,
    /// Competencia a partir deste mes, `AAAA-MM`.
    #[serde(default)]
    pub de: Option<String>,
    /// Competencia ate este mes, `AAAA-MM`.
    #[serde(default)]
    pub ate: Option<String>,
    /// Texto no nome, no CPF/CNPJ ou na chave.
    #[serde(default)]
    pub busca: String,
}

/// `mostrar_nfse_recebida`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoChave {
    /// Chave de acesso da NFS-e (50 posicoes).
    pub chave: String,
}

fn papel_do_filtro(texto: Option<&str>) -> Result<Option<Papel>, Erro> {
    match texto.filter(|t| !t.is_empty()) {
        None => Ok(None),
        Some("emitente") => Ok(Some(Papel::Emitente)),
        Some("tomador") => Ok(Some(Papel::Tomador)),
        Some("intermediario") => Ok(Some(Papel::Intermediario)),
        Some(_) => Err(Erro::Entrada(
            "papel: use emitente, tomador ou intermediario".into(),
        )),
    }
}

fn situacao_do_filtro(texto: Option<&str>) -> Result<Option<SituacaoRecebida>, Erro> {
    match texto.filter(|t| !t.is_empty()) {
        None => Ok(None),
        Some("autorizada") => Ok(Some(SituacaoRecebida::Autorizada)),
        Some("cancelada") => Ok(Some(SituacaoRecebida::Cancelada)),
        Some("substituida") => Ok(Some(SituacaoRecebida::Substituida)),
        Some(_) => Err(Erro::Entrada(
            "situacao: use autorizada, cancelada ou substituida".into(),
        )),
    }
}

impl PedidoLista {
    fn filtro(&self) -> Result<FiltroRecebidas, Erro> {
        Ok(FiltroRecebidas {
            papel: papel_do_filtro(self.papel.as_deref())?,
            situacao: situacao_do_filtro(self.situacao.as_deref())?,
            de: self.de.clone().filter(|d| !d.is_empty()),
            ate: self.ate.clone().filter(|d| !d.is_empty()),
            busca: self.busca.clone(),
        })
    }
}

impl Estado {
    fn notas_das_recebidas(&self) -> Result<&rustnf_app::notas::Notas, Erro> {
        self.notas.as_ref().ok_or_else(|| {
            Erro::Uso(
                "sem pasta de notas: configure [notas].pasta no arquivo ou RUSTNF_NOTAS_PASTA"
                    .into(),
            )
        })
    }

    /// Le do ADN o que ha de novo e grava na pasta das recebidas. Uma operacao com a Sefin por vez, como a emissao.
    ///
    /// # Errors
    ///
    /// Os de [`recebidas::sincronizar`]; sem pasta de notas, [`Erro::Uso`].
    pub(crate) async fn sincronizar_nfse_recebidas(
        &self,
        em: &Emissao,
        p: &PedidoSincronizar,
        perfil: Option<Perfil>,
    ) -> Result<Saida, Erro> {
        // o comeco da distribuicao nao volta atras: quem so' le nao o escolhe pela empresa
        if perfil == Some(Perfil::Leitura)
            && p.desde.as_deref().is_some_and(|d| !d.trim().is_empty())
        {
            return Err(Erro::SemPermissao(
                "desde: escolher onde as recebidas comecam nao tem volta, e o token de leitura nao pode; use o token de preparar ou de emitir, ou sincronize sem a data".into(),
            ));
        }
        let notas = self.notas_das_recebidas()?;
        let _vez = super::vez(&self.fila).await?;
        let s = recebidas::sincronizar_desde(
            em.emissor.as_ref(),
            notas,
            &self.emitente,
            p.lotes,
            p.desde.as_deref(),
        )
        .await?;
        Ok(Saida {
            corpo: s.para_json(),
            erro: s.erro(),
        })
    }

    /// As NFS-e recebidas da pasta, sem rede.
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] sem pasta de notas; [`Erro::Entrada`] com filtro que nao serve.
    pub(crate) fn listar_nfse_recebidas(&self, p: &PedidoLista) -> Result<Value, Erro> {
        let lista = recebidas::listar(self.notas_das_recebidas()?, &p.filtro()?)?;
        Ok(json!({"notas": serde_json::to_value(lista)?}))
    }

    /// Uma NFS-e recebida, sem rede.
    ///
    /// # Errors
    ///
    /// Os de [`recebidas::mostrar`].
    pub(crate) fn mostrar_nfse_recebida(&self, chave: &str) -> Result<Value, Erro> {
        Ok(recebidas::mostrar(self.notas_das_recebidas()?, chave)?.para_json())
    }

    /// O cursor de cada titular e ambiente, sem rede.
    ///
    /// # Errors
    ///
    /// Os de [`recebidas::cursor`].
    pub(crate) fn cursor_nfse_recebidas(&self) -> Result<Value, Erro> {
        recebidas::cursor(self.notas_das_recebidas()?)
    }
}

pub(super) async fn sincronizar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    let em = exigir_token(&estado, &cabecalhos)?;
    // o corpo e' opcional: sem ele vale o padrao
    let bytes = ler_corpo(&cabecalhos, corpo, estado.config.limite_corpo).await?;
    let p: PedidoSincronizar = if bytes.iter().all(u8::is_ascii_whitespace) {
        PedidoSincronizar::default()
    } else {
        json_de(&bytes)?
    };
    Ok(saida(
        &estado
            .sincronizar_nfse_recebidas(em, &p, estado.perfil(&cabecalhos))
            .await?,
    ))
}

pub(super) async fn listar(
    State(estado): State<Arc<Estado>>,
    uri: Uri,
    cabecalhos: HeaderMap,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let texto = |nome: &str| parametro(&uri, nome).map(sem_codificacao);
    let p = PedidoLista {
        papel: texto("papel"),
        situacao: texto("situacao"),
        de: texto("de"),
        ate: texto("ate"),
        busca: texto("busca").unwrap_or_default(),
    };
    Ok(resposta_json(
        StatusCode::OK,
        &estado.listar_nfse_recebidas(&p)?,
    ))
}

pub(super) async fn cursor(State(estado): State<Arc<Estado>>, cabecalhos: HeaderMap) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    Ok(resposta_json(
        StatusCode::OK,
        &estado.cursor_nfse_recebidas()?,
    ))
}

pub(super) async fn mostrar(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    Path(chave): Path<String>,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    Ok(resposta_json(
        StatusCode::OK,
        &estado.mostrar_nfse_recebida(&chave)?,
    ))
}
