// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tabela embarcada das aliquotas: `tests/casos/reforma_embarcadas.json`.

use rustnf::reforma::aliquotas::{
    aliquotas, aliquotas_com, embarcadas, publicadas_de_json, redutor_compra_gov,
};
use rustnf::reforma::calculo::{ibscbs_do_item, EntradaItem};
use serde_json::Value;

/// Os casos de janeiro e fevereiro de 2027 daqui sao os do inicio da cobranca da LC 214/2025 (1o/1/2027).
fn pela_lei(f: impl FnOnce()) {
    use rustnf::reforma::calendario::{com_inicio_fixo_em, INICIO_COBRANCA_LEI};
    com_inicio_fixo_em(INICIO_COBRANCA_LEI, f);
}

#[test]
fn embarcadas_contrato() {
    pela_lei(|| {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/casos/reforma_embarcadas.json");
        let j: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        for c in j["casos"].as_array().unwrap() {
            let (pubs, emb) = (publicadas_de_json(&c["pub"]), publicadas_de_json(&c["emb"]));
            let r = aliquotas_com(c["data"].as_str().unwrap(), Some(&pubs), &emb, false);
            match &c["e"] {
                Value::String(regra) => assert_eq!(&r.unwrap_err().regra, regra, "{}", c["nome"]),
                e => {
                    let a = r.unwrap_or_else(|x| panic!("{}: {x}", c["nome"]));
                    let mut d = a.para_json();
                    d.as_object_mut().unwrap().remove("motivo");
                    assert_eq!(&d, e, "{}", c["nome"]);
                    assert_eq!(
                        a.avisos.len() as u64,
                        c["n_avisos"].as_u64().unwrap(),
                        "{}: {:?}",
                        c["nome"],
                        a.avisos
                    );
                    if let Some(m) = c.get("aviso").and_then(Value::as_str) {
                        assert!(
                            a.avisos.iter().any(|x| x.contains(m)),
                            "{}: {:?}",
                            c["nome"],
                            a.avisos
                        );
                    }
                    if let Some(f) = c.get("fonte").and_then(Value::as_str) {
                        assert!(a.fonte.contains(f), "{}: {}", c["nome"], a.fonte);
                    }
                }
            }
        }
    });
}

/// Ratchet do embarque: toda entrada leva a fonte e passa pela regra do ano.
#[test]
fn tabela_embarcada_tem_fonte_e_e_valida() {
    for (ano, p) in embarcadas() {
        assert!(
            p.fonte.as_deref().is_some_and(|f| !f.trim().is_empty()),
            "embarcadas[{ano}] sem fonte"
        );
        let a = aliquotas(&format!("{ano}-12-31"), None, false).unwrap();
        assert!(a.confirmado, "{ano}: {}", a.motivo);
    }
}

fn contrato() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/reforma_embarcadas.json");
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

/// A tabela DO CRATE (Resolucao do Senado Federal n. 61/2026: CBS de 2027; 2028 fora): secao `lib` do contrato.
#[test]
fn tabela_do_crate_res_sf_61_2026() {
    pela_lei(|| {
        let j = contrato();
        let casos = j["lib"].as_array().unwrap();
        for c in casos {
            let pubs = publicadas_de_json(&c["pub"]);
            let a = aliquotas(c["data"].as_str().unwrap(), Some(&pubs), false)
                .unwrap_or_else(|x| panic!("{}: {x}", c["nome"]));
            let mut d = a.para_json();
            d.as_object_mut().unwrap().remove("motivo");
            assert_eq!(d, c["e"], "{}", c["nome"]);
            assert_eq!(
                a.avisos.len() as u64,
                c["n_avisos"].as_u64().unwrap(),
                "{}: {:?}",
                c["nome"],
                a.avisos
            );
            if let Some(m) = c.get("aviso").and_then(Value::as_str) {
                assert!(
                    a.avisos.iter().any(|x| x.contains(m)),
                    "{}: {:?}",
                    c["nome"],
                    a.avisos
                );
            }
            if let Some(f) = c.get("fonte").and_then(Value::as_str) {
                assert!(a.fonte.contains(f), "{}: {}", c["nome"], a.fonte);
            }
        }
        assert_eq!(casos.len(), 5);
    });
}

#[test]
fn redutor_compra_gov_embarcado() {
    pela_lei(|| {
        let j = contrato();
        let casos = j["redutor"].as_array().unwrap();
        for c in casos {
            let r = redutor_compra_gov(c["data"].as_str().unwrap()).unwrap();
            match c["e"].as_str() {
                None => assert!(r.is_none(), "{c}"),
                Some(e) => {
                    let (p, fonte) = r.unwrap_or_else(|| panic!("{c}"));
                    assert_eq!(p, e, "{c}");
                    if let Some(f) = c.get("fonte").and_then(Value::as_str) {
                        assert!(fonte.contains(f), "{c}");
                    }
                }
            }
        }
        assert_eq!(casos.len(), 4);
        assert!(redutor_compra_gov("data ruim").is_err());
    });
}

/// Redutor de 2027 (art. 472) x art. 473 por ente, CBS embarcada (sem `publicadas`): esperado a mao no contrato.
#[test]
fn compra_gov_2027_redutor_e_art473() {
    let j = contrato();
    let casos = j["compra_gov_2027"].as_array().unwrap();
    for c in casos {
        let e = &c["entrada"];
        assert_eq!(
            e["compra_gov"]["p_redutor"].as_str(),
            redutor_compra_gov(e["data"].as_str().unwrap())
                .unwrap()
                .map(|x| x.0)
        );
        let it = ibscbs_do_item(&EntradaItem::de_json(e).unwrap())
            .unwrap_or_else(|x| panic!("{c}: {x}"));
        let tags: std::collections::BTreeMap<String, String> = it
            .tags()
            .into_iter()
            .map(|(k, v)| (k.replace("IBSCBS/gIBSCBS/", ""), v))
            .collect();
        for (k, v) in c["e"].as_object().unwrap() {
            assert_eq!(
                tags.get(k).map(String::as_str),
                v.as_str(),
                "ente {}: {k}",
                c["ente"]
            );
        }
    }
    assert_eq!(casos.len(), 4);
}
