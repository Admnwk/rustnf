// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Contrato de `assinatura::pem::remontar`: `tests/casos/pem.json`.

use rustnf::assinatura::pem::{remontar, remontar_bytes};
use serde_json::Value;

fn golden() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/casos/pem.json");
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

#[test]
fn contrato_remontar() {
    let g = golden();
    let casos = g["casos"].as_array().unwrap();
    assert!(casos.len() >= 24, "golden encolheu");
    for c in casos {
        let (e, esp) = (s(&c["entrada"]), s(&c["esperado"]));
        assert_eq!(remontar(e), esp, "{}", s(&c["nome"]));
        // bytes = latin-1; o golden e' todo <= U+00FF
        let lat = |t: &str| {
            t.chars()
                .map(|ch| u8::try_from(u32::from(ch)).unwrap())
                .collect::<Vec<u8>>()
        };
        assert_eq!(remontar_bytes(&lat(e)), lat(esp), "bytes {}", s(&c["nome"]));
    }
}

#[test]
fn bytes_fora_do_ascii_voltam_iguais() {
    let t = b"\xff\xfe nao e pem \x80";
    assert_eq!(remontar_bytes(t), b"\xff\xfe nao e pem \x80".to_vec());
}

/// O arquivo com o certificado velho e o renovado abre o que vence por ultimo, seja qual for a ordem dos apelidos.
#[test]
fn o_pfx_com_dois_pares_abre_o_que_vence_por_ultimo() {
    use p12_keystore::{KeyStore, KeyStoreEntry, Pkcs12ImportPolicy, PrivateKeyChain};
    let agora = chrono::Utc::now();
    let gerar = |titular: &str, dias, desde| {
        rustnf::assinatura::cert_a1::gerar_teste(
            "11222333000181",
            titular,
            "s",
            dias,
            true,
            false,
            desde,
        )
        .unwrap()
    };
    let velho = gerar("VELHO", 30, agora - chrono::Duration::days(400));
    let novo = gerar("NOVO", 365, agora);
    let ca = KeyStore::from_pkcs12(
        &gerar("AC", 7300, agora - chrono::Duration::days(500)),
        "s",
        Pkcs12ImportPolicy::Relaxed,
    )
    .unwrap();
    let ca = ca.private_key_chain().unwrap().1.certs().to_vec();
    for (do_velho, do_novo) in [("a", "b"), ("b", "a")] {
        let mut ks = KeyStore::new();
        for (apelido, pfx) in [(do_velho, &velho), (do_novo, &novo)] {
            let k = KeyStore::from_pkcs12(pfx, "s", Pkcs12ImportPolicy::Relaxed).unwrap();
            let (_, c) = k.private_key_chain().unwrap();
            // a AC, que dura mais, antes do certificado da chave
            let certs = [ca.clone(), c.certs().to_vec()].concat();
            let c = PrivateKeyChain::new(apelido.as_bytes().to_vec(), c.key().clone(), certs);
            ks.add_entry(apelido, KeyStoreEntry::PrivateKeyChain(c));
        }
        let pfx = ks.writer("s").write().unwrap();
        let c = rustnf::assinatura::cert_a1::carregar(&pfx, "s").unwrap();
        assert!(
            c.titular.contains("NOVO"),
            "{do_velho}/{do_novo}: {}",
            c.titular
        );
    }
}
