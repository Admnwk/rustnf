// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A entrada do calculo do IBS/CBS do item ([`EntradaItem`]) e a leitura dela do JSON.

use serde_json::Value;

use super::super::aliquotas::{self, Publicadas};
use super::super::{ErroReforma, Resultado};

/// Aliquotas informadas pelo chamador (texto decimal), sobrepondo o calendario.
#[derive(Debug, Clone, Default)]
pub struct AliqInformada {
    pub ibs_uf: String,
    pub ibs_mun: String,
    pub cbs: String,
}

#[derive(Debug, Clone, Default)]
pub struct PDif {
    pub ibs_uf: Option<String>,
    pub ibs_mun: Option<String>,
    pub cbs: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct TribRegular {
    pub cst: String,
    pub cclass_trib: String,
    pub ibs_uf: Option<String>,
    pub ibs_mun: Option<String>,
    pub cbs: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CredPresTrib {
    pub p: String,
    pub cond_sus: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CredPres {
    pub c_cred_pres: String,
    pub vbc: Option<String>,
    pub ibs: Option<CredPresTrib>,
    pub cbs: Option<CredPresTrib>,
    /// O emitente DECLARA que ja' pagou o fornecedor (`xDecPag`, UB122a, schema PL_010i): sai o texto do leiaute. So' nos
    /// codigos com `indDecPag` 1 (UB122a-10, 1324); neles e' obrigatoria na 3a onda da NT 2025.002 v1.60 (UB122a-20,
    /// 1325). A biblioteca nunca a supoe: declaracao falsa sujeita o emitente a sancao.
    pub declaracao_pagamento: bool,
    /// O `xDecPag` sem acento ([`super::super::credpres::X_DEC_PAG`]`[1]`; o XSD aceita os dois).
    pub sem_acento: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ParTxt {
    pub ibs: String,
    pub cbs: String,
}

#[derive(Debug, Clone, Default)]
pub struct AjusteCompet {
    pub compet_apur: String,
    pub ibs: String,
    pub cbs: String,
}

/// Aliquota efetiva do Simples (%, texto) e valor PRONTOS do chamador (a NT 2026.005 nao da a base; sai do PGDAS).
#[derive(Debug, Clone, Default)]
pub struct PValor {
    pub p: Option<String>,
    pub v: Option<String>,
}

/// gTribSN do item: `ibs` 0-1, `cbs` 1-1 (XSD PL_010h TTribSN).
#[derive(Debug, Clone, Default)]
pub struct TribSn {
    pub ibs: Option<PValor>,
    pub cbs: Option<PValor>,
}

#[derive(Debug, Clone, Default)]
pub struct CredPresZfm {
    pub compet_apur: String,
    pub tp: String,
    pub v: String,
}

/// Subgrupo da monofasia: ad rem (`q`, `ad_rem`), ad valorem (`vbc` + `p_uf`/`p_mun` no IBS padrao ou `p`), valor
/// pronto (`v`, no gMonoRet / gpBioDiferenca ad valorem).
#[derive(Debug, Clone, Default)]
pub struct MonoSub {
    pub q: Option<String>,
    pub ad_rem: Option<String>,
    pub vbc: Option<String>,
    pub p_uf: Option<String>,
    pub p_mun: Option<String>,
    pub p: Option<String>,
    pub v: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MonoTrib {
    pub padrao: Option<MonoSub>,
    pub reten: Option<MonoSub>,
    pub ret: Option<MonoSub>,
    pub pbio: Option<MonoSub>,
}

impl MonoTrib {
    pub(super) fn vazio(&self) -> bool {
        self.padrao.is_none() && self.reten.is_none() && self.ret.is_none() && self.pbio.is_none()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Mono {
    pub ibs: Option<MonoTrib>,
    pub cbs: Option<MonoTrib>,
}

#[derive(Debug, Clone)]
pub struct EntradaItem {
    pub cst: String,
    pub cclass_trib: String,
    pub vbc: String,
    pub data: String,
    pub aliquotas: Option<AliqInformada>,
    pub publicadas: Option<Publicadas>,
    pub simples_nacional: bool,
    pub p_dif: Option<PDif>,
    pub p_dev_cbs: Option<String>,
    pub trib_regular: Option<TribRegular>,
    pub cred_pres: Option<CredPres>,
    pub deduz_cred_pres: bool,
    pub estorno: Option<ParTxt>,
    /// `gEstornoCred/dPerda` (AAAA-MM-DD, UB118a): a data da perda na nota de debito 07. So' no schema PL_010i (NT 2025.002
    /// v1.60); no JSON, `estorno.d_perda`. Quem confere o schema e as regras pela data e' a montagem da NF-e.
    pub estorno_d_perda: Option<String>,
    pub mono: Option<Mono>,
    /// gTransfCred (CST 800); `compet_apur` vazio = sem o `competApur` (UB106a, obrigatorio no PL_010i).
    pub transf_cred: Option<AjusteCompet>,
    pub ajuste_compet: Option<AjusteCompet>,
    pub cred_pres_zfm: Option<CredPresZfm>,
    pub ind_doacao: bool,
    pub tp_nf_debito: Option<String>,
    pub compra_gov: Option<Value>,
    pub validar_vigencia: bool,
    pub trib_sn: Option<TribSn>,
    /// finNFe da nota: 4 (devolucao) dispensa a aliquota da lei (UB18-10/UB37-10/UB56-20 excecao 2); 2 (complementar)
    /// tambem, a partir da NT 2025.002 v1.60.
    pub fin_nfe: Option<String>,
    /// tpNFCredito da nota: '03'/'04'/'06' dispensam a aliquota da lei, e '01' a partir da NT 2025.002 v1.60 (na CBS de
    /// 2026, so' a '04': UB56-10). O `tp_nf_debito` '09' tambem dispensa, e o '04' a partir da v1.60.
    pub tp_nf_credito: Option<String>,
    /// pCBS zero na mesma area incentivada ZFM/ALC (UB56-10 exc. 3) ou com gALCZFMCBS (UB56-20 exc. 3).
    pub cbs_zero_alc_zfm: bool,
    /// Simples Nacional sem regime regular do IBS/CBS (CRT 1 sem `tpRegimeIBSCBS`): a tabela da secao 2.3 da NT 2026.005
    /// manda NAO informar o `gIBSCBS`, mesmo que o CST o exija; o item leva so' CST, cClassTrib e `gTribSN`.
    pub sem_g_ibscbs: bool,
    /// Nota em homologacao (`tpAmb` 2). Em 2026 a homologacao aceita tambem a aliquota de 2027 (UB18-10 exc. 3,
    /// UB37-10 exc. 3, UB56-10 exc. 6, NT 2025.002 v1.60) e a CBS monofasica ad rem (UB95a-10 e UB100-20).
    pub homologacao: bool,
    /// Ano de emissao mais antigo das NF-e/NFC-e referenciadas no cabecalho (`NFref/refNFe`). Antes de 2027, a
    /// complementar, a devolucao e o credito 03 podem levar a CBS monofasica ad valorem (UB95a-20 e UB100-10 exc. 1).
    pub ano_ref_cabecalho: Option<i32>,
    /// Ano de emissao do documento referenciado no item (`DFeReferenciado`). Antes de 2027, a devolucao, o credito 06
    /// e o debito 09 podem levar a CBS monofasica ad valorem (UB95a-20 e UB100-10 exc. 2).
    pub ano_ref_item: Option<i32>,
    /// O emitente tem inscricao na Suframa (`ISUFEmit`): com o cCredPres 07, 10, 11 ou 13 o credito presumido da
    /// operacao passa mesmo onde o cClassTrib nao o permite (UB120-20 exc. 2, NT 2025.002 v1.61).
    pub isuf_emit: bool,
    /// Emitente do Simples com excesso de sublimite sem o regime regular do IBS/CBS (`CRT` 2 sem `tpRegimeIBSCBS`): a
    /// aliquota da CBS da lei nao se aplica (UB56-10 e UB56-20 exc. 4, NT 2025.002 v1.60); o `gCBS` vai zerado e a CBS
    /// do Simples no `gCBSSN` (NT 2026.005 secao 2.3), o que a montagem da NF-e confere. No JSON, `crt2_sem_regime`.
    pub crt2_sem_regime: bool,
    /// Fornecimento de bem movel usado (`indBemMovelUsado` 1, I17c, art. 171 da LC 214/2025): libera o credito presumido
    /// da operacao em cClassTrib sem `ind_gCredPresOper`, com qualquer cCredPres (UB120-20 exc. 1, NT 2025.002 v1.61).
    /// O item sai com [`super::ItemIbsCbs::cred_pres_bem_movel`] e a montagem exige o `indBemMovelUsado` 1.
    pub bem_movel_usado: bool,
    /// Grupo `gRedBC` (UB16a-c, PL_010i; venda ou revenda de bem de capital usado, arts. 406 e 407 da LC 214/2025): o
    /// vRedBCIBS e o vRedBCCBS saem do vBC SO' na conta do tributo (UB35-10, UB54-10 e UB67-10). Pelo menos um
    /// (UB16a-30, 1310), cada um ate o vBC (UB16b-10/1311, UB16c-10/1312), so' no `gIBSCBS` e sem diferimento. O valor
    /// da venda pela lei: [`super::red_bc_art406`]. No JSON, `red_bc: {ibs?, cbs?}`.
    pub red_bc: Option<RedBc>,
    /// `gCBS/indTransicao408` 1 (UB56a, art. 408 da LC 214/2025, fornecimento ainda tributado pelo PIS/Cofins): aceita
    /// o pCBS zero (UB56-10/UB56-20 exc. 5); so' NF-e (UB56a-10, 1315) com finNFe 1 ou 2 (UB56a-20, 1316).
    pub ind_transicao_408: bool,
    /// O centavo somado ao imposto calculado, para o preco com imposto fechar ([`super::super::preco_final`]). No JSON,
    /// `ajuste_tolerancia: {ibs_uf?, ibs_mun?, cbs?}` com `"0.01"`, `"0"` ou `"-0.01"`.
    pub ajuste_tolerancia: AjusteTolerancia,
}

/// Quanto somar ao vIBSUF, ao vIBSMun e ao vCBS calculados, em centavos: so' -1, 0 ou 1, a tolerancia de 0,01 que a
/// SEFAZ aceita (NT 2025.002 UB35-10, UB54-10 e UB67-10, observacao 1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AjusteTolerancia {
    pub ibs_uf: i64,
    pub ibs_mun: i64,
    pub cbs: i64,
}

/// `red_bc` do item: vRedBCIBS e vRedBCCBS em texto decimal (None ou vazio = tag ausente).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedBc {
    pub ibs: Option<String>,
    pub cbs: Option<String>,
}

impl Default for EntradaItem {
    fn default() -> Self {
        EntradaItem {
            cst: String::new(),
            cclass_trib: String::new(),
            vbc: String::new(),
            data: String::new(),
            aliquotas: None,
            publicadas: None,
            simples_nacional: false,
            p_dif: None,
            p_dev_cbs: None,
            trib_regular: None,
            cred_pres: None,
            deduz_cred_pres: false,
            estorno: None,
            estorno_d_perda: None,
            mono: None,
            transf_cred: None,
            ajuste_compet: None,
            cred_pres_zfm: None,
            ind_doacao: false,
            tp_nf_debito: None,
            compra_gov: None,
            validar_vigencia: true,
            trib_sn: None,
            fin_nfe: None,
            tp_nf_credito: None,
            cbs_zero_alc_zfm: false,
            sem_g_ibscbs: false,
            homologacao: false,
            ano_ref_cabecalho: None,
            ano_ref_item: None,
            isuf_emit: false,
            crt2_sem_regime: false,
            bem_movel_usado: false,
            red_bc: None,
            ind_transicao_408: false,
            ajuste_tolerancia: AjusteTolerancia::default(),
        }
    }
}

fn s(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Null => String::new(),
        o => o.to_string(),
    }
}

pub(super) fn os(v: &Value, k: &str) -> Option<String> {
    v.get(k).filter(|x| !x.is_null()).map(s)
}

/// O campo presente, ou `None` quando ausente ou `null`.
fn presente<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    v.get(k).filter(|x| !x.is_null())
}

fn recusa<T>(k: &str, esperado: &str, veio: &Value) -> Resultado<T> {
    Err(ErroReforma::novo(
        format!("{k}: esperado {esperado}, veio {veio}"),
        k,
    ))
}

/// Marca sim/nao: so' `true`/`false`; ausente ou `null` = `padrao`. Outra forma (`1`, `"true"`) e' recusada: a marca
/// muda o imposto do item e nao pode virar o padrao calada.
fn marca(v: &Value, k: &str, padrao: bool) -> Resultado<bool> {
    match presente(v, k) {
        None => Ok(padrao),
        Some(Value::Bool(x)) => Ok(*x),
        Some(x) => recusa(k, "true ou false", x),
    }
}

/// Inteiro em numero ou texto; ausente, `null` ou texto vazio = `None`. Outra forma e' recusada.
fn inteiro(v: &Value, k: &str, esperado: &str) -> Resultado<Option<i32>> {
    let Some(x) = presente(v, k) else {
        return Ok(None);
    };
    let n = match x {
        Value::String(t) if t.trim().is_empty() => return Ok(None),
        Value::String(t) => t.trim().parse().ok(),
        x => x.as_i64().and_then(|a| i32::try_from(a).ok()),
    };
    n.map_or_else(|| recusa(k, esperado, x), |a| Ok(Some(a)))
}

/// Campo opcional: em branco vale como ausente, nunca como zero.
pub(super) fn preenchido(x: &Option<String>) -> Option<&str> {
    x.as_deref().filter(|t| !t.trim().is_empty())
}

/// A recusa do valor que falta no grupo.
pub(super) fn falta(grupo: &str, k: &str) -> ErroReforma {
    ErroReforma::novo(
        format!("{grupo}.{k}: obrigatorio no grupo (informe 0 se for zero)"),
        k,
    )
}

/// Valor obrigatorio do grupo: ausente ou vazio e' recusado, em vez de sair 0,00 como se informado.
fn valor(v: &Value, grupo: &str, k: &str) -> Resultado<String> {
    os(v, k)
        .filter(|x| !x.trim().is_empty())
        .ok_or_else(|| falta(grupo, k))
}

/// Grupo do item: objeto; ausente ou `null` = `None`. Outra forma e' recusada, em vez de o grupo sumir da conta.
fn grupo<T>(v: &Value, k: &str, le: impl FnOnce(&Value) -> Resultado<T>) -> Resultado<Option<T>> {
    match presente(v, k) {
        None => Ok(None),
        Some(x) if x.is_object() => le(x).map(Some),
        Some(x) => recusa(k, "um objeto", x),
    }
}

fn sub_mono(v: &Value) -> Resultado<MonoSub> {
    Ok(MonoSub {
        q: os(v, "q"),
        ad_rem: os(v, "ad_rem"),
        vbc: os(v, "vbc"),
        p_uf: os(v, "p_uf"),
        p_mun: os(v, "p_mun"),
        p: os(v, "p"),
        v: os(v, "v"),
    })
}

fn trib_mono(v: &Value) -> Resultado<MonoTrib> {
    Ok(MonoTrib {
        padrao: grupo(v, "padrao", sub_mono)?,
        reten: grupo(v, "reten", sub_mono)?,
        ret: grupo(v, "ret", sub_mono)?,
        pbio: grupo(v, "pbio", sub_mono)?,
    })
}

fn par(v: &Value) -> Resultado<ParTxt> {
    Ok(ParTxt {
        ibs: valor(v, "estorno", "ibs")?,
        cbs: valor(v, "estorno", "cbs")?,
    })
}

fn compet(v: &Value, grupo: &str) -> Resultado<AjusteCompet> {
    Ok(AjusteCompet {
        compet_apur: os(v, "compet_apur").unwrap_or_default(),
        ibs: valor(v, grupo, "ibs")?,
        cbs: valor(v, grupo, "cbs")?,
    })
}

fn cp_trib(v: &Value) -> Resultado<CredPresTrib> {
    Ok(CredPresTrib {
        p: valor(v, "cred_pres", "p")?,
        cond_sus: marca(v, "cond_sus", false)?,
    })
}

fn trib_sn_de_json(v: &Value) -> Resultado<TribSn> {
    let forma = || ErroReforma::novo("trib_sn: use {ibs?: {p, v}, cbs: {p, v}}", "gTribSN");
    let o = v.as_object().ok_or_else(forma)?;
    if o.keys().any(|k| k != "ibs" && k != "cbs") {
        return Err(forma());
    }
    let pv = |nome: &str, x: Option<&Value>| -> Resultado<Option<PValor>> {
        match x {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Object(m)) if m.is_empty() => Ok(None),
            Some(y @ Value::Object(m)) if m.keys().all(|k| k == "p" || k == "v") => {
                Ok(Some(PValor {
                    p: os(y, "p"),
                    v: os(y, "v"),
                }))
            }
            _ => Err(ErroReforma::novo(
                format!(
                    "gTribSN/g{nome}SN: informe p (aliquota efetiva do Simples, %) e v (valor)"
                ),
                format!("gTribSN/g{nome}SN"),
            )),
        }
    };
    Ok(TribSn {
        ibs: pv("IBS", o.get("ibs"))?,
        cbs: pv("CBS", o.get("cbs"))?,
    })
}

/// `red_bc` do JSON: `{ibs?, cbs?}`; outra forma e' recusada.
fn red_bc_de_json(v: &Value) -> Resultado<RedBc> {
    let forma = || ErroReforma::novo("red_bc: use {ibs?: vRedBCIBS, cbs?: vRedBCCBS}", "gRedBC");
    let o = v.as_object().ok_or_else(forma)?;
    if o.keys().any(|k| k != "ibs" && k != "cbs") {
        return Err(forma());
    }
    Ok(RedBc {
        ibs: os(v, "ibs").filter(|x| !x.is_empty()),
        cbs: os(v, "cbs").filter(|x| !x.is_empty()),
    })
}

/// `ajuste_tolerancia` do JSON: `{ibs_uf?, ibs_mun?, cbs?}`; outra forma e' recusada.
fn ajuste_de_json(v: &Value) -> Resultado<AjusteTolerancia> {
    const FORMA: &str = "ajuste_tolerancia: use {ibs_uf?, ibs_mun?, cbs?} com 0.01, 0 ou -0.01";
    let forma = || ErroReforma::novo(FORMA, "ajuste_tolerancia");
    let o = v.as_object().ok_or_else(forma)?;
    if o.keys()
        .any(|k| !matches!(k.as_str(), "ibs_uf" | "ibs_mun" | "cbs"))
    {
        return Err(forma());
    }
    let centavo = |k: &str| match os(v, k).as_deref().map(str::trim) {
        None | Some("" | "0" | "0.0" | "0.00" | "-0.0") => Ok(0),
        Some("0.01") => Ok(1),
        Some("-0.01") => Ok(-1),
        Some(_) => Err(forma()),
    };
    Ok(AjusteTolerancia {
        ibs_uf: centavo("ibs_uf")?,
        ibs_mun: centavo("ibs_mun")?,
        cbs: centavo("cbs")?,
    })
}

impl EntradaItem {
    pub fn de_json(v: &Value) -> Resultado<EntradaItem> {
        if !v.is_object() {
            return Err(ErroReforma::novo(
                "entrada do item tem de ser um objeto JSON",
                "entrada",
            ));
        }
        super::super::conferir_numeros_json(v, "ibscbs")
            .map_err(|m| ErroReforma::novo(m, "numero JSON"))?;
        const AMBIENTE: &str = "1 (producao) ou 2 (homologacao)";
        const ANO: &str = "o ano em numero inteiro";
        let homologacao = match inteiro(v, "tp_amb", AMBIENTE)? {
            None | Some(1) => false,
            Some(2) => true,
            Some(_) => return recusa("tp_amb", AMBIENTE, &v["tp_amb"]),
        };
        Ok(EntradaItem {
            cst: os(v, "cst").unwrap_or_default(),
            cclass_trib: os(v, "cclass_trib").unwrap_or_default(),
            vbc: os(v, "vbc").unwrap_or_default(),
            data: os(v, "data").unwrap_or_default(),
            aliquotas: grupo(v, "aliquotas", |a| {
                Ok(AliqInformada {
                    ibs_uf: valor(a, "aliquotas", "ibs_uf")?,
                    ibs_mun: valor(a, "aliquotas", "ibs_mun")?,
                    cbs: valor(a, "aliquotas", "cbs")?,
                })
            })?,
            publicadas: grupo(v, "publicadas", aliquotas::publicadas_conferidas)?,
            simples_nacional: marca(v, "simples_nacional", false)?,
            p_dif: v.get("p_dif").filter(|x| !x.is_null()).map(|x| {
                if x.is_object() {
                    PDif {
                        ibs_uf: os(x, "ibs_uf"),
                        ibs_mun: os(x, "ibs_mun"),
                        cbs: os(x, "cbs"),
                    }
                } else {
                    let t = s(x);
                    PDif {
                        ibs_uf: Some(t.clone()),
                        ibs_mun: Some(t.clone()),
                        cbs: Some(t),
                    }
                }
            }),
            p_dev_cbs: os(v, "p_dev_cbs"),
            trib_regular: grupo(v, "trib_regular", |t| {
                Ok(TribRegular {
                    cst: os(t, "cst").unwrap_or_default(),
                    cclass_trib: os(t, "cclass_trib").unwrap_or_default(),
                    ibs_uf: os(t, "ibs_uf"),
                    ibs_mun: os(t, "ibs_mun"),
                    cbs: os(t, "cbs"),
                })
            })?,
            cred_pres: grupo(v, "cred_pres", |c| {
                Ok(CredPres {
                    c_cred_pres: os(c, "c_cred_pres").unwrap_or_default(),
                    vbc: os(c, "vbc"),
                    ibs: grupo(c, "ibs", cp_trib)?,
                    cbs: grupo(c, "cbs", cp_trib)?,
                    declaracao_pagamento: marca(c, "declaracao_pagamento", false)?,
                    sem_acento: marca(c, "sem_acento", false)?,
                })
            })?,
            deduz_cred_pres: marca(v, "deduz_cred_pres", false)?,
            estorno: grupo(v, "estorno", par)?,
            estorno_d_perda: v
                .get("estorno")
                .filter(|x| x.is_object())
                .and_then(|t| os(t, "d_perda"))
                .filter(|c| !c.trim().is_empty()),
            mono: grupo(v, "mono", |m| {
                Ok(Mono {
                    ibs: grupo(m, "ibs", trib_mono)?,
                    cbs: grupo(m, "cbs", trib_mono)?,
                })
            })?,
            transf_cred: grupo(v, "transf_cred", |x| compet(x, "transf_cred"))?,
            ajuste_compet: grupo(v, "ajuste_compet", |x| compet(x, "ajuste_compet"))?,
            cred_pres_zfm: grupo(v, "cred_pres_zfm", |z| {
                Ok(CredPresZfm {
                    compet_apur: os(z, "compet_apur").unwrap_or_default(),
                    tp: valor(z, "cred_pres_zfm", "tp")?,
                    v: valor(z, "cred_pres_zfm", "v")?,
                })
            })?,
            ind_doacao: marca(v, "ind_doacao", false)?,
            tp_nf_debito: os(v, "tp_nf_debito"),
            compra_gov: v.get("compra_gov").filter(|x| !x.is_null()).cloned(),
            validar_vigencia: marca(v, "validar_vigencia", true)?,
            trib_sn: match v.get("trib_sn") {
                None | Some(Value::Null) => None,
                Some(x) => Some(trib_sn_de_json(x)?),
            },
            fin_nfe: os(v, "fin_nfe").filter(|x| !x.is_empty()),
            tp_nf_credito: os(v, "tp_nf_credito").filter(|x| !x.is_empty()),
            cbs_zero_alc_zfm: marca(v, "cbs_zero_alc_zfm", false)?,
            sem_g_ibscbs: false,
            homologacao,
            ano_ref_cabecalho: inteiro(v, "ano_ref_cabecalho", ANO)?,
            ano_ref_item: inteiro(v, "ano_ref_item", ANO)?,
            isuf_emit: marca(v, "isuf_emit", false)?,
            crt2_sem_regime: marca(v, "crt2_sem_regime", false)?,
            bem_movel_usado: marca(v, "bem_movel_usado", false)?,
            red_bc: match v.get("red_bc") {
                None | Some(Value::Null) => None,
                Some(x) => Some(red_bc_de_json(x)?),
            },
            ind_transicao_408: marca(v, "ind_transicao_408", false)?,
            ajuste_tolerancia: match presente(v, "ajuste_tolerancia") {
                None => AjusteTolerancia::default(),
                Some(x) => ajuste_de_json(x)?,
            },
        })
    }
}
