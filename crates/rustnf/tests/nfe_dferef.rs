// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Varios `DFeReferenciado` no item e o `indRefPerda` (VC01-VC04 da NT 2025.002 v1.60, schema PL_010i), alem do que os
//! casos de ponta a ponta de `tests/casos/nfe_montar_dferef.json` ja' cobrem: a NFC-e, o referenciamento na nota e no
//! item ao mesmo tempo, a forma do pedido, a VC01-30 do debito 09 e a volta pela leitura. Pedidos com documentos e
//! nomes ficticios.

use rustnf::nfe::leitura::ler;
use rustnf::nfe::montagem::{
    conferir, montar, nota_de_json, nota_de_json_estrito, DfeRef, ErroMontagem,
};
use serde_json::{json, Value};

fn golden(arq: &str, nome: &str) -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos")
        .join(arq);
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == nome)
        .unwrap_or_else(|| panic!("{nome}"))["entrada"]
        .clone()
}

/// Nota de debito 07 (perda em estoque) com tres `DFeReferenciado` no 1o item e um no 2o, em 14/12/2026.
fn perda() -> Value {
    golden("nfe_montar_dferef.json", "pl010i_debito_07_varios_refs")
}

fn regra(r: Result<impl Sized, ErroMontagem>) -> (String, String) {
    match r {
        Ok(_) => ("aceito".into(), String::new()),
        Err(e) => (e.campo, e.regra),
    }
}

#[test]
fn o_pedido_aceita_o_indicador_como_numero_e_a_ocorrencia_curta() {
    let mut v = perda();
    v["itens"][0]["dfe_refs"] = json!([
        ["35261011222333000181550010000040011135724686", 1, 3],
        ["35261011222333000181550010000040021135724683"]
    ]);
    let n = nota_de_json_estrito(&v).unwrap();
    assert_eq!(
        n.itens[0].dfe_refs,
        vec![
            DfeRef {
                chave: "35261011222333000181550010000040011135724686".into(),
                n_item: Some(1),
                ind_ref_perda: Some("3".into()),
            },
            DfeRef {
                chave: "35261011222333000181550010000040021135724683".into(),
                n_item: None,
                ind_ref_perda: None,
            },
        ]
    );
    let xml = montar(&n).unwrap().xml;
    assert!(xml.contains(
        "<DFeReferenciado><chaveAcesso>35261011222333000181550010000040021135724683</chaveAcesso></DFeReferenciado>"
    ), "{xml}");
}

/// O indicador com espaco em volta sai limpo no XML (o XSD nao aceita o espaco).
#[test]
fn o_indicador_sai_sem_espaco() {
    let mut v = perda();
    v["itens"][1]["dfe_refs"] = json!([["35261011222333000181550010000040011135724686", 2, " 1 "]]);
    let xml = montar(&nota_de_json(&v).unwrap()).unwrap().xml;
    assert!(
        xml.contains("<nItem>2</nItem><indRefPerda>1</indRefPerda>"),
        "{xml}"
    );
}

/// VC02-05 (1010): referenciar na nota (NFref) e no item ao mesmo tempo, tambem pelo `dfe_refs`.
#[test]
fn nota_e_item_referenciados_ao_mesmo_tempo_pelo_dfe_refs() {
    let mut v = perda();
    v["refs_nfe"] = json!(["35261011222333000181550010000040011135724686"]);
    assert_eq!(
        regra(nota_de_json(&v).and_then(|n| montar(&n))),
        ("NFref".into(), "1010".into())
    );
}

/// VC02-04 (708): a NFC-e nao referencia documento no item, tambem pelo `dfe_refs`.
#[test]
fn nfce_com_dfe_refs_e_recusada() {
    let p =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfce_montar.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut v = c["base"].clone();
    v["itens"][0]["dfe_refs"] = json!([["35261011222333000181550010000040011135724686", 1]]);
    let e = nota_de_json(&v).and_then(|n| montar(&n)).unwrap_err();
    assert_eq!(
        (e.campo.as_str(), e.regra.as_str()),
        ("DFeReferenciado", "708"),
        "{e}"
    );
}

/// VC01-30 (1038): a nota de debito 09 (retorno por recusa parcial na entrega) exige o `DFeReferenciado` em cada item a
/// partir da 3a onda da v1.60 (producao 26/04/2027).
#[test]
fn debito_09_sem_referencia_no_item_e_1038() {
    let mut v = perda();
    v["tp_nf_debito"] = json!("09");
    v["nat_op"] = json!("RETORNO POR RECUSA PARCIAL");
    for it in v["itens"].as_array_mut().unwrap() {
        let o = it.as_object_mut().unwrap();
        o.remove("dfe_refs");
        o.insert("cfop".into(), json!("5202"));
        o["ibscbs"] = json!({"cst": "000", "cclass_trib": "000001", "vbc": "100.00", "data": "2027-04-26",
                             "tp_nf_debito": "09"});
    }
    v["emissao"] = json!("2027-04-25T10:00:00-03:00");
    let antes = conferir(&nota_de_json(&v).unwrap());
    assert!(!antes.iter().any(|x| x.starts_with("1038")), "{antes:?}");
    v["emissao"] = json!("2027-04-26T10:00:00-03:00");
    let c = conferir(&nota_de_json(&v).unwrap());
    for i in [1, 2] {
        let r = format!("1038-Rejeicao: DFeReferenciado nao informado [nItem: {i}]");
        assert!(c.contains(&r), "{c:?}");
    }
    // com a referencia no item, a 1038 some
    v["itens"][0]["dfe_ref"] = json!(["35261011222333000181550010000040011135724686", 1]);
    v["itens"][1]["dfe_ref"] = json!(["35261011222333000181550010000040011135724686", 2]);
    let c = conferir(&nota_de_json(&v).unwrap());
    assert!(!c.iter().any(|x| x.starts_with("1038")), "{c:?}");
}

/// Uma ocorrencia so' pelo `dfe_refs`, sem o indicador, em data de antes do PL_010i: e' o mesmo que o `dfe_ref` antigo.
#[test]
fn uma_ocorrencia_sem_indicador_antes_do_pl010i_monta_como_o_dfe_ref() {
    let mut v = perda();
    v["emissao"] = json!("2026-12-13T10:00:00-03:00");
    v["tp_nf_debito"] = json!("04");
    for (i, it) in v["itens"].as_array_mut().unwrap().iter_mut().enumerate() {
        it.as_object_mut().unwrap().remove("icms"); // B25-80: o debito 04 e' so' de IBS/CBS
        it["ibscbs"] = json!({"cst": "000", "cclass_trib": "000001", "vbc": "100.00", "data": "2026-12-13",
                              "tp_nf_debito": "04"});
        it["dfe_refs"] = json!([["35261011222333000181550010000040011135724686", i + 1]]);
    }
    let novo = montar(&nota_de_json(&v).unwrap()).unwrap().xml;
    for (i, it) in v["itens"].as_array_mut().unwrap().iter_mut().enumerate() {
        it.as_object_mut().unwrap().remove("dfe_refs");
        it["dfe_ref"] = json!(["35261011222333000181550010000040011135724686", i + 1]);
    }
    let antigo = montar(&nota_de_json(&v).unwrap()).unwrap().xml;
    assert_eq!(novo, antigo);
    assert!(
        novo.contains("<nItem>2</nItem></DFeReferenciado>"),
        "{novo}"
    );
    // dois, ou o indicador, na mesma data: 225 (o PL_010h nao os conhece)
    v["itens"][0]["dfe_ref"] = Value::Null;
    v["itens"][0]["dfe_refs"] = json!([["35261011222333000181550010000040011135724686", 1, "1"]]);
    assert_eq!(
        regra(nota_de_json(&v).and_then(|n| montar(&n))),
        ("indRefPerda".into(), "225".into())
    );
}

/// A leitura traz as quatro ocorrencias da nota montada, com o `indRefPerda`.
#[test]
fn a_leitura_traz_cada_ocorrencia_com_o_indicador() {
    let m = montar(&nota_de_json(&perda()).unwrap()).unwrap();
    let nfe = ler(m.xml.as_bytes()).unwrap();
    let r0 = &nfe.itens[0].dfe_referenciado;
    assert_eq!(r0.len(), 3, "{r0:?}");
    let inds: Vec<&str> = r0.iter().map(|f| f["indRefPerda"].as_str()).collect();
    assert_eq!(inds, ["3", "1", "2"]);
    assert_eq!(r0[2]["nItem"], "5");
    assert_eq!(nfe.itens[1].dfe_referenciado.len(), 1);
}

/// XSD PL_010i: ate 99 ocorrencias no item; a 100a e' recusada (o caso `dfe_refs_100` do golden).
#[test]
fn noventa_e_nove_ocorrencias_montam() {
    let mut v = perda();
    let r: Vec<Value> = (1..=99)
        .map(|i| json!(["35261011222333000181550010000040011135724686", i, "1"]))
        .collect();
    v["itens"][1]["dfe_refs"] = Value::Array(r);
    let xml = montar(&nota_de_json(&v).unwrap()).unwrap().xml;
    assert_eq!(xml.matches("<DFeReferenciado>").count(), 3 + 99);
}
