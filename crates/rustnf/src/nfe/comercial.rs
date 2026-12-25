// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Valores comerciais do DANFE e do DANFC-e (NT 2026.010 v1.10, itens 4.8 a 4.11, REGRA TRANSITORIA; Manual do DANFE
//! NFC-e 6.1, 3.1.2 e 3.1.3): enquanto a NF-e nao tem campo
//! proprio para o preco final, o DANFE imprime o preco ja com o IBS, a CBS e o IS "por fora" do `vProd`, derivado do
//! proprio XML (item 4.6: a excecao vale so' para preco unitario, valor dos produtos, acrescimos, descontos e total;
//! base, aliquota e tributo continuam os do XML).
//!
//! A derivacao, por item: `S` = `vProd - vDesc + vFrete + vSeg + vOutro` e `E` = os tributos que o `vItem` soma por
//! fora do `vProd` (NT 2026.008 v1.02, VB01-10: `vIBS`, `vCBS`, `vIS`, `vTotIBSMonoItem`, `vTotCBSMonoItem`). Cada
//! valor comercial e' o fiscal vezes `(S + E) / S`: o tributo do item se reparte na proporcao em que cada parcela
//! compoe a base dele. O valor total do item e' a quantidade vezes o unitario impresso (item 4.9), com o unitario nas
//! casas do `vUnCom` (na NFC-e, 2, se o preco com o tributo cabe em centavos, ver [`item`], ou se o `vUnCom` tem mais de
//! 4) ou em mais (ate 4) quando so' assim o produto da' o `vProd` com o tributo; os totais sao as somas dos itens (item
//! 4.11) e o total da nota, o `vNFTot`. Os centavos que o arredondamento deixa vao para a maior parcela
//! de frete, seguro, outras despesas ou desconto da nota, de modo que o quadro feche no que a nota cobra pelos itens.
//!
//! So' deriva quando a nota fecha: `vNFTot` informado, diferente do `vNF`, e a soma dos `E` igual a `vNFTot - vNF`
//! (W60-10: `vNFTot` = soma dos `vItem`). Se a soma de todos nao
//! fecha, tenta sem os itens cujo `vItem` e' o proprio `S` (nota em que so' parte dos itens soma os tributos). Em 2026 os tributos nao somam (VB01-10, excecao 1) e `vNFTot` = `vNF`: nada
//! muda. Nota que nao fecha, item fora do total (`indTot` 0), item com tributo e sem valor positivo ou centavo de
//! arredondamento sem parcela que o receba: valores do XML.

use super::impressao::casas_unitario;
use super::modelo::{Item, Nfe};
use super::Decimal;

/// Preco de um item como o DANFE o imprime.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ItemComercial {
    /// Valor unitario comercial (item 4.8).
    pub(crate) unitario: Decimal,
    /// Casas com que o unitario e' impresso: as do `vUnCom` (2 a 4), ou mais, ate 4, para fechar o item 4.9.
    pub(crate) casas: u32,
    /// Quantidade vezes o unitario impresso (item 4.9).
    pub(crate) total: Decimal,
}

/// Os valores comerciais da nota: um por item, na ordem do XML, e os totais do quadro dos produtos (item 4.11).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Comercial {
    pub(crate) itens: Vec<ItemComercial>,
    pub(crate) produtos: Decimal,
    pub(crate) frete: Decimal,
    pub(crate) seguro: Decimal,
    pub(crate) desconto: Decimal,
    pub(crate) outros: Decimal,
}

fn z(v: Option<Decimal>) -> Decimal {
    v.unwrap_or(Decimal::ZERO)
}

/// `S`: `vProd - vDesc + vFrete + vSeg + vOutro`.
fn sem_tributos(it: &Item) -> Decimal {
    z(it.valor_produto)
        .menos(z(it.desconto))
        .mais(z(it.frete))
        .mais(z(it.seguro))
        .mais(z(it.outros))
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

/// `v`, sem o sinal, e' maior que o `limite`.
fn passa_de(v: Decimal, limite: Decimal) -> bool {
    limite.menos(v).negativo() || limite.mais(v).negativo()
}

/// Um item: `None` se o item tem tributo por fora e nao da' para repartir. `cupom`: na NFC-e o preco nasce da
/// etiqueta, em reais e centavos, e volta a ela. `etiqueta`: com frete, seguro, desconto ou outras
/// despesas que recebam a sobra (ver [`fechar`]), o preco sai em centavos se isso muda no maximo 1 centavo do item.
fn item(
    it: &Item,
    e: Decimal,
    cupom: bool,
    etiqueta: bool,
) -> Option<(ItemComercial, [Decimal; 4])> {
    let unit = it.valor_unitario?;
    let quant = it.quantidade?;
    let casas = casas_unitario(Some(unit));
    // unitario com mais de 4 casas nao foi digitado: saiu de um preco com o tributo, que volta em reais e centavos
    let calculado = unit
        .to_string()
        .split_once('.')
        .is_some_and(|(_, f)| f.trim_end_matches('0').len() > 4);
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
    let s = sem_tributos(it);
    // S zero: o `proporcional` recusa o divisor zero
    if s.negativo() {
        return None;
    }
    let com = s.mais(e);
    // o total do item e' a quantidade vezes o unitario impresso (item 4.9): o unitario ganha casas (ate 4, o que o
    // DANFE imprime) ate que esse produto de' o vProd com o tributo; sem isso, a diferenca de arredondamento
    // apareceria na soma dos itens
    let alvo = z(it.valor_produto).proporcional(com, s, 2)?;
    let com_casas = |c| unit.proporcional(com, s, c);
    let centavo = Decimal::ler("0.01")?;
    let em_centavos = com_casas(2)?;
    let quebra = com_casas(4)?.menos(em_centavos);
    let etiqueta = cupom
        && etiqueta
        && parcelas.iter().any(|p| *p != Decimal::ZERO)
        && !passa_de(quant.vezes(quebra, 4)?, centavo)
        && !passa_de(quant.vezes(em_centavos, 2)?.menos(alvo), centavo);
    let menos_casas = if cupom && (calculado || etiqueta || quebra == Decimal::ZERO) {
        2
    } else {
        casas
    };
    let mut escolha = None;
    for c in menos_casas..=casas.max(4) {
        let u = com_casas(c)?;
        let t = quant.vezes(u, 2)?;
        escolha = Some((u, c, t));
        if t == alvo || etiqueta {
            break;
        }
    }
    let (unitario, casas, total) = escolha?;
    // mais que uns centavos no item nao e' arredondamento: e' o unitario que pede mais de 4 casas
    if passa_de(total.menos(alvo), Decimal::ler("0.05")?) {
        return None;
    }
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
pub(crate) fn derivar(nfe: &Nfe) -> Option<Comercial> {
    let tot = nfe.total.valor_total_com_tributos?;
    let por_fora = tot.menos(nfe.total.v("vNF"));
    if por_fora == Decimal::ZERO || nfe.itens.iter().any(|it| it.compoe_total == "0") {
        return None;
    }
    let fecha = |es: &Vec<Decimal>| es.iter().copied().sum::<Decimal>() == por_fora;
    let todos: Vec<Decimal> = nfe.itens.iter().map(tributos_por_fora).collect();
    let es = Some(todos).filter(fecha).or_else(|| {
        let so_os_que_somam = nfe.itens.iter().map(|it| {
            if it.valor_item == Some(sem_tributos(it)) {
                Decimal::ZERO
            } else {
                tributos_por_fora(it)
            }
        });
        Some(so_os_que_somam.collect()).filter(fecha)
    })?;
    // o centavo que o preco da etiqueta empurra para o desconto pode passar do limite do arredondamento: ai', sem ele
    repartir(nfe, &es, por_fora, true).or_else(|| repartir(nfe, &es, por_fora, false))
}

/// Os valores comerciais da nota com o tributo `es` de cada item (`etiqueta`: ver [`item`]).
fn repartir(nfe: &Nfe, es: &[Decimal], por_fora: Decimal, etiqueta: bool) -> Option<Comercial> {
    let mut c = Comercial {
        itens: Vec::with_capacity(nfe.itens.len()),
        produtos: Decimal::ZERO,
        frete: Decimal::ZERO,
        seguro: Decimal::ZERO,
        desconto: Decimal::ZERO,
        outros: Decimal::ZERO,
    };
    // o que a nota cobra pelos itens: a soma dos S com os tributos por fora
    let mut alvo = por_fora;
    for (it, &e) in nfe.itens.iter().zip(es) {
        alvo = alvo.mais(sem_tributos(it));
        let (ic, [frete, seguro, desconto, outros]) =
            item(it, e, nfe.ide.modelo == "65", etiqueta)?;
        c.produtos = c.produtos.mais(ic.total);
        c.frete = c.frete.mais(frete);
        c.seguro = c.seguro.mais(seguro);
        c.desconto = c.desconto.mais(desconto);
        c.outros = c.outros.mais(outros);
        c.itens.push(ic);
    }
    // meio centavo por valor arredondado (o total e as quatro parcelas de cada item), ate 50 centavos na nota
    let por_item: Decimal = std::iter::repeat_n(Decimal::ler("0.025")?, nfe.itens.len()).sum();
    let teto = Decimal::ler("0.50")?;
    let limite = if passa_de(por_item, teto) {
        teto
    } else {
        por_item
    };
    fechar(c, alvo, limite)
}

/// O `vNFTot` soma tributos ao `vNF` e nao ha' valores comerciais (`derivado`, o resultado de [`derivar`]): o documento
/// sai com os precos do XML, sem os tributos, e a conta impressa nao chega no total. A norma exige o preco com eles
/// (NT 2026.010, itens 4.8 a 4.13; Manual do DANFE NFC-e 6.1, 3.1.2 e 3.1.3), entao quem imprime tem de saber.
pub(crate) fn preco_sem_tributos(nfe: &Nfe, derivado: Option<&Comercial>) -> bool {
    derivado.is_none()
        && nfe
            .total
            .valor_total_com_tributos
            .is_some_and(|tot| tot.menos(nfe.total.v("vNF")) != Decimal::ZERO)
}

/// Os centavos que o arredondamento de cada parcela deixou entre o que se imprime e o que a nota cobra pelos itens
/// vao para a maior das parcelas nao zeradas da nota (frete, seguro, outras despesas ou desconto): no DANFE elas so'
/// aparecem como total, entao isso so' reparte o arredondamento. Sem parcela que os receba (o valor do item nao fecha
/// com o unitario impresso e a nota nao tem acrescimo nem desconto) ou com sobra maior que o `limite` do arredondamento
/// (quantidade grande vezes um unitario que pede mais de 4 casas), valores do XML.
fn fechar(mut c: Comercial, alvo: Decimal, limite: Decimal) -> Option<Comercial> {
    let impresso = c
        .produtos
        .mais(c.frete)
        .mais(c.seguro)
        .mais(c.outros)
        .menos(c.desconto);
    let sobra = alvo.menos(impresso);
    if sobra == Decimal::ZERO {
        return Some(c);
    }
    if passa_de(sobra, limite) {
        return None;
    }
    let maior = [c.frete, c.seguro, c.outros, c.desconto]
        .into_iter()
        .enumerate()
        .filter(|(_, v)| *v != Decimal::ZERO)
        .reduce(|a, b| if a.1.menos(b.1).negativo() { b } else { a })?
        .0;
    let parcela = match maior {
        0 => &mut c.frete,
        1 => &mut c.seguro,
        2 => &mut c.outros,
        _ => &mut c.desconto,
    };
    *parcela = if maior == 3 {
        parcela.menos(sobra)
    } else {
        parcela.mais(sobra)
    };
    if parcela.negativo() {
        return None;
    }
    Some(c)
}
