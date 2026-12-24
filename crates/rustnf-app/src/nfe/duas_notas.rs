// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A venda que tem duas notas: a que ficou sem resposta e a NF-e do EPEC posto no lugar dela. O que fazer com cada uma sai
//! daqui, igual na consulta, no cancelamento e na retomada.

use crate::notas::nfe::{NotasNfe, Registro, Situacao};
use crate::notas::ErroNotas;

/// O que fazer com a venda que tem duas notas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuasNotas {
    /// A nota e' a do EPEC, e nao vale mais: a que ela substituia ainda pode valer, e so' quem vendeu sabe se a venda foi
    /// desfeita.
    OriginalPodeValer,
    /// A nota e' a do EPEC, que vale, e a que ela substituia tambem saiu autorizada.
    CanceleAOriginal,
    /// A nota e' a substituida, saiu autorizada, e o EPEC vale.
    CanceleEsta,
    /// A nota e' a substituida, saiu autorizada, e do EPEC ainda nao se sabe: recusado ele, ela e' a unica.
    EspereOEpec,
}

impl DuasNotas {
    /// A frase para a pessoa.
    #[must_use]
    pub fn texto(self) -> &'static str {
        match self {
            Self::OriginalPodeValer => {
                "a NF-e que esta substituia pode valer na SEFAZ: se a venda foi desfeita, confira-a na lista e cancele-a \
                 tambem"
            }
            Self::CanceleAOriginal => {
                "a NF-e que esta substituiu tambem saiu autorizada: cancele-a (MOC 7.00, Anexo III, item 2.3.3)"
            }
            Self::CanceleEsta => {
                "a mesma venda ja esta em outra NF-e, por EPEC: cancele esta (MOC 7.00, Anexo III, item 2.3.3)"
            }
            Self::EspereOEpec => {
                "a mesma venda esta num EPEC ainda sem resposta: retome os pendentes, e so' cancele esta depois que ele \
                 estiver registrado"
            }
        }
    }

    /// O que a linha `r`, como ela esta agora, pede; `None` = a venda tem uma nota so'.
    pub(super) fn da_nota(notas: &NotasNfe, r: &Registro) -> Option<Self> {
        if r.situacao == Situacao::Autorizada && !r.substituida_por.is_empty() {
            return Some(if r.epec_sem_resposta {
                Self::EspereOEpec
            } else {
                Self::CanceleEsta
            });
        }
        if r.substitui.is_empty() {
            return None;
        }
        let original = notas.registro(&r.substitui).map(|o| o.situacao);
        match r.situacao {
            Situacao::Cancelada | Situacao::Denegada => match original {
                Ok(Situacao::Cancelada | Situacao::Denegada) | Err(ErroNotas::NaoEncontrada) => {
                    None
                }
                // a pasta que nao se le agora: na duvida, avisa
                Ok(_) | Err(_) => Some(Self::OriginalPodeValer),
            },
            Situacao::Autorizada | Situacao::Epec => {
                (original == Ok(Situacao::Autorizada)).then_some(Self::CanceleAOriginal)
            }
            // a inutilizada e' linha de faixa, nunca de nota
            Situacao::Pendente | Situacao::Inutilizada => None,
        }
    }
}
