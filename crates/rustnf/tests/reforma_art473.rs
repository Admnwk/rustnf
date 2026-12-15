// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Compra governamental pelo art. 473 da LC 214/2025 na NT 2025.002 v1.60: em 2027-2028 a aliquota da lei vai toda
//! para o ente comprador (tpEnteGov 1 a 4). Uniao: IBS zero e CBS = UF + Mun + CBS (UB56-20 exc. 6, rejeicao 1037,
//! 1a onda); Estado e DF: IBS da UF = UF + Mun e municipal zero; Municipio: o contrario (UB18-20/1313 e UB37-20/1314,
//! 3a onda: homologacao 29/03/2027, producao 26/04/2027). Consorcio (5) e CGIBS (6) seguem a regra geral. Esperado
//! escrito a mao pela tabela da NT; CBS de 2027 = referencia 8,8 publicada no caso - 0,1 (art. 347).

use rustnf::reforma::calculo::{art473, ibscbs_do_item, EntradaItem, ItemIbsCbs};
use rustnf::reforma::ErroReforma;
use serde_json::{json, Value};

fn calcular(v: &Value) -> Result<ItemIbsCbs, ErroReforma> {
    ibscbs_do_item(&EntradaItem::de_json(v).unwrap())
}

/// Item CST 000 de compra governamental sem redutor; `ente` None = sem `tp_ente`; `aliq` None = aliquota da lei.
fn item(dia: &str, ente: Option<i64>, aliq: Option<(&str, &str, &str)>) -> Value {
    let (uf, mun, cbs) = aliq.unwrap_or(("0.05", "0.05", "8.7"));
    let mut cg = json!({"p_redutor": "0", "trib": {
        "ibs_uf": {"p": uf, "v": uf}, "ibs_mun": {"p": mun, "v": mun}, "cbs": {"p": cbs, "v": cbs}}});
    if let Some(e) = ente {
        cg["tp_ente"] = json!(e);
    }
    let mut v = json!({"cst": "000", "cclass_trib": "000001", "vbc": "100", "data": dia, "compra_gov": cg,
                       "publicadas": {"2027": {"cbs_referencia": "8.8"}}});
    if let Some((uf, mun, cbs)) = aliq {
        v["aliquotas"] = json!({"ibs_uf": uf, "ibs_mun": mun, "cbs": cbs});
    }
    v
}

fn aliquotas(it: &ItemIbsCbs) -> (String, String, String) {
    let t = it.tags();
    let p = |k: &str| {
        t.iter()
            .find(|(c, _)| c.ends_with(k))
            .map(|(_, x)| x.clone())
            .unwrap_or_default()
    };
    (p("/pIBSUF"), p("/pIBSMun"), p("/pCBS"))
}

fn ok(v: &Value) -> (String, String, String) {
    aliquotas(&calcular(v).unwrap_or_else(|e| panic!("{v}: {e} [{}]", e.regra)))
}

fn regra(v: &Value) -> String {
    calcular(v)
        .map(|_| "aceito".to_string())
        .unwrap_or_else(|e| e.regra)
}

/// Item de 14/12/2026: a composicao do gTribCompraGov soma o tributo de 2026 (UB82a-20).
fn item_2026(ente: Option<i64>) -> Value {
    let mut v = item("2026-12-14", ente, None);
    v["compra_gov"]["trib"] = json!({"ibs_uf": {"p": "0.1", "v": "0.1"}, "ibs_mun": {"p": "0", "v": "0"},
                                     "cbs": {"p": "0.9", "v": "0.9"}});
    v
}

fn t(uf: &str, mun: &str, cbs: &str) -> (String, String, String) {
    (uf.into(), mun.into(), cbs.into())
}

#[test]
fn a_tabela_do_art_473() {
    // (uf, mun, cbs) x10000 = 0,05 / 0,05 / 8,7
    let lei = (500, 500, 87_000);
    let ano = |a, e| art473(lei.0, lei.1, lei.2, e, a);
    assert_eq!(ano(2027, 1), (0, 0, 88_000));
    assert_eq!(ano(2027, 2), (1_000, 0, 87_000));
    assert_eq!(ano(2028, 3), (1_000, 0, 87_000));
    assert_eq!(ano(2028, 4), (0, 1_000, 87_000));
    for (a, e) in [(2027, 5), (2027, 6), (2026, 1), (2029, 1), (2029, 4)] {
        assert_eq!(ano(a, e), lei, "{a} {e}");
    }
}

#[test]
fn sem_aliquota_informada_o_calculo_leva_a_lei_ao_ente_comprador() {
    let dia = "2027-05-03";
    assert_eq!(
        ok(&item(dia, Some(1), None)),
        t("0.0000", "0.0000", "8.8000")
    );
    assert_eq!(
        ok(&item(dia, Some(2), None)),
        t("0.1000", "0.0000", "8.7000")
    );
    assert_eq!(
        ok(&item(dia, Some(3), None)),
        t("0.1000", "0.0000", "8.7000")
    );
    assert_eq!(
        ok(&item(dia, Some(4), None)),
        t("0.0000", "0.1000", "8.7000")
    );
    assert_eq!(
        ok(&item(dia, Some(5), None)),
        t("0.0500", "0.0500", "8.7000")
    );
    assert_eq!(
        ok(&item(dia, Some(6), None)),
        t("0.0500", "0.0500", "8.7000")
    );
    // 2026: a lei do ano, sem art. 473
    assert_eq!(ok(&item_2026(Some(1))), t("0.1000", "0.0000", "0.9000"));
}

#[test]
fn sem_o_ente_nada_se_aplica_e_o_item_avisa() {
    let it = calcular(&item("2027-05-03", None, None)).unwrap();
    assert_eq!(aliquotas(&it), t("0.0500", "0.0500", "8.7000"));
    assert!(
        it.avisos
            .iter()
            .any(|a| a.contains("sem compra_gov.tp_ente")),
        "{:?}",
        it.avisos
    );
    assert_eq!(it.tp_ente_gov, None);
    // informada, nao se confere nada
    let v = item("2027-05-03", None, Some(("0", "0", "8.8")));
    assert_eq!(ok(&v), t("0.0000", "0.0000", "8.8000"));
    // em 2026 nao ha aviso
    let it = calcular(&item_2026(None)).unwrap();
    assert!(it.avisos.iter().all(|a| !a.contains("tp_ente")));
}

#[test]
fn o_ente_vai_ao_item_e_fora_do_dominio_e_recusado() {
    let it = calcular(&item("2027-05-03", Some(4), None)).unwrap();
    assert_eq!(it.tp_ente_gov, Some(4));
    let mut v = item("2027-05-03", Some(1), None);
    v["compra_gov"]["tp_ente"] = json!("2");
    assert_eq!(calcular(&v).unwrap().tp_ente_gov, Some(2));
    for x in [json!(7), json!(0), json!("x"), json!(true)] {
        let mut v = item("2027-05-03", Some(1), None);
        v["compra_gov"]["tp_ente"] = x.clone();
        assert_eq!(regra(&v), "tp_ente", "{x}");
    }
}

#[test]
fn ibs_informado_conferido_pela_3a_onda() {
    let dia = "2027-05-03";
    // Uniao: IBS zero
    assert_eq!(
        ok(&item(dia, Some(1), Some(("0", "0", "8.8")))),
        t("0.0000", "0.0000", "8.8000")
    );
    assert_eq!(
        regra(&item(dia, Some(1), Some(("0.05", "0.05", "8.8")))),
        "UB18-20/1313"
    );
    assert_eq!(
        regra(&item(dia, Some(1), Some(("0", "0.05", "8.8")))),
        "UB37-20/1314"
    );
    // Estado e DF: UF + Mun na UF
    assert_eq!(
        ok(&item(dia, Some(2), Some(("0.1", "0", "8.7")))),
        t("0.1000", "0.0000", "8.7000")
    );
    assert_eq!(
        regra(&item(dia, Some(2), Some(("0.05", "0", "8.7")))),
        "UB18-20/1313"
    );
    assert_eq!(
        regra(&item(dia, Some(3), Some(("0.1", "0.05", "8.7")))),
        "UB37-20/1314"
    );
    // Municipio, 2028
    assert_eq!(
        ok(&item("2028-05-03", Some(4), Some(("0", "0.1", "8.7")))),
        t("0.0000", "0.1000", "8.7000")
    );
    assert_eq!(
        regra(&item("2028-05-03", Some(4), Some(("0.1", "0", "8.7")))),
        "UB18-20/1313"
    );
    // consorcio segue a UB18-10
    assert_eq!(
        regra(&item(dia, Some(5), Some(("0", "0", "8.8")))),
        "UB18-10/1026"
    );
    // 2029: fora do art. 473 de 2027-2028, sem regra de IBS para o ente 1 a 4
    assert_eq!(
        ok(&item("2029-05-03", Some(1), Some(("6.2", "0", "8.8")))),
        t("6.2000", "0.0000", "8.8000")
    );
    // devolucao (excecao 2): aceita a aliquota da operacao original
    let mut v = item(dia, Some(1), Some(("0.05", "0.05", "8.7")));
    v["fin_nfe"] = json!(4);
    assert_eq!(ok(&v), t("0.0500", "0.0500", "8.7000"));
}

#[test]
fn antes_da_3a_onda_o_ibs_nao_se_confere_mas_a_cbs_da_uniao_sim() {
    // producao 26/04/2027
    let v = item("2027-04-25", Some(1), Some(("0.05", "0.05", "8.8")));
    assert_eq!(ok(&v), t("0.0500", "0.0500", "8.8000"));
    let mut v = item("2027-04-26", Some(1), Some(("0.05", "0.05", "8.8")));
    assert_eq!(regra(&v), "UB18-20/1313");
    // homologacao 29/03/2027
    v["tp_amb"] = json!(2);
    v["data"] = json!("2027-03-29");
    assert_eq!(regra(&v), "UB18-20/1313");
    v["data"] = json!("2027-03-28");
    assert_eq!(regra(&v), "aceito");
    // UB56-20 exc. 6 desde a 1a onda: a CBS normal da Uniao e' recusada
    let v = item("2027-04-25", Some(1), Some(("0", "0", "8.7")));
    assert_eq!(regra(&v), "UB56-20/1037");
    let e = calcular(&v).unwrap_err();
    assert!(e.to_string().contains("exc. 6"), "{e}");
    // Estado: a CBS segue a da lei
    let v = item("2027-04-25", Some(2), Some(("0.1", "0", "8.8")));
    assert_eq!(regra(&v), "UB56-20/1037");
}

/// P3 (varredura de 15/12): o CST tributado sem `vbc` e' recusado (antes a base valia 0,00 calada).
#[test]
fn cst_tributado_sem_base_e_recusado() {
    let mut v = item("2027-05-03", None, None);
    assert!(calcular(&v).is_ok());
    v.as_object_mut().unwrap().remove("vbc");
    let e = calcular(&v).unwrap_err();
    assert_eq!(e.regra, "vbc", "{e:?}");
}
