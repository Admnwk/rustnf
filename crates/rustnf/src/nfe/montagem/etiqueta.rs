// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O item vendido pelo preco da etiqueta (`itens[].preco_etiqueta` do pedido) e o troco automatico (`troco` "auto").
//!
//! O preco da etiqueta ja' tem o IBS e a CBS (NT 2026.012, secao 4.1), e o `vProd` vai sem eles. Aqui o item do pedido vira o
//! item que a montagem ja' conhece: `valor_unitario`, `valor_produto`, `desconto`, a base e o centavo do IBS/CBS e, no ICMS
//! tributado, a base e o valor dele. A conta e' a de [`crate::reforma::preco_final`]. O que ela nao sabe fazer e' recusado com
//! o nome do campo: um preco quase certo na nota e' pior que a recusa.

use serde_json::{json, Value};

use crate::reforma::calculo::{AjusteTolerancia, ItemIbsCbs};
use crate::reforma::calendario::{ano_da_reforma, ANO_TESTES};
use crate::reforma::preco_final::{sem_tributos, unitario_sem_tributos};
use crate::reforma::ErroReforma;

use super::formato::*;
use super::json::{opt_obj, s_, s_num};
use super::modelo::Nota;

const CAMPO: &str = "preco_etiqueta";

/// Ultimo ano do ICMS (EC 132/2023, art. 129 do ADCT): ate' la' ele sai da base do IBS e da CBS.
const ANO_FIM_ICMS: i32 = 2032;

/// O que o preco da etiqueta decide, e por isso nao pode vir junto.
const DECIDIDOS: [&str; 5] = [
    "valor_unitario",
    "valor_produto",
    "valor_unitario_trib",
    "valor_unitario_liquido",
    "valor_produto_liquido",
];

/// Parcelas que entram no preco ou na base por fora desta conta.
const FORA_DA_CONTA: [&str; 7] = [
    "frete",
    "seguro",
    "outros",
    "ipi",
    "seletivo",
    "icms_uf_dest",
    "combustivel",
];

/// CST e CSOSN sem ICMS destacado: nada sai da base.
const SEM_DESTAQUE: [&str; 10] = [
    "40", "41", "50", "60", "102", "103", "300", "400", "500", "61",
];

fn tem(o: &Value, k: &str) -> bool {
    !matches!(o.get(k), None | Some(Value::Null)) && o[k].as_str() != Some("")
}

/// CST do PIS e da COFINS sem valor na nota (`PISNT`, `COFINSNT`).
const PIS_NAO_TRIBUTADO: [&str; 6] = ["04", "05", "06", "07", "08", "09"];

/// O PIS e a COFINS do item, que saem da base no periodo de testes (o preco ainda e' o `vProd`, e quem pede ja' os calculou).
fn contribuicoes(it: &Value, k: &str) -> Res<i64> {
    ["pis", "cofins"].iter().try_fold(0, |soma, nome| {
        let Some(o) = opt_obj(it, nome) else {
            return Ok(soma);
        };
        let valor = pedido_em_centavos(&s_num(o, "valor", nome)?, nome)?;
        // CALADO-OK: sem o CST, a montagem recusa o grupo
        let cst = s_(o, "cst").unwrap_or_default();
        if valor != 0 && PIS_NAO_TRIBUTADO.contains(&cst.trim()) {
            return Err(erro(
                format!("{k}: tire {nome}.valor: o CST {} nao leva valor na nota, e ele mudaria a base do IBS e da CBS", cst.trim()),
                CAMPO,
            ));
        }
        Ok(soma + valor)
    })
}

/// Centavos de um valor ja' arredondado.
fn centavos(v: Dec, campo: &str) -> Res<i64> {
    v.fixo(2)
        .replace('.', "")
        .parse()
        .map_err(|_| erro(format!("{campo}: valor fora do leiaute"), campo))
}

/// Um valor em reais do pedido, em centavos: negativo ou com mais de duas casas e' recusado, como na montagem.
fn pedido_em_centavos(v: &Option<String>, campo: &str) -> Res<i64> {
    let v = dec(v, campo)?;
    num(v, 2, campo)?;
    centavos(v, campo)
}

fn texto(v: i64) -> Value {
    json!(Dec::centavos(v).fixo(2))
}

/// A aliquota do ICMS que o item destaca: `None` = nenhum.
struct IcmsDaEtiqueta {
    aliquota: Dec,
    /// O que sobra da base depois da reducao, em percentual.
    base: Dec,
}

impl IcmsDaEtiqueta {
    fn ler(it: &Value, k: &str) -> Res<Option<Self>> {
        let Some(ic) = opt_obj(it, "icms") else {
            return Ok(None);
        };
        // CALADO-OK: o item sem o codigo do ICMS e' recusado pelo nome, aqui ou na montagem
        let codigo = s_(ic, "codigo").unwrap_or_default();
        let codigo = codigo.trim();
        // o que nao e' 0 nem 1 a montagem recusa
        if ic.get("ind_deduz_deson").and_then(Value::as_i64) == Some(1) {
            return Err(erro(
                format!("{k}: {CAMPO} nao faz a conta com icms.ind_deduz_deson: a desoneracao sairia do que o cliente paga"),
                CAMPO,
            ));
        }
        if SEM_DESTAQUE.contains(&codigo) {
            return Ok(None);
        }
        if !matches!(codigo, "00" | "20") {
            return Err(erro(
                format!("{k}: {CAMPO} nao faz a conta do ICMS {codigo}: informe valor_unitario e os valores do imposto"),
                CAMPO,
            ));
        }
        for campo in ["vbc", "v_icms", "p_fcp", "vbc_fcp", "v_fcp", "v_icms_deson"] {
            if tem(ic, campo) {
                return Err(erro(
                    format!("{k}: tire icms.{campo}: com {CAMPO} o programa calcula a base e o ICMS por p_icms (sem FCP nem desoneracao)"),
                    CAMPO,
                ));
            }
        }
        let aliquota = dec(&s_num(ic, "p_icms", "pICMS")?, "pICMS")?;
        if aliquota.eh_zero() {
            return Err(erro(
                format!("{k}: {CAMPO} precisa de icms.p_icms no ICMS {codigo}"),
                CAMPO,
            ));
        }
        let reducao = dec(&s_num(ic, "p_red_bc", "pRedBC")?, "pRedBC")?;
        // o CST 00 nao tem `pRedBC` na nota: a base sairia menor sem ninguem ver por que
        if codigo == "00" && !reducao.eh_zero() {
            return Err(erro(
                format!(
                    "{k}: icms.p_red_bc nao existe no ICMS 00: use o codigo 20, ou tire a reducao"
                ),
                CAMPO,
            ));
        }
        if reducao.negativo() || reducao.maior(Dec::de_int(100)) {
            return Err(erro(format!("{k}: icms.p_red_bc vai de 0 a 100"), "pRedBC"));
        }
        Ok(Some(Self {
            aliquota,
            base: Dec::de_int(100).menos(reducao),
        }))
    }

    /// A base e o ICMS da venda, em centavos.
    fn da_venda(&self, venda: i64) -> Res<(i64, i64)> {
        let por_cento = |v: i64, p: Dec| {
            // centavos x percentual = centesimos de centavo: a divisao por 100 e' o deslocamento de 2 casas
            centavos(
                Dec::centavos(v).vezes(p).vezes(Dec::centavos(1)).arred(2),
                "vICMS",
            )
        };
        let base = por_cento(venda, self.base)?;
        Ok((base, por_cento(base, self.aliquota)?))
    }
}

/// O que sai da venda para dar a base do IBS e da CBS de um item, no regime do ano da nota.
struct ForaDaBase {
    icms: Option<IcmsDaEtiqueta>,
    contribuicoes: i64,
}

impl ForaDaBase {
    fn ler(it: &Value, icms: Option<IcmsDaEtiqueta>, ano: i32, k: &str) -> Res<Self> {
        Ok(Self {
            icms: icms.filter(|_| ano <= ANO_FIM_ICMS),
            contribuicoes: if ano == ANO_TESTES {
                contribuicoes(it, k)?
            } else {
                0
            },
        })
    }

    /// O `ibscbs` do pedido com a base desta venda e o centavo que fecha o preco.
    fn grupo(&self, g: &Value, venda: i64, a: AjusteTolerancia) -> Res<Value> {
        let do_icms = match &self.icms {
            Some(i) => i.da_venda(venda)?.1,
            None => 0,
        };
        let mut novo = g.clone();
        novo["vbc"] = texto(venda - do_icms - self.contribuicoes);
        if a != AjusteTolerancia::default() {
            novo["ajuste_tolerancia"] = json!({
                "ibs_uf": texto(a.ibs_uf), "ibs_mun": texto(a.ibs_mun), "cbs": texto(a.cbs),
            });
        }
        Ok(novo)
    }
}

/// A quantidade e os valores da etiqueta, em centavos.
struct Etiqueta {
    preco: Dec,
    cheio: i64,
    desconto: i64,
}

impl Etiqueta {
    fn ler(it: &Value, k: &str) -> Res<Self> {
        for campo in DECIDIDOS {
            if tem(it, campo) {
                return Err(erro(
                    format!("{k}: informe {CAMPO} ou {campo}, nao os dois"),
                    CAMPO,
                ));
            }
        }
        for campo in FORA_DA_CONTA {
            if tem(it, campo) {
                return Err(erro(
                    format!("{k}: {CAMPO} nao faz a conta com {campo}: informe valor_unitario e os valores do imposto"),
                    CAMPO,
                ));
            }
        }
        let preco = dec(&s_num(it, CAMPO, CAMPO)?, CAMPO)?;
        num(preco, 10, CAMPO)?;
        let quantidade = dec(&s_num(it, "quantidade", "qCom")?, "qCom")?;
        // o texto so' com espacos vale zero na leitura: o item sairia de graca
        if preco.cmp_zero().is_le() || quantidade.cmp_zero().is_le() {
            return Err(erro(
                format!("{k}: {CAMPO} e a quantidade tem de ser maiores que zero"),
                CAMPO,
            ));
        }
        // o valor da unidade tributavel e' o da etiqueta por outra conta, que o pedido nao pode mandar junto (`DECIDIDOS`)
        if tem(it, "quantidade_trib") {
            let trib = dec(&s_num(it, "quantidade_trib", "qTrib")?, "qTrib")?;
            if trib.maior(quantidade) || quantidade.maior(trib) {
                return Err(erro(
                    format!("{k}: {CAMPO} nao faz a conta com quantidade_trib diferente de quantidade: informe valor_unitario e valor_unitario_trib"),
                    CAMPO,
                ));
            }
        }
        let cheio = centavos(quantidade.vezes(preco).arred(2), CAMPO)?;
        let desconto = pedido_em_centavos(&s_num(it, "desconto", "vDesc")?, "vDesc")?;
        if desconto > cheio {
            return Err(erro(
                format!("{k}: o desconto nao pode passar do preco da etiqueta"),
                "vDesc",
            ));
        }
        Ok(Self {
            preco,
            cheio,
            desconto,
        })
    }

    /// O `vUnCom` para este `vProd`.
    fn unitario(&self, produto: i64, k: &str) -> Res<String> {
        if produto == self.cheio {
            return num(self.preco, 10, "vUnCom");
        }
        unitario_sem_tributos(&self.preco.fixo(10), self.cheio, produto)
            .ok_or_else(|| erro(format!("{k}: {CAMPO}: valor fora do leiaute"), CAMPO))
    }
}

/// O item com o preco da etiqueta desfeito em valores; `None` se o item nao o usa. `calcular` faz o IBS/CBS do objeto `ibscbs`
/// dado, com o contexto da nota.
pub(super) fn desfazer(
    it: &Value,
    k: &str,
    calcular: &dyn Fn(&Value) -> Result<ItemIbsCbs, ErroReforma>,
) -> Res<Option<Value>> {
    if !tem(it, CAMPO) {
        return Ok(None);
    }
    let e = Etiqueta::ler(it, k)?;
    let pago_na_loja = e.cheio - e.desconto;
    let mut novo = it.clone();
    let (mut produto, mut venda) = (e.cheio, pago_na_loja);
    if let Some(g) = opt_obj(it, "ibscbs") {
        for campo in ["vbc", "ajuste_tolerancia", "compra_gov", "red_bc", "mono"] {
            if tem(g, campo) {
                return Err(erro(
                    format!("{k}: tire ibscbs.{campo}: {CAMPO} nao faz a conta com ele"),
                    CAMPO,
                ));
            }
        }
        let da_reforma = |e: ErroReforma| erro(format!("{k}: {e}"), CAMPO);
        // CALADO-OK: sem data, a conta do calendario recusa dizendo o formato
        let data = s_(g, "data").unwrap_or_default();
        let ano = ano_da_reforma(&data).map_err(da_reforma)?;
        let fora = ForaDaBase::ler(it, IcmsDaEtiqueta::ler(it, k)?, ano, k)?;
        let conta = |venda: i64, ajuste: AjusteTolerancia| {
            let grupo = fora
                .grupo(g, venda, ajuste)
                .map_err(|e| ErroReforma::novo(e.to_string(), CAMPO))?;
            calcular(&grupo)
        };
        let pago = sem_tributos(pago_na_loja, &data, &conta).map_err(da_reforma)?;
        venda = pago.valor;
        // o desconto da etiqueta tambem leva o imposto: sem ele, e' a diferenca entre o preco cheio e o pago
        produto = if e.desconto == 0 {
            venda
        } else {
            sem_tributos(e.cheio, &data, &conta)
                .map_err(da_reforma)?
                .valor
        };
        novo["ibscbs"] = fora.grupo(g, venda, pago.ajuste)?;
    }
    if let Some(i) = IcmsDaEtiqueta::ler(it, k)? {
        let (vbc, v_icms) = i.da_venda(venda)?;
        novo["icms"]["vbc"] = texto(vbc);
        novo["icms"]["v_icms"] = texto(v_icms);
    }
    novo["valor_unitario"] = json!(e.unitario(produto, k)?);
    novo["valor_produto"] = texto(produto);
    if e.desconto > 0 {
        novo["desconto"] = texto(produto - venda);
    }
    if let Some(o) = novo.as_object_mut() {
        o.remove(CAMPO);
    }
    Ok(Some(novo))
}

/// `troco: "auto"`: o que os pagamentos passam do total da nota (`vNFTot`, ou `vNF` antes da cobranca). So' o dinheiro
/// (`tPag` 01) da' troco: cartao ou PIX acima do total e' valor digitado errado, e recusa. `None` = nao ha' troco, ou a nota
/// nao monta, e a conferencia diz por que.
pub(super) fn troco(n: &Nota) -> Res<Option<String>> {
    // CALADO-OK: quem montar ou conferir a nota recebe este mesmo erro
    let Ok(m) = super::montar_interno(n, false) else {
        return Ok(None);
    };
    let total = m.totais.get("vNFTot").or_else(|| m.totais.get("vNF"));
    let total = dec(&total.cloned(), "vNF")?;
    let (mut pago, mut dinheiro) = (Dec::ZERO, Dec::ZERO);
    for p in &n.pagamentos {
        let valor = Dec::parse(&p.valor, "vPag")?;
        pago = pago.mais(valor);
        if matches!(p.t_pag.trim(), "01" | "1") {
            dinheiro = dinheiro.mais(valor);
        }
    }
    let troco = pago.menos(total);
    if troco.negativo() || troco.eh_zero() {
        return Ok(None);
    }
    if troco.maior(dinheiro) {
        return Err(erro(
            format!(
                "troco auto: os pagamentos passam R$ {} do total, e so' o dinheiro (t_pag 01) da' troco: confira os valores",
                troco.fixo(2)
            ),
            "vTroco",
        ));
    }
    Ok(Some(troco.fixo(2)))
}
