// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As `[[aliquotas]]` do arquivo de configuracao alimentam a previa do IBS/CBS.

use rustnf_app::config::Config;
use rustnf_app::nucleo::{calcular, calcular_com, ler_operacao};

const PEDIDO_2027: &str = r#"{"tributos": {"data": "2027-06-01", "cst": "000", "cclass_trib": "000001", "base": "100.00"}}"#;

const ARQUIVO: &str = r#"
[[aliquotas]]
ano = 2027
cbs_referencia = "8.8"
fonte = "exemplo: norma ficticia de aliquotas"
"#;

#[test]
fn o_arquivo_vira_as_publicadas_da_previa() {
    let c = Config::de_texto(ARQUIVO).unwrap();
    c.validar().unwrap();
    let p = c.publicadas();
    assert_eq!(p.len(), 1);
    let a = &p[&2027];
    assert_eq!(a.cbs_referencia.as_deref(), Some("8.8"));
    assert_eq!(a.cbs, None);
    assert_eq!(a.ibs_uf, None);
    assert_eq!(
        a.fonte.as_deref(),
        Some("exemplo: norma ficticia de aliquotas")
    );
    assert!(Config::default().publicadas().is_empty());
}

#[test]
fn ano_de_2027_sem_o_arquivo_usa_a_cbs_embutida_e_com_ele_vale_o_arquivo() {
    let op = ler_operacao(PEDIDO_2027).unwrap();
    let sem = calcular(&op).unwrap();
    let publicadas = Config::de_texto(ARQUIVO).unwrap().publicadas();
    let com = calcular_com(&op, &publicadas).unwrap();

    // sem o arquivo, a CBS que a biblioteca embute (Res. SF 61/2026: 10,5 - 0,1 = 10,4)
    assert_eq!(sem["tributos"]["cbs"]["aliquota"], "10.40", "{sem}");
    // com ele, vale o numero do arquivo: 8,8 - 0,1 = 8,7
    assert_eq!(com["tributos"]["cbs"]["aliquota"], "8.70", "{com}");
    assert_eq!(com["tributos"]["cbs"]["devido"], "8.70", "{com}");
    assert_eq!(com["recusado"], false);
}

#[test]
fn o_que_o_pedido_traz_vale_sobre_o_arquivo() {
    let op = ler_operacao(
        r#"{"tributos": {"data": "2027-06-01", "cst": "000", "cclass_trib": "000001", "base": "100.00",
            "publicadas": {"2027": {"cbs_referencia": "10.0"}}}}"#,
    )
    .unwrap();
    let publicadas = Config::de_texto(ARQUIVO).unwrap().publicadas();
    let v = calcular_com(&op, &publicadas).unwrap();
    assert_eq!(v["tributos"]["cbs"]["aliquota"], "9.90", "{v}");
}

/// So' o ano 2027 nao diz se e' antes de 01/03/2027, quando o PIS e a COFINS ainda saem da base: a resposta avisa. Com a data, ou
/// sem PIS e COFINS, nao ha' duvida.
#[test]
fn a_base_de_2027_sem_a_data_avisa_do_pis_e_da_cofins() {
    let conta = |pis: &str, resto: &str| {
        let texto = format!(
            r#"{{"base": {{"ano": 2027, "op_simples": 1, "servico": "1000", "pis": "{pis}"}}{resto}}}"#
        );
        let v = calcular(&ler_operacao(&texto).unwrap()).unwrap();
        let avisou = v["bases"]["avisos"].to_string().contains("01/03/2027");
        (v["bases"]["regime_regular"].clone(), avisou)
    };
    let com_data = |d: &str| {
        format!(r#", "tributos": {{"data": "{d}", "cst": "000", "cclass_trib": "000001"}}"#)
    };
    assert_eq!(conta("16.50", ""), ("1000.00".into(), true));
    assert_eq!(conta("0", ""), ("1000.00".into(), false));
    assert_eq!(
        conta("16.50", &com_data("2027-01-15")),
        ("983.50".into(), false)
    );
    assert_eq!(
        conta("16.50", &com_data("2027-03-01")),
        ("1000.00".into(), false)
    );
}

/// A base de um ano com as aliquotas de outro nao sai: o pedido se recusa e diz o campo.
#[test]
fn o_ano_da_base_que_nao_e_o_da_data_se_recusa() {
    let conta = |ano: i32, data: &str| {
        let texto = format!(
            r#"{{"base": {{"ano": {ano}, "op_simples": 1, "servico": "1000", "pis": "16.50"}},
                "tributos": {{"data": "{data}", "cst": "000", "cclass_trib": "000001"}}}}"#
        );
        calcular(&ler_operacao(&texto).unwrap())
    };
    for (ano, data) in [(2027, "2026-12-15"), (2026, "2027-03-10")] {
        let e = conta(ano, data).unwrap_err();
        assert!(format!("{e:?}").contains("base.ano"), "{ano} {data}: {e:?}");
    }
    // em janeiro e fevereiro de 2027 servem o ano civil e o de regime
    for ano in [2026, 2027] {
        let v = conta(ano, "2027-01-15").unwrap();
        assert_eq!(v["bases"]["regime_regular"], "983.50", "{ano}");
    }
}
