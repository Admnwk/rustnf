// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os arquivos de uma NF-e ou NFC-e da pasta que vao no pacote do mes: o `nfeProc` e o XML de cada evento.

use super::super::ErroNotas;
use super::{NotasNfe, Registro};

/// Um evento guardado da nota: o tipo (`tpEvento`), a sequencia e o XML (`procEventoNFe`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EventoDoPacote {
    pub(crate) tipo: String,
    pub(crate) sequencia: u32,
    pub(crate) xml: Vec<u8>,
}

/// O que a pasta guarda de uma nota para o pacote.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct ArquivosDaNota {
    /// O `nfeProc` (a nota com o protocolo). `None`: a pasta nao o tem (a nota esta sem resposta ou so' tem a assinada).
    pub(crate) proc: Option<Vec<u8>>,
    /// Os eventos que o indice cita e cujo arquivo existe.
    pub(crate) eventos: Vec<EventoDoPacote>,
}

impl NotasNfe {
    /// Le da pasta o `nfeProc` e os eventos de uma nota. Arquivo que nao existe fica de fora; arquivo que existe e nao
    /// se le e' erro (o pacote nao sai pela metade).
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`], [`ErroNotas::DataInvalida`] ou [`ErroNotas::Leitura`].
    pub(crate) fn arquivos_da_nota(&self, nota: &Registro) -> Result<ArquivosDaNota, ErroNotas> {
        let proc = self.caminho(nota, "procNFe.xml")?;
        let proc = if crate::disco::e_arquivo(&proc) {
            Some(crate::disco::read(&proc).map_err(|_| ErroNotas::Leitura)?)
        } else {
            None
        };
        let mut eventos = Vec::new();
        for e in &nota.eventos {
            let caminho = self.caminho_do_evento(nota, &e.tipo, e.sequencia)?;
            if crate::disco::e_arquivo(&caminho) {
                eventos.push(EventoDoPacote {
                    tipo: e.tipo.clone(),
                    sequencia: e.sequencia,
                    xml: crate::disco::read(&caminho).map_err(|_| ErroNotas::Leitura)?,
                });
            }
        }
        Ok(ArquivosDaNota { proc, eventos })
    }
}
