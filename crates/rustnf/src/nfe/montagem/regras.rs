// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Regras de negocio conferidas ANTES de gastar o numero: as rejeicoes do MOC 7.00 e das Notas Tecnicas que a SEFAZ
//! devolveria, na forma `<cStat>-Rejeicao: <texto>`. O texto e' o do MOC; cada regra leva o `cStat` na frente.

use std::collections::HashSet;

use chrono::{Datelike, NaiveDate};

use super::formato::*;
use super::gtin;
use super::ide::tipos;
use super::modelo::*;
use super::partes::refs_do_item;
use super::*;

pub(crate) fn c(v: Dec) -> i128 {
    v.arred(2).m
}

/// CST que a N12-70 admite na operacao com nao contribuinte.
const CST_NAO_CONTRIBUINTE: [&str; 6] = ["00", "20", "40", "41", "60", "61"];

/// N12-70 (508, NT 2025.002 v1.61): o CST do item nao pode ir a nao contribuinte? So' na NF-e de saida (excecao 1) sem
/// veiculo novo em item nenhum (excecao 3). O CST 10 e o 02 na operacao interna ficam a criterio da UF (excecao 8) e nao
/// se acusam; a partilha e o monofasico o `montar` ja' recusa, com a mesma 508.
fn cst_nao_contribuinte(n: &Nota, it: &Item) -> bool {
    let Some(ic) = &it.icms else { return false };
    let nao_contribuinte = n.dest.as_ref().is_some_and(|d| d.ind_ie_dest == 9);
    if n.modelo != 55 || n.tp_nf != 1 || !nao_contribuinte || it.v_icms_previsto.is_some() {
        return false;
    }
    let cst = ic.codigo.trim();
    if cst.len() != 2
        || CST_NAO_CONTRIBUINTE.contains(&cst)
        || ic.partilha
        || n.itens.iter().any(|x| x.veiculo.is_some())
    {
        return false;
    }
    let cfop: String = it.cfop.chars().filter(char::is_ascii_digit).collect();
    let cfop = cfop.as_str();
    let (interna, devolucao) = (n.id_dest == 1, n.fin_nfe == 4);
    match cst {
        "02" | "15" | "53" => false, // monofasico: `icms_mono`
        // excecoes 2 e 6: retorno, remessa, 5.949/6.949 e devolucao
        "50" => {
            let retorno_ou_remessa =
                crate::cfop::info(cfop).is_some_and(|c| c.ind_retor == 1 || c.ind_remes == 1);
            !(retorno_ou_remessa || matches!(cfop, "5949" | "6949") || devolucao)
        }
        // excecoes 6 e 7
        "51" => !(devolucao || interna || matches!(cfop, "5123" | "5922" | "6123" | "6922")),
        "10" => !interna, // excecao 8
        // excecoes 5 (derivado de petroleo) e 9 (energia no ACL), as duas so' na interestadual
        "30" if n.id_dest == 2 => {
            let derivado = it.combustivel.as_ref().is_some_and(|cb| {
                let anp = cb.c_prod_anp.trim();
                !anp.is_empty() && !super::difal::ANP_DERIVADO_OK.contains(&anp)
            });
            let ncm: String = it.ncm.chars().filter(char::is_ascii_digit).collect();
            !(derivado || ncm == "27160000")
        }
        // observacao do CE: CST 90 com CFOP 5.403 ou 5.405
        "90" => {
            !(n.emit.endereco.uf.trim().eq_ignore_ascii_case("CE")
                && matches!(cfop, "5403" | "5405"))
        }
        _ => true,
    }
}

/// B25b-10 (794) e B25b-30 (864): o indicador de presenca da NFC-e, e o da venda fora do estabelecimento sem a nota da
/// remessa, na NF-e comum (sem DANFE Simplificado Tipo 2, que tem as regras dele em `nfce`).
fn presenca(n: &Nota) -> Vec<String> {
    let mut out = Vec::new();
    if n.modelo != 55 || super::nfce::varejo(n) {
        return out;
    }
    if ind_pres(n) == 4 {
        out.push(
            "794-Rejeicao: NF-e com indicativo de NFC-e com entrega a domicilio [indPres 4]".into(),
        );
    }
    if ind_pres(n) == 5 && n.refs_nfe.is_empty() {
        out.push(
            "864-Rejeicao: NF-e com indicativo de Operacao presencial, fora do estabelecimento e nao informada NF \
             referenciada"
                .into(),
        );
    }
    out
}

/// CSOSN que a N12a-70 admite na operacao com nao contribuinte.
const CSOSN_NAO_CONTRIBUINTE: [&str; 5] = ["102", "103", "300", "400", "500"];
/// Conserto e demonstracao: fora da N12a-70.
const CFOP_CONSERTO_DEMONSTRACAO: [&str; 6] = ["5912", "5913", "5915", "5916", "6915", "6916"];
/// CSOSN do MEI (N12a-80).
const CSOSN_MEI: [&str; 4] = ["102", "300", "400", "900"];
/// CFOP do MEI com o CSOSN 102 e com o 900 (N12a-90).
const CFOP_MEI_102: [&str; 2] = ["5102", "6102"];
const CFOP_MEI_900: [&str; 32] = [
    "1202", "1501", "1503", "1504", "1505", "1506", "1553", "1904", "2202", "2501", "2503", "2504",
    "2505", "2506", "2553", "2904", "5202", "5501", "5502", "5504", "5505", "5551", "5904", "5933",
    "6202", "6501", "6502", "6504", "6505", "6551", "6904", "6933",
];

/// O CSOSN da NF-e 55 (NT 2024.001 v1.10): 600 (N12a-70) a nao contribuinte, fora a entrada, o conserto, a demonstracao e o MEI com
/// 900 em 5904 e 6904 (criterio da UF: nao se acusa); 782 (N12a-80) e 337 (N12a-90) do MEI, fora a exportacao e o DANFE
/// simplificado, que tem lista propria.
fn csosn_na_nfe(n: &Nota, it: &Item, cod: &str, ni: usize) -> Vec<String> {
    let mut out = Vec::new();
    if n.modelo != 55 || cod.len() != 3 {
        return out;
    }
    let cfop = sem_separador(&it.cfop);
    let (cfop, mei) = (cfop.as_str(), n.emit.crt == 4);
    let nao_contribuinte = n.dest.as_ref().is_some_and(|d| d.ind_ie_dest == 9);
    let da_uf = mei && cod == "900" && matches!(cfop, "5904" | "6904");
    if n.tp_nf == 1
        && nao_contribuinte
        && !CSOSN_NAO_CONTRIBUINTE.contains(&cod)
        && !CFOP_CONSERTO_DEMONSTRACAO.contains(&cfop)
        && !da_uf
    {
        out.push(format!(
            "600-Rejeicao: CSOSN incompativel na operacao com Nao Contribuinte [nItem: {ni}]"
        ));
    }
    if mei && n.id_dest != 3 && !super::nfce::varejo(n) {
        if !CSOSN_MEI.contains(&cod) {
            out.push(format!(
                "782-Rejeicao: CSOSN invalido para emitente MEI (CRT=4) [nItem: {ni}]"
            ));
        } else if (cod == "102" && !CFOP_MEI_102.contains(&cfop))
            || (cod == "900" && !CFOP_MEI_900.contains(&cfop))
        {
            out.push(format!(
                "337-Rejeicao: CFOP invalido para emitente MEI (CRT=4) [nItem: {ni}]"
            ));
        }
    }
    out
}

/// I08-191 (159, NT 2026.007): sem a IE do emitente, a NF-e so' leva CFOP com `indExcIBSCBS` 1 na Tabela CFOP, fora a devolucao e
/// a nota de credito 03. O CFOP que a tabela nao tem nao se acusa aqui.
fn cfop_do_exclusivo(n: &Nota) -> Vec<String> {
    // CALADO-OK: `finNFe` 5 ou 6 sem o tipo tem recusa propria na montagem
    let credito_03 = tipos(n).is_ok_and(|(_, c)| c.as_deref() == Some("03"));
    if n.modelo != 55 || !super::ide::sem_ie(n) || n.fin_nfe == 4 || credito_03 {
        return Vec::new();
    }
    let proibido = |it: &Item| {
        crate::cfop::info(&sem_separador(&it.cfop)).is_some_and(|t| t.ind_exc_ibscbs == 0)
    };
    n.itens
        .iter()
        .enumerate()
        .filter(|(_, it)| proibido(it))
        .map(|(i, _)| {
            format!(
                "159-Rejeicao: Operacao nao permitida para contribuinte exclusivo do IBS/CBS. [nItem: {}]",
                i + 1
            )
        })
        .collect()
}

/// 806 (CST 60 e CSOSN 500 sem CEST), as do CSOSN ([`csosn_na_nfe`]) e 508 ([`cst_nao_contribuinte`]). Ficam aqui (lista) e nao no `montar` para nao
/// quebrar quem monta a nota e so' quer saber o que a SEFAZ diria.
fn icms_item(n: &Nota) -> Vec<String> {
    let mut out = Vec::new();
    for (i, it) in n.itens.iter().enumerate() {
        let Some(c) = &it.icms else { continue };
        let (cod, ni) = (c.codigo.trim(), i + 1);
        let sem_cest = it.cest.as_deref().is_none_or(|s| s.trim().is_empty());
        if (cod == "60" || cod == "500") && sem_cest {
            out.push(format!(
                "806-Rejeicao: Operacao com ICMS-ST sem informacao do CEST [nItem: {ni}]"
            ));
        }
        if cst_nao_contribuinte(n, it) {
            out.push(format!(
                "508-Rejeicao: CST incompativel na operacao com Nao Contribuinte [nItem: {ni}]"
            ));
        }
        out.extend(csosn_na_nfe(n, it, cod, ni));
    }
    out
}

/// As rejeicoes do MOC e das NT que a nota levaria, na forma `"<cStat>-Rejeicao: <texto>"`, sem enviar nada.
/// Defeito de formato do pedido (o que impede ate montar) vem como `"entrada: <mensagem>"` e encerra a lista.
#[must_use]
pub fn conferir(n: &Nota) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    out.extend(grupo_b25(n));
    out.extend(grupo_vc(n));
    out.extend(modelo_referenciado(n));
    out.extend(gtin(n));
    out.extend(presenca(n));
    out.extend(icms_item(n));
    out.extend(cfop_do_exclusivo(n));
    out.extend(cred_pres(n));
    out.extend(super::nfce::como_lista(&cred_pres_pela_emissao(n)));
    match aliquota_pela_emissao(n) {
        Ok(rs) => out.extend(super::nfce::como_lista(&rs)),
        Err(e) => out.push(format!("entrada: {e}")),
    }
    out.extend(super::nfce::como_lista(&mono_pela_emissao(n)));
    out.extend(super::nfce::como_lista(&super::cfop_devolucao::regras(n)));
    out.extend(super::seletivo::exigido(n));
    let varejo = super::nfce::regras(n);
    if !varejo.is_empty() {
        out.extend(super::nfce::como_lista(&varejo));
        return out;
    }
    let vnf = match super::montar_interno(n, false) {
        Ok(m) => {
            out.extend(super::nfce::como_lista(&super::nfce::regras_do_total(
                n,
                &m.totais["vNF"],
            )));
            out.extend(grupo_bb(n, &m.chave));
            out.extend(vc02_02(n, &m.chave));
            // NT 2025.002 v1.60 YA03-10/YA03-20/YA09-10: contra o vNFTot quando a nota o leva (o vNF saiu das tres).
            let v = m.totais.get("vNFTot").unwrap_or(&m.totais["vNF"]);
            Dec::parse(v, "vNFTot").map(c).unwrap_or(0)
        }
        Err(e) => {
            out.push(format!("entrada: {e}"));
            return out;
        }
    };
    let mut tot: i128 = 0;
    for pg in &n.pagamentos {
        tot += Dec::parse(&pg.valor, "vPag").map(c).unwrap_or(0);
    }
    let troco = dec(&n.troco, "vTroco").map(c).unwrap_or(0);
    let tpag = |pg: &Pagamento| format!("{:0>2}", pg.t_pag.trim());
    // Exato no centavo: o MOC nao da folga. YA03-10 (865): fora do ajuste e da devolucao (excecao 1). YA03-20 (866) e
    // YA09-10 (869): a NT 2025.002 v1.61 nao isenta finalidade nenhuma.
    let sem_pagamento = n.fin_nfe == 3 || n.fin_nfe == 4;
    if !sem_pagamento {
        // 865 so' na NFC-e ("implementacao futura para modelo 55"); excecao 2: tPag 90 ou 91.
        let sem_ou_posterior = n
            .pagamentos
            .iter()
            .any(|pg| matches!(tpag(pg).as_str(), "90" | "91"));
        if n.modelo == 65 && tot < vnf && !sem_ou_posterior {
            out.push("865-Rejeicao: Total dos pagamentos menor que o total da nota".into());
        }
    }
    if troco == 0 && tot > vnf {
        out.push("866-Rejeicao: Ausencia de troco quando o valor dos pagamentos informados for maior que o total da nota".into());
    }
    if troco > 0 && vnf != tot - troco {
        out.push("869-Rejeicao: Valor do troco incorreto".into());
    }
    // YA02-04 (MOC 7.00, Anexo I): o ajuste e a devolucao so' com tPag 90
    if sem_pagamento && n.pagamentos.iter().any(|pg| tpag(pg) != "90") {
        out.push(
            "871-Rejeicao: O campo Meio de Pagamento deve ser preenchido com a opcao Sem Pagamento"
                .into(),
        );
    }
    // YA03-30 (MOC 7.00, Anexo I): sem pagamento (tPag 90) leva vPag zero
    if n.pagamentos
        .iter()
        .any(|pg| tpag(pg) == "90" && Dec::parse(&pg.valor, "vPag").is_ok_and(|v| c(v) != 0))
    {
        out.push("904-Rejeicao: Informado indevidamente campo valor de pagamento".into());
    }
    out
}

/// Dia da emissao no fuso da UF do emitente; None se a UF nao existe (o `montar` acusa).
pub(super) fn dia_uf(n: &Nota) -> Option<NaiveDate> {
    let uf = n.emit.endereco.uf.trim().to_uppercase();
    uf_codigo(&uf)?;
    Some(na_uf(&n.emissao, &uf).date_naive())
}

fn v153(n: &Nota, dia: NaiveDate) -> bool {
    dia >= vigencia("nt2025_002.v1_53", n.tp_amb)
}

/// (emitente, tipo, uf, modelo) da chave referenciada, ou None se nao decompoe.
fn ref_(c: &str) -> Option<(String, String, String, String)> {
    let k = chave_dfe::decompor(c, false).ok()?;
    let tipo = if k.emitente_cpf { "cpf" } else { "cnpj" };
    Some((k.emitente, tipo.to_string(), k.uf.to_string(), k.modelo))
}

pub(crate) fn grupo_b25(n: &Nota) -> Vec<String> {
    let mut out = Vec::new();
    if n.modelo != 55 {
        return out;
    }
    let dia = dia_uf(n);
    let (Ok((_, cred)), Ok((_, emit))) = (tipos(n), documento(&n.emit.documento, "emit/CNPJ"))
    else {
        return out;
    };
    let cred = cred.as_deref();
    let fin = n.fin_nfe;
    let refs: Vec<_> = n.refs_nfe.iter().filter_map(|c| ref_(c)).collect();
    if (fin == 2 || matches!(cred, Some("01") | Some("03") | Some("04"))) && n.refs_nfe.is_empty() {
        out.push("254-Rejeicao: NF-e nao possui NF referenciada".into());
    }
    if n.refs_nfe.len() > 1
        && (fin == 2
            || matches!(cred, Some("01") | Some("03") | Some("04"))
            || (fin == 4 && dia.is_some_and(|d| v153(n, d))))
    {
        out.push("255-Rejeicao: NF-e possui mais de uma NF referenciada".into());
    }
    if fin == 2 || matches!(cred, Some("03") | Some("04")) {
        if refs.iter().any(|r| r.0 != emit) {
            out.push(
                "269-Rejeicao: CNPJ/CPF Emitente da NF-e difere do CNPJ/CPF da NF Referenciada"
                    .into(),
            );
        }
        let uf = n.emit.endereco.uf.trim().to_uppercase();
        if refs.iter().any(|r| r.2 != uf) {
            out.push("678-Rejeicao: NF referenciada com UF diferente desta NF-e".into());
        }
    }
    if cred == Some("02") && !n.refs_nfe.is_empty() {
        out.push("1027-Rejeicao: NF referenciada informada indevidamente".into());
    }
    if fin == 5
        && refs
            .iter()
            .any(|r| r.3 != "55" && !(cred == Some("03") && r.3 == "65"))
    {
        out.push("1003-Rejeicao: NF-e de credito faz referencia a documento fiscal diferente de NF-e modelo 55".into());
    }
    out
}

pub(crate) fn grupo_bb(n: &Nota, chave: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(cg) = n.compra_gov.as_ref().filter(|_| n.modelo == 55) else {
        return out;
    };
    let ano = dia_uf(n).map_or(99, |d| d.year() % 100);
    let Ok((_, emit)) = documento(&n.emit.documento, "emit/CNPJ") else {
        return out;
    };
    let base_emit = if emit.len() == 14 {
        emit[..8].to_string()
    } else {
        emit.clone()
    };
    let msg = "-Rejeicao: DFe referenciado em operacao com ente governamental ";
    let mut vistas: HashSet<String> = HashSet::new();
    for (i, c) in cg.refs.iter().map(|x| chave_dfe::limpar(x)).enumerate() {
        let s = format!(" [nOcor: {}]", i + 1);
        let num = |a: usize, b: usize| c[a..b].parse::<i64>().unwrap_or(-1);
        if chave_dfe::dv(&c[..43]).ok() != c[43..].parse::<u32>().ok() {
            out.push(format!("1204{msg}com Digito Verificador invalido{s}"));
        }
        if uf_sigla(num(0, 2) as u32).is_none() {
            out.push(format!("1205{msg}com UF invalida{s}"));
        }
        if !(6..=i64::from(ano)).contains(&num(2, 4)) {
            out.push(format!("1206{msg}com Ano invalido{s}"));
        }
        if !(1..=12).contains(&num(4, 6)) {
            out.push(format!("1207{msg}com Mes invalido{s}"));
        }
        let (em, tipo) = match chave_dfe::decompor(&c, false) {
            Ok(k) => (
                k.emitente,
                if k.emitente_cpf { "cpf" } else { "cnpj" }.to_string(),
            ),
            Err(_) => (c[6..20].to_string(), "cnpj".to_string()),
        };
        let ok = if tipo == "cpf" {
            chave_dfe::cpf_valido(&em)
        } else {
            chave_dfe::cnpj_valido(&em)
        };
        if !ok {
            out.push(format!("1208{msg}com CNPJ/CPF invalido{s}"));
        }
        if &c[20..22] != "55" {
            out.push(format!("1209{msg}com Modelo invalido{s}"));
        }
        if num(25, 34) == 0 {
            out.push(format!("1210{msg}com Numero invalido{s}"));
        }
        if !vistas.insert(c.clone()) {
            out.push(format!("1211{msg}em duplicidade{s}"));
        }
        if c == chave {
            out.push(format!(
                "1212{msg}com a mesma Chave de Acesso da Nota Fiscal atual{s}"
            ));
        }
        if &c[2..6] > "1104" && !"12345679".contains(&c[34..35]) {
            out.push(format!("1213{msg}com tipo de emissao invalido{s}"));
        }
        let base = if tipo == "cnpj" {
            em[..8.min(em.len())].to_string()
        } else {
            em.clone()
        };
        if base != base_emit {
            out.push(format!(
                "1215{msg}deve possuir o mesmo CNPJ base ou CPF do emitente do documento{s}"
            ));
        }
    }
    out
}

fn limpo_gtin(v: Option<&str>) -> String {
    // a mesma limpeza do `formato::digitos` (espaco . / - ( ))
    v.unwrap_or("")
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '.' | '/' | '-' | '(' | ')'))
        .collect()
}

fn gtin_dv_errado(g: &str) -> bool {
    g.bytes().all(|b| b.is_ascii_digit())
        && matches!(g.len(), 8 | 12 | 13 | 14)
        && gtin::digito_verificador(&g[..g.len() - 1]).ok()
            != Some(u32::from(g.as_bytes()[g.len() - 1] - b'0'))
}

pub(crate) fn gtin(n: &Nota) -> Vec<String> {
    let mut out = Vec::new();
    for (i, it) in n.itens.iter().enumerate() {
        let i = i + 1;
        let g = limpo_gtin(it.gtin.as_deref());
        let t = match limpo_gtin(it.gtin_trib.as_deref()) {
            t if t.is_empty() => g.clone(),
            t => t,
        };
        if gtin_dv_errado(&g) {
            out.push(format!("611-Rejeicao: GTIN (cEAN) invalido [nItem:{i}]"));
        }
        if !g.is_empty() && !gtin::prefixo_valido(&g) {
            out.push(format!(
                "882-Rejeicao: GTIN (cEAN) com prefixo invalido [nItem:{i}]"
            ));
        }
        if gtin_dv_errado(&t) {
            out.push(format!(
                "612-Rejeicao: GTIN da unidade tributavel (cEANTrib) invalido [nItem:{i}]"
            ));
        }
        if !t.is_empty() && !gtin::prefixo_valido(&t) {
            out.push(format!("884-Rejeicao: GTIN da unidade tributavel (cEANTrib) com prefixo invalido [nItem:{i}]"));
        }
        if g.is_empty() && !t.is_empty() {
            out.push(format!("886-Rejeicao: GTIN da unidade tributavel informado, mas nao informado o GTIN [nItem:{i}]"));
        }
    }
    out
}

pub(crate) fn modelo_referenciado(n: &Nota) -> Vec<String> {
    let mut out = Vec::new();
    if n.modelo != 55 {
        return out;
    }
    let Some(dia) = dia_uf(n) else { return out };
    if dia < vigencia("nt2026_002.v1_11_adiadas", n.tp_amb) {
        return out;
    }
    let deb = tipos(n).ok().and_then(|(d, _)| d);
    let vedado = |m: &str| m == "65" || m == "59";
    let modelos: Vec<Option<String>> = n.refs_nfe.iter().map(|c| ref_(c).map(|r| r.3)).collect();
    if n.tp_nf == 1 && n.fin_nfe != 2 && n.fin_nfe != 4 {
        for (i, m) in modelos.iter().enumerate() {
            if m.as_deref().is_some_and(vedado) {
                out.push(format!(
                    "679-Rejeicao: Chave de Acesso referenciada com Modelo invalido [nOcor: {}]",
                    i + 1
                ));
            }
        }
        if !matches!(deb.as_deref(), Some("03") | Some("04")) {
            for (i, it) in n.itens.iter().enumerate() {
                for r in refs(it) {
                    if ref_(&r.chave).is_some_and(|r| vedado(&r.3)) {
                        out.push(format!("679-Rejeicao: Chave de Acesso referenciada com Modelo invalido [nItem: {}]", i + 1));
                    }
                }
            }
        }
    }
    if modelos.iter().any(|m| m.as_deref() == Some("65")) {
        for (i, it) in n.itens.iter().enumerate() {
            if matches!(sem_separador(&it.cfop).as_str(), "5929" | "6929") {
                out.push(format!(
                    "375-Rejeicao: NF-e com lancamento relativo a Cupom Fiscal referencia uma NFC-e [nItem: {}]",
                    i + 1
                ));
            }
        }
    }
    out
}

pub(crate) fn grupo_vc(n: &Nota) -> Vec<String> {
    let mut out = Vec::new();
    if n.modelo != 55 {
        return out;
    }
    let Some(dia) = dia_uf(n) else { return out };
    let (deb, cred) = tipos(n).unwrap_or((None, None));
    let (deb, cred) = (deb.as_deref(), cred.as_deref());
    // datas de producao; o VC02-40 daqui e' o 1193 da NT 2025.002, nao o 679 da NT 2026.002
    let vc02_14 = vigencia("nt2025_002.vc02_14", 1);
    let vc02_40 = vigencia("nt2025_002.vc02_40", 1);
    let vc02_04_t2 = vigencia("nt2026_002.vc02_04_tpimp6", 1);
    let rr: Vec<Vec<DfeRef>> = n.itens.iter().map(refs).collect(); // por item, as ocorrencias
    if tp_imp(n) == 6 && dia >= vc02_04_t2 {
        for (i, r) in rr.iter().enumerate() {
            if !r.is_empty() {
                out.push(format!(
                    "708-Rejeicao: NFC-e ou NF-e com DANFE Simplificado Tipo 2 nao pode referenciar documento fiscal [nItem: {}]",
                    i + 1
                ));
            }
        }
    }
    if !n.itens.iter().any(|i| i.ibscbs.is_some()) {
        return out;
    }
    let fin = n.fin_nfe;
    if fin == 5 && cred != Some("06") && rr.iter().any(|r| !r.is_empty()) {
        out.push(
            "1042-Rejeicao: NF-e com referenciamento a nivel de item informado indevidamente"
                .into(),
        );
    }
    // VC01-30 (NT 2025.002): debito 03 e 04 e credito 06 desde a v1.51; o debito 09, o bem movel usado na saida e o item
    // com gEstornoCred, so' na 3a onda da v1.60
    let onda3 = desde(n, dia, "nt2025_002.v1_60_onda3");
    let toda = matches!(deb, Some("03") | Some("04"))
        || cred == Some("06")
        || (onda3 && deb == Some("09"));
    for (i, (r, it)) in rr.iter().zip(&n.itens).enumerate() {
        let usado = n.tp_nf == 1
            && it
                .ind_bem_movel_usado
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty());
        let do_item = onda3 && (usado || it.ibscbs.as_ref().is_some_and(tem_estorno));
        if r.is_empty() && (toda || do_item) {
            out.push(format!(
                "1038-Rejeicao: DFeReferenciado nao informado [nItem: {}]",
                i + 1
            ));
        }
    }
    if deb == Some("03") {
        for (i, r) in rr.iter().enumerate() {
            for _ in r.iter().filter(|x| x.n_item.is_some()) {
                out.push(format!(
                    "1039-Rejeicao: nItem do DFeReferenciado informado indevidamente [nItem: {}]",
                    i + 1
                ));
            }
        }
    }
    let nova = v153(n, dia);
    if fin == 4 && nova {
        if n.refs_nfe.is_empty() {
            for (i, (r, it)) in rr.iter().zip(&n.itens).enumerate() {
                if r.is_empty() && !matches!(sem_separador(&it.cfop).as_str(), "5921" | "6921") {
                    out.push(format!("321-Rejeicao: NF-e de devolucao de mercadoria nao possui documento fiscal referenciado por item [nItem: {}]", i + 1));
                }
            }
        }
    } else if fin == 4 && dia >= vc02_14 {
        if !n.refs_nfe.is_empty() {
            out.push("321-Rejeicao: NF-e de devolucao de mercadoria nao pode referenciar a nota em refNFe (VC02-14, use DFeReferenciado)".into());
        }
        for (i, r) in rr.iter().enumerate() {
            if r.is_empty() {
                out.push(format!("321-Rejeicao: NF-e de devolucao de mercadoria nao possui documento fiscal referenciado por item [nItem: {}]", i + 1));
            }
        }
    }
    // VC02-20: o debito 07 sai da regra so' na 2a onda da v1.60
    if !(deb == Some("07") && desde(n, dia, "nt2025_002.v1_60_onda2")) {
        let mut vistos: HashSet<(String, Option<i64>)> = HashSet::new();
        for (i, r) in rr.iter().enumerate() {
            for x in r {
                if !vistos.insert((x.chave.clone(), x.n_item)) {
                    out.push(format!(
                        "1072-Rejeicao: DFe/Item referenciado em duplicidade [nItem: {}]",
                        i + 1
                    ));
                }
            }
        }
    }
    let chaves: HashSet<&String> = rr.iter().flatten().map(|x| &x.chave).collect();
    if chaves.len() > 1 && fin != 4 && !matches!(deb, Some("03") | Some("07")) {
        out.push("1130-Rejeicao: Mais de um documento fiscal referenciado".into());
    }
    if fin == 4 && dia >= vc02_40 {
        let emits: HashSet<String> = chaves
            .iter()
            .filter(|c| c.len() >= 20)
            .map(|c| match (nova, ref_(c)) {
                (true, Some((e, t, _, _))) => {
                    if t == "cnpj" {
                        e[..8.min(e.len())].to_string()
                    } else {
                        e
                    }
                }
                _ => c[6..20].to_string(),
            })
            .collect();
        if emits.len() > 1 {
            out.push(
                "1193-Rejeicao: Emitente das NFe Referenciadas deve ser o mesmo em todos os itens"
                    .into(),
            );
        }
    }
    out.extend(perda_estoque(n, dia, deb, &rr));
    out
}

/// As ocorrencias do `DFeReferenciado` do item; `dfe_ref` com `dfe_refs` da vazio aqui (o `montar` recusa).
fn refs(it: &Item) -> Vec<DfeRef> {
    refs_do_item(it, "").unwrap_or_default()
}

pub(super) fn desde(n: &Nota, dia: NaiveDate, chave: &str) -> bool {
    dia >= vigencia(chave, n.tp_amb)
}

const R_IND: &str = "-Rejeicao: Indicador do tributo a ser estornado do DF-e referenciado ";

/// VC01-60/-70 e VC04 (NT 2025.002 v1.60): mais de um `DFeReferenciado` so' na nota de debito 07 (perda em estoque), e
/// nela o `indRefPerda` (1 IBS/CBS, 2 ICMS, 3 os dois). As regras da 2a onda (VC01-60, VC04-10/30/32/40) valem desde o
/// PL_010i (o `montar` da 225 antes): recusa a mais antes da data, nunca XML que a SEFAZ recuse depois. As da 3a onda
/// (VC01-70, VC04-20/50/60) pela data. "Grupo ICMS" = item com `icms`; "grupo IBSCBS" = item com `ibscbs`.
fn perda_estoque(n: &Nota, dia: NaiveDate, deb: Option<&str>, rr: &[Vec<DfeRef>]) -> Vec<String> {
    let mut out = Vec::new();
    let onda3 = desde(n, dia, "nt2025_002.v1_60_onda3");
    let pl010i = desde(n, dia, "pl_010i");
    for (i, (r, it)) in rr.iter().zip(&n.itens).enumerate() {
        let i = i + 1;
        out.extend(estorno_perda(it, i, dia, deb, pl010i, onda3));
        if r.len() > 1 && deb != Some("07") {
            out.push(format!(
                "1326-Rejeicao: Informado mais de uma ocorrencia do grupo DFeReferenciado [nItem: {i}]"
            ));
        }
        let inds: Vec<Option<&str>> = r.iter().map(|x| x.ind_ref_perda.as_deref()).collect();
        if deb != Some("07") {
            for _ in inds.iter().filter(|x| x.is_some()) {
                out.push(format!("1331{R_IND}informado indevidamente [nItem: {i}]"));
            }
            continue;
        }
        let ib = it.ibscbs.as_ref();
        let so_icms = ib.is_some_and(|b| b.cclass_trib == "410029"); // VC04-32 e VC04-50
        for x in &inds {
            let ibs = matches!(x, Some("1") | Some("3"));
            if ibs && ib.is_none() {
                out.push(format!("1333{R_IND}exige grupo IBSCBS [nItem: {i}]"));
            }
            if ibs && so_icms {
                out.push(format!(
                    "1334{R_IND}incompativel com o cClassTrib [nItem: {i}]"
                ));
            }
            if matches!(x, Some("2") | Some("3")) && it.icms.is_none() {
                out.push(format!("1335{R_IND}exige grupo ICMS [nItem: {i}]"));
            }
        }
        if !onda3 {
            continue;
        }
        for _ in inds.iter().filter(|x| x.is_none()) {
            out.push(format!("1332{R_IND}nao informado [nItem: {i}]"));
        }
        let tem_ibs = inds.iter().any(|x| matches!(x, Some("1") | Some("3")));
        let estorno = ib.is_some_and(tem_estorno);
        if estorno && !tem_ibs {
            out.push(format!(
                "1327-Rejeicao: DFeReferenciado nao informado para IBS/CBS na Nota de Perda em Estoque [nItem: {i}]"
            ));
        }
        if ib.is_some() && !so_icms && !tem_ibs {
            out.push(format!(
                "1336{R_IND}incompativel com o grupo IBSCBS [nItem: {i}]"
            ));
        }
        if it.icms.is_some() && !inds.iter().any(|x| matches!(x, Some("2") | Some("3"))) {
            out.push(format!(
                "1337{R_IND}incompativel com o grupo ICMS [nItem: {i}]"
            ));
        }
    }
    out
}

fn tem_estorno(ib: &crate::reforma::calculo::ItemIbsCbs) -> bool {
    ib.tags()
        .iter()
        .any(|(c, _)| c.ends_with("/gEstornoCred") || c.contains("/gEstornoCred/"))
}

/// O `gEstornoCred` na nota de debito 07 (perda em estoque), NT 2025.002 v1.60 UB116 e UB118a: a UB116-10 (1172) perde a
/// excecao do debito 07 e a UB118a-20/-30/-40 (1319-1321) conferem o `dPerda`, ambas da 2a onda e aqui desde o PL_010i
/// (recusa a mais antes da data, nunca XML que a SEFAZ recuse depois); a UB116-40 (1317) e a UB118a-10 (1318) pela data
/// da 3a onda. A "data atual" da UB118a-40 e' o dia da emissao na UF.
fn estorno_perda(
    it: &Item,
    i: usize,
    dia: NaiveDate,
    deb: Option<&str>,
    pl010i: bool,
    onda3: bool,
) -> Vec<String> {
    let mut out = Vec::new();
    let Some(ib) = it.ibscbs.as_ref() else {
        return out;
    };
    let est = tem_estorno(ib);
    let perda = deb == Some("07");
    let dp = ib.d_perda.as_deref();
    if perda && est && pl010i {
        let veda = crate::reforma::tabela::classificacao(&ib.cclass_trib)
            .is_ok_and(|k| !k.ind_g_estorno_cred);
        if veda {
            out.push(format!(
                "1172-Rejeicao: Grupo de Estorno de Credito informado indevidamente [nItem: {i}]"
            ));
        }
    }
    if perda && onda3 && !est && it.icms.is_none() {
        out.push(format!(
            "1317-Rejeicao: Nota de Perda em Estoque sem informacao de estorno de credito e sem informacao de ICMS \
             [nItem: {i}]"
        ));
    }
    if perda && onda3 && est && dp.is_none() {
        out.push(format!(
            "1318-Rejeicao: Data da perda nao informada [nItem: {i}]"
        ));
    }
    if let (true, Some(dp)) = (est, dp) {
        if !perda {
            out.push(format!(
                "1319-Rejeicao: Data da perda informada indevidamente [nItem: {i}]"
            ));
        }
        // a data permitida e' a do texto da NT (UB118a-30): fica fixa mesmo com outro inicio da cobranca
        // (`reforma::calendario`) -- o `conferir` nao recusa o que a SEFAZ aceita
        if dp < "2027-01-01" {
            out.push(format!(
                "1320-Rejeicao: Data da perda menor que a data permitida [nItem: {i}]"
            ));
        }
        if dp > dia.format("%Y-%m-%d").to_string().as_str() {
            out.push(format!(
                "1321-Rejeicao: Data da perda maior que a data atual [nItem: {i}]"
            ));
        }
    }
    out
}

/// `gCredPresOper` do item (NT 2025.002 v1.61). Pela data da 3a onda da v1.60: UB122-30 (1322, residuos so' com o codigo
/// 03, que nem se apropria pela nota) e UB122-40 (1323, o 04 pede o `indBemMovelUsado` 1). Sem data:
/// UB125-10 (1107) e UB129-10 (1124), o `vCredPres` do codigo 04 ate' o `vProd` do item.
fn cred_pres(n: &Nota) -> Vec<String> {
    let mut out = Vec::new();
    let Some(dia) = dia_uf(n).filter(|_| n.modelo == 55) else {
        return out;
    };
    let onda3 = desde(n, dia, "nt2025_002.v1_60_onda3");
    for (i, it) in n.itens.iter().enumerate() {
        let i = i + 1;
        let Some(ib) = it.ibscbs.as_ref() else {
            continue;
        };
        let Some((_, ccp)) = ib
            .tags()
            .into_iter()
            .find(|(c, _)| c.ends_with("/gCredPresOper/cCredPres"))
        else {
            continue;
        };
        if onda3 {
            if ccp != "03" && ib.cclass_trib == "410016" {
                out.push(format!(
                    "1322-Rejeicao: cClassTrib incompativel com o cCredPres informado [nItem: {i}]"
                ));
            }
            if ccp == "04" && it.ind_bem_movel_usado.as_deref().map(str::trim) != Some("1") {
                out.push(format!(
                    "1323-Rejeicao: cCredPres informado exige indBemMovelUsado igual a 1 [nItem: {i}]"
                ));
            }
        }
        if ccp != "04" {
            continue;
        }
        // quantidade ou preco ilegivel: o `montar` recusa a nota com o nome do campo
        let vprod = match &it.valor_produto {
            Some(v) => Dec::parse(v, "vProd"),
            None => Dec::parse(&it.quantidade, "qCom")
                .and_then(|q| Dec::parse(&it.valor_unitario, "vUnCom").map(|v| q.vezes(v))),
        };
        let Ok(vprod) = vprod.map(c) else { continue };
        for (v, cod, trib) in [
            (ib.v_cred_pres_ibs, "1107", "do IBS"),
            (ib.v_cred_pres_cbs, "1124", "da CBS"),
        ] {
            if i128::from(v) > vprod {
                out.push(format!(
                    "{cod}-Rejeicao: Valor do Credito Presumido {trib} nao pode ser superior a vProd [nItem: {i}]"
                ));
            }
        }
    }
    out
}

/// O credito presumido pela data do `dhEmi`: o calculo do item ja' recusa pela `data` dele, que pode ser outra. UB122a-20
/// (1325, 3a onda da NT 2025.002 v1.60), UB126-10 (1056, IBS de 2033 em diante) e UB130-10 (1060, CBS de 2027 em diante).
/// O `montar` recusa a primeira; o `conferir` lista todas.
pub(crate) fn cred_pres_pela_emissao(n: &Nota) -> Vec<super::nfce::Rej> {
    let mut out = Vec::new();
    let Some(dia) = dia_uf(n).filter(|_| n.modelo == 55) else {
        return out;
    };
    let onda3 = desde(n, dia, "nt2025_002.v1_60_onda3");
    for (i, it) in n.itens.iter().enumerate() {
        let i = i + 1;
        let Some(ib) = it.ibscbs.as_ref() else {
            continue;
        };
        let mut rej = |cstat, campo, texto: &str| {
            out.push(super::nfce::Rej {
                cstat,
                campo,
                msg: format!("{texto} [nItem: {i}]"),
            });
        };
        if onda3 && ib.falta_dec_pag {
            rej(
                "1325",
                "xDecPag",
                "Declaracao de pagamento ao fornecedor nao informada",
            );
        }
        let tags = ib.tags();
        let suspensa = |grupo: &str| {
            tags.iter()
                .any(|(c, _)| c.ends_with(&format!("/{grupo}/vCredPresCondSus")))
        };
        if dia.year() < 2033 && suspensa("gIBSCredPres") {
            rej(
                "1056",
                "vCredPresCondSus",
                "Valor do Credito Presumido em condicao suspensiva do IBS informado indevidamente",
            );
        }
        if dia.year() < 2027 && suspensa("gCBSCredPres") {
            rej(
                "1060",
                "vCredPresCondSus",
                "Valor do Credito Presumido da CBS informado indevidamente",
            );
        }
    }
    out
}

/// VC02-02 (1328, 3a onda da NT 2025.002 v1.60): o item nao referencia a propria nota.
pub(crate) fn vc02_02(n: &Nota, chave: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(dia) = dia_uf(n) else { return out };
    if n.modelo != 55 || !desde(n, dia, "nt2025_002.v1_60_onda3") {
        return out;
    }
    for (i, it) in n.itens.iter().enumerate() {
        for r in refs(it) {
            if chave_dfe::limpar(&r.chave) == chave {
                out.push(format!(
                    "1328-Rejeicao: DFe referenciado no item com a mesma Chave de Acesso do DFe atual [nItem: {}]",
                    i + 1
                ));
            }
        }
    }
    out
}

/// Os codigos de [`aliquota_pela_emissao`].
pub(crate) const CSTAT_ALIQUOTA: [&str; 5] = ["1026", "1036", "1037", "1313", "1314"];

/// Alguma chave de acesso e' de NF-e ou NFC-e emitida antes de 2027?
fn antes_de_2027<'a>(mut chaves: impl Iterator<Item = &'a str>) -> bool {
    chaves.any(|c| super::json::ano_nfe_da_chave(c).is_some_and(|ano| ano < 2027))
}

/// A forma da CBS na monofasia de combustiveis pelo ano da EMISSAO (NT 2025.002 v1.62): em 2026 ad valorem (UB95a-10,
/// 1245, e UB100-20, 1259; a homologacao aceita tambem o ad rem), de 2027 em diante ad rem (UB95a-20, 1246, e UB100-10,
/// 1258), que em producao comecou em 01/03/2027. A devolucao, o complemento e o retorno de nota emitida antes de 2027
/// ficam fora das regras de 2027. O calculo do item confere pela `data` dele, que pode ser outra.
pub(crate) fn mono_pela_emissao(n: &Nota) -> Vec<super::nfce::Rej> {
    let mut out = Vec::new();
    let Some(dia) = dia_uf(n).filter(|_| matches!(n.modelo, 55 | 65)) else {
        return out;
    };
    // tipo de credito ou debito invalido: o `montar` recusa com o campo, e o `conferir` lista a recusa
    let Ok((deb, cred)) = tipos(n) else {
        return out;
    };
    let (deb, cred, homologacao) = (deb.as_deref(), cred.as_deref(), n.tp_amb != 1);
    let no_cabecalho = (matches!(n.fin_nfe, 2 | 4) || cred == Some("03"))
        && antes_de_2027(n.refs_nfe.iter().map(String::as_str));
    let no_item = n.fin_nfe == 4 || cred == Some("06") || deb == Some("09");
    let ad_rem = desde(n, dia, "nt2025_002.cbs_ad_rem");
    for (i, it) in n.itens.iter().enumerate() {
        let Some(ib) = it
            .ibscbs
            .as_ref()
            .filter(|b| b.grupo == Some("gIBSCBSMono"))
        else {
            continue;
        };
        let tags = ib.tags();
        let tem = |no: &str| tags.iter().any(|(c, _)| c.split('/').any(|p| p == no));
        let (rem, valorem) = (tem("gCBSMonoAdRem"), tem("gCBSMonoAdValorem"));
        // sem o grupo da CBS o calculo do item ja' decidiu se ele era obrigatorio
        if !(rem || valorem) {
            continue;
        }
        let mut rej = |cstat, campo, texto: &str| {
            out.push(super::nfce::Rej {
                cstat,
                campo,
                msg: format!("{texto} [nItem: {}]", i + 1),
            });
        };
        if dia.year() <= 2026 {
            if !homologacao && rem {
                rej(
                    "1245",
                    "gCBSMonoAdRem",
                    "Tributacao Monofasica Ad Rem da CBS informada indevidamente",
                );
            }
            if !homologacao && !valorem {
                rej(
                    "1259",
                    "gCBSMonoAdValorem",
                    "Nao informada Tributacao Monofasica Ad Valorem da CBS",
                );
            }
        } else if ad_rem
            && !no_cabecalho
            && !(no_item && antes_de_2027(refs(it).iter().map(|r| r.chave.as_str())))
        {
            if !rem {
                rej(
                    "1246",
                    "gCBSMonoAdRem",
                    "Nao informada Tributacao Monofasica Ad Rem da CBS",
                );
            }
            if valorem {
                rej(
                    "1258",
                    "gCBSMonoAdValorem",
                    "Tributacao Monofasica Ad Valorem da CBS informada indevidamente",
                );
            }
        }
    }
    out
}

/// As aliquotas do `gIBSCBS` de cada item contra as da lei na data do `dhEmi`: UB18-10 (1026), UB37-10 (1036), UB56-10 e
/// UB56-20 (1037) e, na compra governamental, UB18-20 (1313) e UB37-20 (1314), NT 2025.002 v1.62. O calculo do item ja'
/// confere pela `data` dele, que pode ser outra: o pedido guardado antes de 01/03/2027 e emitido depois sairia com a
/// aliquota do periodo de testes. O `montar` recusa a primeira; o `conferir` lista todas. Decide o que a NOTA diz
/// (finalidade, regime do emitente, ente comprador, ambiente).
///
/// # Errors
///
/// [`ErroMontagem`] quando as aliquotas `publicadas` do item nao servem para a data da emissao.
pub(crate) fn aliquota_pela_emissao(n: &Nota) -> Res<Vec<super::nfce::Rej>> {
    use crate::reforma::{calculo, calendario};
    let mut out = Vec::new();
    let Some(dia) = dia_uf(n).filter(|_| matches!(n.modelo, 55 | 65)) else {
        return Ok(out);
    };
    // tipo de credito ou debito invalido: o `montar` recusa com o campo, e o `conferir` lista a recusa
    let Ok((deb, cred)) = tipos(n) else {
        return Ok(out);
    };
    let (data, fin) = (dia.to_string(), n.fin_nfe.to_string());
    for (i, it) in n.itens.iter().enumerate() {
        let i = i + 1;
        let Some(ib) = it.ibscbs.as_ref().filter(|b| b.grupo == Some("gIBSCBS")) else {
            continue;
        };
        // excecao 1: tributacao regular leva aliquota zero
        if ib.tags().iter().any(|(c, _)| c.contains("/gTribRegular/")) {
            continue;
        }
        let ctx = calculo::ContextoDaLei {
            fin_nfe: Some(&fin),
            tp_nf_credito: cred.as_deref(),
            tp_nf_debito: deb.as_deref(),
            cbs_zero_ok: ib.cbs_zero_ok,
            compra_gov: n.compra_gov.is_some(),
            tp_ente_gov: n.compra_gov.as_ref().map(|c| c.tp_ente),
            crt2_sem_regime: match &it.fornecimento {
                Some(f) => super::partes::simples_sem_regular(f, n.tp_amb) == Some(2),
                None => n.emit.crt == 2 && n.emit.tp_regime_ibscbs.is_none(),
            },
            homologacao: n.tp_amb != 1,
        };
        let aliquotas = (ib.ibs_uf.p, ib.ibs_mun.p, ib.cbs.p);
        let fora = calendario::com_inicio_fixo_em(n.inicio_cobranca, || {
            calculo::fora_da_lei(aliquotas, &data, ib.publicadas.as_ref(), &ctx)
        })
        .map_err(|e| erro(format!("item {i}: {e}"), "IBSCBS"))?;
        for e in fora {
            // CALADO-OK: o `rsplit` sempre devolve um pedaco (sem a barra, o texto inteiro)
            let codigo = e.regra.rsplit('/').next().unwrap_or("");
            let (cstat, campo, texto) = match codigo {
                "1026" => ("1026", "pIBSUF", "Aliquota do IBS da UF invalida"),
                "1036" => ("1036", "pIBSMun", "Aliquota do IBS do Municipio invalida"),
                "1313" => (
                    "1313",
                    "pIBSUF",
                    "Aliquota do IBS da UF invalida na compra governamental",
                ),
                "1314" => (
                    "1314",
                    "pIBSMun",
                    "Aliquota do IBS do Municipio invalida na compra governamental",
                ),
                _ => ("1037", "pCBS", "Aliquota da CBS invalida"),
            };
            // o tributo, o valor do item e o da lei; a fonte legal da aliquota fica na mensagem do calculo do item
            // CALADO-OK: o `split` sempre devolve um pedaco (sem a fonte legal, a mensagem inteira)
            let motivo = e.mensagem.split(" (LC 214").next().unwrap_or("");
            // CALADO-OK: idem
            let motivo = motivo.split(" -- NT 2025.002").next().unwrap_or("");
            out.push(super::nfce::Rej {
                cstat,
                campo,
                msg: format!("{texto} [nItem: {i}]: na data da emissao, {motivo}"),
            });
        }
    }
    Ok(out)
}
