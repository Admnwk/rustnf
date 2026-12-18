// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `gPagAntecipado` no item (VD01, NT 2025.002 v1.60, schema PL_010i): o grupo sai do cabecalho (BC01) e vai para o
//! `det`, com as chaves em `gRefNFe/refNFe`. Regras VD01-10/-20 e VD03-05/-10/-20/-30 (2a onda, aplicadas desde o
//! PL_010i), BC01-10 (3a onda, pela data) e a volta pela leitura. Pedidos com documentos e nomes ficticios; o caso-base
//! e' o `venda_abate_antecipado` de `tests/casos/nfe_montar_fin.json`.

use rustnf::nfe::leitura::ler;
use rustnf::nfe::montagem::{conferir, montar, nota_de_json, ErroMontagem};
use serde_json::{json, Value};

const K1: &str = "35261011222333000181550010000040011123456789";
const K2: &str = "35261011222333000181550010000040021123456786";
/// Chave valida de NFC-e (modelo 65).
const K65: &str = "35261011222333000181650010000040011123456781";

fn base() -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/nfe_montar_fin.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == "venda_abate_antecipado")
        .unwrap()["entrada"]
        .clone()
}

/// A venda do caso-base em producao, no dia dado, com as chaves no item e nada no cabecalho.
fn no_item(emissao: &str, chaves: &[&str]) -> Value {
    let mut v = base();
    v["emissao"] = json!(emissao);
    v["tp_amb"] = json!(1);
    v.as_object_mut().unwrap().remove("pag_antecipado");
    v["itens"][0]["pag_antecipado"] = json!(chaves);
    v
}

fn regra(v: &Value) -> (String, String) {
    match nota_de_json(v).and_then(|n| montar(&n)) {
        Ok(_) => ("aceito".into(), String::new()),
        Err(ErroMontagem { campo, regra, .. }) => (campo, regra),
    }
}

/// Com `RUSTNF_XSD_SAIDA`, grava o XML montado para a conferencia no XSD oficial (fora do `cargo test`).
fn gravar(nome: &str, xml: &str) {
    if let Ok(d) = std::env::var("RUSTNF_XSD_SAIDA") {
        std::fs::write(std::path::Path::new(&d).join(format!("{nome}.xml")), xml).unwrap();
    }
}

fn r(campo: &str, regra: &str) -> (String, String) {
    (campo.into(), regra.into())
}

#[test]
fn o_grupo_do_item_sai_no_fim_do_det_e_volta_pela_leitura() {
    let n = nota_de_json(&no_item("2026-12-15T10:00:00-03:00", &[K1, K2])).unwrap();
    assert_eq!(n.itens[0].pag_antecipado, [K1, K2]);
    let m = montar(&n).unwrap();
    let grupo = format!(
        "<gPagAntecipado><gRefNFe><refNFe>{K1}</refNFe></gRefNFe><gRefNFe><refNFe>{K2}</refNFe></gRefNFe>\
         </gPagAntecipado></det>"
    );
    assert!(m.xml.contains(&grupo), "{}", m.xml);
    assert_eq!(m.xml.matches("<gPagAntecipado>").count(), 1, "{}", m.xml);
    gravar("a_dois_no_item", &m.xml);
    assert!(conferir(&n).is_empty(), "{:?}", conferir(&n));
    let lida = ler(m.xml.as_bytes()).unwrap();
    assert_eq!(lida.itens[0].pagamento_antecipado, [K1, K2]);
    assert!(lida.ide.pagamento_antecipado.is_empty());
}

/// A chave com mascara sai limpa no XML (o XSD so' aceita os 44 digitos).
#[test]
fn a_chave_sai_so_com_os_digitos() {
    let com_mascara = "3526 1011 2223 3300 0181 5500 1000 0040 0111 2345 6789";
    let m = montar(&nota_de_json(&no_item("2026-12-15T10:00:00-03:00", &[com_mascara])).unwrap())
        .unwrap();
    assert!(
        m.xml.contains(&format!("<refNFe>{K1}</refNFe>")),
        "{}",
        m.xml
    );
}

/// Antes do PL_010i o schema nao conhece o grupo no item: rejeicao 225. No dia do PL_010i, monta.
#[test]
fn no_item_so_a_partir_do_pl010i() {
    assert_eq!(
        regra(&no_item("2026-12-13T23:59:00-03:00", &[K1])),
        r("gPagAntecipado", "225")
    );
    assert_eq!(
        regra(&no_item("2026-12-14T00:00:00-03:00", &[K1])),
        r("aceito", "")
    );
    // homologacao abre antes (07/12/2026)
    let mut v = no_item("2026-12-07T10:00:00-03:00", &[K1]);
    v["tp_amb"] = json!(2);
    assert_eq!(regra(&v), r("aceito", ""));
    v["emissao"] = json!("2026-12-06T23:59:00-03:00");
    assert_eq!(regra(&v), r("gPagAntecipado", "225"));
}

/// VD01-20 (1338): no cabecalho e no item ao mesmo tempo.
#[test]
fn cabecalho_e_item_ao_mesmo_tempo_e_1338() {
    let mut v = no_item("2026-12-15T10:00:00-03:00", &[K1]);
    v["pag_antecipado"] = json!([K2]);
    assert_eq!(regra(&v), r("gPagAntecipado", "1338"));
}

/// BC01-10 (1290, 3a onda): o grupo do cabecalho deixa de ser aceito em 26/04/2027 (producao) e 29/03/2027
/// (homologacao); na vespera ainda monta.
#[test]
fn cabecalho_recusado_a_partir_da_3a_onda() {
    let mut v = base();
    v["tp_amb"] = json!(1);
    v["emissao"] = json!("2027-04-25T23:59:00-03:00");
    assert_eq!(regra(&v), r("aceito", ""));
    v["emissao"] = json!("2027-04-26T00:00:00-03:00");
    assert_eq!(regra(&v), r("gPagAntecipado", "1290"));
    v["tp_amb"] = json!(2);
    v["emissao"] = json!("2027-03-29T00:00:00-03:00");
    assert_eq!(regra(&v), r("gPagAntecipado", "1290"));
    v["emissao"] = json!("2027-03-28T23:59:00-03:00");
    assert_eq!(regra(&v), r("aceito", ""));
    // no item, na 3a onda, monta
    assert_eq!(
        regra(&no_item("2027-04-26T10:00:00-03:00", &[K1])),
        r("aceito", "")
    );
}

/// 11BC01-10 / VD01-10 (1146): a NFC-e nao abate antecipacao, nem no cabecalho nem no item.
#[test]
fn nfce_com_antecipacao_e_1146() {
    let mut v = no_item("2026-12-15T10:00:00-03:00", &[K1]);
    v["modelo"] = json!(65);
    v["tp_imp"] = json!(4);
    assert_eq!(regra(&v), r("gPagAntecipado", "1146"));
    let mut v = base();
    v["modelo"] = json!(65);
    v["tp_imp"] = json!(4);
    assert_eq!(regra(&v), r("gPagAntecipado", "1146"));
}

/// VD03-10 (1340), VD03-20 (1341), VD03-05 (1339) e o limite de 99 do XSD.
#[test]
fn as_chaves_do_item_sao_conferidas() {
    let dia = "2026-12-15T10:00:00-03:00";
    let dv_errado = "35261011222333000181550010000040011123456788";
    assert_eq!(
        regra(&no_item(dia, &[K1, dv_errado])),
        r("gPagAntecipado", "1340")
    );
    assert_eq!(regra(&no_item(dia, &[K65])), r("gPagAntecipado", "1341"));
    assert_eq!(
        regra(&no_item(dia, &[K1, K2, K1])),
        r("gPagAntecipado", "1339")
    );
    let cem: Vec<String> = (1..=100)
        .map(|i| {
            let b = format!("3526101122233300018155001{i:09}112345678");
            let mut s = 0;
            let mut w = 2;
            for ch in b.chars().rev() {
                s += ch.to_digit(10).unwrap() * w;
                w = if w < 9 { w + 1 } else { 2 };
            }
            let dv = match s % 11 {
                0 | 1 => 0,
                x => 11 - x,
            };
            format!("{b}{dv}")
        })
        .collect();
    let mut v = no_item(dia, &[]);
    v["itens"][0]["pag_antecipado"] = json!(cem[..99]);
    assert_eq!(regra(&v), r("aceito", ""));
    gravar(
        "b_99_no_item",
        &montar(&nota_de_json(&v).unwrap()).unwrap().xml,
    );
    v["itens"][0]["pag_antecipado"] = json!(cem);
    assert_eq!(regra(&v), r("gPagAntecipado", ""));
}

/// VD03-30 (1342): a nota nao abate a si mesma.
#[test]
fn a_propria_chave_e_1342() {
    let m = montar(&nota_de_json(&no_item("2026-12-15T10:00:00-03:00", &[])).unwrap()).unwrap();
    let v = no_item("2026-12-15T10:00:00-03:00", &[K1, &m.chave]);
    assert_eq!(regra(&v), r("gPagAntecipado", "1342"));
}

/// A lista com item que nao e' texto e' recusada com o nome do campo (antes o item sumia calado).
#[test]
fn chave_que_nao_e_texto_e_recusada() {
    let mut v = no_item("2026-12-15T10:00:00-03:00", &[K1]);
    v["itens"][0]["pag_antecipado"] = json!([K1, 123]);
    assert_eq!(regra(&v), r("pag_antecipado", ""));
    let mut v = base();
    v["pag_antecipado"] = json!([K1, null]);
    assert_eq!(regra(&v), r("pag_antecipado", ""));
    v["pag_antecipado"] = json!(K1);
    assert_eq!(regra(&v), r("pag_antecipado", ""));
}
