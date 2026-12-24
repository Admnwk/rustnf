// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Monofasia (`gIBSCBSMono`, CST 620): subgrupos por tributo e modalidade do ano.

use super::super::aliquotas::{mono_modalidade, Modalidade};
use super::super::tabela::ClassTrib;
use super::super::{fmt2, fmt4, ErroReforma, Resultado};
use super::entrada::{falta, preenchido};
use super::*;

pub(crate) fn q4m(s: &str, campo: &str) -> Resultado<i64> {
    p4(s, campo)
}

/// (valor do subgrupo em centavos) -- ad rem: q (x10000) x ad_rem (x10000) -> /1e6 centavos.
pub(crate) fn ad_rem_v(q: i64, ar: i64) -> i64 {
    div_arred(q as i128 * ar as i128, 1_000_000) as i64
}

pub(crate) struct ValMono {
    mono: i64,
    reten: i64,
    ret: i64,
}

#[must_use]
pub fn regra_mono(trib: &str, modal: Modalidade, sub: Option<&str>, sufixo: &str) -> String {
    let (grupo, n) = match (trib, modal) {
        ("ibs", Modalidade::AdRem) => ("UB85a", 86),
        ("ibs", Modalidade::AdValorem) => ("UB90", 91),
        (_, Modalidade::AdRem) => ("UB95a", 96),
        _ => ("UB100", 101),
    };
    match sub {
        None => format!("{grupo}-{sufixo}"),
        Some(s) => {
            let i = ["padrao", "reten", "ret", "pbio"]
                .iter()
                .position(|x| *x == s)
                .unwrap_or(0);
            format!("UB{}-{sufixo}", n + i)
        }
    }
}

pub(crate) fn mono_trib(
    trib: &str,
    modal: Modalidade,
    m: &MonoTrib,
    k: &ClassTrib,
) -> Resultado<(Vec<No>, ValMono)> {
    let tt = if trib == "ibs" { "IBS" } else { "CBS" };
    let grupo = match (trib, modal) {
        ("ibs", Modalidade::AdRem) => "gIBSMonoAdRem",
        ("ibs", Modalidade::AdValorem) => "gIBSMonoAdValorem",
        (_, Modalidade::AdRem) => "gCBSMonoAdRem",
        _ => "gCBSMonoAdValorem",
    };
    for (sub, exige, tem) in [
        ("padrao", k.ind_g_mono_padrao, m.padrao.is_some()),
        ("reten", k.ind_g_mono_reten, m.reten.is_some()),
        ("ret", k.ind_g_mono_ret, m.ret.is_some()),
        ("pbio", k.ind_gp_bio_diferenca, m.pbio.is_some()),
    ] {
        if exige && !tem {
            let r = regra_mono(trib, modal, Some(sub), "10");
            return Err(ErroReforma::novo(format!("cClassTrib {} exige o subgrupo de monofasia '{sub}' do {tt} -- NT 2025.002 {r}", k.codigo), r));
        }
        if !exige && tem {
            let r = regra_mono(trib, modal, Some(sub), "20");
            return Err(ErroReforma::novo(format!("cClassTrib {} NAO permite o subgrupo de monofasia '{sub}' do {tt} -- NT 2025.002 {r}", k.codigo), r));
        }
    }
    // o valor que falta no subgrupo e' recusado, em vez de sair 0,00 como se informado
    let exige = |x: &Option<String>, sub: &str, k: &str| -> Resultado<String> {
        preenchido(x)
            .map(str::to_string)
            .ok_or_else(|| falta(&format!("mono.{trib}.{sub}"), k))
    };
    let mut nos = Vec::new();
    let mut v = ValMono {
        mono: 0,
        reten: 0,
        ret: 0,
    };
    for (sub, d) in [("padrao", &m.padrao), ("reten", &m.reten)] {
        let Some(d) = d else { continue };
        let suf = if sub == "padrao" { "" } else { "Reten" };
        let gnome = if sub == "padrao" {
            "gMonoPadrao"
        } else {
            "gMonoReten"
        };
        let val;
        if modal == Modalidade::AdRem {
            let q = q4m(&exige(&d.q, sub, "q")?, "qBCMono")?;
            let ar = p4(&exige(&d.ad_rem, sub, "ad_rem")?, "adRem")?;
            val = ad_rem_v(q, ar);
            nos.push(g(
                gnome,
                vec![
                    f(&format!("qBCMono{suf}"), fmt4(q)),
                    f(&format!("adRem{tt}{suf}"), fmt4(ar)),
                    f(&format!("v{tt}Mono{suf}"), fmt2(val)),
                ],
            ));
        } else if trib == "ibs" && sub == "padrao" {
            let vb = c2(&exige(&d.vbc, sub, "vbc")?, "vBCMono")?;
            let puf = p4(&exige(&d.p_uf, sub, "p_uf")?, "pAliqMonoUF")?;
            let pmun = p4(&exige(&d.p_mun, sub, "p_mun")?, "pAliqMonoMun")?;
            let (vuf, vmun) = (aplica(vb, puf), aplica(vb, pmun));
            val = vuf + vmun;
            nos.push(g(
                gnome,
                vec![
                    f("vBCMono", fmt2(vb)),
                    f("pAliqMonoUF", fmt4(puf)),
                    f("vIBSMonoUF", fmt2(vuf)),
                    f("pAliqMonoMun", fmt4(pmun)),
                    f("vIBSMonoMun", fmt2(vmun)),
                    f("vIBSMono", fmt2(val)),
                ],
            ));
        } else {
            let vb = c2(&exige(&d.vbc, sub, "vbc")?, "vBCMono")?;
            let p = p4(&exige(&d.p, sub, "p")?, "pAliqMono")?;
            val = aplica(vb, p);
            let tag_p = if trib == "cbs" && sub == "padrao" {
                "pAliqMonoCBS"
            } else {
                "pAliqMonoReten"
            };
            nos.push(g(
                gnome,
                vec![
                    f(&format!("vBCMono{suf}"), fmt2(vb)),
                    f(tag_p, fmt4(p)),
                    f(&format!("v{tt}Mono{suf}"), fmt2(val)),
                ],
            ));
        }
        if sub == "padrao" {
            v.mono = val;
        } else {
            v.reten = val;
        }
    }
    if let Some(r) = &m.ret {
        v.ret = c2(&exige(&r.v, "ret", "v")?, "vMonoRet")?;
        nos.push(g(
            "gMonoRet",
            vec![f(&format!("v{tt}MonoRet"), fmt2(v.ret))],
        ));
    }
    if let Some(d) = &m.pbio {
        let q = q4m(&exige(&d.q, "pbio", "q")?, "qBCBioComb")?;
        let val = match preenchido(&d.ad_rem) {
            Some(a) => ad_rem_v(q, p4(a, "adRem")?),
            None => c2(&exige(&d.v, "pbio", "v")?, "vDiferenca")?,
        };
        nos.push(g(
            "gpBioDiferenca",
            vec![
                f("qBCBioComb", fmt4(q)),
                f(&format!("v{tt}Diferenca"), fmt2(val)),
            ],
        ));
    }
    Ok((
        if nos.is_empty() {
            vec![]
        } else {
            vec![g(grupo, nos)]
        },
        v,
    ))
}

/// A outra modalidade (ad rem <-> ad valorem).
fn outra(m: Modalidade) -> Modalidade {
    if m == Modalidade::AdRem {
        Modalidade::AdValorem
    } else {
        Modalidade::AdRem
    }
}

/// Monofasia do item. `ano` decide a modalidade do IBS e `ano_cbs` a da CBS (na homologacao de janeiro e fevereiro de
/// 2027 os dois diferem). `cbs_as_duas`: a CBS aceita tambem a modalidade que nao e' a do ano -- ad rem em 2026 na
/// homologacao (excecao da UB95a-10 e da UB100-20) e, em janeiro e fevereiro de 2027, na producao; ou ad valorem de 2027 em diante quando a nota referencia NF-e de
/// antes de 2027 (excecoes 1 e 2 da UB95a-20 e da UB100-10, NT 2025.002 v1.60). A modalidade usada e' a do subgrupo
/// informado (`q` = ad rem).
pub(crate) fn mono(
    m: &Mono,
    ano: i32,
    ano_cbs: i32,
    k: &ClassTrib,
    cbs_as_duas: bool,
) -> Resultado<(Vec<No>, MonoTot)> {
    let (mi, mc) = (mono_modalidade(ano).0, mono_modalidade(ano_cbs).1);
    let mut nos = Vec::new();
    let mut tot = MonoTot::default();
    for (trib, ano, modal_ano, mt) in [("ibs", ano, mi, &m.ibs), ("cbs", ano_cbs, mc, &m.cbs)] {
        let v = if let Some(mt) = mt.as_ref().filter(|m| !m.vazio()) {
            let subs: Vec<_> = [&mt.padrao, &mt.reten].into_iter().flatten().collect();
            let informada = subs.first().map(|d| {
                if d.q.is_some() {
                    Modalidade::AdRem
                } else {
                    Modalidade::AdValorem
                }
            });
            let modal = match informada {
                Some(x) if x != modal_ano && trib == "cbs" && cbs_as_duas => x,
                _ => modal_ano,
            };
            for d in subs {
                if d.q.is_some() != (modal == Modalidade::AdRem) {
                    let errado = outra(modal);
                    let r = regra_mono(trib, errado, None, "10");
                    return Err(ErroReforma::novo(
                        format!(
                            "monofasia do {} em {ano} tem outra modalidade (NT 2025.002 {r})",
                            trib.to_uppercase()
                        ),
                        r,
                    ));
                }
            }
            let (n, v) = mono_trib(trib, modal, mt, k)?;
            nos.extend(n);
            v
        } else {
            // de 2027 em diante, a nota que referencia NF-e de antes de 2027 nao e' obrigada ao grupo da CBS (excecoes
            // da UB95a-20); em 2026 a homologacao so' dispensa o ad valorem com o ad rem informado (UB100-20)
            let dispensada = trib == "cbs" && cbs_as_duas && ano > 2026;
            if !dispensada
                && (k.ind_g_mono_padrao
                    || k.ind_g_mono_reten
                    || k.ind_g_mono_ret
                    || k.ind_gp_bio_diferenca)
            {
                let r = regra_mono(trib, modal_ano, None, "20");
                return Err(ErroReforma::novo(
                    format!(
                        "cClassTrib {} exige a monofasia do {} -- NT 2025.002 {r}",
                        k.codigo,
                        trib.to_uppercase()
                    ),
                    r,
                ));
            }
            ValMono {
                mono: 0,
                reten: 0,
                ret: 0,
            }
        };
        if trib == "ibs" {
            (tot.v_ibs_mono, tot.v_ibs_mono_reten, tot.v_ibs_mono_ret) = (v.mono, v.reten, v.ret);
        } else {
            (tot.v_cbs_mono, tot.v_cbs_mono_reten, tot.v_cbs_mono_ret) = (v.mono, v.reten, v.ret);
        }
    }
    tot.vtot_ibs = tot.v_ibs_mono + tot.v_ibs_mono_reten;
    tot.vtot_cbs = tot.v_cbs_mono + tot.v_cbs_mono_reten;
    nos.push(f("vTotIBSMonoItem", fmt2(tot.vtot_ibs)));
    nos.push(f("vTotCBSMonoItem", fmt2(tot.vtot_cbs)));
    Ok((nos, tot))
}
