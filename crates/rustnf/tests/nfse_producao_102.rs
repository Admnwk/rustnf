// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Producao no leiaute 1.02: o cliente com `no_leiaute("nt009")` usa a Sefin `/v2`, monta a DPS e o pedido de evento
//! com `versao="1.02"` e aceita a chave nova; sem ele, producao segue no 1.01, nos endpoints em uso. Em producao o
//! cliente recusa, antes da rede, o documento da versao do outro endpoint. Cada caso tem a contraprova.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::Utc;
use rustnf::assinatura::cert_a1::{self, Certificado};
use rustnf::nfse::eventos::{self, DadosEvento};
use rustnf::nfse::sefin::{
    ClienteNfse, FalhaRede, Status, Transporte, SEFIN_PRODUCAO, SEFIN_PRODUCAO_102, SEFIN_RESTRITA,
};
use rustnf::nfse::{descompactar, Dps};
use serde_json::{json, Value};

const JUSTIFICATIVA: &str = "Erro na emissao da nota fiscal";

fn a1() -> Certificado {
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

type Pedidos = Arc<Mutex<Vec<(String, String, Option<Value>)>>>;

/// Guarda cada pedido e responde sempre uma recusa da Sefin: o que importa aqui e' para onde foi e o que foi.
#[derive(Clone, Default)]
struct Gravador {
    pedidos: Pedidos,
}

impl Gravador {
    fn quantos(&self) -> usize {
        self.pedidos.lock().unwrap().len()
    }

    /// (url, XML do corpo) do ultimo pedido; `campo` = o nome do Base64 no JSON.
    fn ultimo(&self, campo: &str) -> (String, String) {
        let p = self.pedidos.lock().unwrap();
        let (_, url, corpo) = p.last().expect("um pedido");
        let xml = descompactar(corpo.as_ref().unwrap()[campo].as_str().unwrap()).unwrap();
        (url.clone(), xml)
    }
}

#[async_trait]
impl Transporte for Gravador {
    async fn enviar(
        &self,
        metodo: &str,
        url: &str,
        corpo: Option<Vec<u8>>,
        _aceita: &str,
    ) -> Result<(u16, Vec<u8>), FalhaRede> {
        self.pedidos.lock().unwrap().push((
            metodo.into(),
            url.into(),
            corpo.map(|c| serde_json::from_slice(&c).unwrap()),
        ));
        Ok((
            400,
            br#"{"erros":[{"codigo":"E0001","descricao":"recusa de teste"}]}"#.to_vec(),
        ))
    }
}

fn cliente(ambiente: u8, leiaute: &str, sefin: Option<&str>) -> (ClienteNfse<Gravador>, Gravador) {
    let f = Gravador::default();
    let c = ClienteNfse::com_transporte(a1(), ambiente, sefin, f.clone())
        .unwrap()
        .no_leiaute(leiaute)
        .unwrap();
    (c, f)
}

fn dps(ambiente: u8, leiaute: &str) -> Dps {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfse_nacional.json");
    let casos: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut e = casos["dps_nt009"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["nome"] == "minima")
        .unwrap()["entrada"]
        .clone();
    e["ambiente"] = json!(ambiente);
    e["leiaute"] = json!(leiaute);
    serde_json::from_value(e).unwrap()
}

/// Chave do leiaute 1.02 (ambiente gerador 1) com o `codigo` antes do DV (modulo 11, `ord(c) - 48`).
fn chave_102(codigo: &str) -> String {
    let base = format!("355030812112223330001810000000000004261200001{codigo}");
    assert_eq!(base.len(), 49, "{base}");
    let s: u32 = base
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| (u32::from(b) - 48) * (2 + (i as u32 % 8)))
        .sum();
    let r = s % 11;
    format!("{base}{}", if r < 2 { 0 } else { 11 - r })
}

#[test]
fn base_da_sefin_pelo_leiaute() {
    assert_eq!(SEFIN_PRODUCAO_102, "https://sefin.nfse.gov.br/v2");
    assert_eq!(cliente(1, "nt009", None).0.sefin, SEFIN_PRODUCAO_102);
    // contraprova: o padrao e o "producao" ficam nos endpoints em uso; a restrita tem um endereco so'
    assert_eq!(cliente(1, "auto", None).0.sefin, SEFIN_PRODUCAO);
    assert_eq!(cliente(1, "producao", None).0.sefin, SEFIN_PRODUCAO);
    assert_eq!(cliente(2, "nt009", None).0.sefin, SEFIN_RESTRITA);
    // base passada de fora (servidor de teste) nao muda
    assert_eq!(
        cliente(1, "nt009", Some("http://127.0.0.1:9")).0.sefin,
        "http://127.0.0.1:9"
    );
    // voltar ao 1.01 volta a base
    let (c, _) = cliente(1, "nt009", None);
    assert_eq!(c.no_leiaute("auto").unwrap().sefin, SEFIN_PRODUCAO);
    let e = ClienteNfse::com_transporte(a1(), 1, None, Gravador::default())
        .unwrap()
        .no_leiaute("1.02")
        .err()
        .unwrap();
    assert_eq!(e.campo, "leiaute");
}

#[tokio::test]
async fn emissao_em_producao_102_vai_ao_v2_com_versao_102() {
    let (c, f) = cliente(1, "nt009", None);
    let r = c.emitir(&dps(1, "auto")).await;
    assert_eq!(r.status, Status::Rejeitada, "{}", r.frase);
    let (url, xml) = f.ultimo("dpsXmlGZipB64");
    assert_eq!(url, format!("{SEFIN_PRODUCAO_102}/nfse"));
    assert!(xml.contains(r#"versao="1.02""#), "{xml}");
    assert!(xml.contains("<tpAmb>1</tpAmb>"), "{xml}");
    // contraprova: sem o leiaute, a DPS em "auto" vai aos endpoints em uso no 1.01
    let (c, f) = cliente(1, "auto", None);
    let r = c.emitir(&dps(1, "auto")).await;
    assert_eq!(r.status, Status::Rejeitada, "{}", r.frase);
    let (url, xml) = f.ultimo("dpsXmlGZipB64");
    assert_eq!(url, format!("{SEFIN_PRODUCAO}/nfse"));
    assert!(xml.contains(r#"versao="1.01""#), "{xml}");
}

#[tokio::test]
async fn producao_recusa_a_versao_do_outro_endpoint_sem_rede() {
    let (c, f) = cliente(1, "nt009", None);
    let r = c.emitir(&dps(1, "producao")).await;
    assert_eq!(r.status, Status::Erro);
    assert!(r.frase.contains("1.01"), "{}", r.frase);
    let (c2, f2) = cliente(1, "auto", None);
    let r = c2.emitir(&dps(1, "nt009")).await;
    assert_eq!(r.status, Status::Erro);
    assert!(r.frase.contains("nt009"), "{}", r.frase);
    assert_eq!(f.quantos() + f2.quantos(), 0);
    // contraprova: na restrita o cliente nao confere a versao (o esquema dela decide)
    let (c3, f3) = cliente(2, "auto", None);
    let r = c3.emitir(&dps(2, "nt009")).await;
    assert_eq!(r.status, Status::Rejeitada, "{}", r.frase);
    assert_eq!(f3.quantos(), 1);
}

#[tokio::test]
async fn cancelamento_em_producao_102_com_chave_nova() {
    let ch = chave_102("A1Z9");
    let (c, f) = cliente(1, "nt009", None);
    let r = c.cancelar(&ch, "1", JUSTIFICATIVA).await;
    assert_eq!(r.status, Status::Rejeitada, "{}", r.frase);
    let (url, xml) = f.ultimo("pedidoRegistroEventoXmlGZipB64");
    assert_eq!(url, format!("{SEFIN_PRODUCAO_102}/nfse/{ch}/eventos"));
    assert!(xml.contains(r#"versao="1.02""#), "{xml}");
    // contraprova: no 1.01 a chave com letra no codigo e' recusada sem rede, e a so' de digitos vai no 1.01
    let (c, f) = cliente(1, "auto", None);
    let r = c.cancelar(&ch, "1", JUSTIFICATIVA).await;
    assert_eq!(r.status, Status::Erro);
    assert_eq!(f.quantos(), 0);
    let antiga = chave_102("0000");
    let r = c.cancelar(&antiga, "1", JUSTIFICATIVA).await;
    assert_eq!(r.status, Status::Rejeitada, "{}", r.frase);
    let (url, xml) = f.ultimo("pedidoRegistroEventoXmlGZipB64");
    assert_eq!(url, format!("{SEFIN_PRODUCAO}/nfse/{antiga}/eventos"));
    assert!(xml.contains(r#"versao="1.01""#), "{xml}");
}

#[tokio::test]
async fn pedido_de_evento_de_outra_versao_e_recusado_em_producao() {
    let ch = chave_102("0000");
    let pedido = eventos::montar(&DadosEvento {
        chave: &ch,
        autor: "11222333000181",
        motivo: "1",
        justificativa: JUSTIFICATIVA,
        ambiente: 1,
        ..Default::default()
    })
    .unwrap();
    assert!(pedido.xml.contains(r#"versao="1.01""#));
    let (c, f) = cliente(1, "nt009", None);
    assert_eq!(c.registrar_evento(&pedido).await.status, Status::Erro);
    assert_eq!(f.quantos(), 0);
    // contraprova: o cliente 1.01 envia
    let (c, f) = cliente(1, "auto", None);
    let r = c.registrar_evento(&pedido).await;
    assert_eq!(r.status, Status::Rejeitada, "{}", r.frase);
    assert_eq!(f.quantos(), 1);
}
