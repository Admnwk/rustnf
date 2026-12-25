// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! IBS/CBS do ITEM de mercadoria (grupo `IBSCBS` da NF-e) e o total (`IBSCBSTot`, `vNFTot`).
//!
//! Formulas da NT 2025.002: `pAliqEfet` = p x (1 - pRedAliq/100) com 4 casas (UB28-10); `vDif` = vBC x pEfet x pDif
//! (UB23-10); `vIBSUF`, `vIBSMun` e `vCBS` = (vBC - vRedBC) x pEfet - vDif - vDevTrib (UB35-10, UB54-10 e UB67-10 da
//! v1.60; o `vRedBC` do `gRedBC` so' existe na venda e na revenda de bem de capital usado); `vIBS` =
//! vIBSUF + vIBSMun - vCredPres, se o credito presumido deduz (UB54a-10); na tributacao regular a aliquota do item e' zero
//! (excecao 1 da UB18-10) e o `gTribRegular` leva a aliquota regular (UB72-10); `vTotIBSMonoItem` = vIBSMono +
//! vIBSMonoReten (UB105a-10 e UB105b-10). O total e' a soma dos itens (W35-10 a W59g-10) e cada grupo do total so' sai
//! com valor maior que zero. A ordem das tags e' a do XSD PL_010h (`TCIBS_NFe`, `TTribNFe`, `TMonofasia`).
//!
//! O Simples Nacional (NT 2026.005) leva o `gTribSN` com os valores prontos do chamador; no Simples sem regime regular
//! o item NAO leva o `gIBSCBS` (veja [`EntradaItem::sem_g_ibscbs`]). Compra governamental leva o `gTribCompraGov` com a
//! composicao informada: o calculo do art. 473 da LC 214/2025 nao e' feito aqui.

use super::aliquotas::{self, Aliquotas};
use super::calendario;
use super::tabela;
use super::{cabe, div_arred, escala, fmt2, fmt4, ErroReforma, Resultado};

mod entrada;
mod especiais;
mod mono;
mod total;

pub use entrada::{
    AjusteCompet, AjusteTolerancia, AliqInformada, CredPres, CredPresTrib, CredPresZfm,
    EntradaItem, Mono, MonoSub, MonoTrib, PDif, PValor, ParTxt, RedBc, TribRegular, TribSn,
};
use especiais::{
    compra_gov_de, cred_pres_do_item, cred_pres_sem_g_ibscbs, sem_g_ibscbs, trib_regular, trib_sn,
    TOL_COMPRA_GOV,
};
pub use especiais::{TribCompraGov, AVISO_SEM_DEC_PAG};
use mono::mono;
pub use mono::regra_mono;
pub use total::{totalizar, vnftot, TotalIbsCbs};

/// No da arvore de tags: folha (tag, texto) ou grupo (tag, filhos).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum No {
    Folha(String, String),
    Grupo(String, Vec<No>),
}

pub(crate) fn f(t: &str, v: String) -> No {
    No::Folha(t.into(), v)
}

pub(crate) fn g(t: &str, v: Vec<No>) -> No {
    No::Grupo(t.into(), v)
}

pub(crate) fn achatar(nos: &[No], prefixo: &str, out: &mut Vec<(String, String)>) {
    for n in nos {
        match n {
            No::Folha(t, v) => out.push((format!("{prefixo}{t}"), v.clone())),
            No::Grupo(t, filhos) => achatar(filhos, &format!("{prefixo}{t}/"), out),
        }
    }
}

pub(crate) fn xml(nos: &[No], out: &mut String) {
    for n in nos {
        match n {
            // os valores ja' sairam conferidos; o escape fica de guarda para texto que escape da conferencia
            No::Folha(t, v) => out.push_str(&format!(
                "<{t}>{}</{t}>",
                v.replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
            )),
            No::Grupo(t, filhos) => {
                out.push_str(&format!("<{t}>"));
                xml(filhos, out);
                out.push_str(&format!("</{t}>"));
            }
        }
    }
}

/// IBS UF, IBS municipal ou CBS do item (centavos e x10000).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Esfera {
    pub p: i64,
    pub p_red: i64,
    pub p_efet: i64,
    pub tem_red: bool,
    pub p_dif: i64,
    pub v_dif: i64,
    pub p_dev: i64,
    pub v_dev: i64,
    pub v: i64,
}

/// Totais da monofasia do item (centavos).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MonoTot {
    pub v_ibs_mono: i64,
    pub v_cbs_mono: i64,
    pub v_ibs_mono_reten: i64,
    pub v_cbs_mono_reten: i64,
    pub v_ibs_mono_ret: i64,
    pub v_cbs_mono_ret: i64,
    pub vtot_ibs: i64,
    pub vtot_cbs: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemIbsCbs {
    pub cst: String,
    pub cclass_trib: String,
    pub grupo: Option<&'static str>,
    /// Ano de regime da reforma ([`super::calendario::ano_da_reforma`]): 2026 tambem no periodo de testes estendido.
    pub ano: i32,
    pub vbc: i64,
    pub ibs_uf: Esfera,
    pub ibs_mun: Esfera,
    pub cbs: Esfera,
    pub v_ibs: i64,
    pub v_cbs: i64,
    pub v_cred_pres_ibs: i64,
    pub v_cred_pres_cbs: i64,
    pub v_cred_pres_cond_sus_ibs: i64,
    pub v_cred_pres_cond_sus_cbs: i64,
    pub v_estorno_ibs: i64,
    pub v_estorno_cbs: i64,
    /// `gEstornoCred/dPerda` (UB118a, schema PL_010i): a data da perda, AAAA-MM-DD; None = tag ausente.
    pub d_perda: Option<String>,
    /// gTribSN (NT 2026.005 UB115a); `tem_ibs_sn` = veio o gIBSSN (0-1 no XSD TTribSN; o gCBSSN e' 1-1).
    pub tem_trib_sn: bool,
    pub tem_ibs_sn: bool,
    pub v_ibs_sn: i64,
    pub v_cbs_sn: i64,
    pub mono: MonoTot,
    /// gCompraGov/pRedutor usado no pAliqEfet (x10000); None = sem compra governamental.
    pub p_redutor: Option<i64>,
    /// gCompraGov/tpEnteGov com que o item foi calculado (art. 473 em 2027-2028); None = sem o `tp_ente`.
    pub tp_ente_gov: Option<i64>,
    /// Credito presumido pela excecao 2 da UB120-20 (Suframa, NT 2025.002 v1.61): a montagem exige o `ISUF` do emitente.
    pub cred_pres_suframa: bool,
    /// Credito presumido pela excecao 1 da UB120-20 (bem movel usado, NT 2025.002 v1.61): a montagem exige o
    /// `indBemMovelUsado` 1 no item. Pode sair junto com o [`ItemIbsCbs::cred_pres_suframa`]: vale a que a nota sustentar.
    pub cred_pres_bem_movel: bool,
    /// O item leva o `gCredPresOper/xDecPag` (UB122a): a montagem exige o schema PL_010i.
    pub tem_dec_pag: bool,
    /// O cCredPres exige o `xDecPag` (`indDecPag` 1) e o pedido nao o declarou (1325 desde a 3a onda da v1.60).
    pub falta_dec_pag: bool,
    /// `gRedBC/vRedBCIBS` (UB16b, centavos; arts. 406 e 407 da LC 214/2025); None = tag ausente.
    pub v_red_bc_ibs: Option<i64>,
    /// `gRedBC/vRedBCCBS` (UB16c, centavos); None = tag ausente.
    pub v_red_bc_cbs: Option<i64>,
    /// O item leva o `gRedBC`: a montagem exige o `indBemMovelUsado` 2 ou 3 (UB16a-10 e UB16a-20) e o schema PL_010i.
    pub tem_red_bc: bool,
    /// `gCBS/indTransicao408` 1 (UB56a, art. 408): a montagem exige o modelo 55, o finNFe 1 ou 2 e o schema PL_010i.
    pub ind_transicao_408: bool,
    /// gTribCompraGov: [(p x10000, v centavos)] de IBS UF, IBS municipal e CBS; None = sem o grupo.
    pub trib_compra_gov: Option<TribCompraGov>,
    /// O item aceita o pCBS zero (UB56-10/UB56-20 exc. 3 e 5): a montagem confere a aliquota pela data da emissao.
    pub cbs_zero_ok: bool,
    /// As aliquotas `publicadas` com que o item foi calculado: a montagem confere a da data da emissao com elas.
    pub publicadas: Option<aliquotas::Publicadas>,
    pub arvore: Vec<No>,
    pub avisos: Vec<String>,
}

impl ItemIbsCbs {
    /// [(caminho, texto)] na ordem do documento -- 'IBSCBS/gIBSCBS/gIBSUF/pIBSUF' -> '0.1000'.
    pub fn tags(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        achatar(&self.arvore, "", &mut out);
        out
    }

    /// O grupo IBSCBS em XML, sem namespace (filho de `imposto`).
    pub fn xml(&self) -> String {
        let mut s = String::new();
        xml(&self.arvore, &mut s);
        s
    }
}

// ----------------------------------------------------------------------------------- calculo

fn c2(s: &str, campo: &str) -> Resultado<i64> {
    cabe(escala(s, 2, campo)?, campo)
}

fn p4(s: &str, campo: &str) -> Resultado<i64> {
    cabe(escala(s, 4, campo)?, campo)
}

/// pEfet = p x (1 - red/100), 4 casas (p e red em x10000).
/// `competApur` no formato AAAA-MM do XSD (TCompetApur), mes de 01 a 12.
/// `gEstornoCred/dPerda`: TDataRTC AAAA-MM-DD, um dia que existe (XSD PL_010i `DFeTiposBasicos_v1.00.xsd:1435`).
fn data_perda(v: &str) -> Resultado<String> {
    let d = v.trim();
    let ok = d.len() == 10
        && chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d")
            .is_ok_and(|x| x.format("%Y-%m-%d").to_string() == d);
    if !ok {
        return Err(ErroReforma::novo(
            "dPerda do estorno de credito invalida (AAAA-MM-DD)",
            "dPerda",
        ));
    }
    Ok(d.to_string())
}

fn compet_valida(comp: &str) -> bool {
    comp.len() == 7
        && comp.as_bytes()[4] == b'-'
        && comp[..4].bytes().all(|b| b.is_ascii_digit())
        && comp[5..].bytes().all(|b| b.is_ascii_digit())
        && (1..=12).contains(&comp[5..].parse::<u32>().unwrap_or(0))
}

fn efetiva(p: i64, red: i64) -> i64 {
    div_arred(p as i128 * (1_000_000 - red as i128), 1_000_000) as i64
}

/// vBC (centavos) x p (x10000) / 100 -> centavos.
fn aplica(vbc: i64, p: i64) -> i64 {
    div_arred(vbc as i128 * p as i128, 1_000_000) as i64
}

/// UB28-10 com gCompraGov: p x (1 - red/100) x (1 - redutor/100), arredondado so' no fim (4 casas).
fn efetiva_gov(p: i64, red: i64, redutor: i64) -> i64 {
    div_arred(
        p as i128 * (1_000_000 - red as i128) * (1_000_000 - redutor as i128),
        1_000_000_000_000,
    ) as i64
}

/// `red_bc` = vRedBCIBS ou vRedBCCBS (`gRedBC`): sai do vBC so' no valor do tributo -- UB35-10, UB54-10 e UB67-10 da
/// NT 2025.002 v1.60: v = ((vBC - vRedBC) x pEfet/100) - vDif - vDevTrib (`gRedBC` com diferimento e' recusado antes).
fn esfera(
    vbc: i64,
    p: i64,
    red: Option<i64>,
    p_dif: Option<i64>,
    p_dev: Option<i64>,
    redutor: Option<i64>,
    red_bc: Option<i64>,
) -> Esfera {
    let mut e = Esfera {
        p,
        ..Esfera::default()
    };
    match red {
        Some(r) => {
            e.tem_red = true;
            e.p_red = r;
            e.p_efet = match redutor {
                Some(rg) => efetiva_gov(p, r, rg),
                None => efetiva(p, r),
            };
        }
        None => e.p_efet = p,
    }
    let bruto = (vbc - red_bc.unwrap_or(0)) as i128 * e.p_efet as i128; // centavos x1e6
    if let Some(d) = p_dif {
        e.p_dif = d;
        e.v_dif = div_arred(bruto * d as i128, 1_000_000 * 1_000_000) as i64;
    }
    if let Some(d) = p_dev {
        e.p_dev = d;
        e.v_dev = div_arred(bruto * d as i128, 1_000_000 * 1_000_000) as i64;
    }
    e.v = div_arred(bruto - (e.v_dif + e.v_dev) as i128 * 1_000_000, 1_000_000) as i64;
    e
}

/// Soma o centavo do `ajuste_tolerancia` ao imposto calculado: so' onde ha' aliquota, e sem deixar o valor negativo.
fn aplicar_tolerancia(it: &mut ItemIbsCbs, a: AjusteTolerancia) -> Resultado<()> {
    for (e, centavos, k, regra) in [
        (&mut it.ibs_uf, a.ibs_uf, "ibs_uf", "UB35-10/1041"),
        (&mut it.ibs_mun, a.ibs_mun, "ibs_mun", "UB54-10/1052"),
        (&mut it.cbs, a.cbs, "cbs", "UB67-10/1069"),
    ] {
        if centavos == 0 {
            continue;
        }
        if centavos.abs() != 1 || e.p_efet == 0 || e.v + centavos < 0 {
            return Err(ErroReforma::novo(
                format!(
                    "ajuste_tolerancia.{k}: so' 0,01 a mais ou a menos, em tributo com aliquota e sem deixar o valor \
                     negativo -- NT 2025.002 {regra}"
                ),
                regra,
            ));
        }
        e.v += centavos;
    }
    Ok(())
}

fn nos_esfera(tag_p: &str, tag_v: &str, e: &Esfera, tem_dif: bool, transicao_408: bool) -> Vec<No> {
    let mut v = vec![f(tag_p, fmt4(e.p))];
    if transicao_408 {
        // XSD PL_010i, gCBS: pCBS, indTransicao408, gDif... (DFeTiposBasicos_v1.00.xsd)
        v.push(f("indTransicao408", "1".into()));
    }
    if tem_dif {
        v.push(g(
            "gDif",
            vec![f("pDif", fmt4(e.p_dif)), f("vDif", fmt2(e.v_dif))],
        ));
    }
    if e.v_dev > 0 || e.p_dev > 0 {
        v.push(g(
            "gDevTrib",
            vec![f("pDevTrib", fmt4(e.p_dev)), f("vDevTrib", fmt2(e.v_dev))],
        ));
    }
    if e.tem_red {
        v.push(g(
            "gRed",
            vec![f("pRedAliq", fmt4(e.p_red)), f("pAliqEfet", fmt4(e.p_efet))],
        ));
    }
    v.push(f(tag_v, fmt2(e.v)));
    v
}

fn aliq_do_item(e: &EntradaItem, ano: i32) -> Resultado<Aliquotas> {
    let a = match &e.aliquotas {
        None => aliquotas::exigir_aliquotas(&e.data, e.publicadas.as_ref(), e.simples_nacional)?,
        Some(x) => Aliquotas {
            ano,
            ibs_uf: p4(&x.ibs_uf, "ibs_uf")?,
            ibs_mun: p4(&x.ibs_mun, "ibs_mun")?,
            cbs: p4(&x.cbs, "cbs")?,
            confirmado: true,
            aplica: !(e.simples_nacional && ano == 2026),
            motivo: if e.simples_nacional && ano == 2026 {
                "as aliquotas de 2026 nao se aplicam as operacoes do optante do Simples Nacional (LC 214/2025 art. 348, III, c)".into()
            } else {
                String::new()
            },
            fonte: "informada pelo chamador".into(),
            avisos: vec![],
        },
    };
    if !a.aplica {
        return Err(ErroReforma::novo(
            format!(
                "o grupo gIBSCBS nao se aplica: {} -- omita o IBS/CBS do item ou use o CST certo",
                a.motivo
            ),
            "nao_se_aplica",
        ));
    }
    Ok(a)
}

pub const TP_NF_CREDITO_SEM_ALIQ_DA_LEI: [&str; 3] = ["03", "04", "06"];

/// Inicio das regras da NT 2025.002 v1.60 (producao, homologacao): o mesmo da chave `nt2025_002.v1_60` do calendario
/// da NF-e (`nfe::vigencias`), repetido aqui porque o calculo nao depende do modulo da NF-e.
pub(crate) const V1_60_INICIO: (&str, &str) = ("2026-12-14", "2026-12-07");

/// Inicio da 3a onda da NT 2025.002 v1.60 (producao, homologacao): UB18-20/1313 e UB37-20/1314, a aliquota do IBS na
/// compra governamental de 2027-2028, e UB122a-20/1325, a declaracao de pagamento do credito presumido (chave
/// `nt2025_002.v1_60_onda3` de `nfe::vigencias`; cronograma no txt da v1.60 :306-313).
pub(crate) const V1_60_ONDA3_INICIO: (&str, &str) = ("2027-04-26", "2027-03-29");

/// Inicio da NT 2025.002 v1.62 (producao, homologacao), publicada em 24/12/2026 com efeito imediato: a aliquota do IBS de
/// 2026 e a de 2027 valem as duas, e a UB18-10 e a UB37-10 deixam de olhar a compra de ente 1 a 4 (chave
/// `nt2025_002.v1_62` de `nfe::vigencias`).
pub(crate) const V1_62_INICIO: (&str, &str) = ("2026-12-24", "2026-12-24");

/// Ultimo dia de emissao em que a SEFAZ aceita a aliquota de 2026 ou a de 2027 (NT 2025.002 v1.62: UB18-10 e UB37-10
/// exc. 4, UB56-20 exc. 7). E' a data escrita na NT: nao muda com o inicio da cobranca.
pub(crate) const FIM_DAS_DUAS_ALIQUOTAS: &str = "2027-02-28";

/// O dia do item ja' alcancou o inicio dado (producao, homologacao), no ambiente dele?
fn a_partir_de(e: &EntradaItem, inicio: (&str, &str)) -> Resultado<bool> {
    let dia = super::data_iso(&e.data)?;
    let i = if e.homologacao { inicio.1 } else { inicio.0 };
    Ok(dia.as_str() >= i)
}

/// As regras da v1.60 valem na data do item, no ambiente dele?
fn regras_v1_60(e: &EntradaItem) -> Resultado<bool> {
    a_partir_de(e, V1_60_INICIO)
}

/// Aviso do item de compra governamental de 2027 em diante calculado sem o ente.
pub const AVISO_COMPRA_GOV_SEM_ENTE: &str = "compra governamental em {ano} sem compra_gov.tp_ente: a aliquota do art. 473 \
     (por ente, 2027-2028) nao foi aplicada nem conferida -- NT 2025.002 v1.60 UB18-20/UB37-20/UB56-20 exc. 6; a \
     montagem da NF-e recusa o item sem o ente da nota";

/// Art. 473 da LC 214/2025 na NT 2025.002 v1.60 (UB18-20, UB37-20 e UB56-20 exc. 6): na compra de ente 1 a 4 em
/// 2027-2028, a aliquota da lei vai toda para o ente comprador -- Uniao: IBS zero e CBS = UF + Mun + CBS; Estado e DF:
/// IBS da UF = UF + Mun, municipal zero; Municipio: IBS da UF zero, municipal = UF + Mun. (ibs_uf, ibs_mun, cbs) x10000;
/// fora disso (consorcio, CGIBS, outros anos), inalterada.
#[must_use]
pub fn art473(ibs_uf: i64, ibs_mun: i64, cbs: i64, tp_ente: i64, ano: i32) -> (i64, i64, i64) {
    if !(1..=4).contains(&tp_ente) || !(2027..=2028).contains(&ano) {
        return (ibs_uf, ibs_mun, cbs);
    }
    let ibs = ibs_uf + ibs_mun;
    match tp_ente {
        1 => (0, 0, cbs + ibs),
        2 | 3 => (ibs, 0, cbs),
        _ => (0, ibs, cbs),
    }
}

fn dois(x: Option<&str>) -> Option<String> {
    x.map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| format!("{x:0>2}"))
}

/// O ano que decide a forma da CBS na monofasia. As regras da NT 2025.002 olham o ano da EMISSAO: em janeiro e fevereiro
/// de 2027 a homologacao ja' pede o ad rem (UB95a-20 e UB100-10; a producao, so' de 01/03/2027 em diante, v1.62). Fora
/// disso e' o ano de regime.
fn ano_da_cbs_mono(e: &EntradaItem, ano: i32) -> Resultado<i32> {
    let civil = super::ano_de(&e.data)?;
    Ok(if e.homologacao { ano.max(civil) } else { ano })
}

/// A CBS monofasica aceita as duas modalidades? Em 2026, so' na homologacao (excecao da UB95a-10). Em janeiro e fevereiro
/// de 2027, na producao: a regra de 2026 olha o ano da emissao e a de 2027 so' comeca em 01/03. De 2027 em diante,
/// quando a nota referencia NF-e/NFC-e emitida antes de 2027: no cabecalho, a complementar, a devolucao e o credito 03
/// (excecao 1 da UB95a-20 e da UB100-10); no item, a devolucao, o credito 06 e o debito 09 (excecao 2).
fn cbs_mono_as_duas(e: &EntradaItem, ano: i32) -> Resultado<bool> {
    if ano <= 2026 {
        return Ok(e.homologacao || super::ano_de(&e.data)? >= 2027);
    }
    let fin = e
        .fin_nfe
        .as_deref()
        .and_then(|x| x.trim().parse::<i64>().ok());
    let cred = dois(e.tp_nf_credito.as_deref());
    let deb = dois(e.tp_nf_debito.as_deref());
    let antes = |a: Option<i32>| a.is_some_and(|a| a < 2027);
    let cab = antes(e.ano_ref_cabecalho)
        && (fin == Some(2) || fin == Some(4) || cred.as_deref() == Some("03"));
    let item = antes(e.ano_ref_item)
        && (fin == Some(4) || cred.as_deref() == Some("06") || deb.as_deref() == Some("09"));
    Ok(cab || item)
}

/// O que decide as excecoes das UB18, UB37 e UB56 em [`fora_da_lei`]: o do item, ou o da nota na montagem da NF-e.
pub(crate) struct ContextoDaLei<'a> {
    pub fin_nfe: Option<&'a str>,
    pub tp_nf_credito: Option<&'a str>,
    pub tp_nf_debito: Option<&'a str>,
    /// pCBS zero aceito: area incentivada (exc. 3), Simples (gTribSN) e art. 408 (exc. 5, indTransicao408).
    pub cbs_zero_ok: bool,
    pub compra_gov: bool,
    pub tp_ente_gov: Option<i64>,
    /// CRT 2 sem tpRegimeIBSCBS (exc. 4 da UB56-10 e da UB56-20, v1.60).
    pub crt2_sem_regime: bool,
    pub homologacao: bool,
}

/// A aliquota do item contra a da lei na `data` dele: a primeira recusa de [`fora_da_lei`] e, no CRT 2 sem
/// tpRegimeIBSCBS, o gCBS zerado da secao 2.3 da NT 2026.005 (a CBS do Simples vai no gCBSSN).
fn conferir_da_lei(e: &EntradaItem, a: &Aliquotas, ano: i32, ente: Option<i64>) -> Resultado<()> {
    let ctx = ContextoDaLei {
        fin_nfe: e.fin_nfe.as_deref(),
        tp_nf_credito: e.tp_nf_credito.as_deref(),
        tp_nf_debito: e.tp_nf_debito.as_deref(),
        cbs_zero_ok: cbs_zero_ok(e),
        compra_gov: e.compra_gov.is_some(),
        tp_ente_gov: ente,
        crt2_sem_regime: e.crt2_sem_regime,
        homologacao: e.homologacao,
    };
    let fora = fora_da_lei(
        (a.ibs_uf, a.ibs_mun, a.cbs),
        &e.data,
        e.publicadas.as_ref(),
        &ctx,
    )?;
    if let Some(primeira) = fora.into_iter().next() {
        return Err(primeira);
    }
    // compra governamental sem o ente: nada a conferir (o aviso do item; a montagem da NF-e exige o ente)
    let sem_ente = e.compra_gov.is_some() && ano >= 2027 && ente.is_none();
    if ano >= 2026 && !sem_ente && regras_v1_60(e)? && e.crt2_sem_regime && a.cbs != 0 {
        let regra = if super::ano_de(&e.data)? <= 2026 {
            "UB56-10"
        } else {
            "UB56-20"
        };
        return Err(ErroReforma::novo(
            format!("pCBS {}% com o emitente no CRT 2 sem tpRegimeIBSCBS: o gCBS vai com a aliquota zerada e a CBS do \
                     Simples no gCBSSN -- NT 2026.005 secao 2.3 (a {regra} nao se aplica: exc. 4 da NT 2025.002 v1.60)",
                    fmt4(a.cbs)),
            "gCBS/pCBS",
        ));
    }
    Ok(())
}

/// O item aceita o pCBS zero: area incentivada (UB56 exc. 3), Simples (gTribSN) e art. 408 (exc. 5).
fn cbs_zero_ok(e: &EntradaItem) -> bool {
    e.cbs_zero_alc_zfm || e.trib_sn.is_some() || e.ind_transicao_408
}

/// " ou X%": a outra aliquota que vale na mesma data, quando ha duas (de 2026 e de 2027).
fn ou(outra: Option<i64>) -> String {
    outra.map_or_else(String::new, |p| format!(" ou {}%", fmt4(p)))
}

/// As aliquotas (IBS da UF, IBS do municipio, CBS; x10000) que nao sao as da lei na `data`: UB18-10/1026, UB37-10/1036,
/// UB56-10 e UB56-20/1037 e, na compra governamental, UB18-20/1313 e UB37-20/1314 (NT 2025.002 v1.62). Quem chama: o
/// item, pela `data` dele, e a montagem da nota, pela data da emissao, que e' a que a SEFAZ olha.
///
/// Ate 28/02/2027 valem, campo a campo, a aliquota de 2026 e a de 2027: o IBS desde 24/12/2026 (UB18-10 e UB37-10 exc. 4)
/// e a CBS desde 01/01/2027 (UB56-20 exc. 7). A nota de producao emitida em 2026 segue so' com a CBS de 0,9%: a UB56-10
/// nao ganhou a excecao.
pub(crate) fn fora_da_lei(
    a: (i64, i64, i64),
    data: &str,
    publicadas: Option<&aliquotas::Publicadas>,
    x: &ContextoDaLei,
) -> Resultado<Vec<ErroReforma>> {
    let mut out = Vec::new();
    let ano = calendario::ano_da_reforma(data)?;
    if ano < 2026 {
        return Ok(out);
    }
    let dia = super::data_iso(data)?;
    // "2027": ou "2027-01 (periodo de testes: regras de 2026)", o mes em que o ano civil e o de regime diferem
    let quando = if dia.starts_with(&ano.to_string()) {
        ano.to_string()
    } else {
        format!(
            "{} (periodo de testes: regras de {ano})",
            dia.get(..7).unwrap_or(&dia)
        )
    };
    let desde =
        |inicio: (&str, &str)| dia.as_str() >= if x.homologacao { inicio.1 } else { inicio.0 };
    // v1.60: a UB18-10/UB37-10 nao valem na compra de ente 1 a 4 de 2027 em diante; no lugar, a UB18-20/UB37-20
    // (2027-2028, 3a onda) e a UB56-20 exc. 6 (Uniao). Consorcio (5) e CGIBS (6) seguem a regra geral; sem o ente nao
    // ha regra a aplicar (o aviso do item; a montagem da NF-e exige o ente).
    let compra = x.compra_gov && ano >= 2027;
    if compra && x.tp_ente_gov.is_none() {
        return Ok(out);
    }
    let ente = x.tp_ente_gov.unwrap_or(0);
    let gov = compra && (1..=4).contains(&ente);
    // o ano da EMISSAO, que a NT cita: em janeiro e fevereiro de 2027 a regra da CBS ja' e' a UB56-20
    let civil = super::ano_de(&dia)?;
    // a v1.62 tirou o "ano da emissao menor que 2027" da UB18-10 e da UB37-10: a compra de ente 1 a 4 fica fora delas em
    // qualquer ano (em 2026, sem o ente no item, segue a regra geral)
    let sem_ub18 = gov
        || (x.compra_gov
            && desde(V1_62_INICIO)
            && x.tp_ente_gov.is_some_and(|t| (1..=4).contains(&t)));
    let fin = x.fin_nfe.and_then(|f| f.trim().parse::<i64>().ok());
    let cred = dois(x.tp_nf_credito);
    let deb = dois(x.tp_nf_debito);
    let v160 = desde(V1_60_INICIO);
    // excecao 2 da UB18-10, UB37-10 e UB56-20. O debito 09 so' existe no schema PL_010i, que a montagem confere pela
    // data; a complementar, o credito 01 e o debito 04 entraram na lista pela v1.60
    let exc2 = fin == Some(4)
        || deb.as_deref() == Some("09")
        || cred
            .as_deref()
            .is_some_and(|c| TP_NF_CREDITO_SEM_ALIQ_DA_LEI.contains(&c))
        || (v160
            && (fin == Some(2) || cred.as_deref() == Some("01") || deb.as_deref() == Some("04")));
    let lei = aliquotas::aliquotas(data, publicadas, false)?;
    // ate 28/02/2027 valem as duas aliquotas (v1.62: UB18-10 e UB37-10 exc. 4, UB56-20 exc. 7); a homologacao de 2026 ja'
    // aceitava a de 2027, para testes (UB18-10 e UB37-10 exc. 3, UB56-10 exc. 6)
    let ate_o_fim = dia.as_str() <= FIM_DAS_DUAS_ALIQUOTAS;
    let testes = civil == 2026 && x.homologacao && v160;
    let duas_no_ibs = testes || (ate_o_fim && desde(V1_62_INICIO));
    let duas_na_cbs = testes || (ate_o_fim && civil == 2027);
    let dos_dois_anos = if duas_no_ibs || duas_na_cbs {
        let inicio = calendario::inicio_cobranca().to_string();
        vec![
            aliquotas::aliquotas("2026-12-31", publicadas, false)?,
            aliquotas::aliquotas(&inicio, publicadas, false)?,
        ]
    } else {
        Vec::new()
    };
    let alvo = if gov {
        art473(lei.ibs_uf, lei.ibs_mun, lei.cbs, ente, ano)
    } else {
        (lei.ibs_uf, lei.ibs_mun, lei.cbs)
    };
    if gov && ano <= 2028 && !exc2 && desde(V1_60_ONDA3_INICIO) {
        for (inf, fix, tag, regra, rej) in [
            (a.0, alvo.0, "pIBSUF", "UB18-20", "1313"),
            (a.1, alvo.1, "pIBSMun", "UB37-20", "1314"),
        ] {
            if inf != fix {
                out.push(ErroReforma::novo(
                    format!("{tag} {}% na compra governamental (tpEnteGov {ente}) em {quando}: o art. 473 leva a {}% -- NT 2025.002 {regra}, rejeicao {rej}",
                            fmt4(inf), fmt4(fix)),
                    format!("{regra}/{rej}"),
                ));
            }
        }
    }
    if !sem_ub18 && ano <= 2028 && !exc2 {
        let dos_dois = |campo: fn(&Aliquotas) -> i64| -> Vec<i64> {
            let valem = dos_dois_anos.iter().filter(|_| duas_no_ibs);
            valem.map(campo).collect()
        };
        for (inf, fix, dos_dois, tag, regra, rej) in [
            (
                a.0,
                lei.ibs_uf,
                dos_dois(|l| l.ibs_uf),
                "pIBSUF",
                "UB18-10",
                "1026",
            ),
            (
                a.1,
                lei.ibs_mun,
                dos_dois(|l| l.ibs_mun),
                "pIBSMun",
                "UB37-10",
                "1036",
            ),
        ] {
            if inf != fix && !dos_dois.contains(&inf) {
                let outra = dos_dois.into_iter().find(|p| *p != fix);
                out.push(ErroReforma::novo(
                    format!("{tag} {}% em {quando}: a lei fixa {}%{} (LC 214/2025 arts. 343/344) -- NT 2025.002 {regra}, rejeicao {rej}",
                            fmt4(inf), fmt4(fix), ou(outra)),
                    format!("{regra}/{rej}"),
                ));
            }
        }
    }
    // CRT 2 sem tpRegimeIBSCBS: a UB56-10 e a UB56-20 nao se aplicam (exc. 4, v1.60)
    if v160 && x.crt2_sem_regime {
        return Ok(out);
    }
    let (regra, dispensa) = if civil <= 2026 {
        ("UB56-10", cred.as_deref() == Some("04"))
    } else {
        ("UB56-20", exc2 || !lei.confirmado)
    };
    let dos_dois: Vec<i64> = dos_dois_anos
        .iter()
        .filter(|l| duas_na_cbs && l.confirmado)
        .map(|l| l.cbs)
        .collect();
    if !dispensa && a.2 != alvo.2 && !(x.cbs_zero_ok && a.2 == 0) && !dos_dois.contains(&a.2) {
        let outra = dos_dois.into_iter().find(|p| *p != alvo.2);
        let exc6 = if alvo.2 == lei.cbs {
            ""
        } else {
            " exc. 6 (Uniao: UF + Mun + CBS, art. 473)"
        };
        out.push(ErroReforma::novo(
            format!("pCBS {}% em {quando}: a aliquota vigente e' {}%{} ({}) -- NT 2025.002 {regra}{exc6}, rejeicao 1037",
                    fmt4(a.2), fmt4(alvo.2), ou(outra), lei.fonte),
            format!("{regra}/1037"),
        ));
    }
    Ok(out)
}

/// `gRedBC` (XSD PL_010i, `TCIBS`: logo depois do vBC) -> (nos, vRedBCIBS, vRedBCCBS).
fn red_bc_do_item(
    rb: Option<&RedBc>,
    vbc: i64,
    tem_dif: bool,
) -> Resultado<(Vec<No>, Option<i64>, Option<i64>)> {
    let Some(rb) = rb else {
        return Ok((vec![], None, None));
    };
    let vi = match entrada::preenchido(&rb.ibs) {
        Some(x) => Some(c2(x, "vRedBCIBS")?),
        None => None,
    };
    let vc = match entrada::preenchido(&rb.cbs) {
        Some(x) => Some(c2(x, "vRedBCCBS")?),
        None => None,
    };
    if vi.is_none() && vc.is_none() {
        return Err(ErroReforma::novo(
            "gRedBC sem vRedBCIBS e sem vRedBCCBS -- NT 2025.002 v1.60 UB16a-30, rejeicao 1310",
            "UB16a-30/1310",
        ));
    }
    for (v, tag, regra, rej) in [
        (vi, "vRedBCIBS", "UB16b-10", "1311"),
        (vc, "vRedBCCBS", "UB16c-10", "1312"),
    ] {
        let Some(v) = v else { continue };
        if v < 0 {
            return Err(ErroReforma::novo(
                format!("{tag} negativo ({})", fmt2(v)),
                "gRedBC",
            ));
        }
        if v > vbc {
            return Err(ErroReforma::novo(
                format!(
                    "{tag} {} maior que o vBC {} -- NT 2025.002 v1.60 {regra}, rejeicao {rej}",
                    fmt2(v),
                    fmt2(vbc)
                ),
                format!("{regra}/{rej}"),
            ));
        }
    }
    if tem_dif {
        return Err(ErroReforma::novo(
            "gRedBC com diferimento (gDif): a NT 2025.002 v1.61 tira o vDif do vBC cheio (UB23-10, UB42-10 e UB61-10) e o \
             vIBSUF/vCBS do vBC menos o vRedBC (UB35-10, UB54-10 e UB67-10) -- as duas contas nao fecham juntas; o item \
             nao e' montado ate a NT conciliar",
            "gRedBC",
        ));
    }
    let mut nos = vec![];
    if let Some(v) = vi {
        nos.push(f("vRedBCIBS", fmt2(v)));
    }
    if let Some(v) = vc {
        nos.push(f("vRedBCCBS", fmt2(v)));
    }
    Ok((vec![g("gRedBC", nos)], vi, vc))
}

/// Reducao da base do art. 406 da LC 214/2025 (centavos): o resultado de [`red_bc_art406`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RedBcArt406 {
    /// vRedBCIBS; None = o IBS nao reduz.
    pub ibs: Option<i64>,
    /// vRedBCCBS; None = a CBS nao reduz.
    pub cbs: Option<i64>,
}

/// O `red_bc` da VENDA de bem de capital usado (`indBemMovelUsado` 2) pela LC 214/2025 art. 406, par. 1o a 4o, ou None
/// quando nenhum tributo reduz:
///   * CBS (par. 1o, I, e par. 2o): aquisicao ate 2026 e venda de 2027 em diante -> min(vLiq, vBC);
///   * IBS (par. 3o, I, e par. 4o): aquisicao ate 2032 e venda de 2029 em diante -> min(vLiq x fator, vBC), fator 1 ate
///     2028 e 0,9, 0,8, 0,7 e 0,6 para a aquisicao em 2029, 2030, 2031 e 2032 (o fator da NT, UB16b orientacao 1; o ano
///     da venda e' o da lei);
///   * aquisicao depois de 2032: fora do caput.
///
/// Fica com o chamador: o valor liquido da aquisicao (par. 6o e 7o), as condicoes do caput (documento idoneo, mais de 12
/// meses no ativo imobilizado) e dos par. 1o, II, e 3o, II (PIS/Cofins e ICMS com aliquota positiva na aquisicao). Na
/// revenda (art. 407, `indBemMovelUsado` 3) o `red_bc` e' o da nota de aquisicao (UB16b orientacao 2).
///
/// # Errors
///
/// [`ErroReforma`] com valor negativo ou fora do formato, ou a data da venda invalida.
pub fn red_bc_art406(
    v_liq_aquisicao: &str,
    ano_aquisicao: i32,
    data_venda: &str,
    vbc: &str,
) -> Resultado<Option<RedBcArt406>> {
    let (v_liq, base) = (c2(v_liq_aquisicao, "v_liq_aquisicao")?, c2(vbc, "vBC")?);
    if v_liq < 0 || base < 0 {
        return Err(ErroReforma::novo(
            "v_liq_aquisicao e vbc nao podem ser negativos",
            "gRedBC",
        ));
    }
    let venda = calendario::ano_da_reforma(data_venda)?;
    if ano_aquisicao > 2032 {
        return Ok(None);
    }
    let cbs = (ano_aquisicao <= 2026 && venda >= 2027).then(|| v_liq.min(base));
    let fator: i128 = match ano_aquisicao {
        2029 => 9,
        2030 => 8,
        2031 => 7,
        2032 => 6,
        _ => 10,
    };
    let ibs = (venda >= 2029).then(|| (div_arred(v_liq as i128 * fator, 10) as i64).min(base));
    Ok(if ibs.is_none() && cbs.is_none() {
        None
    } else {
        Some(RedBcArt406 { ibs, cbs })
    })
}

/// IBS/CBS de UM item de NF-e: os valores e a arvore de tags do grupo `IBSCBS`.
///
/// # Errors
///
/// [`ErroReforma`] com a regra da NT 2025.002 ou da NT 2026.005 que o item descumpre (CST ou cClassTrib fora da
/// tabela, aliquota da lei, diferimento, monofasia, gTribSN...).
pub fn ibscbs_do_item(e: &EntradaItem) -> Resultado<ItemIbsCbs> {
    item(e)
}

fn item(e: &EntradaItem) -> Resultado<ItemIbsCbs> {
    let doc = "nfe";
    let (redutor, trib_gov, ente_gov) = match &e.compra_gov {
        None => (None, None, None),
        Some(cg) => {
            let (r, t, en) = compra_gov_de(cg)?;
            (Some(r), t, en)
        }
    };
    let (c, k) = tabela::validar(
        &e.cst,
        &e.cclass_trib,
        doc,
        if e.validar_vigencia {
            Some(e.data.as_str())
        } else {
            None
        },
    )?;
    let grupo = tabela::grupo_exigido(&c.cst, doc, e.tp_nf_debito.as_deref())?;
    let grupo = if e.sem_g_ibscbs && grupo == Some("gIBSCBS") {
        sem_g_ibscbs(e)?;
        None
    } else {
        grupo
    };
    if e.ind_transicao_408 {
        if let Some(fin) = e
            .fin_nfe
            .as_deref()
            .map(str::trim)
            .filter(|x| !x.is_empty())
        {
            if !matches!(fin.parse::<i64>(), Ok(1) | Ok(2)) {
                return Err(ErroReforma::novo(
                    format!("indTransicao408 com finNFe {fin}: so' NF-e normal (1) ou complementar (2) -- NT 2025.002 \
                             v1.60 UB56a-20, rejeicao 1316"),
                    "UB56a-20/1316",
                ));
            }
        }
    }
    // ano de regime: 2026 tambem no periodo de testes estendido (ver `calendario`)
    let ano = calendario::ano_da_reforma(&e.data)?;
    // o CST que pede o grupo de tributos pede a base: sem ela, recusa (antes a base ausente valia 0,00 calada)
    if grupo.is_some() && e.vbc.trim().is_empty() {
        return Err(ErroReforma::novo(
            format!("vbc: a base do IBS/CBS e' obrigatoria com o CST {}", c.cst),
            "vbc",
        ));
    }
    let base = c2(&e.vbc, "vBC")?;
    if base < 0 {
        return Err(ErroReforma::novo(
            "base do IBS/CBS negativa: os tributos do item passam do valor dele -- confira as aliquotas",
            "vbc_negativo",
        ));
    }
    let mut it = ItemIbsCbs {
        cst: c.cst.clone(),
        cclass_trib: k.codigo.clone(),
        grupo,
        ano,
        vbc: 0,
        ibs_uf: Esfera::default(),
        ibs_mun: Esfera::default(),
        cbs: Esfera::default(),
        v_ibs: 0,
        v_cbs: 0,
        v_cred_pres_ibs: 0,
        v_cred_pres_cbs: 0,
        v_cred_pres_cond_sus_ibs: 0,
        v_cred_pres_cond_sus_cbs: 0,
        v_estorno_ibs: 0,
        v_estorno_cbs: 0,
        d_perda: None,
        tem_trib_sn: false,
        tem_ibs_sn: false,
        v_ibs_sn: 0,
        v_cbs_sn: 0,
        mono: MonoTot::default(),
        p_redutor: None,
        tp_ente_gov: None,
        cred_pres_suframa: false,
        cred_pres_bem_movel: false,
        tem_dec_pag: false,
        falta_dec_pag: false,
        v_red_bc_ibs: None,
        v_red_bc_cbs: None,
        tem_red_bc: false,
        ind_transicao_408: false,
        trib_compra_gov: None,
        cbs_zero_ok: cbs_zero_ok(e),
        publicadas: e.publicadas.clone(),
        arvore: vec![],
        avisos: vec![],
    };
    if redutor.is_some() && ente_gov.is_none() && ano >= 2027 {
        it.avisos
            .push(AVISO_COMPRA_GOV_SEM_ENTE.replace("{ano}", &ano.to_string()));
    }
    let mut raiz = vec![f("CST", c.cst.clone()), f("cClassTrib", k.codigo.clone())];
    if e.ind_doacao {
        raiz.push(f("indDoacao", "1".into()));
    }
    let pedidos = [
        (
            "gIBSCBS",
            e.p_dif.is_some()
                || e.p_dev_cbs.is_some()
                || e.trib_regular.is_some()
                || e.red_bc.is_some()
                || e.ind_transicao_408
                || e.ajuste_tolerancia != AjusteTolerancia::default(),
        ),
        ("gIBSCBSMono", e.mono.is_some()),
        ("gTransfCred", e.transf_cred.is_some()),
        ("gAjusteCompet", e.ajuste_compet.is_some()),
    ];
    for (gr, pediu) in pedidos {
        if pediu && Some(gr) != grupo {
            return Err(ErroReforma::novo(
                format!(
                    "CST {} nao leva o grupo {gr} -- NT 2025.002 UB13-20/UB13-39/UB13-44",
                    c.cst
                ),
                "UB13",
            ));
        }
    }
    let mut cp_nos: Vec<No> = vec![];
    match grupo {
        Some("gIBSCBS") => {
            let al = aliq_do_item(e, ano)?;
            it.avisos.extend(al.avisos.iter().cloned());
            let treg = k.ind_g_trib_regular;
            if e.aliquotas.is_some() && !treg {
                conferir_da_lei(e, &al, ano, ente_gov)?; // tributacao regular: p = 0 (excecao 1), nao ha o que conferir
            }
            if treg && e.trib_regular.is_none() {
                return Err(ErroReforma::novo(
                    format!("cClassTrib {} exige o grupo de Tributacao Regular (gTribRegular) -- NT 2025.002 UB68-10, rejeicao 1065", k.codigo),
                    "UB68-10/1065",
                ));
            }
            if !treg && e.trib_regular.is_some() {
                return Err(ErroReforma::novo(
                    format!("cClassTrib {} NAO permite gTribRegular -- NT 2025.002 UB68-11, rejeicao 1114", k.codigo),
                    "UB68-11/1114",
                ));
            }
            let (puf, pmun, pcbs) = if treg {
                (0, 0, 0)
            } else if let (None, Some(en)) = (&e.aliquotas, ente_gov) {
                art473(al.ibs_uf, al.ibs_mun, al.cbs, en, ano) // aliquota da lei: o art. 473 leva ao comprador
            } else {
                (al.ibs_uf, al.ibs_mun, al.cbs)
            };
            let (mut ri, mut rc) = if c.ind_g_red {
                (Some(k.p_red("ibs")), Some(k.p_red("cbs")))
            } else {
                (None, None)
            };
            if redutor.is_some() {
                // UB26-20/UB45/UB64: gRed sempre; UB27-10 obs 2: pRedAliq 0 se o CST veda a reducao
                (ri, rc) = (Some(ri.unwrap_or(0)), Some(rc.unwrap_or(0)));
            }
            let mut difs: Vec<Option<i64>> = vec![];
            for (nome, d) in [
                ("ibs_uf", e.p_dif.as_ref().and_then(|x| x.ibs_uf.clone())),
                ("ibs_mun", e.p_dif.as_ref().and_then(|x| x.ibs_mun.clone())),
                ("cbs", e.p_dif.as_ref().and_then(|x| x.cbs.clone())),
            ]
            .into_iter()
            {
                let d = match d {
                    Some(x) => Some(p4(&x, &format!("pDif ({nome})"))?),
                    None => None,
                };
                if c.ind_g_dif && !d.is_some_and(|x| x > 0 && x <= 1_000_000) {
                    return Err(ErroReforma::novo(
                        format!("CST {} exige diferimento: informe o pDif ({nome}, 0 < pDif <= 100) -- NT 2025.002 UB22-20", c.cst),
                        "UB22-20/1030",
                    ));
                }
                if !c.ind_g_dif && d.is_some() {
                    return Err(ErroReforma::novo(
                        format!(
                            "CST {} NAO permite diferimento -- NT 2025.002 UB22-10/UB40-20/UB59-20",
                            c.cst
                        ),
                        "UB22-10/1029",
                    ));
                }
                difs.push(d);
            }
            // NT 2025.002 v1.61 (producao imediata, 09/12/2026): o grupo de devolucao da CBS (gCBS/gDevTrib) passou a ser
            // recusado tambem na NF-e (UB62-10, 1187; antes so' na NFC-e); as regras do percentual e do valor (UB62a-10 e
            // UB63-10) sairam da NT.
            if e.p_dev_cbs.is_some() {
                return Err(ErroReforma::novo(
                    "devolucao de tributo da CBS (p_dev_cbs, grupo gCBS/gDevTrib) nao e' mais aceita na NF-e nem na NFC-e \
                     -- NT 2025.002 v1.61 UB62-10, rejeicao 1187: tire o campo do item",
                    "UB62-10/1187",
                ));
            }
            let pdev: Option<i64> = None;
            let (rbc_nos, rbc_i, rbc_c) = red_bc_do_item(e.red_bc.as_ref(), base, c.ind_g_dif)?;
            it.vbc = base;
            it.ibs_uf = esfera(base, puf, ri, difs[0], None, redutor, rbc_i);
            it.ibs_mun = esfera(base, pmun, ri, difs[1], None, redutor, rbc_i);
            it.cbs = esfera(base, pcbs, rc, difs[2], pdev, redutor, rbc_c);
            aplicar_tolerancia(&mut it, e.ajuste_tolerancia)?;
            (it.v_red_bc_ibs, it.v_red_bc_cbs, it.tem_red_bc) = (rbc_i, rbc_c, e.red_bc.is_some());
            it.ind_transicao_408 = e.ind_transicao_408;
            if let Some(cp) = &e.cred_pres {
                cp_nos = cred_pres_do_item(&mut it, base, cp, k, e)?;
            }
            it.v_ibs = it.ibs_uf.v + it.ibs_mun.v
                - if e.deduz_cred_pres {
                    it.v_cred_pres_ibs
                } else {
                    0
                };
            it.v_cbs = it.cbs.v
                - if e.deduz_cred_pres {
                    it.v_cred_pres_cbs
                } else {
                    0
                };
            let mut gr = vec![f("vBC", fmt2(base))];
            gr.extend(rbc_nos);
            gr.extend([
                g(
                    "gIBSUF",
                    nos_esfera("pIBSUF", "vIBSUF", &it.ibs_uf, c.ind_g_dif, false),
                ),
                g(
                    "gIBSMun",
                    nos_esfera("pIBSMun", "vIBSMun", &it.ibs_mun, c.ind_g_dif, false),
                ),
                f("vIBS", fmt2(it.v_ibs)),
                g(
                    "gCBS",
                    nos_esfera("pCBS", "vCBS", &it.cbs, c.ind_g_dif, it.ind_transicao_408),
                ),
            ]);
            if let (true, Some(t)) = (treg, e.trib_regular.as_ref()) {
                gr.push(g("gTribRegular", trib_regular(base, t, &al)?));
            }
            if redutor.is_some() {
                let Some(tg) = trib_gov else {
                    return Err(ErroReforma::novo(
                        "compra governamental com gIBSCBS exige o gTribCompraGov (composicao sem o art. 473: \
                         compra_gov['trib']) -- NT 2025.002 UB82a-10, rejeicao 1141",
                        "UB82a-10/1141",
                    ));
                };
                let soma: i64 = tg.iter().map(|x| x.1).sum();
                let item = it.ibs_uf.v + it.ibs_mun.v + it.cbs.v;
                if (soma - item).abs() > TOL_COMPRA_GOV {
                    return Err(ErroReforma::novo(
                        format!("gTribCompraGov soma {} e o item tem vIBSUF + vIBSMun + vCBS = {} (tolerancia 0,04) -- NT \
                                 2025.002 UB82a-20, rejeicao 1142", fmt2(soma), fmt2(item)),
                        "UB82a-20/1142",
                    ));
                }
                it.trib_compra_gov = Some(tg);
                let mut nos = vec![];
                for ((tp, tv), (p, v)) in [
                    ("pAliqIBSUF", "vTribIBSUF"),
                    ("pAliqIBSMun", "vTribIBSMun"),
                    ("pAliqCBS", "vTribCBS"),
                ]
                .iter()
                .zip(tg.iter())
                {
                    nos.push(f(tp, fmt4(*p)));
                    nos.push(f(tv, fmt2(*v)));
                }
                gr.push(g("gTribCompraGov", nos));
            }
            raiz.push(g("gIBSCBS", gr));
        }
        Some("gIBSCBSMono") => {
            let Some(m) = &e.mono else {
                return Err(ErroReforma::novo(
                    format!("CST {} exige o grupo gIBSCBSMono (monofasia) -- NT 2025.002 UB13-40, rejeicao 1116", c.cst),
                    "UB13-40/1116",
                ));
            };
            let ano_cbs = ano_da_cbs_mono(e, ano)?;
            let (n, tot) = mono(m, ano, ano_cbs, k, cbs_mono_as_duas(e, ano_cbs)?)?;
            it.mono = tot;
            raiz.push(g("gIBSCBSMono", n));
        }
        Some("gTransfCred") => {
            let Some(t) = &e.transf_cred else {
                return Err(ErroReforma::novo(
                    format!(
                        "CST {} exige o grupo gTransfCred -- NT 2025.002 UB13-45, rejeicao 1132",
                        c.cst
                    ),
                    "UB13-45/1132",
                ));
            };
            // UB106a (NT 2025.002 v1.60): competApur abre o grupo e e' obrigatorio no schema PL_010i; antes dele o
            // schema nao o conhece. Quem decide pela data e' a montagem (`vigencia_pl010i`).
            let mut filhos = Vec::new();
            if !t.compet_apur.is_empty() {
                if !compet_valida(&t.compet_apur) {
                    return Err(ErroReforma::novo(
                        "competApur da transferencia de credito invalida (AAAA-MM)",
                        "competApur",
                    ));
                }
                filhos.push(f("competApur", t.compet_apur.clone()));
            }
            filhos.push(f("vIBS", fmt2(c2(&t.ibs, "vIBS")?)));
            filhos.push(f("vCBS", fmt2(c2(&t.cbs, "vCBS")?)));
            raiz.push(g("gTransfCred", filhos));
        }
        Some(_) => {
            let Some(a) = &e.ajuste_compet else {
                return Err(ErroReforma::novo(
                    format!(
                        "CST {} exige o grupo gAjusteCompet (competApur, vIBS, vCBS)",
                        c.cst
                    ),
                    "gAjusteCompet",
                ));
            };
            let comp = a.compet_apur.as_str();
            if !compet_valida(comp) {
                return Err(ErroReforma::novo(
                    "competApur do ajuste invalida (AAAA-MM)",
                    "competApur",
                ));
            }
            raiz.push(g(
                "gAjusteCompet",
                vec![
                    f("competApur", comp.into()),
                    f("vIBS", fmt2(c2(&a.ibs, "vIBS")?)),
                    f("vCBS", fmt2(c2(&a.cbs, "vCBS")?)),
                ],
            ));
        }
        None => {}
    }
    if let (Some(cp), true) = (&e.cred_pres, grupo != Some("gIBSCBS")) {
        cred_pres_sem_g_ibscbs(&c.cst, cp, e)?;
        cp_nos = cred_pres_do_item(&mut it, base, cp, k, e)?;
    }
    // XSD TTribNFe/TTribNFCe (PL_010h): depois do choice de valores, antes do gEstornoCred
    if trib_gov.is_some() && grupo != Some("gIBSCBS") {
        return Err(ErroReforma::novo(
            format!("gTribCompraGov e' filho do gIBSCBS e o CST {} nao leva o grupo (UB82a-10: sem gIBSCBS a composicao \
                     nao se informa)", c.cst),
            "gTribCompraGov",
        ));
    }
    it.p_redutor = redutor;
    it.tp_ente_gov = ente_gov;
    if let Some(sn) = &e.trib_sn {
        raiz.push(g("gTribSN", trib_sn(&mut it, sn, grupo)?));
    }
    let perda = matches!(e.tp_nf_debito.as_deref(), Some("07") | Some("7"));
    // UB116-20 v1.60: so' o ind_gEstornoCred obriga (a nota de debito 07 saiu da regra; o 410029 nao leva o grupo).
    if e.estorno.is_none() && k.ind_g_estorno_cred {
        return Err(ErroReforma::novo(
            format!(
                "cClassTrib {} exige o grupo gEstornoCred (ind_gEstornoCred) -- NT 2025.002 UB116-20, rejeicao 1173",
                k.codigo
            ),
            "UB116-20",
        ));
    }
    if let Some(est) = &e.estorno {
        if !k.ind_g_estorno_cred && !perda {
            return Err(ErroReforma::novo(
                format!("cClassTrib {} nao permite estorno de credito (ind_gEstornoCred) -- NT 2025.002 UB116", k.codigo),
                "UB116",
            ));
        }
        it.v_estorno_ibs = c2(&est.ibs, "vIBSEstCred")?;
        it.v_estorno_cbs = c2(&est.cbs, "vCBSEstCred")?;
        if !perda && it.v_estorno_ibs <= 0 && it.v_estorno_cbs <= 0 {
            return Err(ErroReforma::novo(
                "estorno de credito com vIBS e vCBS zerados -- NT 2025.002 UB116-30, rejeicao 1174",
                "UB116-30",
            ));
        }
        let mut nos = vec![
            f("vIBSEstCred", fmt2(it.v_estorno_ibs)),
            f("vCBSEstCred", fmt2(it.v_estorno_cbs)),
        ];
        // dPerda (UB118a): ultimo filho do TEstornoCred_NFe (XSD PL_010i `DFeTiposBasicos_v1.00.xsd:1420-1435`); o
        // schema e as regras pela data (225, 1172, 1317-1321) a montagem confere
        if let Some(dp) = &e.estorno_d_perda {
            let dp = data_perda(dp)?;
            nos.push(f("dPerda", dp.clone()));
            it.d_perda = Some(dp);
        }
        raiz.push(g("gEstornoCred", nos));
    }
    if e.cred_pres.is_some() {
        raiz.push(g("gCredPresOper", cp_nos));
    }
    if let Some(z) = &e.cred_pres_zfm {
        if !c.ind_g_cred_pres_ibszfm {
            return Err(ErroReforma::novo(
                format!(
                    "CST {} nao permite gCredPresIBSZFM (ind_gCredPresIBSZFM) -- NT 2025.002 UB131",
                    c.cst
                ),
                "UB131",
            ));
        }
        if e.cred_pres.is_some() {
            return Err(ErroReforma::novo(
                "gCredPresOper e gCredPresIBSZFM sao excludentes (xs:choice do TTribNFe)",
                "TTribNFe",
            ));
        }
        if !compet_valida(&z.compet_apur) {
            return Err(ErroReforma::novo(
                "competApur do credito presumido da ZFM invalida (AAAA-MM)",
                "competApur",
            ));
        }
        if !matches!(z.tp.as_str(), "0" | "1" | "2" | "3" | "4") {
            return Err(ErroReforma::novo(
                "tpCredPresIBSZFM invalido (0 a 4, XSD TTpCredPresIBSZFM)",
                "tpCredPresIBSZFM",
            ));
        }
        raiz.push(g(
            "gCredPresIBSZFM",
            vec![
                f("competApur", z.compet_apur.clone()),
                f("tpCredPresIBSZFM", z.tp.clone()),
                f("vCredPresIBSZFM", fmt2(c2(&z.v, "vCredPresIBSZFM")?)),
            ],
        ));
    }
    it.arvore = vec![g("IBSCBS", raiz)];
    Ok(it)
}
