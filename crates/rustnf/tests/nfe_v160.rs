// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! NT 2025.002 v1.60 e pacote de esquemas PL_010i (producao em 14/12/2026, homologacao ate 07/12/2026): o
//! `competApur` obrigatorio no `gTransfCred`, o `tpNFDebito` 09, o bloqueio do 03 e do 08 (B25.1-30) e o `descEvento`
//! do 212110 e do 212120. Cada lado da data tem o seu caso. Pedidos com documentos e nomes ficticios.

mod nfe_sefaz_comum;

use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use nfe_sefaz_comum::*;
use rustnf::nfe::montagem::{montar, nota_de_json, ErroMontagem, Montada};
use rustnf::nfe::sefaz::evento::{evento_rtc, EventoRtc};
use rustnf::nfe::vigencias::Ambiente::{Homologacao, Producao};
use serde_json::{json, Value};

/// O caso `debito_06_previsto_2026` de `nfe_montar_fin.json` (nota de debito com IBS/CBS), como base.
fn base() -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/nfe_montar_fin.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == "debito_06_previsto_2026")
        .unwrap()["entrada"]
        .clone()
}

fn montar_v(v: &Value) -> Result<Montada, ErroMontagem> {
    montar(&nota_de_json(v)?)
}

/// Nota de debito 01 com um item CST 800 (transferencia de credito), no dia e ambiente dados.
fn transferencia(dia: &str, tp_amb: i64, compet: Option<&str>) -> Value {
    let mut v = base();
    v["emissao"] = json!(format!("{dia}T10:00:00-03:00"));
    v["tp_amb"] = json!(tp_amb);
    v["tp_nf_debito"] = json!("01");
    let mut tc = json!({"ibs": "1.5", "cbs": "13.5"});
    if let Some(c) = compet {
        tc["compet_apur"] = json!(c);
    }
    sem_classicos(&mut v);
    v["itens"][0]["ibscbs"] =
        json!({"cst": "800", "cclass_trib": "800002", "vbc": "0", "data": dia, "transf_cred": tc});
    v
}

/// O item da base traz o ICMS previsto e PIS/COFINS/IPI, que so' o debito 06 aceita (NB01-20, B25-80).
fn sem_classicos(v: &mut Value) {
    let i = v["itens"][0].as_object_mut().unwrap();
    for k in ["v_icms_previsto", "pis", "cofins", "ipi"] {
        i.remove(k);
    }
}

#[test]
fn competapur_da_transferencia_de_credito_pela_data_do_pl_010i() {
    // a partir da vigencia: sem o competApur e' falha de schema; com ele, abre o grupo
    let e = montar_v(&transferencia("2026-12-14", 1, None)).unwrap_err();
    assert_eq!(
        (e.campo.as_str(), e.regra.as_str()),
        ("competApur", "225"),
        "{e}"
    );
    let m = montar_v(&transferencia("2026-12-14", 1, Some("2026-11"))).unwrap();
    assert!(
        m.xml.contains("<gTransfCred><competApur>2026-11</competApur><vIBS>1.50</vIBS><vCBS>13.50</vCBS></gTransfCred>"),
        "{}",
        m.xml
    );
    // vespera em producao: o schema ainda nao o conhece; sem ele monta como antes
    let e = montar_v(&transferencia("2026-12-13", 1, Some("2026-11"))).unwrap_err();
    assert_eq!(
        (e.campo.as_str(), e.regra.as_str()),
        ("competApur", "225"),
        "{e}"
    );
    let m = montar_v(&transferencia("2026-12-13", 1, None)).unwrap();
    assert!(
        m.xml.contains("<gTransfCred><vIBS>1.50</vIBS>"),
        "{}",
        m.xml
    );
    // homologacao desde 07/12
    assert!(montar_v(&transferencia("2026-12-07", 2, Some("2026-11"))).is_ok());
    let e = montar_v(&transferencia("2026-12-06", 2, Some("2026-11"))).unwrap_err();
    assert_eq!(e.campo, "competApur", "{e}");
    let e = montar_v(&transferencia("2026-12-07", 2, None)).unwrap_err();
    assert_eq!(e.campo, "competApur", "{e}");
    // formato AAAA-MM
    for ruim in ["2026-13", "2026-00", "202611", "2026/11", "26-11"] {
        let e = montar_v(&transferencia("2026-12-14", 1, Some(ruim))).unwrap_err();
        assert_eq!(e.campo, "IBSCBS", "{ruim}: {e}");
        assert!(e.to_string().contains("competApur"), "{ruim}: {e}");
    }
}

/// Nota de debito do tipo `deb`, no dia e ambiente dados, com o CFOP dado no item.
fn debito(deb: &str, dia: &str, tp_amb: i64, cfop: &str) -> Value {
    let mut v = base();
    v["emissao"] = json!(format!("{dia}T10:00:00-03:00"));
    v["tp_amb"] = json!(tp_amb);
    v["tp_nf_debito"] = json!(deb);
    sem_classicos(&mut v);
    v["itens"][0]["cfop"] = json!(cfop);
    v["itens"][0]["ibscbs"]["data"] = json!(dia);
    v
}

#[test]
fn tpnfdebito_03_e_08_bloqueados_pela_b25_1_30() {
    for (deb, dia, amb, bloqueia) in [
        ("03", "2026-12-14", 1, true),
        ("03", "2026-12-13", 1, false),
        ("08", "2026-12-14", 1, true),
        ("03", "2026-12-07", 2, true),
        ("08", "2026-12-06", 2, false),
    ] {
        let r = montar_v(&debito(deb, dia, amb, "5949"));
        match r {
            Err(e) if e.campo == "tpNFDebito" => {
                assert!(bloqueia, "{deb} {dia} {amb}: {e}");
                assert_eq!(e.regra, "1289", "{e}");
            }
            // fora do bloqueio a nota pode cair em outra regra do tipo (cClassTrib etc.), nunca na 1289
            Err(e) => assert!(!bloqueia && e.regra != "1289", "{deb} {dia} {amb}: {e}"),
            Ok(_) => assert!(!bloqueia, "{deb} {dia} {amb}: montou"),
        }
    }
}

#[test]
fn tpnfdebito_09_so_no_pl_010i_e_com_cfop_de_devolucao() {
    // antes do PL_010i: o schema nao tem o 09
    let e = montar_v(&debito("09", "2026-12-13", 1, "5202")).unwrap_err();
    assert_eq!(
        (e.campo.as_str(), e.regra.as_str()),
        ("tpNFDebito", "225"),
        "{e}"
    );
    let e = montar_v(&debito("09", "2026-12-06", 2, "5202")).unwrap_err();
    assert_eq!(e.regra, "225", "{e}");
    // no PL_010i: monta com CFOP de devolucao (I08-140) ...
    let m = montar_v(&debito("09", "2026-12-14", 1, "5202")).unwrap();
    assert!(m.xml.contains("<tpNFDebito>09</tpNFDebito>"), "{}", m.xml);
    assert!(montar_v(&debito("09", "2026-12-07", 2, "5202")).is_ok());
    // ... e recusa o CFOP que nao e' de devolucao (327)
    let e = montar_v(&debito("09", "2026-12-14", 1, "5949")).unwrap_err();
    assert_eq!(e.regra, "327", "{e}");
}

/// O debito 09 entra na excecao 1 da B25-80 (grupos classicos livres) e na excecao 2 da UB18-10 (aliquota da lei
/// dispensada); o debito 06 nao.
#[test]
fn tpnfdebito_09_nas_excecoes_da_b25_80_e_da_ub18_10() {
    let mut v = debito("09", "2026-12-14", 1, "5202");
    v["itens"][0]["pis"] = json!({"cst": "49"});
    v["itens"][0]["cofins"] = json!({"cst": "49"});
    v["itens"][0]["ipi"] = json!({"cst": "53"});
    v["itens"][0]["ibscbs"]["aliquotas"] = json!({"ibs_uf": "0.2", "ibs_mun": "0", "cbs": "0.9"});
    let m = montar_v(&v).unwrap();
    assert!(m.xml.contains("<pIBSUF>0.2000</pIBSUF>"), "{}", m.xml);
    assert!(m.xml.contains("<PIS>"), "{}", m.xml);
    v["tp_nf_debito"] = json!("06");
    v["itens"][0]["cfop"] = json!("5949");
    let e = montar_v(&v).unwrap_err();
    assert!(e.to_string().contains("UB18-10"), "{e}");
}

#[test]
fn tpnfdebito_10_segue_fora_do_dominio() {
    let e = montar_v(&debito("10", "2026-12-14", 1, "5202")).unwrap_err();
    assert_eq!(e.campo, "tpNFDebito", "{e}");
}

// ------------------------------------------------------------------------------------------------------- eventos

fn em(a: i32, m: u32, d: u32) -> DateTime<FixedOffset> {
    // 13h UTC = 10h em Sao Paulo, mesmo dia
    Utc.with_ymd_and_hms(a, m, d, 13, 0, 0)
        .unwrap()
        .fixed_offset()
}

fn sucessao<'a>(
    chave: &'a str,
    tipo: &'a str,
    quando: DateTime<FixedOffset>,
    prod: bool,
) -> EventoRtc<'a> {
    let amb = if prod { Producao } else { Homologacao };
    EventoRtc {
        autor: Some("52998224725"),
        uf_autor: Some("SP"),
        aceite: Some(true),
        ..EventoRtc::novo(chave, tipo, 1, amb, quando, "rustnf 0.4")
    }
}

#[test]
fn desc_evento_da_sucessao_no_plural_a_partir_do_pl_010i() {
    let (_, chave) = nfe(40, 2);
    for tipo in ["212110", "212120"] {
        let antes = evento_rtc(&sucessao(&chave, tipo, em(2026, 12, 13), true)).unwrap();
        assert!(
            antes.xml.contains("em Operação de Sucessão</descEvento>"),
            "{tipo}: {}",
            antes.xml
        );
        let depois = evento_rtc(&sucessao(&chave, tipo, em(2026, 12, 14), true)).unwrap();
        assert!(
            depois.xml.contains("em Operações de Sucessão</descEvento>"),
            "{tipo}: {}",
            depois.xml
        );
        let hml = evento_rtc(&sucessao(&chave, tipo, em(2026, 12, 7), false)).unwrap();
        assert!(
            hml.xml.contains("em Operações de Sucessão</descEvento>"),
            "{tipo}: {}",
            hml.xml
        );
    }
    // os outros nao mudam
    let m = evento_rtc(&sucessao(&chave, "211128", em(2026, 12, 14), true)).unwrap();
    assert!(!m.xml.contains("Operações"), "{}", m.xml);
}
