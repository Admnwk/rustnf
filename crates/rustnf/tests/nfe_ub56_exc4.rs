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
    // no lugar da UB56-10, o gCBS zerado da NT 2026.005: a marca nao libera outro pCBS
    for p in ["0.9", "5"] {
        assert_eq!(
            regra(&item("2026-12-16", p, "0.1", Some(true))).as_deref(),
            Some("gCBS/pCBS"),
            "{p}"
        );
    }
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
    v["aliquotas"]["cbs"] = json!("10.4");
    assert_eq!(regra(&v).as_deref(), Some("gCBS/pCBS"));
    v["aliquotas"]["cbs"] = json!("0");
    v["crt2_sem_regime"] = json!(false);
    assert_eq!(regra(&v).as_deref(), Some("UB56-20/1037"));
}

#[test]
fn a_marca_do_crt2_so_aceita_booleano() {
    for x in [json!(1), json!("true"), json!(0), json!("false")] {
        let mut v = item("2026-12-16", "0.9", "0.1", None);
        v["crt2_sem_regime"] = x.clone();
        let e = EntradaItem::de_json(&v).unwrap_err();
        assert_eq!(e.regra, "crt2_sem_regime", "{x}: {e}");
    }
    let mut v = item("2026-12-16", "0.9", "0.1", None);
    v["crt2_sem_regime"] = Value::Null;
    assert_eq!(regra(&v), None);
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
    // o item so' repete o emitente: contradizer ou mandar outro tipo e' recusado
    for (crt, marca, motivo) in [
        (2, json!(false), "emitente diz"),
        (3, json!(true), "emitente diz"),
        (2, json!("true"), "esperado true ou false"),
        (2, json!(1), "esperado true ou false"),
    ] {
        let mut n = nota_crt2("0", false);
        n["emit"]["crt"] = json!(crt);
        n["itens"][0]["ibscbs"]["crt2_sem_regime"] = marca.clone();
        let e = monta(&n).unwrap_err().to_string();
        assert!(
            e.contains("crt2_sem_regime") && e.contains(motivo),
            "{crt} {marca}: {e}"
        );
    }
    let mut n = nota_crt2("0", false);
    for repete in [json!(true), Value::Null] {
        n["itens"][0]["ibscbs"]["crt2_sem_regime"] = repete;
        monta(&n).unwrap();
    }
    // CRT 3 com pCBS 5 na data da v1.60: a UB56-10 segue (revisao d25db57, achado 1)
    let mut n = nota_crt2("5", false);
    n["emit"]["crt"] = json!(3);
    assert!(monta(&n)
        .unwrap_err()
        .to_string()
        .contains("UB56-10, rejeicao 1037"));
    // dhEmi antes da tabela da NT 2026.005 em producao (13/12) e o item ja' na v1.60 (14/12): sem a excecao, porque a
    // conferencia do gCBS zerado tambem nao vale; o pCBS 5 nao sai na nota
    let mut n = nota_crt2("5", false);
    n["tp_amb"] = json!(1);
    n["emissao"] = json!("2026-12-13T10:00:00-03:00");
    n["itens"][0]["ibscbs"]["data"] = json!("2026-12-14");
    assert!(monta(&n)
        .unwrap_err()
        .to_string()
        .contains("UB56-10, rejeicao 1037"));
    // com tpRegimeIBSCBS 1 (regime regular) a CBS e' a da lei
    let mut n = nota_crt2("0", false);
    n["emit"]["tp_regime_ibscbs"] = json!(1);
    assert!(monta(&n)
        .unwrap_err()
        .to_string()
        .contains("UB56-10, rejeicao 1037"));
    // pCBS diferente de zero: a tabela da NT 2026.005 manda o gCBS zerado
    let e = monta(&nota_crt2("0.9", true)).unwrap_err();
    assert!(e.to_string().contains("NT 2026.005 secao 2.3"), "{e}");
}
