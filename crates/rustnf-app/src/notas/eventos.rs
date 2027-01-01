// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O XML dos eventos registrados de uma NFS-e (o cancelamento, por exemplo), guardado ao lado do XML da nota:
//!
//! ```text
//! <AAAA>/<MM>/<chave>.xml                    a NFS-e
//! <AAAA>/<MM>/<chave>-<tipo>-<sequencia>.xml cada evento registrado dela (101101-1 = o cancelamento)
//! ```
//!
//! O XML da NFS-e nao muda quando ela e' cancelada: quem recebe so' a nota nao sabe do cancelamento. O evento guardado e'
//! a prova, que vai junto no pacote do mes (como o da NF-e) e que deixa o `reindexar` saber que a nota foi cancelada.
//! Nao entra no indice nem na numeracao.

use std::path::{Path, PathBuf};

use rustnf::nfse::leitura::ler_evento;

use super::manutencao::subpastas;
use super::{chave_estrita, ErroNotas, Notas, Registro, Situacao};
use crate::atomico;

/// Os eventos que tiram a nota de autorizada: cancelamento (101101), cancelamento por substituicao (105102), deferido em
/// analise fiscal (105104) e por oficio (305101).
pub const EVENTOS_DE_CANCELAMENTO: [&str; 4] = rustnf::nfse::eventos::TIRAM_DE_VALOR;

/// Um evento guardado de uma nota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventoGuardado {
    /// `tpEvento` (6 digitos).
    pub tipo: String,
    /// Sequencia do evento (1 a 99).
    pub sequencia: u32,
    /// O XML do evento registrado.
    pub xml: Vec<u8>,
}

/// `<chave>-<tipo>-<sequencia>` de um nome de arquivo de evento: (chave, tipo, sequencia).
pub(super) fn nome_de_evento(nome: &str) -> Option<(&str, &str, u32)> {
    let base = nome.strip_suffix(".xml")?;
    let mut partes = base.split('-');
    let (chave, tipo, seq) = (partes.next()?, partes.next()?, partes.next()?);
    if partes.next().is_some() || chave_estrita(chave).is_err() {
        return None;
    }
    if tipo.len() != 6 || !tipo.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let sequencia: u32 = seq.parse().ok().filter(|n| (1..=99).contains(n))?;
    (seq == sequencia.to_string()).then_some((chave, tipo, sequencia))
}

impl Notas {
    /// Guarda o XML de um evento REGISTRADO (o que a Sefin devolve, com o `infEvento`) ao lado do XML da nota, como
    /// `<chave>-<tipo>-<sequencia>.xml`, e devolve o caminho. O tipo e a sequencia saem do proprio XML; a chave dele tem
    /// de ser a pedida. Guardar de novo troca o arquivo. Com a lista sumida ou ilegivel, o evento vai para o lado do XML da nota
    /// e a falha da lista volta assim mesmo.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`], [`ErroNotas::NaoEncontrada`] (a nota nao esta na pasta),
    /// [`ErroNotas::Corrompido`] (o XML nao e' o evento registrado desta nota) ou [`ErroNotas::Gravacao`].
    pub fn guardar_evento(&self, chave: &str, xml: &str) -> Result<PathBuf, ErroNotas> {
        let chave = chave_estrita(chave)?;
        let (nota, sem_a_lista) = match self.caminho_do_xml_guardado(chave) {
            Ok(nota) => (nota, None),
            // a lista sumiu com o pedido no ar: a prova fica ao lado da nota, e refazer a lista a acha
            Err(e) if e.a_lista_nao_abre() => (self.achar_o_xml(chave)?.ok_or(e)?, Some(e)),
            Err(e) => return Err(e),
        };
        let evento = ler_evento(xml).map_err(|_| ErroNotas::Corrompido)?;
        let so_alnum =
            |s: &str| -> String { s.chars().filter(char::is_ascii_alphanumeric).collect() };
        let sequencia: u32 = evento.sequencia.trim().parse().unwrap_or(1);
        let registrado = !evento.processado_em.trim().is_empty();
        if !registrado || so_alnum(&evento.chave) != chave {
            return Err(ErroNotas::Corrompido);
        }
        let nome = format!("{chave}-{}-{sequencia}.xml", evento.tipo);
        if nome_de_evento(&nome).is_none() {
            return Err(ErroNotas::Corrompido);
        }
        let destino = nota.with_file_name(nome);
        atomico::gravar(&destino, xml.as_bytes()).map_err(|_| ErroNotas::Gravacao)?;
        sem_a_lista.map_or(Ok(destino), Err)
    }

    /// O XML da nota, procurado nas pastas dos meses: sem a lista, ninguem diz em qual ele esta.
    fn achar_o_xml(&self, chave: &str) -> Result<Option<PathBuf>, ErroNotas> {
        for ano in subpastas(&self.pasta, 4)? {
            for mes in subpastas(&ano, 2)? {
                let xml = mes.join(format!("{chave}.xml"));
                if crate::disco::ha(&xml).map_err(|_| ErroNotas::Leitura)? {
                    return Ok(Some(xml));
                }
            }
        }
        Ok(None)
    }

    /// Os eventos guardados de uma nota do indice, por tipo e sequencia. Sem nenhum: lista vazia.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Leitura`] se a pasta ou um evento existe e nao se le.
    pub fn eventos_guardados(&self, registro: &Registro) -> Result<Vec<EventoGuardado>, ErroNotas> {
        let Ok(nota) = self.caminho_do_xml(&registro.chave, &registro.emissao) else {
            return Ok(Vec::new());
        };
        let mut v = eventos_na_pasta(nota.parent().unwrap_or(Path::new("")), &registro.chave)?;
        v.sort_by(|a, b| (&a.tipo, a.sequencia).cmp(&(&b.tipo, b.sequencia)));
        Ok(v)
    }

    /// A nota tem guardado o evento que a cancelou ([`EVENTOS_DE_CANCELAMENTO`])?
    ///
    /// # Errors
    ///
    /// Os de [`Notas::eventos_guardados`].
    pub fn tem_evento_de_cancelamento(&self, registro: &Registro) -> Result<bool, ErroNotas> {
        Ok(self
            .eventos_guardados(registro)?
            .iter()
            .any(|e| EVENTOS_DE_CANCELAMENTO.contains(&e.tipo.as_str())))
    }

    /// Marca a nota como cancelada e, se `xml_evento` for o evento registrado dela, guarda o evento ao lado. O evento
    /// que nao se guarda (vazio, de outra nota, a pasta que nao grava) nao impede a marca: devolve `Ok(false)`.
    ///
    /// # Errors
    ///
    /// Os de [`Notas::marcar_cancelada`].
    pub fn marcar_cancelada_com_evento(
        &self,
        chave: &str,
        xml_evento: &str,
    ) -> Result<bool, ErroNotas> {
        let marcou = self.definir_situacao(chave, Situacao::Cancelada);
        if matches!(marcou, Err(e) if !e.a_lista_nao_abre()) {
            return marcou.map(|()| false);
        }
        // sem a lista, o evento guardado e' o que deixa a lista refeita saber do cancelamento
        let guardou =
            !xml_evento.trim().is_empty() && self.guardar_evento(chave, xml_evento).is_ok();
        marcou.map(|()| guardou)
    }
}

/// Os eventos de `chave` na pasta do mes `pasta`.
fn eventos_na_pasta(pasta: &Path, chave: &str) -> Result<Vec<EventoGuardado>, ErroNotas> {
    let lida = crate::disco::se_ha(pasta, |p| crate::disco::read_dir(p));
    let mut v = Vec::new();
    for e in lida.map_err(|_| ErroNotas::Leitura)?.into_iter().flatten() {
        let e = e.map_err(|_| ErroNotas::Leitura)?;
        let nome = e.file_name().to_string_lossy().to_string();
        let Some((_, tipo, sequencia)) = nome_de_evento(&nome).filter(|(c, ..)| *c == chave) else {
            continue;
        };
        let lido = crate::disco::bytes_se_ha(&e.path()).map_err(|_| ErroNotas::Leitura)?;
        if let Some(xml) = lido {
            v.push(EventoGuardado {
                tipo: tipo.to_string(),
                sequencia,
                xml,
            });
        }
    }
    Ok(v)
}
