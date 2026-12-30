// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! NT 2026.005 v1.01, secao 2.4: na devolucao (finNFe 4), no retorno por recusa (credito 03 e 06) e no debito 09, o grupo
//! IBSCBS do item e' espelho do item da nota de fornecimento. Quem decide `gIBSCBS` e `gTribSN` e' o regime de quem emitiu
//! aquela nota (`itens[].fornecimento`), nao o de quem devolve. Pedidos com documentos e nomes ficticios.

use rustnf::nfe::montagem::{conferir, montar, nota_de_json, nota_de_json_estrito, ErroMontagem};
use serde_json::{json, Value};

const SEM_FORNECIMENTO: &str = "devolucao_sem_fornecimento";

/// Devolucao de compra em producao, 14/12/2026 (o 1o dia da tabela da NT 2026.005), emitente do regime normal.
fn devolucao() -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/nfe_montar_fin.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == "nt2026002_devolucao_saida_item_65")
        .unwrap()["entrada"]
        .clone()
}

/// A mesma devolucao, por empresa do Simples sem o regime regular.
fn devolucao_do_simples(crt: i64) -> Value {
    let mut v = devolucao();
    v["emit"]["crt"] = json!(crt);
    // o excesso de sublimite (CRT 2) usa o CST do regime normal
    if crt != 2 {
        v["itens"][0]["icms"] = json!({"codigo": "900"});
    }
    v["itens"][0]["pis"] = json!({"cst": "99"});
    v["itens"][0]["cofins"] = json!({"cst": "99"});
    v
}

fn fornecimento(v: &mut Value, crt: i64, tp: Option<i64>, emissao: &str) {
    v["itens"][0]["fornecimento"] = json!({"crt": crt, "tp_regime_ibscbs": tp, "emissao": emissao});
    // a chave referenciada e' do mes da emissao
    let aamm = format!("{}{}", &emissao[2..4], &emissao[5..7]);
    v["itens"][0]["dfe_ref"] = json!([chave(&aamm), 1]);
}

/// A chave de 44 posicoes de uma nota do mes `aamm`, com o digito verificador certo.
fn chave(aamm: &str) -> String {
    rustnf::chave_dfe::montar(&rustnf::chave_dfe::Montar {
        cuf: 35,
        aamm,
        emitente: "11222333000181",
        modelo: 55,
        serie: 1,
        numero: 4003,
        tp_emis: 1,
        codigo: Some(31_415_926),
    })
    .unwrap()
}

fn trib_sn(v: &mut Value, com_ibs: bool) {
    let mut g = json!({"cbs": {"p": "1.20", "v": "1.20"}});
    if com_ibs {
        g["ibs"] = json!({"p": "0.50", "v": "0.50"});
    }
    v["itens"][0]["ibscbs"]["trib_sn"] = g;
}

fn xml(v: &Value) -> Result<String, ErroMontagem> {
    montar(&nota_de_json_estrito(v)?).map(|m| m.xml)
}

fn grupos(v: &Value) -> (bool, bool) {
    let x = xml(v).unwrap_or_else(|e| panic!("{e} [{}]", e.campo));
    (x.contains("<gIBSCBS>"), x.contains("<gTribSN>"))
}

fn campo(v: &Value) -> String {
    xml(v).expect_err("devia recusar").campo
}

#[test]
fn o_regime_normal_devolve_a_compra_feita_do_simples() {
    let mut v = devolucao();
    trib_sn(&mut v, true);
    // sem dizer de quem foi a compra, vale o regime de quem devolve
    assert_eq!(campo(&v), "gTribSN");
    fornecimento(&mut v, 1, None, "2026-12-14");
    let x = xml(&v).unwrap_or_else(|e| panic!("{e} [{}]", e.campo));
    assert!(
        x.contains(
            "<IBSCBS><CST>000</CST><cClassTrib>000001</cClassTrib><gTribSN><gIBSSN><pIBSSN>0.5000</pIBSSN>\
             <vIBSSN>0.50</vIBSSN></gIBSSN><gCBSSN><pCBSSN>1.2000</pCBSSN><vCBSSN>1.20</vCBSSN></gCBSSN></gTribSN></IBSCBS>"
        ),
        "{x}"
    );
    assert!(x.contains(
        "<IBSCBSTot><vBCIBSCBS>0.00</vBCIBSCBS><gTribSN><vIBSSN>0.50</vIBSSN><vCBSSN>1.20</vCBSSN></gTribSN></IBSCBSTot>"
    ));
    assert_eq!(conferir(&nota_de_json(&v).unwrap()).len(), 0);
    // o espelho tambem confere: a origem do Simples leva o gTribSN com os dois
    trib_sn(&mut v, false);
    assert_eq!(campo(&v), "gTribSN/gIBSSN");
    v["itens"][0]["ibscbs"]
        .as_object_mut()
        .unwrap()
        .remove("trib_sn");
    assert_eq!(campo(&v), "gTribSN");
}

#[test]
fn o_simples_e_o_mei_devolvem_a_compra_feita_do_regime_normal() {
    for crt in [1, 2, 4] {
        let mut v = devolucao_do_simples(crt);
        if crt == 4 {
            // CFOP de devolucao do MEI
            v["itens"][0]["icms"] = json!({"codigo": "400"});
        }
        // sem dizer de quem foi a compra, o espelho certo (o gIBSCBS da nota do fornecedor) e' recusado, e a recusa ensina
        let e = xml(&v).expect_err("devia recusar");
        assert!(e.mensagem.contains("itens[].fornecimento"), "{crt}: {e}");
        fornecimento(&mut v, 3, None, "2026-12-14");
        assert_eq!(grupos(&v), (true, false), "CRT {crt}");
        let x = xml(&v).unwrap();
        assert!(x.contains("<pCBS>0.9000</pCBS>"), "CRT {crt}: {x}");
        assert_eq!(conferir(&nota_de_json(&v).unwrap()).len(), 0, "CRT {crt}");
        // o gTribSN que a nota do fornecedor nao tinha nao entra
        trib_sn(&mut v, true);
        assert_eq!(campo(&v), "gTribSN", "CRT {crt}");
    }
}

#[test]
fn a_compra_do_simples_com_excesso_de_sublimite_leva_a_cbs_zerada() {
    for v in [devolucao(), devolucao_do_simples(1)] {
        let mut v = v;
        fornecimento(&mut v, 2, None, "2026-12-14");
        trib_sn(&mut v, false);
        v["itens"][0]["ibscbs"]["aliquotas"] =
            json!({"ibs_uf": "0.10", "ibs_mun": "0", "cbs": "0"});
        assert_eq!(grupos(&v), (true, true));
        assert_eq!(conferir(&nota_de_json(&v).unwrap()).len(), 0);
        v["itens"][0]["ibscbs"]["aliquotas"]["cbs"] = json!("0.90");
        assert!(xml(&v).is_err());
    }
}

/// A nota do Simples de antes da tabela (14/12/2026 em producao, 26/10/2026 em homologacao) saia com o `gIBSCBS` e sem o
/// `gTribSN`: a devolucao repete isso.
#[test]
fn a_compra_anterior_a_tabela_leva_o_grupo_que_a_nota_dela_levava() {
    for (amb, vespera, primeiro) in [
        (1, "2026-12-13", "2026-12-14"),
        (2, "2026-10-25", "2026-10-26"),
    ] {
        let mut v = devolucao();
        v["tp_amb"] = json!(amb);
        fornecimento(&mut v, 1, None, vespera);
        assert_eq!(grupos(&v), (true, false), "tpAmb {amb}");
        // o dhEmi copiado do XML vale como a data, no fuso de la': 23h59 em Manaus ja' e' o dia seguinte em Brasilia
        fornecimento(&mut v, 1, None, &format!("{vespera}T23:59:00-04:00"));
        assert_eq!(grupos(&v), (true, false), "tpAmb {amb}");
        fornecimento(&mut v, 1, None, &format!("{vespera}T23:59:00-03:00"));
        assert_eq!(grupos(&v), (true, false), "tpAmb {amb}");
        fornecimento(&mut v, 1, None, primeiro);
        assert_eq!(campo(&v), "gTribSN", "tpAmb {amb}");
    }
}

#[test]
fn o_retorno_por_recusa_tambem_espelha() {
    let retornos = [
        (5, 0, Some("03"), None, "2202"),
        (5, 0, Some("06"), None, "2202"),
        (6, 1, None, Some("09"), "6202"),
    ];
    for (fin, tp_nf, cred, deb, cfop) in retornos {
        let mut v = devolucao();
        v["fin_nfe"] = json!(fin);
        v["tp_nf"] = json!(tp_nf);
        v["tp_nf_credito"] = json!(cred);
        v["tp_nf_debito"] = json!(deb);
        v["itens"][0]["cfop"] = json!(cfop);
        fornecimento(&mut v, 1, None, "2026-12-14");
        // o que se mede e' a regra do espelho: as outras regras desses tipos tem teste proprio
        let sem = nota_de_json(&v).and_then(|n| montar(&n));
        assert_eq!(sem.unwrap_err().campo, "gTribSN", "{fin} {cred:?} {deb:?}");
        trib_sn(&mut v, true);
        if let Err(e) = nota_de_json(&v).and_then(|n| montar(&n)) {
            assert!(!e.campo.starts_with("gTribSN"), "{fin}: {e}");
            assert_ne!(e.campo, "fornecimento", "{fin}: {e}");
        }
    }
}

#[test]
fn o_fornecimento_incompleto_ou_fora_de_lugar_e_recusado() {
    let recusa = |f: &dyn Fn(&mut Value)| {
        let mut v = devolucao();
        fornecimento(&mut v, 3, None, "2026-12-14");
        assert_eq!(grupos(&v), (true, false));
        f(&mut v);
        let e = xml(&v).expect_err("devia recusar");
        assert!(e.to_string().contains("fornecimento"), "{e}");
    };
    // a venda comum nao espelha nada
    recusa(&|v| {
        v["fin_nfe"] = json!(1);
        v["itens"][0]["cfop"] = json!("6102");
    });
    recusa(&|v| v["itens"][0]["fornecimento"] = json!("3"));
    recusa(&|v| v["itens"][0]["fornecimento"] = json!([]));
    recusa(&|v| v["itens"][0]["fornecimento"]["crt"] = Value::Null);
    recusa(&|v| v["itens"][0]["fornecimento"]["crt"] = json!(5));
    recusa(&|v| v["itens"][0]["fornecimento"]["tp_regime_ibscbs"] = json!(2.5));
    // 2 so' existe com o CRT 3
    recusa(&|v| {
        v["itens"][0]["fornecimento"] =
            json!({"crt": 1, "tp_regime_ibscbs": 2, "emissao": "2026-12-14"})
    });
    recusa(&|v| v["itens"][0]["fornecimento"]["emissao"] = Value::Null);
    recusa(&|v| v["itens"][0]["fornecimento"]["emissao"] = json!("14/12/2026"));
    recusa(&|v| v["itens"][0]["fornecimento"]["emissao"] = json!("26-12-14"));
    // o tpRegimeIBSCBS so' existe desde a tabela
    recusa(&|v| fornecimento(v, 3, Some(2), "2026-11-30"));
    // em UTC o dia pode ser outro, e o leiaute nao aceita
    recusa(&|v| v["itens"][0]["fornecimento"]["emissao"] = json!("2026-12-14T01:00:00Z"));
    recusa(&|v| v["itens"][0]["fornecimento"]["emissao"] = json!("2026-12-14T01:00:00+00:00"));
    // a chave referenciada (12/2026) e a data nao dizem o mesmo mes
    recusa(&|v| v["itens"][0]["fornecimento"]["emissao"] = json!("2026-11-30"));
    // a compra nao e' posterior a devolucao
    recusa(&|v| v["itens"][0]["fornecimento"]["emissao"] = json!("2026-12-15"));
}

#[test]
fn a_devolucao_de_compra_sem_o_fornecimento_avisa() {
    let avisa = |v: &Value| {
        let m = montar(&nota_de_json(v).unwrap()).unwrap_or_else(|e| panic!("{e}"));
        m.avisos.iter().any(|a| a.tipo.codigo() == SEM_FORNECIMENTO)
    };
    let mut v = devolucao();
    assert!(avisa(&v));
    fornecimento(&mut v, 3, None, "2026-12-14");
    assert!(!avisa(&v));
    // a venda que voltou (a propria empresa emite a entrada): a origem e' dela, e o regime normal nao mudou de grupo
    let mut v = devolucao();
    v["tp_nf"] = json!(0);
    v["itens"][0]["cfop"] = json!("2202");
    assert!(!avisa(&v));
    // a do Simples mudou em 14/12/2026: a venda daquele mes ou de antes pode ter levado o gIBSCBS
    for (aamm, quer) in [("2611", true), ("2612", true), ("2701", false)] {
        let mut v = devolucao_do_simples(1);
        v["emissao"] = json!("2027-01-15T10:00:00-03:00");
        v["itens"][0]["ibscbs"]["data"] = json!("2027-01-15");
        v["tp_nf"] = json!(0);
        v["itens"][0]["cfop"] = json!("2202");
        v["itens"][0]["dfe_ref"] = json!([chave(aamm), 1]);
        trib_sn(&mut v, true);
        assert_eq!(avisa(&v), quer, "{aamm}");
        // quem era do Simples e mudou de regime na virada do ano
        let mut v = devolucao();
        v["emissao"] = json!("2027-01-15T10:00:00-03:00");
        v["itens"][0]["ibscbs"]["data"] = json!("2027-01-15");
        v["tp_nf"] = json!(0);
        v["itens"][0]["cfop"] = json!("2202");
        v["itens"][0]["dfe_ref"] = json!([chave(aamm), 1]);
        assert_eq!(avisa(&v), quer, "regime normal, {aamm}");
    }
    // a opcao do Simples pelo regime regular e' por semestre
    for (aamm, quer) in [("2706", true), ("2707", false)] {
        let mut v = devolucao_do_simples(1);
        v["emit"]["tp_regime_ibscbs"] = json!(1);
        v["emissao"] = json!("2027-08-16T10:00:00-03:00");
        v["itens"][0]["ibscbs"]["data"] = json!("2027-08-16");
        v["tp_nf"] = json!(0);
        v["itens"][0]["cfop"] = json!("2202");
        for tributo in ["pis", "cofins"] {
            v["itens"][0].as_object_mut().unwrap().remove(tributo);
        }
        v["itens"][0]["dfe_ref"] = json!([chave(aamm), 1]);
        let n = nota_de_json(&v).unwrap_or_else(|e| panic!("{e}"));
        let a = rustnf::nfe::montagem::avisos(&n);
        assert_eq!(
            a.iter().any(|a| a.tipo.codigo() == SEM_FORNECIMENTO),
            quer,
            "{aamm}"
        );
    }
    // o item sem o grupo, de compra que ja' o levava: o Simples tambem o repete
    for (aamm, quer) in [("2612", false), ("2701", true)] {
        let mut v = devolucao_do_simples(1);
        v["emissao"] = json!("2027-01-15T10:00:00-03:00");
        v["itens"][0].as_object_mut().unwrap().remove("ibscbs");
        v["itens"][0]["dfe_ref"] = json!([chave(aamm), 1]);
        assert_eq!(avisa(&v), quer, "sem o grupo, {aamm}");
    }
    // antes da tabela nao ha' o que espelhar, e a venda comum nao e' devolucao
    let mut v = devolucao();
    v["emissao"] = json!("2026-12-13T10:00:00-03:00");
    v["itens"][0]["ibscbs"]["data"] = json!("2026-12-13");
    assert!(!avisa(&v));
}

/// O MEI nao informa o grupo: a devolucao da compra dele vai sem ele, e o aviso do regime normal nao pede o que a montagem
/// recusa.
#[test]
fn a_compra_do_mei_volta_sem_o_grupo_e_sem_aviso() {
    let mut v = devolucao();
    fornecimento(&mut v, 4, None, "2026-12-14");
    assert_eq!(campo(&v), "IBSCBS");
    let avisa = |v: &Value| {
        let m = montar(&nota_de_json(v).unwrap()).unwrap_or_else(|e| panic!("{e}"));
        assert!(!m.xml.contains("<IBSCBS>"));
        m.avisos.iter().any(|a| a.tipo.codigo() == "sem_ibscbs")
    };
    v["emissao"] = json!("2027-01-15T10:00:00-03:00");
    fornecimento(&mut v, 4, None, "2027-01-04");
    v["itens"][0].as_object_mut().unwrap().remove("ibscbs");
    assert!(!avisa(&v));
    // a mesma nota, de fornecedor do regime normal: o grupo faz falta, tambem quando quem devolve e' do Simples
    fornecimento(&mut v, 3, None, "2027-01-04");
    assert!(avisa(&v));
    let mut s = devolucao_do_simples(1);
    s["emissao"] = json!("2027-01-15T10:00:00-03:00");
    s["itens"][0].as_object_mut().unwrap().remove("ibscbs");
    for (crt, compra, quer) in [
        (3, "2027-01-04", true),
        // em 2026 a nota de compra podia ir sem o grupo
        (3, "2026-12-30", false),
        (1, "2027-01-04", false),
    ] {
        fornecimento(&mut s, crt, None, compra);
        assert_eq!(avisa(&s), quer, "CRT {crt}, {compra}");
    }
}

/// O dia do fornecimento e' o do fuso do fornecedor: a devolucao feita meia hora depois, num estado de fuso atrasado, ainda e'
/// do dia anterior.
#[test]
fn a_devolucao_da_mesma_noite_em_outro_fuso_nao_e_anterior_a_compra() {
    let mut v = devolucao();
    fornecimento(&mut v, 3, None, "2026-12-15T00:30:00-03:00");
    v["emissao"] = json!("2026-12-14T23:00:00-05:00");
    assert_eq!(grupos(&v), (true, false));
    fornecimento(&mut v, 3, None, "2026-12-16");
    assert_eq!(campo(&v), "fornecimento");
}
