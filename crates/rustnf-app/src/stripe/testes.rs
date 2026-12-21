// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O pedido que a ponte do Stripe monta passa pela conferencia de verdade da DPS: o cadastro de servicos, o
//! `[emitente]` e a numeracao da pasta completam, e as regras da DPS aceitam.

use serde_json::json;

use super::nfse::{self, Decisao, Regras};
use crate::cadastros::referencias::resolver_para_conferir;
use crate::cadastros::{Cadastros, IbsCbsDoServico, Modo, Servico};
use crate::config::Emitente;
use crate::nucleo;
use crate::testes_comuns::PastaTemporaria;

fn sessao_paga() -> serde_json::Value {
    json!({
        "id": "cs_test_conferir",
        "object": "checkout.session",
        "mode": "payment",
        "payment_status": "paid",
        "currency": "brl",
        "amount_total": 25000,
        "total_details": {"amount_discount": 0, "amount_shipping": 0, "amount_tax": 0},
        "livemode": false,
        "custom_fields": [{"key": "cpfcnpj", "type": "text", "text": {"value": "529.982.247-25"}}],
        "customer_details": {"name": "Cliente Teste", "email": "cliente@exemplo.com.br", "tax_ids": []},
        "line_items": {"has_more": false, "data": [
            {"price": {"metadata": {"rustnf_servico": "consultoria"}, "product": "prod_1"}}
        ]}
    })
}

#[test]
fn o_pedido_da_ponte_passa_na_conferencia_da_dps() {
    let pasta = PastaTemporaria::nova("stripe-conferir");
    Cadastros::abrir(pasta.caminho())
        .unwrap()
        .servicos()
        .gravar(
            Servico {
                codigo: "consultoria".into(),
                descricao: "Consultoria em informatica".into(),
                ctribnac: "010101".into(),
                cnbs: "123456789".into(),
                ibscbs: Some(IbsCbsDoServico {
                    cind_op: "100301".into(),
                    cst: "000".into(),
                    cclass_trib: "000001".into(),
                }),
                ..Servico::default()
            },
            Modo::Criar,
        )
        .unwrap();
    let emitente = Emitente {
        cnpj: "11222333000181".into(),
        nome: "OFICINA TESTE".into(),
        municipio: "3550308".into(),
        serie: "1".into(),
        op_simples: 3,
        regime_apuracao: 1,
        ..Emitente::default()
    };
    let mut regras = Regras::nova(false);
    regras.base = json!({"valores": {"total": {"percentual_sn": "4.50"}}});
    let Decisao::Emitir { mut pedido, .. } = nfse::pedido(&sessao_paga(), &regras) else {
        panic!("a sessao paga deveria virar pedido");
    };
    let usados = resolver_para_conferir(&mut pedido, Some(pasta.caminho()), &emitente).unwrap();
    assert_eq!(usados.servico.unwrap()["codigo"], "consultoria");
    let mut dps = nucleo::ler_dps(&pedido.to_string()).unwrap();
    nucleo::preparar_emissao(&mut dps, 2, 0);
    nucleo::conferir_dps(&dps).unwrap();
    assert_eq!(dps.tomador.as_ref().unwrap().documento, "52998224725");
    assert_eq!(dps.servico.descricao, "Consultoria em informatica");
}
