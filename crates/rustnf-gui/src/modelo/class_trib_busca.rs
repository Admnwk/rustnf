// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A busca da classificacao do IBS/CBS (`cClassTrib`) no produto da Nova NF-e (emitente sem inscricao estadual) e o que
//! o campo diz embaixo. Usa a tabela oficial embutida na biblioteca (`rustnf::reforma::tabela`): so' as classificacoes
//! que valem na NF-e no dia. O programa nunca escolhe: mostra as opcoes e a pessoa clica numa.

use chrono::NaiveDate;
use rustnf::reforma::{anexos, tabela};

use super::busca_codigo::{OpcaoBusca, ResultadoBusca};
use super::previa_avulsa::classificacoes_que_casam;

/// Quantas opcoes a lista mostra; o rodape diz quantas casaram alem disso.
pub const LIMITE_DA_BUSCA_CLASS_TRIB: usize = 30;

/// A dica do rodape quando nada casa.
pub const DICA_NADA_CLASS_TRIB: &str =
    "Tente outra palavra (\"alimentação\", \"medicamentos\", \"exportação\") ou os primeiros dígitos do código.";

/// O documento da busca: a Nova NF-e e' a NF-e (modelo 55).
const DOCUMENTO: &str = "nfe";

/// Busca as classificacoes da NF-e vigentes em `data`, por palavras (sem acento, todas) no codigo, no nome ou na
/// descricao oficial. Termo vazio: nada (e `buscou` falso).
#[must_use]
pub fn buscar_class_trib(termo: &str, data: NaiveDate) -> ResultadoBusca {
    if termo.trim().is_empty() {
        return ResultadoBusca::default();
    }
    let dia = data.format("%Y-%m-%d").to_string();
    let todas = classificacoes_que_casam(termo, DOCUMENTO, Some(&dia));
    ResultadoBusca {
        total: todas.len(),
        opcoes: todas
            .into_iter()
            .take(LIMITE_DA_BUSCA_CLASS_TRIB)
            .map(|c| OpcaoBusca {
                codigo: c.codigo.clone(),
                formatado: format!("{} · {}", c.codigo, c.nome),
                // o nome muitas vezes ja' e' a descricao inteira: nao repete
                descricao: if c.descricao == c.nome {
                    String::new()
                } else {
                    c.descricao.clone()
                },
            })
            .collect(),
        buscou: true,
    }
}

/// Um item dos anexos da LC 214 que cita o NCM do produto, com as classificacoes do anexo que valem na NF-e.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SugestaoDoNcm {
    /// `Anexo I, item 8`.
    pub onde: String,
    /// O titulo do anexo, como esta na lei.
    pub anexo: String,
    /// O texto do item, como esta na lei (com as condicoes que o codigo nao decide).
    pub texto: String,
    /// As classificacoes do anexo que valem na NF-e no dia (pode ser vazia).
    pub opcoes: Vec<OpcaoBusca>,
}

/// O que a LC 214 diz do NCM do produto: os itens dos anexos que o citam, cada um com as classificacoes do anexo
/// validas na NF-e em `data`. Vazio quando a lei nao o cita (ou o NCM nao tem 8 digitos). So' sugere: a pessoa le o
/// texto do item e escolhe.
#[must_use]
pub fn sugestoes_pelo_ncm(ncm: &str, data: NaiveDate) -> Vec<SugestaoDoNcm> {
    let dia = data.format("%Y-%m-%d").to_string();
    anexos::sugestoes(ncm, DOCUMENTO, Some(&dia))
        .into_iter()
        .map(|s| SugestaoDoNcm {
            onde: format!("Anexo {}, item {}", s.anexo.romano, s.item.item),
            anexo: s.anexo.titulo.clone(),
            texto: s.item.texto.clone(),
            opcoes: s
                .classificacoes
                .into_iter()
                .map(|c| OpcaoBusca {
                    codigo: c.codigo.clone(),
                    formatado: format!("{} · {}", c.codigo, c.nome),
                    descricao: String::new(),
                })
                .collect(),
        })
        .collect()
}

/// O que o campo da classificacao diz embaixo, conforme o que esta digitado: o nome oficial, o aviso de que nao serve
/// na NF-e de `data`, ou como achar.
#[must_use]
pub fn ajuda_do_class_trib(codigo: &str, data: NaiveDate) -> String {
    let c = codigo.trim();
    if c.is_empty() {
        return "Vazio = 000001, tributação integral (a regra geral). Outro caso (alimentação, medicamentos, \
                exportação)? Clique em \"Buscar classificação\"."
            .into();
    }
    if c.len() != 6 || !c.bytes().all(|b| b.is_ascii_digit()) {
        return "6 dígitos. Não sabe? Clique em \"Buscar classificação\" e escreva o caso.".into();
    }
    let Ok(k) = tabela::classificacao(c) else {
        return format!(
            "A classificação {c} não está na tabela do programa: confira o código ou use a busca."
        );
    };
    if !k.vale_em(DOCUMENTO) {
        return format!(
            "A classificação {c} não vale na NF-e (a tabela oficial não permite): use a busca para achar a da NF-e."
        );
    }
    let dia = data.format("%Y-%m-%d").to_string();
    // o Err da vigencia so' vem da data de entrada malformada, e `dia` sai do NaiveDate (AAAA-MM-DD sempre); as datas da
    // tabela sao comparadas como texto, sem leitura que falhe
    // CALADO-OK: a pessoa ve "nao vale em <data>"
    if !k.vigente(&dia).unwrap_or(false) {
        return format!(
            "A classificação {c} não vale em {}: use a busca para achar a de hoje.",
            data.format("%d/%m/%Y")
        );
    }
    format!("{c}: {}", k.nome)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn dia(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn codigos(r: &ResultadoBusca) -> Vec<&str> {
        r.opcoes.iter().map(|o| o.codigo.as_str()).collect()
    }

    #[test]
    fn o_leigo_acha_pela_descricao_sem_acento() {
        let hoje = dia("2026-12-20");
        // "cesta basica" so' aparece na descricao oficial do 200003 (o nome fala em alimentacao humana)
        let r = buscar_class_trib("Cesta Básica", hoje);
        assert_eq!(codigos(&r), ["200003"]);
        assert!(r.buscou && r.total == 1);
        let o = &r.opcoes[0];
        assert!(
            o.formatado
                .starts_with("200003 · Vendas de produtos destinados"),
            "{}",
            o.formatado
        );
        assert!(
            o.descricao.to_lowercase().contains("cesta b"),
            "{}",
            o.descricao
        );
        // pelo codigo; nome igual a descricao nao repete
        let integral = buscar_class_trib("000001", hoje);
        assert_eq!(codigos(&integral), ["000001"]);
        assert_eq!(integral.opcoes[0].descricao, "");
    }

    #[test]
    fn so_as_da_nfe_e_em_ordem_de_codigo() {
        let hoje = dia("2026-12-20");
        // 000006 e' "tributadas integralmente" so' da NFS-e: fica fora da NF-e
        let r = buscar_class_trib("integralmente", hoje);
        assert_eq!(codigos(&r), ["000001"]);
        let varias = buscar_class_trib("medicamentos", hoje);
        let cs = codigos(&varias);
        let mut ordenados = cs.clone();
        ordenados.sort_unstable();
        assert!(cs.len() > 1, "{cs:?}");
        assert_eq!(cs, ordenados);
        assert!(varias
            .opcoes
            .iter()
            .all(|o| tabela::classificacao(&o.codigo).unwrap().vale_em("nfe")));
    }

    #[test]
    fn a_lista_corta_no_limite_o_vazio_nao_busca_e_o_nada_diz_o_que_fazer() {
        let hoje = dia("2026-12-20");
        let r = buscar_class_trib("a", hoje);
        assert_eq!(r.opcoes.len(), LIMITE_DA_BUSCA_CLASS_TRIB);
        assert!(r.total > LIMITE_DA_BUSCA_CLASS_TRIB);
        let vazio = buscar_class_trib("  ", hoje);
        assert_eq!(vazio, ResultadoBusca::default());
        let nada = buscar_class_trib("zzzzqqqq", hoje);
        assert!(nada.buscou && nada.total == 0);
        assert_eq!(
            nada.rodape(DICA_NADA_CLASS_TRIB).as_deref(),
            Some(format!("Nada encontrado. {DICA_NADA_CLASS_TRIB}").as_str())
        );
        // antes do inicio da tabela (05/05/2025) nada vale
        assert!(buscar_class_trib("000001", dia("2025-01-01"))
            .opcoes
            .is_empty());
    }

    #[test]
    fn a_sugestao_pelo_ncm_traz_o_item_da_lei_e_as_classificacoes_da_nfe() {
        let hoje = dia("2026-12-20");
        let cafe = sugestoes_pelo_ncm("0901.21.00", hoje);
        assert_eq!(cafe.len(), 1);
        assert_eq!(cafe[0].onde, "Anexo I, item 8");
        assert!(
            cafe[0].anexo.starts_with("PRODUTOS DESTINADOS"),
            "{}",
            cafe[0].anexo
        );
        assert!(
            cafe[0].texto.starts_with("Café da posição 09.01"),
            "{}",
            cafe[0].texto
        );
        assert_eq!(
            codigos(&ResultadoBusca {
                opcoes: cafe[0].opcoes.clone(),
                total: 1,
                buscou: true
            }),
            ["200003"]
        );
        assert!(cafe[0].opcoes[0]
            .formatado
            .starts_with("200003 · Vendas de produtos destinados"));
        // dispositivo medico: as duas do Anexo IV (60% e a aliquota zero na compra publica), a pessoa le e escolhe
        let bolsa = sugestoes_pelo_ncm("30069110", hoje);
        assert_eq!(bolsa.len(), 1);
        let cs: Vec<&str> = bolsa[0].opcoes.iter().map(|o| o.codigo.as_str()).collect();
        assert_eq!(cs, ["200005", "200030"]);
        // a lei nao cita: nada; antes de a tabela valer: o item sem classificacao
        assert!(sugestoes_pelo_ncm("22030000", hoje).is_empty());
        assert!(sugestoes_pelo_ncm("", hoje).is_empty());
        let antes = sugestoes_pelo_ncm("09012100", dia("2025-01-01"));
        assert_eq!(antes.len(), 1);
        assert!(antes[0].opcoes.is_empty());
    }

    #[test]
    fn a_ajuda_do_campo_conforme_o_codigo() {
        let hoje = dia("2026-12-20");
        assert_eq!(
            ajuda_do_class_trib("000001", hoje),
            "000001: Situações tributadas integralmente pelo IBS e CBS."
        );
        assert!(ajuda_do_class_trib("", hoje).starts_with("Vazio = 000001, tributação integral"));
        let como = "6 dígitos. Não sabe? Clique em \"Buscar classificação\" e escreva o caso.";
        assert_eq!(ajuda_do_class_trib("2000", hoje), como);
        assert_eq!(
            ajuda_do_class_trib("999999", hoje),
            "A classificação 999999 não está na tabela do programa: confira o código ou use a busca."
        );
        assert!(
            ajuda_do_class_trib("000006", hoje)
                .starts_with("A classificação 000006 não vale na NF-e"),
            "so' da NFS-e"
        );
        assert_eq!(
            ajuda_do_class_trib("000001", dia("2025-01-01")),
            "A classificação 000001 não vale em 01/01/2025: use a busca para achar a de hoje."
        );
    }
}
