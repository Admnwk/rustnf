// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os eventos de entrega da NF-e: Comprovante de Entrega (110130) e o cancelamento dele (110131), Insucesso na Entrega
//! (110192) e o cancelamento dele (110193).
//!
//! * **Fontes.** NT 2021.001 v1.01 (Comprovante de Entrega, 06/07/2022) e NT 2023.005 v1.02 (Insucesso na Entrega,
//!   26/04/2024), com os pacotes de esquemas de cada evento ("Evento Comprovante Entrega da NF-e", PL v1.01, e "Evento
//!   Insucesso na Entrega da NF-e", PL v1.02), todos no Portal Nacional da NF-e.
//! * **Facultativos.** As duas NT deixam a adocao a criterio da empresa (item 2.2). Valem para a NF-e (modelo 55,
//!   rejeicao 450) e o autor e' o EMITENTE da nota: o `envEvento` leva o CNPJ ou CPF da chave e e' assinado com o
//!   certificado do mesmo CNPJ-base (rejeicoes 574 e 213). Quando a entrega tem CT-e, quem registra e' o transportador,
//!   nos eventos do CT-e (fora daqui).
//! * **Onde.** O comprovante e o cancelamento dele, no Ambiente Nacional (`cOrgao` 91, NT 2021.001, P08 e item 2.1); o
//!   insucesso e o cancelamento dele, na SVRS (`cOrgao` 92, NT 2023.005 v1.02, P08 e item 2.1). `cOrgaoAutor` e' a UF
//!   da chave (P20, rejeicao 455).
//! * **Um de cada vez.** Um novo comprovante (ou insucesso) para a mesma nota so' depois de cancelar o anterior
//!   (rejeicao 825); a sequencia (`nSeqEvento`) sobe a cada novo. O XSD de entrada aceita 1 a 20 (a NT diz 1 a 99; vale
//!   o esquema, que e' o que a SEFAZ aplica). E o inverso: a NF-e com comprovante ou insucesso NAO cancelado nao se
//!   cancela (rejeicao 826); cancele o evento de entrega antes.
//! * **O hash.** `hashComprovante`/`hashTentativaEntrega` = SHA-1, em Base64, da chave de acesso seguida do Base64 da
//!   imagem capturada (assinatura do recebedor, foto da fachada...): [`hash_entrega`]. A SEFAZ so' recebe o hash, nunca
//!   a imagem: GUARDE a imagem, e' ela que prova a entrega. 28 caracteres (os 20 bytes do `base64Binary` do esquema).
//! * **O que se confere aqui.** O que o esquema exige (tamanhos, motivo de 1 a 4, justificativa de 25 a 250 so' e
//!   sempre no motivo 4, tentativa de 1 a 999, latitude e longitude com 6 casas e os dois juntos) e as datas que o
//!   pedido ja sabe: entrega e hash nao depois do evento (821 e 822) nem antes do mes de emissao da chave (823 e 824).

use base64::Engine;
use chrono::{DateTime, Datelike, FixedOffset};
use sha1::{Digest, Sha1};

use super::super::erro::ErroSefaz;
use super::super::pedidos::chave_valida;
use super::comum::{montar, protocolo, texto_curto, texto_livre, Cabecalho, Montado};
use super::epec::ORGAO_AMBIENTE_NACIONAL;
use crate::chave_dfe::Chave;
use crate::nfe::montagem::{dh, filtrar};
use crate::nfe::vigencias::Ambiente;

/// `tpEvento` do Comprovante de Entrega da NF-e.
pub const COMPROVANTE_ENTREGA: &str = "110130";
/// `tpEvento` do Cancelamento do Comprovante de Entrega da NF-e.
pub const CANC_COMPROVANTE_ENTREGA: &str = "110131";
/// `tpEvento` do Insucesso na Entrega da NF-e.
pub const INSUCESSO_ENTREGA: &str = "110192";
/// `tpEvento` do Cancelamento do Insucesso na Entrega da NF-e.
pub const CANC_INSUCESSO_ENTREGA: &str = "110193";
/// `cOrgao` da SVRS, onde o insucesso e o cancelamento dele sao recebidos (NT 2023.005 v1.02, P08).
pub const ORGAO_SVRS: u32 = 92;
/// Maior `nSeqEvento` dos eventos de entrega (pattern `[1-9]|[1][0-9]{0,1}|20` dos esquemas de entrada).
pub const MAX_SEQ_ENTREGA: u32 = 20;

/// Menor e maior justificativa do insucesso (`xJustMotivo`, P33).
const JUST_MIN: usize = 25;
const JUST_MAX: usize = 250;

/// Qual dos dois eventos de entrega (o que o cancelamento desfaz).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TipoEntrega {
    /// Comprovante de Entrega (110130; cancelamento 110131), no Ambiente Nacional.
    Comprovante,
    /// Insucesso na Entrega (110192; cancelamento 110193), na SVRS.
    Insucesso,
}

impl TipoEntrega {
    /// O `tpEvento` do registro.
    #[must_use]
    pub fn codigo(self) -> &'static str {
        match self {
            Self::Comprovante => COMPROVANTE_ENTREGA,
            Self::Insucesso => INSUCESSO_ENTREGA,
        }
    }

    /// O `tpEvento` do cancelamento do registro.
    #[must_use]
    pub fn codigo_cancelamento(self) -> &'static str {
        match self {
            Self::Comprovante => CANC_COMPROVANTE_ENTREGA,
            Self::Insucesso => CANC_INSUCESSO_ENTREGA,
        }
    }

    /// Onde o evento (e o cancelamento dele) e' recebido: `AN` ou `SVRS`.
    #[must_use]
    pub fn autorizador(self) -> &'static str {
        match self {
            Self::Comprovante => "AN",
            Self::Insucesso => "SVRS",
        }
    }

    fn c_orgao(self) -> u32 {
        match self {
            Self::Comprovante => ORGAO_AMBIENTE_NACIONAL,
            Self::Insucesso => ORGAO_SVRS,
        }
    }

    /// O tipo de um `tpEvento` de entrega (o registro ou o cancelamento dele).
    #[must_use]
    pub fn de_codigo(tp_evento: &str) -> Option<Self> {
        match tp_evento {
            COMPROVANTE_ENTREGA | CANC_COMPROVANTE_ENTREGA => Some(Self::Comprovante),
            INSUCESSO_ENTREGA | CANC_INSUCESSO_ENTREGA => Some(Self::Insucesso),
            _ => None,
        }
    }
}

/// Onde um evento de entrega e' recebido (`AN` ou `SVRS`); `None` se o `tpEvento` nao e' de entrega.
#[must_use]
pub fn autorizador_entrega(tp_evento: &str) -> Option<&'static str> {
    TipoEntrega::de_codigo(tp_evento).map(TipoEntrega::autorizador)
}

/// O motivo do insucesso (`tpMotivo`, P32).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MotivoInsucesso {
    /// 1: recebedor nao encontrado.
    RecebedorNaoEncontrado,
    /// 2: recusa do recebedor.
    RecusaDoRecebedor,
    /// 3: endereco inexistente.
    EnderecoInexistente,
    /// 4: outros (exige justificativa, de 25 a 250 caracteres).
    Outro,
}

impl MotivoInsucesso {
    /// O `tpMotivo`.
    #[must_use]
    pub fn codigo(self) -> u8 {
        match self {
            Self::RecebedorNaoEncontrado => 1,
            Self::RecusaDoRecebedor => 2,
            Self::EnderecoInexistente => 3,
            Self::Outro => 4,
        }
    }

    /// O motivo de um `tpMotivo` (1 a 4).
    #[must_use]
    pub fn de_codigo(codigo: u8) -> Option<Self> {
        [
            Self::RecebedorNaoEncontrado,
            Self::RecusaDoRecebedor,
            Self::EnderecoInexistente,
            Self::Outro,
        ]
        .into_iter()
        .find(|m| m.codigo() == codigo)
    }

    /// O motivo em palavras.
    #[must_use]
    pub fn descricao(self) -> &'static str {
        match self {
            Self::RecebedorNaoEncontrado => "Recebedor nao encontrado",
            Self::RecusaDoRecebedor => "Recusa do recebedor",
            Self::EnderecoInexistente => "Endereco inexistente",
            Self::Outro => "Outros",
        }
    }
}

/// O ponto da entrega (ou da tentativa), em graus decimais. Sai com 6 casas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Posicao {
    /// Latitude, de -90 a 90.
    pub latitude: f64,
    /// Longitude, de -180 a 180.
    pub longitude: f64,
}

/// Os dados do Comprovante de Entrega (110130).
#[derive(Debug, Clone)]
pub struct ComprovanteEntrega<'a> {
    /// Chave da NF-e (modelo 55) entregue.
    pub chave: &'a str,
    /// `nSeqEvento`: 1 no primeiro comprovante da nota; o novo (depois de cancelar o anterior) leva o seguinte, ate 20.
    pub seq: u32,
    /// Data e hora do FINAL da entrega (`dhEntrega`).
    pub entregue_em: DateTime<FixedOffset>,
    /// Numero do documento de identificacao de quem recebeu e assinou (`nDoc`, 2 a 20 caracteres).
    pub documento_recebedor: &'a str,
    /// Nome de quem recebeu e assinou (`xNome`, 2 a 60 caracteres).
    pub nome_recebedor: &'a str,
    /// Onde a entrega foi feita, se o aparelho registrou.
    pub posicao: Option<Posicao>,
    /// `hashComprovante`: o [`hash_entrega`] da imagem capturada (28 caracteres).
    pub hash: &'a str,
    /// Quando o hash foi gerado (`dhHashComprovante`), se quiser informar.
    pub hash_em: Option<DateTime<FixedOffset>>,
    /// Versao do aplicativo do autor (`verAplic`, ate 20 caracteres).
    pub ver_aplic: &'a str,
    /// Ambiente.
    pub ambiente: Ambiente,
    /// Data e hora do evento.
    pub quando: DateTime<FixedOffset>,
}

/// Os dados do Insucesso na Entrega (110192).
#[derive(Debug, Clone)]
pub struct InsucessoEntrega<'a> {
    /// Chave da NF-e (modelo 55) que nao foi entregue.
    pub chave: &'a str,
    /// `nSeqEvento`: 1 no primeiro insucesso da nota; o novo (depois de cancelar o anterior) leva o seguinte, ate 20.
    pub seq: u32,
    /// Data e hora do final da tentativa de entrega (`dhTentativaEntrega`).
    pub tentativa_em: DateTime<FixedOffset>,
    /// Numero da tentativa que nao deu certo (`nTentativa`, 1 a 999), se quiser informar.
    pub tentativa: Option<u32>,
    /// Por que a entrega nao aconteceu.
    pub motivo: MotivoInsucesso,
    /// `xJustMotivo`, de 25 a 250 caracteres: obrigatoria no motivo [`MotivoInsucesso::Outro`] e proibida nos outros.
    pub justificativa: Option<&'a str>,
    /// Onde a tentativa foi feita, se o aparelho registrou.
    pub posicao: Option<Posicao>,
    /// `hashTentativaEntrega`: o [`hash_entrega`] da imagem capturada na tentativa (28 caracteres).
    pub hash: &'a str,
    /// Quando o hash foi gerado (`dhHashTentativaEntrega`), se quiser informar.
    pub hash_em: Option<DateTime<FixedOffset>>,
    /// Versao do aplicativo do autor (`verAplic`, ate 20 caracteres).
    pub ver_aplic: &'a str,
    /// Ambiente.
    pub ambiente: Ambiente,
    /// Data e hora do evento.
    pub quando: DateTime<FixedOffset>,
}

/// Os dados do cancelamento de um comprovante (110131) ou de um insucesso (110193).
#[derive(Debug, Clone)]
pub struct CancelamentoEntrega<'a> {
    /// Chave da NF-e (modelo 55).
    pub chave: &'a str,
    /// Qual evento se cancela.
    pub tipo: TipoEntrega,
    /// `nProtEvento`: o protocolo do REGISTRO do evento que se cancela (nao o da NF-e).
    pub protocolo_evento: &'a str,
    /// `nSeqEvento` do cancelamento: use a mesma sequencia do evento que ele cancela (1 a 20).
    pub seq: u32,
    /// Versao do aplicativo do autor (`verAplic`, ate 20 caracteres).
    pub ver_aplic: &'a str,
    /// Ambiente.
    pub ambiente: Ambiente,
    /// Data e hora do evento.
    pub quando: DateTime<FixedOffset>,
}

/// O hash da imagem da entrega: SHA-1, em Base64, da chave de acesso seguida do Base64 da imagem (NT 2021.001, P35; NT
/// 2023.005, P36). 28 caracteres.
#[must_use]
pub fn hash_entrega(chave: &str, imagem: &[u8]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut h = Sha1::new();
    h.update(chave.trim().as_bytes());
    h.update(b64.encode(imagem).as_bytes());
    b64.encode(h.finalize())
}

fn hash_valido(valor: &str, campo: &str) -> Result<String, ErroSefaz> {
    let s = valor.trim();
    let vinte_bytes =
        matches!(base64::engine::general_purpose::STANDARD.decode(s), Ok(b) if b.len() == 20);
    if s.len() != 28 || !vinte_bytes {
        return Err(ErroSefaz::novo(
            format!(
                "{campo}: o hash e' o SHA-1 em Base64 (28 caracteres) da chave + Base64 da imagem; use hash_entrega"
            ),
            campo,
        ));
    }
    Ok(s.to_string())
}

fn sequencia(seq: u32) -> Result<u32, ErroSefaz> {
    if (1..=MAX_SEQ_ENTREGA).contains(&seq) {
        return Ok(seq);
    }
    Err(ErroSefaz::novo(
        format!("nSeqEvento dos eventos de entrega: de 1 a {MAX_SEQ_ENTREGA} (veio {seq})"),
        "nSeqEvento",
    ))
}

/// Texto que o esquema deixa com acento, com tamanho minimo e maximo.
fn texto_latino(
    valor: &str,
    campo: &str,
    minimo: usize,
    maximo: usize,
) -> Result<String, ErroSefaz> {
    let n = filtrar(valor, false).chars().count();
    if n < minimo {
        return Err(ErroSefaz::novo(
            format!("{campo}: minimo de {minimo} caracteres (veio {n})"),
            campo,
        ));
    }
    texto_curto(valor, campo, maximo)
}

/// Graus com 6 casas, dentro do limite (`TLatitude`/`TLongitude`).
fn grau(v: f64, limite: f64, campo: &str) -> Result<String, ErroSefaz> {
    let s = format!("{v:.6}");
    let dentro = v.is_finite() && s.parse::<f64>().is_ok_and(|x| x.abs() <= limite);
    if !dentro {
        return Err(ErroSefaz::novo(
            format!("{campo}: de -{limite} a {limite} graus"),
            campo,
        ));
    }
    Ok(s)
}

fn posicao_xml(p: Option<&Posicao>) -> Result<String, ErroSefaz> {
    let Some(p) = p else {
        return Ok(String::new());
    };
    Ok(format!(
        "<latGPS>{}</latGPS><longGPS>{}</longGPS>",
        grau(p.latitude, 90.0, "latGPS")?,
        grau(p.longitude, 180.0, "longGPS")?
    ))
}

/// A data de entrega (ou do hash) nao pode ser depois do evento (821/822) nem antes do mes de emissao da chave
/// (823/824: a data exata da emissao a SEFAZ confere; o mes a chave ja diz).
fn data_da_entrega(
    v: &DateTime<FixedOffset>,
    quando: &DateTime<FixedOffset>,
    c: &Chave,
    campo: &str,
    rej_depois: &str,
    rej_antes: &str,
) -> Result<String, ErroSefaz> {
    if v > quando {
        return Err(ErroSefaz::novo(
            format!(
                "{campo}: depois da data do evento (rejeicao {rej_depois}); informe quando a entrega aconteceu"
            ),
            campo,
        ));
    }
    let local = crate::nfe::montagem::na_uf(v, c.uf);
    let mes = format!("{:04}-{:02}", local.year(), local.month());
    if mes < c.competencia {
        return Err(ErroSefaz::novo(
            format!(
                "{campo}: antes da emissao da NF-e ({}) (rejeicao {rej_antes})",
                c.competencia
            ),
            campo,
        ));
    }
    Ok(dh(v, c.uf))
}

fn cabecalho<'a>(
    c: &'a Chave,
    tipo: TipoEntrega,
    tp_evento: &'a str,
    seq: u32,
    ambiente: Ambiente,
    quando: &'a DateTime<FixedOffset>,
) -> Cabecalho<'a> {
    Cabecalho {
        c_orgao: tipo.c_orgao(),
        ambiente,
        autor_tag: if c.emitente_cpf { "CPF" } else { "CNPJ" },
        autor: &c.emitente,
        chave: &c.chave,
        tp_evento,
        seq,
        uf_fuso: c.uf,
        quando,
    }
}

/// Monta o Comprovante de Entrega (110130, sem assinatura): `cOrgao` 91, autor o emitente da chave, `tpAutor` 1.
///
/// # Errors
///
/// [`ErroSefaz`] se a chave nao e' de NF-e (modelo 55) valida, a sequencia esta fora de 1 a 20, um campo esta fora do
/// esquema (documento, nome, hash, posicao, `verAplic`) ou as datas nao fecham (821 a 824).
pub fn comprovante_entrega(e: &ComprovanteEntrega<'_>) -> Result<Montado, ErroSefaz> {
    let c = chave_valida(e.chave)?;
    let seq = sequencia(e.seq)?;
    let entrega = data_da_entrega(&e.entregue_em, &e.quando, &c, "dhEntrega", "821", "823")?;
    let hash_em = match &e.hash_em {
        Some(h) => format!(
            "<dhHashComprovante>{}</dhHashComprovante>",
            data_da_entrega(h, &e.quando, &c, "dhHashComprovante", "822", "824")?
        ),
        None => String::new(),
    };
    let det = format!(
        "<descEvento>Comprovante de Entrega da NF-e</descEvento><cOrgaoAutor>{}</cOrgaoAutor><tpAutor>1</tpAutor>\
         <verAplic>{}</verAplic><dhEntrega>{entrega}</dhEntrega><nDoc>{}</nDoc><xNome>{}</xNome>{}\
         <hashComprovante>{}</hashComprovante>{hash_em}",
        c.cuf,
        texto_curto(e.ver_aplic, "verAplic", 20)?,
        texto_latino(e.documento_recebedor, "nDoc", 2, 20)?,
        texto_latino(e.nome_recebedor, "xNome", 2, 60)?,
        posicao_xml(e.posicao.as_ref())?,
        hash_valido(e.hash, "hashComprovante")?,
    );
    let cab = cabecalho(
        &c,
        TipoEntrega::Comprovante,
        COMPROVANTE_ENTREGA,
        seq,
        e.ambiente,
        &e.quando,
    );
    Ok(montar(&cab, &det))
}

fn justificativa_do_insucesso(e: &InsucessoEntrega<'_>) -> Result<String, ErroSefaz> {
    let dada = e.justificativa.filter(|j| !j.trim().is_empty());
    match (e.motivo, dada) {
        (MotivoInsucesso::Outro, Some(j)) => Ok(format!(
            "<xJustMotivo>{}</xJustMotivo>",
            texto_livre(j, "xJustMotivo", JUST_MIN, JUST_MAX)?
        )),
        (MotivoInsucesso::Outro, None) => Err(ErroSefaz::novo(
            "xJustMotivo: o motivo 4 (outros) exige justificativa, de 25 a 250 caracteres",
            "xJustMotivo",
        )),
        (_, None) => Ok(String::new()),
        (m, Some(_)) => Err(ErroSefaz::novo(
            format!(
                "xJustMotivo: so' o motivo 4 (outros) leva justificativa; o motivo {} ({}) nao",
                m.codigo(),
                m.descricao()
            ),
            "xJustMotivo",
        )),
    }
}

/// Monta o Insucesso na Entrega (110192, sem assinatura): `cOrgao` 92 (SVRS), autor o emitente da chave.
///
/// # Errors
///
/// [`ErroSefaz`] se a chave nao e' de NF-e (modelo 55) valida, a sequencia esta fora de 1 a 20, um campo esta fora do
/// esquema (tentativa, justificativa, hash, posicao, `verAplic`) ou as datas nao fecham (821 a 824).
pub fn insucesso_entrega(e: &InsucessoEntrega<'_>) -> Result<Montado, ErroSefaz> {
    let c = chave_valida(e.chave)?;
    let seq = sequencia(e.seq)?;
    let tentativa_em = data_da_entrega(
        &e.tentativa_em,
        &e.quando,
        &c,
        "dhTentativaEntrega",
        "821",
        "823",
    )?;
    let n_tentativa = match e.tentativa {
        Some(n) if (1..=999).contains(&n) => format!("<nTentativa>{n}</nTentativa>"),
        Some(n) => {
            return Err(ErroSefaz::novo(
                format!("nTentativa: de 1 a 999 (veio {n})"),
                "nTentativa",
            ))
        }
        None => String::new(),
    };
    let hash_em = match &e.hash_em {
        Some(h) => format!(
            "<dhHashTentativaEntrega>{}</dhHashTentativaEntrega>",
            data_da_entrega(h, &e.quando, &c, "dhHashTentativaEntrega", "822", "824")?
        ),
        None => String::new(),
    };
    let det = format!(
        "<descEvento>Insucesso na Entrega da NF-e</descEvento><cOrgaoAutor>{}</cOrgaoAutor><verAplic>{}</verAplic>\
         <dhTentativaEntrega>{tentativa_em}</dhTentativaEntrega>{n_tentativa}<tpMotivo>{}</tpMotivo>{}{}\
         <hashTentativaEntrega>{}</hashTentativaEntrega>{hash_em}",
        c.cuf,
        texto_curto(e.ver_aplic, "verAplic", 20)?,
        e.motivo.codigo(),
        justificativa_do_insucesso(e)?,
        posicao_xml(e.posicao.as_ref())?,
        hash_valido(e.hash, "hashTentativaEntrega")?,
    );
    let cab = cabecalho(
        &c,
        TipoEntrega::Insucesso,
        INSUCESSO_ENTREGA,
        seq,
        e.ambiente,
        &e.quando,
    );
    Ok(montar(&cab, &det))
}

/// Monta o cancelamento do comprovante (110131, no Ambiente Nacional) ou do insucesso (110193, na SVRS), sem
/// assinatura. So' o comprovante leva `tpAutor` (os esquemas dos dois cancelamentos seguem os do registro).
///
/// # Errors
///
/// [`ErroSefaz`] se a chave nao e' de NF-e (modelo 55) valida, a sequencia esta fora de 1 a 20, o protocolo nao tem 15
/// ou 17 digitos ou o `verAplic` esta fora do esquema.
pub fn cancelamento_entrega(e: &CancelamentoEntrega<'_>) -> Result<Montado, ErroSefaz> {
    let c = chave_valida(e.chave)?;
    let seq = sequencia(e.seq)?;
    let n_prot = protocolo(e.protocolo_evento, "nProtEvento")?;
    let ver = texto_curto(e.ver_aplic, "verAplic", 20)?;
    let det = match e.tipo {
        TipoEntrega::Comprovante => format!(
            "<descEvento>Cancelamento Comprovante de Entrega da NF-e</descEvento><cOrgaoAutor>{}</cOrgaoAutor>\
             <tpAutor>1</tpAutor><verAplic>{ver}</verAplic><nProtEvento>{n_prot}</nProtEvento>",
            c.cuf
        ),
        TipoEntrega::Insucesso => format!(
            "<descEvento>Cancelamento Insucesso na Entrega da NF-e</descEvento><cOrgaoAutor>{}</cOrgaoAutor>\
             <verAplic>{ver}</verAplic><nProtEvento>{n_prot}</nProtEvento>",
            c.cuf
        ),
    };
    let tp = e.tipo.codigo_cancelamento();
    let cab = cabecalho(&c, e.tipo, tp, seq, e.ambiente, &e.quando);
    Ok(montar(&cab, &det))
}
