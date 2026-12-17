// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pecas comuns: erro com o campo, formatos do leiaute (padroes do `tiposSimples_v1.01.xsd` do pacote de esquemas 20260727),
//! texto no conjunto que o XSD aceita e o escritor de XML ja na forma canonica. O contrato e'
//! `tests/casos/nfse_nacional.json`.

use std::fmt;

use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize};

pub const NS: &str = "http://www.sped.fazenda.gov.br/nfse";
/// `versao` do leiaute de producao (NT 004, `tiposSimples_v1.01.xsd`): o que os endpoints de producao em uso recebem.
pub const VERSAO: &str = "1.01";
/// `versao` do leiaute nt009 (Releases 1 a 3 da NT 009, `tiposSimples_v1.02.xsd:10` do pacote da Producao Restrita de
/// 08/12/2026, `TVerNFSe` = `1\.02`): a Producao Restrita so' recebe esta desde 08/12/2026.
pub const VERSAO_NT009: &str = "1.02";

/// Dado que o leiaute recusa. `campo` = caminho no XML; `mensagem` = frase de tela (nunca dado tecnico).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroNfse {
    pub campo: String,
    pub mensagem: String,
}

impl ErroNfse {
    pub fn novo(campo: impl Into<String>, mensagem: impl Into<String>) -> Self {
        ErroNfse {
            campo: campo.into(),
            mensagem: mensagem.into(),
        }
    }
}

impl fmt::Display for ErroNfse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.campo.is_empty() {
            write!(f, "{}", self.mensagem)
        } else {
            write!(f, "{}: {}", self.campo, self.mensagem)
        }
    }
}

impl std::error::Error for ErroNfse {}

pub type R<T> = Result<T, ErroNfse>;

/// Regra do Anexo I conferida sem rede: recusa com o codigo.
pub fn regra(cond: bool, codigo: &str, campo: &str, msg: &str) -> R<()> {
    if cond {
        Err(ErroNfse::novo(
            campo,
            format!("{msg} (regra {codigo} do SEFIN)"),
        ))
    } else {
        Ok(())
    }
}

/// Valor que no JSON vem como numero ou texto (dinheiro, percentual, serie, numero, codigo). Guarda o texto.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Valor(pub String);

impl Valor {
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub fn vazio(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl fmt::Display for Valor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

macro_rules! valor_de {
    ($($t:ty),*) => {$(impl From<$t> for Valor { fn from(v: $t) -> Self { Valor(v.to_string()) } })*};
}
valor_de!(i32, i64, u8, u16, u32, u64, usize, f64, &str, String);

impl<'de> Deserialize<'de> for Valor {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = Valor;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("numero ou texto")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Valor, E> {
                Ok(Valor(v.to_string()))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Valor, E> {
                Ok(Valor(v.to_string()))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Valor, E> {
                Ok(Valor(v.to_string()))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Valor, E> {
                crate::reforma::texto_de_f64(v)
                    .map(Valor)
                    .map_err(E::custom)
            }
        }
        d.deserialize_any(V)
    }
}

// -- padroes do XSD (sem crate de regex: verificadores pequenos) -------------------------------------------------
fn todos(s: &str, f: impl Fn(char) -> bool) -> bool {
    s.chars().all(f)
}
fn dig(c: char) -> bool {
    c.is_ascii_digit()
}
fn alnum_up(c: char) -> bool {
    c.is_ascii_digit() || c.is_ascii_uppercase()
}

/// Os tipos simples usados aqui. Devolve true se `v` casa o padrao inteiro.
pub fn casa(tipo: &str, v: &str) -> bool {
    let n = v.chars().count();
    match tipo {
        "TSCNPJ" => n == 14 && todos(v, alnum_up),
        "TSCPF" => n == 11 && todos(v, dig),
        "TSCodMunIBGE" => n == 7 && todos(v, dig),
        "TSCEP" => n == 8 && todos(v, dig),
        "TSSerieDPS" => todos(v, dig) && ((1..=4).contains(&n) || (n == 5 && !v.starts_with('9'))),
        "TSNumDPS" => (1..=15).contains(&n) && todos(v, dig) && !v.starts_with('0'),
        "TSCodTribNac" | "TSCodIndOp" | "TSCClassTrib" => n == 6 && todos(v, dig),
        "TSCodTribMun" | "TSCodMoeda" | "TSCST" => n == 3 && todos(v, dig),
        "TSCodNBS" => n == 9 && todos(v, dig),
        "TSCodPaisISO" => n == 2 && todos(v, |c| c.is_ascii_uppercase()),
        "TSTelefone" => (6..=20).contains(&n) && todos(v, dig),
        "TSChaveNFSe" => n == 50 && chave_nfse(v),
        "TSChaveNFe" => n == 44 && chave_xsd(v, 24),
        "TSCAEPF" | "TSNumBM" => n == 14 && todos(v, dig),
        "TSNumProcesso" => n == 30 && todos(v, dig),
        "TSCIntContrib" => (1..=20).contains(&n) && todos(v, |c| c.is_ascii_alphanumeric()),
        "TSCCredPres" => n == 2 && todos(v, dig),
        // so' no XSD da Producao Restrita 20/10/2026 (leiaute nt009, bensMoveis)
        "TSNCM" => n == 8 && todos(v, dig),
        "TSNum3Dig" => (1..=3).contains(&n) && todos(v, dig),
        // so' no XSD da Producao Restrita 24/11/2026 (leiaute nt009, comExt do Release 2)
        "TSNumFatura" | "TSNumContCambio" => (1..=20).contains(&n) && todos(v, dig),
        _ => false,
    }
}

fn chave_xsd(v: &str, cauda: usize) -> bool {
    let c: Vec<char> = v.chars().collect();
    c.len() == 20 + cauda
        && c[..6].iter().all(|&x| dig(x))
        && c[6..20].iter().all(|&x| alnum_up(x))
        && c[20..].iter().all(|&x| dig(x))
}

/// TSChaveNFSe do leiaute 1.02 (`tiposSimples_v1.02.xsd:210`): `[0-9]{9}[0-9A-Z]{14}[0-9]{22}[0-9A-Z]{4}[0-9]` =
/// municipio (7) + ambiente gerador (1) + tipo de inscricao (1) + inscricao (14) + numero (13) + AAMM (4) + serie da
/// DPS (5) + codigo alfanumerico (4) + DV (1). Aceita tambem a chave antiga (codigo numerico de 9), que e' o caso so'
/// de digitos do mesmo padrao.
fn chave_nfse(v: &str) -> bool {
    let c: Vec<char> = v.chars().collect();
    c.len() == 50
        && c[..9].iter().all(|&x| dig(x))
        && c[9..23].iter().all(|&x| alnum_up(x))
        && c[23..45].iter().all(|&x| dig(x))
        && c[45..49].iter().all(|&x| alnum_up(x))
        && dig(c[49])
}

/// TSIdDPS (`tiposSimples:54`): DPS[0-9]{7}(1[0-9]{14}|2[0-9A-Z]{14})[0-9]{20}.
pub fn casa_id_dps(v: &str) -> bool {
    let c: Vec<char> = v.chars().collect();
    c.len() == 45
        && v.starts_with("DPS")
        && c[3..10].iter().all(|&x| dig(x))
        && casa_insc(&c[10..25])
        && c[25..].iter().all(|&x| dig(x))
}

fn casa_insc(c: &[char]) -> bool {
    match c[0] {
        '1' => c[1..].iter().all(|&x| dig(x)),
        '2' => c[1..].iter().all(|&x| alnum_up(x)),
        _ => false,
    }
}

/// Chave que o pedRegEvento aceita: TSChaveNFSe x TSIdPedRegEvt. Leiaute 1.01 (producao):
/// `[0-9]{7}[0-9](1[0-9]{14}|2[0-9A-Z]{14})[0-9]{27}`; leiaute 1.02 (`tiposSimples_v1.02.xsd:1567`): os 4 antes do DV
/// podem ser letra (codigo alfanumerico da chave nova). `alfanumerico` = leiaute 1.02.
pub fn casa_chave_evento(v: &str, alfanumerico: bool) -> bool {
    let c: Vec<char> = v.chars().collect();
    let codigo = |x: &char| if alfanumerico { alnum_up(*x) } else { dig(*x) };
    c.len() == 50
        && c[..8].iter().all(|&x| dig(x))
        && casa_insc(&c[8..23])
        && c[23..45].iter().all(|&x| dig(x))
        && c[45..49].iter().all(codigo)
        && dig(c[49])
}

pub fn confere(tipo: &str, valor: &str, campo: &str, explicacao: &str) -> R<String> {
    if casa(tipo, valor) {
        Ok(valor.to_string())
    } else {
        Err(ErroNfse::novo(
            campo,
            format!("valor {valor:?} fora do formato {tipo}. {explicacao}")
                .trim()
                .to_string(),
        ))
    }
}

pub fn so_alnum(v: &str) -> String {
    v.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

pub fn so_digitos(v: &str) -> String {
    v.chars().filter(char::is_ascii_digit).collect()
}

// -- texto --------------------------------------------------------------------------------------------------------
fn tipografia(c: char) -> Option<&'static str> {
    Some(match c as u32 {
        0x2010..=0x2015 | 0x2022 => "-",
        0x2018..=0x201a => "'",
        0x201c..=0x201e => "\"",
        0x2026 => "...",
        0x20ac => "EUR",
        0x2122 => "TM",
        0x2264 => "<=",
        0x2265 => ">=",
        _ => return None,
    })
}

/// TSString (`tiposSimples_v1.01.xsd:19`) so' aceita `[ -ÿ]`: tipografia comum vira ASCII, o resto se decompoe
/// (NFKD) e o que nao cabe sai. Contrato: secao `latin1` do golden.
pub fn latin1(s: &str) -> String {
    use unicode_normalization::char::canonical_combining_class;
    use unicode_normalization::UnicodeNormalization;
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if (c as u32) <= 0xFF {
            out.push(c);
        } else if let Some(t) = tipografia(c) {
            out.push_str(t);
        } else {
            let mut buf = [0u8; 4];
            for x in c.encode_utf8(&mut buf).nfkd() {
                if (x as u32) <= 0xFF && canonical_combining_class(x) == 0 {
                    out.push(x);
                }
            }
        }
    }
    out
}

/// Espaco no sentido do Unicode `White_Space` (o que o contrato espera).
fn espaco(c: char) -> bool {
    c.is_whitespace() || matches!(c as u32, 0x1c..=0x1f)
}

fn colapsa(s: &str) -> String {
    s.split(espaco)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Opcoes do `texto`.
#[derive(Debug, Clone, Copy)]
pub struct Txt {
    pub minimo: usize,
    pub maximo: usize,
    pub quebra: bool,
    pub obrigatorio: bool,
    pub so_latin1: bool,
}

impl Txt {
    pub const fn max(maximo: usize) -> Self {
        Txt {
            minimo: 1,
            maximo,
            quebra: false,
            obrigatorio: true,
            so_latin1: true,
        }
    }
    pub const fn opc(maximo: usize) -> Self {
        Txt {
            minimo: 1,
            maximo,
            quebra: false,
            obrigatorio: false,
            so_latin1: true,
        }
    }
}

/// Texto do leiaute: sem controle, sem espaco nas pontas, CRLF -> LF (so' onde o tipo aceita quebra), recusado acima do
/// maximo, Latin-1 onde o tipo e' TSString. Vazio e opcional = "".
pub fn texto(v: &str, campo: &str, o: Txt) -> R<String> {
    let mut s = v.replace("\r\n", "\n").replace('\r', "\n");
    s = s
        .chars()
        .map(|c| {
            if matches!(c as u32, 0..=8 | 0x0b | 0x0c | 0x0e..=0x1f | 0x7f) {
                ' '
            } else {
                c
            }
        })
        .collect();
    if o.so_latin1 {
        s = latin1(&s);
    }
    let s = if o.quebra {
        s.split('\n')
            .map(colapsa)
            .collect::<Vec<_>>()
            .join("\n")
            .trim_matches(espaco)
            .to_string()
    } else {
        colapsa(&s)
    };
    if s.is_empty() {
        return if o.obrigatorio {
            Err(ErroNfse::novo(campo, "obrigatorio"))
        } else {
            Ok(String::new())
        };
    }
    let n = s.chars().count();
    if n < o.minimo {
        return Err(ErroNfse::novo(
            campo,
            format!("precisa de pelo menos {} caracteres (tem {n})", o.minimo),
        ));
    }
    // acima do maximo e' recusado, nunca cortado: o texto vai assinado num documento fiscal e o corte calado mudava o
    // que a pessoa escreveu (a descricao do servico com 2.001 caracteres saia com 2.000)
    if n > o.maximo {
        return Err(ErroNfse::novo(
            campo,
            format!(
                "passa de {} caracteres (tem {n}); encurte o texto",
                o.maximo
            ),
        ));
    }
    Ok(s)
}

// -- numeros e datas ----------------------------------------------------------------------------------------------
/// TSDec15V2 e afins: ate' 2 casas decimais (a 3a em diante so' zero), sem ponto flutuante. `inteiros` = digitos antes do
/// ponto.
pub fn dinheiro(v: &str, campo: &str, inteiros: usize, permite_zero: bool) -> R<String> {
    let invalido = || ErroNfse::novo(campo, format!("valor invalido ({v:?})"));
    let t = v.trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let (int, frac) = match t.split_once('.') {
        Some((a, b)) => (a, b),
        None => (t, ""),
    };
    if (int.is_empty() && frac.is_empty()) || !todos(int, dig) || !todos(frac, dig) {
        return Err(invalido());
    }
    let mut cent: u128 = 0;
    for c in int
        .chars()
        .chain(frac.chars().chain(std::iter::repeat('0')).take(2))
    {
        cent = cent
            .checked_mul(10)
            .and_then(|x| x.checked_add(c as u128 - '0' as u128))
            .ok_or_else(invalido)?;
    }
    // a 3a casa em diante so' pode ser zero: o valor com mais de 2 casas era arredondado calado (1.005 virava 1.01),
    // e a nota saia com um valor que ninguem digitou
    if frac.chars().skip(2).any(|c| c != '0') {
        return Err(ErroNfse::novo(
            campo,
            format!("valor com mais de 2 casas decimais ({v:?}): informe ate' os centavos"),
        ));
    }
    if neg && cent > 0 {
        return Err(ErroNfse::novo(campo, "valor negativo"));
    }
    if cent == 0 && !permite_zero {
        return Err(ErroNfse::novo(campo, "precisa ser maior que zero"));
    }
    let s = format!("{}.{:02}", cent / 100, cent % 100);
    if (cent / 100).to_string().len() > inteiros && cent / 100 > 0 {
        return Err(ErroNfse::novo(
            campo,
            format!("passa de {inteiros} digitos inteiros"),
        ));
    }
    Ok(s)
}

/// TSDec15V2Neg (XSD da Producao Restrita 24/11/2026): como o `dinheiro`, mas aceita o sinal de menos. Zero sai sem
/// sinal. Devolve o texto e os centavos com sinal.
pub fn dinheiro_com_sinal(v: &str, campo: &str, inteiros: usize) -> R<(String, i128)> {
    let t = v.trim();
    let (neg, resto) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t),
    };
    let s = dinheiro(resto, campo, inteiros, true)?;
    let c = centavos(&s)? as i128;
    if neg && c > 0 {
        Ok((format!("-{s}"), -c))
    } else {
        Ok((s, c))
    }
}

/// Valor decimal em centavos (para comparar). Erro com campo vazio.
pub fn centavos(v: &str) -> R<u128> {
    let s = dinheiro(v, "", 30, true)?;
    let (a, b) = s.split_once('.').unwrap_or((&s, "0"));
    Ok(a.parse::<u128>().unwrap_or(0) * 100 + b.parse::<u128>().unwrap_or(0))
}

/// `hh:mm`, `hh:mm:ss` ou `hh:mm:ss.fff`, com fuso opcional (`Z`, `-03:00`, `+0300`).
fn hora_com_fuso(t: &str) -> bool {
    let hora = if let Some(h) = t.strip_suffix('Z') {
        h
    } else {
        match t.rfind(['+', '-']) {
            Some(i) => {
                // `hh:mm` ou `hhmm`, ate' 14 horas
                let fuso = &t[i + 1..];
                let digitos: String = fuso.chars().filter(|c| *c != ':').collect();
                let forma = fuso.len() == 4 || (fuso.len() == 5 && fuso.as_bytes()[2] == b':');
                let ok = forma
                    && digitos.len() == 4
                    && digitos.bytes().all(|b| b.is_ascii_digit())
                    && digitos[..2] <= *"14"
                    && digitos[2..] < *"60";
                if !ok {
                    return false;
                }
                &t[..i]
            }
            None => t,
        }
    };
    ["%H:%M:%S%.f", "%H:%M:%S", "%H:%M"]
        .iter()
        .any(|f| chrono::NaiveTime::parse_from_str(hora, f).is_ok())
}

/// TSData AAAA-MM-DD (aceita AAAA-MM -> dia 1, e data com hora, `AAAA-MM-DDThh...` ou com espaco, cortada em 10). Ano
/// 2000-2099. Outro texto depois do dia e' recusado (antes `2026-12-15lixo` passava).
pub fn data(v: &str, campo: &str) -> R<String> {
    let s = v.trim();
    // depois do dia, so' a hora (e o fuso): `2026-12-15 lixo` e `2026-12-15Tlixo` passavam cortados em 10
    if s.len() > 10
        && (!matches!(s.as_bytes().get(10), Some(b'T' | b' '))
            // fora da fronteira de caractere (acento no byte 11) tambem nao e' hora
            || s.get(11..).is_none_or(|t| !hora_com_fuso(t)))
    {
        return Err(ErroNfse::novo(
            campo,
            format!("data invalida ({v:?}); use AAAA-MM-DD"),
        ));
    }
    let base = if s.len() >= 10 {
        s.get(..10).unwrap_or(s).to_string()
    } else if s.len() == 7 {
        format!("{s}-01")
    } else {
        s.to_string()
    };
    let d = NaiveDate::parse_from_str(&base, "%Y-%m-%d")
        .map_err(|_| ErroNfse::novo(campo, format!("data invalida ({v:?}); use AAAA-MM-DD")))?;
    if !(2000..=2099).contains(&chrono::Datelike::year(&d)) {
        return Err(ErroNfse::novo(campo, "ano fora de 2000-2099 (TSData)"));
    }
    Ok(d.format("%Y-%m-%d").to_string())
}

/// Brasilia (-03:00).
pub fn brasilia() -> FixedOffset {
    FixedOffset::west_opt(3 * 3600).expect("fuso fixo")
}

/// Fuso da UF pelo codigo IBGE dela (os 2 primeiros digitos do codigo do municipio): Brasilia, ou 1 a 2 horas a menos
/// no Norte e no Centro-Oeste (AC -05:00; AM, RR, RO, MT e MS -04:00); sem horario de verao. Codigo desconhecido =
/// Brasilia. E' o fuso por UF, o mesmo que a NF-e usa no `dhEmi`: o oeste do AM (-05:00) e Fernando de Noronha (-02:00)
/// so' o [`fuso_do_municipio`] distingue.
#[must_use]
pub fn fuso_da_uf(codigo_ibge: u32) -> FixedOffset {
    let h = match codigo_ibge {
        12 => 5,
        11 | 13 | 14 | 50 | 51 => 4,
        _ => 3,
    };
    FixedOffset::west_opt(h * 3600).expect("fuso fixo")
}

/// Os 27 codigos de UF do IBGE (os 2 primeiros digitos do codigo do municipio): 11-17 Norte, 21-29 Nordeste, 31-33 e 35
/// Sudeste, 41-43 Sul, 50-53 Centro-Oeste.
const UFS_IBGE: [u32; 27] = [
    11, 12, 13, 14, 15, 16, 17, 21, 22, 23, 24, 25, 26, 27, 28, 29, 31, 32, 33, 35, 41, 42, 43, 50,
    51, 52, 53,
];

/// true se os 2 primeiros digitos de `cmun` sao uma UF do IBGE. O `TSCodMunIBGE` do XSD so' pede 7 digitos; sem esta
/// conferencia um codigo como 9900000 passava, o fuso caia em Brasilia e a Sefin recusava a DPS pelo municipio.
#[must_use]
pub fn uf_do_municipio_existe(cmun: &str) -> bool {
    cmun.trim()
        .get(..2)
        .and_then(|uf| uf.parse::<u32>().ok())
        .is_some_and(|uf| UFS_IBGE.contains(&uf))
}

/// [`fuso_da_uf`] pela sigla (`AC`, `SP`...); sigla desconhecida = Brasilia.
#[must_use]
pub fn fuso_da_sigla(uf: &str) -> FixedOffset {
    let codigo = match uf.trim().to_ascii_uppercase().as_str() {
        "RO" => 11,
        "AC" => 12,
        "AM" => 13,
        "RR" => 14,
        "MS" => 50,
        "MT" => 51,
        _ => 0,
    };
    fuso_da_uf(codigo)
}

/// Municipios com a hora legal diferente da UF deles: o oeste do Amazonas em -05:00, com o Acre, e Fernando de Noronha
/// em -02:00. A Lei 12.876/2013 (que altera o Decreto 2.784/1913) traca a linha Tabatinga-Porto Acre e nao lista
/// municipios; a lista e' a que o TRE-AM publicou para a eleicao de 04/10/2026 (11 municipios no horario do Acre, alguns
/// a leste da linha), a mesma da base de fusos da IANA (`southamerica`, zona America/Eirunepe; Boca do Acre fica com
/// Manaus). Codigos do IBGE conferidos em `dados/municipios.csv`.
const FUSO_DO_MUNICIPIO: [(&str, i32); 12] = [
    ("1300060", 5), // Amatura
    ("1300201", 5), // Atalaia do Norte
    ("1300607", 5), // Benjamin Constant
    ("1301407", 5), // Eirunepe
    ("1301506", 5), // Envira
    ("1301654", 5), // Guajara
    ("1301803", 5), // Ipixuna
    ("1301951", 5), // Itamarati
    ("1302306", 5), // Jutai
    ("1303908", 5), // Sao Paulo de Olivenca
    ("1304062", 5), // Tabatinga
    ("2605459", 2), // Fernando de Noronha (PE)
];

/// Fuso do municipio (codigo IBGE de 7 digitos): a excecao do proprio municipio (oeste do AM, Fernando de Noronha) ou
/// o da UF dele ([`fuso_da_uf`]); codigo invalido = Brasilia.
#[must_use]
pub fn fuso_do_municipio(cmun: &str) -> FixedOffset {
    let cmun = cmun.trim();
    if let Some((_, h)) = FUSO_DO_MUNICIPIO.iter().find(|(c, _)| *c == cmun) {
        return FixedOffset::west_opt(h * 3600).expect("fuso fixo");
    }
    cmun.get(..2)
        .and_then(|uf| uf.parse::<u32>().ok())
        .map_or_else(brasilia, fuso_da_uf)
}

/// TSDateTimeUTC (`:146`): AAAA-MM-DDThh:mm:ss+hh:00 -- offset obrigatorio, hora cheia de -11 a +12, SEM fracao.
/// `v` em ISO 8601; sem fuso = Brasilia; `None` = agora em Brasilia.
pub fn data_hora(v: Option<&str>, campo: &str) -> R<String> {
    let dt: DateTime<FixedOffset> = match v.map(str::trim).filter(|s| !s.is_empty()) {
        None => Utc::now().with_timezone(&brasilia()),
        Some(s) => match DateTime::parse_from_rfc3339(s) {
            Ok(d) => d,
            Err(_) => {
                let n = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
                    .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f"))
                    .map_err(|_| ErroNfse::novo(campo, format!("data e hora invalidas ({s:?})")))?;
                brasilia()
                    .from_local_datetime(&n)
                    .single()
                    .ok_or_else(|| ErroNfse::novo(campo, "hora inexistente"))?
            }
        },
    };
    de_datahora(&dt, campo)
}

/// `dhEmi` para a emissao de agora: o relogio local menos `folga_s` segundos, em Brasilia, no formato do leiaute.
///
/// A Sefin recusa a DPS cuja data de emissao seja POSTERIOR ao processamento (Anexo I v1.01, E0008); um relogio
/// local adiantado de poucos segundos basta para isso. A biblioteca recebe o `dhEmi` explicito (`Dps.emissao`); quem
/// emite "agora" (CLI, HTTP) usa esta funcao com a folga configurada (padrao 60 s). Para o dia sair no fuso do
/// emitente, use [`agora_com_folga_no_municipio`].
pub fn agora_com_folga(folga_s: u32) -> String {
    folga_de(Utc::now(), folga_s, brasilia())
}

/// [`agora_com_folga`] no fuso do municipio emissor `cmun` ([`fuso_do_municipio`]). O instante e' o mesmo; muda o
/// dia do `dhEmi` e da competencia padrao perto da meia-noite: em Rio Branco, 23h30 de 31/12 e' 01h30 de 1o/01 em
/// Brasilia, e a competencia sairia no ano seguinte.
pub fn agora_com_folga_no_municipio(folga_s: u32, cmun: &str) -> String {
    folga_de(Utc::now(), folga_s, fuso_do_municipio(cmun))
}

/// `agora` menos `folga_s` segundos, no `fuso`, no formato do `dhEmi`/`dhEvento`. So' recebe os fusos de
/// [`fuso_da_uf`] e de [`fuso_do_municipio`] (hora cheia, -05:00 a -02:00), que `de_datahora` sempre aceita: por isso
/// nao e' publica.
pub(crate) fn folga_de(agora: DateTime<Utc>, folga_s: u32, fuso: FixedOffset) -> String {
    let dt = (agora - chrono::Duration::seconds(i64::from(folga_s))).with_timezone(&fuso);
    de_datahora(&dt, "infDPS/dhEmi").unwrap_or_default()
}

pub fn de_datahora(dt: &DateTime<FixedOffset>, campo: &str) -> R<String> {
    let seg = dt.offset().local_minus_utc();
    if seg % 3600 != 0 || !(-11 * 3600..=12 * 3600).contains(&seg) {
        return Err(ErroNfse::novo(
            campo,
            "fuso fora do leiaute (hora cheia entre -11:00 e +12:00)",
        ));
    }
    let sinal = if seg < 0 { '-' } else { '+' };
    Ok(format!(
        "{}{}{:02}:00",
        dt.format("%Y-%m-%dT%H:%M:%S"),
        sinal,
        seg.abs() / 3600
    ))
}

/// ("CNPJ"|"CPF", valor). CNPJ alfanumerico preservado; CPF so' digitos.
pub fn documento(v: &str) -> R<(&'static str, String)> {
    let d = so_alnum(v);
    if d.len() == 11 && todos(&d, dig) {
        return Ok(("CPF", d));
    }
    if d.len() == 14 && todos(&d[..12], alnum_up) && todos(&d[12..], dig) {
        return Ok(("CNPJ", d));
    }
    Err(ErroNfse::novo(
        "",
        format!("documento {v:?} nao e' CPF (11 digitos) nem CNPJ (14, os 2 ultimos digitos)"),
    ))
}

// -- XML ----------------------------------------------------------------------------------------------------------
/// Escape de TEXTO na forma que a C14N produz (so' & < >).
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn esc_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
        .replace('\t', "&#x9;")
        .replace('\n', "&#xA;")
}

/// Elemento minimo: sem prefixo, sem tag vazia, sem espaco entre elementos (a forma canonica).
#[derive(Debug, Clone, Default)]
pub struct No {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub filhos: Vec<No>,
    pub texto: Option<String>,
}

impl No {
    pub fn new(tag: &str) -> Self {
        No {
            tag: tag.into(),
            ..Default::default()
        }
    }
    pub fn attr(mut self, k: &str, v: &str) -> Self {
        self.attrs.push((k.into(), v.into()));
        self
    }
    /// Filho com texto.
    pub fn add(&mut self, tag: &str, texto: impl Into<String>) {
        self.filhos.push(No {
            tag: tag.into(),
            texto: Some(texto.into()),
            ..Default::default()
        });
    }
    /// Filho so' se houver texto.
    pub fn opc(&mut self, tag: &str, texto: &str) {
        if !texto.is_empty() {
            self.add(tag, texto);
        }
    }
    /// Filho grupo (devolve para preencher).
    pub fn grupo(&mut self, tag: &str) -> &mut No {
        self.filhos.push(No::new(tag));
        self.filhos.last_mut().expect("acabou de entrar")
    }
    pub fn anexar(&mut self, no: No) {
        self.filhos.push(no);
    }
    pub fn xml(&self, raiz_ns: Option<&str>) -> String {
        let mut s = String::new();
        self.escrever(&mut s, raiz_ns);
        s
    }
    fn escrever(&self, s: &mut String, raiz_ns: Option<&str>) {
        s.push('<');
        s.push_str(&self.tag);
        if let Some(ns) = raiz_ns {
            s.push_str(&format!(" xmlns=\"{ns}\""));
        }
        for (k, v) in &self.attrs {
            s.push_str(&format!(" {k}=\"{}\"", esc_attr(v)));
        }
        s.push('>');
        match &self.texto {
            Some(t) => s.push_str(&esc(t)),
            None => self.filhos.iter().for_each(|f| f.escrever(s, None)),
        }
        s.push_str("</");
        s.push_str(&self.tag);
        s.push('>');
    }
}

#[cfg(test)]
mod testes_da_data {
    use super::*;

    /// P3 (varredura de 15/12): so' hora (`T` ou espaco) pode vir depois do dia.
    #[test]
    fn data_recusa_texto_depois_do_dia() {
        assert_eq!(data("2026-12-15", "d").ok().as_deref(), Some("2026-12-15"));
        assert_eq!(
            data("2026-12-15T10:00:00-03:00", "d").ok().as_deref(),
            Some("2026-12-15")
        );
        assert_eq!(
            data("2026-12-15 10:00", "d").ok().as_deref(),
            Some("2026-12-15")
        );
        assert!(data("2026-12-15lixo", "d").is_err());
        // revisao cega 16/12: depois do T ou do espaco, so' hora valida (e fuso)
        for ruim in [
            "2026-12-15 lixo",
            "2026-12-15Tlixo",
            "2026-12-15T25:00",
            "2026-12-15T10:00-3",
            "2026-12-15T10:00:00+15:00",
            "2026-12-15T",
        ] {
            assert!(data(ruim, "d").is_err(), "{ruim}");
        }
        for bom in [
            "2026-12-15T10:00:00Z",
            "2026-12-15T10:00:00.123-03:00",
            "2026-12-15T10:00+0300",
        ] {
            assert_eq!(data(bom, "d").ok().as_deref(), Some("2026-12-15"), "{bom}");
        }
    }
}
