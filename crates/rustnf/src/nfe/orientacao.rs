// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que um `cStat` quer dizer para quem emite e o que fazer a seguir, em palavras de quem nao e' contador.
//!
//! A mensagem oficial ([`super::cstat`]) diz o que a SEFAZ conferiu; ela nao diz o que fazer. A tabela
//! `dados/nfe_orientacao.json` traz, para os codigos de resultado de processamento, de denegacao e para as rejeicoes mais
//! comuns, o que houve, o que fazer e o passo seguinte ([`Passo`]), com a regra do MOC ou da NT de onde vem. Codigo de
//! rejeicao fora dessa tabela recebe a orientacao geral da classe, que vem do MOC 7.00, Visao Geral, item 5.1.6
//! (tabela 5-4): a nota rejeitada e' descartada, nao fica no banco da SEFAZ e pode ser corrigida e transmitida de novo;
//! a denegada fica no banco com esse status e a operacao nao pode ser realizada. O item 4.3.8 (Uso Indevido; rejeicao
//! 656, Consumo Indevido) manda corrigir antes de transmitir de novo: o envio repetido da mesma nota rejeitada e' bloqueado.
//!
//! Fontes: <https://www.confaz.fazenda.gov.br/legislacao/arquivo-manuais/moc7-visao-geral.pdf>,
//! <https://www.confaz.fazenda.gov.br/legislacao/arquivo-manuais/moc7-anexo-i-leiaute-e-rv.pdf> e as Notas Tecnicas
//! listadas em `docs/FONTES.md`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use super::cstat::{self, Classe};

const TABELA: &str = include_str!("../../dados/nfe_orientacao.json");

/// O passo seguinte, do ponto de vista de quem emite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Passo {
    /// Deu certo: guardar o XML e seguir.
    Concluido,
    /// Corrigir o que a mensagem aponta e transmitir de novo; o numero continua livre.
    Corrigir,
    /// Transmitir a MESMA nota de novo, sem mudar nada (a SEFAZ nao a tem).
    Reenviar,
    /// Consultar a nota pela chave ANTES de qualquer reenvio: ela pode ja' existir na SEFAZ.
    Consultar,
    /// Esperar e repetir o mesmo pedido mais tarde (servico ou lote ocupado), sem mudar a nota.
    Aguardar,
    /// O servico da SEFAZ esta parado: emitir em contingencia ou esperar.
    Contingencia,
    /// Nada a reenviar por este caminho: o numero foi consumido (denegacao) ou o prazo do pedido passou.
    Encerrado,
}

impl Passo {
    /// O nome estavel do passo (`concluido`, `corrigir`, `reenviar`, `consultar`, `aguardar`, `contingencia`, `encerrado`).
    #[must_use]
    pub fn nome(self) -> &'static str {
        match self {
            Self::Concluido => "concluido",
            Self::Corrigir => "corrigir",
            Self::Reenviar => "reenviar",
            Self::Consultar => "consultar",
            Self::Aguardar => "aguardar",
            Self::Contingencia => "contingencia",
            Self::Encerrado => "encerrado",
        }
    }

    fn de_nome(t: &str) -> Option<Self> {
        Some(match t {
            "concluido" => Self::Concluido,
            "corrigir" => Self::Corrigir,
            "reenviar" => Self::Reenviar,
            "consultar" => Self::Consultar,
            "aguardar" => Self::Aguardar,
            "contingencia" => Self::Contingencia,
            "encerrado" => Self::Encerrado,
            _ => return None,
        })
    }
}

/// A orientacao para um retorno da SEFAZ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Orientacao {
    /// O codigo, sem zero a esquerda.
    pub cstat: String,
    /// A mensagem oficial; vazia se o codigo nao esta na tabela de `cStat`.
    pub mensagem: String,
    /// A classe do codigo.
    pub classe: Classe,
    /// O que aconteceu com a nota.
    pub o_que_houve: String,
    /// O que fazer.
    pub o_que_fazer: String,
    /// O passo seguinte.
    pub passo: Passo,
    /// Campo ou grupo do leiaute que o codigo aponta, quando a tabela o sabe (`dhEmi`, `NCM`...).
    pub campo: Option<String>,
    /// O item (`nItem`) que a SEFAZ acrescentou ao `xMotivo`, quando acrescentou.
    pub item: Option<u32>,
    /// A regra do MOC ou da NT de onde vem a orientacao; vazio na orientacao geral da classe.
    pub regra: String,
    /// A orientacao e' especifica do codigo (`true`) ou a geral da classe (`false`).
    pub especifica: bool,
}

#[derive(Deserialize)]
struct Linha {
    o_que_houve: String,
    o_que_fazer: String,
    passo: String,
    #[serde(default)]
    campo: Option<String>,
    regra: String,
}

#[derive(Deserialize)]
struct Arquivo {
    orientacao: BTreeMap<String, Linha>,
}

fn tabela() -> &'static BTreeMap<String, Linha> {
    static T: OnceLock<BTreeMap<String, Linha>> = OnceLock::new();
    T.get_or_init(|| {
        serde_json::from_str::<Arquivo>(TABELA)
            .map(|a| a.orientacao)
            .unwrap_or_default()
    })
}

/// O `nItem` que a SEFAZ acrescenta ao `xMotivo` (`[nItem:3]`, `[nItem: 3]`), quando ha.
#[must_use]
pub fn item_do_motivo(motivo: &str) -> Option<u32> {
    let i = motivo.find("nItem")?;
    let resto = motivo[i + "nItem".len()..].trim_start_matches([':', ' ', '=']);
    let d: String = resto.chars().take_while(char::is_ascii_digit).collect();
    d.parse().ok().filter(|n| *n > 0)
}

fn geral(classe: Classe) -> (&'static str, &'static str, Passo) {
    match classe {
        Classe::Autorizada => (
            "A nota foi autorizada e vale como documento fiscal.",
            "Guarde o XML com o protocolo e entregue o DANFE.",
            Passo::Concluido,
        ),
        Classe::Cancelada => (
            "O cancelamento foi registrado: a nota nao vale mais.",
            "Guarde o XML do evento junto com o da nota.",
            Passo::Concluido,
        ),
        Classe::Denegada => (
            "A SEFAZ denegou o uso: a nota ficou registrada com esse status, nao vale como documento fiscal e o numero foi \
             consumido.",
            "Nao reenvie e nao cancele: guarde o XML. A operacao nao pode ser feita enquanto a irregularidade cadastral \
             existir; a proxima nota usa outro numero.",
            Passo::Encerrado,
        ),
        Classe::Rejeitada => (
            "A SEFAZ recusou a nota: ela foi descartada, nao existe na SEFAZ e o numero continua livre.",
            "Corrija o que a mensagem aponta e transmita de novo (pode ser o mesmo numero). Nao repita o envio sem \
             corrigir: o envio repetido e' bloqueado como consumo indevido.",
            Passo::Corrigir,
        ),
        Classe::Processamento => (
            "Resultado de processamento da SEFAZ.",
            "Siga o que a mensagem diz.",
            Passo::Aguardar,
        ),
        Classe::Desconhecida => (
            "Codigo fora da tabela do MOC e das Notas Tecnicas conhecidas.",
            "Consulte a nota pela chave antes de qualquer reenvio: so' a consulta diz se ela existe na SEFAZ.",
            Passo::Consultar,
        ),
    }
}

/// A orientacao para o `cStat` e o `xMotivo` que a SEFAZ devolveu (o motivo so' e' lido para achar o `nItem`).
#[must_use]
pub fn orientar(cstat_: &str, motivo: &str) -> Orientacao {
    let cod = cstat::normalizar(cstat_);
    let entrada = cstat::consultar(&cod);
    let classe = entrada.map_or(Classe::Desconhecida, |e| e.classe);
    let mensagem = entrada.map(|e| e.mensagem.clone()).unwrap_or_default();
    let item = item_do_motivo(motivo);
    match tabela().get(&cod) {
        Some(l) => Orientacao {
            cstat: cod,
            mensagem,
            classe,
            o_que_houve: l.o_que_houve.clone(),
            o_que_fazer: l.o_que_fazer.clone(),
            passo: Passo::de_nome(&l.passo).unwrap_or(geral(classe).2),
            campo: l.campo.clone(),
            item,
            regra: l.regra.clone(),
            especifica: true,
        },
        None => {
            let (houve, fazer, passo) = geral(classe);
            Orientacao {
                cstat: cod,
                mensagem,
                classe,
                o_que_houve: houve.to_string(),
                o_que_fazer: fazer.to_string(),
                passo,
                campo: None,
                item,
                regra: String::new(),
                especifica: false,
            }
        }
    }
}

/// Os codigos que tem orientacao especifica, em ordem numerica.
#[must_use]
pub fn especificos() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = tabela().keys().map(String::as_str).collect();
    v.sort_by_key(|c| c.parse::<u32>().unwrap_or(u32::MAX));
    v
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_tabela_embutida_le_e_todo_passo_e_conhecido() {
        assert!(!tabela().is_empty());
        for (cod, l) in tabela() {
            assert!(
                Passo::de_nome(&l.passo).is_some(),
                "{cod}: passo {}",
                l.passo
            );
            assert!(
                cstat::consultar(cod).is_some(),
                "{cod} fora da tabela de cStat"
            );
            assert!(!l.regra.trim().is_empty(), "{cod} sem regra");
        }
    }

    #[test]
    fn item_do_motivo_aceita_os_jeitos_da_sefaz() {
        assert_eq!(
            item_do_motivo("Rejeicao: NCM inexistente [nItem:3]"),
            Some(3)
        );
        assert_eq!(item_do_motivo("Rejeicao: x [nItem: 12]"), Some(12));
        assert_eq!(item_do_motivo("Rejeicao: x"), None);
        assert_eq!(item_do_motivo("[nItem:0]"), None);
    }
}
