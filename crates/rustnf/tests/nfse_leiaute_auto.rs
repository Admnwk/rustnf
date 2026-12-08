// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O `leiaute` "auto" (o padrao): o leiaute que o ambiente recebe no dia da montagem. nt009 na Producao Restrita desde
//! 24/11/2026; em producao, o de producao: os endpoints de producao em uso seguem no leiaute da NT 004 (a NT 009 vai a
//! producao em endpoints novos, ainda nao publicados; noticia da SE/CGNFS-e atualizada em 07/12/2026).

use chrono::NaiveDate;
use rustnf::nfse::{
    leiaute_no_dia, montar, montar_no_dia, Dps, LEIAUTE_AUTO, LEIAUTE_NT009, LEIAUTE_PRODUCAO,
};
use serde_json::Value;

const PRODUCAO: u8 = 1;
const RESTRITA: u8 = 2;

fn dia(a: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(a, m, d).unwrap()
}

fn caso(nome: &str) -> Dps {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfse_nacional.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let c = v["dps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["nome"] == nome)
        .unwrap_or_else(|| panic!("caso {nome}"));
    serde_json::from_value(c["entrada"].clone()).unwrap()
}

fn com(mut d: Dps, ambiente: u8, leiaute: &str) -> Dps {
    d.ambiente = ambiente;
    d.leiaute = leiaute.into();
    d
}

#[test]
fn o_padrao_e_auto() {
    assert_eq!(Dps::default().leiaute, LEIAUTE_AUTO);
    let sem_campo: Dps = serde_json::from_str("{}").unwrap();
    assert_eq!(sem_campo.leiaute, LEIAUTE_AUTO);
}

#[test]
fn a_virada_e_so_na_producao_restrita() {
    for d in [
        dia(2026, 12, 6),
        dia(2026, 12, 7),
        dia(2026, 12, 8),
        dia(2027, 1, 1),
        dia(2027, 6, 1),
    ] {
        assert_eq!(leiaute_no_dia(PRODUCAO, d), LEIAUTE_PRODUCAO, "{d}");
    }
    assert_eq!(
        leiaute_no_dia(RESTRITA, dia(2026, 11, 23)),
        LEIAUTE_PRODUCAO
    );
    assert_eq!(leiaute_no_dia(RESTRITA, dia(2026, 11, 24)), LEIAUTE_NT009);
}

#[test]
fn auto_monta_o_mesmo_xml_do_leiaute_do_dia() {
    let (amb, antes, depois) = (RESTRITA, dia(2026, 11, 23), dia(2026, 11, 24));
    let auto = com(caso("minima"), amb, LEIAUTE_AUTO);
    let velho = montar_no_dia(&com(caso("minima"), amb, LEIAUTE_PRODUCAO), antes).unwrap();
    let novo = montar_no_dia(&com(caso("minima"), amb, LEIAUTE_NT009), depois).unwrap();
    assert_ne!(velho, novo, "os dois leiautes deveriam diferir");
    assert!(novo.contains("<finNFSe>0</finNFSe>"), "{novo}");
    assert!(!velho.contains("<finNFSe>"), "{velho}");
    assert_eq!(
        montar_no_dia(&auto, antes).unwrap(),
        velho,
        "ambiente {amb}"
    );
    assert_eq!(
        montar_no_dia(&auto, depois).unwrap(),
        novo,
        "ambiente {amb}"
    );
}

#[test]
fn leiaute_informado_nao_muda_com_o_dia() {
    for l in [LEIAUTE_PRODUCAO, LEIAUTE_NT009] {
        let d = com(caso("minima"), PRODUCAO, l);
        assert_eq!(
            montar_no_dia(&d, dia(2026, 1, 1)).unwrap(),
            montar_no_dia(&d, dia(2027, 1, 1)).unwrap(),
            "{l}"
        );
    }
}

#[test]
fn montar_usa_o_dia_de_hoje() {
    let d = com(caso("minima"), PRODUCAO, LEIAUTE_AUTO);
    let hoje = chrono::Utc::now()
        .with_timezone(&chrono::FixedOffset::west_opt(3 * 3600).unwrap())
        .date_naive();
    assert_eq!(montar(&d).unwrap(), montar_no_dia(&d, hoje).unwrap());
}

#[test]
fn auto_em_producao_monta_o_leiaute_de_producao_depois_de_07_12() {
    let auto = com(caso("minima"), PRODUCAO, LEIAUTE_AUTO);
    let producao = com(caso("minima"), PRODUCAO, LEIAUTE_PRODUCAO);
    for d in [dia(2026, 12, 8), dia(2027, 1, 2)] {
        let xml = montar_no_dia(&auto, d).unwrap();
        assert_eq!(xml, montar_no_dia(&producao, d).unwrap(), "{d}");
        assert!(!xml.contains("<finNFSe>"), "{xml}");
        assert!(!xml.contains("<indDest>"), "{xml}");
    }
}

#[test]
fn recusa_do_auto_diz_que_o_leiaute_veio_do_dia() {
    // "completa" usa imovel_cib, que so' existe no leiaute de producao
    let d = com(caso("completa"), RESTRITA, LEIAUTE_AUTO);
    assert!(montar_no_dia(&d, dia(2026, 11, 23)).is_ok());
    let e = montar_no_dia(&d, dia(2026, 11, 24)).unwrap_err();
    assert!(
        e.mensagem.contains("leiaute nt009 escolhido pelo dia"),
        "{e}"
    );
    let forcado = com(caso("completa"), PRODUCAO, LEIAUTE_NT009);
    let e = montar_no_dia(&forcado, dia(2026, 12, 7)).unwrap_err();
    assert!(!e.mensagem.contains("escolhido pelo dia"), "{e}");
}

#[test]
fn leiaute_desconhecido_segue_recusado() {
    let d = com(caso("minima"), PRODUCAO, "1.00");
    let e = montar_no_dia(&d, dia(2026, 12, 7)).unwrap_err();
    assert_eq!(e.campo, "leiaute");
    assert!(e.mensagem.contains("auto, producao, nt009"), "{e}");
}
