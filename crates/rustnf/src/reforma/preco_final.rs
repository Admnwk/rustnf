// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Do preco anunciado ao valor sem o IBS e a CBS.
//!
//! No varejo o consumidor paga o preco da etiqueta, ja' com os tributos (NT 2026.012, secao 4.1), mas o `vProd` da nota
//! vai SEM o IBS e a CBS (secao 4.2), que somam por fora no `vItem` e no `vNFTot` (NT 2025.002, VB01-10). Aqui a conta anda
//! de tras para frente: qual o valor que, com os tributos dele, da' o preco.
//!
//! Cada tributo se arredonda no centavo, entao entre dois valores vizinhos o total pode pular 2 ou 3 centavos e nem todo
//! preco e' alcancado. O que sobra fecha pela tolerancia de 0,01 que a SEFAZ aceita em cada tributo (UB35-10, UB54-10 e
//! UB67-10, observacao 1), no que mais perto ficou de arredondar para cima.

use super::aliquotas::tributos_somam_no_total;
use super::calculo::{AjusteTolerancia, Esfera, ItemIbsCbs};
use super::calendario::ano_da_reforma;
use super::{fmt2, ErroReforma, Resultado};

/// O resultado de [`sem_tributos`], em centavos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemTributos {
    /// O valor sem o IBS e a CBS.
    pub valor: i64,
    /// O IBS/CBS desse valor, ja' com o `ajuste`.
    pub item: ItemIbsCbs,
    /// O centavo que fechou a conta: vai no `ajuste_tolerancia` do item da nota.
    pub ajuste: AjusteTolerancia,
}

/// O IBS e a CBS que somam por fora no valor do item, inclusive os da monofasia, em centavos.
#[must_use]
pub fn tributos_do_item(it: &ItemIbsCbs) -> i64 {
    it.v_ibs + it.v_cbs + it.mono.vtot_ibs + it.mono.vtot_cbs
}

/// A `regra` da recusa que e' desta conta, e nao da SEFAZ: o preco que nao fecha.
pub const SEM_FECHAR: &str = "preco_final";

fn erro(m: impl Into<String>) -> ErroReforma {
    ErroReforma::novo(m, SEM_FECHAR)
}

/// O maior valor que, somado ao IBS e a' CBS dele, nao passa do `preco` (centavos), com o centavo que faltar posto no
/// `ajuste`. `calcular(valor, ajuste)` monta o item: a base sai do valor (menos o ICMS, por exemplo) e nao pode diminuir
/// quando ele cresce, e o `ajuste` vai em [`super::calculo::EntradaItem::ajuste_tolerancia`]. Antes do inicio da cobranca
/// os tributos nao somam, e o valor e' o proprio preco.
///
/// O que depende do valor (a base, o `gTribCompraGov`) se monta dentro de `calcular`. O Imposto Seletivo nao entra nesta conta:
/// quem o cobra no item tira o `vIS` do preco antes, ou nao vende por ele.
///
/// # Errors
///
/// O preco negativo, a recusa de `calcular` ou o preco que nao fecha nem com a tolerancia.
pub fn sem_tributos(
    preco: i64,
    data: &str,
    calcular: &dyn Fn(i64, AjusteTolerancia) -> Resultado<ItemIbsCbs>,
) -> Resultado<SemTributos> {
    if preco < 0 {
        return Err(erro("o preco com os tributos e' negativo"));
    }
    let sem_ajuste = AjusteTolerancia::default();
    if !tributos_somam_no_total(ano_da_reforma(data)?) {
        return Ok(SemTributos {
            valor: preco,
            item: calcular(preco, sem_ajuste)?,
            ajuste: sem_ajuste,
        });
    }
    let total = |v: i64| calcular(v, sem_ajuste).map(|it| v + tributos_do_item(&it));
    // os tributos nao sao negativos: o valor esta' entre zero e o preco
    let (mut cabe, mut passa) = (0, preco.saturating_add(1));
    while passa - cabe > 1 {
        let meio = cabe + (passa - cabe) / 2;
        match total(meio) {
            Ok(t) if t > preco => passa = meio,
            Ok(_) => cabe = meio,
            // a base e' negativa ou nao cobre a reducao em reais: o valor ainda e' pequeno. Se o preco inteiro nao a cobre, a recusa sai de
            // `calcular`, depois do laco
            Err(e)
                if ["UB16b-10", "UB16c-10", "vbc_negativo"]
                    .iter()
                    .any(|r| e.regra.starts_with(r)) =>
            {
                cabe = meio;
            }
            Err(e) => return Err(e),
        }
    }
    let mut item = calcular(cabe, sem_ajuste)?;
    let sobra = preco - cabe - tributos_do_item(&item);
    let ajuste = repartir(&item, sobra).ok_or_else(|| {
        erro(format!(
            "o preco {} com os tributos nao fecha no centavo: sobram {sobra} centavo(s), mais do que a tolerancia de 0,01 \
             por tributo alcanca (NT 2025.002 UB35-10, UB54-10 e UB67-10)",
            fmt2(preco)
        ))
    })?;
    if sobra != 0 {
        item = calcular(cabe, ajuste)?;
        if cabe + tributos_do_item(&item) != preco {
            return Err(erro(
                "o ajuste nao fechou o preco: a conta do item nao o repassou",
            ));
        }
    }
    Ok(SemTributos {
        valor: cabe,
        item,
        ajuste,
    })
}

/// Um centavo da `sobra` em cada tributo com aliquota, comecando pelo que mais perto ficou de arredondar para cima.
fn repartir(it: &ItemIbsCbs, sobra: i64) -> Option<AjusteTolerancia> {
    // quanto o valor exato passa do arredondado, em centavos x 1.000.000
    let fracao = |e: &Esfera, reducao: Option<i64>| {
        // CALADO-OK: item sem reducao da base
        let exato = i128::from(it.vbc - reducao.unwrap_or(0)) * i128::from(e.p_efet);
        exato - i128::from(e.v_dif + e.v_dev + e.v) * 1_000_000
    };
    let mut a = AjusteTolerancia::default();
    let mut tributos = [
        (&it.ibs_uf, it.v_red_bc_ibs, &mut a.ibs_uf),
        (&it.ibs_mun, it.v_red_bc_ibs, &mut a.ibs_mun),
        (&it.cbs, it.v_red_bc_cbs, &mut a.cbs),
    ];
    tributos.sort_by_key(|(e, r, _)| std::cmp::Reverse(fracao(e, *r)));
    let mut falta = sobra;
    for (_, _, centavo) in tributos.iter_mut().filter(|(e, _, _)| e.p_efet > 0) {
        if falta > 0 {
            **centavo = 1;
            falta -= 1;
        }
    }
    (falta == 0).then_some(a)
}
