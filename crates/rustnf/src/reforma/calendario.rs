// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Inicio da cobranca da CBS e do IBS: o fim do periodo de testes de 2026.
//!
//! O crate segue o calendario da transicao por ANO DE REGIME: 2026 e' o periodo de testes (aliquotas de teste ate
//! 31/12/2026, PIS/COFINS exigidos, IBS/CBS fora do `vNFTot`: LC 214/2025 arts. 343 a 348; NT 2025.002 VB01-10 excecao 1 e
//! Q01-20/S01-20 excecao 2); 2027-2028, 2029-2032 e 2033 vem depois. O ano de regime de uma data e' o ano civil, salvo
//! de 1o/1/2027 ate a vespera do inicio da cobranca: se o inicio for depois de 1o/1/2027, esses dias continuam no
//! periodo de testes e o ano de regime e' 2026 ([`ano_da_reforma`]).
//!
//! O inicio e' o [`INICIO_COBRANCA_PADRAO`] (hoje o 1o/3/2027 do acordo nas ADIs 8.053 e 8.071,
//! [`INICIO_COBRANCA_PROPOSTO`]) ate quem usa o crate trocar por [`definir_inicio_cobranca`], uma vez, no comeco do
//! processo. O relator homologou o acordo em 21/12/2026, com eficacia imediata: ate 28/2/2027 segue o regime vigente em
//! 31/12/2026. A decisao ainda depende de referendo do Plenario do STF; se ela cair, o inicio volta a ser o da LC
//! 214/2025 ([`INICIO_COBRANCA_LEI`], 1o/1/2027). A SEFAZ confirmou o 1o/3/2027 em 24/12/2026 (NT 2025.002 v1.62,
//! observacoes 1 e 2 do cronograma): ate 28/2/2027 o IBS e a CBS ficam fora do valor a pagar, e as aliquotas de 2026 e as
//! de 2027 sao aceitas. O NUMERO do destaque, desde 1o/1/2027, e' o de 2027 (Comunicado Conjunto RFB/CGIBS de
//! 23/12/2026; [`super::aliquotas::FONTE_DESTAQUE_2027`]): so' o regime segue o de 2026.

use std::cell::Cell;
use std::sync::RwLock;

use chrono::{Datelike, NaiveDate};

use super::{data_iso, ErroReforma, Resultado};

const fn dia(ano: i32, mes: u32, d: u32) -> NaiveDate {
    match NaiveDate::from_ymd_opt(ano, mes, d) {
        Some(x) => x,
        None => panic!("data invalida"),
    }
}

/// Inicio da cobranca pela LC 214/2025 (fim do periodo de testes de 2026).
pub const INICIO_COBRANCA_LEI: NaiveDate = dia(2027, 1, 1);

/// Inicio do acordo nas ADIs 8.053 e 8.071: proposto em 19/12/2026 e homologado pelo relator em 21/12/2026, com eficacia
/// imediata (falta o referendo do Plenario do STF).
pub const INICIO_COBRANCA_PROPOSTO: NaiveDate = dia(2027, 3, 1);

/// O inicio que vale sem [`definir_inicio_cobranca`]: o do acordo homologado em 21/12/2026. Se o Plenario do STF nao o
/// confirmar, uma versao nova volta esta linha para [`INICIO_COBRANCA_LEI`].
pub const INICIO_COBRANCA_PADRAO: NaiveDate = INICIO_COBRANCA_PROPOSTO;

/// Ano do periodo de testes.
pub(crate) const ANO_TESTES: i32 = 2026;

static INICIO: RwLock<Option<NaiveDate>> = RwLock::new(None);

thread_local! {
    /// O inicio fixado nesta thread por [`com_inicio_fixo`] (a operacao em curso).
    static FIXO: Cell<Option<NaiveDate>> = const { Cell::new(None) };
}

/// O inicio da cobranca em vigor no processo: o definido por [`definir_inicio_cobranca`], ou o
/// [`INICIO_COBRANCA_PADRAO`].
#[must_use]
pub fn inicio_cobranca() -> NaiveDate {
    if let Some(d) = FIXO.with(Cell::get) {
        return d;
    }
    let g = INICIO
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    g.unwrap_or(INICIO_COBRANCA_PADRAO)
}

/// Roda `f` com o inicio da cobranca de agora fixo nesta thread: uma troca por [`definir_inicio_cobranca`] vinda de
/// outra thread durante `f` nao muda o meio da operacao (uma nota sai inteira por um inicio so'). Aninhado, vale o de
/// fora. A montagem e a leitura da NF-e ja' se fixam sozinhas; use para juntar varias chamadas numa operacao so'.
pub fn com_inicio_fixo<T>(f: impl FnOnce() -> T) -> T {
    // aninhado, `inicio_cobranca` ja' devolve o fixo de fora
    com_inicio_fixo_em(inicio_cobranca(), f)
}

/// Roda `f` com o inicio da cobranca `inicio` fixo nesta thread, sem conferir nem trocar o do processo: o de uma nota
/// ja' lida ([`crate::nfe::montagem::Nota::inicio_cobranca`]). Ao sair, mesmo com `panic`, volta o de antes.
pub fn com_inicio_fixo_em<T>(inicio: NaiveDate, f: impl FnOnce() -> T) -> T {
    /// Devolve o fixo de antes ao sair, mesmo com `panic`.
    struct Volta(Option<NaiveDate>);
    impl Drop for Volta {
        fn drop(&mut self) {
            FIXO.with(|c| c.set(self.0));
        }
    }
    let _volta = Volta(FIXO.with(Cell::get));
    FIXO.with(|c| c.set(Some(inicio)));
    f()
}

/// Troca o inicio da cobranca para todo o processo (`None` volta ao [`INICIO_COBRANCA_PADRAO`]). Chame no comeco,
/// antes de montar ou calcular qualquer nota: a nota lida ou montada antes da troca segue o inicio de antes, e a que esta'
/// sendo montada em outra thread termina pelo de antes ([`com_inicio_fixo`]). A NF-e segue o inicio de quando o pedido
/// foi lido ([`crate::nfe::montagem::Nota::inicio_cobranca`]).
///
/// # Errors
///
/// [`ErroReforma`] com data fora de 2027 ou que nao seja o dia 1o de um mes (o ano das notas referenciadas sai da
/// chave de acesso, que so' tem o mes).
pub fn definir_inicio_cobranca(inicio: Option<NaiveDate>) -> Resultado<()> {
    if let Some(d) = inicio {
        conferir_inicio(d)?;
    }
    let mut g = INICIO
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *g = inicio;
    Ok(())
}

/// Confere um inicio da cobranca sem troca-lo: o dia 1o de um mes de 2027 (o ano das notas referenciadas sai da chave
/// de acesso, que so' tem o mes). E' a regra de [`definir_inicio_cobranca`], para quem quer recusar o valor antes (ao
/// ler uma configuracao, por exemplo).
///
/// # Errors
///
/// [`ErroReforma`] com data fora de 2027 ou que nao seja o dia 1o de um mes.
pub fn conferir_inicio(inicio: NaiveDate) -> Resultado<()> {
    if inicio.year() != 2027 || inicio.day() != 1 {
        return Err(ErroReforma::novo(
            format!(
                "inicio da cobranca {inicio}: use o dia 1o de um mes de 2027 (o padrao e' {INICIO_COBRANCA_PADRAO})"
            ),
            "inicio_cobranca",
        ));
    }
    Ok(())
}

/// Le o inicio da cobranca em texto `AAAA-MM-DD` e o confere ([`conferir_inicio`]). Texto vazio (ou so' espacos) =
/// `None`: vale o [`INICIO_COBRANCA_PADRAO`].
///
/// # Errors
///
/// [`ErroReforma`] com texto fora de `AAAA-MM-DD`, data inexistente ou que [`conferir_inicio`] recusa.
pub fn ler_inicio(texto: &str) -> Resultado<Option<NaiveDate>> {
    let t = texto.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let ruim = || {
        let curto: String = t.chars().take(20).collect();
        ErroReforma::novo(
            format!("inicio da cobranca '{curto}': use AAAA-MM-DD, o dia 1o de um mes de 2027"),
            "inicio_cobranca",
        )
    };
    // AAAA-MM-DD exato: o chrono aceita mes e dia sem o zero ("2027-3-1")
    let formato = t.len() == 10
        && t.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    if !formato {
        return Err(ruim());
    }
    let d = NaiveDate::parse_from_str(t, "%Y-%m-%d").map_err(|_| ruim())?;
    conferir_inicio(d)?;
    Ok(Some(d))
}

/// O ano de regime de uma data ja' validada: 2026 entre 1o/1/2027 e a vespera do inicio da cobranca; senao, o ano
/// civil.
#[must_use]
pub fn ano_da_reforma_em(data: NaiveDate) -> i32 {
    if testes_estendidos_em(data) {
        ANO_TESTES
    } else {
        data.year()
    }
}

/// O ano de regime da data do fato gerador (`AAAA`, `AAAA-MM` ou `AAAA-MM-DD`, como [`super::ano_de`]).
///
/// # Errors
///
/// [`ErroReforma`] com a data fora do formato ou inexistente.
pub fn ano_da_reforma(data: &str) -> Resultado<i32> {
    let iso = data_iso(data)?;
    let d = NaiveDate::parse_from_str(&iso, "%Y-%m-%d").map_err(|_| {
        ErroReforma::novo(
            format!("data/competencia invalida: '{iso}' (use AAAA-MM-DD ou AAAA-MM)"),
            "",
        )
    })?;
    Ok(ano_da_reforma_em(d))
}

/// O ano de regime do mes (`ano`, `mes` 1 a 12), pelo dia 1o: o da chave de acesso de um documento referenciado.
/// Mes fora de 1 a 12: o ano civil.
#[must_use]
pub fn ano_da_reforma_no_mes(ano: i32, mes: u32) -> i32 {
    NaiveDate::from_ymd_opt(ano, mes, 1).map_or(ano, ano_da_reforma_em)
}

/// A data esta' no periodo de testes estendido (de 1o/1/2027 ate a vespera do inicio da cobranca)?
#[must_use]
pub fn testes_estendidos_em(data: NaiveDate) -> bool {
    data.year() > ANO_TESTES && data < inicio_cobranca()
}
