// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cabecalho da nota (`ide`) e as regras que olham o conjunto da nota: finalidade, nota de credito e de debito
//! (B25), compra governamental (BB), recebimento antecipado (NB01) e os grupos de tributo que cada tipo de nota leva.

use super::formato::*;
use super::modelo::*;
use super::*;

/// Grupo `ide`, na ordem do XSD PL_010h. A chave ja' vem pronta: `cNF` e `cDV` saem dela.
pub(crate) fn ide(x: &mut X, n: &Nota, chave: &str, uf: &str) -> Res<()> {
    let ra = n.remover_acento;
    x.abre("ide");
    x.t("cUF", &format!("{:02}", uf_codigo(uf).unwrap_or(0)));
    x.t("cNF", &chave[35..43]);
    x.t("natOp", &txt(&n.nat_op, "natOp", 60, 1, ra)?);
    x.t("mod", &n.modelo.to_string());
    x.t("serie", &n.serie.to_string());
    x.t("nNF", &n.numero.to_string());
    x.t("dhEmi", &dh(&n.emissao, uf));
    if let Some(s) = &n.saida {
        conferir_saida(n, s, uf)?;
        x.t("dhSaiEnt", &dh(s, uf));
    }
    if n.previsao_entrega.is_some() {
        // B10a: logo depois do dhSaiEnt (XSD PL_010h)
        x.t("dPrevEntrega", &prev_entrega(n, uf)?);
    }
    x.t("tpNF", &n.tp_nf.to_string());
    x.t("idDest", &n.id_dest.to_string());
    x.t("cMunFG", &digitos(&n.cmun_fg, "cMunFG", &[7])?);
    if let Some(c) = n.cmun_fg_ibs.as_ref().filter(|s| !s.is_empty()) {
        x.t("cMunFGIBS", &digitos(c, "cMunFGIBS", &[7])?);
    }
    x.t("tpImp", &tp_imp(n).to_string());
    x.t("tpEmis", &n.tp_emis.to_string());
    x.t("cDV", &chave[43..44]);
    x.t("tpAmb", &n.tp_amb.to_string());
    x.t("finNFe", &n.fin_nfe.to_string());
    let (deb, cred) = tipos(n)?;
    if let Some(d) = &deb {
        // PL_010h: logo depois do finNFe
        x.t("tpNFDebito", d);
    }
    if let Some(c) = &cred {
        x.t("tpNFCredito", c);
    }
    x.t("indFinal", &ind_final(n).to_string());
    x.t("indPres", &ind_pres(n).to_string());
    let pres = ind_pres(n);
    let com_intermed = matches!(pres, 2 | 3 | 4 | 9);
    match (super::ind_intermed(n), com_intermed) {
        (Some(i), true) if i == 0 || i == 1 => x.t("indIntermed", &i.to_string()),
        (Some(i), true) => {
            return Err(erro(
                format!("indIntermed invalido: {i} (0 sem intermediador ou site proprio, 1 site de terceiros)"),
                "indIntermed",
            ))
        }
        (Some(_), false) => {
            return Err(erro_r(
                format!("indIntermed so' vai com indPres 2, 3, 4 ou 9 (a nota tem {pres}) -- B25c-20"),
                "indIntermed",
                "435",
            ))
        }
        (None, _) => {}
    }
    if let Some(c) = &n.c_ind_op {
        // B25d: depois do indIntermed (XSD PL_010h)
        let c = digitos(c, "cIndOp", &[6])?;
        if let Some((cstat, msg)) =
            crate::reforma::indop::erro_nfe(&c, n.modelo, n.retirada.is_some())
        {
            return Err(erro_r(msg, "cIndOp", cstat));
        }
        x.t("cIndOp", &c);
    }
    x.t("procEmi", &n.proc_emi.to_string());
    x.t("verProc", &txt(&n.ver_proc, "verProc", 20, 1, true)?);
    let xj = n.x_just.as_ref().filter(|s| !s.is_empty());
    if n.tp_emis == 1 && (n.dh_cont.is_some() || xj.is_some()) {
        return Err(erro_r(
            "dhCont/xJust nao se informam na emissao normal (tpEmis 1)",
            "dhCont",
            "556",
        ));
    }
    if [2, 4, 5, 9].contains(&n.tp_emis) && (n.dh_cont.is_none() || xj.is_none()) {
        return Err(erro_r(
            format!(
                "contingencia (tpEmis {}): informe dhCont e xJust",
                n.tp_emis
            ),
            "dhCont",
            "557",
        ));
    }
    // SVC: o MOC 7.00, Anexo III, 2.1.3.5, manda gerar a NF-e com o motivo (xJust) e o inicio (dhCont) da contingencia, que
    // saem no DANFE. O Anexo I nao tem rejeicao para a falta deles nos tpEmis 6 e 7 (a 557 vale so' para 2, 4, 5 e 9):
    // por isso o erro nao leva codigo de rejeicao.
    if [6, 7].contains(&n.tp_emis) && (n.dh_cont.is_none() || xj.is_none()) {
        return Err(erro(
            format!(
                "contingencia SVC (tpEmis {}): informe dhCont e xJust, que saem no DANFE (MOC 7.00, Anexo III, 2.1.3.5)",
                n.tp_emis
            ),
            "dhCont",
        ));
    }
    if n.dh_cont.is_some() || xj.is_some() {
        let (Some(dc), Some(j)) = (&n.dh_cont, xj) else {
            return Err(erro(
                "contingencia: informe dhCont e xJust juntos",
                "dhCont",
            ));
        };
        x.t("dhCont", &dh(dc, uf));
        x.t("xJust", &txt(j, "xJust", 256, 15, ra)?);
    }
    if n.refs_nfe.len() > 999 {
        return Err(erro("NFref: maximo 999", "NFref"));
    }
    for c in &n.refs_nfe {
        if let Some(e) = erro_chave(c) {
            return Err(erro(format!("NFref/refNFe invalida: {e}"), "refNFe"));
        }
        x.abre("NFref");
        x.t("refNFe", &chave_dfe::limpar(c));
        x.fecha("NFref");
    }
    if let Some(cg) = compra_gov(n)? {
        // XSD PL_010h: depois do NFref (BB01)
        x.abre("gCompraGov");
        x.t("tpEnteGov", &cg.tp_ente.to_string());
        x.t(
            "pRedutor",
            &num(Dec::parse(&cg.p_redutor, "pRedutor")?, 4, "pRedutor")?,
        );
        x.t("tpOperGov", &cg.tp_oper.to_string());
        for c in &cg.refs {
            x.t("refDFeAnt", c);
        }
        x.fecha("gCompraGov");
    }
    if !n.pag_antecipado.is_empty() {
        // XSD PL_010h: ultimo filho do ide (BC01)
        if n.pag_antecipado.len() > 99 {
            return Err(erro("gPagAntecipado: maximo 99 refNFe", "gPagAntecipado"));
        }
        x.abre("gPagAntecipado");
        for c in &n.pag_antecipado {
            if let Some(e) = erro_chave(c) {
                return Err(erro(
                    format!("gPagAntecipado/refNFe invalida: {e}"),
                    "gPagAntecipado",
                ));
            }
            x.t("refNFe", &chave_dfe::limpar(c));
        }
        x.fecha("gPagAntecipado");
    }
    x.fecha("ide");
    Ok(())
}

/// Dominio do `tpNFDebito` (XSD `TTpNFDebito`; o 09 so' no PL_010i, ver [`debito_v160`]) e do `tpNFCredito`
/// (`TTpNFCredito`).
pub(crate) const TP_NF_DEBITO: [&str; 9] = ["01", "02", "03", "04", "05", "06", "07", "08", "09"];
pub(crate) const TP_NF_CREDITO: [&str; 6] = ["01", "02", "03", "04", "05", "06"];

/// (`tpNFDebito`, `tpNFCredito`) com 2 digitos, conferidos contra o `finNFe` (B25.1-10 e -20, B25.2-10 e -20).
pub(crate) fn tipos(n: &Nota) -> Res<(Option<String>, Option<String>)> {
    let um = |v: &Option<String>, nome: &str, dom: &[&str]| -> Res<Option<String>> {
        let Some(s) = v.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let t = format!("{s:0>2}");
        if !dom.contains(&t.as_str()) {
            return Err(erro(
                format!("{nome} invalido: '{s}' ({})", dom.join(", ")),
                nome,
            ));
        }
        Ok(Some(t))
    };
    let deb = um(&n.tp_nf_debito, "tpNFDebito", &TP_NF_DEBITO)?;
    let cred = um(&n.tp_nf_credito, "tpNFCredito", &TP_NF_CREDITO)?;
    if let Some(d) = &deb {
        if n.fin_nfe != 6 {
            return Err(erro_r(
                format!("tpNFDebito {d} so' na nota de debito (finNFe 6) -- B25.1-10"),
                "tpNFDebito",
                "1139",
            ));
        }
    }
    if n.fin_nfe == 6 && deb.is_none() {
        return Err(erro_r(
            "nota de debito (finNFe 6) sem tpNFDebito -- B25.1-20",
            "tpNFDebito",
            "1009",
        ));
    }
    if let Some(c) = &cred {
        if n.fin_nfe != 5 {
            return Err(erro_r(
                format!("tpNFCredito {c} so' na nota de credito (finNFe 5) -- B25.2-10"),
                "tpNFCredito",
                "1163",
            ));
        }
    }
    if n.fin_nfe == 5 && cred.is_none() {
        return Err(erro_r(
            "nota de credito (finNFe 5) sem tpNFCredito -- B25.2-20",
            "tpNFCredito",
            "1164",
        ));
    }
    Ok((deb, cred))
}

/// `gCompraGov` conferido: dominios do XSD (`TEnteGov` 1 a 6, `TOperCompraGov` 1 a 4, `refDFeAnt` de 0 a 99 chaves
/// de 44 digitos) e as regras BB05-10 a BB05-60 (NT 2025.002). O resto do BB05 (DV, UF, ano) e' do `conferir`.
pub(crate) fn compra_gov(n: &Nota) -> Res<Option<CompraGov>> {
    let Some(cg) = &n.compra_gov else {
        return Ok(None);
    };
    let (ente, oper) = (cg.tp_ente, cg.tp_oper);
    if !(1..=6).contains(&ente) {
        return Err(erro(
            format!("tpEnteGov invalido: {ente} (1 a 6)"),
            "tpEnteGov",
        ));
    }
    if !(1..=4).contains(&oper) {
        return Err(erro(
            format!("tpOperGov invalido: {oper} (1 a 4)"),
            "tpOperGov",
        ));
    }
    let red = Dec::parse(&cg.p_redutor, "pRedutor")?;
    if red.negativo() || !Dec::parse("100", "pRedutor")?.maior(red) {
        return Err(erro(
            format!(
                "pRedutor {} fora de 0 <= pRedutor < 100 (art. 472 LC 214/2025)",
                cg.p_redutor.trim()
            ),
            "pRedutor",
        ));
    }
    let refs: Vec<String> = cg.refs.iter().map(|c| chave_dfe::limpar(c)).collect();
    if refs.len() > 99 {
        return Err(erro("gCompraGov: maximo 99 refDFeAnt", "refDFeAnt"));
    }
    for (i, c) in refs.iter().enumerate() {
        // o `TChDFeRTC` aceita as letras do CNPJ alfanumerico
        if chave_dfe::decompor(c, false).is_err() {
            return Err(erro_r(
                format!(
                    "refDFeAnt {} com tamanho/formato invalido (44 digitos) -- BB05-60",
                    i + 1
                ),
                "refDFeAnt",
                "1203",
            ));
        }
    }
    if (oper == 1 || oper == 4) && !refs.is_empty() {
        let (rv, rej) = if oper == 1 {
            ("10", "1195")
        } else {
            ("50", "1199")
        };
        return Err(erro_r(
            format!("tpOperGov {oper} nao referencia DF-e anterior -- BB05-{rv}"),
            "refDFeAnt",
            rej,
        ));
    }
    if (oper == 2 || oper == 3) && refs.is_empty() {
        let (rv, rej) = if oper == 2 {
            ("20", "1196")
        } else {
            ("40", "1198")
        };
        return Err(erro_r(
            format!("tpOperGov {oper} exige o DF-e anterior (refDFeAnt) -- BB05-{rv}"),
            "refDFeAnt",
            rej,
        ));
    }
    if oper == 2 && refs.len() > 1 {
        return Err(erro_r(
            "tpOperGov 2 referencia UM DF-e anterior -- BB05-30",
            "refDFeAnt",
            "1197",
        ));
    }
    Ok(Some(CompraGov {
        tp_ente: ente,
        p_redutor: cg.p_redutor.clone(),
        tp_oper: oper,
        refs,
    }))
}

pub(crate) fn tp_oper(n: &Nota) -> Option<i64> {
    n.compra_gov.as_ref().map(|c| c.tp_oper)
}

/// UB82a-10 (1141), UB82a-30 (1144), o mesmo `pRedutor` (UB28-10, 1035) e, de 2027 em diante, o mesmo `tpEnteGov` na
/// nota e no item. A BB02-10 (1008, aliquota dos outros entes zerada de 2027 em diante) saiu na NT 2025.002 v1.60 (1a
/// onda, producao 14/12/2026); no lugar, o art. 473 por ente de 2027-2028 (UB18-20/UB37-20/UB56-20 exc. 6), que o
/// `reforma::calculo` aplica e confere com o ente: aqui so' se confere que o item foi calculado com o ente da nota.
pub(crate) fn compra_gov_item(n: &Nota, it: &Item, k: &str) -> Res<()> {
    let Some(ib) = &it.ibscbs else { return Ok(()) };
    let tem_trib = ib.trib_compra_gov.is_some();
    let Some(cg) = &n.compra_gov else {
        if tem_trib || ib.p_redutor.is_some() {
            return Err(erro_r(format!("{k}item com compra governamental (gTribCompraGov/pRedutor) e a nota sem gCompraGov -- \
                                       UB82a-30"), "gTribCompraGov", "1144"));
        }
        return Ok(());
    };
    let com_grupo = ib.grupo == Some("gIBSCBS");
    if com_grupo && !tem_trib {
        return Err(erro_r(
            format!(
                "{k}compra governamental: o item com gIBSCBS leva o gTribCompraGov -- informe o \
                                   compra_gov do item (p_redutor e trib) -- UB82a-10"
            ),
            "gTribCompraGov",
            "1141",
        ));
    }
    let red_nota = Dec::parse(&cg.p_redutor, "pRedutor")?;
    let red_item = Dec {
        m: i128::from(ib.p_redutor.unwrap_or(0)),
        e: 4,
    };
    if com_grupo && !red_item.menos(red_nota).eh_zero() {
        return Err(erro_r(format!("{k}pRedutor do item ({}) difere do gCompraGov ({}): o pAliqEfet sai errado -- UB28-10",
                                  red_item.fixo(4), cg.p_redutor.trim()),
                          "pRedutor", "1035"));
    }
    if com_grupo && ib.ano >= 2027 && ib.tp_ente_gov != Some(cg.tp_ente) {
        let item = ib
            .tp_ente_gov
            .map_or_else(|| "nenhum".to_string(), |x| x.to_string());
        return Err(erro(format!("{k}item calculado com tpEnteGov {item} e a nota tem {}: a aliquota do art. 473 (2027-2028) \
                                 depende do ente -- informe compra_gov.tp_ente no item ou monte pelo pedido JSON -- NT \
                                 2025.002 v1.60 UB18-20/UB37-20/UB56-20 exc. 6", cg.tp_ente),
                        "tpEnteGov"));
    }
    Ok(())
}

/// Os codigos do `ide` que o leiaute fecha numa lista: fora dela a SEFAZ recusa o esquema, sem dizer qual campo.
pub(crate) fn codigos(n: &Nota) -> Res<()> {
    let um_de = |v: i64, campo: &str, aceitos: &[i64]| {
        if aceitos.contains(&v) {
            return Ok(());
        }
        let l: Vec<String> = aceitos.iter().map(ToString::to_string).collect();
        Err(erro(
            format!("{campo} invalido: {v} (use {})", l.join(", ")),
            campo,
        ))
    };
    um_de(n.tp_nf, "tpNF", &[0, 1])?;
    um_de(n.id_dest, "idDest", &[1, 2, 3])?;
    um_de(tp_imp(n), "tpImp", &[0, 1, 2, 3, 4, 5, 6])?;
    um_de(n.tp_amb, "tpAmb", &[1, 2])?;
    um_de(n.fin_nfe, "finNFe", &[1, 2, 3, 4, 5, 6])?;
    um_de(ind_final(n), "indFinal", &[0, 1])?;
    um_de(ind_pres(n), "indPres", &[0, 1, 2, 3, 4, 5, 9])?;
    um_de(n.proc_emi, "procEmi", &[0, 1, 2, 3, 4])
}

/// Regras do `finNFe` 5 e 6 que nao dependem do documento referenciado (NT 2025.002 v1.53): B25-110, B25-120 e
/// B25.2-30.
pub(crate) fn finalidade(n: &Nota, ano: i32) -> Res<()> {
    let (_, cred) = tipos(n)?;
    if n.fin_nfe == 5 && n.tp_nf != 0 {
        // B25-110; o B25.2-40/1152 (credito 03 de saida) cai aqui antes
        return Err(erro_r(
            "nota de credito (finNFe 5) e' de entrada (tpNF 0) -- B25-110",
            "tpNF",
            "1161",
        ));
    }
    if n.fin_nfe == 6 && n.tp_nf != 1 {
        return Err(erro_r(
            "nota de debito (finNFe 6) e' de saida (tpNF 1) -- B25-120",
            "tpNF",
            "1162",
        ));
    }
    if cred.as_deref() == Some("02") && ano < 2029 {
        return Err(erro_r("tpNFCredito 02 (credito presumido de IBS na ZFM) so' a partir de janeiro/2029 -- B25.2-30",
                          "tpNFCredito", "1145"));
    }
    Ok(())
}

/// `tpNFDebito` pela data do `dhEmi` (fuso da UF), NT 2025.002 v1.60: o 09 (retorno por recusa parcial na entrega,
/// emitido pelo destinatario) so' existe no schema PL_010i (antes, rejeicao 225); o 03 e o 08 ficam bloqueados a
/// partir do 1o lote de regras da v1.60 (B25.1-30, rejeicao 1289).
pub(crate) fn debito_v160(n: &Nota, dia: NaiveDate) -> Res<()> {
    let (deb, _) = tipos(n)?;
    let amb = if n.tp_amb == 1 {
        "producao"
    } else {
        "homologacao"
    };
    match deb.as_deref() {
        Some("09") => {
            let inicio = vigencia("pl_010i", n.tp_amb);
            if dia < inicio {
                return Err(erro_r(
                    format!(
                        "tpNFDebito 09 (retorno por recusa parcial na entrega) so' existe no schema da SEFAZ a partir \
                         de {} ({amb}; NT 2025.002 v1.60, pacote PL_010i): antes disso e' a rejeicao 225",
                        inicio.format("%d/%m/%Y")
                    ),
                    "tpNFDebito",
                    "225",
                ));
            }
        }
        Some(d @ ("03" | "08")) => {
            let inicio = vigencia("nt2025_002.v1_60", n.tp_amb);
            if dia >= inicio {
                return Err(erro_r(
                    format!(
                        "tpNFDebito {d} bloqueado a partir de {} ({amb}) -- NT 2025.002 v1.60 B25.1-30",
                        inicio.format("%d/%m/%Y")
                    ),
                    "tpNFDebito",
                    "1289",
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

/// B25-80 (1001): na nota de credito ou de debito (e no recebimento do pagamento da compra governamental) os grupos
/// de tributo classico que o item PODE levar; `None` = sem restricao. Segue as excecoes 1 a 4 da regra (NT 2025.002 e
/// NT 2026.008).
pub(crate) fn classicos_permitidos(n: &Nota, ano: i32) -> Res<Option<Vec<&'static str>>> {
    if n.fin_nfe != 5 && n.fin_nfe != 6 && tp_oper(n) != Some(2) {
        return Ok(None);
    }
    let (deb, cred) = tipos(n)?;
    let (deb, cred) = (deb.as_deref(), cred.as_deref());
    if matches!(cred, Some("03") | Some("04") | Some("06"))
        || matches!(deb, Some("07") | Some("09"))
    {
        return Ok(None); // excecao 1 (o debito 09 entra na v1.60)
    }
    if deb == Some("06") {
        let mut v = vec!["IPI", "ICMSPrevistoPagtoAntecip"]; // excecoes 3 e 4
        if ano == 2026 {
            v.extend(["PIS", "COFINS"]); // excecao 2
        }
        return Ok(Some(v));
    }
    Ok(Some(Vec::new()))
}

pub(crate) fn cclass_deb_cred(ct: &str) -> Option<(Option<&'static str>, Option<&'static str>)> {
    Some(match ct {
        "410030" => (Some("07"), None),
        "800001" => (Some("05"), Some("05")),
        "800002" => (Some("01"), None),
        "810001" => (None, Some("02")),
        "811001" => (Some("02"), None),
        "811002" => (Some("03"), None),
        "811003" => (Some("08"), None),
        _ => return None,
    })
}

pub(crate) fn deb_cclass(d: &str) -> Option<&'static str> {
    Some(match d {
        "01" => "800002",
        "02" => "811001",
        "03" => "811002",
        "05" => "800001",
        "07" => "410030",
        "08" => "811003",
        _ => return None,
    })
}

pub(crate) fn cred_cclass(c: &str) -> Option<&'static str> {
    Some(match c {
        "02" => "810001",
        "05" => "800001",
        _ => return None,
    })
}

/// UB14-70/1200, UB14-80/1201, UB14-60/1202. O UB13-30/UB13-40 (debito 07 sem gIBSCBS) cai por construcao: o UB14-70
/// forca o 410030 (ou, a partir da NT 2025.002 v1.60, o 410029), CST 410, sem grupo.
pub(crate) fn tipo_x_ibscbs(n: &Nota, it: &Item, k: &str) -> Res<()> {
    let Some(ib) = &it.ibscbs else { return Ok(()) };
    let (deb, cred) = tipos(n)?;
    let ct = ib.cclass_trib.as_str();
    if let Some(d) = &deb {
        // UB14-70 v1.60 (1a onda): a perda em estoque (07) tambem aceita o 410029 (somente ICMS).
        let perda_so_icms = d == "07"
            && ct == "410029"
            && na_uf(&n.emissao, &uf_nota(n)?).date_naive()
                >= vigencia("nt2025_002.v1_60", n.tp_amb);
        if let Some(q) = deb_cclass(d).filter(|q| *q != ct && !perda_so_icms) {
            return Err(erro_r(
                format!("{k}tpNFDebito {d} pede o cClassTrib {q} (veio {ct}) -- UB14-70"),
                "cClassTrib",
                "1200",
            ));
        }
    }
    if let Some(c) = &cred {
        if let Some(q) = cred_cclass(c).filter(|q| *q != ct) {
            return Err(erro_r(
                format!("{k}tpNFCredito {c} pede o cClassTrib {q} (veio {ct}) -- UB14-80"),
                "cClassTrib",
                "1201",
            ));
        }
    }
    if let Some((d, c)) = cclass_deb_cred(ct) {
        let ok = (deb.is_some() && deb.as_deref() == d) || (cred.is_some() && cred.as_deref() == c);
        if !ok {
            let quer: Vec<String> = [
                d.map(|v| format!("tpNFDebito {v}")),
                c.map(|v| format!("tpNFCredito {v}")),
            ]
            .into_iter()
            .flatten()
            .collect();
            return Err(erro_r(
                format!(
                    "{k}cClassTrib {ct} so' em nota com {} -- UB14-60",
                    quer.join(" ou ")
                ),
                "cClassTrib",
                "1202",
            ));
        }
    }
    Ok(())
}

/// NB01-30 (NT 2026.008): homologacao a partir de 01/02/2027 e producao a partir de 01/03/2027.
fn nb01_30(tp_amb: i64) -> chrono::NaiveDate {
    vigencia("nt2026_008.nb01_30", tp_amb)
}

// NT 2026.007 v1.11 (producao 16/11/2026): o emitente SEM `emit/IE` e' contribuinte exclusivo do IBS/CBS. A I08-191/159
// (CFOP permitido) sai no `conferir`; a C17-11/166 (so' a SVRS autoriza) fica com o cliente da SEFAZ.

/// Emitente sem `emit/IE` (NT 2026.007, campo C17 com ocorrencia 0-1).
pub(crate) fn sem_ie(n: &Nota) -> bool {
    n.emit.ie.is_none()
}

/// NF-e 55 sem IE com as excecoes da NT 2026.007 v1.12 ja' em vigor no ambiente da nota.
pub(crate) fn sem_ie_v112(n: &Nota) -> Res<bool> {
    Ok(n.modelo == 55
        && sem_ie(n)
        && na_uf(&n.emissao, &uf_nota(n)?).date_naive() >= vigencia("nt2026_007.v1_12", n.tp_amb))
}

/// I08-110/525 (MOC 7.00, Anexo I): o CFOP de importacao exige a DI, fora estes.
const IMPORTACAO_SEM_DI: [&str; 4] = ["3201", "3202", "3503", "3553"];

/// A montagem nao escreve a DI nem o Imposto de Importacao: recusa, em vez de montar a importacao incompleta.
fn sem_di(n: &Nota, it: &Item, k: &str) -> Res<()> {
    let cfop = sem_separador(&it.cfop);
    if n.modelo == 55 && cfop.starts_with('3') && !IMPORTACAO_SEM_DI.contains(&cfop.as_str()) {
        return Err(erro_r(
            format!(
                "{k}o CFOP {cfop} e' de importacao e pede a DI e o Imposto de Importacao, que esta montagem nao tem -- I08-110 e \
                 I08-130"
            ),
            "DI",
            "525",
        ));
    }
    Ok(())
}

/// N01-10/161: NF-e 55 sem IE nao leva ICMS nem ICMSUFDest, salvo a devolucao (finNFe 4, excecao 1) e a nota de
/// credito 03 (retorno por recusa ou nao localizacao, excecao 2).
pub(crate) fn n01_10(n: &Nota) -> Res<bool> {
    Ok(n.modelo == 55 && sem_ie(n) && n.fin_nfe != 4 && tipos(n)?.1.as_deref() != Some("03"))
}

/// Emitente sem IE: C17-42/156 (NFC-e so' a partir de 2033), C17-43/157 (CNPJ) e C18-50/158 (sem IEST).
pub(crate) fn conferir_sem_ie(n: &Nota, tipo_doc: &str) -> Res<()> {
    if n.modelo == 65 {
        if na_uf(&n.emissao, &uf_nota(n)?).year() < 2033 {
            return Err(erro_r(
                "NFC-e sem emit/IE: contribuinte exclusivo do IBS/CBS nao emite NFC-e ate 2032 -- C17-42",
                "emit/IE",
                "156",
            ));
        }
        return Ok(());
    }
    if tipo_doc != "CNPJ" {
        return Err(erro_r(
            "emitente sem IE (contribuinte exclusivo do IBS/CBS) precisa de CNPJ -- C17-43",
            "emit/CNPJ",
            "157",
        ));
    }
    if n.emit.iest.as_ref().is_some_and(|s| !s.is_empty()) {
        return Err(erro_r(
            "emitente sem IE (contribuinte exclusivo do IBS/CBS) nao informa IEST -- C18-50",
            "emit/IEST",
            "158",
        ));
    }
    Ok(())
}

/// N01-10/161 e UB12-11/162 no item da NF-e sem IE.
fn sem_ie_item(n: &Nota, it: &Item, k: &str) -> Res<()> {
    if n01_10(n)? {
        // excecao 3 (v1.12): o ICMS da importacao
        let importacao = sem_separador(&it.cfop).starts_with('3') && sem_ie_v112(n)?;
        let icms = it.icms.is_some() || it.v_icms_previsto.is_some();
        for (nome, tem) in [
            ("ICMS", icms && !importacao),
            ("ICMSUFDest", it.icms_uf_dest.is_some()),
        ] {
            if tem {
                return Err(erro_r(
                    format!("{k}{nome} proibido: emitente sem IE e' contribuinte exclusivo do IBS/CBS (so' a \
                             devolucao, a nota de credito 03 e, desde 18/01/2027, o ICMS da importacao levam) -- N01-10"),
                    nome,
                    "161",
                ));
            }
        }
    }
    if n.modelo == 55 && sem_ie(n) && it.ibscbs.is_none() {
        return Err(erro_r(
            format!(
                "{k}sem IBSCBS: emitente sem IE e' contribuinte exclusivo do IBS/CBS -- UB12-11"
            ),
            "IBSCBS",
            "162",
        ));
    }
    Ok(())
}

/// Quais grupos de tributo classico o item leva: NB01-10/-20/-30, B25-80/1001, B25-90/1002, Q01-20/745, S01-20/748.
pub(crate) fn classicos(n: &Nota, it: &Item, k: &str, ano: i32) -> Res<()> {
    let (deb, _) = tipos(n)?;
    let oper = tp_oper(n);
    let prev = it.v_icms_previsto.is_some();
    let deb06 = deb.as_deref() == Some("06");
    let antecipado = deb06 || oper == Some(4);
    if prev && it.icms.is_some() {
        return Err(erro(
            format!("{k}ICMS e vICMSPrevisto juntos: o XSD aceita um so' (choice do grupo ICMS)"),
            "ICMS",
        ));
    }
    sem_ie_item(n, it, k)?;
    sem_di(n, it, k)?;
    if prev && !antecipado {
        return Err(erro_r(
            format!("{k}ICMSPrevistoPagtoAntecip so' na nota de debito 06 (pagamento antecipado) ou no recebimento \
                     antecipado da compra governamental (tpOperGov 4) -- NB01-20"),
            "vICMSPrevisto",
            "1280",
        ));
    }
    if antecipado && !prev {
        let uf = uf_nota(n)?;
        if na_uf(&n.emissao, &uf).date_naive() >= nb01_30(n.tp_amb) {
            let quem = if deb06 {
                "nota de debito 06"
            } else {
                "tpOperGov 4"
            };
            return Err(erro_r(
                format!("{k}{quem} sem ICMSPrevistoPagtoAntecip (vICMSPrevisto; 0 se nao havera ICMS no fornecimento) -- \
                         NB01-30"),
                "vICMSPrevisto",
                "1281",
            ));
        }
    }
    if n.fin_nfe == 5 || n.fin_nfe == 6 || oper == Some(2) {
        if let Some(pode) = classicos_permitidos(n, ano)? {
            let onde = if n.fin_nfe == 5 || n.fin_nfe == 6 {
                format!(
                    "na nota de {} deste tipo",
                    if n.fin_nfe == 5 { "credito" } else { "debito" }
                )
            } else {
                "no recebimento do pagamento da compra governamental (tpOperGov 2)".to_string()
            };
            for (nome, tem) in [
                ("ICMS", it.icms.is_some()),
                ("ICMSPrevistoPagtoAntecip", prev),
                ("IPI", it.ipi.is_some()),
                ("PIS", it.pis.is_some()),
                ("COFINS", it.cofins.is_some()),
                ("ICMSUFDest", it.icms_uf_dest.is_some()),
            ] {
                if tem && !pode.contains(&nome) {
                    return Err(erro_r(
                        format!("{k}{nome} nao vai {onde}: ela e' so' de IBS/CBS -- B25-80"),
                        nome,
                        "1001",
                    ));
                }
            }
        }
        return Ok(());
    }
    if it.icms.is_none() && !prev && !(n.modelo == 55 && sem_ie(n)) {
        // B25-90, excecao 2 (NT 2026.007 v1.11)
        return Err(erro_r(
            format!("{k}sem ICMS: so' a nota de credito/debito (finNFe 5/6) ou o emitente sem IE (NF-e) dispensa -- \
                     B25-90"),
            "ICMS",
            "1002",
        ));
    }
    if ano >= 2027 {
        // Q01-20 e S01-20, excecao 2 (NT 2025.002 v1.60): emissao de 2027 em diante nao exige PIS nem COFINS
        return Ok(());
    }
    for (nome, falta, rej, rv) in [
        ("PIS", it.pis.is_none(), "745", "Q01-20"),
        ("COFINS", it.cofins.is_none(), "748", "S01-20"),
    ] {
        if falta {
            return Err(erro_r(
                format!(
                    "{k}sem {nome}: so' a nota de credito/debito (finNFe 5/6) ou a emitida de 2027 em diante \
                     dispensa -- {rv}"
                ),
                nome,
                rej,
            ));
        }
    }
    Ok(())
}

/// Decreto 12.955/2026, art. 11, par. 10, I, na redacao do Decreto 13.194/2026 (vigente na publicacao, 02/12/2026): a
/// previsao de entrega "deve limitar-se ao periodo de ate noventa dias, contado da data de emissao". A SEFAZ confere
/// outra conta (B10a-20: 3 meses da SAIDA); valem as duas, e a mais curta manda.
pub(super) const PREV_ENTREGA_DIAS: i64 = 90;

/// O mesmo dia `meses` adiante; o dia que nao existe no mes de chegada vira o ultimo (30/11 + 3 meses = 28/02).
fn mais_meses(d: chrono::NaiveDate, meses: u32) -> chrono::NaiveDate {
    use chrono::Datelike;
    let m0 = d.month0() + meses;
    let ano = d.year() + i32::try_from(m0 / 12).unwrap_or(0);
    let mes = m0 % 12 + 1;
    (1..=d.day())
        .rev()
        .find_map(|dia| chrono::NaiveDate::from_ymd_opt(ano, mes, dia))
        .unwrap_or(d)
}

/// A data de entrada/saida contra a de emissao, nas regras que a montagem consegue conferir sem a data de autorizacao
/// (MOC 7.0, Anexo I, regras do dhSaiEnt, rejeicoes 505 e 506, facultativas da UF): a saida (tpNF 1) antes do dia da
/// emissao (506), e qualquer data mais de 30 dias antes da emissao, logo antes da autorizacao (505). A 504 (mais de 30
/// dias DEPOIS da autorizacao) depende de quando a SEFAZ autoriza e fica com ela.
fn conferir_saida(n: &Nota, s: &chrono::DateTime<chrono::FixedOffset>, uf: &str) -> Res<()> {
    let saida = na_uf(s, uf).date_naive();
    let emissao = na_uf(&n.emissao, uf).date_naive();
    let f = |d: chrono::NaiveDate| d.format("%d/%m/%Y").to_string();
    if n.tp_nf == 1 && saida < emissao {
        return Err(erro_r(
            format!(
                "Data de Saida menor que a Data de Emissao: {} antes de {}",
                f(saida),
                f(emissao)
            ),
            "dhSaiEnt",
            "506",
        ));
    }
    if emissao.signed_duration_since(saida).num_days() > 30 {
        return Err(erro_r(
            format!(
                "Data de Entrada/Saida anterior ao permitido: {} e' mais de 30 dias antes da emissao ({})",
                f(saida),
                f(emissao)
            ),
            "dhSaiEnt",
            "505",
        ));
    }
    Ok(())
}

/// B10a `dPrevEntrega` pelas regras B10a-10 a B10a-50 da NT 2025.002 v1.53 (producao em 02/02/2026), na ordem da NT,
/// e depois o teto de [`PREV_ENTREGA_DIAS`] do Decreto (regra vazia). As datas sao as do fuso da UF, sem a hora
/// (B10a-30, obs. 02).
fn prev_entrega(n: &Nota, uf: &str) -> Res<String> {
    let Some(p) = n.previsao_entrega else {
        return Err(erro(
            "dPrevEntrega: informe a data (AAAA-MM-DD)",
            "dPrevEntrega",
        ));
    };
    if n.modelo == 65 {
        return Err(erro_r(
            "NFC-e com data de previsao de entrega",
            "dPrevEntrega",
            "1153",
        ));
    }
    let f = |d: chrono::NaiveDate| d.format("%Y-%m-%d").to_string();
    let emissao = na_uf(&n.emissao, uf).date_naive();
    let (base, de) = match &n.saida {
        Some(s) => (na_uf(s, uf).date_naive(), "saida"),
        None => (emissao, "emissao"),
    };
    if p > mais_meses(base, 3) {
        return Err(erro_r(
            format!(
                "Data de previsao de entrega posterior ao permitido: {} passa de 3 meses da {de} ({})",
                f(p),
                f(base)
            ),
            "dPrevEntrega",
            "1154",
        ));
    }
    if p < base {
        return Err(erro_r(
            format!(
                "Data de previsao de entrega anterior ao permitido: {} antes da {de} ({})",
                f(p),
                f(base)
            ),
            "dPrevEntrega",
            "1155",
        ));
    }
    if !matches!(n.fin_nfe, 1 | 4) {
        return Err(erro_r(
            format!(
                "Data de previsao de entrega nao permitida para a finalidade de emissao {} (so' 1 normal e 4 devolucao)",
                n.fin_nfe
            ),
            "dPrevEntrega",
            "1156",
        ));
    }
    if matches!(n.mod_frete, 1 | 4 | 9) {
        return Err(erro_r(
            format!(
                "Data de previsao de entrega nao permitida para a modalidade de frete {} (1, 4 e 9: o fornecedor nao leva)",
                n.mod_frete
            ),
            "dPrevEntrega",
            "1157",
        ));
    }
    let teto = emissao + chrono::Duration::days(PREV_ENTREGA_DIAS);
    if p > teto {
        return Err(erro(
            format!(
                "dPrevEntrega: {} passa de {PREV_ENTREGA_DIAS} dias da emissao (ate {}; Decreto 12.955/2026, art. 11, \
                 par. 10, I, na redacao do Decreto 13.194/2026)",
                f(p),
                f(teto)
            ),
            "dPrevEntrega",
        ));
    }
    Ok(f(p))
}
