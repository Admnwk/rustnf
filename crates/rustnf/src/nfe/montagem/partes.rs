// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Emitente, destinatario, retirada e entrega, e o que o regime do emitente (CRT e `tpRegimeIBSCBS`) permite no item
//! do IBS/CBS.

use chrono::{DateTime, FixedOffset, NaiveDate};

use super::formato::{digitos, documento, erro, erro_r, na_uf, txt, txt_ou_none, uf_codigo, Res};
use super::ide::{conferir_sem_ie, tipos};
use super::modelo::{DfeRef, Endereco, Fornecimento, Item, Local, Nota};
use super::{uf_nota, vigencia, X};
use crate::chave_dfe;

/// Dominio de comprimento da inscricao estadual (2 a 14 digitos).
fn tam_ie() -> Vec<usize> {
    (2..15).collect()
}

/// IE invalida para a UF (MOC 7.00, Anexo I: erro no tamanho, na composicao ou no digito verificador): `regra` e' a
/// rejeicao do campo. Sem UF, com `EX` ou com UF desconhecida nao confere (a UF tem a sua propria regra).
pub(crate) fn ie_da_uf(ie: &str, uf: &str, campo: &str, regra: &str) -> Res<()> {
    let uf = uf.trim().to_ascii_uppercase();
    if uf.is_empty() || uf == "EX" {
        return Ok(());
    }
    match crate::ie::validar(ie, &uf) {
        Ok(()) | Err(crate::ie::ErroIe::Uf(_)) => Ok(()),
        Err(e) => Err(erro_r(
            format!("{campo} invalida para {uf}: {e} (rejeicao {regra})"),
            campo,
            regra,
        )),
    }
}

pub(crate) fn endereco(x: &mut X, tag: &str, e: &Endereco, ra: bool, cep_obrig: bool) -> Res<()> {
    x.abre(tag);
    campos_endereco(x, tag, e, ra, cep_obrig, true)?;
    x.fecha(tag);
    Ok(())
}

/// O CPF ou o CNPJ com o digito verificador conferido, antes da SEFAZ: `quem` diz de quem e' na mensagem e `regras`
/// sao as rejeicoes (CPF, CNPJ) daquela tag.
pub(crate) fn documento_valido(
    v: &str,
    campo: &str,
    quem: &str,
    regras: (&str, &str),
) -> Res<(&'static str, String)> {
    let (tipo, doc) = documento(v, campo)?;
    let (ok, regra) = if tipo == "CPF" {
        (chave_dfe::cpf_valido(&doc), regras.0)
    } else {
        (chave_dfe::cnpj_valido(&doc), regras.1)
    };
    if !ok {
        return Err(erro_r(
            format!("{tipo} {quem} invalido (zeros, repetido ou digito verificador): {doc}"),
            campo,
            regra,
        ));
    }
    Ok((tipo, doc))
}

/// Retirada ou entrega (`TLocal`): CNPJ ou CPF, `xNome`, endereco, CEP, pais, fone, `email` e `IE`, na ordem do XSD.
pub(crate) fn local(x: &mut X, tag: &str, lc: Option<&Local>, ra: bool) -> Res<()> {
    let Some(lc) = lc else { return Ok(()) };
    x.abre(tag);
    let (quem, regras) = if tag == "retirada" {
        ("do local de retirada", ("540", "512"))
    } else {
        ("do local de entrega", ("541", "514"))
    };
    let (tipo, doc) = documento_valido(&lc.documento, &format!("{tag}/CNPJ"), quem, regras)?;
    x.t(tipo, &doc);
    x.o(
        "xNome",
        &txt_ou_none(&lc.nome, &format!("{tag}/xNome"), 60, 2, ra)?,
    );
    campos_endereco(x, tag, &lc.endereco, ra, false, false)?;
    x.o(
        "email",
        &txt_ou_none(&lc.email, &format!("{tag}/email"), 60, 1, false)?,
    );
    if let Some(ie) = lc
        .ie
        .as_ref()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
    {
        let v = if ie == "ISENTO" {
            ie
        } else {
            digitos(&ie, &format!("{tag}/IE"), &tam_ie())?
        };
        ie_da_uf(&v, &lc.endereco.uf, &format!("{tag}/IE"), "971")?;
        x.t("IE", &v);
    }
    x.fecha(tag);
    Ok(())
}

/// Campos do endereco na ordem do XSD. Emitente e destinatario levam o pais (1058, BRASIL) mesmo sem ele no pedido;
/// retirada e entrega so' o levam se informado.
fn campos_endereco(
    x: &mut X,
    tag: &str,
    e: &Endereco,
    ra: bool,
    cep_obrig: bool,
    pais_padrao: bool,
) -> Res<()> {
    x.t(
        "xLgr",
        &txt(&e.logradouro, &format!("{tag}/xLgr"), 60, 2, ra)?,
    );
    x.t("nro", &txt(&e.numero, &format!("{tag}/nro"), 60, 1, ra)?);
    x.o(
        "xCpl",
        &txt_ou_none(&e.complemento, &format!("{tag}/xCpl"), 60, 1, ra)?,
    );
    x.t(
        "xBairro",
        &txt(&e.bairro, &format!("{tag}/xBairro"), 60, 2, ra)?,
    );
    x.t(
        "cMun",
        &digitos(&e.cod_municipio, &format!("{tag}/cMun"), &[7])?,
    );
    x.t(
        "xMun",
        &txt(&e.municipio, &format!("{tag}/xMun"), 60, 2, ra)?,
    );
    let uf = e.uf.trim().to_uppercase();
    if uf_codigo(&uf).is_none() && uf != "EX" {
        return Err(erro(
            format!("{tag}/UF invalida: {:?}", e.uf),
            &format!("{tag}/UF"),
        ));
    }
    x.t("UF", &uf);
    match &e.cep {
        None if cep_obrig => {
            return Err(erro(
                format!("{tag}/CEP obrigatorio"),
                &format!("{tag}/CEP"),
            ))
        }
        None => {}
        Some(c) => x.t("CEP", &digitos(c, &format!("{tag}/CEP"), &[8])?),
    }
    let (mut cod_pais, mut pais) = (
        e.cod_pais.clone().filter(|s| !s.is_empty()),
        e.pais.clone().filter(|s| !s.is_empty()),
    );
    if uf != "EX" {
        if pais_padrao {
            cod_pais = cod_pais.or_else(|| Some("1058".into()));
            pais = pais.or_else(|| Some("BRASIL".into()));
        }
    } else if cod_pais.is_none() || pais.is_none() {
        return Err(erro(
            format!("{tag}: UF EX (exterior) exige cPais e xPais"),
            &format!("{tag}/cPais"),
        ));
    }
    if let Some(c) = &cod_pais {
        x.t("cPais", &digitos(c, &format!("{tag}/cPais"), &[4])?);
    }
    let pais = txt_ou_none(&pais, &format!("{tag}/xPais"), 60, 2, ra)?;
    if tag == "enderEmit" {
        // o leiaute so' aceita o Brasil no emitente
        if cod_pais.as_deref().is_some_and(|c| c.trim() != "1058") {
            return Err(erro(
                "enderEmit/cPais: o emitente e' do Brasil (1058)",
                "enderEmit/cPais",
            ));
        }
        if pais
            .as_deref()
            .is_some_and(|p| p != "Brasil" && p != "BRASIL")
        {
            return Err(erro(
                "enderEmit/xPais: o emitente e' do Brasil (BRASIL)",
                "enderEmit/xPais",
            ));
        }
    }
    x.o("xPais", &pais);
    if let Some(f) = e.fone.as_ref().filter(|s| !s.is_empty()) {
        x.t(
            "fone",
            &digitos(f, &format!("{tag}/fone"), &(6..15).collect::<Vec<_>>())?,
        );
    }
    Ok(())
}

/// C22-10 (NT 2025.002): municipios da Zona Franca de Manaus e das Areas de Livre Comercio.
pub(crate) const MUNICIPIOS_SUFRAMA: [&str; 12] = [
    "1302603", "1303569", "1301902", "1304062", "1600303", "1600600", "1100106", "1400100",
    "1400159", "1200104", "1200252", "1200203",
];

/// Inscricao na Suframa: no minimo 9 digitos, o ultimo e' o DV (modulo 11, pesos 2 a 9, dos 8 primeiros).
pub(crate) fn suframa_valida(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 9 || !b.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let mut soma = 0u32;
    for (i, c) in b[..8].iter().rev().enumerate() {
        soma += u32::from(c - b'0') * (2 + (i as u32 % 8));
    }
    let r = soma % 11;
    let dv = if r < 2 { 0 } else { 11 - r };
    u32::from(b[8] - b'0') == dv
}

pub(crate) fn emit(x: &mut X, n: &Nota) -> Res<()> {
    let e = &n.emit;
    let ra = n.remover_acento;
    x.abre("emit");
    let (tipo, doc) = documento_valido(&e.documento, "emit/CNPJ", "do emitente", ("401", "207"))?;
    x.t(tipo, &doc);
    x.t("xNome", &txt(&e.nome, "emit/xNome", 60, 2, ra)?);
    x.o("xFant", &txt_ou_none(&e.fantasia, "emit/xFant", 60, 1, ra)?);
    endereco(x, "enderEmit", &e.endereco, ra, true)?;
    if let Some(ie) = &e.ie {
        let ie = ie.trim().to_uppercase();
        let v = if ie == "ISENTO" {
            ie
        } else {
            digitos(&ie, "emit/IE", &tam_ie())?
        };
        if v.chars().all(|c| c == '0') {
            // C17-20 (NT 2026.007 v1.11): a IE so' com zeros segue recusada
            return Err(erro_r(
                "emit/IE so' com zeros: sem IE, deixe o campo vazio (contribuinte exclusivo do IBS/CBS) -- C17-20",
                "emit/IE",
                "209",
            ));
        }
        ie_da_uf(&v, &e.endereco.uf, "emit/IE", "209")?;
        x.t("IE", &v);
    } else {
        conferir_sem_ie(n, tipo)?;
    }
    if let Some(s) = e.iest.as_ref().filter(|s| !s.is_empty()) {
        let v = digitos(s, "emit/IEST", &tam_ie())?;
        // UF da IEST: a do local de entrega no faturamento direto de veiculo novo (tpOp 2), a do destinatario nos
        // demais casos (MOC 7.00, Anexo I, rejeicao 211)
        let direto = n
            .itens
            .iter()
            .any(|it| it.veiculo.as_ref().is_some_and(|v| v.tp_op.trim() == "2"));
        let uf = match (
            &n.entrega,
            n.dest.as_ref().and_then(|d| d.endereco.as_ref()),
        ) {
            (Some(en), _) if direto => en.endereco.uf.clone(),
            (_, Some(ed)) => ed.uf.clone(),
            _ => String::new(),
        };
        ie_da_uf(&v, &uf, "emit/IEST", "211")?;
        x.t("IEST", &v);
    }
    if let Some(im) = e.im.as_ref().filter(|s| !s.is_empty()) {
        x.t("IM", &txt(im, "emit/IM", 15, 1, true)?);
        if let Some(c) = e.cnae.as_ref().filter(|s| !s.is_empty()) {
            x.t("CNAE", &digitos(c, "emit/CNAE", &[7])?);
        }
    }
    if !(1..=4).contains(&e.crt) {
        return Err(erro(format!("CRT invalido: {}", e.crt), "CRT"));
    }
    x.t("CRT", &e.crt.to_string());
    if let Some(tp) = e.tp_regime_ibscbs {
        // PL_010h: logo depois do CRT
        x.t("tpRegimeIBSCBS", &tp.to_string());
    }
    if let Some(s) = e.isuf.as_ref().filter(|s| !s.trim().is_empty()) {
        // PL_010h: ultimo filho do emit
        let s = digitos(s, "ISUFEmit", &[8, 9])?;
        let cmun = digitos(&e.endereco.cod_municipio, "enderEmit/cMun", &[7])?;
        if !MUNICIPIOS_SUFRAMA.contains(&cmun.as_str()) {
            return Err(erro_r(
                format!(
                    "ISUFEmit com emitente fora da ZFM/ALC (cMun {}) -- C22-10",
                    e.endereco.cod_municipio
                ),
                "ISUFEmit",
                "1185",
            ));
        }
        if !suframa_valida(&s) {
            return Err(erro_r(
                format!("ISUFEmit {s} com digito verificador invalido -- C22-20"),
                "ISUFEmit",
                "1186",
            ));
        }
        x.t("ISUFEmit", &s);
    }
    x.fecha("emit");
    Ok(())
}

/// Qual `gTribSN` o regime do emitente leva no item.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Sn {
    /// Nenhum.
    Nao,
    /// So' o `gCBSSN`.
    Cbs,
    /// `gIBSSN` e `gCBSSN`.
    IbsCbs,
}

/// O que o regime do emitente permite no item, pela tabela da secao 2.3 da NT 2026.005 (colunas `cAtivSN`, `gIBSCBS`
/// e `gTribSN`, por CRT e `tpRegimeIBSCBS`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Regime {
    /// O item informa o `cAtivSN`.
    pub(crate) ativ_sn: bool,
    /// O `gTribSN` do item.
    pub(crate) trib_sn: Sn,
    /// O item leva o `gIBSCBS` (grupo de valores) quando o CST o exige. O Simples sem regime regular (CRT 1 e
    /// `tpRegimeIBSCBS` ausente) nao leva: a tabela diz "nao informar".
    pub(crate) g_ibscbs: bool,
    /// O `gCBS` do item vai com a aliquota zerada (CRT 2 sem regime regular: a CBS da operacao e' a do `gCBSSN`).
    pub(crate) cbs_zerada: bool,
    /// A tabela da secao 2.3 ja' vale na data e no ambiente da nota (pacote PL_010h). Antes disso o item segue a NT
    /// 2025.002: `gIBSCBS` pelo CST, sem `gTribSN`, e o MEI pode informar o grupo IBSCBS.
    pub(crate) tabela: bool,
}

impl Regime {
    const fn novo(ativ_sn: bool, trib_sn: Sn) -> Regime {
        Regime {
            ativ_sn,
            trib_sn,
            g_ibscbs: true,
            cbs_zerada: false,
            tabela: true,
        }
    }
}

/// A tabela da secao 2.3 da NT 2026.005 vale a partir da producao do pacote PL_010h no ambiente (14/12/2026 em
/// producao, NT 2026.005 v1.01; 26/10/2026 em homologacao). A data e' a do `dhEmi` no fuso da UF do emitente.
pub(crate) fn tabela_sn_vigente(emissao: &DateTime<FixedOffset>, uf: &str, tp_amb: i64) -> bool {
    na_uf(emissao, uf).date_naive() >= vigencia("pl_010h", tp_amb)
}

/// Resolve o regime do emitente. Combinacao fora da tabela (por exemplo CRT 1 com `tpRegimeIBSCBS` 2) e' erro: a NT
/// manda nao informar a tag nas situacoes diversas das dela. Antes da vigencia da tabela, o Simples sem
/// `tpRegimeIBSCBS` monta como na NT 2025.002 (o `tpRegimeIBSCBS` informado cai no portao do PL_010h).
pub(crate) fn regime_sn(n: &Nota) -> Res<Regime> {
    let vigente = tabela_sn_vigente(&n.emissao, &uf_nota(n)?, n.tp_amb);
    regime_na_data(n.emit.crt, n.emit.tp_regime_ibscbs, vigente)
}

fn regime_na_data(crt: i64, tp: Option<i64>, vigente: bool) -> Res<Regime> {
    let r = regime_pela_tabela(crt, tp)?;
    if vigente || tp.is_some() {
        return Ok(r);
    }
    Ok(Regime {
        trib_sn: Sn::Nao,
        g_ibscbs: true,
        cbs_zerada: false,
        tabela: false,
        ..r
    })
}

/// O item desta nota e' espelho do item da nota de fornecimento (NT 2026.005, secao 2.4): devolucao (`finNFe` 4), retorno
/// por recusa (credito 03 e 06) e retorno por recusa parcial (debito 09).
pub(crate) fn espelha_o_fornecimento(n: &Nota) -> Res<bool> {
    let (deb, cred) = tipos(n)?;
    Ok(n.fin_nfe == 4
        || matches!(cred.as_deref(), Some("03" | "06"))
        || deb.as_deref() == Some("09"))
}

/// O CRT (1 ou 2) de quem emitiu o fornecimento, se e' do Simples sem o regime regular do IBS/CBS e a nota ja' saiu pela
/// tabela da NT 2026.005: no 1 o item vai sem o `gIBSCBS`, no 2 com o `gCBS` zerado.
pub(crate) fn simples_sem_regular(f: &Fornecimento, tp_amb: i64) -> Option<i64> {
    (matches!(f.crt, 1 | 2)
        && f.tp_regime_ibscbs.is_none()
        && f.emissao >= vigencia("pl_010h", tp_amb))
    .then_some(f.crt)
}

/// O regime que decide os grupos do IBS/CBS do item: o de quem emitiu a nota de fornecimento, se o item a informa; senao, o
/// do emitente. O `cAtivSN` e' sempre o do emitente: fica no produto, fora do espelho.
pub(crate) fn regime_do_item(n: &Nota, it: &Item, k: &str, emitente: Regime) -> Res<Regime> {
    let Some(f) = &it.fornecimento else {
        return Ok(emitente);
    };
    let recusa = |m: String| erro(format!("{k}fornecimento: {m}"), "fornecimento");
    if !espelha_o_fornecimento(n)? {
        return Err(recusa(
            "so' na devolucao (finNFe 4), na nota de credito 03 ou 06 e na de debito 09 -- NT 2026.005 secao 2.4".into(),
        ));
    }
    // o dia do fornecimento e' o do fuso do fornecedor: compara com o do fuso mais adiantado do pais (UTC-2)
    let hoje = n.emissao.naive_utc() - chrono::Duration::hours(2);
    if f.emissao > hoje.date() {
        return Err(recusa(format!(
            "a emissao ({}) e' posterior a desta nota",
            f.emissao.format("%d/%m/%Y")
        )));
    }
    // a data escolhe a tabela: se a chave referenciada diz outro mes, uma das duas esta' errada
    let meses = super::seletivo::meses_referenciados(n, it, k)?;
    let mes = f.emissao.format("%Y-%m").to_string();
    if !meses.is_empty() && !meses.contains(&mes) {
        return Err(recusa(format!(
            "a emissao ({}) nao e' do mes da nota referenciada ({}, pela chave)",
            f.emissao.format("%d/%m/%Y"),
            meses.join(", ")
        )));
    }
    let vigente = f.emissao >= vigencia("pl_010h", n.tp_amb);
    if !vigente && f.tp_regime_ibscbs.is_some() {
        return Err(recusa(format!(
            "a nota de {} nao podia trazer o tpRegimeIBSCBS, que so' existe desde {}: confira o campo e a data",
            f.emissao.format("%d/%m/%Y"),
            vigencia("pl_010h", n.tp_amb).format("%d/%m/%Y")
        )));
    }
    let origem =
        regime_na_data(f.crt, f.tp_regime_ibscbs, vigente).map_err(|e| recusa(e.to_string()))?;
    Ok(Regime {
        ativ_sn: emitente.ativ_sn,
        ..origem
    })
}

fn regime_pela_tabela(crt: i64, tp: Option<i64>) -> Res<Regime> {
    if let Some(t) = tp {
        if !(1..=4).contains(&t) {
            return Err(erro(
                format!("tpRegimeIBSCBS invalido: {t} (1 a 4)"),
                "tpRegimeIBSCBS",
            ));
        }
    }
    Ok(match (crt, tp) {
        (1, None) => Regime {
            g_ibscbs: false,
            ..Regime::novo(true, Sn::IbsCbs)
        },
        (2, None) => Regime {
            cbs_zerada: true,
            ..Regime::novo(true, Sn::Cbs)
        },
        (1, Some(1)) | (2, Some(1)) => Regime::novo(true, Sn::Nao),
        (3, Some(2)) => Regime::novo(true, Sn::IbsCbs),
        (3, Some(3)) => Regime::novo(true, Sn::Cbs),
        (3, Some(4)) => Regime::novo(true, Sn::Nao),
        (3, None) | (4, None) => Regime::novo(false, Sn::Nao),
        (crt, t) => {
            return Err(erro(
                format!(
                    "tpRegimeIBSCBS {} nao combina com CRT {crt}: 1 = Simples (CRT 1 ou 2) no regime regular do \
                     IBS/CBS; 2, 3 e 4 = regime normal (CRT 3) com a opcao pelo Simples pendente (NT 2026.005, \
                     secao 2.1: a tag nao deve ser informada nas situacoes diversas)",
                    t.map_or("ausente".into(), |v| v.to_string())
                ),
                "tpRegimeIBSCBS",
            ))
        }
    })
}

/// PL_010h: antes da vigencia o schema da SEFAZ nao conhece as tags novas (rejeicao 225). A data e' a do `dhEmi` no
/// fuso da UF.
pub(crate) fn vigencia_pl010h(n: &Nota, dia: NaiveDate) -> Res<()> {
    let usa = if n.emit.tp_regime_ibscbs.is_some() {
        Some("tpRegimeIBSCBS")
    } else if n.itens.iter().any(|i| i.c_ativ_sn.is_some()) {
        Some("cAtivSN")
    } else if n
        .itens
        .iter()
        .any(|i| i.valor_unitario_liquido.is_some() || i.valor_produto_liquido.is_some())
    {
        Some("vUnComLiq")
    } else if n
        .itens
        .iter()
        .any(|i| i.ibscbs.as_ref().is_some_and(|b| b.tem_trib_sn))
    {
        Some("gTribSN")
    } else {
        None
    };
    let Some(usa) = usa else { return Ok(()) };
    let inicio = vigencia("pl_010h", n.tp_amb);
    let amb = if n.tp_amb == 1 {
        "producao"
    } else {
        "homologacao"
    };
    if dia < inicio {
        return Err(erro_r(
            format!(
                "{usa} so' existe no schema da SEFAZ a partir de {} ({amb}; NT 2026.005 e NT 2026.008, pacote \
                 PL_010h): antes disso e' a rejeicao 225 (falha de schema)",
                inicio.format("%d/%m/%Y")
            ),
            usa,
            "225",
        ));
    }
    Ok(())
}

/// PL_010i (NT 2025.002 v1.60, UB106a): o `competApur` abre o `gTransfCred` e passa a ser obrigatorio; antes da
/// vigencia o schema nao o conhece. Os dois lados sao a rejeicao 225 (falha de schema). A data e' a do `dhEmi` no fuso
/// da UF.
pub(crate) fn vigencia_pl010i(n: &Nota, dia: NaiveDate) -> Res<()> {
    let inicio = vigencia("pl_010i", n.tp_amb);
    let amb = if n.tp_amb == 1 {
        "producao"
    } else {
        "homologacao"
    };
    for (i, it) in n.itens.iter().enumerate() {
        let Some(b) = it
            .ibscbs
            .as_ref()
            .filter(|b| b.grupo == Some("gTransfCred"))
        else {
            continue;
        };
        let tem = b
            .tags()
            .iter()
            .any(|(c, _)| c.ends_with("gTransfCred/competApur"));
        let k = format!("item {}: ", i + 1);
        if dia >= inicio && !tem {
            return Err(erro_r(
                format!(
                    "{k}a transferencia de credito (CST 800) exige o competApur (AAAA-MM, em transf_cred.compet_apur) a \
                     partir de {} ({amb}; NT 2025.002 v1.60, pacote PL_010i): sem ele e' a rejeicao 225 (falha de schema)",
                    inicio.format("%d/%m/%Y")
                ),
                "competApur",
                "225",
            ));
        }
        if dia < inicio && tem {
            return Err(erro_r(
                format!(
                    "{k}competApur no gTransfCred so' existe no schema da SEFAZ a partir de {} ({amb}; NT 2025.002 \
                     v1.60, pacote PL_010i): antes disso e' a rejeicao 225 (falha de schema)",
                    inicio.format("%d/%m/%Y")
                ),
                "competApur",
                "225",
            ));
        }
    }
    Ok(())
}

/// `indBemMovelUsado` 2 e 3 com o `gRedBC` (UB16a) e o `indTransicao408` (UB56a), NT 2025.002 v1.60 e v1.61. Os tres
/// so' existem no schema PL_010i (antes e' a rejeicao 225). A UB16a-10 (1308) e' da 1a onda; a UB16a-20 (1309), a
/// UB56a-10 (1315) e a UB56a-20 (1316) sao da 2a onda (producao 22/03/2027) e valem aqui desde o PL_010i: recusa a mais
/// antes da data, nunca XML que a SEFAZ recuse depois. A data e' a do `dhEmi` no fuso da UF.
pub(crate) fn red_bc_pl010i(n: &Nota, dia: NaiveDate) -> Res<()> {
    let inicio = vigencia("pl_010i", n.tp_amb);
    let amb = if n.tp_amb == 1 {
        "producao"
    } else {
        "homologacao"
    };
    for (i, it) in n.itens.iter().enumerate() {
        let i = i + 1;
        let bmu = it.ind_bem_movel_usado.as_deref().map(str::trim);
        let b23 = matches!(bmu, Some("2") | Some("3"));
        let ib = it.ibscbs.as_ref();
        let red = ib.is_some_and(|b| b.tem_red_bc);
        let t408 = ib.is_some_and(|b| b.ind_transicao_408);
        let tag_bmu = format!("indBemMovelUsado {}", bmu.unwrap_or_default());
        for (usa, tag) in [
            (b23, tag_bmu.as_str()),
            (red, "gRedBC"),
            (t408, "indTransicao408"),
        ] {
            if usa && dia < inicio {
                return Err(erro_r(
                    format!(
                        "item {i}: {tag} so' existe no schema PL_010i, a partir de {} ({amb}; NT 2025.002 v1.60) -- \
                         antes e' a rejeicao 225 (falha de schema)",
                        inicio.format("%d/%m/%Y")
                    ),
                    tag.split(' ').next().unwrap_or(tag),
                    "225",
                ));
            }
        }
        if red && n.modelo != 55 {
            return Err(erro(
                format!(
                    "item {i}: gRedBC (reducao da base, arts. 406 e 407) so' na NF-e: na NFC-e o indBemMovelUsado que o \
                     sustenta e' vedado (NT 2025.002 v1.60 I17c-10, rejeicao 1306)"
                ),
                "gRedBC",
            ));
        }
        if red && !b23 {
            return Err(erro_r(
                format!(
                    "item {i}: gRedBC sem indBemMovelUsado 2 (venda de bem de capital) ou 3 (revenda) -- NT 2025.002 \
                     v1.60 UB16a-10, rejeicao 1308"
                ),
                "gRedBC",
                "1308",
            ));
        }
        if b23 && ib.is_some_and(|b| b.grupo == Some("gIBSCBS")) && !red {
            return Err(erro_r(
                format!(
                    "item {i}: indBemMovelUsado {} com o gIBSCBS exige o gRedBC (ibscbs.red_bc; o valor da lei: \
                     reforma::calculo::red_bc_art406) -- NT 2025.002 v1.60 UB16a-20, rejeicao 1309",
                    bmu.unwrap_or_default()
                ),
                "gRedBC",
                "1309",
            ));
        }
        if t408 && n.modelo != 55 {
            return Err(erro_r(
                format!("item {i}: indTransicao408 na NFC-e -- NT 2025.002 v1.60 UB56a-10, rejeicao 1315"),
                "indTransicao408",
                "1315",
            ));
        }
        if t408 && !matches!(n.fin_nfe, 1 | 2) {
            return Err(erro_r(
                format!(
                    "item {i}: indTransicao408 com finNFe {} (so' 1, normal, ou 2, complementar) -- NT 2025.002 v1.60 \
                     UB56a-20, rejeicao 1316",
                    n.fin_nfe
                ),
                "indTransicao408",
                "1316",
            ));
        }
    }
    Ok(())
}

/// XSD PL_010i `leiauteNFe_v4.00.xsd`: `DFeReferenciado` com `maxOccurs` 99 (no PL_010h, 1).
pub(crate) const DFE_REF_MAX: usize = 99;
/// VC04 `indRefPerda` (NT 2025.002 v1.60): 1 IBS/CBS, 2 ICMS, 3 os dois.
pub(crate) const IND_REF_PERDA: [&str; 3] = ["1", "2", "3"];

/// As ocorrencias do `DFeReferenciado` do item, de `dfe_ref` (uma) ou de `dfe_refs` (0 a 99). Os dois no mesmo item
/// sao recusados: qual valeria seria adivinhar.
pub(crate) fn refs_do_item(it: &Item, k: &str) -> Res<Vec<DfeRef>> {
    if it.dfe_ref.is_some() && !it.dfe_refs.is_empty() {
        return Err(erro(
            format!("{k}dfe_ref e dfe_refs no mesmo item: use so' dfe_refs"),
            "DFeReferenciado",
        ));
    }
    if let Some((ch, ni)) = &it.dfe_ref {
        return Ok(vec![DfeRef {
            chave: ch.clone(),
            n_item: *ni,
            ind_ref_perda: None,
        }]);
    }
    Ok(it
        .dfe_refs
        .iter()
        .map(|r| DfeRef {
            chave: r.chave.clone(),
            n_item: r.n_item,
            ind_ref_perda: r.ind_ref_perda.as_deref().map(|s| s.trim().to_string()),
        })
        .collect())
}

/// Mais de um `DFeReferenciado` no item e o `indRefPerda` (VC04) so' existem no schema PL_010i (1a onda da NT 2025.002
/// v1.60): antes e' a rejeicao 225 (no PL_010h o grupo vai de 0 a 1, sem o `indRefPerda`). A data e' a do `dhEmi` no
/// fuso da UF.
pub(crate) fn dfe_ref_pl010i(n: &Nota, dia: NaiveDate) -> Res<()> {
    let inicio = vigencia("pl_010i", n.tp_amb);
    let amb = if n.tp_amb == 1 {
        "producao"
    } else {
        "homologacao"
    };
    if dia >= inicio {
        return Ok(());
    }
    for (i, it) in n.itens.iter().enumerate() {
        let i = i + 1;
        let refs = refs_do_item(it, &format!("item {i}: "))?;
        let com_ind = refs.iter().any(|r| r.ind_ref_perda.is_some());
        for (usa, tag, nome) in [
            (
                refs.len() > 1,
                "DFeReferenciado",
                "mais de um DFeReferenciado",
            ),
            (com_ind, "indRefPerda", "indRefPerda"),
        ] {
            if usa {
                return Err(erro_r(
                    format!(
                        "item {i}: {nome} so' existe no schema PL_010i, a partir de {} ({amb}; NT 2025.002 v1.60) -- \
                         antes e' a rejeicao 225 (falha de schema)",
                        inicio.format("%d/%m/%Y")
                    ),
                    tag,
                    "225",
                ));
            }
        }
    }
    Ok(())
}

/// XSD PL_010i `leiauteNFe_v4.00.xsd`: `gRefNFe` do `det/gPagAntecipado` com `maxOccurs` 99.
pub(crate) const PAG_ANTECIPADO_MAX: usize = 99;

/// `gPagAntecipado` da NT 2025.002 v1.60: o grupo sai do cabecalho (BC01) e vai para o item (VD01), com as chaves em
/// `gRefNFe/refNFe`. O do item so' existe no schema PL_010i (antes e' a rejeicao 225). As regras do grupo do item
/// (VD01-10, VD01-20, VD03-05 a VD03-30) sao da 2a onda (producao 22/03/2027) e valem aqui desde o PL_010i: recusa a
/// mais antes da data, nunca XML que a SEFAZ recuse depois. A BC01-10 (1290, o grupo do cabecalho) e' da 3a onda e vale
/// pela data. A NFC-e nao abate antecipacao em nenhum dos dois (11BC01-10 ate a 3a onda, VD01-10 depois: 1146). `chave`
/// e' a da nota sendo montada (VD03-30); a data, a do `dhEmi` no fuso da UF.
pub(crate) fn pag_antecipado(n: &Nota, chave: &str, dia: NaiveDate) -> Res<()> {
    let com_item = n.itens.iter().position(|it| !it.pag_antecipado.is_empty());
    let amb = if n.tp_amb == 1 {
        "producao"
    } else {
        "homologacao"
    };
    if n.modelo == 65 && (com_item.is_some() || !n.pag_antecipado.is_empty()) {
        return Err(erro_r(
            "gPagAntecipado: a NFC-e nao referencia nota de antecipacao de pagamento (NT 2025.002 11BC01-10 e VD01-10, \
             rejeicao 1146)",
            "gPagAntecipado",
            "1146",
        ));
    }
    if !n.pag_antecipado.is_empty() {
        if com_item.is_some() {
            return Err(erro_r(
                "gPagAntecipado no cabecalho e no item ao mesmo tempo: informe so' nos itens (NT 2025.002 v1.60 \
                 VD01-20, rejeicao 1338)",
                "gPagAntecipado",
                "1338",
            ));
        }
        let onda3 = vigencia("nt2025_002.v1_60_onda3", n.tp_amb);
        if dia >= onda3 {
            return Err(erro_r(
                format!(
                    "gPagAntecipado no cabecalho nao e' mais aceito a partir de {} ({amb}; NT 2025.002 v1.60 BC01-10, \
                     rejeicao 1290): informe as chaves em cada item (pag_antecipado do item)",
                    onda3.format("%d/%m/%Y")
                ),
                "gPagAntecipado",
                "1290",
            ));
        }
    }
    let Some(primeiro) = com_item else {
        return Ok(());
    };
    let inicio = vigencia("pl_010i", n.tp_amb);
    if dia < inicio {
        return Err(erro_r(
            format!(
                "item {}: gPagAntecipado no item so' existe no schema PL_010i, a partir de {} ({amb}; NT 2025.002 \
                 v1.60) -- antes e' a rejeicao 225 (falha de schema); ate' la, use o do cabecalho",
                primeiro + 1,
                inicio.format("%d/%m/%Y")
            ),
            "gPagAntecipado",
            "225",
        ));
    }
    for (i, it) in n.itens.iter().enumerate() {
        let k = format!("item {}: ", i + 1);
        if it.pag_antecipado.len() > PAG_ANTECIPADO_MAX {
            return Err(erro(
                format!(
                    "{k}{} chaves em gPagAntecipado (XSD: no maximo {PAG_ANTECIPADO_MAX})",
                    it.pag_antecipado.len()
                ),
                "gPagAntecipado",
            ));
        }
        let mut vistas: Vec<String> = Vec::new();
        for c in &it.pag_antecipado {
            if let Some(e) = super::erro_chave(c) {
                return Err(erro_r(
                    format!("{k}gPagAntecipado/refNFe invalida: {e} (VD03-10, rejeicao 1340)"),
                    "gPagAntecipado",
                    "1340",
                ));
            }
            let c = chave_dfe::limpar(c);
            if c.get(20..22) != Some("55") {
                return Err(erro_r(
                    format!(
                        "{k}gPagAntecipado/refNFe de modelo {}: so' NF-e modelo 55 (VD03-20, rejeicao 1341)",
                        c.get(20..22).unwrap_or("?")
                    ),
                    "gPagAntecipado",
                    "1341",
                ));
            }
            if c == chave {
                return Err(erro_r(
                    format!("{k}gPagAntecipado/refNFe igual a chave desta nota (VD03-30, rejeicao 1342)"),
                    "gPagAntecipado",
                    "1342",
                ));
            }
            if vistas.contains(&c) {
                return Err(erro_r(
                    format!("{k}gPagAntecipado/refNFe {c} informada mais de uma vez (VD03-05, rejeicao 1339)"),
                    "gPagAntecipado",
                    "1339",
                ));
            }
            vistas.push(c);
        }
    }
    Ok(())
}

/// `gEstornoCred/dPerda` (UB118a) so' existe no schema PL_010i (1a onda da NT 2025.002 v1.60, `DFeTiposBasicos_v1.00.xsd`
/// :1435): antes e' a rejeicao 225. A data e' a do `dhEmi` no fuso da UF. E' a data da perda da nota de debito 07, que a
/// NFC-e nao emite: nela o pedido e' recusado (o XSD aceitaria; a SEFAZ recusaria pela UB118a-20, 1319).
pub(crate) fn d_perda_pl010i(n: &Nota, dia: NaiveDate) -> Res<()> {
    if n.modelo != 55 {
        if let Some(i) = n
            .itens
            .iter()
            .position(|it| it.ibscbs.as_ref().is_some_and(|b| b.d_perda.is_some()))
        {
            return Err(erro_r(
                format!(
                    "item {}: dPerda (data da perda) so' na NF-e de debito 07 (perda em estoque) -- NT 2025.002 v1.60 \
                     UB118a-20, rejeicao 1319",
                    i + 1
                ),
                "dPerda",
                "1319",
            ));
        }
    }
    let inicio = vigencia("pl_010i", n.tp_amb);
    if dia >= inicio {
        return Ok(());
    }
    let amb = if n.tp_amb == 1 {
        "producao"
    } else {
        "homologacao"
    };
    for (i, it) in n.itens.iter().enumerate() {
        if it.ibscbs.as_ref().is_some_and(|b| b.d_perda.is_some()) {
            return Err(erro_r(
                format!(
                    "item {}: gEstornoCred/dPerda so' existe no schema PL_010i, a partir de {} ({amb}; NT 2025.002 \
                     v1.60) -- antes e' a rejeicao 225 (falha de schema)",
                    i + 1,
                    inicio.format("%d/%m/%Y")
                ),
                "dPerda",
                "225",
            ));
        }
    }
    Ok(())
}

/// O credito presumido do item contra o schema: a NFC-e nao tem o `gCredPresOper` (UB120-10, 1049) nem o
/// `gCredPresIBSZFM` (UB131-10, 1138), e o `xDecPag` (UB122a) so' existe no PL_010i (`DFeTiposBasicos_v1.00.xsd:1479`):
/// antes e' a rejeicao 225. A data e' a do `dhEmi` no fuso da UF.
pub(crate) fn cred_pres_esquema(n: &Nota, dia: NaiveDate) -> Res<()> {
    let inicio = vigencia("pl_010i", n.tp_amb);
    for (i, it) in n.itens.iter().enumerate() {
        let (Some(ib), k) = (it.ibscbs.as_ref(), i + 1) else {
            continue;
        };
        if n.modelo == 65 {
            for (tag, regra, rejeicao) in [
                ("gCredPresOper", "UB120-10", "1049"),
                ("gCredPresIBSZFM", "UB131-10", "1138"),
            ] {
                if ib
                    .tags()
                    .iter()
                    .any(|(c, _)| c.contains(&format!("/{tag}/")))
                {
                    return Err(erro_r(
                        format!(
                            "item {k}: a NFC-e nao leva o credito presumido ({tag}) -- NT 2025.002 {regra}, rejeicao \
                             {rejeicao}"
                        ),
                        tag,
                        rejeicao,
                    ));
                }
            }
        }
        if ib.tem_dec_pag && dia < inicio {
            return Err(erro_r(
                format!(
                    "item {k}: gCredPresOper/xDecPag so' existe no schema PL_010i, a partir de {} ({}; NT 2025.002 \
                     v1.60) -- antes e' a rejeicao 225 (falha de schema)",
                    inicio.format("%d/%m/%Y"),
                    if n.tp_amb == 1 {
                        "producao"
                    } else {
                        "homologacao"
                    }
                ),
                "xDecPag",
                "225",
            ));
        }
    }
    Ok(())
}

/// O item conferido contra o regime que decide os grupos dele (NT 2026.005; veja [`regime_do_item`]): `cAtivSN`, MEI sem
/// IBSCBS, o `gIBSCBS` onde a tabela manda nao informar, o `gCBS` zerado e o `gTribSN` que o regime leva.
pub(crate) fn conferir_sn_item(n: &Nota, it: &Item, k: &str, regime: Regime) -> Res<()> {
    let r = conferir_grupos_sn(n, it, k, regime);
    match r {
        Err(mut e)
            if it.fornecimento.is_none() && e.campo != "cAtivSN" && espelha_o_fornecimento(n)? =>
        {
            e.mensagem.push_str(
                ". Na devolucao e no retorno por recusa vale o regime de quem emitiu a nota de fornecimento: informe-o em \
                 itens[].fornecimento (crt, tp_regime_ibscbs e emissao) -- NT 2026.005 secao 2.4",
            );
            Err(e)
        }
        r => r,
    }
}

fn conferir_grupos_sn(n: &Nota, it: &Item, k: &str, regime: Regime) -> Res<()> {
    if let Some(c) = &it.c_ativ_sn {
        if !regime.ativ_sn {
            return Err(erro(
                format!(
                    "{k}cAtivSN so' para emitente do Simples (CRT 1 ou 2) ou com a opcao pendente (CRT 3 com \
                     tpRegimeIBSCBS 2, 3 ou 4) -- NT 2026.005 I17d"
                ),
                "cAtivSN",
            ));
        }
        if !matches!(c.trim(), "01" | "02" | "03" | "04" | "90") {
            return Err(erro(
                format!("{k}cAtivSN invalido: \"{c}\" (01, 02, 03, 04 ou 90)"),
                "cAtivSN",
            ));
        }
    }
    let Some(ib) = &it.ibscbs else { return Ok(()) };
    let (crt, tp) = match &it.fornecimento {
        Some(f) => (f.crt, f.tp_regime_ibscbs),
        None => (n.emit.crt, n.emit.tp_regime_ibscbs),
    };
    if crt == 4 && regime.tabela {
        return Err(erro(
            format!("{k}MEI (CRT 4) nao informa o grupo IBSCBS -- NT 2026.005 secao 2.3"),
            "IBSCBS",
        ));
    }
    if ib.tem_trib_sn {
        match regime.trib_sn {
            Sn::Nao => {
                return Err(erro(
                    format!(
                        "{k}gTribSN nao vai com CRT {} e tpRegimeIBSCBS {} (NT 2026.005 secao 2.3: so' no Simples sem regime regular do IBS/CBS ou no regime normal com tpRegimeIBSCBS 2 ou 3)",
                        crt,
                        tp.map_or("ausente".into(), |v| v.to_string())
                    ),
                    "gTribSN",
                ))
            }
            Sn::Cbs if ib.tem_ibs_sn => {
                return Err(erro(
                    format!(
                        "{k}neste regime (CRT 2 sem regime regular, ou tpRegimeIBSCBS 3) o gTribSN leva so' o gCBSSN: tire o gIBSSN -- NT 2026.005 secao 2.3"
                    ),
                    "gTribSN/gIBSSN",
                ))
            }
            Sn::IbsCbs if !ib.tem_ibs_sn => {
                return Err(erro(
                    format!("{k}neste regime o gTribSN leva gIBSSN e gCBSSN -- NT 2026.005 secao 2.3"),
                    "gTribSN/gIBSSN",
                ))
            }
            _ => {}
        }
    }
    let com_valores = ib.grupo == Some("gIBSCBS");
    if com_valores && !regime.g_ibscbs {
        return Err(erro(
            format!(
                "{k}o Simples sem regime regular do IBS/CBS (CRT 1 sem tpRegimeIBSCBS) nao informa o gIBSCBS: o item leva so' o gTribSN -- NT 2026.005 secao 2.3, tabela \"Como Preencher\""
            ),
            "gIBSCBS",
        ));
    }
    if com_valores && regime.cbs_zerada && ib.cbs.p != 0 {
        return Err(erro(
            format!(
                "{k}CRT 2 sem regime regular do IBS/CBS: o gCBS vai com a aliquota zerada (pCBS 0) e a CBS do Simples vai no gCBSSN -- NT 2026.005 secao 2.3"
            ),
            "gIBSCBS/gCBS",
        ));
    }
    if !ib.tem_trib_sn && !regime.g_ibscbs && ib.grupo != Some("gIBSCBSMono") {
        return Err(erro(
            format!(
                "{k}o Simples sem regime regular do IBS/CBS informa o gTribSN (gIBSSN e gCBSSN) no item -- NT 2026.005 secao 2.3"
            ),
            "gTribSN",
        ));
    }
    Ok(())
}

pub(crate) fn dest(x: &mut X, n: &Nota) -> Res<()> {
    let ra = n.remover_acento;
    let Some(d) = &n.dest else {
        // a NFC-e e' emitida sem destinatario (o XSD o deixa opcional); a NF-e exige
        if n.modelo == 65 {
            return Ok(());
        }
        return Err(erro("NF-e (55) exige destinatario", "dest"));
    };
    x.abre("dest");
    if let Some(ie) = &d.id_estrangeiro {
        let v = if ie.is_empty() {
            String::new()
        } else {
            txt(ie, "idEstrangeiro", 20, 0, true)?
        };
        x.t("idEstrangeiro", &v);
    } else if let Some(doc) = d.documento.as_ref().filter(|s| !s.is_empty()) {
        let (tipo, doc) = documento_valido(doc, "dest/CNPJ", "do destinatario", ("237", "208"))?;
        x.t(tipo, &doc);
    } else {
        return Err(erro(
            "destinatario sem CPF/CNPJ/idEstrangeiro (o XSD exige um deles)",
            "dest/CNPJ",
        ));
    }
    let nome = if n.tp_amb == 2 {
        super::HOM_NOME_DEST.to_string()
    } else {
        d.nome.clone().unwrap_or_default()
    };
    // na NFC-e o nome e o endereco do consumidor sao opcionais (XSD)
    if n.modelo != 65 || !nome.trim().is_empty() {
        x.t("xNome", &txt(&nome, "dest/xNome", 60, 2, ra)?);
    }
    match &d.endereco {
        Some(e) => endereco(x, "enderDest", e, ra, false)?,
        None if n.modelo == 65 => {}
        None => return Err(erro("NF-e (55): enderDest obrigatorio", "enderDest")),
    }
    if ![1, 2, 9].contains(&d.ind_ie_dest) {
        return Err(erro(
            format!("indIEDest invalido: {}", d.ind_ie_dest),
            "indIEDest",
        ));
    }
    x.t("indIEDest", &d.ind_ie_dest.to_string());
    if let Some(ie) = d.ie.as_ref().filter(|s| !s.is_empty()) {
        let v = digitos(ie, "dest/IE", &tam_ie())?;
        if let Some(e) = &d.endereco {
            ie_da_uf(&v, &e.uf, "dest/IE", "210")?;
        }
        x.t("IE", &v);
    }
    if let Some(s) = d.isuf.as_ref().filter(|s| !s.is_empty()) {
        x.t("ISUF", &digitos(s, "dest/ISUF", &[8, 9])?);
    }
    if let Some(s) = d.im.as_ref().filter(|s| !s.is_empty()) {
        x.t("IM", &txt(s, "dest/IM", 15, 1, true)?);
    }
    x.o("email", &txt_ou_none(&d.email, "dest/email", 60, 1, false)?);
    x.fecha("dest");
    Ok(())
}
