// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O `gEstornoCred/dPerda` (UB118a) e o estorno na nota de debito 07, perda em estoque (UB116-10/1172, UB116-40/1317,
//! UB118a-10..-40/1318-1321), NT 2025.002 v1.60, schema PL_010i, alem do que os casos de ponta a ponta de
//! `tests/casos/nfe_montar_dperda.json` ja' cobrem: o contrato do calculo do item (`tests/casos/reforma_dperda.json`), o
//! pedido estrito, a NFC-e e as bordas das datas. Pedidos com documentos e nomes ficticios.

use rustnf::nfe::montagem::{conferir, montar, nota_de_json, nota_de_json_estrito};
use rustnf::reforma::calculo::{ibscbs_do_item, EntradaItem};
use serde_json::{json, Value};

fn arquivo(arq: &str) -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos")
        .join(arq);
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn golden(nome: &str) -> Value {
    arquivo("nfe_montar_dperda.json")["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == nome)
        .unwrap_or_else(|| panic!("{nome}"))["entrada"]
        .clone()
}

fn f2(c: i64) -> String {
    let s = if c < 0 { "-" } else { "" };
    format!("{s}{}.{:02}", c.abs() / 100, c.abs() % 100)
}

#[test]
fn contrato_do_item() {
    let cs = arquivo("reforma_dperda.json");
    let lista = cs["item"].as_array().unwrap();
    for c in lista {
        let r = EntradaItem::de_json(&c["entrada"]).and_then(|e| ibscbs_do_item(&e));
        match c.get("erro") {
            Some(esp) => {
                let e = r.err().unwrap_or_else(|| panic!("devia recusar: {c}"));
                assert_eq!(json!(e.regra), *esp, "{c}: {e}");
            }
            None => {
                let it = r.unwrap_or_else(|e| panic!("{c}: {e} [{}]", e.regra));
                let tags: Vec<Value> = it.tags().into_iter().map(|(k, v)| json!([k, v])).collect();
                assert_eq!(json!(tags), c["tags"], "{c}");
                assert_eq!(f2(it.v_ibs), c["v_ibs"].as_str().unwrap(), "{c}");
                assert_eq!(f2(it.v_cbs), c["v_cbs"].as_str().unwrap(), "{c}");
                assert_eq!(json!(it.grupo), c["grupo"], "{c}");
                let dp = c["entrada"]["estorno"]["d_perda"].as_str().map(str::trim);
                assert_eq!(it.d_perda.as_deref(), dp.filter(|d| !d.is_empty()), "{c}");
            }
        }
    }
    assert_eq!(lista.len(), 5);
}

/// O `dPerda` com espaco em volta sai limpo, como ultimo filho do `gEstornoCred`.
#[test]
fn a_data_sai_sem_espaco_e_por_ultimo() {
    let mut v = golden("pl010i_debito_07_d_perda");
    v["itens"][0]["ibscbs"]["estorno"]["d_perda"] = json!(" 2027-05-02 ");
    let n = nota_de_json_estrito(&v).unwrap();
    assert_eq!(
        n.itens[0].ibscbs.as_ref().unwrap().d_perda.as_deref(),
        Some("2027-05-02")
    );
    let xml = montar(&n).unwrap().xml;
    assert!(
        xml.contains("<vCBSEstCred>0.90</vCBSEstCred><dPerda>2027-05-02</dPerda></gEstornoCred>"),
        "{xml}"
    );
    assert!(conferir(&n).is_empty(), "{:?}", conferir(&n));
}

/// As bordas da UB118a-30/-40: 01/01/2027 e o proprio dia da emissao (no fuso da UF) passam; um dia antes de cada um nao.
#[test]
fn as_bordas_das_datas() {
    let base = golden("pl010i_debito_07_d_perda");
    let lista = |dp: &str| {
        let mut v = base.clone();
        v["itens"][0]["ibscbs"]["estorno"]["d_perda"] = json!(dp);
        conferir(&nota_de_json(&v).unwrap())
    };
    assert!(lista("2027-01-01").is_empty());
    assert_eq!(
        lista("2026-12-31"),
        ["1320-Rejeicao: Data da perda menor que a data permitida [nItem: 1]"]
    );
    let dia = base["emissao"].as_str().unwrap()[..10].to_string();
    assert!(lista(&dia).is_empty(), "{dia}");
    let amanha = (chrono::NaiveDate::parse_from_str(&dia, "%Y-%m-%d").unwrap()
        + chrono::Days::new(1))
    .to_string();
    assert_eq!(
        lista(&amanha),
        ["1321-Rejeicao: Data da perda maior que a data atual [nItem: 1]"]
    );
}

/// A UB116-40 (1317) aceita o item so' com o ICMS; sem estorno e sem ICMS, so' na 3a onda.
#[test]
fn perda_so_com_icms_nao_e_1317() {
    let v = golden("pl010i_debito_07_ub116_40_ub118a_10");
    let n = nota_de_json(&v).unwrap();
    let l = conferir(&n);
    assert!(
        !l.iter().any(|x| x.contains("[nItem: 3]")),
        "item 3 so' com ICMS: {l:?}"
    );
}

/// A NFC-e nao emite a nota de debito 07: o `dPerda` nela e' recusado na montagem (UB118a-20, 1319), mesmo que o XSD o
/// aceite (o `IBSCBS` da NFC-e tambem e' do tipo `TTribNFe`). O estorno sem a data segue como antes.
#[test]
fn a_nfce_nao_leva_o_d_perda() {
    let c = arquivo("nfce_montar.json");
    let mut v = c["base"].clone();
    v["emissao"] = json!("2027-05-03T10:00:00-03:00");
    v["emit"]["crt"] = json!(3);
    let it = v["itens"][0].as_object_mut().unwrap();
    it.remove("pis");
    it.remove("cofins");
    it.insert(
        "icms".into(),
        json!({"codigo": "00", "vbc": "31.80", "p_icms": "18", "v_icms": "5.72"}),
    );
    v["itens"][0]["ibscbs"] = json!({"cst": "200", "cclass_trib": "200054", "vbc": "31.80", "data": "2027-05-03",
        "aliquotas": {"ibs_uf": "0.05", "ibs_mun": "0.05", "cbs": "10.4"},
        "estorno": {"ibs": "0.10", "cbs": "0.90"}});
    let xml = montar(&nota_de_json(&v).unwrap()).unwrap().xml;
    assert!(
        xml.contains("<vCBSEstCred>0.90</vCBSEstCred></gEstornoCred>"),
        "{xml}"
    );
    v["itens"][0]["ibscbs"]["estorno"]["d_perda"] = json!("2027-05-02");
    let e = montar(&nota_de_json(&v).unwrap()).unwrap_err();
    assert_eq!(
        (e.campo.as_str(), e.regra.as_str()),
        ("dPerda", "1319"),
        "{e}"
    );
}

/// O dia que nao existe e o formato com barra sao recusados pelo pedido, com o campo `dPerda`.
#[test]
fn a_data_invalida_e_recusada_no_pedido() {
    for dp in ["2027-02-30", "02/05/2027", "2027-5-2"] {
        let mut v = golden("pl010i_debito_07_d_perda");
        v["itens"][0]["ibscbs"]["estorno"]["d_perda"] = json!(dp);
        let e = nota_de_json(&v).unwrap_err();
        assert_eq!(e.campo, "IBSCBS", "{dp}");
        assert!(e.mensagem.contains("dPerda"), "{dp}: {e}");
    }
}
