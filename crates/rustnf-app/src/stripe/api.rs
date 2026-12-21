// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A busca da sessao do Checkout na API do Stripe, com os itens.
//!
//! O aviso do webhook nao traz os itens da compra: [`Api::sessao`] le a sessao
//! (`GET /v1/checkout/sessions/{id}`) e os itens com o produto (`GET /v1/checkout/sessions/{id}/line_items`, ate' 100,
//! `expand[]=data.price.product`) e junta os dois no formato que [`super::nfse::pedido`] le. A chave e' uma chave
//! RESTRITA do Stripe, so' de leitura das sessoes do Checkout e dos produtos; vai so' no `Authorization`. Sem
//! [`Api::nova`] com versao, vale a versao da API da conta. Redirecionamento nao e' seguido e o corpo tem teto.
//! Fontes: <https://docs.stripe.com/api/checkout/sessions/retrieve>,
//! <https://docs.stripe.com/api/checkout/sessions/line_items>, <https://docs.stripe.com/api/expanding_objects>.

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;

use crate::segredo::Segredo;

/// O endereco da API do Stripe.
pub const BASE: &str = "https://api.stripe.com";
/// O maior corpo de resposta aceito.
pub const TETO_DO_CORPO: usize = 4 << 20;
/// O tempo limite de cada chamada.
pub const TEMPO_LIMITE: Duration = Duration::from_secs(15);

/// Por que a sessao nao veio. Nenhuma variante leva a chave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroApi {
    /// Sem resposta (rede, tempo, corpo cortado) ou o Stripe sem atender (429, 5xx): tentar de novo resolve.
    Indisponivel,
    /// O Stripe recusou: a chave (401, 403) ou a sessao que nao existe para ela (404, a chave de outro modo ou de outra
    /// conta). Configuracao.
    Recusada(u16),
    /// A resposta nao e' a sessao ou a lista de itens esperada, ou passou do teto.
    Formato,
    /// O id nao tem a forma de uma sessao do Stripe: nada foi pedido.
    Id,
}

impl ErroApi {
    /// O aviso do Stripe deve ser repetido (o erro passa sozinho, ou depois de a pessoa corrigir a chave)?
    #[must_use]
    pub fn repetir(self) -> bool {
        matches!(self, Self::Indisponivel | Self::Recusada(_))
    }
}

impl fmt::Display for ErroApi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Indisponivel => f.write_str("o Stripe nao respondeu: tente de novo mais tarde"),
            Self::Recusada(401 | 403) => f.write_str(
                "o Stripe recusou a chave: confira a chave restrita (leitura das sessoes do Checkout e dos produtos)",
            ),
            Self::Recusada(404) => f.write_str(
                "o Stripe nao achou a sessao com esta chave: a chave e o webhook sao da mesma conta e do mesmo modo (teste ou producao)?",
            ),
            Self::Recusada(s) => write!(f, "o Stripe recusou o pedido (HTTP {s})"),
            Self::Formato => f.write_str("a resposta do Stripe nao e' a esperada"),
            Self::Id => f.write_str("o id da sessao nao tem a forma do Stripe"),
        }
    }
}

impl std::error::Error for ErroApi {}

/// De onde vem a sessao do Checkout com os itens (a API do Stripe, ou uma de teste).
#[async_trait]
pub trait Sessoes: Send + Sync {
    /// A sessao `id` com `line_items` (os itens, com o produto expandido).
    ///
    /// # Errors
    ///
    /// [`ErroApi`].
    async fn sessao(&self, id: &str) -> Result<Value, ErroApi>;
}

/// A API do Stripe com uma chave restrita.
pub struct Api {
    base: String,
    chave: Segredo,
    versao: Option<String>,
    tempo_limite: Duration,
}

impl fmt::Debug for Api {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Api")
            .field("base", &self.base)
            .field("chave", &self.chave)
            .field("versao", &self.versao)
            .finish()
    }
}

impl Api {
    /// A API do Stripe com a `chave` restrita e, se dada, a versao da API (`Stripe-Version`).
    #[must_use]
    pub fn nova(chave: Segredo, versao: Option<String>) -> Self {
        Self {
            base: BASE.to_string(),
            chave,
            versao: versao.filter(|v| !v.trim().is_empty()),
            tempo_limite: TEMPO_LIMITE,
        }
    }

    /// Outro endereco no lugar do [`BASE`] (os testes usam um Stripe local).
    #[must_use]
    pub fn com_base(mut self, base: &str) -> Self {
        self.base = base.trim_end_matches('/').to_string();
        self
    }

    /// Confere a chave: le uma sessao da lista (`GET /v1/checkout/sessions?limit=1`), sem mudar nada no Stripe.
    ///
    /// # Errors
    ///
    /// [`ErroApi`]: a chave recusada, o Stripe sem responder ou a resposta que nao e' uma lista.
    pub async fn testar(&self) -> Result<(), ErroApi> {
        let lista = self
            .pedir("/v1/checkout/sessions", &[("limit", "1")])
            .await?;
        objeto(&lista, "list").map(|_| ())
    }

    async fn pedir(&self, caminho: &str, consulta: &[(&str, &str)]) -> Result<Value, ErroApi> {
        // o proxy do sistema continua valendo: quem esta atras de um proxy na empresa precisa dele para sair
        let cliente = reqwest::Client::builder()
            .timeout(self.tempo_limite)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("rustnf/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| ErroApi::Indisponivel)?;
        let mut pedido = cliente
            .get(format!("{}{caminho}", self.base))
            .query(consulta)
            .bearer_auth(self.chave.expor())
            .header("Accept", "application/json");
        if let Some(v) = &self.versao {
            pedido = pedido.header("Stripe-Version", v);
        }
        let mut r = pedido.send().await.map_err(|_| ErroApi::Indisponivel)?;
        let status = r.status().as_u16();
        match status {
            200 => {}
            429 | 500..=599 => return Err(ErroApi::Indisponivel),
            _ => return Err(ErroApi::Recusada(status)),
        }
        let mut corpo = Vec::new();
        while let Some(pedaco) = r.chunk().await.map_err(|_| ErroApi::Indisponivel)? {
            if corpo.len() + pedaco.len() > TETO_DO_CORPO {
                return Err(ErroApi::Formato);
            }
            corpo.extend_from_slice(&pedaco);
        }
        serde_json::from_slice(&corpo).map_err(|_| ErroApi::Formato)
    }
}

#[async_trait]
impl Sessoes for Api {
    async fn sessao(&self, id: &str) -> Result<Value, ErroApi> {
        if !id_de_sessao(id) {
            return Err(ErroApi::Id);
        }
        let caminho = format!("/v1/checkout/sessions/{id}");
        let sessao = self.pedir(&caminho, &[]).await?;
        let itens = self
            .pedir(
                &format!("{caminho}/line_items"),
                &[("limit", "100"), ("expand[]", "data.price.product")],
            )
            .await?;
        juntar(sessao, itens)
    }
}

/// O id de uma sessao do Checkout como o Stripe o forma (`cs_test_...`, `cs_live_...`): so' letras, digitos e `_`.
fn id_de_sessao(id: &str) -> bool {
    id.starts_with("cs_")
        && id.len() <= 200
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn objeto<'a>(v: &'a Value, tipo: &str) -> Result<&'a Value, ErroApi> {
    if v.get("object").and_then(Value::as_str) == Some(tipo) {
        Ok(v)
    } else {
        Err(ErroApi::Formato)
    }
}

/// A sessao com a lista de itens em `line_items`, como a sessao lida com `expand[]=line_items`.
///
/// # Errors
///
/// [`ErroApi::Formato`] se a sessao nao e' uma `checkout.session` ou os itens nao sao uma lista.
pub fn juntar(mut sessao: Value, itens: Value) -> Result<Value, ErroApi> {
    objeto(&sessao, "checkout.session")?;
    if !objeto(&itens, "list")?
        .get("data")
        .is_some_and(Value::is_array)
    {
        return Err(ErroApi::Formato);
    }
    sessao["line_items"] = itens;
    Ok(sessao)
}
