// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Valores de entrada que chegam exatos ou sao recusados, nunca mudados no caminho: o numero JSON com casas decimais
//! (que o leitor de JSON entrega em ponto flutuante), o valor grande demais para o inteiro da conta e o texto livre que
//! iria para o XML.

use rustnf::nfse::base::Valor;
use rustnf::reforma::calculo::{ibscbs_do_item, EntradaItem, ItemIbsCbs};
use serde_json::{json, Value};

fn base() -> Value {
    json!({"cst": "000", "cclass_trib": "000001", "data": "2027-03-22",
           "aliquotas": {"ibs_uf": "0.05", "ibs_mun": "0.05", "cbs": "10.4"}})
}

fn item(v: &Value) -> Result<ItemIbsCbs, String> {
    EntradaItem::de_json(v)
        .and_then(|e| ibscbs_do_item(&e))
        .map_err(|e| e.to_string())
}

/// O pedido com o `vbc` escrito como numero JSON (o literal entra no texto, sem passar por `f64` aqui).
fn com_vbc(lit: &str) -> Value {
    let mut t = base().to_string();
    t.insert_str(1, &format!("\"vbc\": {lit}, "));
    serde_json::from_str(&t).unwrap()
}

/// Ate' 15 digitos significativos o numero JSON chega exato, como se viesse em texto.
#[test]
fn numero_json_ate_15_digitos_chega_exato() {
    for (lit, centavos) in [
        ("0.1", 10),
        ("10.50", 1050),
        ("100.10", 10010),
        ("1234567890123.45", 123_456_789_012_345),
        ("250", 25000),
    ] {
        assert_eq!(item(&com_vbc(lit)).unwrap().vbc, centavos, "{lit}");
    }
}

/// Com mais de 15 digitos o numero JSON ja' pode ter mudado ao ser lido: recusado, pedindo o valor em texto. Em texto, o
/// mesmo valor passa exato.
#[test]
fn numero_json_com_mais_de_15_digitos_e_recusado() {
    for lit in ["123456789012345.67", "1e300", "12345678901234567890.5"] {
        let e = item(&com_vbc(lit)).unwrap_err();
        assert!(
            e.contains("ibscbs.vbc") && e.contains("como texto"),
            "{lit}: {e}"
        );
    }
    let mut v = base();
    v["vbc"] = json!("123456789012345.67");
    assert_eq!(item(&v).unwrap().vbc, 12_345_678_901_234_567);
}

/// O mesmo vale para o numero dentro de grupos (as aliquotas informadas).
#[test]
fn numero_json_dentro_de_grupo() {
    let pedido = |cbs: &str| -> Value {
        let mut t = base()
            .to_string()
            .replace("\"cbs\":\"10.4\"", &format!("\"cbs\":{cbs}"));
        t.insert_str(1, "\"vbc\": \"100\", ");
        serde_json::from_str(&t).unwrap()
    };
    assert!(item(&pedido("10.4")).is_ok());
    let e = item(&pedido("10.4000000000000099")).unwrap_err();
    assert!(e.contains("ibscbs.aliquotas.cbs"), "{e}");
}

/// O valor da NFS-e (tipo `Valor`) segue a mesma regra.
#[test]
fn valor_da_nfse() {
    let v: Valor = serde_json::from_str("1234567890123.45").unwrap();
    assert_eq!(v.as_str(), "1234567890123.45");
    let v: Valor = serde_json::from_str("10.5").unwrap();
    assert_eq!(v.as_str(), "10.5");
    let e = serde_json::from_str::<Valor>("123456789012345.67").unwrap_err();
    assert!(e.to_string().contains("como texto"), "{e}");
    let v: Valor = serde_json::from_str("\"123456789012345.67\"").unwrap();
    assert_eq!(v.as_str(), "123456789012345.67");
}

/// Valor que nao cabe no inteiro da conta e' recusado, em vez de dar a volta e virar outro numero.
#[test]
fn valor_gigante_e_recusado() {
    for vbc in [
        "99999999999999999999",
        "92233720368547758.08",
        "-99999999999999999999",
    ] {
        let mut v = base();
        v["vbc"] = json!(vbc);
        let e = item(&v).unwrap_err();
        assert!(e.contains("fora do limite"), "{vbc}: {e}");
    }
}

/// O `competApur` do credito presumido da ZFM e' conferido (AAAA-MM) antes de ir ao XML.
#[test]
fn compet_apur_da_zfm_e_conferida() {
    let mut v = base();
    v["vbc"] = json!("100");
    v["cst"] = json!("810");
    v["cclass_trib"] = json!("810001");
    for c in ["<x>&", "2027-13", "2027/03", ""] {
        v["cred_pres_zfm"] = json!({"compet_apur": c, "tp": "1", "v": "1.00"});
        let e = item(&v).unwrap_err();
        assert!(e.contains("competApur"), "{c}: {e}");
    }
    v["cred_pres_zfm"] = json!({"compet_apur": "2027-03", "tp": "1", "v": "1.00"});
    let xml = item(&v).unwrap().xml();
    assert!(xml.contains("<competApur>2027-03</competApur>"), "{xml}");
}
