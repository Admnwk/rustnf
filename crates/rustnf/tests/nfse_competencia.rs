// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A competencia que o pedido nao traz e' o dia do `dhEmi`, nunca um "hoje" lido de novo no relogio: a emissao "agora"
//! leva o `dhEmi` com a folga do relogio (alguns segundos para tras), e no primeiro minuto do dia o "hoje" passava do
//! dia da emissao (regra E0015: a competencia nao pode ser depois da data de emissao).

use rustnf::nfse::{montar, Dps};
use serde_json::Value;

fn minima() -> Dps {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfse_nacional.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let c = v["dps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["nome"] == "minima")
        .unwrap();
    serde_json::from_value(c["entrada"].clone()).unwrap()
}

fn dcompet(xml: &str) -> &str {
    let i = xml.find("<dCompet>").unwrap() + "<dCompet>".len();
    &xml[i..i + 10]
}

#[test]
fn sem_competencia_vale_o_dia_do_dhemi() {
    let mut d = minima();
    d.competencia = None;
    // o dhEmi de quem emitiu as 00:00:30 com 60 s de folga: ainda o dia anterior
    d.emissao = Some("2026-12-14T23:59:30-03:00".into());
    let xml = montar(&d).unwrap();
    assert_eq!(dcompet(&xml), "2026-12-14");
}

#[test]
fn sem_competencia_nem_emissao_os_dois_saem_do_mesmo_instante() {
    let mut d = minima();
    d.competencia = None;
    d.emissao = None;
    let xml = montar(&d).unwrap();
    let i = xml.find("<dhEmi>").unwrap() + "<dhEmi>".len();
    assert_eq!(dcompet(&xml), &xml[i..i + 10]);
}

#[test]
fn competencia_informada_nao_muda() {
    let mut d = minima();
    d.competencia = Some("2026-12-01".into());
    d.emissao = Some("2026-12-14T23:59:30-03:00".into());
    assert_eq!(dcompet(&montar(&d).unwrap()), "2026-12-01");
}
