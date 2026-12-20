// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os anexos da LC 214/2025 que citam NCM (alimentos, dispositivos medicos e de acessibilidade, higiene, insumos
//! agropecuarios, hortifruti...) e a classificacao do IBS/CBS (`cClassTrib`) de cada um: a SUGESTAO pelo NCM do produto.
//!
//! Dado: `dados/anexos_lc214.json`, do texto compilado oficial do Planalto
//! (`https://www.planalto.gov.br/ccivil_03/leis/lcp/lcp214.htm`), com a redacao riscada descartada (o Anexo XIV foi
//! revogado pela LC 227/2026). Cada item traz o texto como esta na lei e os codigos NCM dele, com as excecoes escritas
//! nele ("exceto os produtos da subposicao 0306.11"). O anexo de cada `cClassTrib` vem da propria tabela oficial
//! ([`ClassTrib::anexo`]).
//!
//! O programa so' SUGERE: muitos itens tem condicao que o codigo nao decide ("em conformidade com os requisitos da
//! legislacao especifica", "quando adquiridos por orgaos da administracao publica", "ressalvados os do Anexo I"). Quem
//! usa mostra o texto do item junto com as classificacoes e a pessoa escolhe.

use std::sync::OnceLock;

use serde::Deserialize;

use super::tabela::{self, ClassTrib};

const DADOS: &str = include_str!("../../dados/anexos_lc214.json");

/// Um anexo da LC 214 que cita NCM.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Anexo {
    /// O numero em romano (`"I"`, `"XV"`).
    #[serde(rename = "anexo")]
    pub romano: String,
    /// O numero (1 a 15), o mesmo do campo `anexo` da tabela de `cClassTrib`.
    pub numero: u8,
    /// O titulo como esta na lei.
    pub titulo: String,
}

/// Um item de um anexo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// O anexo (romano).
    pub anexo: String,
    /// O numero do item como esta na lei (`"8"`, `"2.10"`).
    pub item: String,
    /// O texto do item como esta na lei.
    pub texto: String,
    /// Os codigos NCM do item, sem pontos (2 = capitulo, 4 = posicao, 5 a 8 = subposicao, item e subitem).
    pub ncm: Vec<String>,
    /// As excecoes escritas no item, sem pontos.
    pub exceto: Vec<String>,
}

impl Item {
    /// Se o item cita o NCM de 8 digitos `ncm`: algum codigo do item comeca o NCM e nenhuma excecao o comeca.
    #[must_use]
    pub fn abrange(&self, ncm: &str) -> bool {
        self.ncm.iter().any(|c| ncm.starts_with(c.as_str()))
            && !self.exceto.iter().any(|c| ncm.starts_with(c.as_str()))
    }
}

/// O que o NCM sugere em um item: o anexo, o item e as classificacoes do anexo que valem no documento e na data.
#[derive(Debug, Clone)]
pub struct Sugestao {
    /// O anexo.
    pub anexo: &'static Anexo,
    /// O item que cita o NCM.
    pub item: &'static Item,
    /// As `cClassTrib` do anexo validas no documento e na data, em ordem de codigo (pode ser vazia).
    pub classificacoes: Vec<&'static ClassTrib>,
}

/// Uma linha de `itens` do arquivo: `[anexo, item, texto, ncm, exceto]`.
type Linha = (String, String, String, Vec<String>, Vec<String>);

#[derive(Deserialize)]
struct Bruto {
    anexos: Vec<Anexo>,
    itens: Vec<Linha>,
}

struct Dados {
    anexos: Vec<Anexo>,
    itens: Vec<Item>,
}

fn dados() -> &'static Dados {
    static D: OnceLock<Dados> = OnceLock::new();
    D.get_or_init(|| {
        let b: Bruto = serde_json::from_str(DADOS).expect("anexos_lc214.json embutido invalido");
        Dados {
            anexos: b.anexos,
            itens: b
                .itens
                .into_iter()
                .map(|(anexo, item, texto, ncm, exceto)| Item {
                    anexo,
                    item,
                    texto,
                    ncm,
                    exceto,
                })
                .collect(),
        }
    })
}

/// Os anexos que citam NCM, em ordem de numero.
#[must_use]
pub fn anexos() -> &'static [Anexo] {
    &dados().anexos
}

/// Todos os itens, na ordem da lei.
#[must_use]
pub fn itens() -> &'static [Item] {
    &dados().itens
}

/// O anexo pelo numero em romano.
#[must_use]
pub fn anexo(romano: &str) -> Option<&'static Anexo> {
    anexos().iter().find(|a| a.romano == romano)
}

/// Os itens que citam o NCM (com ou sem pontos; so' o de 8 digitos busca), na ordem da lei.
#[must_use]
pub fn itens_do_ncm(ncm: &str) -> Vec<&'static Item> {
    let d: String = ncm.chars().filter(char::is_ascii_digit).collect();
    if d.len() != 8 || ncm.chars().any(|c| !c.is_ascii_digit() && c != '.') {
        return Vec::new();
    }
    itens().iter().filter(|i| i.abrange(&d)).collect()
}

/// As `cClassTrib` do anexo `numero` (o campo `anexo` da tabela oficial) que valem no `documento` (`nfe`, `nfce`...) e na
/// `data` (`AAAA-MM-DD`; `None` = sem conferir a vigencia), em ordem de codigo.
#[must_use]
pub fn classificacoes_do_anexo(
    numero: u8,
    documento: &str,
    data: Option<&str>,
) -> Vec<&'static ClassTrib> {
    let mut v: Vec<&ClassTrib> = tabela::classificacoes(None, Some(documento), data)
        .into_iter()
        .filter(|c| c.anexo == Some(i64::from(numero)))
        .collect();
    v.sort_by(|a, b| a.codigo.cmp(&b.codigo));
    v
}

/// O que o NCM sugere: cada item dos anexos que o cita, com as classificacoes do anexo validas no `documento` e na
/// `data`. Vazio quando a lei nao cita o NCM (a classificacao segue a regra geral, ou outra que nao vem do NCM).
#[must_use]
pub fn sugestoes(ncm: &str, documento: &str, data: Option<&str>) -> Vec<Sugestao> {
    itens_do_ncm(ncm)
        .into_iter()
        .filter_map(|item| {
            let anexo = anexo(&item.anexo)?;
            Some(Sugestao {
                anexo,
                item,
                classificacoes: classificacoes_do_anexo(anexo.numero, documento, data),
            })
        })
        .collect()
}
