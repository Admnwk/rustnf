// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A conferencia da assinatura amarra o que foi assinado ao documento, e o A1 aberto do .pfx e' o certificado da
//! propria chave.

use std::path::PathBuf;

use base64::Engine;
use chrono::Utc;
use rustnf::assinatura::cert_a1;
use rustnf::assinatura::xmldsig::{self, Algoritmo};
use rustnf::nfse::{montar_no_dia, Dps};
use serde_json::Value;
use sha1::{Digest, Sha1};

fn a1() -> cert_a1::Certificado {
    let pfx = cert_a1::gerar_teste(
        "11222333000181",
        "OFICINA TESTE",
        "teste",
        365,
        true,
        false,
        Utc::now(),
    )
    .unwrap();
    cert_a1::carregar(&pfx, "teste").unwrap()
}

fn dps_assinada(a: &cert_a1::Certificado) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfse_nacional.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let d: Dps = serde_json::from_value(c["dps"][0]["entrada"].clone()).unwrap();
    let xml = montar_no_dia(&d, chrono::NaiveDate::from_ymd_opt(2026, 10, 2).unwrap()).unwrap();
    xmldsig::assinar(&xml, &a.chave, &a.cert_der, "infDPS", Algoritmo::Sha1, None).unwrap()
}

/// O `<infDPS ...>...</infDPS>` inteiro do XML.
fn inf_dps(xml: &str) -> &str {
    let i = xml.find("<infDPS").unwrap();
    let f = xml.find("</infDPS>").unwrap() + "</infDPS>".len();
    &xml[i..f]
}

#[test]
fn outro_infdps_ao_lado_do_assinado_e_recusado() {
    let a = a1();
    let s = dps_assinada(&a);
    assert!(xmldsig::conferido(&s));
    let original = inf_dps(&s).to_string();
    // um segundo infDPS, com outro Id e outro valor, antes do assinado: quem le o primeiro le o falso
    let id = original
        .split("Id=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let falso = original
        .replace(id, &format!("{}9", &id[..id.len() - 1]))
        .replace("<vServ>150.00</vServ>", "<vServ>15.00</vServ>");
    assert_ne!(falso, original);
    let embrulhado = s.replacen(&original, &format!("{falso}{original}"), 1);
    let r = xmldsig::conferir(&embrulhado);
    assert_eq!(r.len(), 1);
    assert!(!r[0].ok, "o falso passou ao lado do assinado");
}

#[test]
fn signedinfo_com_duas_reference_e_recusado() {
    let a = a1();
    let s = dps_assinada(&a);
    // uma 2a Reference a um elemento fora do infDPS, com digest e assinatura validos
    let com_extra = s.replacen(
        "</infDPS>",
        "</infDPS><extra Id=\"X1\">valor certo</extra>",
        1,
    );
    let doc = xmldsig::ler(&com_extra).unwrap();
    let extra = doc
        .descendants()
        .find(|n| n.tag_name().name() == "extra")
        .unwrap();
    let digest = base64::engine::general_purpose::STANDARD.encode(Sha1::digest(
        xmldsig::c14n(extra, false, false, None).as_bytes(),
    ));
    let ref2 = format!(
        "<Reference URI=\"#X1\"><Transforms><Transform Algorithm=\"{c14n}\"/></Transforms><DigestMethod Algorithm=\"http://www.w3.org/2000/09/xmldsig#sha1\"/><DigestValue>{digest}</DigestValue></Reference>",
        c14n = xmldsig::C14N
    );
    let com_ref2 = com_extra.replacen("</Reference>", &format!("</Reference>{ref2}"), 1);
    let doc = xmldsig::ler(&com_ref2).unwrap();
    let si = doc
        .descendants()
        .find(|n| n.tag_name().name() == "SignedInfo")
        .unwrap();
    let valor = base64::engine::general_purpose::STANDARD.encode(xmldsig::assinar_sha1(
        &a.chave,
        xmldsig::c14n(si, false, false, None).as_bytes(),
    ));
    let i = com_ref2.find("<SignatureValue>").unwrap() + "<SignatureValue>".len();
    let f = com_ref2.find("</SignatureValue>").unwrap();
    let assinado = format!("{}{valor}{}", &com_ref2[..i], &com_ref2[f..]);
    // o conteudo da 2a Reference muda depois da assinatura
    let adulterado = assinado.replace("valor certo", "valor falso");
    assert!(
        !xmldsig::conferido(&adulterado),
        "a 2a Reference nao foi conferida"
    );
}

#[test]
fn pfx_com_o_vinculo_no_certificado_da_ac_abre_com_o_titular_da_chave() {
    use p12_keystore::{KeyStore, KeyStoreEntry, Pkcs12ImportPolicy, PrivateKeyChain};
    let pfx = cert_a1::gerar_teste(
        "11222333000181",
        "OFICINA TESTE",
        "teste",
        365,
        true,
        false,
        Utc::now(),
    )
    .unwrap();
    let ks = KeyStore::from_pkcs12(&pfx, "teste", Pkcs12ImportPolicy::Relaxed).unwrap();
    let (_, cadeia) = ks.private_key_chain().unwrap();
    assert_eq!(cadeia.certs().len(), 2);
    // o arquivo marca a AC como o certificado da chave (exportacao torta): a AC nao e' o titular
    let invertida = PrivateKeyChain::new(
        cadeia.local_key_id().clone(),
        cadeia.key().clone(),
        cadeia.certs().iter().rev().cloned().collect::<Vec<_>>(),
    );
    let mut novo = KeyStore::new();
    novo.add_entry("x", KeyStoreEntry::PrivateKeyChain(invertida));
    let torto = novo.writer("teste").write().unwrap();
    // o titular e' o certificado da chave, achado entre os do arquivo; a AC fica na cadeia
    let c = cert_a1::carregar(&torto, "teste").unwrap();
    let (_, x) = x509_parser::parse_x509_certificate(&c.cert_der).unwrap();
    assert!(
        x.subject().to_string().contains("OFICINA TESTE"),
        "abriu com o titular {}",
        x.subject()
    );
    assert_eq!(c.cadeia_der.len(), 1);
    let (_, ac) = x509_parser::parse_x509_certificate(&c.cadeia_der[0]).unwrap();
    assert!(ac.subject().to_string().contains("AC TESTE"));
}
