// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Leiaute da Reforma Tributaria (NT 2026.010 v1.10): o que muda no DANFE com o IBS, a CBS e o Imposto Seletivo.
//!
//! * item 4.1: bloco "Total do IBS/CBS/IS" logo depois do "Total do ICMS/IPI";
//! * item 4.2: o CRT no quadro do emitente e o campo reservado ao tipo de regime de apuracao (sem conteudo: a tag
//!   sera publicada em NT futura);
//! * item 4.3: no quadro dos produtos, a classificacao tributaria e as bases, aliquotas e valores por item; com o
//!   grupo `gRed` (reducao de aliquota ou compra governamental) imprime-se a aliquota efetiva (`pAliqEfet`), sem ele
//!   a aliquota vigente; o Imposto Seletivo fica com `pIS`;
//! * item 4.4: item com o grupo monofasico (`gIBSCBSMono`) imprime as bases, aliquotas e valores desse grupo no lugar
//!   do IBS/CBS geral; Ad Rem com base em quantidade e aliquota em reais por unidade, sem `%`;
//! * item 4.5: IS Ad Rem (`adRemIS`) com a quantidade e a unidade tributaveis, distinto do Ad Valorem (`pIS`);
//! * item 4.6: quadros e campos facultativos (FCP, DIFAL, monofasia, ISSQN, transporte, fatura) so' aparecem quando o
//!   XML traz a informacao; na linha que aparece, o campo sem informacao fica em branco;
//! * item 4.7: QR Code do `infNFeSupl`, quando existe;
//! * itens 4.8 a 4.11: valores comerciais com os tributos (modulo `nfe::comercial`) e o total da nota = `vNFTot`.

use serde_json::{json, Value};

use super::formato::{brl, casas_unitario, pct, qtd};
use super::{conteudo, ErroDanfe};
use crate::nfe::comercial;
use crate::nfe::modelo::{Item, Nfe};
use crate::nfe::{Decimal, Grupo};

/// Descricao do CRT no quadro do emitente (NT 2026.010, item 4.2; tabela do `CRT` do Anexo I).
fn crt_descricao(crt: &str) -> String {
    match crt {
        "1" => "1 - SIMPLES NACIONAL".into(),
        "2" => "2 - SIMPLES NACIONAL - EXCESSO DE SUBLIMITE DE RECEITA BRUTA".into(),
        "3" => "3 - REGIME NORMAL".into(),
        "4" => "4 - SIMPLES NACIONAL - MEI".into(),
        outro => outro.into(),
    }
}

fn v(g: Option<&Grupo>, tag: &str) -> Option<Decimal> {
    Some(
        g.and_then(|g| g.valores.get(tag).copied())
            .unwrap_or(Decimal::ZERO),
    )
}

fn positivo(d: Option<Decimal>) -> bool {
    d.is_some_and(|d| d != Decimal::ZERO)
}

/// NT 2026.010, item 4.3: com o grupo `gRed` informado imprime-se `pAliqEfet`; sem ele, a aliquota vigente.
fn aliquota(ib: Option<&Grupo>, sub: &str, tag: &str) -> Option<Decimal> {
    let Some(g) = ib else {
        return Some(Decimal::ZERO);
    };
    let base = format!("gIBSCBS/{sub}/");
    if g.valores
        .keys()
        .chain(g.textos.keys())
        .any(|k| k.starts_with(&format!("{base}gRed/")))
    {
        return v(ib, &format!("{base}gRed/pAliqEfet"));
    }
    v(ib, &format!("{base}{tag}"))
}

fn par(r1: &str, v1: String, r2: &str, v2: String) -> Value {
    json!([[r1, v1], [r2, v2]])
}

/// Linha de aliquotas ou valores com um campo so', na largura inteira da coluna.
fn um(r: &str, valor: String) -> Value {
    json!([[r, valor]])
}

fn campo(rotulo: &str, valor: String) -> Value {
    json!([rotulo, valor])
}

/// O grupo tem alguma folha que comeca com `prefixo`?
fn tem(g: &Grupo, prefixo: &str) -> bool {
    g.valores
        .keys()
        .chain(g.textos.keys())
        .any(|k| k.starts_with(prefixo))
}

/// Aliquota especifica (NT 2026.010 v1.10, itens 4.4 e 4.5): valor por unidade de medida, em reais e sem `%`;
/// `unidade` (a `uTrib` do IS) vai depois da barra.
fn especifica(v: Option<Decimal>, unidade: &str) -> String {
    let p = pct(v);
    let n = p.trim_end_matches('%');
    if unidade.is_empty() {
        format!("R$ {n}")
    } else {
        format!("R$ {n}/{unidade}")
    }
}

/// Bases, aliquotas e valores que um grupo poe no quadro do item.
#[derive(Default)]
struct Linhas {
    bases: Vec<Value>,
    aliquotas: Vec<Value>,
    valores: Vec<Value>,
}

/// O grupo monofasico do item (NT 2026.010 v1.10, item 4.4; grupos do `gIBSCBSMono` no PL_010i): no XSD ele e o
/// `gIBSCBS` sao alternativos, entao estas linhas tomam o lugar das do IBS/CBS geral. Ad Rem: base em quantidade e
/// aliquota em reais por unidade; Ad Valorem: base em reais e aliquota em `%`.
fn mono(g: &Grupo) -> Linhas {
    let mut l = Linhas::default();
    for t in ["IBS", "CBS"] {
        let rem = format!("gIBSCBSMono/g{t}MonoAdRem/");
        let val = format!("gIBSCBSMono/g{t}MonoAdValorem/");
        let (pre, ad_rem) = if tem(g, &rem) {
            (rem, true)
        } else if tem(g, &val) {
            (val, false)
        } else {
            continue;
        };
        let x = |k: &str| v(Some(g), &format!("{pre}{k}"));
        let ha = |sub: &str| tem(g, &format!("{pre}{sub}/"));
        if ha("gMonoPadrao") {
            let r = format!("{t} MONO");
            if ad_rem {
                l.bases.push(campo(&r, qtd(x("gMonoPadrao/qBCMono"))));
                l.aliquotas
                    .push(um(&r, especifica(x(&format!("gMonoPadrao/adRem{t}")), "")));
                l.valores
                    .push(um(&r, brl(x(&format!("gMonoPadrao/v{t}Mono")), 2)));
            } else if t == "IBS" {
                l.bases.push(campo(&r, brl(x("gMonoPadrao/vBCMono"), 2)));
                for (rr, aliq, valor) in [
                    ("IBS MONO UF", "pAliqMonoUF", "vIBSMonoUF"),
                    ("IBS MONO MUN", "pAliqMonoMun", "vIBSMonoMun"),
                ] {
                    l.aliquotas
                        .push(um(rr, pct(x(&format!("gMonoPadrao/{aliq}")))));
                    l.valores
                        .push(um(rr, brl(x(&format!("gMonoPadrao/{valor}")), 2)));
                }
            } else {
                l.bases.push(campo(&r, brl(x("gMonoPadrao/vBCMono"), 2)));
                l.aliquotas.push(um(&r, pct(x("gMonoPadrao/pAliqMonoCBS"))));
                l.valores.push(um(&r, brl(x("gMonoPadrao/vCBSMono"), 2)));
            }
        }
        if ha("gMonoReten") {
            let r = format!("{t} RETENÇÃO");
            if ad_rem {
                l.bases.push(campo(&r, qtd(x("gMonoReten/qBCMonoReten"))));
                l.aliquotas.push(um(
                    &r,
                    especifica(x(&format!("gMonoReten/adRem{t}Reten")), ""),
                ));
            } else {
                l.bases
                    .push(campo(&r, brl(x("gMonoReten/vBCMonoReten"), 2)));
                l.aliquotas
                    .push(um(&r, pct(x("gMonoReten/pAliqMonoReten"))));
            }
            l.valores
                .push(um(&r, brl(x(&format!("gMonoReten/v{t}MonoReten")), 2)));
        }
        if ha("gMonoRet") {
            let r = format!("{t} RETIDO ANT.");
            l.valores
                .push(um(&r, brl(x(&format!("gMonoRet/v{t}MonoRet")), 2)));
        }
        if ha("gpBioDiferenca") {
            let r = format!("{t} DIF. BIO");
            l.bases.push(campo(&r, qtd(x("gpBioDiferenca/qBCBioComb"))));
            l.valores
                .push(um(&r, brl(x(&format!("gpBioDiferenca/v{t}Diferenca")), 2)));
        }
    }
    l
}

/// Bases, aliquotas e valores do item, ja formatados, e a classificacao `[NCM x] [cClassTrib y]` (NT 2026.010, itens
/// 4.3 a 4.5). Grupo ausente = zero. Aliquotas e valores vem em linhas de um ou dois campos.
fn tributos_item(it: &Item) -> Value {
    let imp = &it.imposto;
    // NT 2026.013: os valores do IS dentro do gIS
    let is_plano = imp.seletivo_plano();
    let (icms, ipi, is, ib) = (
        imp.icms.as_ref(),
        imp.ipi.as_ref(),
        is_plano.as_ref(),
        imp.ibscbs.as_ref(),
    );
    let mut clas = Vec::new();
    if !it.ncm.is_empty() {
        clas.push(format!("[NCM {}]", it.ncm));
    }
    if let Some(c) = ib.map(|g| g.texto("cClassTrib")).filter(|c| !c.is_empty()) {
        clas.push(format!("[cClassTrib {c}]"));
    }
    let d = |g: Option<&Grupo>, tag: &str| brl(v(g, tag), 2);
    let base_is = campo("IS", d(is, "vBCIS"));
    // NT 2026.010 v1.10, item 4.5: o Ad Rem do IS com a quantidade e a unidade tributaveis, separado do Ad Valorem
    let is_rem = is.filter(|g| g.valores.contains_key("adRemIS")).map(|g| {
        let u = g.texto("uTrib");
        let q = qtd(v(Some(g), "qTrib"));
        (
            campo("IS ESPEC.", format!("{q} {u}").trim_end().to_string()),
            um("IS ESPEC.", especifica(v(Some(g), "adRemIS"), u)),
        )
    });
    let mut l = match ib.filter(|g| tem(g, "gIBSCBSMono/")) {
        None => Linhas {
            bases: vec![campo("IBS / CBS", d(ib, "gIBSCBS/vBC")), base_is],
            aliquotas: vec![
                par(
                    "ICMS",
                    pct(v(icms, "pICMS")),
                    "CBS",
                    pct(aliquota(ib, "gCBS", "pCBS")),
                ),
                par(
                    "IBS UF",
                    pct(aliquota(ib, "gIBSUF", "pIBSUF")),
                    "IPI",
                    pct(v(ipi, "pIPI")),
                ),
                par(
                    "IBS MUN",
                    pct(aliquota(ib, "gIBSMun", "pIBSMun")),
                    "IS",
                    pct(v(is, "pIS")),
                ),
            ],
            valores: vec![
                par("ICMS", d(icms, "vICMS"), "CBS", d(ib, "gIBSCBS/gCBS/vCBS")),
                par(
                    "IBS UF",
                    d(ib, "gIBSCBS/gIBSUF/vIBSUF"),
                    "IPI",
                    d(ipi, "vIPI"),
                ),
                par(
                    "IBS MUN",
                    d(ib, "gIBSCBS/gIBSMun/vIBSMun"),
                    "IS",
                    d(is, "vIS"),
                ),
            ],
        },
        Some(g) => {
            let m = mono(g);
            let mut bases = m.bases;
            bases.push(base_is);
            let mut aliquotas = vec![
                par("ICMS", pct(v(icms, "pICMS")), "IPI", pct(v(ipi, "pIPI"))),
                um("IS", pct(v(is, "pIS"))),
            ];
            aliquotas.extend(m.aliquotas);
            let mut valores = vec![
                par("ICMS", d(icms, "vICMS"), "IPI", d(ipi, "vIPI")),
                um("IS", d(is, "vIS")),
            ];
            valores.extend(m.valores);
            Linhas {
                bases,
                aliquotas,
                valores,
            }
        }
    };
    if let Some((base, aliq)) = is_rem {
        l.bases.push(base);
        // logo depois da linha que tem o IS
        let pos = l
            .aliquotas
            .iter()
            .position(|r| r.as_array().is_some_and(|c| c.iter().any(|p| p[0] == "IS")))
            .map_or(l.aliquotas.len(), |p| p + 1);
        l.aliquotas.insert(pos, aliq);
    }
    let mut bases = vec![campo("ICMS", d(icms, "vBC"))];
    bases.extend(l.bases);
    bases.push(campo("IPI", d(ipi, "vBC")));
    json!({
        "bases": bases,
        "aliquotas": l.aliquotas,
        "valores": l.valores,
        "classificacao": clas.join(" "),
    })
}

/// "Valor total da nota" do leiaute RTC (NT 2026.010 v1.10, item 4.11): o `vNFTot` quando informado, senao o `vNF`.
pub(super) fn valor_total(nfe: &Nfe) -> Decimal {
    nfe.total
        .valor_total_com_tributos
        .unwrap_or_else(|| nfe.total.v("vNF"))
}

/// O campo de uma linha facultativa: com o valor quando `ha`; sem ele, so' o rotulo (item 4.6: "o campo nao devera
/// ser preenchido").
fn facultativo(rotulo: &str, ha: bool, valor: String) -> (bool, Value) {
    (ha, campo(rotulo, if ha { valor } else { String::new() }))
}

/// A linha facultativa inteira quando algum campo tem informacao; senao, nada.
fn linha(campos: Vec<(bool, Value)>) -> Value {
    if campos.iter().any(|(ha, _)| *ha) {
        Value::Array(campos.into_iter().map(|(_, c)| c).collect())
    } else {
        Value::Null
    }
}

/// O bloco do leiaute RTC: CRT, totais em tres blocos (linhas facultativas so' com dado), condicionais e itens.
pub(super) fn dados(nfe: &Nfe) -> Result<Value, ErroDanfe> {
    let t = &nfe.total;
    let pos = |k: &str| positivo(Some(t.v(k)));
    let tib = t.ibscbs_tot.as_ref();
    let tv = |k: &str| brl(v(tib, k), 2);
    let b = |k: &str| brl(Some(t.v(k)), 2);
    // item 4.6: vFCP e vFCPST sao obrigatorios no ICMSTot (vale o valor); os demais sao opcionais (vale a existencia)
    let fcp = linha(vec![
        facultativo("Valor do FCP", pos("vFCP"), b("vFCP")),
        facultativo("Valor do FCP retido por ST", pos("vFCPST"), b("vFCPST")),
        facultativo(
            "Valor do DIFAL na UF de destino",
            t.tem("vICMSUFDest"),
            b("vICMSUFDest"),
        ),
        facultativo(
            "Valor do FCP na UF de destino",
            t.tem("vFCPUFDest"),
            b("vFCPUFDest"),
        ),
    ]);
    let mono_icms = linha(vec![
        facultativo(
            "BC do ICMS monofásico",
            t.tem("qBCMono"),
            qtd(Some(t.v("qBCMono"))),
        ),
        facultativo(
            "Valor do ICMS monofásico",
            t.tem("vICMSMono"),
            b("vICMSMono"),
        ),
        facultativo(
            "BC do ICMS monofásico por retenção",
            t.tem("qBCMonoReten"),
            qtd(Some(t.v("qBCMonoReten"))),
        ),
        facultativo(
            "Valor do ICMS monofásico por retenção",
            t.tem("vICMSMonoReten"),
            b("vICMSMonoReten"),
        ),
    ]);
    // gMono: vIBSMono/vCBSMono "quando informado o grupo"; a retencao, "quando houver tributacao monofasica sujeita a
    // retencao" (algum item com o gMonoReten, ou o total dela)
    let g_mono = tib.is_some_and(|g| tem(g, "gMono/"));
    let reten = g_mono
        && (positivo(v(tib, "gMono/vIBSMonoReten"))
            || positivo(v(tib, "gMono/vCBSMonoReten"))
            || nfe.itens.iter().any(|it| {
                it.imposto.ibscbs.as_ref().is_some_and(|g| {
                    g.valores
                        .keys()
                        .any(|k| k.starts_with("gIBSCBSMono/") && k.contains("/gMonoReten/"))
                })
            }));
    let mono_ibs = linha(vec![
        facultativo("Valor do IBS monofásico", g_mono, tv("gMono/vIBSMono")),
        facultativo("Valor da CBS monofásica", g_mono, tv("gMono/vCBSMono")),
        facultativo(
            "Valor do IBS monofásico por retenção",
            reten,
            tv("gMono/vIBSMonoReten"),
        ),
        facultativo(
            "Valor da CBS monofásica por retenção",
            reten,
            tv("gMono/vCBSMonoReten"),
        ),
    ]);
    let ver_issqn = t.issqn_tot.as_ref().is_some_and(|g| {
        ["vServ", "vBC", "vISS"]
            .iter()
            .any(|k| g.valor(k) != Decimal::ZERO)
    });
    let tr = nfe.transporte.as_ref();
    let tp = tr.and_then(|x| x.transportadora.as_ref());
    // item 4.6: o `modFrete` (X02) e' dado do quadro; o frete de 0 a 4 sai mesmo sem transportadora, placa e volumes
    let ver_transporte = tr.is_some_and(|x| {
        !matches!(x.modalidade_frete.as_str(), "" | "9")
            || tp.is_some_and(|p| !p.documento.is_empty() || !p.nome.is_empty())
            || x.veiculo.get("placa").is_some_and(|s| !s.is_empty())
            || !x.volumes.is_empty()
    });
    // itens 4.8 a 4.11: o preco com os tributos, derivado do XML quando a nota fecha; senao, os valores do XML
    let com = comercial::derivar(nfe);
    let itens: Vec<Value> = nfe
        .itens
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let (vun, vtot) = match com.as_ref().and_then(|c| c.itens.get(i)) {
                Some(c) => (brl(Some(c.unitario), c.casas), brl(Some(c.total), 2)),
                None => (
                    brl(it.valor_unitario, casas_unitario(it.valor_unitario)),
                    brl(it.valor_produto, 2),
                ),
            };
            json!({
                "desc": it.descricao, "adic": it.informacao_adicional,
                "cst": it.imposto.cst_icms(), "cfop": it.cfop,
                "qtd": qtd(it.quantidade), "un": it.unidade,
                "vun": vun, "vtot": vtot, "trib": tributos_item(it),
            })
        })
        .collect();
    let totais = match &com {
        Some(c) => {
            let f = |d: Decimal| brl(Some(d), 2);
            [
                f(c.produtos),
                f(c.frete),
                f(c.seguro),
                f(c.desconto),
                f(c.outros),
            ]
        }
        None => [b("vProd"), b("vFrete"), b("vSeg"), b("vDesc"), b("vOutro")],
    };
    let [produtos, frete, seguro, desconto, outros] = totais;
    let mut d = json!({
        "crt": crt_descricao(&nfe.emit.crt),
        "valores_comerciais": com.is_some(),
        "totais": [
            campo("Valor total dos produtos", produtos), campo("Valor do frete", frete),
            campo("Valor do seguro", seguro), campo("Desconto", desconto),
            campo("Outras despesas acessórias", outros)
        ],
        "vnf": brl(Some(valor_total(nfe)), 2),
        "icmsipi": [
            campo("Base de cálculo do ICMS", b("vBC")), campo("Valor do ICMS", b("vICMS")),
            campo("Base de cálculo do ICMS ST", b("vBCST")), campo("Valor do ICMS ST", b("vST")),
            campo("Valor do IPI", b("vIPI"))
        ],
        "fcp": fcp,
        "mono_icms": mono_icms,
        "ibscbs": [
            campo("Valor da CBS", tv("gCBS/vCBS")), campo("Valor do IBS UF", tv("gIBS/gIBSUF/vIBSUF")),
            campo("Valor do IBS município", tv("gIBS/gIBSMun/vIBSMun")),
            campo("Valor do imposto seletivo", brl(v(t.is_tot.as_ref(), "vIS"), 2))
        ],
        "mono_ibs": mono_ibs,
        "issqn": ver_issqn,
        "transporte": ver_transporte,
        "fatura": nfe.cobranca.as_ref().is_some_and(|c| !c.duplicatas.is_empty()),
        "itens": itens,
    });
    // a chave so' existe quando os precos sairam sem os tributos que o vNFTot soma (itens 4.8 a 4.13)
    if comercial::preco_sem_tributos(nfe, com.as_ref()) {
        d["precos_sem_tributos"] = json!(true);
    }
    Ok(d)
}

/// O leiaute RTC vale para a emissao a partir da vigencia da NT 2026.010 (`nt2026_010.danfe_rtc`), na data da
/// emissao no fuso da UF do emitente e no ambiente da nota.
pub(super) fn vigente(nfe: &Nfe) -> bool {
    use crate::nfe::montagem::na_uf;
    use crate::nfe::vigencias::{self, Ambiente};
    let Some(em) = nfe.ide.emissao.as_ref() else {
        return false;
    };
    let ambiente = if nfe.homologacao() {
        Ambiente::Homologacao
    } else {
        Ambiente::Producao
    };
    let dia = na_uf(&em.0, conteudo::uf_emitente(nfe)).date_naive();
    vigencias::inicio("nt2026_010.danfe_rtc", ambiente).is_some_and(|inicio| dia >= inicio)
}
