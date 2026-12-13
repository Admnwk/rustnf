// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Inscricao estadual (IE): tamanho, composicao e digito verificador pela UF.
//!
//! O MOC 7.00 (Anexo I) recusa a IE "invalida para a UF: erro no tamanho, na composicao da IE, ou no digito
//! verificador" no emitente (C18-40, rejeicao 209), no destinatario (E17-50, 210), no substituto tributario (211), no
//! transportador (X07-20, 544) e nos locais de retirada e de entrega (971). A nota (*2) manda desprezar os zeros nao
//! significativos antes de conferir o digito: `0062521` e `62521` sao a mesma inscricao.
//!
//! As regras de cada UF sao as do "Roteiro de critica da inscricao estadual" que cada Secretaria publica no SINTEGRA
//! (<http://www.sintegra.gov.br/insc_est.html>, paginas `Cad_Estados/cad_XX.html`, lidas em 13/12/2026); os exemplos
//! dessas paginas sao os testes deste modulo. Onde a pagina da UF nao fixa um prefixo, ele nao e' conferido. Duas UF
//! tem regra mais nova que a do SINTEGRA:
//!
//! * GO: o "Roteiro de Critica da Inscricao Estadual de Goias" da Secretaria da Economia
//!   (<https://goias.gov.br/economia/?p=28618>): resto 1 da digito 1 de 10103105 a 10119997, e a 11094402 aceita 0 ou 1;
//! * TO: a Portaria SEFAZ-TO 676/2002 passou a IE a 9 digitos (2 do Estado, 6 sequenciais e o verificador), sem os
//!   digitos 3 e 4 do formato de 11; o verificador e' a mesma conta do roteiro sobre os 8 digitos. As duas formas passam.
//!
//! [`validar`] aceita `ISENTO` (quem decide se o isento cabe na operacao e' a regra da NF-e, nao este modulo).

use std::fmt;

/// Por que a IE nao vale para a UF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroIe {
    /// Sem nenhum digito significativo (vazia ou so' zeros).
    Vazia,
    /// UF fora das 27.
    Uf(String),
    /// Caractere que nao e' digito (fora `.`, `-`, `/` e espaco; e o `P` do produtor rural de SP).
    Caracteres,
    /// Tamanho que a UF nao usa; `esperado` em digitos.
    Tamanho {
        /// Tamanhos da UF.
        esperado: &'static [usize],
        /// Digitos significativos informados.
        informado: usize,
    },
    /// Inicio que a UF nao usa (texto do roteiro da UF).
    Prefixo(&'static str),
    /// Digito verificador nao confere.
    Digito,
}

impl fmt::Display for ErroIe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vazia => f.write_str("IE vazia ou so' com zeros"),
            Self::Uf(u) => write!(f, "UF desconhecida para conferir a IE: '{u}'"),
            Self::Caracteres => f.write_str("IE com caractere que nao e' digito"),
            Self::Tamanho {
                esperado,
                informado,
            } => {
                let t: Vec<String> = esperado.iter().map(ToString::to_string).collect();
                write!(f, "IE com {informado} digitos; a UF usa {}", t.join(" ou "))
            }
            Self::Prefixo(p) => write!(f, "IE deve comecar por {p}"),
            Self::Digito => f.write_str("digito verificador da IE nao confere"),
        }
    }
}

impl std::error::Error for ErroIe {}

/// As 27 UF.
pub const UFS: [&str; 27] = [
    "AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR",
    "PE", "PI", "RJ", "RN", "RS", "RO", "RR", "SC", "SP", "SE", "TO",
];

/// Confere a IE para a UF. `ISENTO` (sem diferenca de maiusculas) passa; `.`, `-`, `/` e espacos sao ignorados.
///
/// # Errors
///
/// [`ErroIe`] com o motivo.
pub fn validar(ie: &str, uf: &str) -> Result<(), ErroIe> {
    let uf = uf.trim().to_ascii_uppercase();
    if !UFS.contains(&uf.as_str()) {
        return Err(ErroIe::Uf(uf));
    }
    let limpa: String = ie
        .chars()
        .filter(|c| !(c.is_whitespace() || ".-/".contains(*c)))
        .collect::<String>()
        .to_ascii_uppercase();
    if limpa == "ISENTO" {
        return Ok(());
    }
    if uf == "SP" && limpa.starts_with('P') {
        return produtor_sp(&limpa[1..]);
    }
    if !limpa.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ErroIe::Caracteres);
    }
    let sig = limpa.trim_start_matches('0');
    if sig.is_empty() {
        return Err(ErroIe::Vazia);
    }
    let tamanhos = tamanhos(&uf);
    // MOC (*2): o tamanho se normaliza com zeros a esquerda; vale se algum tamanho da UF confere.
    let mut ultimo = None;
    for &t in tamanhos {
        if sig.len() > t {
            continue;
        }
        let d: Vec<u32> = format!("{sig:0>t$}")
            .bytes()
            .map(|b| u32::from(b - b'0'))
            .collect();
        match conferir(&uf, &d) {
            Ok(()) => return Ok(()),
            // o motivo que vale e' o do tamanho digitado; o do tamanho completado com zeros so' na falta dele
            Err(e) if t == sig.len() || ultimo.is_none() => ultimo = Some(e),
            Err(_) => {}
        }
    }
    Err(ultimo.unwrap_or(ErroIe::Tamanho {
        esperado: tamanhos,
        informado: sig.len(),
    }))
}

/// `true` se [`validar`] aceita.
#[must_use]
pub fn valida(ie: &str, uf: &str) -> bool {
    validar(ie, uf).is_ok()
}

fn tamanhos(uf: &str) -> &'static [usize] {
    match uf {
        "AC" | "DF" | "MG" => &[13],
        "BA" => &[8, 9],
        "MT" => &[11],
        "TO" => &[9, 11],
        "PE" => &[9, 14],
        "PR" | "RS" => &[10],
        "RJ" => &[8],
        "RN" => &[9, 10],
        "RO" => &[14],
        "SP" => &[12],
        _ => &[9],
    }
}

/// Soma dos produtos, peso a peso; `pesos` alinhado ao inicio de `d`.
fn soma(d: &[u32], pesos: &[u32]) -> u32 {
    d.iter().zip(pesos).map(|(a, b)| a * b).sum()
}

/// Modulo 11 mais comum dos roteiros: resto 0 ou 1 = digito 0; senao 11 - resto.
fn m11(s: u32) -> u32 {
    match s % 11 {
        0 | 1 => 0,
        r => 11 - r,
    }
}

/// Pesos 9..2 (da esquerda), os 8 digitos antes do verificador.
const P92: [u32; 8] = [9, 8, 7, 6, 5, 4, 3, 2];

fn dv(ok: bool) -> Result<(), ErroIe> {
    if ok {
        Ok(())
    } else {
        Err(ErroIe::Digito)
    }
}

fn prefixo(ok: bool, texto: &'static str) -> Result<(), ErroIe> {
    if ok {
        Ok(())
    } else {
        Err(ErroIe::Prefixo(texto))
    }
}

/// Junta os dois primeiros digitos num numero (prefixo do roteiro).
fn dois(d: &[u32]) -> u32 {
    d[0] * 10 + d[1]
}

#[allow(clippy::too_many_lines)] // uma regra por UF, cada uma pelo seu roteiro
fn conferir(uf: &str, d: &[u32]) -> Result<(), ErroIe> {
    let n = d.len();
    match uf {
        // AC: 01 + 9 digitos + 2 verificadores; pesos 4 3 2 9..2 e 5 4 3 2 9..2.
        "AC" | "DF" => {
            if uf == "AC" {
                prefixo(dois(d) == 1, "01")?;
            }
            let d1 = m11(soma(&d[..11], &[4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]));
            let d2 = m11(soma(&d[..12], &[5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]));
            dv(d[11] == d1 && d[12] == d2)
        }
        // AL: 24 + tipo (0, 3, 5, 7 ou 8); digito = (soma x 10) mod 11, 10 = 0.
        "AL" => {
            prefixo(
                dois(d) == 24 && [0, 3, 5, 7, 8].contains(&d[2]),
                "24 e tipo 0, 3, 5, 7 ou 8",
            )?;
            dv(d[8] == (soma(&d[..8], &P92) * 10 % 11) % 10)
        }
        // AP: 03; p e d pela faixa dos 8 primeiros digitos; diferenca 10 = 0, 11 = d.
        "AP" => {
            prefixo(dois(d) == 3, "03")?;
            let base = d[..8].iter().fold(0u32, |a, x| a * 10 + x);
            let (p, dd) = match base {
                3_000_001..=3_017_000 => (5, 0),
                3_017_001..=3_019_022 => (9, 1),
                _ => (0, 0),
            };
            let v = match 11 - (p + soma(&d[..8], &P92)) % 11 {
                10 => 0,
                11 => dd,
                v => v,
            };
            dv(d[8] == v)
        }
        // AM: soma < 11 -> 11 - soma; senao modulo 11 comum.
        "AM" => {
            let s = soma(&d[..8], &P92);
            dv(d[8] == if s < 11 { 11 - s } else { m11(s) })
        }
        // BA: 8 digitos (1o digito decide o modulo) ou 9 (2o digito decide). O 2o verificador (ultimo) sai primeiro,
        // sem o 1o; o 1o sai com o 2o.
        "BA" => {
            let (corpo, chave) = (n - 2, if n == 8 { d[0] } else { d[1] });
            let m = if [6, 7, 9].contains(&chave) { 11 } else { 10 };
            let calc = |s: u32| match (m, s % m) {
                (10, 0) | (11, 0 | 1) => 0,
                (_, r) => m - r,
            };
            let pesos2: Vec<u32> = (2..=(corpo as u32 + 1)).rev().collect();
            let v2 = calc(soma(&d[..corpo], &pesos2));
            let mut com2: Vec<u32> = d[..corpo].to_vec();
            com2.push(v2);
            let pesos1: Vec<u32> = (2..=(corpo as u32 + 2)).rev().collect();
            let v1 = calc(soma(&com2, &pesos1));
            dv(d[corpo] == v1 && d[corpo + 1] == v2)
        }
        // GO: 10, 11 ou 20 a 29.
        "GO" => {
            let p = dois(d);
            prefixo(
                p == 10 || p == 11 || (20..=29).contains(&p),
                "10, 11 ou 20 a 29",
            )?;
            let base = d[..8].iter().fold(0u32, |a, x| a * 10 + x);
            let s = soma(&d[..8], &P92);
            dv(match s % 11 {
                1 if base == 11_094_402 => d[8] <= 1,
                1 if (10_103_105..=10_119_997).contains(&base) => d[8] == 1,
                _ => d[8] == m11(s),
            })
        }
        "MA" => {
            prefixo(dois(d) == 12, "12")?;
            dv(d[8] == m11(soma(&d[..8], &P92)))
        }
        "MS" => {
            prefixo(dois(d) == 28 || dois(d) == 50, "28 ou 50")?;
            dv(d[8] == m11(soma(&d[..8], &P92)))
        }
        "PA" => {
            prefixo(
                dois(d) == 15 || (75..=79).contains(&dois(d)),
                "15 ou 75 a 79",
            )?;
            dv(d[8] == m11(soma(&d[..8], &P92)))
        }
        "RR" => {
            prefixo(dois(d) == 24, "24")?;
            dv(d[8] == soma(&d[..8], &[1, 2, 3, 4, 5, 6, 7, 8]) % 9)
        }
        "CE" | "ES" | "PB" | "PI" | "SC" | "SE" => dv(d[8] == m11(soma(&d[..8], &P92))),
        // MG: 1o verificador com um 0 depois do municipio, pesos 1 e 2 alternados somando os algarismos dos
        // produtos, ate a dezena seguinte; 2o com pesos 3 2 11..2.
        "MG" => {
            let mut w: Vec<u32> = d[..3].to_vec();
            w.push(0);
            w.extend_from_slice(&d[3..11]);
            let s: u32 = w
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    let p = x * if i % 2 == 0 { 1 } else { 2 };
                    p / 10 + p % 10
                })
                .sum();
            let d1 = (10 - s % 10) % 10;
            let d2 = m11(soma(&d[..12], &[3, 2, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2]));
            dv(d[11] == d1 && d[12] == d2)
        }
        "MT" => dv(d[10] == m11(soma(&d[..10], &[3, 2, 9, 8, 7, 6, 5, 4, 3, 2]))),
        "PR" => {
            let d1 = m11(soma(&d[..8], &[3, 2, 7, 6, 5, 4, 3, 2]));
            let d2 = m11(soma(&d[..9], &[4, 3, 2, 7, 6, 5, 4, 3, 2]));
            dv(d[8] == d1 && d[9] == d2)
        }
        // PE: 9 digitos (eFisco) ou 14 (CACEPE antigo: diferenca acima de 9 perde 10).
        "PE" if n == 9 => {
            let d1 = m11(soma(&d[..7], &[8, 7, 6, 5, 4, 3, 2]));
            let d2 = m11(soma(&d[..8], &P92));
            dv(d[7] == d1 && d[8] == d2)
        }
        "PE" => {
            let v = 11 - soma(&d[..13], &[5, 4, 3, 2, 1, 9, 8, 7, 6, 5, 4, 3, 2]) % 11;
            dv(d[13] == if v > 9 { v - 10 } else { v })
        }
        "RJ" => dv(d[7] == m11(soma(&d[..7], &[2, 7, 6, 5, 4, 3, 2]))),
        // RN: 20; digito = (soma x 10) mod 11, 10 = 0.
        "RN" => {
            prefixo(dois(d) == 20, "20")?;
            let pesos: Vec<u32> = (2..=n as u32).rev().collect();
            dv(d[n - 1] == (soma(&d[..n - 1], &pesos) * 10 % 11) % 10)
        }
        "RS" => dv(d[9] == m11(soma(&d[..9], &[2, 9, 8, 7, 6, 5, 4, 3, 2]))),
        // RO (desde 01/08/2000): 13 + 1; diferenca 10 ou 11 perde 10.
        "RO" => {
            let v = 11 - soma(&d[..13], &[6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]) % 11;
            dv(d[13] == if v > 9 { v - 10 } else { v })
        }
        // SP: 9o e 12o digitos; o digito e' o algarismo da direita do resto.
        "SP" => {
            let d1 = soma(&d[..8], &[1, 3, 4, 5, 6, 7, 8, 10]) % 11 % 10;
            let d2 = soma(&d[..11], &[3, 2, 10, 9, 8, 7, 6, 5, 4, 3, 2]) % 11 % 10;
            dv(d[8] == d1 && d[11] == d2)
        }
        // TO: os digitos 3 e 4 (01, 02, 03 ou 99) ficam fora da conta.
        "TO" if n == 9 => dv(d[8] == m11(soma(&d[..8], &P92))),
        "TO" => {
            prefixo(
                [1, 2, 3, 99].contains(&(d[2] * 10 + d[3])),
                "dois digitos + 01, 02, 03 ou 99",
            )?;
            let base = [d[0], d[1], d[4], d[5], d[6], d[7], d[8], d[9]];
            dv(d[10] == m11(soma(&base, &P92)))
        }
        _ => Err(ErroIe::Uf(uf.to_string())),
    }
}

/// SP, produtor rural: `P` + 12 digitos; o 9o (10o caractere contando o `P`) confere os 8 primeiros.
fn produtor_sp(resto: &str) -> Result<(), ErroIe> {
    if !resto.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ErroIe::Caracteres);
    }
    if resto.len() != 12 {
        return Err(ErroIe::Tamanho {
            esperado: &[12],
            informado: resto.len(),
        });
    }
    let d: Vec<u32> = resto.bytes().map(|b| u32::from(b - b'0')).collect();
    dv(d[8] == soma(&d[..8], &[1, 3, 4, 5, 6, 7, 8, 10]) % 11 % 10)
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Os exemplos das paginas do SINTEGRA, um por UF (o formato de cada pagina).
    const EXEMPLOS: &[(&str, &str)] = &[
        ("AC", "01.004.823/001-12"),
        ("AL", "240000048"),
        ("AP", "030123459"),
        ("BA", "123456-63"),
        ("BA", "612345-57"),
        ("BA", "1000003-06"),
        ("CE", "06000001-5"),
        ("DF", "07300001001-09"),
        ("ES", "999999990"),
        ("GO", "10.987.654-7"),
        ("MA", "120000385"),
        ("MT", "0013000001-9"),
        ("MG", "062.307.904/0081"),
        ("PA", "15999999-5"),
        ("PA", "75000002-3"),
        ("PB", "06000001-5"),
        ("PR", "123.45678-50"),
        ("PE", "0321418-40"),
        ("PE", "18.1.001.0000004-9"),
        ("PI", "012345679"),
        ("RJ", "99.999.99-3"),
        ("RN", "20.040.040-1"),
        ("RN", "20.0.040.040-0"),
        ("RS", "224/3658792"),
        ("RO", "0000000062521-3"),
        ("RR", "24006628-1"),
        ("RR", "24001755-6"),
        ("RR", "24003429-0"),
        ("RR", "24001360-3"),
        ("RR", "24008266-8"),
        ("RR", "24006153-6"),
        ("RR", "24007356-2"),
        ("RR", "24005467-4"),
        ("RR", "24004145-5"),
        ("RR", "24001340-7"),
        ("SC", "251.040.852"),
        ("SP", "110.042.490.114"),
        ("SP", "P-01100424.3/002"),
        ("SE", "27123456-3"),
        ("TO", "29 01 022783 6"),
    ];

    #[test]
    fn exemplos_dos_roteiros_valem() {
        for (uf, ie) in EXEMPLOS {
            assert_eq!(validar(ie, uf), Ok(()), "{uf} {ie}");
        }
    }

    /// Troca so' um digito verificador: toda UF tem de recusar.
    #[test]
    fn digito_trocado_recusa() {
        for (uf, ie) in EXEMPLOS {
            let Some(pos) = ie.rfind(|c: char| c.is_ascii_digit()) else {
                panic!("{uf} {ie} sem digito");
            };
            let c = ie.as_bytes()[pos] - b'0';
            if ie.starts_with('P') {
                continue; // o fim "/002" do produtor de SP nao e' verificador
            }
            let mut t = ie.to_string();
            t.replace_range(pos..=pos, &((c + 1) % 10).to_string());
            assert!(validar(&t, uf).is_err(), "{uf} {t} deveria recusar");
        }
    }

    #[test]
    fn exemplo_do_roteiro_de_am() {
        // A pagina do AM so' traz a formula; 04.123.456-? pela formula: soma 0+32+7+12+15+16+15+12 = 109, resto 10,
        // digito 1.
        assert_eq!(validar("04.123.456-1", "AM"), Ok(()));
        assert_eq!(validar("04.123.456-0", "AM"), Err(ErroIe::Digito));
    }

    #[test]
    fn zeros_nao_significativos() {
        // MOC (*2): RO antigo 62521-3 com e sem os zeros; MT de 9 digitos sem os dois zeros.
        assert_eq!(validar("625213", "RO"), Ok(()));
        assert_eq!(validar("00000000000625213", "RO"), Ok(()));
        assert_eq!(validar("130000019", "MT"), Ok(()));
        assert_eq!(validar("6000001-5", "CE"), Ok(()));
    }

    #[test]
    fn isento_e_caracteres() {
        assert_eq!(validar(" isento ", "SP"), Ok(()));
        assert_eq!(validar("ABC", "SP"), Err(ErroIe::Caracteres));
        assert_eq!(validar("000", "SP"), Err(ErroIe::Vazia));
        assert_eq!(validar("", "SP"), Err(ErroIe::Vazia));
        assert_eq!(validar("123", "XX"), Err(ErroIe::Uf("XX".into())));
        assert_eq!(validar("P123", "MG"), Err(ErroIe::Caracteres));
    }

    #[test]
    fn tamanho_e_prefixo() {
        assert_eq!(
            validar("1234567890123", "SC"),
            Err(ErroIe::Tamanho {
                esperado: &[9],
                informado: 13
            })
        );
        // o caso que a SEFAZ recusa (544): a IE de 9 digitos em SP
        assert!(matches!(validar("123456789", "SP"), Err(ErroIe::Digito)));
        assert_eq!(
            validar("130000019", "GO"),
            Err(ErroIe::Prefixo("10, 11 ou 20 a 29"))
        );
        assert!(validar("29 04 022783 6", "TO").is_err());
        assert!(validar("P-01100424.3/00", "SP").is_err());
    }

    #[test]
    fn regras_de_resto() {
        // AP: faixa de p = 9 e d = 1; e diferenca 11 vira d.
        // 03017001?: soma 9 + 0+24+0+6+35+0+0+2 = 76, resto 10, 11 - 10 = 1.
        assert_eq!(validar("030170011", "AP"), Ok(()));
        // RO: diferenca 10 vira 0 (nao 1): 0000000000006? -> soma 12, resto 1, 11 - 1 = 10 -> 0.
        assert_eq!(validar("00000000000060", "RO"), Ok(()));
        // PE antigo: diferenca 11 vira 1.
        assert_eq!(validar("00000000000000", "PE"), Err(ErroIe::Vazia));
    }

    #[test]
    fn goias_faixa_do_resto_um() {
        // 10103105: soma 9+0+7+0+15+4+0+10 = 45, resto 1 -> na faixa, digito 1 (fora dela seria 0).
        assert_eq!(validar("101031051", "GO"), Ok(()));
        assert_eq!(validar("101031050", "GO"), Err(ErroIe::Digito));
        // 11094402: resto 1 e aceita 0 ou 1.
        assert_eq!(validar("110944020", "GO"), Ok(()));
        assert_eq!(validar("110944021", "GO"), Ok(()));
        // 10000003 (fora da faixa): soma 9 + 6 = 15, resto 4 -> 7; resto 1 fora da faixa = 0: 20000001 -> 18+2 = 20,
        // resto 9 -> 2.
        assert_eq!(validar("200000012", "GO"), Ok(()));
    }

    #[test]
    fn tocantins_de_nove_digitos() {
        // 29022783 (o exemplo do roteiro sem os digitos 3 e 4): mesma conta, digito 6.
        assert_eq!(validar("29.022783-6", "TO"), Ok(()));
        assert_eq!(validar("29.022783-5", "TO"), Err(ErroIe::Digito));
    }
}
