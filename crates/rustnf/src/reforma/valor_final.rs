// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O valor final do produto (NT 2026.012 v1.00): o `vUnComFinal` e o `vProdFinal`, e o liquido e o final do desconto, do
//! frete, do seguro e das outras despesas. So' a conta: os campos ainda nao tem esquema publicado e nao vao ao XML.
//!
//! O final e' o que o cliente ve: o bruto mais o IBS, a CBS e o Imposto Seletivo do item, repartidos entre o produto, as
//! despesas e o desconto na proporcao do valor de cada um. O imposto por quantidade (Imposto Seletivo especifico, monofasia)
//! fica todo no produto. O IPI, o ICMS-ST e o FCP-ST ficam fora (secao 4). O liquido e' o bruto sem os tributos que ja' estao
//! dentro dele.
//!
//! Ha' dois caminhos. [`Caminho::Anunciado`] parte do preco da etiqueta e acha os brutos do XML, fechando no centavo com o que o
//! cliente paga (secao 4.1); [`Caminho::Bruto`] parte dos brutos e acha os finais. O que soma em cada regime (secao 4.3) sai
//! do item que `calcular` monta: o Simples sem regime regular e o MEI nao tem IBS nem CBS por fora, e o final e' o bruto.
//!
//! Dinheiro em centavos (`i64`), unitario em 10 casas (`i128`).

use std::collections::BTreeMap;

use super::aliquotas::tributos_somam_no_total;
use super::calculo::{AjusteTolerancia, ItemIbsCbs};
use super::calendario::ano_da_reforma;
use super::preco_final::{fechar, tributos_do_item, SEM_FECHAR};
use super::seletivo::{parece_milhar, ItemIS};
use super::{div_arred, escala, fmt2, fmt_casas, ErroReforma, Resultado};

/// 13v2: o primeiro valor que nao cabe, em centavos.
const CENTAVOS_MAX: i128 = 1_000_000_000_000_000;
/// 11 digitos inteiros, do `vUnCom` (11v0-10) e do `qCom` (11v0-4).
const INTEIROS_UN: i128 = 100_000_000_000;
const E10: i128 = 10_000_000_000;
/// Centavos que a reparticao pode mover para o produto caber. O arredondamento pede ate' 4.
const VOLTAS: usize = 16;

/// O que os valores informados sao.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caminho {
    /// Os que o cliente ve, com os tributos.
    Anunciado,
    /// Os que vao no `vProd`, no `vDesc` e nas despesas, sem o IBS, a CBS e o Imposto Seletivo.
    Bruto,
}

/// O produto, o desconto e as despesas do item, em centavos: os brutos, os liquidos ou os finais.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Valores {
    pub v_prod: i64,
    pub v_desc: i64,
    pub v_frete: i64,
    pub v_seg: i64,
    pub v_outro: i64,
}

impl Valores {
    /// vProd + vFrete + vSeg + vOutro - vDesc.
    #[must_use]
    pub fn soma(&self) -> i64 {
        self.v_prod + self.v_frete + self.v_seg + self.v_outro - self.v_desc
    }

    /// Os que recebem a proporcao, na ordem do desempate; o produto fica com o resto.
    fn partes(&self) -> [i64; 4] {
        [self.v_frete, self.v_seg, self.v_outro, self.v_desc]
    }

    fn de(v_prod: i64, p: [i64; 4]) -> Valores {
        Valores {
            v_prod,
            v_frete: p[0],
            v_seg: p[1],
            v_outro: p[2],
            v_desc: p[3],
        }
    }

    fn mais(&self, o: &Valores, sinal: i64) -> Valores {
        let (a, b) = (self.partes(), o.partes());
        Valores::de(
            self.v_prod + sinal * o.v_prod,
            std::array::from_fn(|i| a[i] + sinal * b[i]),
        )
    }
}

/// O sinal de cada parte ([`Valores::partes`]) no valor do item.
const SINAL: [i64; 4] = [1, 1, 1, -1];

/// O centavo que fecha o preco anunciado: vai na entrada do IBS/CBS
/// ([`super::calculo::EntradaItem::ajuste_tolerancia`]) e na do Imposto Seletivo
/// ([`super::seletivo::EntradaIS::ajuste_tolerancia`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ajuste {
    pub ibscbs: AjusteTolerancia,
    pub seletivo: Option<String>,
}

/// Os tributos do item para uns brutos.
#[derive(Debug, Clone, Default)]
pub struct Tributos {
    pub ibscbs: Option<ItemIbsCbs>,
    pub seletivo: Option<ItemIS>,
    /// A soma, em centavos, dos tributos que ja' estao dentro dos brutos (ICMS, FCP, PIS, COFINS, ISS). `None` = os liquidos
    /// nao sao calculados.
    pub por_dentro: Option<i64>,
}

impl Tributos {
    /// O que soma por fora no valor do item.
    fn por_fora(&self) -> i64 {
        self.ibscbs.as_ref().map_or(0, tributos_do_item)
            + self.seletivo.as_ref().map_or(0, |s| s.v_is)
    }
}

/// O resultado de [`valor_final_do_item`].
#[derive(Debug, Clone)]
pub struct ValorFinal {
    pub brutos: Valores,
    pub finais: Valores,
    pub liquidos: Option<Valores>,
    /// Unitarios em 10 casas (1,00 = 10.000.000.000).
    pub v_un_com: i128,
    pub v_un_com_final: i128,
    pub v_un_com_liq: Option<i128>,
    /// A soma dos finais: o valor do item sem o IPI, o ICMS-ST e o FCP-ST.
    pub v_item: i64,
    pub tributos: Tributos,
    pub ajuste: Ajuste,
}

impl ValorFinal {
    /// Os campos na ordem do leiaute (secao 5.1), com o texto do XML. O desconto e a despesa so' saem quando o bruto e' maior
    /// que zero (rejeicoes 1376, 1379, 1382 e 1385).
    #[must_use]
    pub fn tags(&self) -> Vec<(String, String)> {
        self.campos()
            .into_iter()
            .map(|(t, v, casas)| (t, fmt_casas(v, casas)))
            .collect()
    }

    fn campos(&self) -> Vec<(String, i128, u32)> {
        let (b, f) = (&self.brutos, &self.finais);
        let mut out = vec![
            ("vUnCom".to_string(), self.v_un_com, 10),
            ("vProd".to_string(), b.v_prod.into(), 2),
        ];
        if let (Some(li), Some(un)) = (&self.liquidos, self.v_un_com_liq) {
            out.push(("vUnComLiq".into(), un, 10));
            out.push(("vProdLiq".into(), li.v_prod.into(), 2));
        }
        out.push(("vUnComFinal".into(), self.v_un_com_final, 10));
        out.push(("vProdFinal".into(), f.v_prod.into(), 2));
        for (i, tag) in [(0, "vFrete"), (1, "vSeg"), (3, "vDesc"), (2, "vOutro")] {
            if b.partes()[i] > 0 {
                out.push((tag.into(), b.partes()[i].into(), 2));
                if let Some(li) = &self.liquidos {
                    out.push((format!("{tag}Liq"), li.partes()[i].into(), 2));
                }
                out.push((format!("{tag}Final"), f.partes()[i].into(), 2));
            }
        }
        out
    }
}

/// A entrada de [`valor_final_do_item`], em texto decimal; `None` ou vazio = nao informado.
#[derive(Debug, Clone, Default)]
pub struct EntradaValorFinal {
    /// A data de emissao.
    pub data: String,
    /// Sempre decimal, como o `qCom` do XML: `1.500` e' um quilo e meio, e nao mil e quinhentos.
    pub q_com: String,
    pub v_un_com: Option<String>,
    pub v_prod: Option<String>,
    pub v_desc: Option<String>,
    pub v_frete: Option<String>,
    pub v_seg: Option<String>,
    pub v_outro: Option<String>,
}

/// `calcular(brutos, ajuste)`: os tributos do item para aqueles brutos, com o `ajuste` repassado as entradas do calculo.
pub type CalcularTributos<'a> = &'a dyn Fn(&Valores, &Ajuste) -> Resultado<Tributos>;

fn erro(m: impl Into<String>, regra: &str) -> ErroReforma {
    ErroReforma::novo(m, regra)
}

fn informado(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.trim().is_empty())
}

/// Texto -> inteiro com `casas` casas, exato e nao negativo. `inteiros` = o primeiro valor que nao cabe.
fn exato(s: &str, campo: &str, casas: u32, inteiros: i128, forma: &str) -> Resultado<i128> {
    let v18 = escala(s, 18, campo)?;
    if v18 < 0 {
        return Err(erro(format!("{campo} negativo"), campo));
    }
    let passo = 10i128.pow(18 - casas);
    if v18 % passo != 0 || v18 / passo >= inteiros * 10i128.pow(casas) {
        return Err(erro(format!("{campo}: {forma}"), campo));
    }
    Ok(v18 / passo)
}

/// '1.500' em dinheiro e' milhar ou 1,50? Ler como 1,50 poria na nota mil vezes menos.
fn sem_milhar<'a>(s: &'a str, campo: &str) -> Resultado<&'a str> {
    let s = s.trim();
    if parece_milhar(s) {
        return Err(erro(
            format!(
                "{campo}: '{s}' e' ambiguo (milhar ou decimal?); mande sem separador de milhar e com 2 ou 4 casas"
            ),
            campo,
        ));
    }
    Ok(s)
}

const DINHEIRO: &str = "dinheiro com ate' 2 casas e 13 digitos inteiros";

fn dinheiro(v: &Option<String>, campo: &str) -> Resultado<i64> {
    let Some(s) = informado(v) else { return Ok(0) };
    centavos(
        exato(
            sem_milhar(s, campo)?,
            campo,
            2,
            CENTAVOS_MAX / 100,
            DINHEIRO,
        )?,
        campo,
    )
}

fn centavos(v: i128, campo: &str) -> Resultado<i64> {
    i64::try_from(v)
        .ok()
        .filter(|_| v < CENTAVOS_MAX)
        .ok_or_else(|| erro(format!("{campo}: {DINHEIRO}"), campo))
}

/// v x num/den. O resultado cabe: num/den e' uma taxa, ou v e' parte de den.
fn proporcao(v: i64, num: i64, den: i64) -> i64 {
    div_arred(i128::from(v) * i128::from(num), i128::from(den)) as i64
}

/// Unitario (10 casas) x quantidade (4 casas) em centavos, meio para cima, como o `vProd`.
fn vezes(un: i128, q: i128) -> i128 {
    (2 * un * q + 1_000_000_000_000) / 2_000_000_000_000
}

/// total/quantidade com 10 casas, conferido de volta: a SEFAZ aceita 0,01 de diferenca (rejeicoes 629, 1279 e 1370).
fn unitario(total: i64, q: i128, campo: &str) -> Resultado<i128> {
    if q == 0 {
        return Ok(0);
    }
    let un = (2 * i128::from(total) * 1_000_000_000_000 + q) / (2 * q);
    if un >= INTEIROS_UN * E10 || (vezes(un, q) - i128::from(total)).abs() > 1 {
        return Err(erro(
            format!(
                "{campo}: {} dividido por {} nao cabe em 11 digitos e 10 casas",
                fmt2(total),
                fmt_casas(q, 4)
            ),
            campo,
        ));
    }
    Ok(un)
}

/// Move um centavo em `d` para a soma das despesas menos o desconto subir (`sobe` = 1) ou descer (-1), na parte que menos se
/// afasta da proporcao exata `c` x num/den; no empate, a ordem de [`Valores::partes`]. `None` = nenhuma pode.
fn mover(
    c: [i64; 4],
    d: [i64; 4],
    (num, den): (i64, i64),
    sobe: i64,
    minimo: i64,
    teto: bool,
) -> Option<[i64; 4]> {
    let mut melhor: Option<(i128, usize, i64)> = None;
    for i in 0..4 {
        let passo = SINAL[i] * sobe;
        let livre = if passo < 0 {
            d[i] > minimo
        } else {
            c[i] > 0 && (!teto || d[i] < c[i])
        };
        let folga = i128::from(passo)
            * (i128::from(c[i]) * i128::from(num) - i128::from(d[i]) * i128::from(den));
        if livre && melhor.is_none_or(|(m, _, _)| folga > m) {
            melhor = Some((folga, i, passo));
        }
    }
    melhor.map(|(_, i, passo)| {
        let mut nova = d;
        nova[i] += passo;
        nova
    })
}

/// Reparte `total` entre as partes de `v`: cada despesa e o desconto levam `num`/`den` do seu valor, e o produto leva o resto.
/// Nenhuma parte fica negativa (o final nao e' menor que o bruto: rejeicoes 1371, 1378, 1381, 1384 e 1387) nem, com `teto`,
/// maior que o valor dela (o liquido seria negativo).
fn repartir(v: &Valores, total: i64, (num, den): (i64, i64), teto: bool) -> Resultado<Valores> {
    let c = v.partes();
    let mut d = c.map(|x| proporcao(x, num, den));
    for _ in 0..VOLTAS {
        let p = total - (0..4).map(|i| SINAL[i] * d[i]).sum::<i64>();
        let passa = teto && p > v.v_prod;
        if p >= 0 && !passa {
            return Ok(Valores::de(p, d));
        }
        let Some(nova) = mover(c, d, (num, den), if passa { 1 } else { -1 }, 0, teto) else {
            break;
        };
        d = nova;
    }
    Err(erro(
        "o tributo do item nao acompanha o valor: a conta tem de sair dos brutos que ela recebe, com o desconto e as despesas na \
         base",
        "valor_final",
    ))
}

/// As partes proporcionais e, depois, as vizinhas a ate' 2 centavos na soma. Num produto de centavos com despesa de reais, o
/// arredondamento das despesas pode nao deixar lugar para o `vProd`, ou deixar mais que o `vProdFinal`.
fn vizinhanca(finais: [i64; 4], partes: [i64; 4], prop: (i64, i64)) -> Vec<[i64; 4]> {
    let mut out = vec![partes];
    let mut lados = [(1, Some(partes)), (-1, Some(partes))];
    for _ in 0..2 {
        for (sobe, lado) in &mut lados {
            *lado = lado.and_then(|d| mover(finais, d, prop, *sobe, 1, true));
            out.extend(*lado);
        }
    }
    out
}

/// (o que soma por fora no item, a parte disso que acompanha o valor e se reparte). So' do produto: o Imposto Seletivo por
/// quantidade ou sobre valor de referencia (o preco de varejo do cigarro, IT 2026.004, secao 5), o IBS/CBS sobre ele, a monofasia,
/// e o que o IBS/CBS de base arbitrada (valor de mercado na doacao) tem alem do valor do item.
fn tributo(t: &Tributos, soma_item: i64) -> (i64, i64) {
    let v_is = t.seletivo.as_ref().map_or(0, |s| s.v_is);
    let is_valor = match &t.seletivo {
        // 4 casas x 4 casas = 1e-8 de real -> centavos
        Some(s) if s.regra_base == ["VALOR-OPERACAO"] => {
            (v_is - proporcao(s.ad_rem, s.q_trib, 1_000_000)).max(0)
        }
        _ => 0,
    };
    let Some(i) = &t.ibscbs else {
        return (v_is, is_valor);
    };
    let ibs_cbs = i.v_ibs + i.v_cbs;
    let mut valor = ibs_cbs
        - if i.vbc > 0 {
            proporcao(ibs_cbs, v_is - is_valor, i.vbc).min(ibs_cbs)
        } else {
            0
        };
    if i.vbc - v_is > soma_item {
        valor = proporcao(valor, soma_item, i.vbc - v_is);
    }
    (t.por_fora(), is_valor + valor)
}

/// Os tributos do produto mais as despesas, como um produto so' e sem o desconto, e esse valor. A proporcao se mede aqui: depois
/// do desconto, o desconto integral nao teria proporcao nenhuma, e a secao 4.1 da NT o inclui.
fn sem_desconto(v: &Valores, calcular: CalcularTributos<'_>) -> Resultado<(Tributos, i64)> {
    let cheio = v.soma() + v.v_desc;
    let t = calcular(&Valores::de(cheio, [0; 4]), &Ajuste::default())?;
    Ok((t, cheio))
}

type Resolvido = (Valores, Tributos, Ajuste);

/// O `vProd` que, com estas partes, da' o preco anunciado.
fn achar_produto(
    f: &Valores,
    partes: [i64; 4],
    ajuste_is: Option<&str>,
    calcular: CalcularTributos<'_>,
) -> Resultado<Resolvido> {
    let ajuste = |ibscbs| Ajuste {
        ibscbs,
        seletivo: ajuste_is.map(String::from),
    };
    let conta = |v_prod: i64, centavo: AjusteTolerancia| {
        let b = Valores::de(v_prod, partes);
        if b.soma() < 0 {
            return Err(erro("base negativa", "vbc_negativo")); // produto menor que o desconto: ainda abaixo do preco
        }
        calcular(&b, &ajuste(centavo))
    };
    // os tributos nao sao negativos: com o produto deste tamanho a soma ja' passa do preco, ate' com o desconto
    let passa = f.soma() + partes[3] + 1;
    let (v_prod, tributos, centavo) = fechar(
        f.soma(),
        passa,
        &conta,
        &|v, t| Valores::de(v, partes).soma() + t.por_fora(),
        &|t| t.ibscbs.as_ref(),
    )?;
    Ok((Valores::de(v_prod, partes), tributos, ajuste(centavo)))
}

fn brutos_do_anunciado(
    f: &Valores,
    calcular: CalcularTributos<'_>,
    somam: bool,
) -> Resultado<Resolvido> {
    if f.soma() < 0 {
        return Err(erro(
            "o desconto anunciado passa do produto mais as despesas",
            "v_desc",
        ));
    }
    if !somam {
        let ajuste = Ajuste::default();
        return Ok((*f, calcular(f, &ajuste)?, ajuste));
    }
    let finais = f.partes();
    let mut tentativas = vec![finais];
    if finais.iter().any(|c| *c != 0) {
        // quanto do valor anunciado e' tributo que acompanha o valor
        let (t, cheio) = sem_desconto(f, calcular)?;
        let prop = (cheio, cheio + tributo(&t, cheio).1);
        // a parte anunciada nao some do bruto: o final sem o campo original e' recusado (1376, 1379, 1382 e 1385)
        let partes = finais.map(|c| {
            if c == 0 {
                0
            } else {
                proporcao(c, prop.0, prop.1).max(1)
            }
        });
        tentativas = vizinhanca(finais, partes, prop);
    }
    let mut recusa = erro(
        "o vProd passa do vProdFinal: o tributo do item diminui quando o valor cresce?",
        "valor_final",
    );
    for (n, partes) in tentativas.into_iter().enumerate() {
        // o segundo: sem IBS nem CBS por fora (Simples, MEI), so' o Imposto Seletivo pode fechar o centavo
        for ajuste_is in [None, Some("0.01")] {
            match achar_produto(f, partes, ajuste_is, calcular) {
                Ok(r) if r.0.v_prod <= f.v_prod => return Ok(r), // rejeicao 1371
                Err(e) if ajuste_is.is_none() && e.regra != SEM_FECHAR => return Err(e),
                // a que se mostra: a das partes mais proximas das anunciadas
                Err(e) if ajuste_is.is_none() && n == 0 => recusa = e,
                _ => {}
            }
        }
    }
    Err(recusa)
}

/// Os valores do item nos tres niveis: liquido, bruto e final.
///
/// * [`Caminho::Anunciado`]: `v_un_com` = o preco da etiqueta, obrigatorio; o desconto e as despesas como o cliente os ve. O
///   `v_prod` so' se o total cobrado difere em ate' 0,01 do preco x quantidade (rejeicao 1370);
/// * [`Caminho::Bruto`]: o `v_prod` (ou `v_un_com` x `q_com`), o desconto e as despesas como vao no XML. Com os dois, um se confere
///   com o outro (rejeicao 629), menos com `q_com` 0, da nota complementar.
///
/// `calcular` e' chamado dezenas de vezes no caminho anunciado, com o produto de zero em diante, e nos dois tambem com o item sem o
/// desconto. Tem de dar sempre o mesmo resultado para a mesma entrada, nao diminuir quando o valor cresce, por o desconto e as
/// despesas na base e repassar o `ajuste`. Antes do inicio da cobranca o IBS, a CBS e o Imposto Seletivo nao somam, e o final
/// e' o bruto.
///
/// # Errors
///
/// O numero que nao cabe no leiaute ou e' ambiguo (`1.500`), o desconto maior que o item, a recusa de `calcular` ou o preco que nao
/// fecha nem com a tolerancia de 0,01 por tributo.
pub fn valor_final_do_item(
    caminho: Caminho,
    e: &EntradaValorFinal,
    calcular: CalcularTributos<'_>,
) -> Resultado<ValorFinal> {
    let anunciado = caminho == Caminho::Anunciado;
    if e.q_com.trim().is_empty() {
        return Err(erro("informe o q_com", "q_com")); // o zero da nota complementar vem escrito
    }
    let q = exato(
        &e.q_com,
        "q_com",
        4,
        INTEIROS_UN,
        "ate' 4 casas e 11 digitos inteiros",
    )?;
    let un = informado(&e.v_un_com)
        .map(|s| {
            exato(
                sem_milhar(s, "v_un_com")?,
                "v_un_com",
                10,
                INTEIROS_UN,
                "ate' 10 casas e 11 digitos inteiros",
            )
        })
        .transpose()?;
    let tem_prod = informado(&e.v_prod).is_some();
    if un.is_none() && (anunciado || !tem_prod) {
        let falta = if anunciado {
            " (preco da etiqueta)"
        } else {
            " ou o v_prod"
        };
        return Err(erro(format!("informe o v_un_com{falta}"), "v_un_com"));
    }
    if q == 0 && (anunciado || !tem_prod) {
        return Err(erro("q_com zerado", "q_com"));
    }
    let calculado = un.map(|u| vezes(u, q));
    let total = match calculado {
        Some(c) if !tem_prod => centavos(c, "v_prod")?,
        _ => dinheiro(&e.v_prod, "v_prod")?,
    };
    if let Some(c) = calculado.filter(|c| q > 0 && (i128::from(total) - c).abs() > 1) {
        let difere = format!(
            "v_prod {} difere de v_un_com x q_com ({})",
            fmt2(total),
            fmt_casas(c, 2)
        );
        return Err(if anunciado {
            erro(
                format!("{difere} -- NT 2026.012 I11f-10, rejeicao 1370"),
                "I11f-10/1370",
            )
        } else {
            erro(
                format!("{difere} -- MOC I11-10, rejeicao 629; em nota que nao e' a normal informe so' o v_prod"),
                "I11-10/629",
            )
        });
    }
    let v = Valores {
        v_prod: total,
        v_desc: dinheiro(&e.v_desc, "v_desc")?,
        v_frete: dinheiro(&e.v_frete, "v_frete")?,
        v_seg: dinheiro(&e.v_seg, "v_seg")?,
        v_outro: dinheiro(&e.v_outro, "v_outro")?,
    };
    let somam = tributos_somam_no_total(ano_da_reforma(&e.data)?);
    let (b, t, ajuste) = if anunciado {
        brutos_do_anunciado(&v, calcular, somam)?
    } else {
        if v.soma() < 0 {
            return Err(erro(
                "o desconto passa do produto mais as despesas",
                "v_desc",
            ));
        }
        let ajuste = Ajuste::default();
        (v, calcular(&v, &ajuste)?, ajuste)
    };
    let v_un_com = match un {
        Some(u) if !anunciado => u,
        _ => unitario(b.v_prod, q, "v_un_com")?,
    };
    let (t0, cheio) = if b.partes().iter().any(|c| *c > 0) {
        sem_desconto(&b, calcular)?
    } else {
        (t.clone(), b.v_prod.max(1))
    };
    let (finais, v_un_com_final) = if anunciado {
        (v, un.unwrap_or(v_un_com)) // CALADO-OK: o anunciado sem a etiqueta ja' foi recusado acima
    } else if somam {
        let por_valor = tributo(&t0, cheio).1;
        let f = b.mais(&repartir(&b, t.por_fora(), (por_valor, cheio), false)?, 1);
        (f, unitario(f.v_prod, q, "v_un_com_final")?)
    } else {
        (v, v_un_com)
    };
    let (mut liquidos, mut v_un_com_liq) = (None, None);
    if let Some(dentro) = t.por_dentro {
        let Some(prop) = t0
            .por_dentro
            .filter(|p| dentro >= 0 && (0..=cheio).contains(p))
        else {
            return Err(erro(
                "por_dentro negativo, maior que o valor do item sem o desconto ou que falta nessa conta",
                "por_dentro",
            ));
        };
        if dentro > b.soma() {
            return Err(erro(
                format!(
                    "por_dentro {} passa do valor do item ({})",
                    fmt2(dentro),
                    fmt2(b.soma())
                ),
                "por_dentro",
            ));
        }
        let li = b.mais(&repartir(&b, dentro, (prop, cheio), true)?, -1);
        v_un_com_liq = Some(unitario(li.v_prod, q, "v_un_com_liq")?);
        liquidos = Some(li);
    }
    Ok(ValorFinal {
        brutos: b,
        finais,
        liquidos,
        v_un_com,
        v_un_com_final,
        v_un_com_liq,
        v_item: finais.soma(),
        tributos: t,
        ajuste,
    })
}

/// Os totais da nota (secao 5.2, W01a a W01j), em centavos e na ordem do leiaute. So' sai o total que algum item informa
/// (rejeicoes 1388 a 1405).
#[must_use]
pub fn totais_do_valor_final(itens: &[&ValorFinal]) -> Vec<(String, i128)> {
    const ORDEM: [&str; 10] = [
        "vProdLiq",
        "vProdFinal",
        "vDescLiq",
        "vDescFinal",
        "vFreteLiq",
        "vFreteFinal",
        "vSegLiq",
        "vSegFinal",
        "vOutroLiq",
        "vOutroFinal",
    ];
    let mut soma: BTreeMap<String, i128> = BTreeMap::new();
    for (tag, v, casas) in itens.iter().flat_map(|i| i.campos()) {
        if casas == 2 {
            *soma.entry(tag).or_insert(0) += v;
        }
    }
    ORDEM
        .iter()
        .filter_map(|t| soma.get(*t).map(|v| (format!("{t}Tot"), *v)))
        .collect()
}
