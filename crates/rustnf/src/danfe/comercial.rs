// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Valores comerciais do DANFE (NT 2026.010 v1.10, itens 4.8 a 4.11, REGRA TRANSITORIA): enquanto a NF-e nao tem campo
//! proprio para o preco final, o DANFE imprime o preco ja com o IBS, a CBS e o IS "por fora" do `vProd`, derivado do
//! proprio XML (item 4.6: a excecao vale so' para preco unitario, valor dos produtos, acrescimos, descontos e total;
//! base, aliquota e tributo continuam os do XML).
//!
//! A derivacao, por item: `S` = `vProd - vDesc + vFrete + vSeg + vOutro` e `E` = os tributos que o `vItem` soma por
//! fora do `vProd` (NT 2026.008 v1.02, VB01-10: `vIBS`, `vCBS`, `vIS`, `vTotIBSMonoItem`, `vTotCBSMonoItem`). Cada
//! valor comercial e' o fiscal vezes `(S + E) / S`: o tributo do item se reparte na proporcao em que cada parcela
//! compoe a base dele. O valor total do item e' a quantidade vezes o unitario impresso (item 4.9), com o unitario nas
//! casas do `vUnCom` ou em mais (ate 4) quando so' assim o produto da' o `vProd` com o tributo; os totais sao as somas
//! dos itens (item 4.11) e o total da nota, o `vNFTot`. Sobram so' os centavos do arredondamento de frete, seguro,
//! desconto e outras despesas de cada item ("diferencas intermediarias"; o valor final e' o `vNFTot`).
//!
//! So' deriva quando a nota fecha: `vNFTot` informado, diferente do `vNF`, e a soma dos `E` igual a `vNFTot - vNF`
//! (W60-10: `vNFTot` = soma dos `vItem`). Em 2026 os tributos nao somam (VB01-10, excecao 1) e `vNFTot` = `vNF`: nada
//! muda. Nota que nao fecha, item fora do total (`indTot` 0) ou item com tributo e sem valor positivo: valores do XML.

use super::formato::casas_unitario;
use crate::nfe::modelo::{Item, Nfe};
use crate::nfe::Decimal;

/// Preco de um item como o DANFE o imprime.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ItemComercial {
    /// Valor unitario comercial (item 4.8).
    pub(super) unitario: Decimal,
    /// Casas com que o unitario e' impresso: as do `vUnCom` (2 a 4), ou mais, ate 4, para fechar o item 4.9.
    pub(super) casas: u32,
    /// Quantidade vezes o unitario impresso (item 4.9).
    pub(super) total: Decimal,
}

/// Os valores comerciais da nota: um por item, na ordem do XML, e os totais do quadro dos produtos (item 4.11).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Comercial {
    pub(super) itens: Vec<ItemComercial>,
    pub(super) produtos: Decimal,
    pub(super) frete: Decimal,
    pub(super) seguro: Decimal,
    pub(super) desconto: Decimal,
    pub(super) outros: Decimal,
}

fn z(v: Option<Decimal>) -> Decimal {
    v.unwrap_or(Decimal::ZERO)
}

/// O que o `vItem` soma por fora do `vProd` (NT 2026.008 v1.02, VB01-10).
fn tributos_por_fora(it: &Item) -> Decimal {
    let ib = it.imposto.ibscbs.as_ref();
    let g = |k: &str| ib.map_or(Decimal::ZERO, |g| g.valor(k));
    let is = it
        .imposto
        .seletivo_plano()
        .map_or(Decimal::ZERO, |g| g.valor("vIS"));
    g("gIBSCBS/vIBS")
        .mais(g("gIBSCBS/gCBS/vCBS"))
        .mais(is)
        .mais(g("gIBSCBSMono/vTotIBSMonoItem"))
        .mais(g("gIBSCBSMono/vTotCBSMonoItem"))
}

/// Um item: `None` se o item tem tributo por fora e nao da' para repartir.
fn item(it: &Item, e: Decimal) -> Option<(ItemComercial, [Decimal; 4])> {
    let unit = it.valor_unitario?;
    let quant = it.quantidade?;
    let casas = casas_unitario(Some(unit));
    let parcelas = [it.frete, it.seguro, it.desconto, it.outros].map(z);
    if e == Decimal::ZERO {
        let total = z(it.valor_produto);
        return Some((
            ItemComercial {
                unitario: unit,
                casas,
                total,
            },
            parcelas,
        ));
    }
    let [frete, seguro, desconto, outros] = parcelas;
    let s = z(it.valor_produto)
        .menos(desconto)
        .mais(frete)
        .mais(seguro)
        .mais(outros);
    // S zero: o `proporcional` recusa o divisor zero
    if s.negativo() {
        return None;
    }
    let com = s.mais(e);
    // o total do item e' a quantidade vezes o unitario impresso (item 4.9): o unitario ganha casas (ate 4, o que o
    // DANFE imprime) ate que esse produto de' o vProd com o tributo; sem isso, a diferenca de arredondamento
    // apareceria na soma dos itens
    let alvo = z(it.valor_produto).proporcional(com, s, 2)?;
    let mut escolha = None;
    for c in casas..=casas.max(4) {
        let u = unit.proporcional(com, s, c)?;
        let t = quant.vezes(u, 2)?;
        escolha = Some((u, c, t));
        if t == alvo {
            break;
        }
    }
    let (unitario, casas, total) = escolha?;
    let mut novas = [Decimal::ZERO; 4];
    for (n, p) in novas.iter_mut().zip(parcelas) {
        *n = p.proporcional(com, s, 2)?;
    }
    Some((
        ItemComercial {
            unitario,
            casas,
            total,
        },
        novas,
    ))
}

/// Os valores comerciais, ou `None` para imprimir os do XML (ver o modulo).
pub(super) fn derivar(nfe: &Nfe) -> Option<Comercial> {
    let tot = nfe.total.valor_total_com_tributos?;
    let por_fora = tot.menos(nfe.total.v("vNF"));
    if por_fora == Decimal::ZERO || nfe.itens.iter().any(|it| it.compoe_total == "0") {
        return None;
    }
    let es: Vec<Decimal> = nfe.itens.iter().map(tributos_por_fora).collect();
    if es.iter().copied().sum::<Decimal>() != por_fora {
        return None;
    }
    let mut c = Comercial {
        itens: Vec::with_capacity(nfe.itens.len()),
        produtos: Decimal::ZERO,
        frete: Decimal::ZERO,
        seguro: Decimal::ZERO,
        desconto: Decimal::ZERO,
        outros: Decimal::ZERO,
    };
    for (it, e) in nfe.itens.iter().zip(es) {
        let (ic, [frete, seguro, desconto, outros]) = item(it, e)?;
        c.produtos = c.produtos.mais(ic.total);
        c.frete = c.frete.mais(frete);
        c.seguro = c.seguro.mais(seguro);
        c.desconto = c.desconto.mais(desconto);
        c.outros = c.outros.mais(outros);
        c.itens.push(ic);
    }
    Some(c)
}
