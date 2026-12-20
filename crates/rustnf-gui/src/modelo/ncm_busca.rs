// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A busca de NCM da janela (o cartao do produto da Nova NF-e e o cadastro de produtos) e o que o campo NCM diz
//! embaixo. Usa a tabela embutida da biblioteca (`rustnf::ncm`): so' os NCM de 8 digitos vigentes no dia. O programa
//! nunca escolhe o codigo: mostra as opcoes e a pessoa clica numa. NCM fora da tabela e' AVISO, nunca recusa (a tabela
//! envelhece; a SEFAZ decide).

use chrono::NaiveDate;
use rustnf::ncm::{self, Situacao};

/// Quantas opcoes a lista mostra; o rodape diz quantas casaram alem disso.
pub const LIMITE_DA_BUSCA_NCM: usize = 30;

/// Uma opcao da lista de resultados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcaoNcm {
    /// Os 8 digitos.
    pub codigo: String,
    /// `0000.00.00`.
    pub formatado: String,
    /// A arvore da tabela, do capitulo ao subitem (o subitem sozinho muitas vezes e' so' "Outros").
    pub descricao: String,
}

/// O que a busca achou.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResultadoNcm {
    /// As opcoes mostradas, em ordem de codigo.
    pub opcoes: Vec<OpcaoNcm>,
    /// Quantas casaram ao todo (pode passar do que a lista mostra).
    pub total: usize,
    /// A pessoa escreveu algo (para dizer "nada encontrado" so' depois de buscar).
    pub buscou: bool,
}

impl ResultadoNcm {
    /// A frase embaixo da lista: nada achado, ou a lista cortada.
    #[must_use]
    pub fn rodape(&self) -> Option<String> {
        if !self.buscou {
            return None;
        }
        if self.total == 0 {
            return Some(
                "Nada encontrado. Tente outra palavra (\"camiseta\", \"cerveja\", \"parafuso\") ou os primeiros dígitos \
                 do código."
                    .into(),
            );
        }
        (self.total > self.opcoes.len()).then(|| {
            format!(
                "Mostrando {} de {}: escreva mais palavras para estreitar.",
                self.opcoes.len(),
                self.total
            )
        })
    }
}

/// Busca na tabela embutida, por palavras da descricao (sem acento, todas) ou pelos primeiros digitos do codigo, so'
/// os NCM vigentes em `data`. Termo vazio: nada (e `buscou` falso).
#[must_use]
pub fn buscar_ncm(termo: &str, data: NaiveDate) -> ResultadoNcm {
    if termo.trim().is_empty() {
        return ResultadoNcm::default();
    }
    let tabela = ncm::tabela();
    let busca = tabela.buscar(termo, LIMITE_DA_BUSCA_NCM, data);
    ResultadoNcm {
        opcoes: busca
            .ncm
            .iter()
            .map(|n| OpcaoNcm {
                codigo: n.codigo.clone(),
                formatado: n.formatado(),
                descricao: tabela.descricao_completa(&n.codigo, ncm::SEPARADOR),
            })
            .collect(),
        total: busca.total,
        buscou: true,
    }
}

/// O que o campo NCM diz embaixo, conforme o que esta digitado: o que o codigo e' (pela tabela), o aviso de que nao
/// esta nela, ou como achar.
#[must_use]
pub fn ajuda_do_ncm(codigo: &str, data: NaiveDate) -> String {
    let tabela = ncm::tabela();
    let r = tabela.validar(codigo, data);
    let formatado = ncm::formatar(&r.ncm);
    match r.situacao {
        Situacao::Valido => format!("{formatado}: {}", r.descricao),
        Situacao::Inexistente => {
            let quando = tabela.vigente_em().map_or_else(String::new, |d| {
                format!(" (vigente em {})", d.format("%d/%m/%Y"))
            });
            format!(
                "O NCM {formatado} não está na tabela do programa{quando}. Confira o código ou use a busca; se for \
                 mais novo que a tabela, a SEFAZ decide."
            )
        }
        Situacao::ForaDeVigencia => format!(
            "O NCM {formatado} não vale mais em {}: use a busca para achar o código de hoje.",
            data.format("%d/%m/%Y")
        ),
        _ => "8 dígitos. Não sabe? Clique em \"Buscar NCM\" e escreva o que é o produto.".into(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn dia(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn o_leigo_acha_a_camiseta_pela_descricao_com_a_arvore() {
        let r = buscar_ncm("camiseta algodão", dia("2026-12-20"));
        let camiseta = r
            .opcoes
            .iter()
            .find(|o| o.codigo == "61091000")
            .expect("6109.10.00 na lista");
        assert_eq!(camiseta.formatado, "6109.10.00");
        // A arvore inteira, nao so' o subitem: o leigo reconhece "camisetas" no nivel de cima.
        assert!(
            camiseta.descricao.contains(ncm::SEPARADOR),
            "{}",
            camiseta.descricao
        );
        assert!(r.total >= r.opcoes.len());
        assert!(r.buscou);
    }

    #[test]
    fn pelos_primeiros_digitos_e_em_ordem_de_codigo() {
        let r = buscar_ncm("2203", dia("2026-12-20"));
        assert_eq!(r.opcoes.len(), 1, "{r:?}");
        assert_eq!(r.opcoes[0].codigo, "22030000");
        assert!(r.opcoes[0].descricao.ends_with("Cervejas de malte."));
        let varios = buscar_ncm("6109", dia("2026-12-20"));
        let codigos: Vec<&str> = varios.opcoes.iter().map(|o| o.codigo.as_str()).collect();
        let mut ordenados = codigos.clone();
        ordenados.sort_unstable();
        assert_eq!(codigos, ordenados);
        assert!(codigos
            .iter()
            .all(|c| c.len() == 8 && c.starts_with("6109")));
    }

    #[test]
    fn a_lista_corta_no_limite_e_o_rodape_diz_quantos() {
        let r = buscar_ncm("outros", dia("2026-12-20"));
        assert_eq!(r.opcoes.len(), LIMITE_DA_BUSCA_NCM);
        assert!(r.total > LIMITE_DA_BUSCA_NCM);
        assert_eq!(
            r.rodape().as_deref(),
            Some(
                format!(
                    "Mostrando {LIMITE_DA_BUSCA_NCM} de {}: escreva mais palavras para estreitar.",
                    r.total
                )
                .as_str()
            )
        );
        // Lista inteira: sem rodape.
        assert_eq!(buscar_ncm("2203", dia("2026-12-20")).rodape(), None);
    }

    #[test]
    fn vazio_nao_busca_e_nada_achado_diz_o_que_fazer() {
        let vazio = buscar_ncm("   ", dia("2026-12-20"));
        assert_eq!(vazio, ResultadoNcm::default());
        assert_eq!(vazio.rodape(), None);
        let nada = buscar_ncm("zzzzqqqq", dia("2026-12-20"));
        assert!(nada.buscou && nada.opcoes.is_empty() && nada.total == 0);
        assert!(nada.rodape().unwrap().starts_with("Nada encontrado."));
    }

    #[test]
    fn a_ajuda_do_campo_conforme_o_codigo() {
        let hoje = dia("2026-12-20");
        let ok = ajuda_do_ncm("22030000", hoje);
        assert!(ok.starts_with("2203.00.00: "), "{ok}");
        assert!(ok.ends_with("Cervejas de malte."), "{ok}");
        // Formatado ou nao, o mesmo.
        assert_eq!(ajuda_do_ncm("2203.00.00", hoje), ok);
        let fora = ajuda_do_ncm("12345678", hoje);
        assert!(
            fora.starts_with(
                "O NCM 1234.56.78 não está na tabela do programa (vigente em 20/12/2026)."
            ),
            "{fora}"
        );
        let como = "8 dígitos. Não sabe? Clique em \"Buscar NCM\" e escreva o que é o produto.";
        assert_eq!(ajuda_do_ncm("", hoje), como);
        assert_eq!(ajuda_do_ncm("2203", hoje), como);
        // 2601.12.20 so' vale desde 01/02/2026: antes, fora de vigencia, e a busca do dia nao o oferece.
        let antes = dia("2026-01-15");
        assert_eq!(
            ajuda_do_ncm("26011220", antes),
            "O NCM 2601.12.20 não vale mais em 15/01/2026: use a busca para achar o código de hoje."
        );
        assert!(buscar_ncm("2601.12.2", antes).opcoes.is_empty());
        assert_eq!(buscar_ncm("2601.12.2", hoje).opcoes.len(), 1);
    }
}
