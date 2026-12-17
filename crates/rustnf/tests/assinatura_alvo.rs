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
    // um segundo infDPS, com outro Id e outro valor, antes do assinado: quem le o primeiro le o falso
    let (original, falso) = assinado_e_falso(&s);
    assert_ne!(falso, original);
    let embrulhado = s.replacen(&original, &format!("{falso}{original}"), 1);
    let r = xmldsig::conferir(&embrulhado);
    assert_eq!(r.len(), 1);
    assert!(!r[0].ok, "o falso passou ao lado do assinado");
}

/// O infDPS assinado e um falso de mesmo nome, com outro Id e outro valor.
fn assinado_e_falso(s: &str) -> (String, String) {
    let original = inf_dps(s).to_string();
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
    (original, falso)
}

#[test]
fn falso_de_mesmo_nome_em_outro_namespace_e_recusado() {
    let a = a1();
    let s = dps_assinada(&a);
    let (original, falso) = assinado_e_falso(&s);
    let falso = falso.replacen("<infDPS ", "<infDPS xmlns=\"\" ", 1);
    let embrulhado = s.replacen(&original, &format!("{falso}{original}"), 1);
    assert!(
        !xmldsig::conferido(&embrulhado),
        "o falso sem namespace passou"
    );
}

#[test]
fn falso_fora_do_grupo_do_assinado_e_recusado() {
    let a = a1();
    let s = dps_assinada(&a);
    let (original, falso) = assinado_e_falso(&s);
    // o assinado e a Signature dentro de um grupo; o falso fica como 1o filho do DPS
    let embrulhado = s
        .replacen(&original, &format!("{falso}<g>{original}"), 1)
        .replacen("</Signature></DPS>", "</Signature></g></DPS>", 1);
    assert_ne!(embrulhado, s);
    assert!(
        embrulhado.contains("</g></DPS>"),
        "a montagem do caso mudou"
    );
    assert!(
        !xmldsig::conferido(&embrulhado),
        "o falso fora do grupo passou"
    );
}

#[test]
fn reference_solta_fora_da_assinatura_nao_vale_para_o_falso() {
    let a = a1();
    let s = dps_assinada(&a);
    let (original, falso) = assinado_e_falso(&s);
    let id = falso
        .split("Id=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_string();
    let solta = format!("<Reference xmlns=\"http://www.w3.org/2000/09/xmldsig#\" URI=\"#{id}\"/>");
    let embrulhado = s.replacen(&original, &format!("{falso}{solta}{original}"), 1);
    assert!(!xmldsig::conferido(&embrulhado), "a Reference solta valeu");
}

#[test]
fn outro_de_mesmo_nome_depois_em_outro_grupo_nao_atrapalha() {
    // como o `infEvento` do `retEvento` (sem assinatura) depois do `evento` assinado no `procEventoNFe`
    let a = a1();
    let s = dps_assinada(&a);
    let corpo = &s[s.find("<DPS").unwrap()..];
    let proc = format!("<proc>{corpo}<ret><infDPS>resposta</infDPS></ret></proc>");
    assert!(
        xmldsig::conferido(&proc),
        "{:?}",
        xmldsig::conferir(&proc)[0].motivo
    );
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
