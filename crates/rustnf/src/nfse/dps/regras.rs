// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Regras do Anexo I e do Anexo VI conferidas sem rede, antes do envio.

use super::*;

/// Itens da LC 116/2003 em que o tpOper e' obrigatorio (E0903); fora deles, so' com tpEnteGov (E0904). Fonte:
/// AnexoVI NT009 v1.04.01, aba "RN DPS_NFS-e", linhas 705/706. So' pelo cTribNac (4 primeiros digitos = o item); a
/// "correspondente na NBS" do texto nao tem tabela publicada para conferir.
pub const ITENS_COM_TP_OPER: [&str; 4] = ["2505", "1509", "1712", "1005"];
/// Os itens do E0904 no leiaute nt009 (Anexo I PRODREST v1.02 de 08/12/2026, linha 613: sairam 25.05 e 15.09).
pub const ITENS_COM_TP_OPER_NT009: [&str; 2] = ["1712", "1005"];
/// Subitens de OBRA: o imovel vai no grupo serv/obra, nunca no IBSCBS/imovel (E0931). Fonte: AnexoVI NT009 v1.04.01,
/// aba "RN DPS_NFS-e", linhas 721-723 (v1.04.00 :684-686); a planilha escreve "07.05,01" = 07.05.01.
pub const SUBITENS_OBRA: [&str; 11] = [
    "070201", "070202", "070401", "070501", "070502", "070601", "070602", "070701", "070801",
    "071701", "071901",
];
/// cIndOp de operacao com imovel: sem eles o IBSCBS/imovel e' proibido (E0928); com eles e fora da obra, obrigatorio
/// (E0932). Mesma fonte do `SUBITENS_OBRA`.
pub const CINDOP_IMOVEL: [&str; 5] = ["020101", "020201", "020202", "020301", "020401"];

/// E0964/E0965: gTribRegular so' (e sempre) com cClassTrib de `ind_gTribRegular` (AnexoVI NT009 v1.04.01, "RN
/// DPS_NFS-e" linhas 795/796). A 796 diz "NAO deve ser informado quando ... for igual a true" -- erro de digitacao
/// da planilha: a mensagem do mesmo codigo e' "Grupo de tributacao regular DEVE ser informado".
pub(super) fn regras_trib_regular(g: &IbsCbs, campo: &str) -> R<()> {
    let cct = so_digitos(&g.cclass_trib);
    let tem = !g.cst_regular.is_empty() || !g.cclass_trib_regular.is_empty();
    let exige = crate::reforma::tabela::classificacao(&cct)
        .map_err(|e| ErroNfse::novo(campo, e.to_string()))?
        .ind_g_trib_regular;
    regra(
        tem && !exige,
        "E0964",
        campo,
        &format!("cClassTrib {cct} nao leva tributacao regular (gTribRegular)"),
    )?;
    regra(
        exige && !tem,
        "E0965",
        campo,
        &format!("cClassTrib {cct} exige a tributacao regular (cst_regular + cclass_trib_regular)"),
    )
}

/// cTribNac de 6 digitos para as regras; formato ruim fica para o `servico` recusar no campo dele.
pub(super) fn ctribnac_ou_digitos(ctribnac: &str) -> String {
    ctribnac::normalizar(ctribnac, false).unwrap_or_else(|_| so_digitos(ctribnac))
}

/// E0850, E0901, E0903-E0906, E0910, E0928, E0931, E0932 (AnexoVI NT009 v1.04.01, aba "RN DPS_NFS-e", linha ao lado
/// de cada uma).
pub(super) fn regras_ibscbs(g: &IbsCbs, ctribnac: &str, competencia: &str, nt009: bool) -> R<()> {
    use crate::reforma::indop;
    let c = "infDPS/IBSCBS";
    let comp = data(competencia, "infDPS/dCompet")?;
    regra(
        comp.as_str() < "2026-01-01",
        "E0850",
        c,
        "IBS/CBS so' a partir da competencia 01/01/2026",
    )?; // linha 693
    let cind = so_digitos(&g.cind_op);
    regra(
        cind.len() == 6 && !indop::permitido(&cind, "nfse").unwrap_or(false),
        "E0901",
        &format!("{c}/cIndOp"),
        &format!(
            "cIndOp {cind} nao vale para prestacao de servico (Anexo VII {}, coluna indNFSe)",
            indop::versao()
        ),
    )?;
    let d = so_digitos(ctribnac);
    // Anexo I PRODREST v1.02 de 08/12/2026, linhas 612-613: no nt009 o tpOper so' e' obrigatorio na compra
    // governamental (E0903) e sai 25.05/15.09 da lista do E0904; o leiaute de producao segue com os 4 itens.
    let itens: &[&str] = if nt009 {
        &ITENS_COM_TP_OPER_NT009
    } else {
        &ITENS_COM_TP_OPER
    };
    let lista = itens
        .iter()
        .map(|i| format!("{}.{}", &i[..2], &i[2..]))
        .collect::<Vec<_>>()
        .join("/");
    let no_item = d.len() >= 4 && itens.contains(&&d[..4]);
    let tp = g.tp_oper;
    let campo_tp = format!("{c}/tpOper");
    let exige = g.tp_ente_gov.is_some() || (no_item && !nt009);
    regra(
        tp.is_none() && exige,
        "E0903",
        &campo_tp,
        &if nt009 {
            "informe o tipo de operacao (tpOper) na compra governamental".to_string()
        } else {
            format!("informe o tipo de operacao (tpOper): compra governamental ou servico {lista}")
        },
    )?;
    regra(
        tp.is_some() && g.tp_ente_gov.is_none() && !no_item,
        "E0904",
        &campo_tp,
        &format!("tpOper so' em compra governamental ou nos servicos {lista}"),
    )?;
    let campo_ref = format!("{c}/gRefNFSe");
    let com_ref = matches!(tp, Some(2 | 3));
    regra(
        com_ref && g.refs_nfse.is_empty(),
        "E0905",
        &campo_ref,
        "com tpOper 2 ou 3, informe as notas referenciadas (gRefNFSe)",
    )?;
    regra(
        !g.refs_nfse.is_empty() && !com_ref,
        "E0906",
        &campo_ref,
        "notas referenciadas (gRefNFSe) so' com tpOper 2 ou 3",
    )?;
    if nt009 {
        // Anexo I PRODREST 24/11/2026, linhas 299 e 300: dest no infDPS; E0908 com indDest 0, E0910 sem dest com indDest 1
        regra(
            g.destinatario.is_some() && g.ind_dest == 0,
            "E0908",
            "infDPS/dest",
            "com indDest 0 (o destinatario e' o proprio tomador) nao informe o destinatario (dest)",
        )?;
        regra(
            g.destinatario.is_none() && g.ind_dest == 1,
            "E0910",
            "infDPS/dest",
            "com indDest 1 (destinatario diferente do tomador) informe o destinatario (dest)",
        )?;
    } else {
        // v1.04.01 :372 = obrigatorio com indDest 1; v1.04.00 :659 = so' com indDest 1. Mesmo codigo, os dois lados.
        regra(g.destinatario.is_some() != (g.ind_dest == 1), "E0910", &format!("{c}/dest"),
              "o destinatario (dest) vai quando, e so' quando, indDest = 1 (destinatario diferente do tomador)")?;
    }
    let tem_imovel = g.imovel.is_some() || !g.imovel_cib.is_empty() || g.imovel_endereco.is_some();
    let ct = ctribnac_ou_digitos(ctribnac);
    let ci = format!("{c}/imovel");
    if SUBITENS_OBRA.contains(&ct.as_str()) {
        regra(tem_imovel, "E0931", &ci, &format!(  // linha 721
            "no subitem de obra {}.{}.{} o imovel vai no grupo da obra (serv/obra), nao no IBSCBS/imovel",
            &ct[..2], &ct[2..4], &ct[4..]))?;
    } else if CINDOP_IMOVEL.contains(&cind.as_str()) {
        regra(
            !tem_imovel,
            "E0932",
            &ci,
            &format!("cIndOp {cind} e' operacao com imovel: informe o imovel"),
        )?; // 722
    } else {
        regra(
            tem_imovel,
            "E0928",
            &ci,
            &format!(
                // linha 723
                "imovel so' com cIndOp de operacao com imovel ({}); cIndOp {cind} nao e'",
                CINDOP_IMOVEL.join(", ")
            ),
        )?;
    }
    // Anexo I v1.02, linha 624, depois das 621-623: no condominio o cIndOp e' o 020201 (Anexo VIII v1.02.00, tabela
    // geral, linha 1612), operacao com imovel, entao a E0932 ja' cobra o imovel; a E0927 so' aparece com outro cIndOp
    regra(
        nt009 && ct.get(..4) == Some("9905") && !tem_imovel,
        "E0927",
        &ci,
        "na atividade de condominio (cTribNac 99.05) informe o imovel",
    )?;
    Ok(())
}

/// O leiaute pedido e os campos que so' existem no OUTRO leiaute.
pub(super) fn conferir_leiaute(dps: &Dps) -> R<&'static str> {
    let lei = if dps.leiaute.trim() == LEIAUTE_NT009 {
        LEIAUTE_NT009
    } else {
        LEIAUTE_PRODUCAO
    };
    en(dps.leiaute.as_str(), &LEIAUTES, "leiaute")?;
    let (dd, g) = (dps.valores.deducao.as_ref(), dps.ibscbs.as_ref());
    if lei == LEIAUTE_PRODUCAO {
        if dd.is_some_and(|d| !d.ajustes.is_empty()) {
            return Err(ErroNfse::novo("infDPS/valores/vDedRed/documentos",
                                      "ajustes (docAjusteBC) sao do leiaute nt009; no de producao use documentos (docDedRed)"));
        }
        if g.is_some_and(|g| g.imovel.is_some()) {
            return Err(ErroNfse::novo("infDPS/IBSCBS/imovel",
                                      "imovel=Imovel(...) e' do leiaute nt009; no de producao use imovel_cib/imovel_endereco"));
        }
        if g.is_some_and(|g| !g.bens_moveis.is_empty()) {
            return Err(ErroNfse::novo(
                "infDPS/IBSCBS/bensMoveis",
                "bensMoveis so' existe no leiaute nt009",
            ));
        }
        if g.is_some_and(|g| g.condominio.is_some()) {
            return Err(ErroNfse::novo(
                "infDPS/IBSCBS/condominios",
                "o grupo condominios so' existe no leiaute nt009",
            ));
        }
        if dd.is_some_and(|d| d.comercio_exterior.is_some()) {
            return Err(ErroNfse::novo(
                "infDPS/valores/vDedRed",
                "o ajuste do comercio exterior (vAjusteBCIBSCBSComExt) so' existe no leiaute nt009",
            ));
        }
    } else {
        if dd.is_some_and(|d| !d.documentos.is_empty()) {
            return Err(ErroNfse::novo(
                "infDPS/valores/vAjusteBC/documentos",
                "no leiaute nt009 os documentos vao em ajustes (DocAjusteBC, com tpAjusteBC)",
            ));
        }
        if g.is_some_and(|g| !g.reembolsos.is_empty()) {
            return Err(ErroNfse::novo("infDPS/IBSCBS/valores/gReeRepRes",
                                      "no leiaute nt009 o reembolso/repasse vai em valores.deducao.ajustes com tpAjusteBC 101-105/199"));
        }
        if g.is_some_and(|g| !g.imovel_cib.is_empty() || g.imovel_endereco.is_some()) {
            return Err(ErroNfse::novo(
                "infDPS/IBSCBS/imovel",
                "no leiaute nt009 o imovel vai em imovel=Imovel(cmun, locacao, unidades)",
            ));
        }
    }
    Ok(lei)
}

/// Os campos do comExt que so' existem num dos leiautes (o Release 2 da NT 009 trocou vServMoeda, nDI e nRE).
pub(super) fn conferir_comext_do_leiaute(e: &ComercioExterior, ce: &str, nt009: bool) -> R<()> {
    let tem = |s: &str| !s.trim().is_empty();
    if nt009 {
        let trocas = [
            (
                tem(e.valor_moeda.as_str()),
                "vServMoeda",
                "valor_fatura (vFatura)",
            ),
            (tem(&e.num_di), "nDI", "num_duimp (nDUIMP, 15 posicoes)"),
            (tem(&e.num_re), "nRE", "num_due (nDUE, 14 posicoes)"),
        ];
        if let Some((_, campo, novo)) = trocas.iter().find(|t| t.0) {
            return Err(ErroNfse::novo(
                format!("{ce}/{campo}"),
                format!("{campo} nao existe no leiaute nt009 (Release 2 da NT 009): use {novo}"),
            ));
        }
    } else {
        let so_nt009 = [
            (tem(&e.num_fatura), "nFatura"),
            (e.valor_fatura.is_some(), "vFatura"),
            (tem(&e.num_duimp), "nDUIMP"),
            (tem(&e.num_due), "nDUE"),
            (tem(&e.contrato_cambio), "nContCambio"),
        ];
        if let Some((_, campo)) = so_nt009.iter().find(|t| t.0) {
            return Err(ErroNfse::novo(
                format!("{ce}/{campo}"),
                format!("{campo} so' existe no leiaute nt009"),
            ));
        }
    }
    Ok(())
}

/// Servico com o exterior pede o grupo `comExt` (Anexo I PRODREST 20/10 e 10/12/2026, regras do `serv`): na DPS do prestador, o
/// tomador ou o intermediario com endereco fora, a prestacao fora (`cPaisPrestacao`) ou o ISSQN de exportacao (`tribISSQN` 3); na do
/// tomador ou do intermediario, o prestador com endereco fora ou a prestacao fora.
pub(super) fn exigir_comext(dps: &Dps) -> R<()> {
    if dps.servico.comercio_exterior.is_some() {
        return Ok(());
    }
    let fora = |pais: &str| !pais.is_empty() && pais.to_uppercase() != "BR";
    let mora_fora = |p: Option<&Pessoa>| {
        p.and_then(|p| p.endereco.as_ref())
            .is_some_and(|e| fora(&e.pais))
    };
    let prestado_fora = fora(&dps.servico.pais_prestacao);
    let campo = "infDPS/serv/comExt";
    if dps.emitente == 1 {
        return regra(
            mora_fora(dps.tomador.as_ref())
                || mora_fora(dps.intermediario.as_ref())
                || prestado_fora
                || dps.valores.municipal.tributacao == 3,
            "E0330",
            campo,
            "exportacao de servico (cliente ou prestacao fora do pais, ou ISSQN de exportacao): informe servico.comercio_exterior",
        );
    }
    regra(
        mora_fora(Some(&dps.prestador.pessoa)) || prestado_fora,
        "E0331",
        campo,
        "importacao de servico (prestador ou prestacao fora do pais): informe servico.comercio_exterior",
    )
}

/// O valor 0 (desconhecido) do `comExt` e' so' do municipio que compartilha nota com o ADN: a Sefin o recusa (Anexo I PRODREST 20/10 e
/// 10/12/2026).
pub(super) fn regras_sem_zero_no_comext(e: &ComercioExterior, ce: &str) -> R<()> {
    let zero = |v: &str| v.trim().bytes().all(|b| b == b'0');
    regra(
        e.modo == 0,
        "E0333",
        &format!("{ce}/mdPrestacao"),
        "informe o modo de prestacao (1 = transfronteirico, 2 = consumo no Brasil, 3 = movimento temporario de \
         pessoas, 4 = consumo no exterior): o 0 nao vale",
    )?;
    regra(
        zero(e.mec_prestador.as_str()),
        "E0341",
        &format!("{ce}/mecAFComexP"),
        "informe o mecanismo de apoio ao comercio exterior do prestador (01 = nenhum): o 00 nao vale",
    )?;
    regra(
        zero(e.mec_tomador.as_str()),
        "E0343",
        &format!("{ce}/mecAFComexT"),
        "informe o mecanismo de apoio ao comercio exterior do tomador (01 = nenhum): o 00 nao vale",
    )?;
    regra(
        e.mov_temp_bens == 0,
        "E0345",
        &format!("{ce}/movTempBens"),
        "informe se ha movimentacao temporaria de bens (1 = nao, 2 = importacao, 3 = exportacao): o 0 nao vale",
    )
}

/// movTempBens x a declaracao de importacao e a de exportacao (Anexo I PRODREST, regras do `comExt`): `nDI` e `nRE` no leiaute de
/// producao (20/10/2026), `nDUIMP` e `nDUE` no nt009 (24/11/2026).
pub(super) fn regras_mov_temp_bens(
    mov: u8,
    importacao: &str,
    exportacao: &str,
    nt009: bool,
    ce: &str,
) -> R<()> {
    let (imp, exp) = if nt009 {
        ("nDUIMP", "nDUE")
    } else {
        ("nDI", "nRE")
    };
    regra(
        mov == 2 && importacao.is_empty(),
        "E0352",
        &format!("{ce}/{imp}"),
        &format!("com movTempBens 2 (vinculada a importacao) informe o {imp}"),
    )?;
    regra(
        mov == 1 && (!importacao.is_empty() || !exportacao.is_empty()),
        "E0354",
        &format!("{ce}/{imp}"),
        &format!("com movTempBens 1 (nao vinculada) nao informe {imp} nem {exp}"),
    )?;
    regra(
        mov == 3 && exportacao.is_empty(),
        "E0356",
        &format!("{ce}/{exp}"),
        &format!("com movTempBens 3 (vinculada a exportacao) informe o {exp}"),
    )
}

/// Centavos de total x pct/100, arredondado meio-para-par ("half even com tolerancia de R$0,01", Anexo I PRODREST,
/// aba LEIAUTE DPS_NFS-e 1.01, vServ).
pub(super) fn proporcional(total: &str, pct: &str) -> R<u128> {
    let (t, p) = (centavos(total)?, centavos(pct)?);
    let (mut q, r) = ((t * p) / 10000, (t * p) % 10000);
    if r * 2 > 10000 || (r * 2 == 10000 && q % 2 == 1) {
        q += 1;
    }
    Ok(q)
}

/// Regras do Release 2 da NT 009 sem rede (Anexo I PRODREST `anexo_i-sefin_adn-dps_nfse-snnfse_prodrest-v1-01-20261124.xlsx`,
/// aba "RN DPS_NFS-e 1.01", linha ao lado). Ficam com o SEFIN: E0395 (municipio do evento na tabela do IBGE) e o novo
/// E0425 (vServ x soma da BC do IBS/CBS, que depende do vISSQN calculado).
fn regras_nt009_release2(dps: &Dps, ct: &str) -> R<()> {
    let (s, v) = (&dps.servico, &dps.valores);
    let ct4 = ct.get(..4).unwrap_or(ct);
    regra(
        v.recebido.is_some(),
        "E0424",
        "infDPS/valores/vServPrest/vReceb", // linha 444
        "o valor recebido (vReceb) nao se informa na DPS, qualquer que seja o emitente",
    )?;
    let evento_obrigatorio = ct.starts_with("12") || ct4 == "1710";
    let ce = "infDPS/serv/atvEvento";
    regra(
        evento_obrigatorio && s.evento.is_none(),
        "E0390",
        ce, // linha 414
        "nos servicos do item 12 e do subitem 17.10 informe a atividade/evento (atvEvento)",
    )?;
    regra(
        !evento_obrigatorio && ct != "990101" && s.evento.is_some(),
        "E0392",
        ce, // linha 415
        "atividade/evento (atvEvento) so' nos servicos do item 12, do subitem 17.10 ou no 99.01.01",
    )?;
    if let Some(e) = s.evento.as_ref().filter(|e| !e.cmun.trim().is_empty()) {
        let cm = so_digitos(&e.cmun);
        regra(
            ct4 != "1213" && ct4 != "1710",
            "E0393",
            &format!("{ce}/cMun"), // linha 419
            "o municipio do evento (cMun) so' nos subitens 12.13 e 17.10",
        )?;
        // o local da prestacao que vai no XML: sem cmun_prestacao (e sem pais), o municipio emissor (`servico`)
        let no_exterior = !s.pais_prestacao.is_empty() && s.pais_prestacao.to_uppercase() != "BR";
        let local = if s.cmun_prestacao.is_empty() {
            dps.cmun_emissor.as_str()
        } else {
            s.cmun_prestacao.as_str()
        };
        regra(
            !no_exterior && cm == so_digitos(local),
            "E0394",
            &format!("{ce}/cMun"), // linha 420
            "o municipio do evento (cMun) so' se informa quando e' diferente do local da prestacao",
        )?;
    }
    if let Some(aj) = v
        .deducao
        .as_ref()
        .and_then(|d| d.comercio_exterior.as_ref())
    {
        let campo = "infDPS/valores/vAjusteBC/vAjusteBCIBSCBSComExt";
        let (_, c) = dinheiro_com_sinal(aj.as_str(), campo, 15)?;
        let trib = v.municipal.tributacao;
        let comex = (dps.emitente == 1 && trib == 3) || (dps.emitente != 1 && trib == 1);
        regra(!comex, "E0500", campo, // linha 514
              "o ajuste do comercio exterior so' na exportacao pelo prestador (tribISSQN 3) ou na importacao pelo tomador/intermediario (tribISSQN 1)")?;
        regra(
            c < 0 && c.unsigned_abs() > centavos(v.servico.as_str())?,
            "E0501",
            campo, // linha 515
            "o ajuste negativo do comercio exterior nao pode passar do valor do servico (vServ)",
        )?;
    }
    Ok(())
}

/// Regras do leiaute nt009 sem rede (Anexo I PRODREST `anexo_i-sefin_adn-dps_nfse-snnfse_prodrest-v1-01-20261020.xlsx`,
/// aba "RN DPS_NFS-e 1.01", linha ao lado). No Anexo I de 24/11/2026 a logica destas regras nao mudou (so' a linha e,
/// no E0928/E0931/E0932, o texto da mensagem). Ficam com o SEFIN: E0444, E0933, E0973. As de regime estao em
/// [`regras_regime`].
pub(super) fn regras_nt009(dps: &Dps) -> R<()> {
    let (s, v) = (&dps.servico, &dps.valores);
    let ct = so_digitos(s.ctribnac.as_str());
    let ct4 = ct.get(..4).unwrap_or(&ct);
    let vazio: Vec<DocAjusteBC> = Vec::new();
    let ajustes = v.deducao.as_ref().map_or(&vazio, |d| &d.ajustes);
    let padrao = v
        .deducao
        .as_ref()
        .is_some_and(|d| d.percentual.is_some() || d.valor.is_some());
    let v_serv = centavos(v.servico.as_str())?;
    let c = "infDPS/valores/vAjusteBC";
    for (i, a) in ajustes.iter().enumerate() {
        let ca = format!("{c}/documentos/docAjusteBC[{i}]");
        let tp = a.tipo.as_str().trim();
        let desc = !a.tipo_descricao.is_empty();
        regra(padrao && TIPO_AJUSTE_BC_SO_ISSQN.contains(&tp), "E0462", &format!("{ca}/tpAjusteBC"), // linha 433
              "com o ajuste do ISSQN por percentual ou valor, os documentos nao podem ser dos tipos do ISSQN (2, 5, 6, 7, 8, 9, 99) -- so' repasse/reembolso (101-105, 199)")?;
        regra((ct4 == "0601" || ct4 == "0602") && tp != "9" && tp != "199", "E0463", &format!("{ca}/tpAjusteBC"), // 434
              "nos servicos 6.01/6.02 o ajuste e' profissional parceiro (9) ou outros reembolsos (199)")?;
        regra(
            desc && tp != "99" && tp != "199",
            "E0464",
            &format!("{ca}/xTpAjusteBC"), // linha 435
            "descricao do ajuste so' com tpAjusteBC 99 ou 199",
        )?;
        regra(
            !desc && (tp == "99" || tp == "199"),
            "E0465",
            &format!("{ca}/xTpAjusteBC"), // linha 436
            "com tpAjusteBC 99 ou 199 descreva o ajuste (xTpAjusteBC)",
        )?;
        let emi = if a.emissao.trim().is_empty() {
            String::new()
        } else {
            data(&a.emissao, &format!("{ca}/dtEmiDoc"))?
        };
        let comp = if a.competencia.trim().is_empty() {
            String::new()
        } else {
            data(&a.competencia, &format!("{ca}/dtCompDoc"))?
        };
        regra(!emi.is_empty() && !comp.is_empty() && emi < comp, "E0472", &format!("{ca}/dtEmiDoc"), // linha 437
              "a emissao do documento (dtEmiDoc) nao pode ser anterior a competencia dele (dtCompDoc)")?;
        let aplic = centavos(a.valor_aplicado.as_str())?;
        regra(
            aplic > v_serv,
            "E0467",
            &format!("{ca}/vAjusteAplic"), // linha 440
            "o ajuste aplicado nao pode passar do valor do servico (vServ)",
        )?;
        regra(
            aplic > centavos(a.valor_total.as_str())?,
            "E0469",
            &format!("{ca}/vAjusteAplic"), // linha 441
            "o ajuste aplicado nao pode passar do valor do documento (vTotDoc)",
        )?;
        if !a.dfe_chave.is_empty() {
            let cd = format!("{ca}/dFeNacional");
            // AI:444 escreve "99 - Outro"; no XSD (TSRTCTipoChaveDFe) o "Outro" e' o 9
            regra(
                a.dfe_tipo == Some(9) && a.dfe_tipo_descricao.is_empty(),
                "E0470",
                &format!("{cd}/xTipoChaveDFe"), // 444
                "com tipoChaveDFe 9 (outro DF-e) descreva o documento (xTipoChaveDFe)",
            )?;
            let tam = match a.dfe_tipo {
                Some(1) => Some(50),
                Some(2 | 3) => Some(44),
                _ => None,
            };
            let n = a.dfe_chave.trim().chars().count();
            regra(tam.is_some_and(|t| n != t), "E0460", &format!("{cd}/chaveDFe"), // linha 445
                  &format!("chave DF-e com tamanho errado para o tipo (NFS-e 50, NF-e e CT-e 44): veio {n}"))?;
        } else if !a.outro_numero.is_empty() {
            // sem dtCompDoc a regra nao tem o que comparar e passa (interpretacao da regra)
            regra(!comp.is_empty() && comp.as_str() >= "2026-01-01", "E0476", &format!("{ca}/dtCompDoc"), // linha 446
                  "documento fiscal nao eletronico (docFiscalOutro) so' com competencia ate' 31/12/2025")?;
        }
        regra(["101", "103", "104", "199"].contains(&tp) && a.dfe_chave.is_empty() && a.outro_numero.is_empty(), "E0479",
              &ca, "para este tipo de ajuste informe um documento fiscal (chave DF-e ou documento fiscal), nao docOutro")?;
        // 450
    }
    regras_nt009_release2(dps, &ct)?;
    let Some(g) = &dps.ibscbs else { return Ok(()) };
    let ci = "infDPS/IBSCBS/imovel";
    let im = g.imovel.as_ref();
    let tem_loc = im.is_some_and(|i| i.locacao.is_some());
    regra(
        tem_loc && ct4 != "9903",
        "E0936",
        &format!("{ci}/gLocacao"), // linha 609
        "o grupo gLocacao so' vai na locacao de imovel (cTribNac 99.03)",
    )?;
    regra(
        !tem_loc && ct4 == "9903",
        "E0937",
        &format!("{ci}/gLocacao"), // linha 610
        "na locacao de imovel (cTribNac 99.03) informe o grupo gLocacao",
    )?;
    regra(
        ["020101", "020201", "020301"].contains(&so_digitos(&g.cind_op).as_str())
            && im.is_none_or(|i| i.unidades.is_empty()),
        "E0938",
        &format!("{ci}/gUnidImob"),
        "com cIndOp 020101/020201/020301 informe as unidades imobiliarias",
    )?; // 616
    let lo = im.and_then(|i| i.locacao.as_ref());
    if let Some(lo) = lo {
        let pc = centavos(lo.copropriedade.as_str())?;
        regra(
            pc > 10000,
            "E0940",
            &format!("{ci}/gLocacao/pCopropriedade"), // linha 611
            "percentual de copropriedade entre 0 e 100",
        )?;
    }
    for (i, u) in im.map_or(&[][..], |i| &i.unidades[..]).iter().enumerate() {
        for (j, a) in u.ajustes.iter().enumerate() {
            let ca = format!("{ci}/gUnidImob[{i}]/gAjusteBCLocImoveis[{j}]");
            let tp = format!("{:0>2}", a.tipo.as_str().trim());
            regra(
                ct4 != "9903",
                "E0939",
                &ca,
                "ajuste da base do IBS/CBS de imovel so' na locacao (cTribNac 99.03)",
            )?; // 625
            regra(
                tp == "04" && so_digitos(&s.cnbs) != "110021000",
                "E0944",
                &format!("{ca}/tpAjusteBCLocImoveis"), // 626
                "redutor social (04) so' na locacao residencial (NBS 1.1002.10.00)",
            )?;
            regra(
                tp == "99" && a.descricao.is_empty(),
                "E0949",
                &format!("{ca}/xTpAjusteBCLocImoveis"), // linha 627
                "com tpAjusteBCLocImoveis 99 descreva a parcela",
            )?;
            if let Some(lo) = lo {
                regra(
                    centavos(a.valor.as_str())? > centavos(lo.valor_total.as_str())?,
                    "E0966",
                    &format!("{ca}/vAjusteBCLocImoveis"), // linha 629
                    "o ajuste nao pode passar do valor total da operacao (vTotOper)",
                )?;
            }
        }
    }
    regra(
        !g.bens_moveis.is_empty() && ct != "990401",
        "E0967",
        "infDPS/IBSCBS/bensMoveis", // linha 630
        "bensMoveis so' na locacao de bem movel (cTribNac 99.04.01)",
    )?;
    regra(
        g.bens_moveis.is_empty() && ct == "990401",
        "E0963",
        "infDPS/IBSCBS/bensMoveis", // linha 631
        "na locacao de bem movel (cTribNac 99.04.01) informe os bens (bensMoveis)",
    )?;
    for (i, b) in g.bens_moveis.iter().enumerate() {
        let q = so_digitos(b.quantidade.as_str());
        regra(
            !q.is_empty() && q.chars().all(|c| c == '0'),
            "E0974",
            &format!("infDPS/IBSCBS/bensMoveis[{i}]/qtdNCMBemMovel"),
            "a quantidade de bens moveis tem de ser maior que zero",
        )?; // linha 634
    }
    if let (true, Some(lo)) = (ct4 == "9903", lo) {
        let cv = "infDPS/valores";
        let pares = [
            (
                "E0433",
                format!("{cv}/vServPrest/vServ"),
                Some(&v.servico),
                Some(&lo.valor_total),
                true,
                "o valor do servico",
            ), // 413
            (
                "E0434",
                format!("{cv}/vDescCondIncond/vDescIncond"),
                v.desconto_incondicionado.as_ref(),
                lo.desconto_incondicionado.as_ref(),
                false,
                "o desconto incondicionado",
            ), // linha 416
            (
                "E0443",
                format!("{cv}/vDescCondIncond/vDescCond"),
                v.desconto_condicionado.as_ref(),
                lo.desconto_condicionado.as_ref(),
                false,
                "o desconto condicionado",
            ), // linha 418
        ];
        for (cod, campo, valor, total, sempre, nome) in pares {
            if sempre || valor.is_some() || total.is_some() {
                let esperado =
                    proporcional(total.map_or("0", |x| x.as_str()), lo.copropriedade.as_str())?;
                let tem = centavos(valor.map_or("0", |x| x.as_str()))?;
                regra(tem.abs_diff(esperado) > 1, cod, &campo,
                      &format!("na locacao (99.03) {nome} e' o total da operacao x a copropriedade ({}.{:02})",
                               esperado / 100, esperado % 100))?;
            }
        }
    }
    regras_condominio(dps, &ct)
}

/// Grupo `condominios` (TCRTCInfoCondominios) e o imovel no cTribNac 99.05: regras do Anexo I PRODREST v1.02 de
/// 08/12/2026 (`anexo_i-sefin_adn-dps_nfse-snnfse_prodrest-v1-02-20261208.xlsx`, linhas 451, 455, 457, 649-666).
/// O E0927 (imovel obrigatorio no 99.05) fica com as regras do imovel em `regras_ibscbs`.
fn regras_condominio(dps: &Dps, ct: &str) -> R<()> {
    let v = &dps.valores;
    let Some(g) = dps.ibscbs.as_ref() else {
        return Ok(());
    };
    let c = "infDPS/IBSCBS/condominios";
    let e_condominio = ct.get(..4).unwrap_or(ct) == "9905";
    regra(
        e_condominio && g.condominio.is_none(),
        "E0975",
        c,
        "na atividade de condominio (cTribNac 99.05) informe o grupo condominios",
    )?;
    let Some(cd) = g.condominio.as_ref() else {
        return Ok(());
    };
    regra(
        !e_condominio,
        "E0976",
        c,
        "o grupo condominios so' na atividade de condominio (cTribNac 99.05)",
    )?;
    condominio(cd, c)?; // estrutura antes das somas (as regras rodam antes da montagem)
    let vserv = centavos(v.servico.as_str())?;
    let mut soma: u128 = 0;
    let mut tipos: Vec<String> = Vec::new();
    for (i, cb) in cd.cobrancas.iter().enumerate() {
        let cc = format!("{c}/gCobranca[{i}]");
        let tp = codigo(
            &cb.tipo,
            TIPO_COBRANCA_CONDOMINIO,
            2,
            &format!("{cc}/tpCobranca"),
        )?;
        regra(
            tp != "99" && tipos.contains(&tp),
            "E0977",
            &format!("{cc}/tpCobranca"),
            &format!("o tipo de cobranca {tp} ja foi informado (so' o 99, Outra Cobranca, repete)"),
        )?;
        tipos.push(tp.clone());
        regra(
            tp == "99" && cb.descricao.trim().is_empty(),
            "E0978",
            &format!("{cc}/xTpCobranca"),
            "com tpCobranca 99 (Outra Cobranca) informe a descricao (xTpCobranca)",
        )?;
        regra(
            tp != "99" && !cb.descricao.trim().is_empty(),
            "E0979",
            &format!("{cc}/xTpCobranca"),
            "a descricao do tipo da cobranca (xTpCobranca) so' com tpCobranca 99 (Outra Cobranca)",
        )?;
        let vc = centavos(cb.valor.as_str())?;
        regra(
            vc > vserv,
            "E0980",
            &format!("{cc}/vCobranca"),
            "o valor da cobranca nao pode passar do valor do servico (vServ)",
        )?;
        soma += vc;
        let mut dets: u128 = 0;
        let aceitos = DET_COBRANCA_POR_TIPO
            .iter()
            .find(|(k, _)| *k == tp)
            .map(|(_, l)| *l);
        for (j, dt) in cb.detalhes.iter().enumerate() {
            let cdt = format!("{cc}/gDetCobranca[{j}]");
            let td = codigo(
                &dt.tipo,
                TIPO_DET_COBRANCA,
                3,
                &format!("{cdt}/tpDetCobranca"),
            )?;
            if let Some(l) = aceitos {
                regra(
                    !l.contains(&td.as_str()),
                    "E0982",
                    &format!("{cdt}/tpDetCobranca"),
                    &format!(
                        "tpDetCobranca {td} nao corresponde ao tpCobranca {tp} (aceitos: {})",
                        l.join(", ")
                    ),
                )?;
            }
            regra(
                td == "999" && dt.descricao.trim().is_empty(),
                "E0983",
                &format!("{cdt}/xTpDetCobranca"),
                "com tpDetCobranca 999 (Outro) informe a descricao (xTpDetCobranca)",
            )?;
            regra(
                td != "999" && !dt.descricao.trim().is_empty(),
                "E0984",
                &format!("{cdt}/xTpDetCobranca"),
                "a descricao do detalhamento (xTpDetCobranca) so' com tpDetCobranca 999 (Outro)",
            )?;
            let vd = centavos(dt.valor.as_str())?;
            regra(
                vd > vc,
                "E0985",
                &format!("{cdt}/vDetCobranca"),
                "o valor detalhado nao pode passar do valor da cobranca (vCobranca)",
            )?;
            dets += vd;
        }
        regra(
            !cb.detalhes.is_empty() && dets != vc,
            "E0981",
            &format!("{cc}/vCobranca"),
            &format!(
                "vCobranca tem de ser a soma dos vDetCobranca ({}.{:02})",
                dets / 100,
                dets % 100
            ),
        )?;
    }
    regra(
        soma != vserv,
        "E0438",
        "infDPS/valores/vServPrest/vServ",
        &format!(
            "na atividade de condominio o vServ e' a soma dos vCobranca ({}.{:02})",
            soma / 100,
            soma % 100
        ),
    )?;
    let cv = "infDPS/valores/vDescCondIncond";
    for (tipo, campo, valor, cod_item, cod_soma, nome) in [
        (
            "1",
            format!("{cv}/vDescIncond"),
            v.desconto_incondicionado.as_ref(),
            "E0986",
            "E0456",
            "incondicionado",
        ),
        (
            "2",
            format!("{cv}/vDescCond"),
            v.desconto_condicionado.as_ref(),
            "E0987",
            "E0457",
            "condicionado",
        ),
    ] {
        let total = centavos(valor.map_or("0", |x| x.as_str()))?;
        let mut t: u128 = 0;
        for (i, d) in cd.descontos.iter().enumerate() {
            if d.tipo.as_str().trim() != tipo {
                continue;
            }
            let vd = centavos(d.valor.as_str())?;
            regra(
                vd > total,
                cod_item,
                &format!("{c}/gDesconto[{i}]/vDesconto"),
                &format!(
                    "o desconto {nome} do condominio nao pode passar do desconto {nome} da DPS"
                ),
            )?;
            t += vd;
        }
        regra(
            t != total,
            cod_soma,
            &campo,
            &format!(
                "o desconto {nome} da DPS tem de ser a soma dos gDesconto tipo {tipo} ({}.{:02})",
                t / 100,
                t % 100
            ),
        )?;
    }
    Ok(())
}

/// Regras do Anexo I que cruzam grupos e nao dependem do cadastro do SEFIN.
pub(super) fn regras_cruzadas(dps: &Dps, ident: &str, dh_emi: &str) -> R<()> {
    let p = &dps.prestador.pessoa;
    let (t, v, m) = (dps.tomador.as_ref(), &dps.valores, &dps.valores.municipal);
    let (trib, ret) = (m.tributacao, m.retencao);
    if let Some(t) = t {
        if !t.documento.is_empty() && !p.documento.is_empty() {
            regra(
                so_alnum(&t.documento) == so_alnum(&p.documento)
                    && so_alnum(&p.documento).len() == 14,
                "E0202",
                "infDPS/toma/CNPJ",
                "o tomador nao pode ser o proprio prestador",
            )?;
        }
    }
    regra(
        ret == 2 && t.is_none_or(|t| t.documento.is_empty()),
        "E0204",
        "infDPS/toma",
        "com ISS retido pelo tomador, o tomador precisa de CPF/CNPJ",
    )?;
    regra(
        ret == 3
            && dps
                .intermediario
                .as_ref()
                .is_none_or(|i| i.documento.is_empty()),
        "E0264",
        "infDPS/interm",
        "com ISS retido pelo intermediario, o intermediario precisa de CPF/CNPJ",
    )?;
    regra(
        dps.emitente == 2 && t.is_some_and(|t| !t.nif.is_empty()),
        "E0222",
        "infDPS/toma/NIF",
        "quando o tomador emite, ele nao se identifica por NIF",
    )?;
    let s = &dps.servico;
    regra(
        !s.pais_prestacao.is_empty() && s.pais_prestacao.to_uppercase() == "BR",
        "E0304",
        "infDPS/serv/locPrest",
        "servico no Brasil vai pelo municipio (cLocPrestacao), nao pelo pais",
    )?;
    regra(
        !s.ctribmun.is_empty() && so_digitos(&s.ctribmun) == "000",
        "E0315",
        "infDPS/serv/cServ/cTribMun",
        "000 nao e' aceito como codigo municipal",
    )?;
    regra(
        dps.ibscbs.is_some() && s.cnbs.is_empty(),
        "E0322",
        "infDPS/serv/cServ/cNBS",
        "com o grupo IBS/CBS a NBS do servico e' obrigatoria",
    )?;
    if let Some(g) = &dps.ibscbs {
        regras_ibscbs(
            g,
            s.ctribnac.as_str(),
            &competencia(dps),
            dps.leiaute.trim() == LEIAUTE_NT009,
        )?;
    }
    let nt009 = dps.leiaute.trim() == LEIAUTE_NT009;
    regras_regime(dps, nt009)?;
    // No nt009 (Anexo I PRODREST 24/11/2026) o vReceb nao vai nunca (E0424, em `regras_nt009_release2`) e o E0425 virou
    // outra regra (vServ x soma da BC do IBS/CBS, linha 445), que depende do vISSQN calculado: fica com o SEFIN.
    if let Some(r) = v.recebido.as_ref().filter(|_| !nt009) {
        regra(
            centavos(r.as_str())? < centavos(v.servico.as_str())?,
            "E0425",
            "infDPS/valores/vServPrest/vReceb",
            "o valor recebido nao pode ser menor que o valor do servico",
        )?;
    }
    if let Some(p) = v.deducao.as_ref().and_then(|d| d.percentual.as_ref()) {
        let c = centavos(p.as_str())?;
        // nt009: mesma regra no pAjusteBCISSQN (Anexo I PRODREST, RN DPS_NFS-e 1.01, linha 428)
        let campo = if nt009 {
            "infDPS/valores/vAjusteBC/pAjusteBCISSQN"
        } else {
            "infDPS/valores/vDedRed/pDR"
        };
        regra(
            !(c > 0 && c <= 10000),
            "E0453",
            campo,
            "percentual de deducao entre 0 e 100",
        )?;
    }
    if nt009 {
        regras_nt009(dps)?;
    }
    regra(
        trib == 2 && m.imunidade.is_none(),
        "E0592",
        "infDPS/valores/trib/tribMun/tpImunidade",
        "com imunidade, informe o tipo de imunidade",
    )?;
    let comp = data(&competencia(dps), "infDPS/dCompet")?;
    regra(
        comp.as_str() > &dh_emi[..10],
        "E0015",
        "infDPS/dCompet",
        "a competencia nao pode ser depois da data de emissao",
    )?;
    exigir_comext(dps)?;
    if let Some(sb) = &dps.substituicao {
        let ch = so_alnum(&sb.chave);
        regra(
            ch.len() != 50 || ch[..7] != ident[3..10] || ch[8..23] != ident[10..25],
            "E0042",
            "infDPS/subst/chSubstda",
            "a nota substituida tem de ser do mesmo municipio e da mesma inscricao desta DPS",
        )?;
        if let Err(e) = chave_dfe::conferir(&ch) {
            regra(
                true,
                "E0042",
                "infDPS/subst/chSubstda",
                &format!("chave substituida: {e}"),
            )?;
        }
    }
    Ok(())
}

/// Forma do `totTrib` x situacao do prestador no Simples Nacional (Anexo I v1.01, aba "RN DPS_NFS-e": E0712, E0713 e
/// E0710, portal da NFS-e, <https://www.gov.br/nfse>):
///
/// * MEI (`op_simples` 2): `pTotTribSN` nunca (E0710); sem forma informada sai `indTotTrib` 0;
/// * ME/EPP (3): `indTotTrib` nunca (E0712); sem forma informada a DPS nao fecha, pois so' restam valores,
///   percentuais ou o percentual do Simples (`percentual_sn`) e nao ha numero padrao;
/// * nao optante (1): `indTotTrib` e `pTotTribSN` nunca (E0713); informe valores ou percentuais.
///
/// Roda depois das demais conferencias, para que cada recusa mantenha a ordem de sempre.
pub(super) fn regras_tot_trib(dps: &Dps) -> R<()> {
    let t = &dps.valores.total;
    let tem_val =
        t.valor_federal.is_some() || t.valor_estadual.is_some() || t.valor_municipal.is_some();
    let tem_per = t.percentual_federal.is_some()
        || t.percentual_estadual.is_some()
        || t.percentual_municipal.is_some();
    let sn = t.percentual_sn.is_some();
    let sem_forma = !tem_val && !tem_per && !sn;
    let base = "infDPS/valores/trib/totTrib";
    match dps.prestador.op_simples {
        2 => regra(
            sn,
            "E0710",
            &format!("{base}/pTotTribSN"),
            "MEI nao informa o percentual aproximado dos tributos do Simples Nacional (pTotTribSN); informe valores ou percentuais, ou nenhuma forma",
        ),
        3 => regra(
            sem_forma,
            "E0712",
            &format!("{base}/indTotTrib"),
            "ME/EPP nao pode usar o indicador indTotTrib: informe valores (vTotTrib), percentuais (pTotTrib) ou o percentual do Simples Nacional (pTotTribSN)",
        ),
        1 => {
            regra(
                sn,
                "E0713",
                &format!("{base}/pTotTribSN"),
                "nao optante pelo Simples Nacional nao informa pTotTribSN: informe valores (vTotTrib) ou percentuais (pTotTrib)",
            )?;
            regra(
                sem_forma,
                "E0713",
                &format!("{base}/indTotTrib"),
                "nao optante pelo Simples Nacional nao pode usar o indicador indTotTrib: informe valores (vTotTrib) ou percentuais (pTotTrib)",
            )
        }
        _ => Ok(()),
    }
}

/// CST x cClassTrib pela tabela oficial (`reforma::tabela::validar`): existe, e' do CST e vale no documento --
/// alem do FORMATO, confere a existencia na tabela. `documento` None = so' existencia e CST (gTribRegular).
/// Codigos da NFS-e (AnexoVI NT009 v1.04.01, aba "RN DPS_NFS-e"): os 3 primeiros digitos do cClassTrib = o CST
/// (E0959, linha 778; no gTribRegular E0970, linha 801) e o cClassTrib vale na NFS-e (E0958, linha 777).
pub(super) fn par_da_tabela(
    cst: &str,
    cclass_trib: &str,
    campo: &str,
    documento: Option<&str>,
) -> R<()> {
    use crate::reforma::tabela;
    let prefixo = cclass_trib.get(..3).unwrap_or(cclass_trib);
    regra(prefixo != cst, if documento.is_some() { "E0959" } else { "E0970" }, campo,
          &format!("cClassTrib {cclass_trib} e' do CST {prefixo}, nao do {cst}: os 3 primeiros digitos sao o CST"))?;
    let k = tabela::classificacao(cclass_trib).map_err(|e| ErroNfse::novo(campo, e.to_string()))?;
    if let Some(d) = documento {
        let docs = if k.documentos.is_empty() {
            "nenhum documento".to_string()
        } else {
            k.documentos.join(", ")
        };
        regra(
            !k.vale_em(d),
            "E0958",
            campo,
            &format!(
                "cClassTrib {} nao vale na {} pela tabela oficial (vale em: {docs})",
                k.codigo,
                d.to_uppercase()
            ),
        )?;
        tabela::validar(cst, cclass_trib, d, None)
            .map_err(|e| ErroNfse::novo(campo, e.to_string()))?;
    }
    Ok(())
}
