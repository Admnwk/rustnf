// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O IBS e a CBS do produto na janela: quem leva o grupo, a base e o preco. Sem janela.
//!
//! * Quem leva: a empresa do regime normal (CRT 3) e a sem inscricao estadual. Sem o grupo, a nota do regime normal e'
//!   recusada em homologacao desde 01/07/2026 (NT 2025.002 v1.62, UB12-10, rejeicao 1115, NF-e e NFC-e) e, em producao, o
//!   preenchimento "permanece obrigatorio conforme a legislacao". As outras seguem a NT 2026.005 e nao passam por aqui.
//! * A base: a venda menos o ICMS, o FCP e o DIFAL (ate' 2032) e, no periodo de testes, menos o PIS e a COFINS; mais o Imposto
//!   Seletivo cobrado (tabela da calculadora da Receita Federal, `ElementoBaseCalculo`; LC 214/2025, art. 12).
//! * O preco: na Nova NF-e os dois somam por fora. No Caixa o preco do cadastro e' o da etiqueta, que o consumidor paga ja' com
//!   eles (NT 2026.012, 4.1): o programa separa o imposto e o total do cupom nao muda.

use rustnf::reforma::calculo::{ibscbs_do_item, AjusteTolerancia, EntradaItem, ItemIbsCbs};
use rustnf::reforma::calendario::{ano_da_reforma_em, inicio_cobranca};
use rustnf::reforma::preco_final::{sem_tributos, tributos_do_item, SEM_FECHAR};
use rustnf::reforma::ErroReforma;
use serde_json::{json, Map, Value};

use super::nfe_difal;
use super::nfe_fiscal::RegimePisCofins;
use super::nfe_nova::{decimal, ContextoNfe, DadosNfe, ItemNfe, PassoNfe, PendenciaNfe};
use super::nfe_pedido::pis_cofins_centavos;
use super::nfe_seletivo::{self, Documento};

/// O ultimo ano em que o ICMS sai da base.
const ANO_FIM_ICMS: i32 = 2032;

/// O produto desta empresa leva o grupo IBS/CBS?
#[must_use]
pub fn leva_o_grupo(c: &ContextoNfe) -> bool {
    c.sem_ie || c.crt == 3
}

/// Os valores do item na nota, em centavos: sem o IBS e a CBS, que o cupom traz no preco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Valores {
    /// `vProd`.
    pub produto: i64,
    /// `vDesc`.
    pub desconto: i64,
    /// `vUnCom`, em texto decimal.
    pub unitario: String,
    /// O centavo que fecha o preco da etiqueta.
    pub ajuste: AjusteTolerancia,
}

impl Valores {
    /// Como digitado: a Nova NF-e, e o Caixa de quem nao leva o grupo.
    pub(super) fn digitados(i: &ItemNfe) -> Self {
        // CALADO-OK: sem preco ou quantidade, a pendencia do produto cobra e a nota nao sai
        let produto = i.produto_centavos().unwrap_or(0);
        Self {
            produto,
            // CALADO-OK: o desconto que nao se le e' pendencia do produto
            desconto: i.desconto_centavos().unwrap_or(0).clamp(0, produto),
            // CALADO-OK: a pendencia do preco, acima
            unitario: decimal(i.valor_centavos().unwrap_or(0)),
            ajuste: AjusteTolerancia::default(),
        }
    }

    /// O produto menos o desconto.
    pub(super) fn venda(&self) -> i64 {
        self.produto - self.desconto
    }
}

/// Os valores do item no documento. No cupom de quem leva o grupo, o preco e o desconto digitados sao os da etiqueta, com o
/// IBS e a CBS, e saem daqui sem eles.
///
/// # Errors
///
/// A recusa da biblioteca (classificacao que nao se calcula so' com a base, ou preco que nao fecha).
pub(super) fn valores(
    d: &DadosNfe,
    i: &ItemNfe,
    c: &ContextoNfe,
    regime: Option<RegimePisCofins>,
    doc: Documento,
) -> Result<Valores, ErroReforma> {
    let v = Valores::digitados(i);
    if doc != Documento::Nfce || !leva_o_grupo(c) {
        return Ok(v);
    }
    let data = dia(c);
    let sem = |preco: i64| {
        sem_tributos(preco, &data, &|valor, ajuste| {
            calculo(d, i, c, regime, doc, valor, ajuste)
        })
    };
    let pago = sem(v.venda())?;
    // o desconto da etiqueta tambem leva o imposto: sem ele, e' a diferenca entre o preco cheio e o pago
    let produto = if v.desconto == 0 {
        pago.valor
    } else {
        sem(v.produto)?.valor
    };
    Ok(Valores {
        unitario: if produto == v.produto {
            v.unitario
        } else {
            // CALADO-OK: sem preco o produto e' zero, e o ramo de cima responde
            unitario(i.valor_centavos().unwrap_or(0), v.produto, produto)
        },
        produto,
        desconto: produto - pago.valor,
        ajuste: pago.ajuste,
    })
}

/// O valor de uma unidade sem o imposto, em reais com ate' 10 casas (o limite do `vUnCom`): o preco da etiqueta (`preco`) na
/// proporcao em que o total dela (`cheio`) virou `produto`, para o cupom impresso voltar a ele. A quantidade vezes esse valor
/// da' o `produto`: o meio centavo que o `cheio` arredondou encolhe na mesma proporcao.
fn unitario(preco: i64, cheio: i64, produto: i64) -> String {
    let cheio = i128::from(cheio.max(1));
    // reais x 10^10 = centavos x 10^8
    let v = (i128::from(preco) * i128::from(produto) * 200_000_000 + cheio) / (2 * cheio);
    let texto = format!("{}.{:010}", v / 10_000_000_000, v % 10_000_000_000);
    let sobra = texto.len() - texto.trim_end_matches('0').len();
    texto[..texto.len() - sobra.min(8)].to_string()
}

fn dia(c: &ContextoNfe) -> String {
    c.hoje.format("%Y-%m-%d").to_string()
}

/// O que sai da base: o ICMS destacado, o DIFAL com o FCP e, no periodo de testes, o PIS e a COFINS.
fn fora_da_base(
    d: &DadosNfe,
    i: &ItemNfe,
    c: &ContextoNfe,
    regime: Option<RegimePisCofins>,
    venda: i64,
) -> i64 {
    let ano = ano_da_reforma_em(c.hoje);
    let mut fora = 0;
    if ano <= ANO_FIM_ICMS {
        fora += nfe_seletivo::icms_destacado(i, c, venda) + nfe_difal::centavos(d, i, c, venda);
    }
    if ano == 2026 {
        let (pis, cofins) = pis_cofins_centavos(i, venda, c, regime);
        fora += pis + cofins;
    }
    fora
}

fn entrada(
    d: &DadosNfe,
    i: &ItemNfe,
    c: &ContextoNfe,
    regime: Option<RegimePisCofins>,
    doc: Documento,
    venda: i64,
    ajuste: AjusteTolerancia,
) -> EntradaItem {
    let class = i
        .class_trib_efetiva()
        .unwrap_or_else(|| i.class_trib.trim().to_string());
    // o Imposto Seletivo cobrado integra a base do IBS e da CBS (Constituicao, art. 153, par. 6o, IV)
    let base = venda + nfe_seletivo::cobrado(i, c, doc) - fora_da_base(d, i, c, regime, venda);
    EntradaItem {
        // CALADO-OK: a classificacao curta demais e' pendencia do produto (`problema`)
        cst: class.get(..3).unwrap_or_default().to_string(),
        cclass_trib: class,
        vbc: decimal(base),
        data: dia(c),
        ajuste_tolerancia: ajuste,
        ..EntradaItem::default()
    }
}

fn calculo(
    d: &DadosNfe,
    i: &ItemNfe,
    c: &ContextoNfe,
    regime: Option<RegimePisCofins>,
    doc: Documento,
    venda: i64,
    ajuste: AjusteTolerancia,
) -> Result<ItemIbsCbs, ErroReforma> {
    ibscbs_do_item(&entrada(d, i, c, regime, doc, venda, ajuste))
}

/// O grupo `ibscbs` do pedido (a biblioteca refaz a conta); `None` para quem nao o leva.
pub(super) fn grupo_json(
    d: &DadosNfe,
    i: &ItemNfe,
    c: &ContextoNfe,
    regime: Option<RegimePisCofins>,
    doc: Documento,
    v: &Valores,
) -> Option<Value> {
    if !leva_o_grupo(c) {
        return None;
    }
    // o CST e' o comeco da classificacao
    let g = entrada(d, i, c, regime, doc, v.venda(), v.ajuste);
    let mut m = Map::new();
    m.insert("cst".into(), json!(g.cst));
    m.insert("cclass_trib".into(), json!(g.cclass_trib));
    m.insert("vbc".into(), json!(g.vbc));
    m.insert("data".into(), json!(g.data));
    if v.ajuste != AjusteTolerancia::default() {
        let centavos: Map<String, Value> = [
            ("ibs_uf", v.ajuste.ibs_uf),
            ("ibs_mun", v.ajuste.ibs_mun),
            ("cbs", v.ajuste.cbs),
        ]
        .into_iter()
        .filter(|(_, a)| *a > 0)
        .map(|(k, a)| (k.to_string(), json!(decimal(a))))
        .collect();
        m.insert("ajuste_tolerancia".into(), Value::Object(centavos));
    }
    Some(Value::Object(m))
}

/// A CBS e o IBS que somam por fora no total da Nova NF-e, em centavos: zero ate' a vespera do inicio da cobranca.
pub(super) fn cobrado(d: &DadosNfe, c: &ContextoNfe) -> i64 {
    if !leva_o_grupo(c) || c.hoje < inicio_cobranca() {
        return 0;
    }
    let regime = c.regime_pis_efetivo(d);
    (d.itens.iter())
        .filter(|i| i.produto_centavos().is_some())
        .map(|i| {
            let venda = Valores::digitados(i).venda();
            let ajuste = AjusteTolerancia::default();
            // CALADO-OK: o item que nao fecha a conta e' pendencia do produto, e a nota nao sai
            calculo(d, i, c, regime, Documento::Nfe, venda, ajuste)
                .map_or(0, |it| tributos_do_item(&it))
        })
        .sum()
}

/// O que falta no IBS/CBS do produto: (o que esta' errado, o que fazer). `c` e' o do dia da emissao.
pub(super) fn problema(
    d: &DadosNfe,
    i: &ItemNfe,
    nome: &str,
    c: &ContextoNfe,
    doc: Documento,
) -> Option<(String, String)> {
    if !leva_o_grupo(c) {
        return None;
    }
    let Some(class) = i.class_trib_efetiva() else {
        return Some((
            format!("A classificação do IBS/CBS de {nome} não serve."),
            "Clique em \"Buscar classificação\" no produto e escolha o caso, ou digite 000001 (tributação integral)."
                .into(),
        ));
    };
    // sem o preco e a quantidade, ou com o desconto maior que o produto, a pendencia e' a deles
    if i.liquido_centavos().is_none_or(|l| l < 0) {
        return None;
    }
    let regime = c.regime_pis_efetivo(d);
    let conta = valores(d, i, c, regime, doc)
        .and_then(|v| calculo(d, i, c, regime, doc, v.venda(), v.ajuste));
    conta.err().map(|e| {
        let venda = Valores::digitados(i).venda();
        if fora_da_base(d, i, c, regime, venda) > venda + nfe_seletivo::cobrado(i, c, doc) {
            return (
                format!("O ICMS, o PIS e a COFINS de {nome} passam do valor da venda."),
                "Confira a alíquota do ICMS do produto.".into(),
            );
        }
        if e.regra == SEM_FECHAR {
            return (
                format!("O preço de {nome} não fecha no centavo com o IBS/CBS."),
                "Mude o preço ou o desconto em 1 centavo.".into(),
            );
        }
        (
            format!("O programa não sabe calcular o IBS/CBS de {nome} com a classificação {class}."),
            "Confira a classificação do produto em \"Buscar classificação\". Se ela pede dados que esta tela não tem (diferimento, combustível), a nota sai pelo pedido em JSON (linha de comando ou API)."
                .into(),
        )
    })
}

/// O cadastro nao se leu, e o produto da posicao devolvida esta' sem a classificacao: a do cadastro pode ser outra, e a nota
/// sairia com a tributacao integral. (o que esta' errado, o que fazer).
pub fn sem_o_cadastro(itens: &[ItemNfe], c: &ContextoNfe) -> Option<(usize, String, String)> {
    if !leva_o_grupo(c) {
        return None;
    }
    let n = itens.iter().position(|i| i.class_trib.trim().is_empty())?;
    Some((
        n,
        "O cadastro de produtos não se lê agora, e a classificação do IBS/CBS vem dele.".into(),
        "Abra Produtos para ver o problema e volte a esta tela.".into(),
    ))
}

/// O que falta no IBS/CBS do produto da Nova NF-e.
pub(super) fn pendencias_do_item(
    d: &DadosNfe,
    i: &ItemNfe,
    n: usize,
    nome: &str,
    c: &ContextoNfe,
) -> Option<PendenciaNfe> {
    problema(d, i, nome, c, Documento::Nfe)
        .map(|(m, como)| PendenciaNfe::nova(PassoNfe::OQueVendeu, m, como).do_item(n))
}

#[cfg(test)]
mod testes;
