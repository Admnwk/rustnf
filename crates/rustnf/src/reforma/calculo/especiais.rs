// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os grupos do item que nao sao o `gIBSCBS` comum: tributacao regular, credito presumido, `gTribSN` do Simples Nacional
//! e a composicao da compra governamental.

use serde_json::Value;

use super::super::aliquotas::Aliquotas;
use super::super::{credpres, tabela};
use super::super::{fmt2, fmt4, ErroReforma, Resultado};
use super::entrada::{os, preenchido};
use super::*;

pub(crate) fn trib_regular(vbc: i64, t: &TribRegular, al: &Aliquotas) -> Resultado<Vec<No>> {
    let c = tabela::cst(&t.cst).map_err(|_| {
        ErroReforma::novo(
            "CSTReg inexistente na tabela oficial -- NT 2025.002 UB69-10, rejeicao 1066",
            "UB69-10/1066",
        )
    })?;
    let k = tabela::classificacao(&t.cclass_trib).map_err(|_| {
        ErroReforma::novo(
            "cClassTribReg inexistente -- NT 2025.002 UB70-10, rejeicao 1067",
            "UB70-10/1067",
        )
    })?;
    if k.cst != c.cst {
        return Err(ErroReforma::novo(
            format!(
                "cClassTribReg {} pertence ao CST {}, nao ao CSTReg {}",
                k.codigo, k.cst, c.cst
            ),
            "UB70-10",
        ));
    }
    let mut ps = Vec::new();
    for (inf, base, trib) in [
        (&t.ibs_uf, al.ibs_uf, "ibs"),
        (&t.ibs_mun, al.ibs_mun, "ibs"),
        (&t.cbs, al.cbs, "cbs"),
    ] {
        let p = match preenchido(inf) {
            Some(x) => p4(x, "pAliqEfetReg")?,
            None => efetiva(base, if c.ind_g_red { k.p_red(trib) } else { 0 }),
        };
        ps.push(p);
    }
    let vs: Vec<i64> = ps.iter().map(|p| aplica(vbc, *p)).collect();
    Ok(vec![
        f("CSTReg", c.cst.clone()),
        f("cClassTribReg", k.codigo.clone()),
        f("pAliqEfetRegIBSUF", fmt4(ps[0])),
        f("vTribRegIBSUF", fmt2(vs[0])),
        f("pAliqEfetRegIBSMun", fmt4(ps[1])),
        f("vTribRegIBSMun", fmt2(vs[1])),
        f("pAliqEfetRegCBS", fmt4(ps[2])),
        f("vTribRegCBS", fmt2(vs[2])),
    ])
}

pub(crate) struct ValCp {
    pub(crate) ibs: i64,
    pub(crate) cbs: i64,
    pub(crate) ibs_cs: i64,
    pub(crate) cbs_cs: i64,
}

/// Aviso do item sem o `xDecPag` entre o schema PL_010i e a 3a onda da NT 2025.002 v1.60.
pub const AVISO_SEM_DEC_PAG: &str = "cCredPres {ccp} exige a Declaracao de Pagamento ao Fornecedor (indDecPag 1) e o item vai \
sem o xDecPag: sera' a rejeicao 1325 na homologacao desde 29/03/2027 e na producao desde 26/04/2027 -- informe \
cred_pres.declaracao_pagamento = true quando o fornecedor ja' foi pago (NT 2025.002 v1.60 UB122a-20)";

/// `xDecPag` (UB122a). A declaracao e' de quem emite: so' sai se o pedido a der. UB122a-10 (1324): codigo que nao a
/// admite, recusado desde ja' (a regra e' da 2a onda). UB122a-20 (1325): exigida e ausente, pela data da 3a onda no
/// ambiente do item; antes dela, e desde o PL_010i (que criou a tag), sai o aviso.
fn dec_pag(
    it: &mut ItemIbsCbs,
    ccp: &str,
    cp: &CredPres,
    e: &EntradaItem,
) -> Resultado<Option<&'static str>> {
    let declara = cp.declaracao_pagamento;
    let exige = credpres::registro(ccp).is_some_and(|r| r.ind_dec_pag == Some(true));
    if declara && !exige {
        return Err(ErroReforma::novo(
            format!(
                "cCredPres {ccp} nao admite a Declaracao de Pagamento ao Fornecedor (indDecPag 0): tire o \
                 cred_pres.declaracao_pagamento -- NT 2025.002 UB122a-10, rejeicao 1324"
            ),
            "UB122a-10/1324",
        ));
    }
    (it.tem_dec_pag, it.falta_dec_pag) = (declara, exige && !declara);
    if it.falta_dec_pag {
        if a_partir_de(e, V1_60_ONDA3_INICIO)? {
            return Err(ErroReforma::novo(
                format!(
                    "cCredPres {ccp} exige a Declaracao de Pagamento ao Fornecedor (indDecPag 1): \
                     cred_pres.declaracao_pagamento = true, so' se o fornecedor ja' foi pago por inteiro -- NT 2025.002 \
                     UB122a-20, rejeicao 1325"
                ),
                "UB122a-20/1325",
            ));
        }
        if regras_v1_60(e)? {
            it.avisos.push(AVISO_SEM_DEC_PAG.replace("{ccp}", ccp));
        }
    }
    Ok(declara.then(|| credpres::X_DEC_PAG[usize::from(cp.sem_acento)]))
}

/// O `gCredPresOper` do item, com qualquer grupo de valores ou nenhum: a UB120-20 olha so' o cClassTrib e as duas
/// excecoes, e no XSD (`TTribNFe`) o grupo e' irmao do `gIBSCBS`, nao filho. E' o caso da entrada do bem movel usado
/// (410017, art. 171 da LC 214/2025): CST 410, sem `gIBSCBS`, com o credito.
pub(crate) fn cred_pres_do_item(
    it: &mut ItemIbsCbs,
    base: i64,
    cp: &CredPres,
    k: &tabela::ClassTrib,
    e: &EntradaItem,
) -> Resultado<Vec<No>> {
    // so' a CBS: no excesso de sublimite o IBS sai do Simples e segue a regra geral
    if e.crt2_sem_regime && cp.cbs.is_some() {
        return Err(ErroReforma::novo(
            "cred_pres.cbs: o credito presumido e' do contribuinte no regime regular do IBS/CBS (LC 214/2025, art. 171) e \
             a CBS do emitente CRT 2 sem o regime regular e' a do Simples: tire o credito da CBS do item",
            "cred_pres",
        ));
    }
    // UB120-20 (NT 2025.002 v1.61), cClassTrib sem o indicador: exc. 1, bem movel usado (indBemMovelUsado 1) com qualquer
    // cCredPres; exc. 2, emitente com inscricao na Suframa (ISUFEmit) e cCredPres 07, 10, 11 ou 13 (aquisicao na ZFM e nas
    // ALC). As duas podem valer: a montagem aceita a que a nota sustentar.
    if !k.ind_g_cred_pres_oper {
        let ccp = format!("{:0>2}", cp.c_cred_pres.trim());
        let bem_movel = e.bem_movel_usado;
        let suframa = e.isuf_emit && matches!(ccp.as_str(), "07" | "10" | "11" | "13");
        if !bem_movel && !suframa {
            return Err(ErroReforma::novo(
                format!(
                    "cClassTrib {} nao permite credito presumido da operacao (ind_gCredPresOper; excecao 1: \
                     bem movel usado, indBemMovelUsado 1; excecao 2: emitente com ISUFEmit e cCredPres \
                     07/10/11/13) -- NT 2025.002 v1.61 UB120-20, rejeicao 1175",
                    k.codigo
                ),
                "UB120-20/1175",
            ));
        }
        (it.cred_pres_bem_movel, it.cred_pres_suframa) = (bem_movel, suframa);
    }
    let (nos, v) = cred_pres(it, base, cp, e)?;
    (it.v_cred_pres_ibs, it.v_cred_pres_cbs) = (v.ibs, v.cbs);
    (it.v_cred_pres_cond_sus_ibs, it.v_cred_pres_cond_sus_cbs) = (v.ibs_cs, v.cbs_cs);
    Ok(nos)
}

/// O credito presumido num item sem `gIBSCBS`: o que so' faz sentido com o grupo e' recusado, nunca ignorado.
pub(crate) fn cred_pres_sem_g_ibscbs(cst: &str, cp: &CredPres, e: &EntradaItem) -> Resultado<()> {
    if e.sem_g_ibscbs {
        return Err(ErroReforma::novo(
            "cred_pres: o credito presumido e' do contribuinte no regime regular do IBS/CBS (LC 214/2025, art. 171) e o \
             emitente e' do Simples sem o regime regular: tire o campo do item",
            "cred_pres",
        ));
    }
    if e.deduz_cred_pres {
        return Err(ErroReforma::novo(
            format!(
                "deduz_cred_pres: o CST {cst} nao leva o gIBSCBS, e sem vIBS e vCBS nao ha de onde abater o credito"
            ),
            "deduz_cred_pres",
        ));
    }
    if preenchido(&cp.vbc).is_none() && e.vbc.trim().is_empty() {
        return Err(ErroReforma::novo(
            "cred_pres.vbc: sem a base do item (vbc), informe a base do credito presumido",
            "vbc",
        ));
    }
    Ok(())
}

fn cred_pres(
    it: &mut ItemIbsCbs,
    vbc: i64,
    cp: &CredPres,
    e: &EntradaItem,
) -> Resultado<(Vec<No>, ValCp)> {
    let ccp = cp.c_cred_pres.trim();
    if !(ccp.bytes().all(|b| b.is_ascii_digit()) && (1..=2).contains(&ccp.len())) {
        return Err(ErroReforma::novo(
            "credito presumido sem cCredPres valido (2 digitos, tabela cCredPres do Anexo IV da NT)",
            "cCredPres",
        ));
    }
    // Tabela cCredPres: UB122-10/1055, UB122-12/1368 (v1.61), UB123-10/1053, UB123-20/1054, UB127-10/1050 e
    // UB127-20/1058 (NT 2025.002 v1.53), na ordem da NT.
    let codigo = format!("{ccp:0>2}");
    if let Some(linha) = credpres::registro(&codigo).filter(|l| !l.via_nf) {
        return Err(ErroReforma::novo(
            format!(
                "cCredPres {codigo} nao se apropria pela nota (\"Apropria via NF\" = 0 na tabela; o credito vem pelo evento \
                 211110): {} -- NT 2025.002 v1.61 UB122-12, rejeicao 1368",
                linha.descricao
            ),
            "UB122-12/1368",
        ));
    }
    if let Some(v) = credpres::conferir_grupos(&codigo, cp.ibs.is_some(), cp.cbs.is_some()) {
        return Err(ErroReforma::novo(
            format!(
                "{} -- NT 2025.002 {}, rejeicao {}",
                v.mensagem, v.regra_item, v.rejeicao
            ),
            format!("{}/{}", v.regra_item, v.rejeicao),
        ));
    }
    let base = match preenchido(&cp.vbc) {
        Some(x) => c2(x, "vBCCredPres")?,
        None => vbc,
    };
    // XSD TDec1302RTC e TDec_0302_04RTC: sem sinal (rejeicao 225)
    if base < 0 {
        return Err(ErroReforma::novo(
            "cred_pres.vbc: a base do credito presumido nao pode ser negativa",
            "vBCCredPres",
        ));
    }
    let mut nos = vec![f("vBCCredPres", fmt2(base)), f("cCredPres", codigo.clone())];
    // XSD TCredPresOper: entre o cCredPres e o gIBSCredPres
    if let Some(t) = dec_pag(it, &codigo, cp, e)? {
        nos.push(f("xDecPag", t.into()));
    }
    let mut val = ValCp {
        ibs: 0,
        cbs: 0,
        ibs_cs: 0,
        cbs_cs: 0,
    };
    for (trib, tag, gt) in [
        ("ibs", "gIBSCredPres", &cp.ibs),
        ("cbs", "gCBSCredPres", &cp.cbs),
    ] {
        let Some(t) = gt else { continue };
        let p = p4(&t.p, "pCredPres")?;
        if p < 0 {
            return Err(ErroReforma::novo(
                format!(
                    "cred_pres.{trib}.p: o percentual do credito presumido nao pode ser negativo"
                ),
                "pCredPres",
            ));
        }
        let v = aplica(base, p);
        // UB126-10 (1056) e UB130-10 (1060): o vCredPresCondSus so' no codigo 04, e so' de 2033 (IBS) ou 2027 (CBS) em
        // diante, pelo ano de emissao
        let (desde, regra) = if trib == "ibs" {
            ("2033", "UB126-10/1056")
        } else {
            ("2027", "UB130-10/1060")
        };
        if t.cond_sus && (codigo != "04" || &super::super::data_iso(&e.data)?[..4] < desde) {
            return Err(ErroReforma::novo(
                format!(
                    "credito presumido do {} em condicao suspensiva (cond_sus) so' com o cCredPres 04 e emissao de \
                     {desde} em diante -- NT 2025.002 {}",
                    trib.to_uppercase(),
                    regra.replace('/', ", rejeicao ")
                ),
                regra,
            ));
        }
        match (trib, t.cond_sus) {
            ("ibs", false) => val.ibs = v,
            ("ibs", true) => val.ibs_cs = v,
            (_, false) => val.cbs = v,
            (_, true) => val.cbs_cs = v,
        }
        let tv = if t.cond_sus {
            "vCredPresCondSus"
        } else {
            "vCredPres"
        };
        nos.push(g(tag, vec![f("pCredPres", fmt4(p)), f(tv, fmt2(v))]));
    }
    Ok((nos, val))
}

/// (CRT x tpRegimeIBSCBS) quem confere e' a montagem da NF-e (`nfe::montagem`).
/// gTribSN do item (NT 2026.005 UB115a-g; XSD PL_010h `TTribSN`: gIBSSN 0-1, gCBSSN 1-1). Qual emitente leva o grupo
pub(crate) fn trib_sn(it: &mut ItemIbsCbs, sn: &TribSn, grupo: Option<&str>) -> Resultado<Vec<No>> {
    if grupo == Some("gIBSCBSMono") {
        return Err(ErroReforma::novo(
            "monofasia (CST 620, gIBSCBSMono) nao leva o grupo gTribSN -- NT 2026.005 secao 2.3",
            "gTribSN_mono",
        ));
    }
    let Some(cbs) = &sn.cbs else {
        return Err(ErroReforma::novo(
            "gTribSN exige o gCBSSN (pCBSSN, vCBSSN) -- XSD TTribSN, NT 2026.005 UB115e (1-1)",
            "gTribSN/gCBSSN",
        ));
    };
    let par = |nome: &str, d: &PValor| -> Resultado<(i64, i64)> {
        let (Some(p), Some(v)) = (preenchido(&d.p), preenchido(&d.v)) else {
            return Err(ErroReforma::novo(
                format!(
                    "gTribSN/g{nome}SN: informe p (aliquota efetiva do Simples, %) e v (valor)"
                ),
                format!("gTribSN/g{nome}SN"),
            ));
        };
        let (p, v) = (p4(p, &format!("p{nome}SN"))?, c2(v, &format!("v{nome}SN"))?);
        if p < 0 || v < 0 {
            return Err(ErroReforma::novo(
                format!("p{nome}SN/v{nome}SN negativo"),
                format!("gTribSN/g{nome}SN"),
            ));
        }
        Ok((p, v))
    };
    let mut nos = vec![];
    it.tem_trib_sn = true;
    if let Some(ibs) = &sn.ibs {
        let (p, v) = par("IBS", ibs)?;
        (it.tem_ibs_sn, it.v_ibs_sn) = (true, v);
        nos.push(g(
            "gIBSSN",
            vec![f("pIBSSN", fmt4(p)), f("vIBSSN", fmt2(v))],
        ));
    }
    let (p, v) = par("CBS", cbs)?;
    it.v_cbs_sn = v;
    nos.push(g(
        "gCBSSN",
        vec![f("pCBSSN", fmt4(p)), f("vCBSSN", fmt2(v))],
    ));
    Ok(nos)
}

/// gTribCompraGov: [(p x10000, v centavos)] de IBS UF, IBS municipal e CBS.
pub type TribCompraGov = [(i64, i64); 3];

/// UB82a-20: tolerancia de 0,04 (centavos).
pub(crate) const TOL_COMPRA_GOV: i64 = 4;

/// (pRedutor x10000, gTribCompraGov, tpEnteGov) de `compra_gov`.
pub(crate) type CompraGovDe = (i64, Option<TribCompraGov>, Option<i64>);

/// `compra_gov` = `{p_redutor, tp_ente?, trib?: {ibs_uf, ibs_mun, cbs: {p, v}}}`. O `tp_ente` (tpEnteGov 1 a 6) decide
/// a aliquota do art. 473 em 2027-2028 (NT 2025.002 v1.60 UB18-20/UB37-20/UB56-20 exc. 6).
pub(crate) fn compra_gov_de(cg: &Value) -> Resultado<CompraGovDe> {
    let forma = || {
        ErroReforma::novo(
            "compra_gov: use {p_redutor, tp_ente, trib: {ibs_uf: {p, v}, ibs_mun: {p, v}, cbs: {p, v}}}",
            "compra_gov",
        )
    };
    let o = cg.as_object().ok_or_else(forma)?;
    if o.keys()
        .any(|k| k != "p_redutor" && k != "trib" && k != "tp_ente")
    {
        return Err(forma());
    }
    let red = os(cg, "p_redutor");
    let red = p4(preenchido(&red).ok_or_else(forma)?, "pRedutor")?;
    if !(0..1_000_000).contains(&red) {
        return Err(ErroReforma::novo(
            format!(
                "pRedutor {} fora de 0 <= pRedutor < 100 (art. 472 LC 214/2025)",
                fmt4(red)
            ),
            "pRedutor",
        ));
    }
    let ente = match cg.get("tp_ente").filter(|x| !x.is_null()) {
        None => None,
        Some(v) => {
            let t = match v {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.trim().to_string(),
                _ => String::new(),
            };
            if !["1", "2", "3", "4", "5", "6"].contains(&t.as_str()) {
                return Err(ErroReforma::novo(
                    format!("compra_gov tp_ente {v}: tpEnteGov 1 Uniao, 2 Estado, 3 DF, 4 Municipio, 5 consorcio publico, 6 CGIBS (XSD TEnteGov)"),
                    "tp_ente",
                ));
            }
            t.parse::<i64>().ok()
        }
    };
    let Some(t) = cg.get("trib").filter(|x| !x.is_null()) else {
        return Ok((red, None, ente));
    };
    let tr = || {
        ErroReforma::novo("gTribCompraGov: informe ibs_uf, ibs_mun e cbs, cada um {p, v} (XSD TTribCompraGov, os 6 campos 1-1)",
                          "gTribCompraGov")
    };
    let to = t.as_object().ok_or_else(tr)?;
    if to.len() != 3
        || !["ibs_uf", "ibs_mun", "cbs"]
            .iter()
            .all(|k| to.contains_key(*k))
    {
        return Err(tr());
    }
    let mut out = [(0i64, 0i64); 3];
    for (i, nome) in ["ibs_uf", "ibs_mun", "cbs"].iter().enumerate() {
        let d = &to[*nome];
        let (p, v) = (os(d, "p"), os(d, "v"));
        let (Some(2), Some(p), Some(v)) = (
            d.as_object().map(serde_json::Map::len),
            preenchido(&p),
            preenchido(&v),
        ) else {
            return Err(ErroReforma::novo(
                format!("gTribCompraGov/{nome}: informe p (aliquota, %) e v (valor)"),
                "gTribCompraGov",
            ));
        };
        let p = p4(p, &format!("pAliq {nome}"))?;
        let v = c2(v, &format!("vTrib {nome}"))?;
        if p < 0 || v < 0 {
            return Err(ErroReforma::novo(
                format!("gTribCompraGov/{nome}: aliquota ou valor negativo"),
                "gTribCompraGov",
            ));
        }
        out[i] = (p, v);
    }
    Ok((red, Some(out), ente))
}

/// No Simples sem regime regular o item nao leva o `gIBSCBS` (NT 2026.005, secao 2.3): o que so' existe dentro dele
/// (diferimento, devolucao, tributacao regular, credito presumido, compra governamental) nao pode vir no pedido.
pub(crate) fn sem_g_ibscbs(e: &EntradaItem) -> Resultado<()> {
    let pedidos = [
        (e.p_dif.is_some(), "p_dif"),
        (e.p_dev_cbs.is_some(), "p_dev_cbs"),
        (e.trib_regular.is_some(), "trib_regular"),
        (e.cred_pres.is_some(), "cred_pres"),
        (e.compra_gov.is_some(), "compra_gov"),
    ];
    match pedidos.iter().find(|p| p.0) {
        Some((_, nome)) => Err(ErroReforma::novo(
            format!(
                "{nome} so' existe dentro do gIBSCBS e o Simples sem regime regular do IBS/CBS nao o informa (NT 2026.005, \n                 secao 2.3): tire o campo do item"
            ),
            "gIBSCBS",
        )),
        None => Ok(()),
    }
}
