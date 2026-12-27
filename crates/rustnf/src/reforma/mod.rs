// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reforma tributaria do consumo (IBS/CBS, LC 214/2025) como dado e regra.
//!
//! * [`anexos`] -- os itens dos anexos da LC 214/2025 que citam NCM (texto compilado do Planalto,
//!   `dados/anexos_lc214.json`) e a `cClassTrib` SUGERIDA pelo NCM do produto (o texto do item vai junto: a pessoa
//!   escolhe);
//! * [`tabela`] --CST e cClassTrib oficiais (portal da NFe/SVRS e Calculadora da RFB), embutidos de
//!   `dados/cclasstrib.json` com `include_str!`;
//! * [`atividades_sn`] -- cAtivSN: catalogo de atividades do Simples Nacional (base da Calculadora RTC da RFB),
//!   embutido de `dados/atividades_sn.json`: anexo/fator r, documento admitido, motivos e lista da calculadora;
//! * [`indop`] -- cIndOp (Anexo VII da Reforma Tributaria do Consumo, v1.03.00), embutido de `dados/indop.json`: em que
//!   documento fiscal cada codigo vale;
//! * [`credpres`] -- cCredPres: codigo do credito presumido do IBS e da CBS (IT 2025.002 v1.70), embutido de
//!   `dados/ccredpres.json`, e as regras da NT 2025.002 que o conferem no item da NF-e e no evento 211110;
//! * [`aliquotas`] -- calendario 2026-2033 e a aliquota do ANO do fato gerador (LC 214/2025, arts. 343-349);
//! * [`calendario`] -- o inicio da cobranca (fim do periodo de testes de 2026) e o ano de regime de cada data;
//! * [`previa`] -- a base de calculo e o IBS/CBS de um servico, como a Sefin Nacional vai calcular;
//! * `seletivo` (feature `nfe`) -- o Imposto Seletivo do item da NF-e e da NFC-e: cClassTribIS e NCMIS (IT 2026.004),
//!   embutidos de `dados/seletivo.json`, a conferencia e a conta da NT 2026.013;
//! * `calculo` (feature `nfe`) -- o IBS/CBS de uma mercadoria por item e o total da NF-e (`IBSCBSTot`, `vNFTot`);
//! * `preco_final` (feature `nfe`) -- do preco anunciado, ja' com o IBS e a CBS, ao valor sem eles que vai no `vProd`;
//! * `valor_final` (feature `nfe`) -- o valor final do produto, do desconto e das despesas (NT 2026.012), so' a conta.
//!
//! A DPS nao leva valor de IBS/CBS calculado (quem calcula e' a Sefin Nacional): este modulo serve para conferir
//! o que vai na DPS e para consultar as tabelas e as aliquotas. Percentual em x10000 (4 casas, `i64`). Todo
//! arredondamento e' "meio para o par", como a calculadora oficial (registro de decisao ADR003): os VALORES da previa
//! (base, aliquota efetiva, IBS, CBS, veja [`previa`]) e a LEITURA de um texto de aliquota ou de reducao com mais de 4
//! casas. Os casos em `tests/casos/reforma.json` conferem texto a texto.
pub mod aliquotas;
pub mod anexos;
pub mod atividades_sn;
#[cfg(feature = "nfe")]
pub mod calculo;
pub mod calendario;
pub mod credpres;
mod decimal;
pub mod indop;
#[cfg(feature = "nfe")]
pub mod preco_final;
pub mod previa;
#[cfg(feature = "nfe")]
pub mod seletivo;
pub mod tabela;
#[cfg(feature = "nfe")]
pub mod valor_final;

use std::fmt;

/// Texto exato de um numero JSON com casas decimais, que o `serde_json` entrega ja' em `f64`. Ate' 15 digitos
/// significativos e abaixo de 10^15 o `f64` guarda o literal sem perda e o texto mais curto que volta ao mesmo `f64` e'
/// o proprio literal; acima disso o valor pode ter mudado no caminho, e e' recusado: valor de dinheiro vai como texto.
pub(crate) fn texto_de_f64(x: f64) -> Result<String, String> {
    let t = x.to_string();
    let digitos = t
        .bytes()
        .filter(u8::is_ascii_digit)
        .skip_while(|b| *b == b'0')
        .count();
    if !x.is_finite() || x.abs() >= 1e15 || digitos > 15 {
        return Err(format!(
            "o numero {t} passa de 15 digitos significativos e o numero JSON nao guarda o valor exato -- mande o \
             valor como texto, entre aspas"
        ));
    }
    Ok(t)
}

/// Confere todo numero de um JSON de entrada pelo [`texto_de_f64`] (os inteiros o `serde_json` guarda exatos);
/// o erro diz o caminho do campo.
pub(crate) fn conferir_numeros_json(v: &serde_json::Value, caminho: &str) -> Result<(), String> {
    use serde_json::Value;
    match v {
        Value::Number(n) if !(n.is_i64() || n.is_u64()) => {
            texto_de_f64(n.as_f64().unwrap_or(f64::NAN))
                .map(|_| ())
                .map_err(|m| format!("{caminho}: {m}"))
        }
        Value::Object(m) => m.iter().try_for_each(|(k, x)| {
            let c = if caminho.is_empty() {
                k.clone()
            } else {
                format!("{caminho}.{k}")
            };
            conferir_numeros_json(x, &c)
        }),
        Value::Array(l) => l
            .iter()
            .enumerate()
            .try_for_each(|(i, x)| conferir_numeros_json(x, &format!("{caminho}[{i}]"))),
        _ => Ok(()),
    }
}

/// O inteiro escalado pelo [`escala`] cabe no `i64` (o valor gigante nao da' a volta em silencio).
pub(crate) fn cabe(v: i128, campo: &str) -> Resultado<i64> {
    i64::try_from(v).map_err(|_| ErroReforma::novo(format!("{campo}: valor fora do limite"), ""))
}

/// Erro de negocio com mensagem pronta para mostrar a quem emite; `regra` = regra/rejeicao da NT quando ha (ex.: `UB14-20/1024`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroReforma {
    pub mensagem: String,
    pub regra: String,
}

impl ErroReforma {
    pub fn novo(mensagem: impl Into<String>, regra: impl Into<String>) -> Self {
        ErroReforma {
            mensagem: mensagem.into(),
            regra: regra.into(),
        }
    }
}

impl fmt::Display for ErroReforma {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.mensagem)
    }
}

impl std::error::Error for ErroReforma {}

pub type Resultado<T> = Result<T, ErroReforma>;

/// Divisao inteira com arredondamento meio-para-o-par: no empate exato fica o quociente par; fora dele, o mais
/// proximo. Negativo espelha.
pub(crate) fn div_arred(num: i128, den: i128) -> i128 {
    debug_assert!(den > 0);
    let q = num / den;
    let r2 = (num % den).abs() * 2;
    if r2 > den || (r2 == den && q % 2 != 0) {
        q + num.signum()
    } else {
        q
    }
}

/// Texto decimal ('10,5', '-1.25', '') -> inteiro com `casas` casas, meio-para-o-par no que sobrar. Vazio = 0.
pub(crate) fn escala(s: &str, casas: u32, campo: &str) -> Resultado<i128> {
    let t = s.trim().replace(',', ".");
    if t.is_empty() {
        return Ok(0);
    }
    let (neg, corpo) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(&t)),
    };
    let (i, f) = corpo.split_once('.').unwrap_or((corpo, ""));
    let ok = !(i.is_empty() && f.is_empty())
        && i.bytes().all(|b| b.is_ascii_digit())
        && f.bytes().all(|b| b.is_ascii_digit())
        && i.len() <= 20
        && f.len() <= 18;
    if !ok {
        let curto: String = s.chars().take(20).collect();
        return Err(ErroReforma::novo(
            format!("{campo}: '{curto}' nao e numero"),
            "",
        ));
    }
    let fe = f.len() as u32;
    let m: i128 = format!("{}{}", if i.is_empty() { "0" } else { i }, f)
        .parse()
        .unwrap_or(0);
    let v = if fe <= casas {
        m * 10i128.pow(casas - fe)
    } else {
        div_arred(m, 10i128.pow(fe - casas))
    };
    Ok(if neg { -v } else { v })
}

/// Centavos -> "123.45".
#[cfg(feature = "nfe")]
pub(crate) fn fmt2(v: i64) -> String {
    fmt_casas(v as i128, 2)
}

/// x10000 -> "0.9000".
pub(crate) fn fmt4(v: i64) -> String {
    fmt_casas(v as i128, 4)
}

pub(crate) fn fmt_casas(v: i128, casas: u32) -> String {
    let neg = v < 0;
    let d = v.unsigned_abs();
    let p = 10u128.pow(casas);
    format!(
        "{}{}.{:0w$}",
        if neg { "-" } else { "" },
        d / p,
        d % p,
        w = casas as usize
    )
}

/// x10000 -> texto normalizado ('8.75', '0.1', '0').
pub(crate) fn fmt_norm4(v: i64) -> String {
    let s = fmt4(v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s.is_empty() || s == "-" {
        "0".into()
    } else {
        s
    }
}

/// Ano do FATO GERADOR ('AAAA', 'AAAA-MM', 'AAAA-MM-DD...'). Nunca o relogio.
pub fn ano_de(data: &str) -> Resultado<i32> {
    let t = data.trim();
    let a = t.get(..4).filter(|x| x.bytes().all(|b| b.is_ascii_digit()));
    match a {
        Some(x) => Ok(x.parse().unwrap_or(0)),
        None => {
            let curto: String = data.chars().take(20).collect();
            Err(ErroReforma::novo(
                format!("data/competencia invalida: '{curto}' (use AAAA-MM-DD ou AAAA-MM)"),
                "",
            ))
        }
    }
}

/// 'AAAA-MM-DD' (dia 01 quando vem so' AAAA-MM; 01-01 quando vem so' o ano) -- para comparar com vigencia. Mes e dia
/// com 1 ou 2 digitos; depois do dia pode vir a hora (`T...` ou espaco). Data que nao existe ou fora do formato e'
/// recusada: antes "2027-7-15" virava "2027-01-01" e "2027-13-45" passava, e o calculo pegava a aliquota de outro dia.
pub fn data_iso(data: &str) -> Resultado<String> {
    let t = data.trim();
    let ano = ano_de(t)?;
    let invalida = || {
        let curto: String = data.chars().take(20).collect();
        ErroReforma::novo(
            format!("data/competencia invalida: '{curto}' (use AAAA-MM-DD ou AAAA-MM)"),
            "",
        )
    };
    // ano_de garantiu 4 digitos ASCII no comeco
    let resto = &t[4..];
    if resto.is_empty() {
        return Ok(format!("{ano:04}-01-01"));
    }
    let numero = |s: &str| -> Option<(u32, usize)> {
        let n = s.bytes().take_while(u8::is_ascii_digit).count();
        if (1..=2).contains(&n) {
            s[..n].parse().ok().map(|v| (v, n))
        } else {
            None
        }
    };
    let resto = resto.strip_prefix('-').ok_or_else(invalida)?;
    let (mes, n) = numero(resto).ok_or_else(invalida)?;
    let resto = &resto[n..];
    let dia = if resto.is_empty() {
        1
    } else {
        let resto = resto.strip_prefix('-').ok_or_else(invalida)?;
        let (dia, n) = numero(resto).ok_or_else(invalida)?;
        let depois = &resto[n..];
        if !(depois.is_empty() || depois.starts_with('T') || depois.starts_with(' ')) {
            return Err(invalida());
        }
        dia
    };
    chrono::NaiveDate::from_ymd_opt(ano, mes, dia).ok_or_else(invalida)?;
    Ok(format!("{ano:04}-{mes:02}-{dia:02}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod testes {
    use super::*;

    #[test]
    fn escala_e_formato() {
        assert_eq!(escala("5.555", 2, "x").unwrap(), 556);
        assert_eq!(escala("-0.005", 2, "x").unwrap(), 0); // empate: fica o par (0)
        assert_eq!(escala("-0.015", 2, "x").unwrap(), -2);
        assert_eq!(escala("0.025", 2, "x").unwrap(), 2);
        assert_eq!(escala("0.0250001", 2, "x").unwrap(), 3);
        assert_eq!(div_arred(225, 1000), 0);
        assert_eq!(div_arred(2250, 1000), 2);
        assert_eq!(div_arred(3500, 1000), 4);
        assert_eq!(div_arred(-2500, 1000), -2);
        assert_eq!(div_arred(-1500, 1000), -2);
        assert_eq!(div_arred(-1501, 1000), -2);
        assert_eq!(div_arred(2501, 1000), 3);
        assert_eq!(escala("10,5", 4, "x").unwrap(), 105_000);
        assert_eq!(escala("", 2, "x").unwrap(), 0);
        assert!(escala("1a", 2, "x").is_err());
        assert_eq!(fmt_casas(-5, 2), "-0.05");
        assert_eq!(fmt4(9000), "0.9000");
        assert_eq!(fmt_norm4(87_500), "8.75");
        assert_eq!(fmt_norm4(0), "0");
        assert_eq!(data_iso("2026-1").unwrap(), "2026-01-01");
        assert_eq!(data_iso("2026-10-03T10:00").unwrap(), "2026-10-03");
        assert_eq!(data_iso("2027-7-15").unwrap(), "2027-07-15");
        assert_eq!(data_iso("2027").unwrap(), "2027-01-01");
        assert_eq!(data_iso("2027-02").unwrap(), "2027-02-01");
        assert_eq!(data_iso("2027-03-22 10:00").unwrap(), "2027-03-22");
        for torta in [
            "2027-13-45",
            "2027-13",
            "2027-02-30",
            "20271003",
            "2027/10/03",
            "2027-123",
            "2027-10-03x",
            "2027-",
        ] {
            assert!(data_iso(torta).is_err(), "{torta}");
        }
    }
}
