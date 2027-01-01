// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A NFC-e emitida sem internet que a SEFAZ recusou volta ao caixa para ser corrigida: o cupom se remonta do XML guardado, com
//! os dados fiscais do cadastro de produtos de HOJE (e' la' que se corrige o NCM, o CFOP ou o ICMS), e sai de novo com a
//! mesma chave. O preco, a quantidade, o desconto, o CPF e os pagamentos sao os da venda feita: a correcao nao muda o valor
//! nem o consumidor (Ajuste SINIEF 19/16, clausula 11, par. 1, III, a), e a aplicacao confere os dois antes de enviar
//! (`rustnf_app::nfce`). Sem janela.

use chrono::{Months, NaiveDate};
use rustnf::nfe::modelo::{FormaPagamento as PagamentoLido, Participante};
use rustnf::nfe::{Decimal, Item, Nfe};
use rustnf_app::notas::nfe::Registro;
use serde::{Deserialize, Serialize};

use super::mascara::{centavos_para_dinheiro, dinheiro_para_centavos, so_digitos};
use super::nfce_caixa::{item_do_produto, Cupom, PagamentoCupom};
use super::nfe_fiscal::Pagamento;
use super::nfe_ibscbs::{leva_o_grupo, valores};
use super::nfe_modelo::{dinheiro_exato, item_do_xml, texto_de_homologacao};
use super::nfe_nova::{milesimos_do_decimal, ContextoNfe, DadosNfe, ItemNfe};
use super::nfe_pedido::SEM_CODIGO;
use super::nfe_produtos::Produto;
use super::nfe_seletivo::Documento;

/// A nota que o cupom corrige, em vez de ser uma venda nova. Vai no rascunho com o cupom.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Correcao {
    /// A chave da nota recusada: a aplicacao so' corrige ela.
    pub chave: String,
    /// A serie da nota recusada.
    pub serie: String,
    /// O numero dela.
    pub numero: u64,
    /// O que a SEFAZ apontou.
    pub recusa: String,
    /// O dia da venda, que a correcao nao muda (`AAAA-MM-DD`); vazio no rascunho gravado antes deste campo.
    #[serde(default)]
    pub emissao: String,
}

impl Correcao {
    /// O dia da venda. O rascunho gravado sem ele diz o mes pela chave da nota (`AAMM`): vale o ultimo dia desse mes que ja'
    /// passou.
    #[must_use]
    pub fn dia(&self, hoje: NaiveDate) -> NaiveDate {
        let do_mes = || {
            let (ano, mes) = (self.chave.get(2..4)?, self.chave.get(4..6)?);
            let primeiro =
                NaiveDate::parse_from_str(&format!("20{ano}-{mes}-01"), "%Y-%m-%d").ok()?;
            let ultimo = primeiro.checked_add_months(Months::new(1))?.pred_opt()?;
            Some(ultimo.min(hoje))
        };
        NaiveDate::parse_from_str(&self.emissao, "%Y-%m-%d")
            .ok()
            .or_else(do_mes)
            .unwrap_or(hoje)
    }

    /// O aviso que fica sobre o cupom enquanto a correcao esta aberta.
    #[must_use]
    pub fn aviso(&self) -> String {
        format!(
            "Corrigindo a NFC-e nº {} (série {}), que a SEFAZ recusou: {}. Corrija o que ela apontou (o NCM, o CFOP e o código do ICMS ficam em Produtos) e emita: a nota sai com a mesma chave. O valor da venda e do ICMS e o CPF não mudam. Depois de autorizada, entregue o cupom novo ao cliente.",
            self.numero,
            self.serie,
            self.recusa.trim_end_matches('.')
        )
    }
}

/// O cupom de volta, a partir do XML guardado `n` e da linha dele no indice; os avisos dizem o que conferir a mao. `c` e' a
/// empresa da configuracao de hoje.
///
/// # Errors
///
/// O texto da tela, se o caixa nao consegue refazer a venda igual (pagamento que ele nao emite, ou numero que nao se le).
pub fn cupom_da_recusada(
    n: &Nfe,
    registro: &Registro,
    produtos: &[Produto],
    c: &ContextoNfe,
) -> Result<(Cupom, Vec<String>), String> {
    if n.dest.as_ref().is_some_and(|d| !so_o_cpf(d)) {
        return Err("Esta nota identifica o consumidor com dados que o Caixa não emite (CNPJ, nome ou endereço): corrija-a por onde ela foi emitida (linha de comando ou API), com o mesmo número e a mesma série.".into());
    }
    let pagamentos = n
        .pagamentos
        .iter()
        .map(pagamento_do_caixa)
        .collect::<Result<Vec<_>, _>>()?;
    let numero = registro
        .numero
        .trim()
        .parse()
        .map_err(|_| "O número desta nota não se lê: não há como corrigi-la.".to_string())?;
    let corrige = Correcao {
        chave: registro.chave.clone(),
        serie: registro.serie.clone(),
        numero,
        recusa: registro.recusa.clone(),
        emissao: registro.emissao.chars().take(10).collect(),
    };
    let c = &ContextoNfe {
        hoje: corrige.dia(c.hoje),
        ..c.clone()
    };
    let mut avisos = Vec::new();
    let mut desconto = 0;
    // do inicio da cobranca em diante o IBS e a CBS somam por fora do preco da nota, e o cupom guarda o da etiqueta
    let por_fora = (n.total.valor_total_com_tributos).is_some_and(|t| t != n.total.v("vNF"));
    let itens: Vec<ItemNfe> = n
        .itens
        .iter()
        .map(|it| {
            let mut do_xml = item_do_xml(it, matches!(c.crt, 1 | 4), &mut Vec::new());
            do_xml.cfop = Some(it.cfop.clone()).filter(|c| !c.is_empty());
            // o texto que a nota leva quando o item nao tem codigo: nao e' o codigo de produto nenhum
            let sem_codigo = matches!(it.codigo.trim(), "" | SEM_CODIGO);
            if sem_codigo {
                do_xml.codigo.clear();
            }
            let do_cadastro = produtos
                .iter()
                .find(|p| !sem_codigo && p.codigo.trim() == it.codigo.trim());
            if por_fora {
                let base = do_cadastro.map_or_else(|| do_xml.clone(), item_do_produto);
                let base = ItemNfe {
                    quantidade: do_xml.quantidade.clone(),
                    ..base
                };
                if let Some((valor, desc)) = da_etiqueta(it, do_cadastro, &base, c) {
                    do_xml.valor = centavos_para_dinheiro(valor);
                    do_xml.desconto = centavos_para_dinheiro(desc);
                } else {
                    // o preco e o desconto da nota nao sao os que o cliente viu: a pessoa os digita
                    do_xml.valor.clear();
                    do_xml.desconto.clear();
                }
            }
            // o desconto do cupom foi rateado entre os itens: volta inteiro para o campo do cupom
            // CALADO-OK: item sem desconto = 0; o que nao se lesse mudaria o total, e a aplicacao recusa dizendo os dois valores
            desconto += dinheiro_para_centavos(&std::mem::take(&mut do_xml.desconto)).unwrap_or(0);
            if do_xml.valor.is_empty() {
                let e_o_desconto = match it.desconto {
                    Some(d) if por_fora && d != Decimal::ZERO => " e confira o desconto do cupom",
                    _ => "",
                };
                avisos.push(format!(
                    "Digite o preço de \"{}\"{e_o_desconto}: o da nota não volta em reais e centavos.",
                    it.descricao
                ));
            }
            match do_cadastro {
                Some(p) => ItemNfe {
                    quantidade: do_xml.quantidade,
                    valor: do_xml.valor,
                    ..item_do_produto(p)
                },
                None => {
                    let como = if sem_codigo {
                        "tire o item e ponha no cupom o produto cadastrado, com a mesma quantidade e o mesmo preço".to_string()
                    } else {
                        format!("cadastre o produto com o código {} e abra a correção de novo", it.codigo)
                    };
                    let padrao = if do_xml.class_trib.is_empty() && leva_o_grupo(c) {
                        "o PIS/Cofins é refeito pelo padrão e o IBS/CBS sai com a tributação integral (000001)"
                    } else {
                        "o PIS/Cofins é refeito pelo padrão"
                    };
                    avisos.push(format!(
                        "\"{}\" não está em Produtos: o NCM, o CFOP e o ICMS são os da nota recusada; o código de barras não vai, e {padrao}. Para mudá-los, {como}.",
                        it.descricao
                    ));
                    do_xml
                }
            }
        })
        .collect();
    if sem_o_grupo_e_muda(n, &itens, c) {
        avisos.insert(0, "Esta nota saiu sem o IBS e a CBS, e o preço que o cliente pagou já inclui os dois. Com eles, o valor da nota e o do ICMS mudam, e a correção não pode mudar o valor (Ajuste SINIEF 19/16, cláusula 11, § 1º, III, a): a emissão vai recusar. Fale com o contador antes de continuar.".into());
    }
    let cupom = Cupom {
        itens,
        desconto: if desconto > 0 {
            centavos_para_dinheiro(desconto)
        } else {
            String::new()
        },
        cpf: so_digitos(&registro.destinatario_documento, 11),
        pagamentos,
        // outra tentativa e' outra venda para a idempotencia: a chave da nota e' que e' a mesma
        venda: String::new(),
        corrige: Some(corrige),
    };
    Ok((cupom, avisos))
}

/// Algum item da nota saiu sem o grupo do IBS/CBS, com o preco da etiqueta inteiro, e o Caixa de agora tira o imposto desse
/// preco? O valor do item muda, e a aplicacao recusa a correcao. No periodo de testes, e na aliquota zero, nada sai do preco.
fn sem_o_grupo_e_muda(n: &Nfe, itens: &[ItemNfe], c: &ContextoNfe) -> bool {
    let d = DadosNfe::default();
    leva_o_grupo(c)
        && n.itens.iter().zip(itens).any(|(it, i)| {
            let na_nota = centavos(it.valor_produto);
            it.imposto.ibscbs.is_none()
                && i.produto_centavos() == na_nota
                // CALADO-OK: a conta que nao fecha e' pendencia do produto, que a tela mostra antes de emitir
                && valores(&d, i, c, c.regime_pis_efetivo(&d), Documento::Nfce)
                    .is_ok_and(|v| Some(v.produto) != na_nota)
        })
}

/// O valor de uma unidade e o desconto do item como o cliente os viu, em centavos, a partir da nota que leva os dois sem o
/// IBS e a CBS. O primeiro par que o Caixa transforma nos mesmos valores da nota (a correcao nao os muda), a comecar pelo preco do
/// cadastro; o desconto e' o que falta do preco ate' o que o cliente pagou. `base` e' o produto como vai no cupom. `None` quando
/// nenhum preco de 2 casas da'.
fn da_etiqueta(
    it: &Item,
    cadastro: Option<&Produto>,
    base: &ItemNfe,
    c: &ContextoNfe,
) -> Option<(i64, i64)> {
    let tributos = match &it.imposto.ibscbs {
        Some(g) => {
            centavos(Some(g.valor("gIBSCBS/vIBS")))? + centavos(Some(g.valor("gIBSCBS/gCBS/vCBS")))?
        }
        None => 0,
    };
    let produto = centavos(it.valor_produto)?;
    let desconto = it.desconto.map_or(Some(0), |d| centavos(Some(d)))?;
    // a nota leva 4 casas, e o Caixa vende em milesimos
    let q = it.quantidade?.to_string();
    let (inteira, fracao) = q.split_once('.').unwrap_or((&q, "0"));
    let q = format!("{inteira}.{}", fracao.trim_end_matches('0'));
    let q = milesimos_do_decimal(&q).filter(|q| *q > 0)?;
    let venda = produto - desconto;
    let pago = venda + tributos;
    // com desconto, o preco cheio tem o imposto na proporcao do pago, e o centavo de cada arredondamento
    let (cheio, folga) = match desconto {
        0 => (pago, 0),
        _ if venda <= 0 => return None,
        _ => {
            let n = i128::from(produto) * i128::from(pago) * 2 + i128::from(venda);
            (i64::try_from(n / (2 * i128::from(venda))).ok()?, 3)
        }
    };
    let total = |unitario: i64| Some(q.checked_mul(unitario)?.checked_add(500)? / 1000);
    let do_cadastro = cadastro.and_then(|p| dinheiro_para_centavos(&p.valor));
    let perto = || (0..=folga).flat_map(|d| [cheio + d, cheio - d]);
    // o unitario da nota tem 10 casas e guarda o preco da etiqueta, que o total arredondado do item perdeu (0,350 kg)
    let da_nota = perto().filter_map(|t| {
        let (n, d) = (
            decimos(it.valor_unitario?)? * i128::from(t),
            i128::from(produto),
        );
        // reais x 10^10 para centavos
        i64::try_from((n + d * 50_000_000) / (d * 100_000_000).max(1)).ok()
    });
    let calculados = perto()
        .filter_map(|t| Some((t.checked_mul(1000)? + q / 2) / q).filter(|u| total(*u) == Some(t)));
    let pares: Vec<(i64, i64)> = (do_cadastro.into_iter().chain(da_nota).chain(calculados))
        .filter_map(|u| Some((u, total(u)?)))
        .filter(|(u, t)| *u > 0 && *t >= pago && (t - cheio).abs() <= folga)
        .map(|(u, t)| (u, t - pago))
        .collect();
    let mesmos_valores = |(valor, desc): &&(i64, i64)| {
        let i = ItemNfe {
            valor: centavos_para_dinheiro(*valor),
            desconto: centavos_para_dinheiro(*desc),
            ..base.clone()
        };
        let d = DadosNfe::default();
        valores(&d, &i, c, c.regime_pis_efetivo(&d), Documento::Nfce)
            .is_ok_and(|v| (v.produto, v.desconto) == (produto, desconto))
    };
    // o produto que mudou de ICMS ou de classificacao muda a conta: vai o preco mais perto, e a emissao confere
    (pares.iter().find(mesmos_valores).or(pares.first())).copied()
}

/// O valor em reais x 10^10 (as casas do `vUnCom`).
fn decimos(v: Decimal) -> Option<i128> {
    let v = v.to_string();
    let (inteira, fracao) = v.split_once('.').unwrap_or((&v, ""));
    format!("{inteira}{:0<10}", fracao.get(..10).unwrap_or(fracao))
        .parse()
        .ok()
}

/// O consumidor da nota e' o que o caixa emite: o CPF, sem nome (o de homologacao e' o texto de teste) nem endereco.
fn so_o_cpf(d: &Participante) -> bool {
    d.documento.len() == 11
        && d.endereco.is_none()
        && d.email.is_empty()
        && (d.nome.is_empty() || texto_de_homologacao(&d.nome))
}

/// O pagamento da nota no caixa. O que o caixa nao emite igual (vale, credito da loja, os dados da autorizacao do cartao)
/// nao vira outro meio: a nota emitida por outro caminho se corrige por ele.
fn pagamento_do_caixa(p: &PagamentoLido) -> Result<PagamentoCupom, String> {
    let forma = Pagamento::do_xml(&p.meio, &p.indicador);
    let mesmo = forma.t_pag() == p.meio.trim()
        && (p.indicador.is_empty() || p.indicador == forma.ind_pag().to_string())
        && p.data.is_none()
        && p.cnpj_pagamento.is_empty()
        && p.cartao.iter().all(|(k, v)| k == "tpIntegra" && v == "2");
    match centavos(p.valor) {
        Some(centavos) if mesmo => Ok(PagamentoCupom { forma, centavos }),
        _ => Err(format!(
            "Esta nota tem um pagamento que o Caixa não emite (meio {}): corrija-a por onde ela foi emitida (linha de comando ou API), com o mesmo número e a mesma série.",
            p.meio
        )),
    }
}

fn centavos(v: Option<Decimal>) -> Option<i64> {
    dinheiro_para_centavos(&dinheiro_exato(v)?)
}

#[cfg(test)]
mod testes;
