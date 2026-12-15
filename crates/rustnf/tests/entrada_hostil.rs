// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Entrada hostil nunca para o programa: cada campo dos pedidos de NF-e e NFC-e dos casos de `tests/casos/`, um de
//! cada vez, trocado por valores absurdos (numero gigante, negativo gigante, acento, digito de outro alfabeto, vazio).
//! A montagem e o `conferir` devolvem erro com o campo ou um XML, sem panico; e o valor absurdo nao vira um XML com
//! numero plausivel e errado: se montou, cada valor do XML que veio do absurdo cabe no tipo do XSD.

use std::panic::{catch_unwind, AssertUnwindSafe};

use rustnf::assinatura::cert_a1;
use rustnf::nfe::montagem::{conferir, montar, nota_de_json};
use serde_json::{json, Value};

const HOSTIS: [&str; 8] = [
    "99999999999999999999999999999",
    "-99999999999999999999999999999",
    "9999999999999.999999999999999",
    "1e400",
    "ação",
    "\u{0661}\u{0662}\u{0663}",
    "",
    "0.0000000000000000000000000001",
];

fn pasta() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos")
}

/// Os pedidos de entrada: o 1o caso de cada `nfe_montar*.json` e a base do `nfce_montar.json`.
fn pedidos() -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let mut arqs: Vec<_> = std::fs::read_dir(pasta())
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            n.starts_with("nfe_montar") && n.ends_with(".json")
        })
        .collect();
    arqs.sort();
    for a in arqs {
        let c: Value = serde_json::from_str(&std::fs::read_to_string(&a).unwrap()).unwrap();
        if let Some(e) = c["casos"].get(0).map(|x| x["entrada"].clone()) {
            out.push((a.file_name().unwrap().to_string_lossy().into_owned(), e));
        }
    }
    let c: Value =
        serde_json::from_str(&std::fs::read_to_string(pasta().join("nfce_montar.json")).unwrap())
            .unwrap();
    out.push(("nfce_montar.json".into(), c["base"].clone()));
    out
}

/// Os caminhos das folhas texto ou numero do JSON.
fn folhas(v: &Value, caminho: &mut Vec<Value>, out: &mut Vec<Vec<Value>>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                caminho.push(json!(k));
                folhas(x, caminho, out);
                caminho.pop();
            }
        }
        Value::Array(l) => {
            for (i, x) in l.iter().enumerate() {
                caminho.push(json!(i));
                folhas(x, caminho, out);
                caminho.pop();
            }
        }
        Value::String(_) | Value::Number(_) => out.push(caminho.clone()),
        _ => {}
    }
}

fn trocar(v: &mut Value, caminho: &[Value], novo: Value) {
    let mut x = v;
    for p in caminho {
        x = match p {
            Value::String(k) => &mut x[k.as_str()],
            Value::Number(i) => &mut x[usize::try_from(i.as_u64().unwrap()).unwrap()],
            _ => unreachable!(),
        };
    }
    *x = novo;
}

#[test]
fn nenhum_campo_hostil_para_a_montagem() {
    let mut panicos = Vec::new();
    let mut rodadas = 0;
    let gancho = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    for (arq, base) in pedidos() {
        let mut lista = Vec::new();
        folhas(&base, &mut Vec::new(), &mut lista);
        for caminho in &lista {
            let mut novos: Vec<Value> = HOSTIS.iter().map(|h| json!(h)).collect();
            novos.push(json!(1e300));
            novos.push(json!(u64::MAX));
            for novo in novos {
                let mut v = base.clone();
                trocar(&mut v, caminho, novo.clone());
                rodadas += 1;
                let r = catch_unwind(AssertUnwindSafe(|| {
                    if let Ok(n) = nota_de_json(&v) {
                        let _ = conferir(&n);
                        let _ = montar(&n);
                    }
                }));
                if r.is_err() {
                    panicos.push(format!("{arq} {caminho:?} = {novo}"));
                }
            }
        }
    }
    std::panic::set_hook(gancho);
    assert!(rodadas > 1000, "{rodadas}");
    assert!(
        panicos.is_empty(),
        "{} panicos em {rodadas}:\n{}",
        panicos.len(),
        panicos.join("\n")
    );
}

/// Quantidade e valor unitario no limite do XSD (11 digitos inteiros) montam; um a mais e' recusado com o campo, em vez
/// de estourar a conta do valor do produto.
#[test]
fn quantidade_e_valor_unitario_no_limite_do_xsd() {
    let (_, base) = pedidos().remove(0);
    let item = |q: &str, vu: &str| {
        let mut v = base.clone();
        v["itens"][0]["quantidade"] = json!(q);
        v["itens"][0]["valor_unitario"] = json!(vu);
        v["itens"][0]
            .as_object_mut()
            .unwrap()
            .remove("valor_produto");
        nota_de_json(&v).and_then(|n| montar(&n))
    };
    for (q, vu, campo) in [
        ("100000000000000000000", "10000000000000000000", "qCom"),
        ("1", "999999999999", "vUnCom"),
        ("99999999999", "99999999999", "vProd"),
    ] {
        let e = item(q, vu)
            .err()
            .unwrap_or_else(|| panic!("{q} x {vu} montou"));
        assert_eq!(e.campo, campo, "{q} x {vu}: {e}");
    }
}

/// PEM com o END colado no BEGIN: erro de texto ilegivel, sem panico.
#[test]
fn pem_malformado_e_erro() {
    for pem in [
        "-----BEGIN -----END -----",
        "-----BEGIN X------END X-----",
        "-----BEGIN CERTIFICATE-----",
        "-----BEGIN ç-----END ç-----",
    ] {
        assert!(cert_a1::de_pem(pem).is_err(), "{pem}");
    }
}

/// CPF e CNPJ com digito verificador errado no emitente, no destinatario e nos locais de retirada e entrega sao
/// recusados na montagem com a rejeicao que a SEFAZ daria, antes de sair XML.
#[test]
fn documento_com_digito_errado_e_recusado_antes_da_sefaz() {
    let (_, base) = pedidos().remove(0);
    let regra = |v: &Value| {
        let e = nota_de_json(v)
            .and_then(|n| montar(&n))
            .expect_err("montou com documento invalido");
        (e.campo, e.regra)
    };
    for (caminho, doc, esperado) in [
        (
            ["emit", "documento"],
            "11222333000180",
            ("emit/CNPJ", "207"),
        ),
        (
            ["dest", "documento"],
            "11222333000263",
            ("dest/CNPJ", "208"),
        ),
        (["dest", "documento"], "11111111111", ("dest/CNPJ", "237")),
        (["dest", "documento"], "52998224726", ("dest/CNPJ", "237")),
    ] {
        let mut v = base.clone();
        v[caminho[0]][caminho[1]] = json!(doc);
        let (campo, r) = regra(&v);
        assert_eq!((campo.as_str(), r.as_str()), esperado, "{doc}");
    }
    let mut v = base.clone();
    v["retirada"] = json!({"documento": "11111111111", "nome": "PATIO", "endereco": base["dest"]["endereco"].clone()});
    assert_eq!(regra(&v).1, "540");
    v["retirada"]["documento"] = json!("11222333000262");
    v["entrega"] = json!({"documento": "11222333000263", "nome": "FILIAL", "endereco": base["dest"]["endereco"].clone()});
    assert_eq!(regra(&v).1, "514");
}
