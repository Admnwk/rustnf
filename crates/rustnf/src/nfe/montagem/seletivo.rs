// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Imposto Seletivo na nota (NT 2026.013 v1.00): a leitura do `seletivo` do item, a conferencia do grupo `IS` contra a
//! nota e os itens de NCM sujeito que vao sem ele. As tabelas e a conta estao em [`crate::reforma::seletivo`].
//!
//! O grupo existe no leiaute a partir de 25/01/2027 (homologacao) e 02/02/2027 (producao). A cobranca do IS comeca com a
//! do IBS e da CBS, em 01/03/2027 ([`crate::reforma::calendario`]): antes dela o grupo pode ir na nota, e o `vIS` nao
//! soma no `vItem` nem no `vNFTot`.

use chrono::NaiveDate;
use serde_json::Value;

use super::formato::{erro, erro_r, na_uf, sem_separador, Res};
use super::json::opt_obj;
use super::modelo::{Item, Nota};
use super::partes::refs_do_item;
use super::{erro_chave, uf_nota, vigencia, ErroMontagem};
use crate::chave_dfe;
use crate::reforma::seletivo::{is_do_item, sujeito, EntradaIS, ItemIS};
use crate::reforma::ErroReforma;

/// Notas de credito e de debito em que a vigencia da tabela vale tambem no mes da nota referenciada (UB01-25, UB02-15 e
/// UB03-20, excecao), junto da complementar e da devolucao.
const REF_CREDITO: [&str; 4] = ["01", "03", "04", "06"];
const REF_DEBITO: [&str; 2] = ["04", "09"];
/// Notas de credito e de debito que nao tem o grupo do Imposto Seletivo (UB01-30, excecao 4).
const SEM_GRUPO_CREDITO: [&str; 2] = ["02", "05"];
const SEM_GRUPO_DEBITO: [&str; 7] = ["01", "02", "03", "05", "06", "07", "08"];
/// UB01-30, excecao 5: nota referenciada emitida antes de fevereiro de 2027.
const PRIMEIRO_MES: &str = "2027-02";

/// (`tpNFCredito`, `tpNFDebito`) com 2 digitos; vazio quando nao ha.
fn tipo_da_nota(n: &Nota) -> (String, String) {
    let dois = |v: &Option<String>| match v.as_deref().map(str::trim) {
        None | Some("") => String::new(),
        Some(s) => format!("{s:0>2}"),
    };
    (dois(&n.tp_nf_credito), dois(&n.tp_nf_debito))
}

fn sem_grupo(n: &Nota) -> bool {
    let (cred, deb) = tipo_da_nota(n);
    (n.fin_nfe == 5 && SEM_GRUPO_CREDITO.contains(&cred.as_str()))
        || (n.fin_nfe == 6 && SEM_GRUPO_DEBITO.contains(&deb.as_str()))
}

/// AAAA-MM das notas referenciadas (as do item; sem elas, as do cabecalho), so' nos tipos de nota da excecao da UB01-25.
pub(super) fn meses_referenciados(n: &Nota, it: &Item, k: &str) -> Res<Vec<String>> {
    let (cred, deb) = tipo_da_nota(n);
    let da_excecao = matches!(n.fin_nfe, 2 | 4)
        || (n.fin_nfe == 5 && REF_CREDITO.contains(&cred.as_str()))
        || (n.fin_nfe == 6 && REF_DEBITO.contains(&deb.as_str()));
    if !da_excecao {
        return Ok(Vec::new());
    }
    let do_item: Vec<String> = refs_do_item(it, k)?.into_iter().map(|r| r.chave).collect();
    let chaves = if do_item.is_empty() {
        &n.refs_nfe
    } else {
        &do_item
    };
    let mut meses: Vec<String> = chaves
        .iter()
        // a chave torta tem recusa propria
        .filter(|c| erro_chave(c).is_none())
        .map(|c| chave_dfe::limpar(c))
        .filter_map(|c| Some(format!("20{}-{}", c.get(2..4)?, c.get(4..6)?)))
        .collect();
    meses.sort();
    meses.dedup();
    Ok(meses)
}

fn antes_do_leiaute(n: &Nota, k: &str, dia: NaiveDate) -> Res<()> {
    let inicio = vigencia("nt2026_013.campos", n.tp_amb);
    if dia >= inicio {
        return Ok(());
    }
    let ambiente = if n.tp_amb == 1 {
        "producao"
    } else {
        "homologacao"
    };
    Err(erro_r(
        format!(
            "{k}o grupo do Imposto Seletivo so' existe no leiaute da NT 2026.013, a partir de {} ({ambiente})",
            inicio.format("%d/%m/%Y")
        ),
        "IS",
        "225",
    ))
}

/// O grupo `IS` do item, do pedido: a data, o documento, o NCM e o EXTIPI sao os da nota; o `mes_ref`, quando ausente, sai
/// da nota referenciada.
pub(crate) fn ler(n: &Nota, it: &Item, v: &Value, k: &str) -> Res<Option<ItemIS>> {
    let Some(s) = opt_obj(v, "seletivo") else {
        return Ok(None);
    };
    let Some(o) = s.as_object() else {
        return Err(erro(format!("{k}seletivo: esperado objeto"), "IS"));
    };
    for c in ["data", "documento", "ncm", "extipi"] {
        if o.contains_key(c) {
            return Err(erro(
                format!("{k}seletivo: tire '{c}', que vem da nota e do item"),
                "IS",
            ));
        }
    }
    let dia = na_uf(&n.emissao, &uf_nota(n)?).date_naive();
    antes_do_leiaute(n, k, dia)?;
    let mut e = EntradaIS::de_json(s).map_err(|e| da_tabela(k, &e))?;
    if e.mes_ref.as_deref().is_none_or(|m| m.trim().is_empty()) {
        let mut meses = meses_referenciados(n, it, k)?;
        if meses.len() > 1 {
            return Err(erro(
                format!(
                    "{k}notas referenciadas de meses diferentes ({}): informe em seletivo.mes_ref o mes da nota deste item",
                    meses.join(", ")
                ),
                "IS",
            ));
        }
        e.mes_ref = meses.pop();
    }
    e.data = dia.to_string();
    e.documento = n.modelo.to_string();
    e.ncm = Some(sem_separador(&it.ncm));
    e.extipi = it.extipi.as_deref().map(sem_separador);
    is_do_item(&e).map(Some).map_err(|e| da_tabela(k, &e))
}

fn da_tabela(k: &str, e: &ErroReforma) -> ErroMontagem {
    // "UB02-10/1014": a rejeicao vem depois da barra; recusa sem codigo da SEFAZ fica so' com a mensagem
    let codigo = e.regra.rsplit_once('/').map_or("", |(_, c)| c);
    erro_r(format!("{k}{e}"), "IS", codigo)
}

/// O grupo `IS` pronto e' DESTE item e DESTA nota, e os codigos dele valem no dia? A previsao de vigencia muda o dia sem
/// refazer a conta: o codigo que vence sai daqui como recusa.
pub(crate) fn conferir(n: &Nota, it: &Item, k: &str, dia: NaiveDate) -> Res<()> {
    let Some(s) = &it.seletivo else { return Ok(()) };
    antes_do_leiaute(n, k, dia)?;
    if sem_grupo(n) {
        let (cred, deb) = tipo_da_nota(n);
        let tipo = if n.fin_nfe == 5 {
            format!("credito {cred}")
        } else {
            format!("debito {deb}")
        };
        return Err(erro(
            format!(
                "{k}nota de {tipo} nao leva o grupo do Imposto Seletivo: tire o IS do item -- NT 2026.013 UB01-30, excecao 4"
            ),
            "IS",
        ));
    }
    let ex = match it.extipi.as_deref().map(sem_separador) {
        Some(e) if !e.is_empty() => format!("{e:0>3}"),
        _ => String::new(),
    };
    let documento = if n.modelo == 55 { "nfe" } else { "nfce" };
    for (nome, do_is, da_nota) in [
        ("a data", s.data.as_str(), dia.to_string()),
        ("o documento", s.documento.as_str(), documento.to_string()),
        ("o NCM", s.ncm.as_str(), sem_separador(&it.ncm)),
        // CALADO-OK: o EXTIPI que o calculo nao teve se compara vazio com o do item, e a diferenca recusa
        ("o EXTIPI", s.extipi.as_deref().unwrap_or(""), ex),
    ] {
        if do_is != da_nota {
            return Err(erro(
                format!(
                    "{k}o Imposto Seletivo foi calculado com {nome} '{do_is}' e a nota tem '{da_nota}': calcule de novo com \
                     os dados da nota"
                ),
                "IS",
            ));
        }
    }
    if let Some(m) = &s.mes_ref {
        if !meses_referenciados(n, it, k)?.contains(m) {
            return Err(erro_r(
                format!(
                    "{k}mes_ref {m} do Imposto Seletivo nao e' o de nenhuma nota referenciada (so' vale em devolucao, \
                     complementar, credito 01/03/04/06 e debito 04/09) -- NT 2026.013 UB01-25"
                ),
                "IS",
                "1011",
            ));
        }
    }
    s.conferir_tabelas().map_err(|e| da_tabela(k, &e))
}

/// UB01-30, excecao 2: o produtor rural (`tpIE` 5 no cadastro de contribuintes). Quem emite com CPF e IE e' produtor rural;
/// com CNPJ a nota nao diz, e o pedido o informa em `emit.produtor_rural`.
fn produtor_rural(n: &Nota) -> bool {
    let com_ie = n
        .emit
        .ie
        .as_deref()
        .is_some_and(|ie| ie.bytes().any(|b| b.is_ascii_digit()));
    n.emit.produtor_rural || (sem_separador(&n.emit.documento).len() == 11 && com_ie)
}

/// O dia em que a SEFAZ passa a recusar o item sem o grupo (UB01-30) no ambiente da nota.
pub(crate) fn inicio_da_exigencia(n: &Nota) -> NaiveDate {
    vigencia("nt2026_013.regras", n.tp_amb)
}

/// UB01-30 (1013): o produto sujeito ao Imposto Seletivo leva o grupo `IS`, tambem na revenda (cClassTribIS 410003).
pub(crate) fn exigido(n: &Nota) -> Vec<String> {
    // CALADO-OK: a UF que nao existe tem recusa propria na montagem
    if super::regras::dia_uf(n).is_none_or(|dia| dia < inicio_da_exigencia(n)) {
        return Vec::new();
    }
    itens_sem_o_grupo(n)
        .into_iter()
        .map(|k| {
            format!("1013-Rejeicao: E exigido o uso do Imposto Seletivo para este NCM [nItem: {k}]")
        })
        .collect()
}

/// `nItem` dos itens de NCM sujeito ao Imposto Seletivo que vao SEM o grupo `IS` (UB01-30, rejeicao 1013), desde que o
/// grupo existe no leiaute. So' na NF-e 55: na NT 2026.013 v1.00 o "/65" e a nota "Implementacao Futura" desta regra
/// estao tachados.
pub(crate) fn itens_sem_o_grupo(n: &Nota) -> Vec<usize> {
    let Ok(uf) = uf_nota(n) else {
        return Vec::new();
    };
    let dia = na_uf(&n.emissao, &uf).date_naive();
    if n.modelo != 55
        || dia < vigencia("nt2026_013.campos", n.tp_amb)
        || n.emit.crt == 4
        || produtor_rural(n)
        || sem_grupo(n)
    {
        return Vec::new();
    }
    let iso = dia.to_string();
    let falta = |it: &Item| {
        it.seletivo.is_none()
            // excecao 3: a entrada do importador
            && !(n.tp_nf == 0 && sem_separador(&it.cfop).starts_with('3'))
            // CALADO-OK: o NCM torto tem recusa propria
            && sujeito(&sem_separador(&it.ncm), &iso, None).unwrap_or(false)
            && !meses_referenciados(n, it, "")
                // CALADO-OK: `dfe_ref` e `dfe_refs` no mesmo item tem recusa propria na montagem
                .unwrap_or_default()
                .iter()
                .any(|m| m.as_str() < PRIMEIRO_MES)
    };
    n.itens
        .iter()
        .enumerate()
        .filter(|(_, it)| falta(it))
        .map(|(i, _)| i + 1)
        .collect()
}
