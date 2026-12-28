// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pecas dos testes das NFS-e recebidas: documentos e nomes ficticios, o corpo que o ADN devolve e um transporte de teste em
//! fila. Nada aqui toca a rede.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use rustnf::assinatura::cert_a1;
use rustnf::chave_dfe;
use rustnf::nfse::adn::{ConteudoAdn, DocAdn, PapelTitular, TipoDocumentoAdn};
use rustnf::nfse::compactar;
use rustnf::nfse::leitura::{ler_evento, ler_nfse};
use rustnf::nfse::sefin::{ClienteNfse, FalhaRede, Transporte};
use serde_json::{json, Value};

/// O CNPJ do certificado de teste: o titular.
pub(crate) const TITULAR: &str = "11222333000181";
/// Um prestador de fora: CPF ficticio.
pub(crate) const TERCEIRO: &str = "52998224725";

/// O relogio dos testes: um instante fixo.
pub(crate) fn agora() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 29, 12, 0, 0).unwrap()
}

/// A chave da nota `n` do emitente `emitente`, emitida em outubro de 2026.
pub(crate) fn chave(emitente: &str, n: u64) -> String {
    chave_dfe::montar_nfse(3550308, emitente, n, "2610", Some(1), 2).unwrap()
}

/// A NFS-e: prestador `emit`, tomador `toma`, DPS de serie `serie` e numero `n_dps`.
pub(crate) fn nfse_xml(ch: &str, emit: &str, toma: &str, serie: &str, n_dps: u64) -> String {
    let campo = |d: &str| if d.len() == 14 { "CNPJ" } else { "CPF" };
    format!(
        "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\"><infNFSe Id=\"NFS{ch}\">\
         <xLocEmi>Sao Paulo</xLocEmi><nNFSe>{n_dps}</nNFSe><dhProc>2026-10-02T10:00:01-03:00</dhProc>\
         <cStat>100</cStat><ambGer>2</ambGer>\
         <emit><{ce}>{emit}</{ce}><xNome>Prestador Ficticio</xNome></emit>\
         <valores><vLiq>150.00</vLiq></valores><DPS versao=\"1.01\"><infDPS Id=\"DPS{n_dps}\"><tpAmb>2</tpAmb>\
         <serie>{serie}</serie><nDPS>{n_dps}</nDPS><dCompet>2026-10-01</dCompet>\
         <toma><{ct}>{toma}</{ct}><xNome>Cliente Ficticio</xNome></toma>\
         <valores><vServPrest><vServ>150.00</vServ></vServPrest></valores></infDPS></DPS></infNFSe></NFSe>",
        ce = campo(emit),
        ct = campo(toma),
    )
}

/// A mesma nota, de outra competencia e de outro dia de processamento (`AAAA-MM-DD`).
pub(crate) fn em(xml: &str, dia: &str) -> String {
    xml.replace("2026-10-01", dia).replace("2026-10-02", dia)
}

/// O evento registrado (`<evento>` com o pedido dentro).
pub(crate) fn evento_xml(ch: &str, codigo: &str, seq: u32) -> String {
    format!(
        "<evento xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\"><infEvento Id=\"EVT{ch}{codigo}\">\
         <nSeqEvento>{seq}</nSeqEvento><dhProc>2026-11-25T10:00:05-03:00</dhProc>\
         <pedRegEvento versao=\"1.01\"><infPedReg Id=\"PRE{ch}{codigo}\"><dhEvento>2026-11-25T10:00:00-03:00</dhEvento>\
         <CNPJAutor>{TITULAR}</CNPJAutor><chNFSe>{ch}</chNFSe><e{codigo}><xDesc>evento</xDesc></e{codigo}>\
         </infPedReg></pedRegEvento></infEvento></evento>"
    )
}

/// Um item de `LoteDFe`, com o XML em GZip + Base64.
pub(crate) fn item(nsu: u64, ch: &str, tipo: &str, tipo_evento: Option<&str>, xml: &str) -> Value {
    json!({
        "NSU": nsu,
        "ChaveAcesso": ch,
        "TipoDocumento": tipo,
        "TipoEvento": tipo_evento,
        "ArquivoXml": compactar(xml),
        "DataHoraGeracao": "2026-11-28T09:30:00-03:00",
    })
}

/// O item de uma NFS-e.
pub(crate) fn item_nfse(nsu: u64, ch: &str, xml: &str) -> Value {
    item(nsu, ch, "NFSE", None, xml)
}

/// O item de um evento de cancelamento (101101).
pub(crate) fn item_cancelamento(nsu: u64, ch: &str) -> Value {
    item(
        nsu,
        ch,
        "EVENTO",
        Some("CANCELAMENTO"),
        &evento_xml(ch, "101101", 1),
    )
}

/// A resposta de 200 com documentos.
pub(crate) fn lote(itens: Vec<Value>) -> Resp {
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

/// "Nenhum documento localizado" (E2220).
pub(crate) fn nenhum() -> Resp {
    Resp::json(
        404,
        json!({
            "StatusProcessamento": "REJEICAO",
            "LoteDFe": null,
            "Alertas": [],
            "Erros": [{"Codigo": "E2220", "Descricao": "Nenhum documento localizado."}],
            "DataHoraProcessamento": "2026-11-29T12:00:00-03:00",
        }),
    )
}

/// Uma recusa da API com o HTTP e o codigo dados.
pub(crate) fn recusa(http: u16, codigo: &str, descricao: &str) -> Resp {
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

#[derive(Clone)]
pub(crate) enum Resp {
    R(u16, Vec<u8>),
    F(FalhaRede),
}

impl Resp {
    pub(crate) fn json(http: u16, v: Value) -> Self {
        Self::R(http, v.to_string().into_bytes())
    }
}

/// O transporte de teste: uma resposta por chamada, na ordem; fila vazia = 500. Guarda as URLs chamadas.
#[derive(Clone, Default)]
pub(crate) struct Gravador {
    fila: Arc<Mutex<VecDeque<Resp>>>,
    urls: Arc<Mutex<Vec<String>>>,
}

impl Gravador {
    pub(crate) fn novo(respostas: Vec<Resp>) -> Self {
        Self {
            fila: Arc::new(Mutex::new(respostas.into())),
            ..Self::default()
        }
    }

    /// As URLs chamadas, em ordem.
    pub(crate) fn urls(&self) -> Vec<String> {
        self.urls.lock().unwrap().clone()
    }
}

#[async_trait]
impl Transporte for Gravador {
    async fn enviar(
        &self,
        metodo: &str,
        url: &str,
        _corpo: Option<Vec<u8>>,
        _aceita: &str,
    ) -> Result<(u16, Vec<u8>), FalhaRede> {
        assert_eq!(metodo, "GET");
        self.urls.lock().unwrap().push(url.to_string());
        match self.fila.lock().unwrap().pop_front() {
            Some(Resp::R(st, b)) => Ok((st, b)),
            Some(Resp::F(f)) => Err(f),
            None => Ok((500, Vec::new())),
        }
    }
}

/// O cliente real da biblioteca (ambiente 2, producao restrita), com o relogio fixo, sobre o transporte de teste.
pub(crate) fn cliente(respostas: Vec<Resp>) -> (ClienteNfse<Gravador>, Gravador) {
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
    let gravador = Gravador::novo(respostas);
    let mut c = ClienteNfse::com_transporte(
        cert_a1::carregar(&pfx, "teste").unwrap(),
        2,
        None,
        gravador.clone(),
    )
    .unwrap();
    c.relogio = agora;
    (c, gravador)
}

/// O documento da distribuicao de uma NFS-e, como a biblioteca o entrega (para os testes da pasta).
pub(crate) fn doc_nfse(nsu: u64, ch: &str, xml: &str, papel: PapelTitular) -> DocAdn {
    DocAdn {
        nsu,
        chave: ch.to_string(),
        tipo: TipoDocumentoAdn::Nfse,
        tipo_evento: None,
        codigo_evento: None,
        gerado_em: String::new(),
        xml: xml.to_string(),
        conteudo: ConteudoAdn::Nfse {
            nota: Box::new(ler_nfse(xml).unwrap()),
            papel,
        },
        arquivo_original: None,
    }
}

/// O documento da distribuicao de um evento do `codigo` (`101101` e' o cancelamento).
pub(crate) fn doc_evento(nsu: u64, ch: &str, codigo: &str, seq: u32) -> DocAdn {
    let xml = evento_xml(ch, codigo, seq);
    DocAdn {
        nsu,
        chave: ch.to_string(),
        tipo: TipoDocumentoAdn::Evento,
        tipo_evento: None,
        codigo_evento: Some(codigo.to_string()),
        gerado_em: String::new(),
        conteudo: ConteudoAdn::Evento(Box::new(ler_evento(&xml).unwrap())),
        xml,
        arquivo_original: None,
    }
}
