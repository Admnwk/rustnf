// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `indBemMovelUsado` (I17c) na montagem da NF-e: o 1 (bem movel usado, art. 171) com a excecao 1 da UB120-20 (NT
//! 2025.002 v1.61), e o 2 e o 3 (bem de capital usado, arts. 406 e 407) com o `gRedBC` (UB16a), mais o
//! `indTransicao408` (UB56a, art. 408), conferidos na nota inteira: modelo, finalidade e a data do schema PL_010i. Os
//! casos de ponta a ponta estao em `tests/casos/nfe_montar_gredbc.json`. Pedidos com documentos e nomes ficticios.

use rustnf::nfe::montagem::{montar, nota_de_json, ErroMontagem, Nota};
use serde_json::{json, Value};

fn golden(nome: &str) -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/nfe_montar_gredbc.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == nome)
        .unwrap_or_else(|| panic!("{nome}"))["entrada"]
        .clone()
}

fn regra(r: Result<impl Sized, ErroMontagem>) -> (String, String) {
    match r {
        Ok(_) => ("aceito".into(), String::new()),
        Err(e) => (e.campo, e.regra),
    }
}

fn par(a: &str, b: &str) -> (String, String) {
    (a.into(), b.into())
}

/// UB56a-10/1315 (NFC-e), UB56a-20/1316 (finNFe fora de 1 e 2) e UB16a-20/1309 na montagem, com o item calculado por
/// fora do `nota_de_json` (o calculo ja recusa o finNFe quando o recebe).
#[test]
fn transicao_408_e_red_bc_na_montagem() {
    let n = nota_de_json(&golden("pl010i_transicao_408")).unwrap();
    assert!(montar(&n)
        .unwrap()
        .xml
        .contains("<pCBS>0.0000</pCBS><indTransicao408>1</indTransicao408>"));
    let mut x = n.clone();
    x.fin_nfe = 4;
    assert_eq!(regra(montar(&x)), par("indTransicao408", "1316"));
    let p = nfce(
        json!({"cst": "000", "cclass_trib": "000001", "vbc": "31.80", "data": "2027-03-22",
                            "ind_transicao_408": true,
                            "aliquotas": {"ibs_uf": "0.05", "ibs_mun": "0.05", "cbs": "0"}}),
    );
    assert_eq!(
        regra(nota_de_json(&p).and_then(|n| montar(&n))),
        par("indTransicao408", "1315")
    );
    // o mesmo pelo pedido: o calculo do item recebe o finNFe da nota
    let mut p = golden("pl010i_transicao_408");
    p["fin_nfe"] = json!(4);
    let e = nota_de_json(&p).unwrap_err();
    assert!(e.mensagem.contains("UB56a-20"), "{e}");
    let mut x = nota_de_json(&golden("pl010i_bem_capital_venda_2027")).unwrap();
    for it in &mut x.itens {
        it.ibscbs.as_mut().unwrap().tem_red_bc = false;
    }
    assert_eq!(regra(montar(&x)), par("gRedBC", "1309"));
    // o gRedBC na NFC-e: o indBemMovelUsado que o sustenta e' vedado
    p = nfce(
        json!({"cst": "000", "cclass_trib": "000001", "vbc": "31.80", "data": "2027-03-22",
                    "red_bc": {"cbs": "10"},
                    "aliquotas": {"ibs_uf": "0.05", "ibs_mun": "0.05", "cbs": "10.4"}}),
    );
    p["itens"][0]["ind_bem_movel_usado"] = json!("2");
    assert_eq!(
        regra(nota_de_json(&p).and_then(|n| montar(&n))),
        par("gRedBC", "")
    );
}

/// A NFC-e de `nfce_montar.json` em 22/03/2027 (PL_010i), regime normal, com o IBS/CBS dado no item.
fn nfce(ibscbs: Value) -> Value {
    let p =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfce_montar.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut v = c["base"].clone();
    v["emissao"] = json!("2027-03-22T10:00:00-03:00");
    v["emit"]["crt"] = json!(3);
    let it = v["itens"][0].as_object_mut().unwrap();
    for k in ["pis", "cofins"] {
        it.remove(k);
    }
    it.insert(
        "icms".into(),
        json!({"codigo": "00", "vbc": "31.80", "p_icms": "18", "v_icms": "5.72"}),
    );
    it.insert("ibscbs".into(), ibscbs);
    v
}

/// I17c: 1, 2 ou 3 (XSD PL_010i); o 1 ja existe no PL_010h e sai antes do cAtivSN.
#[test]
fn ind_bem_movel_usado_so_1_2_ou_3() {
    let mut p = golden("pl010i_transicao_408");
    p["itens"][0]["ind_bem_movel_usado"] = json!("4");
    assert_eq!(
        regra(nota_de_json(&p).and_then(|n| montar(&n))).0,
        "indBemMovelUsado"
    );
    // o 1 com o gRedBC: UB16a-10 (conferida na nota, antes do item)
    let mut p = golden("pl010i_bem_capital_venda_2027");
    p["itens"][0]["ind_bem_movel_usado"] = json!("1");
    assert_eq!(
        regra(nota_de_json(&p).and_then(|n| montar(&n))),
        par("gRedBC", "1308")
    );
    // o 1 sem o gRedBC, antes do PL_010i: o schema PL_010h ja' o conhece
    let mut p = sem_suframa();
    p["itens"][0]["ibscbs"]
        .as_object_mut()
        .unwrap()
        .remove("cred_pres");
    p["itens"][0]["ind_bem_movel_usado"] = json!("1");
    p["emissao"] = json!("2026-12-13T10:00:00-04:00");
    p["itens"][0]["ibscbs"]["data"] = json!("2026-12-13");
    let m = montar(&nota_de_json(&p).unwrap()).unwrap();
    assert!(
        m.xml
            .contains("<indTot>1</indTot><indBemMovelUsado>1</indBemMovelUsado>"),
        "{}",
        m.xml
    );
}

/// Item com credito presumido da operacao (cCredPres 07) num cClassTrib que nao o permite, emitente de Manaus.
fn com_credito(isuf: Option<&str>, ind: bool) -> Value {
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
    v["emissao"] = json!("2026-12-14T10:00:00-04:00");
    match isuf {
        Some(s) => v["emit"]["isuf"] = json!(s),
        None => {
            v["emit"].as_object_mut().unwrap().remove("isuf");
        }
    }
    v["itens"][0]["ibscbs"] = json!({"cst": "000", "cclass_trib": "000001", "vbc": "10", "data": "2026-12-14",
                                     "cred_pres": {"c_cred_pres": "07", "ibs": {"p": "1"}}});
    if ind {
        v["itens"][0]["ind_bem_movel_usado"] = json!("1");
    }
    v
}

fn sem_suframa() -> Value {
    com_credito(None, true)
}

/// O campo do item em `null` vale como ausente: a nota decide. Antes a marca nula ficava em `false` e perdia a excecao que
/// a propria nota sustenta (1175).
#[test]
fn o_campo_nulo_do_item_vale_o_que_a_nota_diz() {
    let com_nulo = |mut v: Value, k: &str| {
        v["itens"][0]["ibscbs"][k] = Value::Null;
        nota_de_json(&v).unwrap()
    };
    let n = com_nulo(com_credito(None, true), "bem_movel_usado");
    assert!(n.itens[0].ibscbs.as_ref().unwrap().cred_pres_bem_movel);
    let n = com_nulo(com_credito(Some("100000002"), false), "isuf_emit");
    assert!(n.itens[0].ibscbs.as_ref().unwrap().cred_pres_suframa);
}

/// NT 2025.002 v1.61 UB120-20 exc. 1: o indBemMovelUsado 1 no item libera o cCredPres em cClassTrib sem
/// ind_gCredPresOper; sem a tag, 1175 no calculo (pelo pedido) e na montagem. Com a Suframa (exc. 2) e o bem usado
/// juntos, a nota vale se UMA das duas se sustenta.
#[test]
fn credito_presumido_bem_movel_ub120_20_excecao_1() {
    let mut n = nota_de_json(&com_credito(None, true)).unwrap();
    let m = montar(&n).unwrap();
    assert!(
        m.xml
            .contains("<indTot>1</indTot><indBemMovelUsado>1</indBemMovelUsado>"),
        "{}",
        m.xml
    );
    let ib = n.itens[0].ibscbs.as_ref().unwrap();
    assert!(ib.cred_pres_bem_movel && !ib.cred_pres_suframa);
    let e = nota_de_json(&com_credito(None, false)).unwrap_err();
    assert!(e.mensagem.contains("UB120-20, rejeicao 1175"), "{e}");
    n.itens[0].ind_bem_movel_usado = None;
    assert_eq!(regra(montar(&n)), par("indBemMovelUsado", "1175"));
    // Suframa + bem usado: as duas marcas; vale com qualquer uma das duas sustentada
    let n: Nota = nota_de_json(&com_credito(Some("100000002"), true)).unwrap();
    let ib = n.itens[0].ibscbs.as_ref().unwrap();
    assert!(ib.cred_pres_bem_movel && ib.cred_pres_suframa);
    let mut sem_ind = n.clone();
    sem_ind.itens[0].ind_bem_movel_usado = None;
    montar(&sem_ind).unwrap();
    let mut sem_isuf = n.clone();
    sem_isuf.emit.isuf = None;
    montar(&sem_isuf).unwrap();
    sem_ind.emit.isuf = None;
    assert_eq!(regra(montar(&sem_ind)), par("indBemMovelUsado", "1175"));
    // so' a Suframa: sem o ISUFEmit na nota, a excecao 2 nao se sustenta
    let mut so_sf = nota_de_json(&com_credito(Some("100000002"), false)).unwrap();
    assert!(so_sf.itens[0].ibscbs.as_ref().unwrap().cred_pres_suframa);
    so_sf.emit.isuf = None;
    assert_eq!(regra(montar(&so_sf)), par("ISUFEmit", "1175"));
}

/// A leitura guarda o `indTransicao408` como codigo (texto), nao como decimal, e o `gRedBC` como valores.
#[test]
fn a_leitura_guarda_o_indicador_como_texto() {
    let m = montar(&nota_de_json(&golden("pl010i_transicao_408")).unwrap()).unwrap();
    let lida = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
    let ib = lida.itens[0].imposto.ibscbs.as_ref().unwrap();
    assert_eq!(ib.texto("gIBSCBS/gCBS/indTransicao408"), "1", "{ib:?}");
    assert!(!ib.valores.contains_key("gIBSCBS/gCBS/indTransicao408"));
    let m = montar(&nota_de_json(&golden("pl010i_bem_capital_revenda_ibs_cbs")).unwrap()).unwrap();
    let lida = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
    let ib = lida.itens[0].imposto.ibscbs.as_ref().unwrap();
    assert_eq!(
        ib.valor("gIBSCBS/gRedBC/vRedBCIBS").to_string(),
        "30.00",
        "{ib:?}"
    );
}
