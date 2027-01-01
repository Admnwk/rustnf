// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O limite de receita bruta anual do MEI e o quanto as notas de servico da pasta ja somam no ano.
//!
//! O teto vem da Lei Complementar 123/2006, art. 18-A, par. 1o e 2o, com a Lei Complementar 238/2026 (art. 2o para
//! 2027; art. 1o e art. 10, I, para 2028 em diante), <https://www.planalto.gov.br/ccivil_03/leis/lcp/lcp238.htm>. A
//! ampliacao de 2027 e 2028 depende da lei orcamentaria de cada ano (LC 238/2026, art. 3o): a tela cita a lei.
//!
//! O excesso segue o art. 18-A, par. 7o, III, da LC 123: ate 20% acima do teto, o MEI sai do regime a partir de 1o
//! de janeiro do ano seguinte; acima de 20%, desde 1o de janeiro do ano do excesso.
//!
//! A soma e' so' das notas de servico desta pasta: o que o MEI faturou sem nota, ou por outro emissor, nao esta nela.

use crate::notas::{ErroNotas, Notas, Situacao};

/// O teto de um ano: o anual e o mensal do ano de abertura (par. 2o), em centavos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Teto {
    /// Limite do ano-calendario, em centavos.
    pub anual: i64,
    /// Limite por mes de atividade no ano de abertura (fracao de mes conta como mes inteiro), em centavos.
    pub mensal: i64,
    /// A norma que fixa este teto, para a tela citar.
    pub fonte: &'static str,
}

/// O teto do ano-calendario `ano`.
#[must_use]
pub fn teto(ano: i32) -> Teto {
    match ano {
        ..=2026 => Teto {
            anual: 8_100_000,
            mensal: 675_000,
            fonte: "LC 123/2006, art. 18-A",
        },
        2027 => Teto {
            anual: 11_000_000,
            mensal: 916_667,
            fonte: "LC 238/2026, art. 2o",
        },
        _ => Teto {
            anual: 14_000_000,
            mensal: 1_166_667,
            fonte: "LC 123/2006, art. 18-A, com a LC 238/2026",
        },
    }
}

/// O teto do ano, ou o proporcional se a atividade comecou nele (`inicio` = mes de 1 a 12): o mensal vezes os meses
/// do inicio ate dezembro, contando o mes do inicio inteiro. Nunca acima do anual: com o mensal arredondado (R$ 9.166,67
/// em 2027), 12 meses dariam R$ 110.000,04, 4 centavos acima do teto da lei.
#[must_use]
pub fn teto_do_ano(ano: i32, inicio: Option<u32>) -> i64 {
    let t = teto(ano);
    match inicio {
        Some(m @ 1..=12) => (t.mensal * i64::from(13 - m)).min(t.anual),
        _ => t.anual,
    }
}

/// Onde o faturamento esta em relacao ao teto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Faixa {
    /// Abaixo de 80% do teto.
    Folga,
    /// De 80% ate o teto.
    Perto,
    /// Acima do teto, ate 20% a mais: sai do MEI no ano seguinte.
    Acima,
    /// Mais de 20% acima do teto: sai do MEI desde 1o de janeiro do ano do excesso.
    MuitoAcima,
}

/// A faixa de `faturado` contra `teto` (centavos).
#[must_use]
pub fn faixa(faturado: i64, teto: i64) -> Faixa {
    // as contas em inteiros: 80% e 120% sem arredondamento
    if faturado * 5 < teto * 4 {
        Faixa::Folga
    } else if faturado <= teto {
        Faixa::Perto
    } else if faturado * 5 <= teto * 6 {
        Faixa::Acima
    } else {
        Faixa::MuitoAcima
    }
}

/// O que as notas de um ano somam.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Faturamento {
    /// O valor das notas que valem (autorizadas e em analise fiscal), em centavos.
    pub total: i64,
    /// O mesmo, mes a mes (indice 0 = janeiro).
    pub por_mes: [i64; 12],
    /// Quantas notas entraram na soma.
    pub notas: usize,
    /// Quantas entraram pela data de emissao porque a competencia nao pode ser lida do XML.
    pub por_emissao: usize,
    /// Quantas notas do ano ficaram FORA da soma porque o valor no indice nao se le (a soma esta abaixo do real).
    pub ilegiveis: usize,
}

/// `1234.5` -> 123450, para comparar valores escritos de jeitos diferentes (`10`, `10.0`, `10.00`). Valor que nao se
/// le vale zero.
#[must_use]
pub fn centavos_do_texto(valor: &str) -> i64 {
    let v = valor.trim();
    let (inteiro, fracao) = v.split_once('.').unwrap_or((v, ""));
    if inteiro.is_empty() || !inteiro.bytes().all(|b| b.is_ascii_digit()) || fracao.len() > 2 {
        return 0;
    }
    let fracao: String = format!("{fracao:0<2}");
    let Ok(i) = inteiro.parse::<i64>() else {
        return 0;
    };
    let Ok(f) = fracao.parse::<i64>() else {
        return 0;
    };
    i.saturating_mul(100).saturating_add(f)
}

impl Notas {
    /// O faturamento do ano-calendario `ano` pelas notas de servico da pasta, pela competencia de cada nota (a nota
    /// sem competencia legivel cai pela data de emissao). A cancelada e a substituida nao entram: a substituta ja
    /// carrega o valor.
    ///
    /// # Errors
    ///
    /// Os de [`Notas::listar`] e de [`Notas::competencia`].
    pub fn faturamento_do_ano(&self, ano: i32) -> Result<Faturamento, ErroNotas> {
        let prefixo = format!("{ano:04}-");
        let mut f = Faturamento::default();
        for r in self.listar()? {
            if !matches!(r.situacao, Situacao::Autorizada | Situacao::AnaliseFiscal) {
                continue;
            }
            // a competencia nunca passa do dia da emissao: a nota emitida antes do ano nao e' dele, e nem se abre o XML
            if r.emissao.get(..4).is_some_and(|a| a < &prefixo[..4]) {
                continue;
            }
            let (mes, pela_emissao) = match self.competencia(&r)? {
                Some(c) => (c, false),
                None => (r.emissao.chars().take(7).collect(), true),
            };
            let Some(m) = mes
                .strip_prefix(&prefixo)
                .and_then(|m| m.parse::<usize>().ok())
                .filter(|m| (1..=12).contains(m))
            else {
                continue;
            };
            let Some(v) =
                crate::pedido::centavos(&r.valor_servico).and_then(|c| i64::try_from(c).ok())
            else {
                // antes entrava como zero, calado: o faturamento saia menor que o real
                f.ilegiveis += 1;
                continue;
            };
            f.total = f.total.saturating_add(v);
            f.por_mes[m - 1] = f.por_mes[m - 1].saturating_add(v);
            f.notas += 1;
            if pela_emissao {
                f.por_emissao += 1;
            }
        }
        Ok(f)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn teto_por_ano_conforme_a_lc_238() {
        assert_eq!(teto(2025).anual, 8_100_000);
        assert_eq!(teto(2026).anual, 8_100_000);
        assert_eq!(teto(2027).anual, 11_000_000);
        assert_eq!(teto(2028).anual, 14_000_000);
        assert_eq!(teto(2035).anual, 14_000_000);
        // o mensal do ano de abertura, como a lei escreve (R$ 6.750; R$ 9.166,67; R$ 11.666,67)
        assert_eq!(
            (teto(2026).mensal, teto(2027).mensal, teto(2028).mensal),
            (675_000, 916_667, 1_166_667)
        );
    }

    #[test]
    fn proporcional_conta_o_mes_do_inicio_inteiro() {
        // abriu em janeiro: 12 meses (o mensal vezes 12, nao o anual)
        assert_eq!(teto_do_ano(2026, Some(1)), 675_000 * 12);
        // abriu em outubro: outubro, novembro e dezembro
        assert_eq!(teto_do_ano(2026, Some(10)), 675_000 * 3);
        assert_eq!(teto_do_ano(2027, Some(12)), 916_667);
        // 2027 de janeiro: o mensal arredondado vezes 12 passaria 4 centavos do anual; fica o anual
        assert_eq!(teto_do_ano(2027, Some(1)), 11_000_000);
        // sem inicio no ano, ou mes invalido: o anual
        assert_eq!(teto_do_ano(2026, None), 8_100_000);
        assert_eq!(teto_do_ano(2026, Some(13)), 8_100_000);
    }

    #[test]
    fn faixas_nos_limites_exatos() {
        let t = 8_100_000;
        assert_eq!(faixa(0, t), Faixa::Folga);
        assert_eq!(faixa(6_479_999, t), Faixa::Folga);
        assert_eq!(faixa(6_480_000, t), Faixa::Perto);
        assert_eq!(faixa(t, t), Faixa::Perto);
        assert_eq!(faixa(t + 1, t), Faixa::Acima);
        assert_eq!(faixa(9_720_000, t), Faixa::Acima);
        assert_eq!(faixa(9_720_001, t), Faixa::MuitoAcima);
    }

    #[test]
    fn centavos_do_valor_escrito() {
        assert_eq!(centavos_do_texto("1234.5"), 123_450);
        assert_eq!(centavos_do_texto("10"), 1_000);
        assert_eq!(centavos_do_texto("0.99"), 99);
        assert_eq!(centavos_do_texto(" 7.05 "), 705);
        assert_eq!(centavos_do_texto("abc"), 0);
        assert_eq!(centavos_do_texto("1.234"), 0);
        assert_eq!(centavos_do_texto(""), 0);
    }
}
