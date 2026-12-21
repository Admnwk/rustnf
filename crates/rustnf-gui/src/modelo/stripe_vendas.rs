// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A aba "Vendas do Stripe" da tela Pedidos: cada venda paga no Stripe que nao virou nota sozinha, como a tela mostra (o
//! valor em reais, a hora local, os motivos e a chave para achar a venda no painel do Stripe). Sem janela. A pendencia
//! nunca traz o documento de quem comprou inteiro, e nada aqui o completa.

use chrono::FixedOffset;
use rustnf_app::stripe::nfse::PREFIXO_CHAVE;
use rustnf_app::stripe::pendencias::Pendencia;

use super::agente_pedidos::horario;
use super::mascara::decimal_para_dinheiro;

/// Uma venda que espera a pessoa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendaPendente {
    /// `stripe-<id da sessao>`: a identificacao para "Ja resolvi".
    pub chave: String,
    /// O id da sessao do Checkout (`cs_...`), o que se procura no painel do Stripe.
    pub sessao: String,
    /// Quando o aviso chegou, na hora local (`dd/mm/aaaa hh:mm`).
    pub quando: String,
    /// O valor pago (`R$ 1.500,00`), ou o aviso de que a sessao nao disse.
    pub valor: String,
    /// Por que a nota nao saiu sozinha.
    pub motivos: Vec<String>,
}

impl VendaPendente {
    /// A venda como a tela mostra, no fuso dado.
    #[must_use]
    pub fn de(p: &Pendencia, fuso: FixedOffset) -> Self {
        Self {
            chave: p.chave.clone(),
            sessao: p
                .chave
                .strip_prefix(PREFIXO_CHAVE)
                .unwrap_or(&p.chave)
                .to_string(),
            quando: horario(&p.quando, fuso),
            valor: p.valor.as_deref().map_or_else(
                || "valor não informado".to_string(),
                |v| format!("R$ {}", decimal_para_dinheiro(v)),
            ),
            motivos: p.motivos.clone(),
        }
    }
}

/// O rotulo da aba, com quantas esperam.
#[must_use]
pub fn rotulo_da_aba(quantas: usize) -> String {
    if quantas == 0 {
        "Vendas do Stripe".into()
    } else {
        format!("Vendas do Stripe ({quantas})")
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pendencia(valor: Option<&str>) -> Pendencia {
        Pendencia {
            chave: "stripe-cs_test_abc".into(),
            quando: "2026-12-21T13:05:00Z".into(),
            valor: valor.map(str::to_string),
            motivos: vec!["sem CPF/CNPJ".into()],
        }
    }

    #[test]
    fn a_venda_como_a_tela_mostra() {
        let brasilia = FixedOffset::west_opt(3 * 3600).unwrap();
        let v = VendaPendente::de(&pendencia(Some("1500.00")), brasilia);
        assert_eq!(v.sessao, "cs_test_abc");
        assert_eq!(v.chave, "stripe-cs_test_abc");
        assert_eq!(v.quando, "21/12/2026 10:05");
        assert_eq!(v.valor, "R$ 1.500,00");
        assert_eq!(v.motivos, ["sem CPF/CNPJ"]);
        let sem_valor = VendaPendente::de(&pendencia(None), brasilia);
        assert_eq!(sem_valor.valor, "valor não informado");
    }

    #[test]
    fn o_rotulo_diz_quantas_esperam() {
        assert_eq!(rotulo_da_aba(0), "Vendas do Stripe");
        assert_eq!(rotulo_da_aba(3), "Vendas do Stripe (3)");
    }
}
