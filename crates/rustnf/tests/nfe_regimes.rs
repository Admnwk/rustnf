// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O regime do emitente contra os grupos da nota, com o esperado escrito a mao da norma: o emitente sem IE (NT 2026.007
//! v1.12), o DIFAL do Simples e do MEI (NT 2025.002 v1.61, NA01-20), o CSOSN (NT 2024.001 v1.10, N12a), a referencia por
//! item (VC01-30), a importacao sem DI (I08-110) e o CFOP escrito com separador.
#![cfg(feature = "nfe")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rustnf::nfe::montagem::{conferir, montar, nota_de_json};
use serde_json::{json, Value};

fn golden(arquivo: &str, nome: &str) -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos")
        .join(arquivo);
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let achado = c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == nome);
    achado.unwrap_or_else(|| panic!("{nome}"))["entrada"].clone()
}

const IE: &str = "000180374400";

/// Devolucao interestadual sem IE, com o ICMS.
fn devolucao_sem_ie(dia: &str) -> Value {
    let mut v = golden("nfe_montar_sem_ie.json", "devolucao_sem_ie_com_icms");
    no_dia(&mut v, dia);
    v
}

/// A nota em producao, neste dia.
fn no_dia(v: &mut Value, dia: &str) {
    v["tp_amb"] = json!(1);
    v["emissao"] = json!(format!("{dia}T10:00:00-03:00"));
    for it in v["itens"].as_array_mut().unwrap() {
        if it["ibscbs"].is_object() {
            it["ibscbs"]["data"] = json!(dia);
        }
    }
}

/// A rejeicao que a montagem recusa ("" = montou).
fn recusa(v: &Value) -> String {
    match nota_de_json(v).and_then(|n| montar(&n)) {
        Ok(_) => String::new(),
        Err(e) if e.regra.is_empty() => format!("sem regra: {e}"),
        Err(e) => e.regra,
    }
}

fn tem(v: &Value, cstat: &str) -> bool {
    conferir(&nota_de_json(v).unwrap())
        .iter()
        .any(|x| x.starts_with(&format!("{cstat}-")))
}

fn difal() -> Value {
    json!({"vbc": 10000, "aliquota_interna": "20", "aliquota_inter": "12", "ano": 2027})
}

/// N01-10, excecao 3: a importacao sem IE leva o ICMS a partir de 18/01/2027 (homologacao, 11/01). A montagem ainda nao faz a
/// importacao: dai em diante o motivo da recusa e' a DI que falta, e nao o ICMS.
#[test]
fn importacao_sem_ie_leva_o_icms_pela_data() {
    let caso = |dia: &str, amb: i64, cfop: &str| {
        let mut v = golden("nfe_montar_sem_ie.json", "devolucao_sem_ie_com_icms");
        no_dia(&mut v, dia);
        v["tp_amb"] = json!(amb);
        v["fin_nfe"] = json!(1);
        v["refs_nfe"] = json!([]);
        v["itens"][0]["cfop"] = json!(cfop);
        v["pagamentos"] = json!([{"t_pag": "01", "valor": "100.00"}]);
        recusa(&v)
    };
    assert_eq!(caso("2027-01-17", 1, "3102"), "161");
    assert_eq!(caso("2027-01-18", 1, "3102"), "525");
    assert_eq!(caso("2027-01-18", 1, "3.102"), "525");
    assert_eq!(caso("2027-01-10", 2, "3102"), "161");
    assert_eq!(caso("2027-01-11", 2, "3102"), "525");
    // so' a importacao
    assert_eq!(caso("2027-01-18", 1, "2102"), "161");
}

/// NA01-30, excecao 4, e NA01-20, excecao 13: a devolucao sem IE leva o ICMSUFDest fora da operacao do DIFAL, e nao o deve.
#[test]
fn devolucao_sem_ie_leva_o_difal_pela_data_e_nao_o_deve() {
    let com = |dia: &str| {
        let mut v = devolucao_sem_ie(dia);
        v["itens"][0]["icms_uf_dest"] = difal();
        recusa(&v)
    };
    assert_eq!(
        (com("2027-01-17").as_str(), com("2027-01-18").as_str()),
        ("695", "")
    );
    let deve = |dia: &str| {
        let mut v = devolucao_sem_ie(dia);
        v["tp_nf"] = json!(1);
        v["ind_final"] = json!(1);
        v["itens"][0]["cfop"] = json!("6202");
        v["dest"]["ind_ie_dest"] = json!(9);
        v["dest"].as_object_mut().unwrap().remove("ie");
        recusa(&v)
    };
    assert_eq!(
        (deve("2027-01-17").as_str(), deve("2027-01-18").as_str()),
        ("694", "")
    );
}

/// I08-191 (159): sem IE, a venda comum nao e' permitida; a do ativo imobilizado e', e a devolucao tambem.
#[test]
fn sem_ie_so_o_cfop_do_contribuinte_exclusivo() {
    let mut v = golden("nfe_montar_sem_ie.json", "venda_sem_ie");
    assert!(tem(&v, "159"));
    v["itens"][0]["cfop"] = json!("5.551");
    assert!(!tem(&v, "159"));
    assert!(!tem(&devolucao_sem_ie("2026-12-07"), "159"));
    v["itens"][0]["cfop"] = json!("5102");
    v["emit"]["ie"] = json!(IE);
    assert!(!tem(&v, "159"));
}

/// I08-110 (525): a importacao sem DI nao se monta, fora os retornos e as devolucoes de exportacao.
#[test]
fn importacao_sem_di_e_recusada() {
    let com = |cfop: &str| {
        let mut v = golden("nfe_montar_sem_ie.json", "devolucao_sem_ie_com_icms");
        v["emit"]["ie"] = json!(IE);
        v["fin_nfe"] = json!(1);
        v["refs_nfe"] = json!([]);
        v["itens"][0]["cfop"] = json!(cfop);
        recusa(&v)
    };
    for c in ["3102", "3.102", "/3551", "3949"] {
        assert_eq!(com(c), "525", "{c}");
    }
    for c in ["3201", "3202", "3503", "3553", "1202"] {
        assert_ne!(com(c), "525", "{c}");
    }
}

/// Venda interna do Simples ou do MEI a consumidor final nao contribuinte.
fn venda_simples(crt: i64, csosn: &str, cfop: &str) -> Value {
    let mut v = golden("nfe_montar_sem_ie.json", "venda_sem_ie");
    v["emit"]["ie"] = json!(IE);
    v["emit"]["crt"] = json!(crt);
    v["ind_final"] = json!(1);
    let o = v["itens"][0].as_object_mut().unwrap();
    o.remove("ibscbs");
    o.insert("cfop".into(), json!(cfop));
    o.insert("icms".into(), json!({"codigo": csosn}));
    o.insert("pis".into(), json!({"cst": "49"}));
    o.insert("cofins".into(), json!({"cst": "49"}));
    v["dest"]["ind_ie_dest"] = json!(9);
    v["dest"].as_object_mut().unwrap().remove("ie");
    v["id_dest"] = json!(1);
    v["dest"]["endereco"]["uf"] = json!("SP");
    v["dest"]["endereco"]["municipio"] = json!("Sao Paulo");
    v["dest"]["endereco"]["cod_municipio"] = json!("3550308");
    v["dest"]["endereco"]["cep"] = json!("01001000");
    v
}

/// NA01-20, excecao 12: nem o Simples nem o MEI devem o DIFAL; o regime normal deve.
#[test]
fn simples_e_mei_nao_devem_o_difal() {
    let interestadual = |crt: i64, codigo: Value| {
        let mut v = venda_simples(crt, "102", "6102");
        v["id_dest"] = json!(2);
        v["itens"][0]["icms"] = codigo;
        v["dest"]["endereco"]["uf"] = json!("RJ");
        v["dest"]["endereco"]["municipio"] = json!("Rio de Janeiro");
        v["dest"]["endereco"]["cod_municipio"] = json!("3304557");
        recusa(&v)
    };
    assert_ne!(interestadual(1, json!({"codigo": "102"})), "694");
    assert_ne!(interestadual(4, json!({"codigo": "102"})), "694");
    let normal = json!({"codigo": "00", "vbc": "100", "p_icms": "12", "v_icms": "12.00"});
    assert_eq!(interestadual(3, normal), "694");
}

/// N12a-70 (600), N12a-80 (782) e N12a-90 (337); N12-20 (590) e N12a-10 (591).
#[test]
fn csosn_pelo_regime_do_emitente() {
    let da = |crt, csosn, cfop| {
        let v = venda_simples(crt, csosn, cfop);
        let mut c: Vec<String> = conferir(&nota_de_json(&v).unwrap())
            .iter()
            .filter_map(|x| x.split_once('-').map(|(c, _)| c.to_string()))
            .filter(|c| matches!(c.as_str(), "600" | "782" | "337"))
            .collect();
        c.sort();
        c.join(" ")
    };
    for (crt, csosn, cfop, espera) in [
        (1, "102", "5102", ""),
        (1, "101", "5102", "600"),
        (1, "900", "5102", "600"),
        (1, "900", "5.915", ""),
        (4, "102", "5102", ""),
        (4, "102", "5.102", ""),
        (4, "102", "5101", "337"),
        (4, "103", "5102", "782"),
        (4, "900", "5904", ""),
        (4, "900", "5102", "337 600"),
        (4, "101", "5102", "600 782"),
    ] {
        assert_eq!(da(crt, csosn, cfop), espera, "{crt} {csosn} {cfop}");
    }
    // a entrada (N12a-70) e a exportacao do MEI (N12a-80) ficam fora
    let sem = |v: &Value, cstat| assert!(!tem(v, cstat), "{cstat}");
    let mut entrada = venda_simples(1, "900", "1102");
    entrada["tp_nf"] = json!(0);
    sem(&entrada, "600");
    let mut exportacao = venda_simples(4, "103", "7102");
    exportacao["id_dest"] = json!(3);
    sem(&exportacao, "782");
    assert_eq!(recusa(&venda_simples(1, "00", "5102")), "590");
    assert_eq!(recusa(&venda_simples(4, "00", "5102")), "590");
    assert_eq!(recusa(&venda_simples(3, "102", "5102")), "591");
    assert!(recusa(&venda_simples(3, "99", "5102")).starts_with("sem regra"));
}

/// VC01-30 (1038): o bem movel usado na saida so' pede a referencia na 3a onda da v1.60 (producao 26/04/2027).
#[test]
fn bem_movel_usado_pede_a_referencia_na_3a_onda() {
    let da = |dia: &str, tp_nf: i64| {
        let mut v = golden("nfe_montar_sem_ie.json", "venda_sem_ie");
        no_dia(&mut v, dia);
        v["tp_nf"] = json!(tp_nf);
        v["itens"][0]["ind_bem_movel_usado"] = json!("1");
        tem(&v, "1038")
    };
    assert!(!da("2027-04-25", 1));
    assert!(da("2027-04-26", 1));
    assert!(!da("2027-04-26", 0));
}

/// VC02-14 (321), excecao: o retorno de vasilhame dispensa a referencia, com o CFOP escrito com ou sem ponto.
#[test]
fn cfop_com_separador_vale_igual() {
    let da = |cfop: &str| {
        let mut v = devolucao_sem_ie("2026-12-07");
        v["refs_nfe"] = json!([]);
        v["itens"][0]["cfop"] = json!(cfop);
        tem(&v, "321")
    };
    assert!(da("5202"));
    for c in ["5921", "5.921", "5-921", " 5.921 ", "(6)921"] {
        assert!(!da(c), "{c}");
    }
}
