// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Excecao 4 da UB56-10 e da UB56-20 (NT 2025.002 v1.60): com o emitente no CRT 2 (Simples, excesso de sublimite) sem
//! `tpRegimeIBSCBS`, a aliquota da CBS da lei nao se aplica. A montagem segue conferindo o `gCBS` zerado da tabela da
//! secao 2.3 da NT 2026.005, e o IBS segue pela UB18-10/UB37-10 (a excecao e' so' da CBS).

use rustnf::nfe::montagem::{montar, nota_de_json};
use rustnf::reforma::calculo::{ibscbs_do_item, EntradaItem};
use serde_json::{json, Value};

fn item(data: &str, cbs: &str, ibs_uf: &str, crt2: Option<bool>) -> Value {
    let mut v = json!({"cst": "000", "cclass_trib": "000001", "vbc": "100", "data": data,
                       "aliquotas": {"ibs_uf": ibs_uf, "ibs_mun": "0", "cbs": cbs}});
    if let Some(b) = crt2 {
        v["crt2_sem_regime"] = json!(b);
    }
    v
}

fn regra(v: &Value) -> Option<String> {
    EntradaItem::de_json(v)
        .and_then(|e| ibscbs_do_item(&e))
        .err()
        .map(|e| e.regra)
}

#[test]
fn a_cbs_da_lei_nao_se_aplica_ao_crt2_sem_regime_desde_a_v1_60() {
    // 2026, producao, v1.60 desde 14/12: pCBS zero sem o gCBSSN passa no CRT 2 sem regime
    assert_eq!(regra(&item("2026-12-16", "0", "0.1", Some(true))), None);
    // qualquer outro emitente segue preso aos 0,9%
    assert_eq!(
        regra(&item("2026-12-16", "0", "0.1", Some(false))).as_deref(),
        Some("UB56-10/1037")
    );
    // antes da v1.60 a excecao nao existia (v1.53 sem ela)
    assert_eq!(
        regra(&item("2026-12-10", "0", "0.1", Some(true))).as_deref(),
        Some("UB56-10/1037")
    );
    // 2027: a UB56-20 tambem tem a excecao 4
    let mut v = item("2027-03-25", "0", "0.1", Some(true));
    v["publicadas"] = json!({"2027": {"cbs_referencia": "10.5"}});
    v["aliquotas"]["ibs_uf"] = json!("0.05");
    v["aliquotas"]["ibs_mun"] = json!("0.05");
    assert_eq!(regra(&v), None);
    v["crt2_sem_regime"] = json!(false);
    assert_eq!(regra(&v).as_deref(), Some("UB56-20/1037"));
}

#[test]
fn o_ibs_do_crt2_sem_regime_segue_a_lei() {
    assert_eq!(
        regra(&item("2026-12-16", "0", "0", Some(true))).as_deref(),
        Some("UB18-10/1026")
    );
}

/// O caso `crt2_sem_regime_cbssn` do `nfe_montar_sn.json`, na data da v1.60.
fn nota_crt2(cbs: &str, com_cbssn: bool) -> Value {
    let p =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfe_montar_sn.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut n = c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == "crt2_sem_regime_cbssn")
        .unwrap()["entrada"]
        .clone();
    n["emissao"] = json!("2026-12-16T10:00:00-03:00");
    let ib = &mut n["itens"][0]["ibscbs"];
    ib["data"] = json!("2026-12-16");
    ib["aliquotas"]["cbs"] = json!(cbs);
    if !com_cbssn {
        ib.as_object_mut().unwrap().remove("trib_sn");
    }
    n
}

#[test]
fn a_montagem_leva_a_excecao_do_emitente_ao_item() {
    let monta = |v: &Value| nota_de_json(v).and_then(|n| montar(&n)).map(|_| ());
    // com o gCBSSN ja' passava (pCBS zero pelo gTribSN); sem ele, a UB56-10 recusava o pCBS zero que a NT 2026.005 pede
    monta(&nota_crt2("0", true)).unwrap();
    monta(&nota_crt2("0", false)).unwrap_or_else(|e| panic!("{e} [{}]", e.campo));
    // o item pode dizer o contrario do emitente
    let mut n = nota_crt2("0", false);
    n["itens"][0]["ibscbs"]["crt2_sem_regime"] = json!(false);
    assert!(monta(&n).unwrap_err().to_string().contains("UB56-10"));
    // com tpRegimeIBSCBS 1 (regime regular) a CBS e' a da lei
    let mut n = nota_crt2("0", false);
    n["emit"]["tp_regime_ibscbs"] = json!(1);
    assert!(monta(&n).unwrap_err().to_string().contains("UB56-10"));
    // pCBS diferente de zero: a tabela da NT 2026.005 manda o gCBS zerado
    let e = monta(&nota_crt2("0.9", true)).unwrap_err();
    assert_eq!(e.campo, "gIBSCBS/gCBS", "{e}");
}
