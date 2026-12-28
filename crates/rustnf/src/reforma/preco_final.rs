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
    if !tributos_somam_no_total(ano_da_reforma(data)?) {
        let ajuste = AjusteTolerancia::default();
        return Ok(SemTributos {
            valor: preco,
            item: calcular(preco, ajuste)?,
            ajuste,
        });
    }
    // os tributos nao sao negativos: o valor esta' entre zero e o preco
    let (valor, item, ajuste) = fechar(
        preco,
        preco.saturating_add(1),
        calcular,
        &|v, it| v + tributos_do_item(it),
        &|it| Some(it),
    )?;
    Ok(SemTributos {
        valor,
        item,
        ajuste,
    })
}

/// O valor de uma unidade sem o imposto, em reais com ate' 10 casas (o limite do `vUnCom`): o preco da etiqueta (`preco`, em reais) na
/// proporcao em que o total dela (`cheio`, centavos) virou `produto`, para o cupom impresso voltar a ele. A quantidade vezes esse
/// valor da' o `produto`: o meio centavo que o `cheio` arredondou encolhe na mesma proporcao. `None` se o preco nao e' um decimal
/// de ate' 10 casas ou a conta nao cabe.
#[must_use]
pub fn unitario_sem_tributos(preco: &str, cheio: i64, produto: i64) -> Option<String> {
    let (reais, casas) = preco.trim().split_once('.').unwrap_or((preco.trim(), ""));
    if reais.is_empty()
        || casas.len() > 10
        || !reais
            .bytes()
            .chain(casas.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    // reais x 10^10
    let preco: i128 = format!("{reais}{casas:0<10}").parse().ok()?;
    let cheio = i128::from(cheio.max(1));
    let v = preco
        .checked_mul(i128::from(produto))?
        .checked_mul(2)?
        .checked_add(cheio)?
        / (2 * cheio);
    let texto = format!("{}.{:010}", v / 10_000_000_000, v % 10_000_000_000);
    let sobra = texto.len() - texto.trim_end_matches('0').len();
    Some(texto[..texto.len() - sobra.min(8)].to_string())
}

/// O maior valor cujo `total` nao passa do `preco`, com a conta dele e o centavo que o fecha. `passa` = um valor cujo total ja' passa
/// do preco. `calcular` faz a conta do item, `total` a soma com tudo o que o cliente paga, e `ibscbs` acha nela o IBS/CBS que
/// recebe o centavo.
pub(super) fn fechar<T>(
    preco: i64,
    mut passa: i64,
    calcular: &dyn Fn(i64, AjusteTolerancia) -> Resultado<T>,
    total: &dyn Fn(i64, &T) -> i64,
    ibscbs: &dyn Fn(&T) -> Option<&ItemIbsCbs>,
) -> Resultado<(i64, T, AjusteTolerancia)> {
    let sem_ajuste = AjusteTolerancia::default();
    let mut cabe = 0;
    while passa - cabe > 1 {
        let meio = cabe + (passa - cabe) / 2;
        match calcular(meio, sem_ajuste) {
            Ok(t) if total(meio, &t) > preco => passa = meio,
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
    let mut conta = calcular(cabe, sem_ajuste)?;
    let sobra = preco - total(cabe, &conta);
    if sobra < 0 {
        return Err(erro(format!(
            "nenhum valor cabe no preco {}: o imposto e as outras parcelas do item ja' passam dele",
            fmt2(preco)
        )));
    }
    let ajuste = if sobra == 0 {
        Some(sem_ajuste)
    } else {
        ibscbs(&conta).and_then(|it| repartir(it, sobra))
    };
    let ajuste = ajuste.ok_or_else(|| {
        erro(format!(
            "o preco {} com os tributos nao fecha no centavo: sobram {sobra} centavo(s), mais do que a tolerancia de 0,01 \
             por tributo alcanca (NT 2025.002 UB35-10, UB54-10 e UB67-10)",
            fmt2(preco)
        ))
    })?;
    if sobra != 0 {
        conta = calcular(cabe, ajuste)?;
        if total(cabe, &conta) != preco {
            return Err(erro(
                "o ajuste nao fechou o preco: a conta do item nao o repassou",
            ));
        }
    }
    Ok((cabe, conta, ajuste))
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

#[cfg(test)]
mod testes {
    use super::unitario_sem_tributos;

    #[test]
    fn o_unitario_tem_ate_dez_casas_e_no_minimo_duas() {
        let u =
            |p, cheio, produto| unitario_sem_tributos(p, cheio, produto).expect("cabe no leiaute");
        assert_eq!(u("10.00", 2_000, 1_841), "9.205");
        assert_eq!(u("10.00", 1_000, 1_000), "10.00");
        assert_eq!(u("0.40", 120, 100), "0.3333333333");
        assert_eq!(u("0.40", 120, 109), "0.3633333333");
        assert_eq!(u("0.40", 120, 110), "0.3666666667");
        // 0,350 de 39,90 = 13,97: o unitario segue os 39,90, e nao os 13,97 arredondados
        assert_eq!(u("39.90", 1_397, 1_270), "36.2727272727");
        for ruim in [
            "",
            "10,00",
            "-1",
            "1.00000000001",
            "99999999999999999999999999",
        ] {
            assert_eq!(unitario_sem_tributos(ruim, 100, 90), None, "{ruim}");
        }
    }
}
