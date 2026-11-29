// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os documentos da distribuicao: cada `ArquivoXml` e' aberto (Base64, GZip com LIMITE de tamanho) e lido pelo que o
//! `TipoDocumento` diz que ele e'.
//!
//! Nada se descarta: o que nao abre ou nao le volta no mesmo [`DocAdn`], com o motivo e o texto como veio, para a
//! aplicacao guardar o NSU e reler depois (`distribuir(nsu, false)`).

use std::io::Read;

use base64::engine::{general_purpose::GeneralPurpose, DecodePaddingMode, GeneralPurposeConfig};
use base64::Engine;

use super::super::base::so_digitos;
use super::super::leitura::{ler_evento, ler_nfse, Evento, Nfse};
use super::LIMITE_XML;

/// O `TipoDocumento` do item (Manual dos Contribuintes, secao 1.1.1; esquema `LoteDistribuicaoNSUResponse`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TipoDocumentoAdn {
    /// `NENHUM`.
    Nenhum,
    /// `DPS`.
    Dps,
    /// `PEDIDO_REGISTRO_EVENTO`.
    PedidoRegistroEvento,
    /// `NFSE`.
    Nfse,
    /// `EVENTO`.
    Evento,
    /// `CNC`.
    Cnc,
    /// Valor que a biblioteca nao conhece (o texto como veio).
    Outro(String),
}

impl TipoDocumentoAdn {
    fn do_texto(t: &str) -> TipoDocumentoAdn {
        match t.trim().to_ascii_uppercase().as_str() {
            "NENHUM" => TipoDocumentoAdn::Nenhum,
            "DPS" => TipoDocumentoAdn::Dps,
            "PEDIDO_REGISTRO_EVENTO" => TipoDocumentoAdn::PedidoRegistroEvento,
            "NFSE" => TipoDocumentoAdn::Nfse,
            "EVENTO" => TipoDocumentoAdn::Evento,
            "CNC" => TipoDocumentoAdn::Cnc,
            _ => TipoDocumentoAdn::Outro(t.chars().take(60).collect()),
        }
    }
}

/// O `TipoEvento` do item, quando ele e' um evento (os 18 valores do esquema).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TipoEventoAdn {
    /// `CANCELAMENTO`.
    Cancelamento,
    /// `SOLICITACAO_CANCELAMENTO_ANALISE_FISCAL`.
    SolicitacaoCancelamentoAnaliseFiscal,
    /// `CANCELAMENTO_POR_SUBSTITUICAO`.
    CancelamentoPorSubstituicao,
    /// `CANCELAMENTO_DEFERIDO_ANALISE_FISCAL`.
    CancelamentoDeferidoAnaliseFiscal,
    /// `CANCELAMENTO_INDEFERIDO_ANALISE_FISCAL`.
    CancelamentoIndeferidoAnaliseFiscal,
    /// `CONFIRMACAO_PRESTADOR`.
    ConfirmacaoPrestador,
    /// `REJEICAO_PRESTADOR`.
    RejeicaoPrestador,
    /// `CONFIRMACAO_TOMADOR`.
    ConfirmacaoTomador,
    /// `REJEICAO_TOMADOR`.
    RejeicaoTomador,
    /// `CONFIRMACAO_INTERMEDIARIO`.
    ConfirmacaoIntermediario,
    /// `REJEICAO_INTERMEDIARIO`.
    RejeicaoIntermediario,
    /// `CONFIRMACAO_TACITA`.
    ConfirmacaoTacita,
    /// `ANULACAO_REJEICAO`.
    AnulacaoRejeicao,
    /// `CANCELAMENTO_POR_OFICIO`.
    CancelamentoPorOficio,
    /// `BLOQUEIO_POR_OFICIO`.
    BloqueioPorOficio,
    /// `DESBLOQUEIO_POR_OFICIO`.
    DesbloqueioPorOficio,
    /// `INCLUSAO_NFSE_DAN`.
    InclusaoNfseDan,
    /// `TRIBUTOS_NFSE_RECOLHIDOS`.
    TributosNfseRecolhidos,
    /// Valor que a biblioteca nao conhece (o texto como veio).
    Outro(String),
}

impl TipoEventoAdn {
    fn do_texto(t: &str) -> TipoEventoAdn {
        match t.trim().to_ascii_uppercase().as_str() {
            "CANCELAMENTO" => TipoEventoAdn::Cancelamento,
            "SOLICITACAO_CANCELAMENTO_ANALISE_FISCAL" => {
                TipoEventoAdn::SolicitacaoCancelamentoAnaliseFiscal
            }
            "CANCELAMENTO_POR_SUBSTITUICAO" => TipoEventoAdn::CancelamentoPorSubstituicao,
            "CANCELAMENTO_DEFERIDO_ANALISE_FISCAL" => {
                TipoEventoAdn::CancelamentoDeferidoAnaliseFiscal
            }
            "CANCELAMENTO_INDEFERIDO_ANALISE_FISCAL" => {
                TipoEventoAdn::CancelamentoIndeferidoAnaliseFiscal
            }
            "CONFIRMACAO_PRESTADOR" => TipoEventoAdn::ConfirmacaoPrestador,
            "REJEICAO_PRESTADOR" => TipoEventoAdn::RejeicaoPrestador,
            "CONFIRMACAO_TOMADOR" => TipoEventoAdn::ConfirmacaoTomador,
            "REJEICAO_TOMADOR" => TipoEventoAdn::RejeicaoTomador,
            "CONFIRMACAO_INTERMEDIARIO" => TipoEventoAdn::ConfirmacaoIntermediario,
            "REJEICAO_INTERMEDIARIO" => TipoEventoAdn::RejeicaoIntermediario,
            "CONFIRMACAO_TACITA" => TipoEventoAdn::ConfirmacaoTacita,
            "ANULACAO_REJEICAO" => TipoEventoAdn::AnulacaoRejeicao,
            "CANCELAMENTO_POR_OFICIO" => TipoEventoAdn::CancelamentoPorOficio,
            "BLOQUEIO_POR_OFICIO" => TipoEventoAdn::BloqueioPorOficio,
            "DESBLOQUEIO_POR_OFICIO" => TipoEventoAdn::DesbloqueioPorOficio,
            "INCLUSAO_NFSE_DAN" => TipoEventoAdn::InclusaoNfseDan,
            "TRIBUTOS_NFSE_RECOLHIDOS" => TipoEventoAdn::TributosNfseRecolhidos,
            _ => TipoEventoAdn::Outro(t.chars().take(60).collect()),
        }
    }
}

/// O papel do titular do certificado numa NFS-e: o que o fez aparecer na distribuicao.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PapelTitular {
    /// O titular e' o prestador (`emit`). Vale quando ele e' tambem o tomador.
    Emitente,
    /// O titular e' o tomador (`toma`).
    Tomador,
    /// O titular e' o intermediario (`interm`).
    Intermediario,
    /// Nenhum dos tres bateu (ou o certificado nao traz CNPJ nem CPF): confira antes de usar.
    Outro,
}

/// O que um documento da distribuicao e', depois de aberto e lido.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ConteudoAdn {
    /// `NFSE`: a nota lida por `ler_nfse`, com o papel do titular nela.
    Nfse {
        /// A nota.
        nota: Box<Nfse>,
        /// Emitente, tomador ou intermediario.
        papel: PapelTitular,
    },
    /// `EVENTO`: o evento lido por `ler_evento`.
    Evento(Box<Evento>),
    /// Outro tipo (DPS, pedido de registro de evento, CNC, valor novo): o XML aberto esta em [`DocAdn::xml`].
    Outro,
    /// O documento nao abriu ou nao foi lido; o motivo e' para o registro. O NSU e o texto (se houve) estao no
    /// [`DocAdn`]; `distribuir(nsu, false)` rele.
    Cru {
        /// Por que.
        motivo: String,
    },
}

/// Um documento da distribuicao.
#[derive(Debug, Clone, PartialEq)]
pub struct DocAdn {
    /// O NSU do documento.
    pub nsu: u64,
    /// `ChaveAcesso` do item (a da NFS-e; a do evento e' a da nota a que ele se liga).
    pub chave: String,
    /// `TipoDocumento`.
    pub tipo: TipoDocumentoAdn,
    /// `TipoEvento`, nos eventos.
    pub tipo_evento: Option<TipoEventoAdn>,
    /// O codigo numerico do evento (`e101101` -> `101101`), lido do XML do evento.
    pub codigo_evento: Option<String>,
    /// `DataHoraGeracao`, como a API a escreveu.
    pub gerado_em: String,
    /// O XML INTEIRO aberto (nunca cortado). Vazio so' se o `ArquivoXml` nao abriu.
    pub xml: String,
    /// O que o documento e'.
    pub conteudo: ConteudoAdn,
    /// O `ArquivoXml` como veio, SO' quando ele nao abriu (para nada se perder).
    pub arquivo_original: Option<String>,
}

impl DocAdn {
    /// O documento nao abriu ou nao foi lido.
    #[must_use]
    pub fn e_cru(&self) -> bool {
        matches!(self.conteudo, ConteudoAdn::Cru { .. })
    }
}

/// Os campos do item ja tirados do JSON, antes de abrir o XML.
pub(super) struct ItemAdn {
    pub(super) nsu: u64,
    pub(super) chave: String,
    pub(super) tipo: String,
    pub(super) tipo_evento: Option<String>,
    pub(super) gerado_em: String,
    pub(super) arquivo: String,
}

/// Gunzip com teto na SAIDA: passou do `limite`, e' erro, e o excesso nunca vai a memoria.
fn gunzip_limitado(dados: &[u8], limite: usize) -> Result<Vec<u8>, String> {
    let mut saida = Vec::new();
    let mut d = flate2::read::GzDecoder::new(dados).take(limite as u64 + 1);
    d.read_to_end(&mut saida)
        .map_err(|e| format!("gzip ilegivel: {e}"))?;
    if saida.len() > limite {
        return Err(format!("o XML descomprimido passa de {limite} bytes"));
    }
    Ok(saida)
}

fn decodificar(texto: &str) -> Result<Vec<u8>, String> {
    let limpo: String = texto.split_whitespace().collect();
    GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_padding_mode(DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    )
    .decode(limpo)
    .map_err(|e| format!("base64 ilegivel: {e}"))
}

/// Base64 -> GZip -> bytes. Aceita tambem o Base64 DUPLO (o texto decodificado ainda e' Base64 do GZip, como no
/// `arquivoXml` da lista de eventos da Sefin).
fn abrir_bytes(arquivo: &str, limite: usize) -> Result<Vec<u8>, String> {
    let mut bruto = decodificar(arquivo)?;
    if !bruto.starts_with(&[0x1f, 0x8b]) {
        // so' vale como segunda camada se o resultado tambem for o GZip
        if let Some(interno) = std::str::from_utf8(&bruto)
            .ok()
            .and_then(|t| decodificar(t).ok())
            .filter(|b| b.starts_with(&[0x1f, 0x8b]))
        {
            bruto = interno;
        }
    }
    gunzip_limitado(&bruto, limite)
}

fn papel(nota: &Nfse, titular: &str) -> PapelTitular {
    let t = so_digitos(titular);
    if t.is_empty() {
        return PapelTitular::Outro;
    }
    let e = |doc: &str| so_digitos(doc) == t;
    if e(&nota.emitente_documento) {
        PapelTitular::Emitente
    } else if e(&nota.tomador_documento) {
        PapelTitular::Tomador
    } else if e(&nota.intermediario_documento) {
        PapelTitular::Intermediario
    } else {
        PapelTitular::Outro
    }
}

fn ler_conteudo(
    tipo: &TipoDocumentoAdn,
    xml: &str,
    titular: &str,
) -> (ConteudoAdn, Option<String>) {
    match tipo {
        TipoDocumentoAdn::Nfse => match ler_nfse(xml) {
            Ok(n) => {
                let p = papel(&n, titular);
                (
                    ConteudoAdn::Nfse {
                        nota: Box::new(n),
                        papel: p,
                    },
                    None,
                )
            }
            Err(e) => (cru(&e.to_string()), None),
        },
        TipoDocumentoAdn::Evento => match ler_evento(xml) {
            Ok(e) => {
                let codigo = Some(e.tipo.clone()).filter(|c| !c.is_empty());
                (ConteudoAdn::Evento(Box::new(e)), codigo)
            }
            Err(e) => (cru(&e.to_string()), None),
        },
        _ => (ConteudoAdn::Outro, None),
    }
}

fn cru(motivo: &str) -> ConteudoAdn {
    ConteudoAdn::Cru {
        motivo: motivo.to_string(),
    }
}

/// Abre o `ArquivoXml` e o le conforme o tipo. Nunca falha: o que nao abre ou nao le vira [`ConteudoAdn::Cru`], no mesmo
/// documento. `titular` e' o CNPJ ou CPF do certificado (para o papel).
pub(super) fn abrir_doc(item: ItemAdn, titular: &str) -> DocAdn {
    let tipo = TipoDocumentoAdn::do_texto(&item.tipo);
    let tipo_evento = item.tipo_evento.as_deref().map(TipoEventoAdn::do_texto);
    let base = |xml: String,
                conteudo: ConteudoAdn,
                codigo: Option<String>,
                original: Option<String>| DocAdn {
        nsu: item.nsu,
        chave: item.chave.clone(),
        tipo: tipo.clone(),
        tipo_evento: tipo_evento.clone(),
        codigo_evento: codigo,
        gerado_em: item.gerado_em.clone(),
        xml,
        conteudo,
        arquivo_original: original,
    };
    let original = item.arquivo.trim().to_string();
    if original.is_empty() {
        return base(String::new(), cru("o item veio sem ArquivoXml"), None, None);
    }
    let aberto = abrir_bytes(&original, LIMITE_XML).and_then(|b| {
        String::from_utf8(b).map_err(|_| "o documento nao esta em UTF-8".to_string())
    });
    match aberto {
        Err(motivo) => base(String::new(), cru(&motivo), None, Some(original)),
        Ok(xml) => {
            let (conteudo, codigo) = ler_conteudo(&tipo, &xml, titular);
            base(xml, conteudo, codigo, None)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod testes {
    use super::*;
    use crate::nfse::compactar;

    fn gz_b64_duplo(xml: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(compactar(xml))
    }

    #[test]
    fn base64_simples_e_duplo_abrem_igual() {
        let xml = "<a>ola</a>";
        assert_eq!(abrir_bytes(&compactar(xml), 1000).unwrap(), xml.as_bytes());
        assert_eq!(
            abrir_bytes(&gz_b64_duplo(xml), 1000).unwrap(),
            xml.as_bytes()
        );
        assert!(abrir_bytes("isto nao e base64!", 1000).is_err());
    }

    #[test]
    fn o_limite_vale_na_saida() {
        let grande = "x".repeat(5000);
        assert!(abrir_bytes(&compactar(&grande), 4999).is_err());
        assert!(abrir_bytes(&compactar(&grande), 5000).is_ok());
    }

    #[test]
    fn tipo_novo_vira_outro() {
        assert_eq!(TipoDocumentoAdn::do_texto("NFSE"), TipoDocumentoAdn::Nfse);
        assert_eq!(
            TipoDocumentoAdn::do_texto("ALGO_NOVO"),
            TipoDocumentoAdn::Outro("ALGO_NOVO".into())
        );
        assert_eq!(
            TipoEventoAdn::do_texto("CONFIRMACAO_TOMADOR"),
            TipoEventoAdn::ConfirmacaoTomador
        );
        assert_eq!(
            TipoEventoAdn::do_texto("EVENTO_NOVO"),
            TipoEventoAdn::Outro("EVENTO_NOVO".into())
        );
    }
}
