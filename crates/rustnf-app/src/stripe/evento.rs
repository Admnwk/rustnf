// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O evento do webhook do Stripe: o que fazer com ele.
//!
//! So' a venda avulsa do Checkout (`mode` `payment`) PAGA pede nota: `checkout.session.completed` e
//! `checkout.session.async_payment_succeeded` com `payment_status` `paid`. No boleto o `completed` chega ANTES do
//! pagamento (`unpaid`), e o pago vem no `async_payment_succeeded`, ate' 1 dia util depois. Fontes:
//! <https://docs.stripe.com/checkout/fulfillment>, <https://docs.stripe.com/payments/boleto/accept-a-payment?payment-ui=checkout>,
//! <https://docs.stripe.com/api/events/object>.

use std::fmt;

use serde_json::Value;

/// O evento lido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aviso {
    /// O id do evento (`evt_...`).
    pub id: String,
    /// O tipo (`checkout.session.completed`, ...).
    pub tipo: String,
    /// `false` no modo de teste do Stripe.
    pub livemode: bool,
    /// O que fazer.
    pub acao: Acao,
}

/// O que fazer com o evento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Acao {
    /// Venda paga: buscar no Stripe a sessao do Checkout com este id, com os itens, e montar o pedido.
    BuscarSessao(String),
    /// Nao gera nota agora; o texto diz por que (vai para o registro, nunca para a SEFAZ).
    Ignorar(String),
}

/// O corpo nao e' um evento do Stripe que se leia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroEvento(&'static str);

impl fmt::Display for ErroEvento {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "evento do Stripe ilegivel: {}", self.0)
    }
}

impl std::error::Error for ErroEvento {}

const PEDEM_NOTA: [&str; 2] = [
    "checkout.session.completed",
    "checkout.session.async_payment_succeeded",
];

/// Le o evento (o corpo cru, ja com a assinatura conferida).
///
/// # Errors
///
/// [`ErroEvento`]: o corpo nao e' JSON, nao e' um `event`, nao tem `id`/`type`, ou a sessao paga nao tem `id`.
pub fn ler(corpo: &[u8]) -> Result<Aviso, ErroEvento> {
    let e: Value = serde_json::from_slice(corpo).map_err(|_| ErroEvento("o corpo nao e' JSON"))?;
    if e.get("object").and_then(Value::as_str) != Some("event") {
        return Err(ErroEvento("nao e' um objeto event"));
    }
    let id = texto(&e, "id").ok_or(ErroEvento("evento sem id"))?;
    let tipo = texto(&e, "type").ok_or(ErroEvento("evento sem type"))?;
    let livemode = e.get("livemode").and_then(Value::as_bool) == Some(true);
    let acao = if PEDEM_NOTA.contains(&tipo.as_str()) {
        let sessao = e
            .pointer("/data/object")
            .ok_or(ErroEvento("evento sem data.object"))?;
        acao_da_sessao(sessao)?
    } else {
        Acao::Ignorar(format!("o evento {tipo} nao gera nota"))
    };
    Ok(Aviso {
        id,
        tipo,
        livemode,
        acao,
    })
}

fn acao_da_sessao(s: &Value) -> Result<Acao, ErroEvento> {
    if s.get("object").and_then(Value::as_str) != Some("checkout.session") {
        return Err(ErroEvento("data.object nao e' uma checkout.session"));
    }
    let modo = s.get("mode").and_then(Value::as_str).unwrap_or("?");
    if modo != "payment" {
        return Ok(Acao::Ignorar(format!(
            "sessao do Checkout no modo {modo}: so' a venda avulsa (payment) gera nota nesta versao"
        )));
    }
    match s.get("payment_status").and_then(Value::as_str) {
        Some("paid") => {
            let id = texto(s, "id").ok_or(ErroEvento("sessao paga sem id"))?;
            Ok(Acao::BuscarSessao(id))
        }
        Some("unpaid") => Ok(Acao::Ignorar(
            "aguardando o pagamento (boleto ou Pix): a nota sai no aviso do pagamento".into(),
        )),
        outro => Ok(Acao::Ignorar(format!(
            "sessao sem pagamento a receber (payment_status {})",
            outro.unwrap_or("ausente")
        ))),
    }
}

fn texto(v: &Value, chave: &str) -> Option<String> {
    v.get(chave)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}
