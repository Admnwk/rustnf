// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! IBS/CBS do item com o `gRedBC` (UB16a-c), o `indTransicao408` (UB56a) e a excecao 1 da UB120-20 (bem movel usado),
//! NT 2025.002 v1.60 e v1.61, e a reducao da base da venda de bem de capital usado pelo art. 406 da LC 214/2025:
//! `tests/casos/reforma_gredbc.json`.

use rustnf::reforma::calculo::{ibscbs_do_item, red_bc_art406, EntradaItem};
use serde_json::{json, Value};

fn casos() -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/reforma_gredbc.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// CBS de 2027: referencia 10,5 publicada no caso (CBS 10,4, art. 347 da LC 214/2025).
fn pub_2027() -> Value {
    json!({"2027": {"cbs_referencia": "10.5"}})
}

fn f2(c: i64) -> String {
    let s = if c < 0 { "-" } else { "" };
    format!("{s}{}.{:02}", c.abs() / 100, c.abs() % 100)
}

#[test]
fn contrato_do_item() {
    let cs = casos();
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
                assert_eq!(f2(it.ibs_uf.v), c["v_ibs_uf"].as_str().unwrap(), "{c}");
                assert_eq!(f2(it.ibs_mun.v), c["v_ibs_mun"].as_str().unwrap(), "{c}");
                assert_eq!(json!(it.grupo), c["grupo"], "{c}");
                let b = |k: &str| c[k].as_bool().unwrap_or(false);
                assert_eq!(it.cred_pres_suframa, b("cred_pres_suframa"), "{c}");
                assert_eq!(it.cred_pres_bem_movel, b("cred_pres_bem_movel"), "{c}");
                assert_eq!(it.tem_red_bc, b("tem_red_bc"), "{c}");
                assert_eq!(it.ind_transicao_408, b("ind_transicao_408"), "{c}");
            }
        }
    }
    assert_eq!(lista.len(), 20);
}

/// O vRedBC sai do vBC so' na conta do tributo: o vBC do XML fica cheio e o IBS usa o vRedBCIBS, a CBS o vRedBCCBS.
#[test]
fn a_reducao_sai_so_da_conta_do_tributo() {
    let e = json!({"cst": "000", "cclass_trib": "000001", "vbc": "1000", "data": "2027-03-25",
                   "red_bc": {"ibs": "400", "cbs": "600"}, "publicadas": pub_2027()});
    let it = ibscbs_do_item(&EntradaItem::de_json(&e).unwrap()).unwrap();
    assert_eq!(it.vbc, 100_000);
    assert_eq!(
        (it.v_red_bc_ibs, it.v_red_bc_cbs),
        (Some(40_000), Some(60_000))
    );
    assert!(it.xml().contains(
        "<vBC>1000.00</vBC><gRedBC><vRedBCIBS>400.00</vRedBCIBS><vRedBCCBS>600.00</vRedBCCBS></gRedBC><gIBSUF>"
    ));
    // so' a CBS reduz: o IBS conta o vBC cheio e o vRedBCIBS nao sai
    let e = json!({"cst": "000", "cclass_trib": "000001", "vbc": "1000", "data": "2027-03-25",
                   "red_bc": {"cbs": "600"}, "publicadas": pub_2027()});
    let it = ibscbs_do_item(&EntradaItem::de_json(&e).unwrap()).unwrap();
    assert_eq!((it.v_red_bc_ibs, it.ibs_uf.v), (None, 50));
    assert!(!it.xml().contains("vRedBCIBS"));
}

/// A tag do art. 408 sai logo depois do pCBS (XSD PL_010i) e so' ela aceita o pCBS zero na NF-e normal de 2027.
#[test]
fn transicao_408_libera_o_pcbs_zero() {
    let mut e = json!({"cst": "000", "cclass_trib": "000001", "vbc": "100", "data": "2027-03-25",
                       "aliquotas": {"ibs_uf": "0.05", "ibs_mun": "0.05", "cbs": "0"}, "fin_nfe": 1,
                       "publicadas": pub_2027()});
    let r = ibscbs_do_item(&EntradaItem::de_json(&e).unwrap());
    assert_eq!(r.err().map(|x| x.regra), Some("UB56-20/1037".to_string()));
    e["ind_transicao_408"] = json!(true);
    let it = ibscbs_do_item(&EntradaItem::de_json(&e).unwrap()).unwrap();
    assert!(it.xml().contains(
        "<gCBS><pCBS>0.0000</pCBS><indTransicao408>1</indTransicao408><vCBS>0.00</vCBS></gCBS>"
    ));
}

#[test]
fn contrato_red_bc_art406() {
    let cs = casos();
    let lista = cs["red_bc_art406"].as_array().unwrap();
    for c in lista {
        let e = &c["entrada"];
        let r = red_bc_art406(
            e["v_liq_aquisicao"].as_str().unwrap(),
            e["ano_aquisicao"].as_i64().unwrap() as i32,
            e["data_venda"].as_str().unwrap(),
            e["vbc"].as_str().unwrap(),
        );
        let obt = match r {
            Err(x) => json!({"erro": x.regra}),
            Ok(None) => json!({"ok": null}),
            Ok(Some(v)) => {
                let mut m = serde_json::Map::new();
                if let Some(x) = v.cbs {
                    m.insert("cbs".into(), json!(f2(x)));
                }
                if let Some(x) = v.ibs {
                    m.insert("ibs".into(), json!(f2(x)));
                }
                json!({ "ok": m })
            }
        };
        let esp = match c.get("erro") {
            Some(x) => json!({ "erro": x }),
            None => json!({"ok": c["ok"]}),
        };
        assert_eq!(obt, esp, "{c}");
    }
    assert_eq!(lista.len(), 13);
}
