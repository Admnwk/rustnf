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

/// O regime normal sem o grupo do IBS/CBS (UB12-10, 1115): a conferencia nao recusa, porque a data varia por UF em homologacao e
/// nao existe em producao, mas a montagem avisa. As excecoes da regra e os outros regimes nao avisam.
#[test]
fn o_regime_normal_sem_o_ibscbs_se_avisa() {
    use rustnf::nfe::montagem::TipoAviso;
    let base = entrada("cst_e_pagamento", "cst 00 a nao contribuinte");
    let avisos = |e: &Value| -> Vec<String> {
        assert!(codigos(e).is_empty(), "{:?}", codigos(e));
        let m = montar(&nota_de_json(e).unwrap()).unwrap();
        (m.avisos.into_iter())
            .filter(|a| a.tipo == TipoAviso::SemIbsCbs)
            .map(|a| a.mensagem)
            .collect()
    };
    let com = |muda: &dyn Fn(&mut Value)| {
        let mut e = base.clone();
        muda(&mut e);
        e
    };
    let a = avisos(&base);
    assert_eq!(a.len(), 1, "{a:?}");
    assert!(
        a[0].starts_with("o item 1 vai sem")
            && a[0].contains("1115")
            && a[0].contains("homologacao"),
        "{a:?}"
    );
    let a = avisos(&com(&|e| e["tp_amb"] = json!(1)));
    assert_eq!(a.len(), 1, "{a:?}");
    assert!(
        a[0].contains("obrigatorio pela legislacao") && !a[0].contains("1115"),
        "{a:?}"
    );
    // a vespera da regra em homologacao, e a antevespera da obrigacao em producao
    for (amb, dia) in [(2, "2026-06-30"), (1, "2025-12-31")] {
        let e = com(&|e| {
            e["tp_amb"] = json!(amb);
            e["emissao"] = json!(format!("{dia}T10:30:00-03:00"));
        });
        let m = montar(&nota_de_json(&e).unwrap()).unwrap();
        assert!(
            m.avisos.iter().all(|a| a.tipo != TipoAviso::SemIbsCbs),
            "{dia}"
        );
    }
    let com_grupo = json!({
        "cst": "000", "cclass_trib": "000001", "vbc": "26.08", "data": "2026-10-03"
    });
    let e = com(&|e| e["itens"][0]["ibscbs"] = com_grupo.clone());
    assert!(avisos(&e).is_empty());
    // 12 itens, o segundo com o grupo: um aviso so', com os itens
    let e = com(&|e| {
        let item = e["itens"][0].clone();
        e["itens"] = json!(vec![item; 12]);
        e["itens"][1]["ibscbs"] = com_grupo.clone();
        e["pagamentos"][0]["valor"] = json!("381.60");
    });
    let a = avisos(&e);
    assert_eq!(a.len(), 1, "{a:?}");
    assert!(
        a[0].starts_with("os itens 1, 3, 4, 5, 6, 7, 8, 9, 10, 11 e mais 1 vao"),
        "{a:?}"
    );
    // excecao 1: a devolucao de nota anterior a 2027; a de nota de 2027 avisa
    for (mes, quantos) in [("2612", 0), ("2701", 1)] {
        let e = com(&|e| {
            e["fin_nfe"] = json!(4);
            e["refs_nfe"] = json!([chave_do_mes(mes)]);
            e["itens"][0]["cfop"] = json!("5202");
            e["pagamentos"] = json!([{"t_pag": "90", "valor": "0.00"}]);
        });
        let n = nota_de_json(&e).unwrap();
        let avisos = rustnf::nfe::montagem::avisos(&n);
        let achados = avisos.iter().filter(|a| a.tipo == TipoAviso::SemIbsCbs);
        assert_eq!(achados.count(), quantos, "{mes}");
    }
    // o Simples segue outra tabela
    let e = com(&|e| {
        e["emit"]["crt"] = json!(1);
        e["itens"][0]["icms"] = json!({"codigo": "102"});
    });
    let avisos = rustnf::nfe::montagem::avisos(&nota_de_json(&e).unwrap());
    assert!(avisos.iter().all(|a| a.tipo != TipoAviso::SemIbsCbs));
    // menos o que recolhe os dois pelo regime regular: esse destaca, e a falta se avisa
    let e = com(&|e| {
        e["emit"]["crt"] = json!(1);
        e["emit"]["tp_regime_ibscbs"] = json!(1);
        e["itens"][0]["icms"] = json!({"codigo": "102"});
    });
    let avisos = rustnf::nfe::montagem::avisos(&nota_de_json(&e).unwrap());
    let achados: Vec<_> = (avisos.iter().filter(|a| a.tipo == TipoAviso::SemIbsCbs)).collect();
    assert_eq!(achados.len(), 1, "{avisos:?}");
    assert!(
        achados[0].mensagem.contains("regime regular"),
        "{achados:?}"
    );
}

/// Uma chave de NF-e do mes (`AAMM`), com o digito verificador certo.
fn chave_do_mes(mes: &str) -> String {
    let c = format!("35{mes}1122233300018155001000000001112345678");
    assert_eq!(c.len(), 43);
    let soma: u32 = (c.bytes().rev().zip((2..=9).cycle()))
        .map(|(b, peso)| u32::from(b - b'0') * peso)
        .sum();
    let dv = match soma % 11 {
        0 | 1 => 0,
        r => 11 - r,
    };
    format!("{c}{dv}")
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
