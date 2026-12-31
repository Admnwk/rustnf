// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Quais notas de servico sao de um mes: pela data de emissao do indice ou pela COMPETENCIA do servico.
//!
//! O contador fecha o mes pela competencia (`dCompet` da DPS). O indice nao a guarda (a linha de [`Registro`] nao tem
//! o campo, e um campo novo faria uma versao antiga recusar o indice novo): ela se le do XML guardado da nota.

use rustnf::nfse::leitura::ler_nfse;

use super::manutencao::LIMITE_XML;
use super::{ano_e_mes, ErroNotas, Filtro, Notas, Registro};

/// Pela qual data uma nota de servico e' do mes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Por {
    /// Pela data de emissao do indice (a que a lista da tela mostra).
    #[default]
    Emissao,
    /// Pela competencia do servico, lida do XML guardado. A nota sem XML na pasta cai pela emissao.
    Competencia,
}

impl Por {
    /// A frase que diz qual data vale, para a tela e para a linha de comando.
    #[must_use]
    pub fn frase(self) -> &'static str {
        match self {
            Self::Competencia => {
                "notas de serviço pela competência; NF-e e NFC-e pela data de emissão"
            }
            Self::Emissao => "todas as notas pela data de emissão",
        }
    }
}

/// As notas de servico de um mes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotasDoMes {
    /// As notas do mes, da mais recente para a mais antiga (a ordem de [`Notas::listar`]).
    pub registros: Vec<Registro>,
    /// Quantas delas entraram pela data de emissao porque a competencia nao pode ser lida (sem XML na pasta, ou XML
    /// ilegivel). Sempre zero em [`Por::Emissao`].
    pub por_emissao: usize,
}

/// A competencia de um XML de NFS-e como `AAAA-MM`.
fn mes_da_competencia(xml: &str) -> Option<String> {
    let nfse = ler_nfse(xml).ok()?;
    let (ano, mes) = ano_e_mes(&nfse.competencia).ok()?;
    Some(format!("{ano}-{mes}"))
}

impl Notas {
    /// A competencia (`AAAA-MM`) de uma nota, lida do XML guardado. `None`: a nota nao tem XML na pasta, o XML nao e'
    /// uma NFS-e legivel ou nao traz uma competencia valida.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Leitura`] se o XML existe e nao se le agora: pela emissao, a nota cairia calada em outro mes.
    pub fn competencia(&self, registro: &Registro) -> Result<Option<String>, ErroNotas> {
        // CALADO-OK: a linha sem chave ou data que sirva nao tem XML, e quem chama conta a nota que caiu pela emissao
        let Ok(caminho) = self.caminho_do_xml(&registro.chave, &registro.emissao) else {
            return Ok(None);
        };
        let xml = super::xml_se_ha(&caminho, LIMITE_XML)?;
        Ok(xml.and_then(|xml| mes_da_competencia(&xml)))
    }

    /// A nota foi emitida em ambiente de testes (`tpAmb` 2 da DPS, lido do XML guardado)? Sem XML legivel: `false`
    /// (o indice da NFS-e nao guarda o ambiente).
    #[must_use]
    pub fn de_homologacao(&self, registro: &Registro) -> bool {
        // CALADO-OK: a nota sem XML conta como valida, e o pacote do mes diz quais estao sem XML
        self.ambiente_de_teste(registro).unwrap_or(false)
    }

    /// Como [`Notas::de_homologacao`]; `None` = o XML nao esta la', nao se le agora ou nao diz o `tpAmb`, e nada se sabe.
    #[must_use]
    pub fn ambiente_de_teste(&self, registro: &Registro) -> Option<bool> {
        self.caminho_do_xml(&registro.chave, &registro.emissao)
            .ok()
            .and_then(|c| super::xml_se_ha(&c, LIMITE_XML).ok().flatten())
            .and_then(|xml| ler_nfse(&xml).ok())
            .and_then(|n| match n.ambiente.trim() {
                "1" => Some(false),
                "2" => Some(true),
                _ => None,
            })
    }

    /// As notas de servico do mes `mes` (`AAAA-MM`): pela data de emissao do indice ([`Por::Emissao`]) ou pela
    /// competencia lida do XML de cada nota ([`Por::Competencia`]). Na competencia, a nota cuja competencia nao se
    /// le cai pela emissao e e' contada em [`NotasDoMes::por_emissao`].
    ///
    /// # Errors
    ///
    /// [`ErroNotas::DataInvalida`] se `mes` nao for `AAAA-MM`; [`ErroNotas::Corrompido`] ou [`ErroNotas::Leitura`] do
    /// indice; os de [`Notas::competencia`].
    pub fn do_mes(&self, mes: &str, por: Por) -> Result<NotasDoMes, ErroNotas> {
        let emissao = Filtro::do_mes(mes)?;
        let mes = mes.trim();
        let mut saida = NotasDoMes::default();
        for r in self.listar()? {
            match por {
                Por::Emissao => {
                    if emissao.aceita(&r) {
                        saida.registros.push(r);
                    }
                }
                Por::Competencia => match self.competencia(&r)? {
                    Some(c) if c == mes => saida.registros.push(r),
                    Some(_) => {}
                    None if emissao.aceita(&r) => {
                        saida.por_emissao += 1;
                        saida.registros.push(r);
                    }
                    None => {}
                },
            }
        }
        Ok(saida)
    }
}
