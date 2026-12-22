// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Credito presumido da operacao (`gCredPresOper`) fora do `gIBSCBS`: a NF-e de entrada do bem movel usado comprado de
//! pessoa fisica para revenda (cClassTrib 410017, art. 171 da LC 214/2025), a declaracao de pagamento ao fornecedor
//! (`xDecPag`, UB122a) e o credito em condicao suspensiva pelo ano (UB126-10 e UB130-10).
//!
//! NT 2025.002 v1.61, UB120-20 a UB130-10; 3a onda da v1.60: homologacao 29/03/2027, producao 26/04/2027. Contas a mao,
//! base 100,00: IBS 0,1% = 0,10; CBS 10,4% = 10,40.

use rustnf::nfe::montagem::{conferir, montar, nota_de_json, ErroMontagem, Nota, TipoAviso};
use rustnf::reforma::calculo::{ibscbs_do_item, EntradaItem, ItemIbsCbs};
use rustnf::reforma::credpres::X_DEC_PAG;
use rustnf::reforma::Resultado;
use serde_json::{json, Value};

/// O item da compra do usado na data; a CBS em condicao suspensiva so' existe de 2027 em diante.
fn usado(data: &str, declara: Option<bool>) -> Value {
    let mut v = json!({
        "cst": "410", "cclass_trib": "410017", "vbc": "100", "data": data, "bem_movel_usado": true,
        "cred_pres": {"c_cred_pres": "04", "ibs": {"p": "0.1"}, "cbs": {"p": "10.4", "cond_sus": data >= "2027"}}
    });
    if let Some(d) = declara {
        v["cred_pres"]["declaracao_pagamento"] = json!(d);
    }
    v
}

fn item(v: &Value) -> Resultado<ItemIbsCbs> {
    EntradaItem::de_json(v).and_then(|e| ibscbs_do_item(&e))
}

fn regra(v: &Value) -> String {
    match item(v) {
        Ok(i) => format!("aceito: {}", i.xml()),
        Err(e) => e.regra,
    }
}

/// `v` com um campo do `cred_pres` trocado.
fn cp(mut v: Value, campo: &str, x: Value) -> Value {
    v["cred_pres"][campo] = x;
    v
}

fn com(mut v: Value, campo: &str, x: Value) -> Value {
    v[campo] = x;
    v
}

/// Os casos de janeiro e fevereiro de 2027 daqui sao os do inicio da cobranca da LC 214/2025 (1o/1/2027).
fn pela_lei(f: impl FnOnce()) {
    use rustnf::reforma::calendario::{com_inicio_fixo_em, INICIO_COBRANCA_LEI};
    com_inicio_fixo_em(INICIO_COBRANCA_LEI, f);
}

#[test]
fn a_entrada_do_usado_leva_o_credito_sem_o_gibscbs() {
    let it = item(&usado("2027-05-03", Some(true))).unwrap();
    assert_eq!(
        it.xml(),
        format!(
            "<IBSCBS><CST>410</CST><cClassTrib>410017</cClassTrib><gCredPresOper><vBCCredPres>100.00</vBCCredPres>\
             <cCredPres>04</cCredPres><xDecPag>{}</xDecPag><gIBSCredPres><pCredPres>0.1000</pCredPres>\
             <vCredPres>0.10</vCredPres></gIBSCredPres><gCBSCredPres><pCredPres>10.4000</pCredPres>\
             <vCredPresCondSus>10.40</vCredPresCondSus></gCBSCredPres></gCredPresOper></IBSCBS>",
            X_DEC_PAG[0]
        )
    );
    assert_eq!((it.v_ibs, it.v_cbs, it.vbc), (0, 0, 0));
    assert_eq!(
        (it.v_cred_pres_ibs, it.v_cred_pres_cond_sus_cbs),
        (10, 1040)
    );
    assert!(it.tem_dec_pag && !it.falta_dec_pag && it.cred_pres_bem_movel);
    assert!(it.avisos.is_empty(), "{:?}", it.avisos);
}

/// UB122a-05: o schema so' aceita um dos dois textos, de 521 e 529 caracteres.
#[test]
fn o_texto_da_declaracao_e_um_dos_dois_do_leiaute() {
    assert_eq!(X_DEC_PAG.map(|t| t.chars().count()), [521, 529]);
    assert!(X_DEC_PAG[1].is_ascii());
    let v = cp(usado("2027-05-03", Some(true)), "sem_acento", json!(true));
    let xml = item(&v).unwrap().xml();
    assert!(
        xml.contains(&format!("<xDecPag>{}</xDecPag>", X_DEC_PAG[1])),
        "{xml}"
    );
}

/// UB122a-20 (1325): cobrada pela data da 3a onda no ambiente do item; antes, aviso desde o PL_010i.
#[test]
fn a_declaracao_e_exigida_na_3a_onda_e_avisada_antes() {
    let hom = |d: &str| com(usado(d, None), "tp_amb", json!(2));
    for v in [
        usado("2027-04-26", None),
        usado("2027-04-26", Some(false)),
        hom("2027-03-29"),
    ] {
        let e = item(&v).unwrap_err();
        assert_eq!(e.regra, "UB122a-20/1325", "{v}");
        assert!(e.mensagem.contains("ja' foi pago"), "{e}");
    }
    for (v, avisos) in [
        (usado("2027-04-25", None), 1),
        (hom("2027-03-28"), 1),
        (usado("2026-12-14", None), 1),
        (hom("2026-12-07"), 1),
        (usado("2026-12-13", None), 0),
        (hom("2026-12-06"), 0),
    ] {
        let it = item(&v).unwrap();
        assert_eq!(it.avisos.len(), avisos, "{v}: {:?}", it.avisos);
        assert!(it.falta_dec_pag && !it.xml().contains("xDecPag"), "{v}");
    }
}

/// UB122a-10 (1324): so' o codigo com `indDecPag` 1 admite a declaracao; o que nao a admite nao a pede nem avisa.
#[test]
fn o_codigo_que_nao_pede_a_declaracao_a_recusa() {
    let v = |declara: bool| {
        com(
            usado("2027-05-03", None),
            "cred_pres",
            json!({"c_cred_pres": "05", "cbs": {"p": "1"}, "declaracao_pagamento": declara}),
        )
    };
    assert_eq!(regra(&v(true)), "UB122a-10/1324");
    let it = item(&v(false)).unwrap();
    assert!(!it.falta_dec_pag && it.avisos.is_empty());
}

#[test]
fn as_marcas_da_declaracao_so_aceitam_true_ou_false() {
    for campo in ["declaracao_pagamento", "sem_acento"] {
        for x in [json!("true"), json!(1), json!("sim")] {
            assert_eq!(
                regra(&cp(usado("2027-05-03", Some(true)), campo, x.clone())),
                campo,
                "{x}"
            );
        }
    }
}

/// O schema nao tem sinal: base ou percentual negativo e' recusado, com e sem o `gIBSCBS`; o zero passa.
#[test]
fn base_e_percentual_negativos_sao_recusados() {
    let sem = || usado("2027-05-03", Some(true));
    let com_grupo = || {
        json!({"cst": "000", "cclass_trib": "000003", "vbc": "100", "data": "2026-11-20",
               "cred_pres": {"c_cred_pres": "05", "cbs": {"p": "1"}}})
    };
    for v in [sem(), com_grupo()] {
        assert_eq!(regra(&cp(v.clone(), "vbc", json!("-100"))), "vBCCredPres");
        assert_eq!(
            regra(&cp(v.clone(), "cbs", json!({"p": "-1"}))),
            "pCredPres"
        );
        assert!(item(&cp(v.clone(), "vbc", json!("0"))).is_ok());
        assert!(item(&cp(v, "cbs", json!({"p": "0"}))).is_ok());
    }
    assert_eq!(regra(&cp(sem(), "ibs", json!({"p": "-1"}))), "pCredPres");
}

/// UB126-10 (1056) e UB130-10 (1060): so' o codigo 04, e so' de 2033 (IBS) ou 2027 (CBS) em diante.
#[test]
fn a_condicao_suspensiva_so_no_04_e_pelo_ano() {
    let cs = |d: &str, trib: &str, p: &str| {
        cp(
            usado(d, Some(true)),
            trib,
            json!({"p": p, "cond_sus": true}),
        )
    };
    assert_eq!(regra(&cs("2026-12-31", "cbs", "10.4")), "UB130-10/1060");
    assert!(item(&cs("2027-01-01", "cbs", "10.4")).is_ok());
    assert_eq!(regra(&cs("2032-12-31", "ibs", "0.1")), "UB126-10/1056");
    let xml = item(&cs("2033-01-01", "ibs", "0.1")).unwrap().xml();
    assert!(
        xml.contains(
            "<gIBSCredPres><pCredPres>0.1000</pCredPres><vCredPresCondSus>0.10</vCredPresCondSus>"
        ),
        "{xml}"
    );
    let v = com(
        usado("2027-05-03", None),
        "cred_pres",
        json!({"c_cred_pres": "05", "cbs": {"p": "1", "cond_sus": true}}),
    );
    assert_eq!(regra(&v), "UB130-10/1060");
}

/// Sem o `gIBSCBS`: o que nao cabe e' recusado com o nome do campo, nunca ignorado.
#[test]
fn sem_o_gibscbs_o_que_nao_cabe_e_recusado() {
    let ok = || usado("2027-05-03", Some(true));
    assert_eq!(
        regra(&com(ok(), "bem_movel_usado", json!(false))),
        "UB120-20/1175"
    );
    assert_eq!(
        regra(&com(ok(), "deduz_cred_pres", json!(true))),
        "deduz_cred_pres"
    );
    // a base: a do item ou a do credito; sem nenhuma o credito sairia 0,00
    for vazio in [Value::Null, json!(" ")] {
        let v = com(ok(), "vbc", vazio.clone());
        assert_eq!(regra(&v), "vbc");
        assert_eq!(regra(&cp(v.clone(), "vbc", vazio)), "vbc");
        let xml = item(&cp(v, "vbc", json!("100"))).unwrap().xml();
        assert!(xml.contains("<vBCCredPres>100.00</vBCCredPres>"), "{xml}");
    }
    // Simples sem o regime regular nao se credita
    let mut e = EntradaItem::de_json(&ok()).unwrap();
    e.sem_g_ibscbs = true;
    assert_eq!(ibscbs_do_item(&e).unwrap_err().regra, "cred_pres");
    // monofasia (CST 620): o credito pedido sumia do XML sem aviso
    let mono = json!({"cst": "620", "cclass_trib": "620006", "vbc": "0", "data": "2026-05-01",
                      "cred_pres": {"c_cred_pres": "05", "cbs": {"p": "1"}},
                      "mono": {"ibs": {"ret": {"v": "1.23"}}, "cbs": {"ret": {"v": "4.56"}}}});
    assert_eq!(regra(&mono), "UB120-20/1175");
}

// ------------------------------------------------------------------------------------------------ na nota

/// NF-e de entrada do usado, item de R$ 100,00.
fn nota_json(emissao: &str, tp_amb: i64, declara: Option<bool>) -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/nfe_montar_fin.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut v = c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == "isuf_emitente_manaus")
        .unwrap()["entrada"]
        .clone();
    v["emit"].as_object_mut().unwrap().remove("isuf");
    v["emissao"] = json!(emissao);
    v["tp_amb"] = json!(tp_amb);
    v["tp_nf"] = json!(0);
    v["tp_imp"] = json!(1);
    v["ind_final"] = json!(0);
    v["pagamentos"] = json!([{"t_pag": "01", "valor": "100.00"}]);
    let it = v["itens"][0].as_object_mut().unwrap();
    it.insert("cfop".into(), json!("1102"));
    it.insert("valor_unitario".into(), json!("100"));
    it.insert("ind_bem_movel_usado".into(), json!("1"));
    if emissao >= "2027" {
        it.remove("pis");
        it.remove("cofins");
    }
    let mut ib = usado(&emissao[..10], declara);
    ib.as_object_mut().unwrap().remove("bem_movel_usado");
    it.insert("ibscbs".into(), ib);
    v
}

fn nota(emissao: &str, tp_amb: i64, declara: Option<bool>) -> Nota {
    nota_de_json(&nota_json(emissao, tp_amb, declara)).unwrap()
}

fn recusa(r: Result<impl Sized, ErroMontagem>) -> (String, String) {
    match r {
        Ok(_) => ("aceito".into(), String::new()),
        Err(e) => (e.campo, e.regra),
    }
}

fn tem(n: &Nota, cstat: &str) -> bool {
    let l = conferir(n);
    assert!(!l.iter().any(|x| x.starts_with("entrada:")), "{l:?}");
    l.iter().any(|x| x.starts_with(&format!("{cstat}-")))
}

#[test]
fn a_nota_de_entrada_do_usado_monta_com_o_total_do_credito() {
    let n = nota("2027-05-03T10:00:00-04:00", 1, Some(true));
    let xml = montar(&n).unwrap().xml;
    for t in [
        "<tpNF>0</tpNF>",
        "<indBemMovelUsado>1</indBemMovelUsado>",
        "<IBSCBS><CST>410</CST><cClassTrib>410017</cClassTrib><gCredPresOper>",
        "<IBSCBSTot><vBCIBSCBS>0.00</vBCIBSCBS><gIBS>",
        "<vIBS>0.00</vIBS><vCredPres>0.10</vCredPres><vCredPresCondSus>0.00</vCredPresCondSus></gIBS>",
        "<vCBS>0.00</vCBS><vCredPres>0.00</vCredPres><vCredPresCondSus>10.40</vCredPresCondSus></gCBS>",
    ] {
        assert!(xml.contains(t), "falta {t} em {xml}");
    }
    for cstat in ["1322", "1323", "1325", "1107", "1124"] {
        assert!(!tem(&n, cstat), "{cstat}");
    }
}

/// O `xDecPag` nao existe no schema antes do PL_010i (225), por ambiente e no fuso da UF (AM, -04:00).
#[test]
fn a_declaracao_antes_do_pl_010i_e_recusada() {
    let x = ("xDecPag".to_string(), "225".to_string());
    for (emissao, amb) in [
        ("2026-12-13T23:59:00-04:00", 1),
        ("2026-12-06T23:59:00-04:00", 2),
    ] {
        assert_eq!(recusa(montar(&nota(emissao, amb, Some(true)))), x);
        assert!(montar(&nota(emissao, amb, None)).is_ok(), "{emissao}");
    }
    assert!(montar(&nota("2026-12-14T00:00:00-04:00", 1, Some(true))).is_ok());
    assert!(montar(&nota("2026-12-07T00:00:00-04:00", 2, Some(true))).is_ok());
}

/// O item calculado numa data e a nota emitida noutra: a `conferir` acusa pela data da nota.
#[test]
fn a_conferencia_acusa_pela_data_da_nota() {
    let mut n = nota("2027-04-25T23:59:00-04:00", 1, None);
    assert!(!tem(&n, "1325"));
    n.emissao = "2027-04-26T00:00:00-04:00".parse().unwrap();
    assert!(tem(&n, "1325"));
    assert_eq!(recusa(montar(&n)).1, "1325");

    // UB122-40: o 04 pede o indBemMovelUsado 1 (aqui a excecao da Suframa nao o cobraria)
    let mut n = nota("2027-05-03T10:00:00-04:00", 1, Some(true));
    n.itens[0].ibscbs.as_mut().unwrap().cred_pres_bem_movel = false;
    n.itens[0].ind_bem_movel_usado = None;
    assert!(tem(&n, "1323"));
    n.emissao = "2027-04-25T10:00:00-04:00".parse().unwrap();
    assert!(!tem(&n, "1323"));

    // UB122-30: residuos (410016) so' com o codigo 03
    let mut n = nota("2027-05-03T10:00:00-04:00", 1, Some(true));
    n.itens[0].ibscbs.as_mut().unwrap().cclass_trib = "410016".into();
    assert!(tem(&n, "1322"));
}

/// UB126-10 (1056) e UB130-10 (1060) sao pelo ano de EMISSAO: o item com a `data` do ano seguinte nao escapa.
#[test]
fn a_condicao_suspensiva_vale_pelo_ano_do_dhemi() {
    pela_lei(|| {
        assert!(montar(&nota("2027-01-01T00:00:00-04:00", 1, Some(true))).is_ok());
        // 2027 em UTC, ainda 2026 em Manaus, com o item datado de 2027
        let mut j = nota_json("2026-12-20T10:00:00-04:00", 1, Some(true));
        j["emissao"] = json!("2027-01-01T03:59:00+00:00");
        j["itens"][0]["ibscbs"]["data"] = json!("2027-01-05");
        j["itens"][0]["ibscbs"]["cred_pres"]["cbs"]["cond_sus"] = json!(true);
        let n = nota_de_json(&j).unwrap();
        assert!(tem(&n, "1060") && !tem(&n, "1056"));
        assert_eq!(recusa(montar(&n)).1, "1060");

        let mut j = nota_json("2033-01-01T00:00:00-04:00", 1, Some(true));
        j["itens"][0]["ibscbs"]["cred_pres"]["ibs"]["cond_sus"] = json!(true);
        let mut n = nota_de_json(&j).unwrap();
        assert!(montar(&n).is_ok() && !tem(&n, "1056"));
        n.emissao = "2032-12-31T23:59:00-04:00".parse().unwrap();
        assert!(tem(&n, "1056") && !tem(&n, "1060"));
        assert_eq!(recusa(montar(&n)).1, "1056");
    });
}

/// Entre o PL_010i e a 3a onda a nota passa sem a declaracao, e quem monta recebe o aviso.
#[test]
fn quem_monta_sem_a_declaracao_e_avisado_antes_da_3a_onda() {
    let avisos = |emissao: &str, amb: i64, declara: Option<bool>| {
        let m = montar(&nota(emissao, amb, declara)).unwrap();
        m.avisos
            .into_iter()
            .filter(|a| a.tipo == TipoAviso::CreditoSemDeclaracao)
            .collect::<Vec<_>>()
    };
    for (emissao, amb) in [
        ("2026-12-14T00:00:00-04:00", 1),
        ("2027-04-25T23:59:00-04:00", 1),
        ("2026-12-07T00:00:00-04:00", 2),
        ("2027-03-28T23:59:00-04:00", 2),
    ] {
        let a = avisos(emissao, amb, None);
        assert_eq!(a.len(), 1, "{emissao}");
        assert_eq!(a[0].item, Some(1));
        assert!(
            a[0].mensagem.starts_with("item 1: cCredPres 04") && a[0].mensagem.contains("1325"),
            "{}",
            a[0].mensagem
        );
        assert!(avisos(emissao, amb, Some(true)).is_empty(), "{emissao}");
    }
    assert!(avisos("2026-12-13T23:59:00-04:00", 1, None).is_empty());
    assert!(avisos("2026-12-06T23:59:00-04:00", 2, None).is_empty());
    let mut n = nota("2027-04-25T10:00:00-04:00", 1, None);
    n.emissao = "2027-04-26T00:00:00-04:00".parse().unwrap();
    assert!(rustnf::nfe::montagem::avisos(&n)
        .iter()
        .all(|a| a.tipo != TipoAviso::CreditoSemDeclaracao));
}

/// UB125-10 (1107) e UB129-10 (1124): o `vCredPres` do 04 vai ate' o `vProd` do item (100,00).
#[test]
fn o_credito_do_04_nao_passa_do_valor_do_produto() {
    let v = |vbc: &str| {
        let mut j = nota_json("2027-05-03T10:00:00-04:00", 1, Some(true));
        j["itens"][0]["ibscbs"]["cred_pres"] = json!({"c_cred_pres": "04", "vbc": vbc, "declaracao_pagamento": true,
                                                       "ibs": {"p": "100"}, "cbs": {"p": "100"}});
        nota_de_json(&j).unwrap()
    };
    let n = v("100.00");
    assert!(!tem(&n, "1107") && !tem(&n, "1124"));
    let n = v("100.01");
    assert!(tem(&n, "1107") && tem(&n, "1124"));
}

/// UB120-10 (1049) e UB131-10 (1138): a NFC-e nao leva nenhum dos dois grupos. A base e' a da NFC-e de contrato.
#[test]
fn a_nfce_nao_leva_o_credito_presumido() {
    let p =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfce_montar.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut n = nota_de_json(&c["base"]).unwrap();
    assert!(montar(&n).is_ok(), "{:?}", recusa(montar(&n)));
    let ib = |cred: Value| {
        let mut v = json!({"cst": "000", "cclass_trib": "000001", "vbc": "10", "data": "2026-12-20",
                           "bem_movel_usado": true});
        v.as_object_mut()
            .unwrap()
            .extend(cred.as_object().unwrap().clone());
        item(&v).unwrap()
    };
    n.itens[0].ibscbs = Some(ib(
        json!({"cred_pres": {"c_cred_pres": "05", "cbs": {"p": "1"}}}),
    ));
    assert_eq!(
        recusa(montar(&n)),
        ("gCredPresOper".to_string(), "1049".to_string())
    );
    let zfm = json!({"cst": "810", "cclass_trib": "810001", "vbc": "10", "data": "2026-12-20",
                     "cred_pres_zfm": {"compet_apur": "2026-12", "tp": "1", "v": "1.00"}});
    n.itens[0].ibscbs = Some(item(&zfm).unwrap());
    assert_eq!(
        recusa(montar(&n)),
        ("gCredPresIBSZFM".to_string(), "1138".to_string())
    );
}

/// CRT 2 sem o regime regular: a CBS e' a do Simples e nao da' credito; o IBS, fora do Simples no excesso de sublimite, da'.
#[test]
fn o_crt2_sem_regime_nao_tem_credito_presumido_da_cbs() {
    let e = |v: &Value| ibscbs_do_item(&EntradaItem::de_json(v).unwrap());
    let da_cbs = com(
        usado("2026-12-16", Some(true)),
        "crt2_sem_regime",
        json!(true),
    );
    let erro = e(&da_cbs).unwrap_err();
    assert_eq!(erro.regra, "cred_pres");
    assert!(erro.to_string().contains("CRT 2"), "{erro}");
    // sem a marca, o mesmo item passa
    assert!(e(&com(
        usado("2026-12-16", Some(true)),
        "crt2_sem_regime",
        json!(false)
    ))
    .is_ok());
    // so' o IBS (cCredPres 07): a recusa da CBS nao o alcanca
    let do_ibs = com(
        com(
            da_cbs,
            "cred_pres",
            json!({"c_cred_pres": "07", "ibs": {"p": "1"}}),
        ),
        "isuf_emit",
        json!(true),
    );
    assert!(e(&do_ibs).is_ok(), "{:?}", e(&do_ibs).err());
}
