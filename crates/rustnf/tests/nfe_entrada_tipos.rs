// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O pedido JSON da NF-e com campo de tipo errado ou valor obrigatorio ausente e' recusado com o nome do campo, nunca
//! trocado pelo padrao calado: `"serie": 2.0` saia na serie 0, `"orig": 1.0` na origem nacional, o pagamento sem valor
//! com `vPag` 0.00 e o item sem valor unitario com `vUnCom` 0.

use std::path::PathBuf;

use rustnf::nfe::montagem::{montar, nota_de_json};
use serde_json::{json, Value};

/// O primeiro caso do `nfe_montar.json`.
fn pedido() -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfe_montar.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    c["casos"][0]["entrada"].clone()
}

fn erro(v: &Value) -> String {
    match nota_de_json(v).and_then(|n| montar(&n)) {
        Ok(_) => String::from("(montou)"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn o_caso_base_monta() {
    assert_eq!(erro(&pedido()), "(montou)");
}

#[test]
fn inteiro_com_tipo_errado_e_recusado_com_o_nome_do_campo() {
    for (campo, valor) in [
        ("serie", json!(2.0)),
        ("serie", json!("A")),
        ("serie", json!(true)),
        ("tp_emis", json!(1.5)),
        ("mod_frete", json!("nove")),
    ] {
        let mut v = pedido();
        v[campo] = valor.clone();
        let e = erro(&v);
        assert!(
            e.contains(campo) && e.contains("inteiro"),
            "{campo}={valor}: {e}"
        );
    }
    let mut v = pedido();
    v["itens"][0]["icms"]["orig"] = json!(1.0);
    let e = erro(&v);
    assert!(e.contains("orig") && e.contains("inteiro"), "{e}");
}

#[test]
fn inteiro_em_texto_e_ausente_seguem_valendo() {
    let mut v = pedido();
    let serie = match &v["serie"] {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        outro => panic!("serie do caso: {outro}"),
    };
    v["serie"] = json!(serie);
    assert_eq!(erro(&v), "(montou)");
    v.as_object_mut().unwrap().remove("mod_frete");
    assert_eq!(erro(&v), "(montou)");
}

#[test]
fn valor_obrigatorio_ausente_e_recusado() {
    let mut v = pedido();
    v["pagamentos"][0].as_object_mut().unwrap().remove("valor");
    assert!(erro(&v).contains("valor do pagamento"), "{}", erro(&v));

    let mut v = pedido();
    v["pagamentos"][0]["valor"] = json!("");
    assert!(erro(&v).contains("valor do pagamento"), "{}", erro(&v));

    let mut v = pedido();
    v["itens"][0]
        .as_object_mut()
        .unwrap()
        .remove("valor_unitario");
    assert!(erro(&v).contains("valor_unitario"), "{}", erro(&v));

    let mut v = pedido();
    v["itens"][0].as_object_mut().unwrap().remove("quantidade");
    assert!(erro(&v).contains("quantidade"), "{}", erro(&v));
}

/// Serie e tipo de emissao fora do leiaute sao recusados antes da chave (antes a chave levava 0 e a tag o negativo).
#[test]
fn serie_e_tp_emis_fora_do_leiaute_sao_recusados() {
    for (campo, valor) in [
        ("serie", json!(-1)),
        ("serie", json!(1000)),
        ("tp_emis", json!(8)),
        ("tp_emis", json!(0)),
    ] {
        let mut v = pedido();
        v[campo] = valor.clone();
        let e = erro(&v);
        assert!(e.contains(campo), "{campo}={valor}: {e}");
    }
}
