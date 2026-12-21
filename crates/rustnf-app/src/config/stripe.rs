// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `[stripe]`: a ponte do pagamento no Stripe para a NFS-e (o aviso do webhook no `rustnf serve`).
//!
//! Os dois segredos (o do webhook, `whsec_...`, e a chave restrita da API, `rk_...`) NUNCA ficam no arquivo: vem do
//! ambiente ou do cofre, como a senha do certificado. Sem `modo`, a ponte fica desligada.
//!
//! ```toml
//! [stripe]
//! modo = "aguardar"              # o pedido espera a confirmacao de uma pessoa; "emitir" emite na hora
//! servico_padrao = "consultoria" # quando o Stripe nao diz o servico (metadata rustnf_servico)
//!
//! [stripe.base.valores.total]    # o que todo pedido leva alem do pagamento
//! percentual_sn = "4.50"
//! ```

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::ErroConfig;
use crate::stripe::nfse::Regras;

/// O que fazer com a venda paga que vira pedido completo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoStripe {
    /// Vira pedido aguardando a confirmacao de uma pessoa (o padrao recomendado).
    Aguardar,
    /// Emite na hora, dentro dos `[limites]`.
    Emitir,
}

/// `[stripe]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stripe {
    /// `aguardar`, `emitir` ou vazio (a ponte desligada).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub modo: String,
    /// O codigo do cadastro de servicos quando o Stripe nao diz. Vazio = nenhum.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub servico_padrao: String,
    /// A `key` do campo do Checkout com o CPF/CNPJ. Vazio = `cpfcnpj`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub campo_documento: String,
    /// A versao da API do Stripe (`Stripe-Version`). Vazio = a da conta.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub versao_api: String,
    /// O que todo pedido leva alem do pagamento (`[stripe.base]`). Nunca quem recebe, o servico, o valor, o numero ou a
    /// serie.
    #[serde(skip_serializing_if = "base_vazia")]
    pub base: Value,
}

fn base_vazia(v: &Value) -> bool {
    v.is_null() || v.as_object().is_some_and(Map::is_empty)
}

impl Stripe {
    /// A secao esta como o padrao (desligada e vazia)?
    #[must_use]
    pub fn e_padrao(&self) -> bool {
        self.modo.is_empty()
            && self.servico_padrao.is_empty()
            && self.campo_documento.is_empty()
            && self.versao_api.is_empty()
            && base_vazia(&self.base)
    }

    /// O modo; `None` = a ponte desligada.
    #[must_use]
    pub fn modo(&self) -> Option<ModoStripe> {
        match self.modo.trim() {
            "aguardar" => Some(ModoStripe::Aguardar),
            "emitir" => Some(ModoStripe::Emitir),
            _ => None,
        }
    }

    /// As regras que transformam a sessao paga em pedido, com o emitente em `producao` ou nao.
    #[must_use]
    pub fn regras(&self, producao: bool) -> Regras {
        let mut r = Regras::nova(producao);
        if !self.campo_documento.trim().is_empty() {
            r.campo_documento = self.campo_documento.trim().to_string();
        }
        r.servico_padrao = Some(self.servico_padrao.trim().to_string()).filter(|s| !s.is_empty());
        if !base_vazia(&self.base) {
            r.base = self.base.clone();
        }
        r
    }

    /// A versao da API configurada, se houver.
    #[must_use]
    pub fn versao(&self) -> Option<String> {
        Some(self.versao_api.trim().to_string()).filter(|v| !v.is_empty())
    }
}

fn invalido(campo: &str, motivo: &str) -> ErroConfig {
    ErroConfig::invalido("stripe", campo, motivo)
}

/// Confere `[stripe]`.
pub(super) fn validar(s: &Stripe) -> Result<(), ErroConfig> {
    if !s.modo.trim().is_empty() && s.modo().is_none() {
        return Err(invalido("modo", "aguardar ou emitir"));
    }
    let campo = s.campo_documento.trim();
    if !campo.is_empty()
        && !(campo.len() <= 200 && campo.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err(invalido(
            "campo_documento",
            "so' letras e digitos, como o Stripe aceita na key do campo do Checkout (o padrao e' cpfcnpj)",
        ));
    }
    let versao = s.versao_api.trim();
    if !versao.is_empty() && !(versao.len() <= 64 && versao.bytes().all(|b| b.is_ascii_graphic())) {
        return Err(invalido(
            "versao_api",
            "a versao da API do Stripe, sem espacos (por exemplo 2026-12-16.nome)",
        ));
    }
    if !s.base.is_null() {
        let mut r = Regras::nova(false);
        r.base = s.base.clone();
        r.conferir().map_err(|m| invalido("base", &m))?;
    }
    Ok(())
}
