// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Calendario das Notas Tecnicas da NF-e: a data em que cada regra passa a valer, por ambiente.
//!
//! Cada linha traz a NT e a versao em que a data esta no "Historico de Alteracoes / Cronograma" da propria nota
//! tecnica (Portal Nacional da NF-e, <https://www.nfe.fazenda.gov.br/portal>). Quando uma versao nova da NT muda a
//! data, vale a da versao mais nova. Producao e' o ambiente de autorizacao; homologacao e' o de teste da SEFAZ, que
//! na maioria das NT abre antes (a data de homologacao pode variar por UF nesse intervalo).

use chrono::NaiveDate;

/// Ambiente da SEFAZ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ambiente {
    /// Autorizacao com valor fiscal (`tpAmb` 1).
    Producao,
    /// Testes (`tpAmb` 2).
    Homologacao,
}

/// Uma regra ou mudanca de leiaute e quando ela passa a valer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vigencia {
    /// Identificador estavel da linha.
    pub chave: &'static str,
    /// A Nota Tecnica e a versao de onde vem a data.
    pub nt: &'static str,
    /// O que muda.
    pub descricao: &'static str,
    /// Inicio em producao.
    pub producao: NaiveDate,
    /// Inicio em homologacao; `None` = a NT nao da data propria (vale a de producao).
    pub homologacao: Option<NaiveDate>,
}

impl Vigencia {
    /// Quando a regra passa a valer no ambiente (homologacao sem data propria usa a de producao).
    #[must_use]
    pub fn inicio(&self, ambiente: Ambiente) -> NaiveDate {
        match ambiente {
            Ambiente::Producao => self.producao,
            Ambiente::Homologacao => self.homologacao.unwrap_or(self.producao),
        }
    }
}

/// Data fixa da tabela; data impossivel nao compila.
const fn d(ano: i32, mes: u32, dia: u32) -> NaiveDate {
    match NaiveDate::from_ymd_opt(ano, mes, dia) {
        Some(x) => x,
        None => panic!("data impossivel na tabela de vigencias"),
    }
}

const fn v(
    chave: &'static str,
    nt: &'static str,
    descricao: &'static str,
    producao: NaiveDate,
    homologacao: Option<NaiveDate>,
) -> Vigencia {
    Vigencia {
        chave,
        nt,
        descricao,
        producao,
        homologacao,
    }
}

const TABELA: [Vigencia; 28] = [
    v(
        "nt2021_003.grupo_i",
        "NT 2021.003 v1.50",
        "GTIN no Cadastro Centralizado (CCG), grupo I: tabaco, farmaceuticos e brinquedos",
        d(2022, 9, 12),
        Some(d(2022, 7, 25)),
    ),
    v(
        "nt2021_003.etapa_2",
        "NT 2021.003 v1.50",
        "GTIN no CCG, etapa 2: a NCM da nota confere com a do CCG",
        d(2023, 6, 12),
        Some(d(2023, 3, 6)),
    ),
    v(
        "nt2021_003.grupo_ii",
        "NT 2021.003 v1.50",
        "GTIN no CCG, grupo II: bebidas, cimento, higiene pessoal e cosmeticos (producao adiada na v1.21)",
        d(2023, 7, 3),
        Some(d(2023, 4, 3)),
    ),
    v(
        "nt2021_003.grupo_iii",
        "NT 2021.003 v1.50",
        "GTIN no CCG, grupo III",
        d(2024, 9, 2),
        Some(d(2024, 4, 1)),
    ),
    v(
        "nt2021_003.grupo_iv",
        "NT 2021.003 v1.50",
        "GTIN no CCG, grupo IV",
        d(2025, 10, 1),
        Some(d(2025, 7, 1)),
    ),
    v(
        "nt2021_003.grupo_v",
        "NT 2021.003 v1.50",
        "GTIN no CCG, grupo V",
        d(2027, 9, 1),
        Some(d(2027, 4, 1)),
    ),
    v(
        "nt2025_002.vc02_40",
        "NT 2025.002 v1.40",
        "VC02-40: emitente do DF-e referenciado na devolucao",
        d(2026, 8, 3),
        Some(d(2026, 7, 1)),
    ),
    v(
        "nt2025_002.vc02_14",
        "NT 2025.002 v1.52",
        "VC02-14: a devolucao referencia o documento so' no grupo DFeReferenciado (producao movida de 05/10 para 03/11/2026 na v1.52)",
        d(2026, 11, 3),
        Some(d(2026, 7, 1)),
    ),
    v(
        "nt2025_002.v1_53",
        "NT 2025.002 v1.53",
        "devolucao com a chave no cabecalho ou no item; no cabecalho, uma unica chave (B25-40)",
        d(2026, 11, 16),
        Some(d(2026, 11, 9)),
    ),
    v(
        "nt2026_002.vc02_04_tpimp6",
        "NT 2026.002 v1.10",
        "VC02-04 passa a valer tambem na NF-e com tpImp=6 (DANFE Simplificado)",
        d(2026, 10, 5),
        Some(d(2026, 9, 1)),
    ),
    v(
        "nt2026_002.v1_11_adiadas",
        "NT 2026.002 v1.11",
        "I08-180, BA02-35 e VC02-40 adiadas em producao de 05/10 para 14/12/2026 (homologacao em 01/09/2026, v1.10)",
        d(2026, 12, 14),
        Some(d(2026, 9, 1)),
    ),
    v(
        "pl_010h",
        "NT 2026.005 v1.01 e NT 2026.008 v1.01",
        "pacote de esquemas PL_010h (campos do Simples Nacional na NF-e e valor liquido do produto); producao adiada de          16/11 para 14/12/2026 pela NT 2026.005 v1.01 (Portal Nacional da NF-e, 02/12/2026)",
        d(2026, 12, 14),
        Some(d(2026, 10, 26)),
    ),
    v(
        "pl_010i",
        "NT 2025.002 v1.60",
        "pacote de esquemas PL_010i: competApur obrigatorio no gTransfCred (UB106a), tpNFDebito 09 e campos novos \
         opcionais; homologacao ate 07/12/2026",
        d(2026, 12, 14),
        Some(d(2026, 12, 7)),
    ),
    v(
        "nt2025_002.v1_60",
        "NT 2025.002 v1.60",
        "regras do 1o lote da v1.60: B25.1-30 (tpNFDebito 03 e 08 bloqueados, rejeicao 1289), B25-80 e I08-144 com o \
         tpNFDebito 09, excecao 2 da UB18-10/UB37-10/UB56-20 com a complementar, o credito 01 e o debito 04, aliquota \
         de 2027 aceita na homologacao de 2026; homologacao ate 07/12/2026",
        d(2026, 12, 14),
        Some(d(2026, 12, 7)),
    ),
    v(
        "nt2025_002.v1_61",
        "NT 2025.002 v1.61",
        "ajuste de regras com producao imediata (publicada em 09/12/2026): UB62-10 (devolucao da CBS recusada tambem na \
         NF-e, 1187), UB122-12 (cCredPres que nao se apropria pela nota, 1368), excecao 2 da UB120-20 (Suframa com cCredPres 07, 10, 11 ou 13); UB62a-10 e UB63-10 removidas",
        d(2026, 12, 9),
        Some(d(2026, 12, 9)),
    ),
    v(
        "nt2025_002.v1_62",
        "NT 2025.002 v1.62",
        "adiamento da cobranca para 01/03/2027 (publicada em 24/12/2026, efeito imediato): ate 28/02/2027 valem as \
         aliquotas do IBS de 2026 e de 2027 (UB18-10 e UB37-10, excecao 4) e, na nota emitida desde 01/01/2027, as duas da CBS \
         (UB56-20, excecao 7); a UB18-10 e a UB37-10 deixam de conferir a compra governamental de ente 1 a 4",
        d(2026, 12, 24),
        Some(d(2026, 12, 24)),
    ),
    v(
        "nt2025_002.cbs_ad_rem",
        "NT 2025.002 v1.62",
        "CBS da monofasia de combustiveis so' por unidade (ad rem): UB95a-20 (1246) e UB100-10 (1258), pelo ano da emissao \
         (2027), com a producao em 01/03/2027",
        d(2027, 3, 1),
        Some(d(2027, 1, 1)),
    ),
    v(
        "nt2026_011.lote1",
        "NT 2026.011 v1.01",
        "eventos RTC do 1o lote: 211122 (credito de CBS na devolucao de venda anterior a marco de 2027, no Ambiente \
         Nacional) e 211134 (aceite de credito por nota de debito)",
        d(2027, 1, 18),
        Some(d(2027, 1, 11)),
    ),
    v(
        "nt2026_008.nb01_30",
        "NT 2026.008 v1.01",
        "NB01-30",
        d(2027, 3, 1),
        Some(d(2027, 2, 1)),
    ),
    v(
        "nt2026_013.campos",
        "NT 2026.013 v1.00",
        "grupo do Imposto Seletivo no leiaute novo (IS com o gIS e o ISTot), com as tabelas cClassTribIS e NCMIS do IT \
         2026.004; a cobranca do imposto comeca com a do IBS e da CBS",
        d(2027, 2, 2),
        Some(d(2027, 1, 25)),
    ),
    v(
        "nt2026_013.regras",
        "NT 2026.013 v1.00",
        "regras do Imposto Seletivo: UB01-25 (1011), UB01-30 (1013, so' na NF-e 55), UB02-10 (1014), UB02-15 (1012), UB02-20 \
         (1016), UB03-10 (1015), UB03-20 (1017), W31-10 (1073), W31-20 (1117) e W33-10 (1075); a 1013 vale desta data em \
         diante, e as outras a montagem aplica desde que o grupo existe no leiaute",
        d(2027, 3, 15),
        Some(d(2027, 1, 25)),
    ),
    v(
        "nt2026_011.lote2",
        "NT 2026.011 v1.01",
        "eventos RTC do 2o lote (112124, 112160, 211114, 211118, 211144, 211154, 211158, 211170, 211180 e 211190; \
         o 211150 e os estornos 211154/211158 tambem na NFC-e) e leiaute ou regras novas de 110001, 112110, 112130, \
         112150, 211110, 211124 e 211140",
        d(2027, 4, 5),
        Some(d(2027, 3, 8)),
    ),
    v(
        "nt2025_002.v1_60_onda2",
        "NT 2025.002 v1.60",
        "2a onda da v1.60: a I08-140 (327) e a I08-141 (1179) passam a cobrar o CFOP de devolucao da nota de debito 09 \
         (retorno por recusa parcial); a VC02-20 (1072) deixa de valer na nota de debito 07 (perda em estoque, varios \
         DFeReferenciado); as regras novas da onda (VC01-60, VC04-10, VC04-30, VC04-32, VC04-40, UB116-10 sem a \
         excecao do debito 07, UB118a-20/-30/-40 do dPerda e VD01-10/-20 e VD03-05/-10/-20/-30 do gPagAntecipado do \
         item) a montagem aplica desde o PL_010i",
        d(2027, 3, 22),
        Some(d(2027, 2, 22)),
    ),
    v(
        "nt2025_002.v1_60_onda3",
        "NT 2025.002 v1.60",
        "3a onda da v1.60: UB18-20 (1313) e UB37-20 (1314), a aliquota do IBS na compra governamental de 2027-2028 \
         pelo ente comprador (art. 473 da LC 214/2025); na nota de debito 07 (perda em estoque), o estorno de credito ou \
         o ICMS no item (UB116-40, 1317) e o dPerda no estorno (UB118a-10, 1318); o gPagAntecipado do cabecalho deixa de \
         ser aceito (BC01-10, 1290: so' o do item); no credito presumido, UB122-30 (1322), UB122-40 (1323) e a \
         declaracao de pagamento ao fornecedor (UB122a-20, 1325); a VC01-30 (1038) cobra o DFeReferenciado na nota de \
         debito 09, no bem movel usado e no item com gEstornoCred",
        d(2027, 4, 26),
        Some(d(2027, 3, 29)),
    ),
    v(
        "nt2026_007.v1_12",
        "NT 2026.007 v1.12",
        "emitente sem IE: a NF-e de importacao pode levar o ICMS (N01-10, excecao 3), e a de devolucao, o ICMSUFDest fora da \
         operacao do DIFAL (NA01-30, excecao 4) ou nenhum (NA01-20, excecao 13)",
        d(2027, 1, 18),
        Some(d(2027, 1, 11)),
    ),
    v(
        "nt2023_002.inutilizacao_ac_ba_sp",
        "NT 2023.002 v1.02",
        "servico de inutilizacao eliminado em AC, BA e SP",
        d(2026, 11, 11),
        Some(d(2026, 11, 11)),
    ),
    v(
        "nt2023_002.assincrono",
        "NT 2023.002 v1.02",
        "autorizacao assincrona (indSinc=0) recusada com o cStat 129",
        d(2027, 4, 5),
        Some(d(2027, 2, 1)),
    ),
    v(
        "nt2026_010.danfe_rtc",
        "NT 2026.010 v1.10",
        "DANFE com o leiaute da Reforma Tributaria (v1.10: monofasia e IS Ad Rem no item, valores comerciais)",
        d(2026, 12, 1),
        None,
    ),
];

/// A linha de `chave`; `None` se a tabela nao a tem.
#[must_use]
pub fn buscar(chave: &str) -> Option<&'static Vigencia> {
    TABELA.iter().find(|x| x.chave == chave)
}

/// Quando a regra `chave` passa a valer no ambiente; `None` se a chave nao existe.
#[must_use]
pub fn inicio(chave: &str, ambiente: Ambiente) -> Option<NaiveDate> {
    buscar(chave).map(|x| x.inicio(ambiente))
}

/// A regra `chave` vale no `dia` (inclusive) no ambiente? `None` se a chave nao existe.
#[must_use]
pub fn vigente(chave: &str, dia: NaiveDate, ambiente: Ambiente) -> Option<bool> {
    inicio(chave, ambiente).map(|i| dia >= i)
}

/// A tabela inteira em ordem de inicio em producao (e, no empate, pela chave).
#[must_use]
pub fn listar() -> Vec<&'static Vigencia> {
    let mut v: Vec<&'static Vigencia> = TABELA.iter().collect();
    v.sort_by_key(|x| (x.producao, x.chave));
    v
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod testes {
    use super::*;

    /// `vigente` e `inicio` devolvem `None` para chave que nao esta na tabela, e quem chama le `None` como "ainda nao
    /// vale" (`unwrap_or(false)`): uma chave escrita errada abriria o portao calada. Toda chave citada no codigo do
    /// workspace tem de existir.
    #[test]
    fn toda_chave_usada_no_codigo_existe_na_tabela() {
        fn varrer(pasta: &std::path::Path, achadas: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(pasta).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    if p.file_name().is_some_and(|n| n != "target") {
                        varrer(&p, achadas);
                    }
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let texto = std::fs::read_to_string(&p).unwrap_or_default();
                    // tambem os atalhos da montagem (`vigencia(..)` e `desde(..)`), que caem em `NaiveDate::MIN`
                    for marca in [
                        "vigencias::vigente(\"",
                        "vigencias::inicio(\"",
                        "vigencia(\"",
                        "desde(n, dia, \"",
                    ] {
                        for (i, _) in texto.match_indices(marca) {
                            let resto = &texto[i + marca.len()..];
                            let chave = &resto[..resto.find('"').unwrap()];
                            achadas.push((p.display().to_string(), chave.to_string()));
                        }
                    }
                }
            }
        }
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut achadas = Vec::new();
        varrer(&crates, &mut achadas);
        assert!(
            achadas.len() >= 4,
            "a varredura nao achou o codigo: {achadas:?}"
        );
        for (onde, chave) in achadas {
            assert!(
                buscar(&chave).is_some(),
                "{onde}: chave de vigencia que nao existe: {chave}"
            );
        }
    }

    #[test]
    fn o_calculo_do_ibs_cbs_usa_as_datas_da_nt_2025_002() {
        use crate::reforma::calculo::{V1_60_INICIO, V1_60_ONDA3_INICIO, V1_62_INICIO};
        for (chave, (p, h)) in [
            ("nt2025_002.v1_60", V1_60_INICIO),
            ("nt2025_002.v1_60_onda3", V1_60_ONDA3_INICIO),
            ("nt2025_002.v1_62", V1_62_INICIO),
        ] {
            let txt = |a| inicio(chave, a).map(|d| d.to_string());
            assert_eq!(
                (txt(Ambiente::Producao), txt(Ambiente::Homologacao)),
                (Some(p.to_string()), Some(h.to_string())),
                "{chave}"
            );
        }
    }

    #[test]
    fn chaves_unicas_e_homologacao_nao_depois_da_producao() {
        let mut chaves: Vec<&str> = TABELA.iter().map(|x| x.chave).collect();
        chaves.sort_unstable();
        chaves.dedup();
        assert_eq!(chaves.len(), TABELA.len());
        for x in &TABELA {
            if let Some(h) = x.homologacao {
                assert!(h <= x.producao, "{}", x.chave);
            }
        }
    }
}
