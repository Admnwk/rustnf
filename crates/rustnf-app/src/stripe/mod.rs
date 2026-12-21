// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A ponte do Stripe para a nota fiscal: o pagamento confirmado no Stripe vira o pedido de uma NFS-e.
//!
//! Tudo aqui e' puro (sem rede e sem relogio): quem recebe o webhook confere a assinatura com o corpo cru
//! ([`assinatura::conferir`]), le o evento ([`evento::ler`]), busca no Stripe a sessao do Checkout com os itens
//! (`expand[]=line_items.data.price.product`) e so' entao monta o pedido ([`nfse::pedido`]). O pedido sai com a chave
//! de idempotencia da sessao: o mesmo pagamento avisado de novo (o Stripe reenvia por ate' 3 dias e pode mandar dois
//! eventos para a mesma sessao) nunca vira segunda nota.
//!
//! Fontes (documentacao oficial do Stripe, lida em 20/12/2026, API 2026-12-16):
//! * assinatura: <https://docs.stripe.com/webhooks> (secao "Verify webhook signatures");
//! * eventos do Checkout e `payment_status`: <https://docs.stripe.com/checkout/fulfillment>,
//!   <https://docs.stripe.com/api/checkout/sessions/object>;
//! * campos do Checkout (`custom_fields`, ate' 3; `key` alfanumerica): <https://docs.stripe.com/api/checkout/sessions/create>;
//! * o `tax_id_collection` do Checkout nao cobre o Brasil (<https://docs.stripe.com/tax/checkout/tax-ids>): o CPF/CNPJ
//!   vem de um campo do Checkout ([`nfse::CAMPO_DOCUMENTO`]), e os `tax_ids` `br_cpf`/`br_cnpj` so' na falta dele.
//!
//! A busca da sessao com os itens fica em [`api`]; a venda paga que nao virou nota sozinha, em [`pendencias`]; os dois
//! segredos no cofre do sistema, em [`cofre`]; a configuracao, em `[stripe]` ([`crate::config::Stripe`]).

pub mod api;
pub mod assinatura;
pub mod cofre;
pub mod evento;
pub mod nfse;
pub mod pendencias;

#[cfg(test)]
mod testes;
