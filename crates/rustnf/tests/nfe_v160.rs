// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! NT 2025.002 v1.60 e pacote de esquemas PL_010i (producao em 14/12/2026, homologacao ate 07/12/2026): o
//! `competApur` obrigatorio no `gTransfCred`, o `tpNFDebito` 09, o bloqueio do 03 e do 08 (B25.1-30) e o `descEvento`
//! do 212110 e do 212120, o pagamento e o troco pelo `vNFTot` (YA03-10/YA03-20/YA09-10), a BB02-10 removida, o
//! 410029 na perda em estoque (UB14-70), a UB116-20 sem o debito 07, a nota de 2027 sem PIS/COFINS (Q01-20 e S01-20)
//! e o ambiente e o ano das notas referenciadas levados ao calculo do IBS/CBS. Cada lado da data tem o seu caso.
//! Pedidos com documentos e nomes ficticios.

mod nfe_sefaz_comum;

use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use nfe_sefaz_comum::*;
use rustnf::nfe::montagem::{conferir, montar, nota_de_json, previsao, ErroMontagem, Montada};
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

/// Os casos de janeiro e fevereiro de 2027 daqui sao os do inicio da cobranca da LC 214/2025 (1o/1/2027).
fn pela_lei(f: impl FnOnce()) {
    use rustnf::reforma::calendario::{com_inicio_fixo_em, INICIO_COBRANCA_LEI};
    com_inicio_fixo_em(INICIO_COBRANCA_LEI, f);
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

/// Do `conferir`, o codigo das rejeicoes de CFOP x finalidade (327, 1179 e 328).
fn cfop_rej(p: &Value) -> Vec<String> {
    conferir(&nota_de_json(p).unwrap())
        .iter()
        .filter_map(|l| l.split_once("-Rejeicao"))
        .map(|(c, _)| c.to_string())
        .filter(|c| ["327", "1179", "328"].contains(&c.as_str()))
        .collect()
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
    // no PL_010i: monta com CFOP de devolucao (a I08-144, 328, o libera desde a 1a onda da v1.60) ...
    let m = montar_v(&debito("09", "2026-12-14", 1, "5202")).unwrap();
    assert!(m.xml.contains("<tpNFDebito>09</tpNFDebito>"), "{}", m.xml);
    assert!(montar_v(&debito("09", "2026-12-07", 2, "5202")).is_ok());
    // ... e, da 2a onda em diante, recusa o CFOP que nao e' de devolucao (I08-140, 327), menos o 1949 e o 2949
    for (dia, amb, recusa) in [
        ("2026-12-14", 1, false),
        ("2027-03-21", 1, false),
        ("2027-03-22", 1, true),
        ("2027-02-21", 2, false),
        ("2027-02-22", 2, true),
    ] {
        assert_eq!(
            cfop_rej(&debito("09", dia, amb, "5949")),
            if recusa { vec!["327"] } else { vec![] },
            "{dia} {amb}"
        );
        for c in ["1949", "2949", "5202"] {
            assert!(
                cfop_rej(&debito("09", dia, amb, c)).is_empty(),
                "{c} {dia} {amb}"
            );
        }
    }
    assert!(montar_v(&debito("09", "2026-12-14", 1, "5949")).is_ok());
}

/// O dia da 2a onda e' o do `dhEmi` no fuso da UF do emitente, nao o do texto da data.
#[test]
fn tpnfdebito_09_a_2a_onda_conta_no_fuso_da_uf() {
    let mut v = debito("09", "2027-03-22", 1, "5949");
    v["emissao"] = json!("2027-03-22T02:30:00+00:00"); // 21/03, 23h30 em Sao Paulo
    assert!(cfop_rej(&v).is_empty());
    v["emissao"] = json!("2027-03-22T03:00:00+00:00");
    assert_eq!(cfop_rej(&v), ["327"]);
}

/// I08-141 (1179): o MEI no debito 09, tambem so' da 2a onda em diante.
#[test]
fn tpnfdebito_09_do_mei_so_com_os_seis_cfop_da_2a_onda() {
    for (dia, amb, recusa) in [
        ("2027-03-21", 1, false),
        ("2027-03-22", 1, true),
        ("2027-02-21", 2, false),
        ("2027-02-22", 2, true),
    ] {
        let mut v = debito("09", dia, amb, "5201");
        v["emit"]["crt"] = json!(4);
        assert_eq!(
            cfop_rej(&v),
            if recusa { vec!["1179"] } else { vec![] },
            "{dia} {amb}"
        );
        v["itens"][0]["cfop"] = json!("5202");
        assert!(cfop_rej(&v).is_empty(), "{dia} {amb}");
    }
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
fn desc_evento_da_sucessao_no_plural_so_no_2o_lote_da_nt2026_011_e_nao_no_pl_010i() {
    let (_, chave) = nfe(40, 2);
    let desc = |tipo: &str, d: (i32, u32, u32), prod: bool| {
        let m = evento_rtc(&sucessao(&chave, tipo, em(d.0, d.1, d.2), prod)).unwrap();
        let ini = m.xml.find("<descEvento>").unwrap() + 12;
        let fim = m.xml.find("</descEvento>").unwrap();
        m.xml[ini..fim].to_string()
    };
    for tipo in ["212110", "212120"] {
        // o PL_010i (14/12/2026 em producao, 07/12 em homologacao) nao muda a descricao
        for (d, prod) in [
            ((2026, 12, 14), true),
            ((2027, 4, 4), true),
            ((2027, 3, 7), false),
        ] {
            assert!(
                desc(tipo, d, prod).ends_with("em Operação de Sucessão"),
                "{tipo} {d:?}"
            );
        }
        // o 2o lote da NT 2026.011: 05/04/2027 em producao, 08/03/2027 em homologacao
        for (d, prod) in [((2027, 4, 5), true), ((2027, 3, 8), false)] {
            assert!(
                desc(tipo, d, prod).ends_with("em Operações de Sucessão"),
                "{tipo} {d:?}"
            );
        }
    }
    // os outros nao mudam
    let m = evento_rtc(&sucessao(&chave, "211128", em(2026, 12, 14), true)).unwrap();
    assert!(!m.xml.contains("Operações"), "{}", m.xml);
}

// ---------------------------------------------------------------------------------------- 1a onda: regras

fn caso_fin(secao: &str, nome: &str) -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/nfe_montar_fin.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    c[secao]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == nome)
        .unwrap_or_else(|| panic!("{nome}"))["entrada"]
        .clone()
}

fn rejeicoes(v: &Value) -> Vec<String> {
    conferir(&nota_de_json(v).unwrap())
}

/// YA03-20/866 e YA09-10/869 contra o vNFTot (114,55; o vNF e' 100,00), exato no centavo.
#[test]
fn troco_e_pagamento_contra_o_vnftot() {
    let mut v = caso_fin("casos", "compra_gov_estado_2030_pago");
    let m = montar_v(&v).unwrap();
    assert_eq!(
        (m.totais["vNF"].as_str(), m.totais["vNFTot"].as_str()),
        ("100.00", "114.55")
    );
    v["pagamentos"] = json!([{"t_pag": "01", "valor": "114.55"}]);
    assert_eq!(rejeicoes(&v), Vec::<String>::new());
    v["pagamentos"] = json!([{"t_pag": "01", "valor": "120.00"}]);
    v["troco"] = json!("5.45");
    assert_eq!(rejeicoes(&v), Vec::<String>::new());
    // troco pelo vNF (o de antes da v1.60) = 869
    v["troco"] = json!("20.00");
    assert!(rejeicoes(&v)[0].starts_with("869-"), "{:?}", rejeicoes(&v));
    // 1 centavo a mais sem troco = 866 (a folga de 0,01 deixava passar)
    v["troco"] = Value::Null;
    v["pagamentos"] = json!([{"t_pag": "01", "valor": "114.56"}]);
    assert!(rejeicoes(&v)[0].starts_with("866-"), "{:?}", rejeicoes(&v));
    // troco com 1 centavo de diferenca = 869
    v["pagamentos"] = json!([{"t_pag": "01", "valor": "120.00"}]);
    v["troco"] = json!("5.44");
    assert!(rejeicoes(&v)[0].starts_with("869-"), "{:?}", rejeicoes(&v));
}

/// YA03-10/865 na NFC-e (no modelo 55 "implementacao futura"): nao vale com tPag 90 ou 91 (excecao 2).
#[test]
fn pagamento_menor_que_o_total_na_nfce() {
    let p =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfce_montar.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut v = c["base"].clone();
    assert_eq!(rejeicoes(&v), Vec::<String>::new());
    v["pagamentos"] = json!([{"t_pag": "01", "valor": "31.79"}]);
    assert_eq!(
        rejeicoes(&v),
        vec!["865-Rejeicao: Total dos pagamentos menor que o total da nota".to_string()]
    );
    v["pagamentos"] = json!([{"t_pag": "01", "valor": "1.00"}, {"t_pag": "91", "valor": "30.00"}]);
    assert_eq!(rejeicoes(&v), Vec::<String>::new());
}

/// A BB02-10/1008 saiu na v1.60: a aliquota de outro ente na compra governamental ja' nao e' recusada na montagem.
#[test]
fn compra_governamental_sem_a_bb02_10() {
    for nome in ["gov_bb02_uniao_2030_ibs_uf", "gov_bb02_estado_2033_cbs"] {
        let v = caso_fin("sem_bb02", nome);
        let m = montar_v(&v).unwrap_or_else(|e| panic!("{nome}: {e} [{}]", e.regra));
        assert!(m.xml.contains("<gCompraGov>"), "{nome}");
    }
}

/// Compra governamental de 2027 (pagamento feito, redutor 3%), item pela aliquota da lei (CBS de referencia 8,8).
fn compra_gov_2027(tp_ente: i64) -> Value {
    let mut v = caso_fin("casos", "compra_gov_estado_2030_pago");
    v["emissao"] = json!("2027-05-03T10:00:00-03:00");
    v["compra_gov"]["tp_ente"] = json!(tp_ente);
    sem_classicos(&mut v);
    let ib = &mut v["itens"][0]["ibscbs"];
    ib["data"] = json!("2027-05-03");
    ib.as_object_mut().unwrap().remove("aliquotas");
    ib["publicadas"] = json!({"2027": {"cbs_referencia": "8.8"}});
    ib["compra_gov"]["trib"] = json!({"ibs_uf": {"p": "0.05", "v": "0.05"}, "ibs_mun": {"p": "0.05", "v": "0.05"},
                                      "cbs": {"p": "8.7", "v": "8.44"}});
    v
}

/// Art. 473 (NT 2025.002 v1.60): o pedido leva o tpEnteGov da nota ao item, e a aliquota da lei vai ao comprador.
#[test]
fn compra_governamental_de_2027_pelo_ente_da_nota() {
    for (ente, uf, mun, cbs) in [
        (1, "0.0000", "0.0000", "8.8000"),
        (2, "0.1000", "0.0000", "8.7000"),
        (4, "0.0000", "0.1000", "8.7000"),
        (5, "0.0500", "0.0500", "8.7000"),
    ] {
        let v = compra_gov_2027(ente);
        let m = montar_v(&v).unwrap_or_else(|e| panic!("{ente}: {e} [{}]", e.regra));
        for (tag, p) in [("pIBSUF", uf), ("pIBSMun", mun), ("pCBS", cbs)] {
            assert!(
                m.xml.contains(&format!("<{tag}>{p}</{tag}>")),
                "{ente} {tag}: {}",
                m.xml
            );
        }
    }
    // o item calculado com outro ente que o da nota
    let mut v = compra_gov_2027(1);
    v["itens"][0]["ibscbs"]["compra_gov"]["tp_ente"] = json!(2);
    let e = montar_v(&v).unwrap_err();
    assert_eq!(e.campo, "tpEnteGov", "{e}");
    // antes de 2027 o ente do item nao importa
    let mut v = caso_fin("casos", "compra_gov_estado_2030_pago");
    v["emissao"] = json!("2026-12-14T10:00:00-03:00");
    v["itens"][0]["ibscbs"]["data"] = json!("2026-12-14");
    v["itens"][0]["ibscbs"]["compra_gov"]["tp_ente"] = json!(4);
    v["itens"][0]["ibscbs"]
        .as_object_mut()
        .unwrap()
        .remove("aliquotas");
    let r = montar_v(&v);
    assert!(
        r.as_ref().map_or_else(|e| e.campo != "tpEnteGov", |_| true),
        "{:?}",
        r.err()
    );
}

/// Perda em estoque com o item 2 em 410029 (somente ICMS, sem gEstornoCred).
fn perda_410029(dia: &str, tp_amb: i64) -> Value {
    let mut v = caso_fin("casos", "debito_07_perda");
    v["emissao"] = json!(format!("{dia}T10:00:00-03:00"));
    v["tp_amb"] = json!(tp_amb);
    let it = &mut v["itens"][1];
    it["ibscbs"] = json!({"cst": "410", "cclass_trib": "410029", "vbc": "100.00", "data": dia, "tp_nf_debito": "07"});
    it["icms"] = json!({"codigo": "00", "vbc": "100", "p_icms": "12", "v_icms": "12.00"});
    for i in 0..2 {
        v["itens"][i]["ibscbs"]["data"] = json!(dia);
    }
    v
}

/// UB14-70 v1.60: o debito 07 aceita o 410029 a partir da 1a onda; e a UB116-20 nao exige mais o gEstornoCred so'
/// por ser debito 07 (o 410029 nao o tem).
#[test]
fn perda_em_estoque_com_410029_pela_data() {
    for (dia, amb, aceita) in [
        ("2026-12-14", 1, true),
        ("2026-12-13", 1, false),
        ("2026-12-07", 2, true),
        ("2026-12-06", 2, false),
    ] {
        match montar_v(&perda_410029(dia, amb)) {
            Ok(m) => {
                assert!(aceita, "{dia} {amb}: montou");
                assert!(
                    m.xml.contains("<cClassTrib>410029</cClassTrib>"),
                    "{}",
                    m.xml
                );
            }
            Err(e) => {
                assert!(!aceita, "{dia} {amb}: {e}");
                assert_eq!(
                    (e.campo.as_str(), e.regra.as_str()),
                    ("cClassTrib", "1200"),
                    "{e}"
                );
            }
        }
    }
    // so' o 410029 e so' no debito 07: outro cClassTrib na perda, ou o 410029 no debito 02, segue 1200
    let mut v = perda_410029("2026-12-14", 1);
    v["itens"][1]["ibscbs"]["cclass_trib"] = json!("410002");
    let e = montar_v(&v).unwrap_err();
    assert_eq!(e.regra, "1200", "{e} [{}]", e.campo);
    let mut v = perda_410029("2026-12-14", 1);
    v["tp_nf_debito"] = json!("02");
    v["itens"][0]["ibscbs"] = v["itens"][1]["ibscbs"].clone();
    for i in 0..2 {
        v["itens"][i]["ibscbs"]["tp_nf_debito"] = json!("02");
    }
    let e = montar_v(&v).unwrap_err();
    assert_eq!(e.regra, "1200", "{e}");
    assert!(e.to_string().contains("811001"), "{e}");
    // o 410030 segue exigindo o grupo (ind_gEstornoCred = 1): 1173
    let mut v = perda_410029("2026-12-14", 1);
    v["itens"][0]["ibscbs"]
        .as_object_mut()
        .unwrap()
        .remove("estorno");
    let e = montar_v(&v).unwrap_err();
    assert!(e.to_string().contains("UB116-20"), "{e}");
}

/// O caso `cumulativo_com_as_aliquotas_do_nao_cumulativo` de `nfe_montar_avisos.json` (nota de venda com PIS e
/// COFINS), sem o PIS e a COFINS, emitida no dia dado.
fn venda_sem_pis_cofins(dia: &str) -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/nfe_montar_avisos.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut v = c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == "cumulativo_com_as_aliquotas_do_nao_cumulativo")
        .unwrap()["entrada"]
        .clone();
    v["emissao"] = json!(format!("{dia}T10:00:00-03:00"));
    let i = v["itens"][0].as_object_mut().unwrap();
    i.remove("pis");
    i.remove("cofins");
    v
}

#[test]
fn sem_pis_e_cofins_a_partir_de_2027_pela_q01_20_e_s01_20() {
    pela_lei(|| {
        // 2026: a nota normal sem PIS e' a 745 (e sem COFINS, a 748)
        let e = montar_v(&venda_sem_pis_cofins("2026-12-31")).unwrap_err();
        assert_eq!((e.campo.as_str(), e.regra.as_str()), ("PIS", "745"), "{e}");
        assert!(e.to_string().contains("Q01-20"), "{e}");
        let mut v = venda_sem_pis_cofins("2026-12-31");
        v["itens"][0]["pis"] =
            json!({"cst": "01", "vbc": "100", "aliquota": "1.65", "valor": "1.65"});
        let e = montar_v(&v).unwrap_err();
        assert_eq!(
            (e.campo.as_str(), e.regra.as_str()),
            ("COFINS", "748"),
            "{e}"
        );
        // 2027 (excecao 2): monta sem os dois grupos
        let m = montar_v(&venda_sem_pis_cofins("2027-01-01")).unwrap();
        assert!(
            !m.xml.contains("<PIS>") && !m.xml.contains("<COFINS>"),
            "{}",
            m.xml
        );
    });
}

/// Chave ficticia de NF-e (modelo 55) emitida em AAMM; o DV nao importa para o ano.
fn chave_nfe(aamm: &str) -> String {
    format!("35{aamm}11222333000181550010000000011000000010")
}

/// O item so' repete o que a nota diz do ambiente, da finalidade e do tipo de debito ou credito: contradizer e' recusado.
/// Antes valia o do item: a nota de producao saia com a aliquota que so' a homologacao aceita.
#[test]
fn o_item_nao_contradiz_a_nota() {
    let base = |tp_amb: Option<i64>| {
        let mut v = venda_sem_pis_cofins("2026-12-08");
        v.as_object_mut().unwrap().remove("tp_amb");
        if let Some(a) = tp_amb {
            v["tp_amb"] = json!(a);
        }
        v["itens"][0]["ibscbs"] = json!({
            "cst": "000", "cclass_trib": "000001", "vbc": "100.00", "data": "2026-12-08",
            "aliquotas": {"ibs_uf": "0.1", "ibs_mun": "0", "cbs": "0.9"}
        });
        v
    };
    // (tp_amb da nota, campo, valor no item, passa)
    for (amb, k, x, passa) in [
        (Some(1), "tp_amb", json!(1), true),
        (Some(1), "tp_amb", json!("1"), true),
        (Some(1), "tp_amb", json!(2), false),
        (Some(1), "tp_amb", json!("2"), false),
        (Some(2), "tp_amb", json!(1), false),
        (None, "tp_amb", json!(2), true),
        (None, "tp_amb", json!(1), false),
        (Some(1), "fin_nfe", json!(1), true),
        (Some(1), "fin_nfe", json!("1"), true),
        (Some(1), "fin_nfe", json!(4), false),
        (Some(1), "fin_nfe", json!(true), false),
        (Some(1), "tp_nf_debito", json!("07"), false),
        (Some(1), "tp_nf_credito", json!("03"), false),
    ] {
        let mut v = base(amb);
        v["itens"][0]["ibscbs"][k] = x.clone();
        match nota_de_json(&v) {
            Ok(_) => assert!(passa, "{amb:?} {k} {x}: passou"),
            Err(e) => {
                let m = e.to_string();
                assert!(
                    !passa && m.contains(k) && m.contains("a nota diz"),
                    "{amb:?} {k} {x}: {m}"
                );
            }
        }
    }
    // o tipo de debito igual ao da nota, em numero ou texto, passa
    for x in [json!("06"), json!(6), json!(" 6 ")] {
        let mut v = debito("06", "2026-12-08", 1, "5949");
        let sem = nota_de_json(&v).map(|_| ()).map_err(|e| e.to_string());
        v["itens"][0]["ibscbs"]["tp_nf_debito"] = x.clone();
        let com = nota_de_json(&v).map(|_| ()).map_err(|e| e.to_string());
        assert_eq!(com, sem, "{x}");
    }
}

/// O item da monofasia calculado de um lado da virada e emitido do outro (NT 2025.002 v1.62, UB95a e UB100).
#[test]
fn cbs_monofasica_pela_data_da_emissao() {
    let nota = |emissao: &str, item: &str, amb: i64, rem: bool| {
        let mut v = venda_sem_pis_cofins(emissao);
        v["tp_amb"] = json!(amb);
        let cbs = if rem {
            json!({"q": "10", "ad_rem": "1.5"})
        } else {
            json!({"vbc": "100.00", "p": "1"})
        };
        v["itens"][0]["ibscbs"] = json!({
            "cst": "620", "cclass_trib": "620001", "vbc": "0", "data": item,
            "mono": {"ibs": {"padrao": {"vbc": "100.00", "p_uf": "1", "p_mun": "0"}}, "cbs": {"padrao": cbs}}
        });
        v
    };
    let mono = |v: &Value| -> Vec<String> {
        rejeicoes(v)
            .iter()
            .filter_map(|r| r.split_once("-Rejeicao: ").map(|(c, _)| c.to_string()))
            .filter(|c| ["1245", "1246", "1258", "1259"].contains(&c.as_str()))
            .collect()
    };
    let nada: [&str; 0] = [];
    // de marco em diante, em producao, so' o ad rem
    let antigo = nota("2027-03-01", "2027-02-26", 1, false);
    assert_eq!(mono(&antigo), ["1246", "1258"]);
    let e = montar_v(&antigo).unwrap_err();
    assert_eq!(
        (e.campo.as_str(), e.regra.as_str()),
        ("gCBSMonoAdRem", "1246")
    );
    // a previsao da nota de fevereiro ja' diz a recusa de marco
    let fevereiro = nota_de_json(&nota("2027-02-20", "2027-02-20", 1, false)).unwrap();
    let hoje = chrono::NaiveDate::from_ymd_opt(2027, 2, 20).unwrap();
    let previstas: Vec<String> = previsao(&fevereiro, hoje, 15)
        .iter()
        .filter(|m| m.dia.to_string() == "2027-03-01")
        .flat_map(|m| m.novas.iter().map(|r| r.cstat.clone()))
        .collect();
    for c in ["1246", "1258"] {
        assert!(previstas.iter().any(|x| x == c), "{previstas:?}");
    }
    assert_eq!(mono(&nota("2027-03-01", "2027-03-01", 1, true)), nada);
    // em janeiro a producao aceita as duas, e a homologacao so' o ad rem
    assert_eq!(mono(&nota("2027-01-10", "2026-12-28", 1, false)), nada);
    assert_eq!(mono(&nota("2027-01-10", "2027-03-01", 1, true)), nada);
    assert_eq!(
        mono(&nota("2027-01-10", "2026-12-28", 2, false)),
        ["1246", "1258"]
    );
    // em dezembro a producao so' aceita o ad valorem
    assert_eq!(
        mono(&nota("2026-12-28", "2027-03-01", 1, true)),
        ["1245", "1259"]
    );
    assert_eq!(mono(&nota("2026-12-28", "2027-03-01", 2, true)), nada);
    // a devolucao de nota de 2026 fica de fora, pela chave do cabecalho ou do item; a de nota de 2027, nao
    let mut v = antigo;
    v["fin_nfe"] = json!(4);
    let com = |cab: Option<&str>, item: Option<&str>| {
        let mut v = v.clone();
        if let Some(a) = cab {
            v["refs_nfe"] = json!([chave_nfe(a)]);
        }
        if let Some(a) = item {
            v["itens"][0]["dfe_ref"] = json!([chave_nfe(a), 1]);
        }
        mono(&v)
    };
    assert_eq!(com(Some("2612"), None), nada);
    assert_eq!(com(None, Some("2612")), nada);
    assert_eq!(com(Some("2701"), None), ["1246", "1258"]);
    assert_eq!(com(None, Some("2701")), ["1246", "1258"]);
}

#[test]
fn ano_da_nota_referenciada_vem_da_chave_para_a_cbs_monofasica_de_2027() {
    pela_lei(|| {
        // devolucao de 2027 com a CBS monofasica ad valorem: so' passa se a NF-e referenciada for de antes de 2027
        let pedido = |cab: Option<&str>, item: Option<&str>, tp_amb: i64| {
            let mut v = venda_sem_pis_cofins("2027-01-10");
            v["tp_amb"] = json!(tp_amb);
            v["fin_nfe"] = json!(4);
            if let Some(a) = cab {
                v["refs_nfe"] = json!([chave_nfe(a)]);
            }
            if let Some(a) = item {
                v["itens"][0]["dfe_ref"] = json!([chave_nfe(a), 1]);
            }
            v["itens"][0]["ibscbs"] = json!({
                "cst": "620", "cclass_trib": "620001", "vbc": "0", "data": "2027-01-10",
                "mono": {"ibs": {"padrao": {"vbc": "100.00", "p_uf": "1", "p_mun": "0"}},
                         "cbs": {"padrao": {"vbc": "100.00", "p": "1"}}}
            });
            // `null` ou vazio no item vale como ausente: a finalidade e o ano vem da nota
            for vazio in [Value::Null, json!(""), json!(" ")] {
                for k in ["fin_nfe", "ano_ref_cabecalho", "ano_ref_item"] {
                    let mut nulo = v.clone();
                    nulo["itens"][0]["ibscbs"][k] = vazio.clone();
                    assert_eq!(
                        nota_de_json(&nulo).is_ok(),
                        nota_de_json(&v).is_ok(),
                        "{k} {vazio}"
                    );
                }
            }
            nota_de_json(&v)
        };
        // o ano no item so' repete o das chaves: sem referencia que o sustente, nao libera a monofasica nas duas modalidades
        for (cab, item, k, ano, passa) in [
            (Some("2612"), None, "ano_ref_cabecalho", 2026, true),
            (None, Some("2612"), "ano_ref_item", 2026, true),
            (Some("2701"), None, "ano_ref_cabecalho", 2026, false),
            (None, None, "ano_ref_cabecalho", 2026, false),
            (None, Some("2701"), "ano_ref_item", 2026, false),
            (None, None, "ano_ref_item", 2026, false),
        ] {
            let mut v = venda_sem_pis_cofins("2027-01-10");
            v["tp_amb"] = json!(1);
            v["fin_nfe"] = json!(4);
            if let Some(a) = cab {
                v["refs_nfe"] = json!([chave_nfe(a)]);
            }
            if let Some(a) = item {
                v["itens"][0]["dfe_ref"] = json!([chave_nfe(a), 1]);
            }
            v["itens"][0]["ibscbs"] = json!({
                "cst": "620", "cclass_trib": "620001", "vbc": "0", "data": "2027-01-10",
                "mono": {"ibs": {"padrao": {"vbc": "100.00", "p_uf": "1", "p_mun": "0"}},
                         "cbs": {"padrao": {"vbc": "100.00", "p": "1"}}}
            });
            v["itens"][0]["ibscbs"][k] = json!(ano);
            match nota_de_json(&v) {
                Ok(_) => assert!(passa, "{cab:?} {item:?} {k}: passou"),
                Err(e) => {
                    let m = e.to_string();
                    assert!(!passa && m.contains(k), "{cab:?} {item:?} {k}: {m}");
                }
            }
        }
        assert!(pedido(Some("2612"), None, 1).is_ok());
        assert!(pedido(None, Some("2612"), 1).is_ok());
        for (cab, item) in [(Some("2701"), None), (None, Some("2701")), (None, None)] {
            let e = pedido(cab, item, 1).unwrap_err();
            assert!(e.to_string().contains("UB100-10"), "{cab:?} {item:?}: {e}");
        }
        // pelo `dfe_refs`, a mais antiga das chaves do item
        let refs = |anos: &[&str]| {
            let mut v = venda_sem_pis_cofins("2027-01-10");
            v["fin_nfe"] = json!(4);
            v["itens"][0]["dfe_refs"] =
                Value::Array(anos.iter().map(|a| json!([chave_nfe(a), 1])).collect());
            v["itens"][0]["ibscbs"] = json!({
                "cst": "620", "cclass_trib": "620001", "vbc": "0", "data": "2027-01-10",
                "mono": {"ibs": {"padrao": {"vbc": "100.00", "p_uf": "1", "p_mun": "0"}},
                         "cbs": {"padrao": {"vbc": "100.00", "p": "1"}}}
            });
            nota_de_json(&v)
        };
        assert!(refs(&["2701", "2612"]).is_ok());
        let e = refs(&["2701", "2702"]).unwrap_err();
        assert!(e.to_string().contains("UB100-10"), "{e}");
        // a mais antiga das referenciadas no cabecalho decide
        let mut v = venda_sem_pis_cofins("2027-01-10");
        v["fin_nfe"] = json!(4);
        v["refs_nfe"] = json!([chave_nfe("2701"), chave_nfe("2612")]);
        v["itens"][0]["ibscbs"] = json!({
            "cst": "620", "cclass_trib": "620001", "vbc": "0", "data": "2027-01-10",
            "mono": {"ibs": {"padrao": {"vbc": "100.00", "p_uf": "1", "p_mun": "0"}},
                     "cbs": {"padrao": {"vbc": "100.00", "p": "1"}}}
        });
        assert!(nota_de_json(&v).is_ok());
        // chave de CT-e (modelo 57) nao e' NF-e: nao conta
        v["refs_nfe"] = json!([chave_nfe("2612").replacen("55", "57", 1)]);
        assert!(nota_de_json(&v).is_err());
    });
}

#[test]
fn ambiente_da_nota_chega_ao_calculo_do_item() {
    // homologacao de 2026 aceita o IBS da UF de 2027 (0,05%); producao nao
    let pedido = |tp_amb: Value| {
        let mut v = venda_sem_pis_cofins("2026-12-08");
        v["tp_amb"] = json!(tp_amb);
        v["itens"][0]["ibscbs"] = json!({
            "cst": "000", "cclass_trib": "000001", "vbc": "100.00", "data": "2026-12-08",
            "aliquotas": {"ibs_uf": "0.05", "ibs_mun": "0", "cbs": "0.9"}
        });
        // `null` ou vazio no item vale como ausente: o ambiente e' o da nota
        for vazio in [Value::Null, json!("")] {
            let mut nulo = v.clone();
            nulo["itens"][0]["ibscbs"]["tp_amb"] = vazio;
            assert_eq!(nota_de_json(&nulo).is_ok(), nota_de_json(&v).is_ok());
        }
        nota_de_json(&v)
    };
    // a nota le o ambiente como inteiro (`2`, `"2"`, `"02"`); o item segue o mesmo
    for hom in [json!(2), json!("2"), json!("02"), Value::Null] {
        pedido(hom.clone()).unwrap_or_else(|e| panic!("{hom}: {e}"));
    }
    for prod in [json!(1), json!("01")] {
        let e = pedido(prod.clone()).unwrap_err();
        assert!(e.to_string().contains("UB18-10"), "{prod}: {e}");
    }
}
