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
    /// A nota e' a do EPEC, que vale, e a pasta nao leu agora a que ela substituia.
    ConfiraAOriginal,
    /// A nota e' a do EPEC, que a SEFAZ da UF recusou, e a que ela substituia esta autorizada: por ora, a unica da venda.
    CorrijaEstaAntes,
    /// A nota e' a do EPEC, recusada com o numero inutilizado, e a que ela substituia esta autorizada: a unica da venda.
    SoAOriginalVale,
    /// A nota e' a do EPEC, corrigida depois de recusada e ainda sem resposta, e a que ela substituia esta autorizada.
    RetomeEstaAntes,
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
            Self::ConfiraAOriginal => {
                "a NF-e que esta substituiu pode valer tambem, e a pasta de notas nao a leu agora: confira-a na lista e, se \
                 ela estiver autorizada, cancele-a"
            }
            Self::CanceleEsta => {
                "a mesma venda ja esta em outra NF-e, por EPEC: cancele esta (MOC 7.00, Anexo III, item 2.3.3)"
            }
            Self::EspereOEpec => {
                "a mesma venda esta num EPEC ainda sem resposta, ou cuja NF-e a SEFAZ recusou: retome os pendentes (ou corrija \
                 a recusada), e so' cancele esta depois que a outra estiver resolvida; se o numero da outra estiver \
                 inutilizado, nao cancele esta e fale com o contador"
            }
            Self::CorrijaEstaAntes => {
                "a NF-e que esta substituiu tambem esta autorizada, e a SEFAZ recusou esta: corrija esta, com a mesma chave, e \
                 so' cancele a outra depois que esta for autorizada"
            }
            Self::SoAOriginalVale => {
                "a NF-e que esta substituiu esta autorizada, e esta nao sera, com o numero inutilizado: nao cancele a outra, e \
                 fale com o contador"
            }
            Self::RetomeEstaAntes => {
                "a NF-e que esta substituiu tambem esta autorizada, e esta, que a SEFAZ ja recusou uma vez, ainda nao: retome os \
                 pendentes, e so' cancele a outra depois que esta for autorizada"
            }
        }
    }

    /// O que a linha `antes` pede depois que um evento a deixou em `situacao`. Nao le a linha de novo: a leitura que falha
    /// calaria o aviso.
    pub(super) fn depois_do_evento(
        notas: &NotasNfe,
        antes: &Registro,
        situacao: Situacao,
    ) -> Option<Self> {
        Self::da_nota(
            notas,
            &Registro {
                situacao,
                // autorizada, denegada ou cancelada, a recusa de antes nao conta mais
                ja_recusada: antes.ja_recusada && situacao == Situacao::Epec,
                ..antes.clone()
            },
        )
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
            Situacao::Autorizada | Situacao::Epec => match original {
                Ok(Situacao::Autorizada) if r.corrigivel() && r.recusa_de_inutilizado() => {
                    Some(Self::SoAOriginalVale)
                }
                Ok(Situacao::Autorizada) if r.corrigivel() => Some(Self::CorrijaEstaAntes),
                Ok(Situacao::Autorizada) if r.ja_recusada => Some(Self::RetomeEstaAntes),
                Ok(Situacao::Autorizada) => Some(Self::CanceleAOriginal),
                Ok(_) | Err(ErroNotas::NaoEncontrada) => None,
                Err(_) => Some(Self::ConfiraAOriginal),
            },
            // a inutilizada e' linha de faixa, nunca de nota
            Situacao::Pendente | Situacao::Inutilizada => None,
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// O indice ilegivel nao diz que a venda tem uma nota so': na duvida, avisa.
    #[test]
    fn a_pasta_que_nao_le_a_original_avisa() {
        let pasta = crate::testes_comuns::PastaTemporaria::nova("duas-notas");
        let notas = NotasNfe::abrir(pasta.caminho()).unwrap();
        let epec = Registro {
            substitui: "35261011222333000181550010000040011135724686".into(),
            ..Registro::default()
        };
        let pede = |s| DuasNotas::depois_do_evento(&notas, &epec, s);
        // a original que nem esta na pasta
        for s in [Situacao::Epec, Situacao::Autorizada, Situacao::Cancelada] {
            assert_eq!(pede(s), None);
        }
        std::fs::create_dir_all(notas.pasta()).unwrap();
        std::fs::write(notas.pasta().join("indice.json"), "{").unwrap();
        assert!(notas.registro(&epec.substitui).is_err());
        assert_eq!(pede(Situacao::Epec), Some(DuasNotas::ConfiraAOriginal));
        assert_eq!(
            pede(Situacao::Autorizada),
            Some(DuasNotas::ConfiraAOriginal)
        );
        assert_eq!(
            pede(Situacao::Cancelada),
            Some(DuasNotas::OriginalPodeValer)
        );
        assert_eq!(pede(Situacao::Pendente), None);
    }
}
