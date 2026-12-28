// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pecas comuns dos testes da distribuicao da NFS-e pelo ADN: certificado de teste, transporte de teste em fila, o corpo
//! que a API devolve (documentos e nomes ficticios; os XML saem da propria biblioteca, a partir dos casos de
//! `tests/casos/nfse_nacional.json`).

#![allow(dead_code, unreachable_pub)]

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use rustnf::assinatura::cert_a1::{self, Certificado};
use rustnf::nfse::eventos::{self, DadosEvento};
use rustnf::nfse::sefin::{ClienteNfse, FalhaRede, Transporte};
use rustnf::nfse::{compactar, montar, Dps};
use serde_json::{json, Value};

pub const NS: &str = "http://www.sped.fazenda.gov.br/nfse";
/// O CNPJ do certificado de teste (o titular).
pub const TITULAR: &str = "11222333000181";
pub const CHAVE: &str = "35503082211222333000181000000000004226100000000010";

/// O relogio dos testes: um instante fixo.
pub fn agora() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 29, 12, 0, 0).unwrap()
}

pub fn certificado() -> Certificado {
    let pfx = cert_a1::gerar_teste(
        TITULAR,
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

fn casos() -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfse_nacional.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn entrada(nome: &str) -> Value {
    casos()["dps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["nome"] == nome)
        .unwrap()["entrada"]
        .clone()
}

/// A NFS-e (`<NFSe>`) montada em volta da DPS do caso `entrada`, com o prestador (`emit`) que a DPS traz.
fn nfse_de(entrada: &Value, numero: u32) -> String {
    let dps: Dps = serde_json::from_value(entrada.clone()).unwrap();
    let xml = montar(&dps).unwrap();
    let corpo = xml
        .strip_prefix(r#"<?xml version="1.0" encoding="UTF-8"?>"#)
        .unwrap_or(&xml);
    let emit = entrada["prestador"]["documento"].as_str().unwrap();
    let campo = if emit.len() == 14 { "CNPJ" } else { "CPF" };
    format!(
        "<NFSe xmlns=\"{NS}\" versao=\"1.01\"><infNFSe Id=\"NFS{CHAVE}\"><nNFSe>{numero}</nNFSe>\
         <emit><{campo}>{emit}</{campo}><xNome>Prestador de Teste</xNome></emit>{corpo}</infNFSe></NFSe>"
    )
}

/// NFS-e em que o titular (CNPJ do certificado) e' o prestador.
pub fn nfse_titular_emitente(numero: u32) -> String {
    nfse_de(&entrada("minima"), numero)
}

/// NFS-e em que o titular e' o tomador (o prestador e' outra pessoa).
pub fn nfse_titular_tomador(numero: u32) -> String {
    nfse_de(&entrada("pelo_tomador"), numero)
}

/// NFS-e em que o titular e' o intermediario.
pub fn nfse_titular_intermediario(numero: u32) -> String {
    let mut e = entrada("pf_aliquota");
    e["tomador"] = json!({"nome": "Cliente Teste", "documento": "12345678909"});
    e["intermediario"] = json!({"nome": "Intermediaria Teste", "documento": TITULAR});
    nfse_de(&e, numero)
}

/// NFS-e em que o titular nao figura.
pub fn nfse_de_terceiros(numero: u32) -> String {
    let mut e = entrada("pf_aliquota");
    e["tomador"] = json!({"nome": "Cliente Teste", "documento": "12345678909"});
    nfse_de(&e, numero)
}

/// O evento de cancelamento registrado (`<evento>` com o pedido dentro), do contrato dos eventos.
pub fn evento_cancelamento() -> String {
    let c = casos()["eventos"][0].clone();
    let s = |k: &str| c[k].as_str().unwrap().to_string();
    let (tipo, chave, autor, motivo, texto, dh) = (
        s("tipo"),
        s("chave"),
        s("autor"),
        s("motivo"),
        s("texto"),
        s("dh_evento"),
    );
    let p = eventos::montar(&DadosEvento {
        tipo: &tipo,
        chave: &chave,
        autor: &autor,
        motivo: &motivo,
        justificativa: &texto,
        ambiente: 2,
        dh_evento: Some(&dh),
        ver_aplic: "rustnf",
        leiaute: "auto",
    })
    .unwrap();
    let interno = p.xml.split_once("?>").map_or(p.xml.as_str(), |x| x.1);
    format!(
        "<evento xmlns=\"{NS}\" versao=\"1.01\"><infEvento Id=\"EVT{}\"><nSeqEvento>1</nSeqEvento>\
         <dhProc>2026-11-25T10:00:05-03:00</dhProc>{interno}</infEvento></evento>",
        p.id
    )
}

/// Um item de `LoteDFe`, com o XML em GZip + Base64.
pub fn item(nsu: u64, tipo: &str, tipo_evento: Option<&str>, xml: &str) -> Value {
    item_com_arquivo(nsu, tipo, tipo_evento, &compactar(xml))
}

pub fn item_com_arquivo(nsu: u64, tipo: &str, tipo_evento: Option<&str>, arquivo: &str) -> Value {
    json!({
        "NSU": nsu,
        "ChaveAcesso": CHAVE,
        "TipoDocumento": tipo,
        "TipoEvento": tipo_evento,
        "ArquivoXml": arquivo,
        "DataHoraGeracao": "2026-11-28T09:30:00-03:00",
    })
}

/// Um item de NFS-e (titular emitente) com o NSU dado.
pub fn nota(nsu: u64) -> Value {
    item(nsu, "NFSE", None, &nfse_titular_emitente(nsu as u32))
}

/// A resposta 200 com documentos.
pub fn lote(itens: Vec<Value>) -> Resp {
    Resp::json(
        200,
        json!({
            "StatusProcessamento": "DOCUMENTOS_LOCALIZADOS",
            "LoteDFe": itens,
            "Alertas": [],
            "Erros": [],
            "VersaoAplicativo": "teste",
            "DataHoraProcessamento": "2026-11-29T12:00:00-03:00",
        }),
    )
}

/// Uma recusa no esquema da API (`StatusProcessamento` `REJEICAO`) com o HTTP e o codigo dados.
pub fn recusa(http: u16, codigo: &str, descricao: &str) -> Resp {
    Resp::json(
        http,
        json!({
            "StatusProcessamento": "REJEICAO",
            "LoteDFe": null,
            "Alertas": [],
            "Erros": [{"Codigo": codigo, "Descricao": descricao}],
            "DataHoraProcessamento": "2026-11-29T12:00:00-03:00",
        }),
    )
}

pub fn nenhum_e2220() -> Resp {
    recusa(
        404,
        "E2220",
        "Nenhum documento localizado - nao existem documentos fiscais para o contribuinte a partir do NSU informado.",
    )
}

#[derive(Clone)]
pub enum Resp {
    R(u16, Vec<u8>),
    F(FalhaRede),
}

impl Resp {
    pub fn json(http: u16, v: Value) -> Resp {
        Resp::R(http, v.to_string().into_bytes())
    }
    pub fn texto(http: u16, t: &str) -> Resp {
        Resp::R(http, t.as_bytes().to_vec())
    }
}

#[derive(Clone, Default)]
pub struct Gravador {
    fila: Arc<Mutex<VecDeque<Resp>>>,
    urls: Arc<Mutex<Vec<String>>>,
}

impl Gravador {
    /// Responde, na ordem, uma resposta por chamada; fila vazia = 500 sem corpo.
    pub fn novo(r: Vec<Resp>) -> Self {
        Gravador {
            fila: Arc::new(Mutex::new(r.into())),
            ..Default::default()
        }
    }
    /// As URLs chamadas, em ordem.
    pub fn urls(&self) -> Vec<String> {
        self.urls.lock().unwrap().clone()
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
        assert_eq!(metodo, "GET");
        assert!(corpo.is_none());
        self.urls.lock().unwrap().push(url.to_string());
        match self.fila.lock().unwrap().pop_front() {
            Some(Resp::R(st, b)) => Ok((st, b)),
            Some(Resp::F(f)) => Err(f),
            None => Ok((500, Vec::new())),
        }
    }
}

/// O cliente da producao restrita (ambiente 2), com o relogio fixo.
pub fn cliente(r: Vec<Resp>) -> (ClienteNfse<Gravador>, Gravador) {
    let f = Gravador::novo(r);
    let mut c = ClienteNfse::com_transporte(certificado(), 2, None, f.clone()).unwrap();
    c.relogio = agora;
    (c, f)
}
