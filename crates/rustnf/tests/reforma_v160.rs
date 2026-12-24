// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! NT 2025.002 v1.60 no calculo do IBS/CBS do item (producao em 14/12/2026, homologacao desde 07/12/2026): a
//! excecao 2 da UB18-10, UB37-10 e UB56-20 com a complementar, o credito 01 e o debito 04; a aliquota de 2027 aceita
//! na homologacao de 2026 (UB18-10 e UB37-10 exc. 3, UB56-10 exc. 6); e a CBS monofasica ad valorem de 2027 em diante
//! na nota que referencia NF-e de antes de 2027 (UB95a-20 e UB100-10, excecoes 1 e 2), com a ad rem da homologacao de
//! 2026 (UB95a-10 e UB100-20).

use rustnf::reforma::calculo::{ibscbs_do_item, EntradaItem, ItemIbsCbs};
use rustnf::reforma::ErroReforma;
use serde_json::{json, Value};

fn calcular(v: &Value) -> Result<ItemIbsCbs, ErroReforma> {
    ibscbs_do_item(&EntradaItem::de_json(v).unwrap())
}

/// Item CST 000 com as aliquotas informadas, no dia e ambiente dados.
fn item(dia: &str, tp_amb: i64, uf: &str, mun: &str, cbs: &str) -> Value {
    json!({
        "cst": "000", "cclass_trib": "000001", "vbc": "100.00", "data": dia, "tp_amb": tp_amb,
        "aliquotas": {"ibs_uf": uf, "ibs_mun": mun, "cbs": cbs}
    })
}

/// Os casos de janeiro e fevereiro de 2027 daqui sao os do inicio da cobranca da LC 214/2025 (1o/1/2027).
fn pela_lei(f: impl FnOnce()) {
    use rustnf::reforma::calendario::{com_inicio_fixo_em, INICIO_COBRANCA_LEI};
    com_inicio_fixo_em(INICIO_COBRANCA_LEI, f);
}

#[test]
fn complementar_credito_01_e_debito_04_dispensam_a_aliquota_da_lei_pela_v1_60() {
    for (campo, valor) in [
        ("fin_nfe", "2"),
        ("tp_nf_credito", "01"),
        ("tp_nf_debito", "04"),
    ] {
        // IBS da UF fora da lei (0,05% em 2026): recusado antes da v1.60, aceito a partir dela
        let mut v = item("2026-12-13", 1, "0.05", "0", "0.9");
        v[campo] = json!(valor);
        let e = calcular(&v).unwrap_err();
        assert_eq!(e.regra, "UB18-10/1026", "{campo} {valor}: {e}");
        v["data"] = json!("2026-12-14");
        assert!(calcular(&v).is_ok(), "{campo} {valor}");
        // homologacao: desde 07/12
        let mut v = item("2026-12-07", 2, "0.1", "0.3", "0.9");
        v[campo] = json!(valor);
        assert!(calcular(&v).is_ok(), "{campo} {valor}");
        v["data"] = json!("2026-12-06");
        assert_eq!(
            calcular(&v).unwrap_err().regra,
            "UB37-10/1036",
            "{campo} {valor}"
        );
    }
    // a nota normal e o credito 02 seguem presos a lei
    let v = item("2026-12-14", 1, "0.05", "0", "0.9");
    assert_eq!(calcular(&v).unwrap_err().regra, "UB18-10/1026");
    let mut v = item("2026-12-14", 1, "0.05", "0", "0.9");
    v["tp_nf_credito"] = json!("02");
    assert_eq!(calcular(&v).unwrap_err().regra, "UB18-10/1026");
}

#[test]
fn homologacao_de_2026_aceita_a_aliquota_de_2027() {
    // IBS UF e municipal de 2027 (0,05% cada, art. 344): so' em homologacao e so' com a v1.60
    assert!(calcular(&item("2026-12-07", 2, "0.05", "0.05", "0.9")).is_ok());
    assert_eq!(
        calcular(&item("2026-12-06", 2, "0.05", "0.05", "0.9"))
            .unwrap_err()
            .regra,
        "UB18-10/1026"
    );
    assert_eq!(
        calcular(&item("2026-12-14", 1, "0.05", "0.05", "0.9"))
            .unwrap_err()
            .regra,
        "UB18-10/1026"
    );
    // outra aliquota qualquer segue recusada
    assert_eq!(
        calcular(&item("2026-12-08", 2, "0.1", "0.02", "0.9"))
            .unwrap_err()
            .regra,
        "UB37-10/1036"
    );
    // CBS de 2027 (referencia 8,8 - 0,1 p.p. = 8,7): aceita com o numero publicado
    let mut v = item("2026-12-08", 2, "0.1", "0", "8.7");
    v["publicadas"] = json!({"2027": {"cbs_referencia": "8.8"}});
    assert!(calcular(&v).is_ok());
    v["tp_amb"] = json!(1);
    assert_eq!(calcular(&v).unwrap_err().regra, "UB56-10/1037");
    // sem o numero de 2027 publicado nao ha o que comparar: recusa
    let v = item("2026-12-08", 2, "0.1", "0", "8.7");
    assert_eq!(calcular(&v).unwrap_err().regra, "UB56-10/1037");
}

/// NT 2025.002 v1.62: a compra de ente 1 a 4 sai da UB18-10 e da UB37-10; sem o ente no item, segue a regra geral.
#[test]
fn compra_governamental_de_dezembro_sem_o_ente_segue_a_regra_geral() {
    let com = |ente: Option<i64>| {
        let mut v = item("2026-12-28", 1, "5", "0", "0.9");
        v["compra_gov"] = json!({"p_redutor": "5", "trib": {
            "ibs_uf": {"p": "5", "v": "4.75"}, "ibs_mun": {"p": "0", "v": "0.00"}, "cbs": {"p": "0.9", "v": "0.86"}
        }});
        if let Some(e) = ente {
            v["compra_gov"]["tp_ente"] = json!(e);
        }
        calcular(&v).map(|_| ()).map_err(|e| e.regra)
    };
    for ente in [None, Some(5), Some(6)] {
        assert_eq!(com(ente), Err("UB18-10/1026".to_string()), "{ente:?}");
    }
    for ente in 1..=4 {
        assert_eq!(com(Some(ente)), Ok(()), "{ente}");
    }
}

/// Item CST 620 (cClassTrib 620001, monofasia padrao) com a CBS ad valorem ou ad rem.
fn mono(dia: &str, tp_amb: i64, cbs_ad_rem: Option<bool>) -> Value {
    let mut m = json!({"ibs": {"padrao": {"vbc": "100.00", "p_uf": "1", "p_mun": "0"}}});
    match cbs_ad_rem {
        Some(true) => m["cbs"] = json!({"padrao": {"q": "10", "ad_rem": "1.5"}}),
        Some(false) => m["cbs"] = json!({"padrao": {"vbc": "100.00", "p": "1"}}),
        None => {}
    }
    json!({"cst": "620", "cclass_trib": "620001", "vbc": "0", "data": dia, "tp_amb": tp_amb, "mono": m})
}

fn grupo_cbs(it: &ItemIbsCbs) -> String {
    format!("{:?}", it.arvore)
}

#[test]
fn cbs_monofasica_ad_rem_so_na_homologacao_de_2026() {
    let it = calcular(&mono("2026-12-08", 2, Some(true))).unwrap();
    assert!(
        grupo_cbs(&it).contains("gCBSMonoAdRem"),
        "{}",
        grupo_cbs(&it)
    );
    assert_eq!(it.mono.v_cbs_mono, 1500);
    let e = calcular(&mono("2026-12-08", 1, Some(true))).unwrap_err();
    assert_eq!(e.regra, "UB95a-10", "{e}");
    // ad valorem segue valendo nos dois ambientes; sem o grupo, a homologacao tambem recusa (UB100-20)
    for amb in [1, 2] {
        let it = calcular(&mono("2026-12-08", amb, Some(false))).unwrap();
        assert!(grupo_cbs(&it).contains("gCBSMonoAdValorem"));
        let e = calcular(&mono("2026-12-08", amb, None)).unwrap_err();
        assert_eq!(e.regra, "UB100-20", "{amb}: {e}");
    }
}

/// NT 2025.002 v1.62, com o inicio da cobranca em 01/03/2027: a homologacao ja' pede o ad rem em janeiro (o ano da emissao);
/// na producao, a regra de 2026 acabou e a de 2027 so' comeca em marco, entao as duas formas passam.
#[test]
fn cbs_monofasica_em_janeiro_e_fevereiro_de_2027() {
    let regra = |dia: &str, amb: i64, rem: bool| {
        calcular(&mono(dia, amb, Some(rem)))
            .map(|it| grupo_cbs(&it).contains("gCBSMonoAdRem"))
            .map_err(|e| e.regra)
    };
    let (ad_rem, ad_valorem) = (Ok(true), Ok(false));
    for dia in ["2027-01-01", "2027-02-28"] {
        assert_eq!(regra(dia, 2, true), ad_rem, "{dia}");
        assert_eq!(regra(dia, 2, false).unwrap_err(), "UB100-10", "{dia}");
        assert_eq!(regra(dia, 1, true), ad_rem, "{dia}");
        assert_eq!(regra(dia, 1, false), ad_valorem, "{dia}");
    }
    assert_eq!(regra("2027-03-01", 1, true), ad_rem);
    assert_eq!(regra("2027-03-01", 1, false).unwrap_err(), "UB100-10");
    assert_eq!(regra("2026-12-31", 2, true), ad_rem);
    assert_eq!(regra("2026-12-31", 2, false), ad_valorem);
    // a devolucao de nota de 2026 segue ad valorem na homologacao de janeiro
    let mut v = mono("2027-01-10", 2, Some(false));
    v["fin_nfe"] = json!(4);
    v["ano_ref_cabecalho"] = json!(2026);
    let it = calcular(&v).unwrap();
    assert!(grupo_cbs(&it).contains("gCBSMonoAdValorem"));
}

#[test]
fn cbs_monofasica_ad_valorem_em_2027_pela_nota_de_antes_de_2027() {
    pela_lei(|| {
        // sem referencia: ad valorem recusado, ad rem exigido
        assert_eq!(
            calcular(&mono("2027-01-10", 1, Some(false)))
                .unwrap_err()
                .regra,
            "UB100-10"
        );
        assert_eq!(
            calcular(&mono("2027-01-10", 1, None)).unwrap_err().regra,
            "UB95a-20"
        );
        assert!(calcular(&mono("2027-01-10", 1, Some(true))).is_ok());
        // referencia no cabecalho (excecao 1): complementar, devolucao e credito 03
        for (campo, valor) in [("fin_nfe", "2"), ("fin_nfe", "4"), ("tp_nf_credito", "03")] {
            for (ano_ref, aceita) in [(2026, true), (2027, false)] {
                let mut v = mono("2027-01-10", 1, Some(false));
                v[campo] = json!(valor);
                v["ano_ref_cabecalho"] = json!(ano_ref);
                assert_eq!(calcular(&v).is_ok(), aceita, "{campo} {valor} {ano_ref}");
                v["mono"].as_object_mut().unwrap().remove("cbs");
                assert_eq!(
                    calcular(&v).is_ok(),
                    aceita,
                    "{campo} {valor} {ano_ref} sem CBS"
                );
                v["mono"]["cbs"] = json!({"padrao": {"q": "10", "ad_rem": "1.5"}});
                assert!(calcular(&v).is_ok(), "{campo} {valor} {ano_ref} ad rem");
            }
        }
        // referencia no item (excecao 2): devolucao, credito 06 e debito 09; a complementar nao vale pelo item
        for (campo, valor, aceita) in [
            ("fin_nfe", "4", true),
            ("tp_nf_credito", "06", true),
            ("tp_nf_debito", "09", true),
            ("fin_nfe", "2", false),
            ("tp_nf_credito", "03", false),
        ] {
            let mut v = mono("2027-01-10", 1, Some(false));
            v[campo] = json!(valor);
            v["ano_ref_item"] = json!(2026);
            assert_eq!(calcular(&v).is_ok(), aceita, "{campo} {valor}");
        }
        // o credito 06 pelo cabecalho nao vale
        let mut v = mono("2027-01-10", 1, Some(false));
        v["tp_nf_credito"] = json!("06");
        v["ano_ref_cabecalho"] = json!(2026);
        assert_eq!(calcular(&v).unwrap_err().regra, "UB100-10");
        // o IBS nao tem excecao: em 2029 o ad valorem do IBS segue recusado (UB90-10)
        let mut v = mono("2029-01-10", 1, Some(true));
        v["fin_nfe"] = json!("4");
        v["ano_ref_cabecalho"] = json!(2026);
        assert_eq!(calcular(&v).unwrap_err().regra, "UB90-10");
    });
}
