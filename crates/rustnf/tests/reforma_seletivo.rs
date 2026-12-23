// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O Imposto Seletivo do item (`reforma::seletivo`): os valores de `casos/reforma_seletivo.json` foram escritos a mao das
//! formulas da NT 2026.013 v1.00 e das tabelas cClassTribIS e NCMIS do IT 2026.004 v1.00.
#![cfg(feature = "nfe")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rustnf::reforma::seletivo::{
    base_varejo, classificacao, classificacoes, csts, is_do_item, procedencia, produto,
    reducao_pequeno_produtor, regra_da_base, total_is, EntradaIS, ItemIS,
};
use serde_json::{json, Value};

fn casos() -> Value {
    let p =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/casos/reforma_seletivo.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn lista<'a>(v: &'a Value, k: &str) -> &'a Vec<Value> {
    v[k].as_array().unwrap_or_else(|| panic!("sem {k}"))
}

fn item(j: &Value, nome: &Value) -> ItemIS {
    let c = lista(j, "itens")
        .iter()
        .find(|c| &c["nome"] == nome)
        .unwrap();
    is_do_item(&EntradaIS::de_json(&c["entrada"]).unwrap()).unwrap()
}

#[test]
fn itens() {
    let j = casos();
    for c in lista(&j, "itens") {
        let it = is_do_item(&EntradaIS::de_json(&c["entrada"]).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", c["nome"]));
        assert_eq!(json!(it.tags()), c["tags"], "{}", c["nome"]);
        assert_eq!(json!(it.regra_base), c["regra_base"], "{}", c["nome"]);
    }
}

#[test]
fn erros() {
    let j = casos();
    let base = &j["erro_base"];
    is_do_item(&EntradaIS::de_json(base).unwrap()).unwrap(); // a base passa: o que recusa e' a troca
    for c in lista(&j, "erros") {
        let mut e = base.clone();
        for (k, v) in c["troca"].as_object().unwrap() {
            e[k] = v.clone();
        }
        let r =
            is_do_item(&EntradaIS::de_json(&e).unwrap()).expect_err(c["nome"].as_str().unwrap());
        assert_eq!(json!(r.regra), c["regra"], "{}: {r}", c["nome"]);
    }
}

#[test]
fn base_e_reducao() {
    let j = casos();
    for c in lista(&j, "regra_da_base") {
        let k = classificacao(c["codigo"].as_str().unwrap()).unwrap();
        let p = produto(c["ncm"].as_str().unwrap(), None, "2027-02-02", None).unwrap();
        assert_eq!(json!(regra_da_base(k, Some(p))), c["regras"], "{c}");
    }
    for c in lista(&j, "base_varejo") {
        let v = base_varejo(c[0].as_str().unwrap()).unwrap();
        assert_eq!(
            format!("{}.{:02}", v / 100, v % 100),
            c[1].as_str().unwrap(),
            "{c}"
        );
    }
    for c in lista(&j, "reducao") {
        assert_eq!(
            reducao_pequeno_produtor(c[0].as_str()).unwrap().to_string(),
            c[1].as_str().unwrap(),
            "{c}"
        );
    }
}

#[test]
fn seletor_da_tela() {
    let j = casos();
    for c in lista(&j, "classificacoes") {
        let v = classificacoes(
            c["documento"].as_str(),
            c["data"].as_str(),
            c["ncm"].as_str(),
        )
        .unwrap();
        assert_eq!(
            json!(v.iter().map(|k| &k.codigo).collect::<Vec<_>>()),
            c["codigos"],
            "{c}"
        );
    }
}

#[test]
fn total() {
    let j = casos();
    let itens: Vec<ItemIS> = lista(&j["total"], "itens")
        .iter()
        .map(|n| item(&j, n))
        .collect();
    let t = total_is(&itens.iter().collect::<Vec<_>>()).unwrap();
    assert_eq!(json!(t.tags()), json!([["ISTot/vIS", j["total"]["v_is"]]]));
    let isento = item(&j, &j["total"]["so_isento"][0]);
    assert_eq!(
        total_is(&[&isento]).unwrap().xml(),
        "<ISTot><vIS>0.00</vIS></ISTot>"
    );
    assert!(total_is(&[]).is_none());
}

#[test]
fn xml_do_item() {
    let j = casos();
    assert_eq!(
        item(&j, &json!("exportacao: imune, so' o CST e o codigo")).xml(),
        "<IS><CSTIS>410</CSTIS><cClassTribIS>410001</cClassTribIS></IS>"
    );
    assert_eq!(
        item(&j, &json!("charuto: mesmo NCM sem o destaque nao tem especifica")).xml(),
        "<IS><CSTIS>000</CSTIS><cClassTribIS>000001</cClassTribIS><gIS><vBCIS>10.01</vBCIS><pIS>37.5000</pIS>\
         <vIS>3.75</vIS></gIS></IS>"
    );
}

#[test]
fn entrada_json_recusa_o_que_nao_conhece() {
    for (v, campo) in [
        (json!({"bases": "1"}), "bases"),
        (json!({"base": true}), "base"),
        (json!([]), "entrada"),
    ] {
        assert_eq!(EntradaIS::de_json(&v).unwrap_err().regra, campo);
    }
    let mut e = casos()["erro_base"].clone();
    e["base"] = json!(1234.57);
    e["p_alcool"] = json!(5);
    assert_eq!(
        is_do_item(&EntradaIS::de_json(&e).unwrap()).unwrap().v_is,
        5185
    );
    // acento no meio de um campo recusa, nao derruba o processo
    for (campo, v) in [
        ("ncm", "2203000\u{e9}"),
        ("data", "2027-02-0\u{e9}"),
        ("cclass_trib_is", "00\u{e9}001"),
    ] {
        let mut e = casos()["erro_base"].clone();
        e[campo] = json!(v);
        assert!(
            is_do_item(&EntradaIS::de_json(&e).unwrap()).is_err(),
            "{campo}"
        );
    }
}

#[test]
fn tabela() {
    let j = casos();
    assert_eq!(json!(csts().len()), j["tabela"]["cst"]);
    assert_eq!(
        json!(classificacoes(None, None, None).unwrap().len()),
        j["tabela"]["codigos"]
    );
    assert_eq!(
        json!(procedencia().divergencias.len()),
        j["tabela"]["divergencias"]
    );
}
