// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pecas dos testes das NFS-e recebidas: o retorno da distribuicao do ADN montado a mao, com documentos e nomes ficticios
//! (gzip e base64 gerados aqui), e o cliente da biblioteca com o relogio fixo sobre o transporte de teste. Nenhum teste chama o
//! ADN.

use chrono::{DateTime, TimeZone, Utc};
use rustnf::chave_dfe;
use rustnf::nfse::compactar;
use rustnf::nfse::sefin::ClienteNfse;
use serde_json::{json, Value};

use super::{a1, json_resp, Gravador, Resp, Roteiro};

/// O CNPJ do certificado de teste: o titular.
pub const TITULAR: &str = "11222333000181";
/// Um prestador de fora: CPF ficticio.
pub const TERCEIRO: &str = "52998224725";
/// O pedaco da URL que o roteiro do transporte de teste casa.
pub const ADN: &str = "/DFe/";

/// O relogio dos testes: um instante fixo (12:00 UTC, 09:00 em Brasilia).
pub fn agora() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 29, 12, 0, 0).unwrap()
}

/// A chave da nota `n` do emitente `emitente`, de outubro de 2026.
pub fn chave_nfse(emitente: &str, n: u64) -> String {
    chave_dfe::montar_nfse(3550308, emitente, n, "2610", Some(1), 2).unwrap()
}

/// A NFS-e: prestador `emit`, tomador `toma`, DPS de serie `serie` e numero `n_dps`.
pub fn nfse_do_adn(ch: &str, emit: &str, toma: &str, serie: &str, n_dps: u64) -> String {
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

/// Um item de `LoteDFe`, com o XML em GZip + Base64.
pub fn item(nsu: u64, ch: &str, tipo: &str, tipo_evento: Option<&str>, xml: &str) -> Value {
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
pub fn item_nfse(nsu: u64, ch: &str, xml: &str) -> Value {
    item(nsu, ch, "NFSE", None, xml)
}

/// O item de um evento de cancelamento (101101), pelo XML de evento do contrato dos eventos.
pub fn item_cancelamento(nsu: u64, ch: &str) -> Value {
    item(
        nsu,
        ch,
        "EVENTO",
        Some("CANCELAMENTO"),
        &super::evento_xml(ch, "101101", 1),
    )
}

/// A resposta de 200 com documentos.
pub fn lote(itens: Vec<Value>) -> Resp {
    json_resp(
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

/// Uma recusa da API com o HTTP e o codigo dados.
pub fn recusa(http: u16, codigo: &str, descricao: &str) -> Resp {
    json_resp(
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

/// "Nenhum documento localizado" (E2220).
pub fn nenhum() -> Resp {
    recusa(404, "E2220", "Nenhum documento localizado.")
}

/// O roteiro do ADN: uma resposta por chamada, na ordem.
pub fn roteiro(respostas: Vec<Resp>) -> Roteiro {
    respostas
        .into_iter()
        .map(|r| ("GET", ADN.to_string(), r))
        .collect()
}

/// O cliente real da biblioteca (producao restrita) com o relogio fixo, sobre o transporte de teste.
pub fn cliente(gravador: Gravador) -> ClienteNfse<Gravador> {
    let mut c = ClienteNfse::com_transporte(a1(), 2, None, gravador).unwrap();
    c.relogio = agora;
    c
}
