// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Regras que o `conferir` lista antes do envio, com o `cStat` de cada caso escrito a mao do texto da norma
//! (`casos/nfe_conferir_regras.json`): a aliquota do IBS e da CBS pela data da EMISSAO (NT 2025.002 v1.62, UB18-10,
//! UB18-20, UB37-10, UB37-20, UB56-10 e UB56-20), o CST da operacao com nao contribuinte (N12-70), o pagamento por
//! finalidade (YA02-04, YA03-20, YA03-30 e YA09-10) e o indicador de presenca (B25b-10 e B25b-30).
#![cfg(feature = "nfe")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rustnf::nfe::montagem::{conferir, montar, nota_de_json};
use serde_json::{json, Value};

fn casos(secao: &str) -> Vec<Value> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/nfe_conferir_regras.json");
    let j: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    j[secao].as_array().unwrap().clone()
}

fn entrada(secao: &str, nome: &str) -> Value {
    casos(secao)
        .into_iter()
        .find(|c| c["nome"] == nome)
        .unwrap_or_else(|| panic!("sem {nome}"))["entrada"]
        .clone()
}

/// Os codigos da lista, em ordem e sem repetir; a linha sem codigo entra inteira.
fn codigos(e: &Value) -> Vec<String> {
    let mut v: Vec<String> = conferir(&nota_de_json(e).unwrap())
        .iter()
        .map(|l| {
            l.split_once("-Rejeicao: ")
                .map_or(l.clone(), |(c, _)| c.to_string())
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

#[test]
fn os_casos_da_norma() {
    let mut vistos = 0;
    for secao in ["aliquota_pela_emissao", "cst_e_pagamento", "presenca"] {
        for c in casos(secao) {
            assert_eq!(
                json!(codigos(&c["entrada"])),
                c["cstat"],
                "{secao}: {}",
                c["nome"]
            );
            vistos += 1;
        }
    }
    assert!(vistos > 90, "{vistos}");
}

/// O item calculado de um lado da virada e emitido do outro: a montagem recusa a primeira aliquota errada, com o campo, a
/// rejeicao e os numeros.
#[test]
fn a_montagem_recusa_a_aliquota_da_outra_data() {
    let e = entrada("aliquota_pela_emissao", "item de dezembro na nota de marco");
    let erro = montar(&nota_de_json(&e).unwrap()).unwrap_err();
    assert_eq!(
        (erro.campo.as_str(), erro.regra.as_str()),
        ("pIBSUF", "1026")
    );
    assert_eq!(
        erro.mensagem,
        "Aliquota do IBS da UF invalida [nItem: 1]: na data da emissao, pIBSUF 0.1000% em 2027: a lei fixa 0.0500%"
    );
    // so' o segundo item: o aviso diz qual
    let e = entrada("aliquota_pela_emissao", "so' o segundo item");
    let lista = conferir(&nota_de_json(&e).unwrap());
    assert!(
        lista.len() == 1 && lista.iter().all(|l| l.contains("[nItem: 2]")),
        "{lista:?}"
    );
}

/// Ate 28/02/2027 a recusa diz as duas aliquotas que a SEFAZ aceita.
#[test]
fn a_recusa_de_janeiro_diz_as_duas_aliquotas() {
    for (nome, esperado) in [
        (
            "ibs que nao e' de 2026 nem de 2027 em janeiro",
            "pIBSUF 0.2000% em 2027-01 (periodo de testes: regras de 2026): a lei fixa 0.1000% ou 0.0500%",
        ),
        (
            "cbs que nao e' de 2026 nem de 2027 em janeiro",
            "pCBS 9.2000% em 2027-01 (periodo de testes: regras de 2026): a aliquota vigente e' 0.9000% ou 10.4000%",
        ),
    ] {
        let e = entrada("aliquota_pela_emissao", nome);
        let lista = conferir(&nota_de_json(&e).unwrap());
        assert!(lista.iter().any(|l| l.contains(esperado)), "{lista:?}");
    }
}

/// CST 51 so' com o `vICMSOp`: em RJ, SP e PR o `vICMSDif` e o `vICMS` saem 0,00 no XML, e a conta da 353 vale para eles.
/// Nas outras UF os dois campos nao saem, e a excecao da regra se aplica.
#[test]
fn diferimento_so_com_a_operacao() {
    let mut e = entrada("cst_e_pagamento", "exc 7 cst 51 na operacao interna");
    e["itens"][0]["icms"] =
        json!({"codigo": "51", "vbc": "31.80", "p_icms": "18", "v_icms_op": "5.72"});
    let erro = montar(&nota_de_json(&e).unwrap()).unwrap_err();
    assert_eq!((erro.campo.as_str(), erro.regra.as_str()), ("vICMS", "353"));
    e["itens"][0]["icms"]["p_dif"] = json!("100");
    e["itens"][0]["icms"]["v_icms_dif"] = json!("5.72");
    montar(&nota_de_json(&e).unwrap()).unwrap();
}
