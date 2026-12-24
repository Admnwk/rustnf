// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O regime do prestador (Simples, MEI, regime especial) contra a deducao, o beneficio municipal, a retencao, a aliquota e os
//! tributos federais: o que a Sefin recusa pelo Anexo I, dito antes de gastar o numero da DPS. Os textos sao os da aba "RN
//! DPS_NFS-e" do Anexo I de producao (1.01) e do Anexo I v1.02 de 10/12/2026; o ajuste de BC so' existe no segundo.
//!
//! Ficam com a Sefin o que depende do cadastro do prestador ou da parametrizacao do municipio, a E0641 e o minimo de 1,8% que a E0621
//! e a E0628 citam.

use super::*;

/// Subitens em que o ME/EPP que apura pelo Simples pode deduzir (E0441 e E0442) ou ajustar a base (E0451, E0452 e E0455): a
/// mesma lista nos dois leiautes.
const SUBITENS_DEDUCAO_SN: [&str; 49] = [
    "042201", "042301", "050901", "060101", "060201", "070201", "070202", "070501", "070502",
    "090201", "090202", "100101", "100102", "100103", "100104", "100105", "100201", "100202",
    "100301", "100401", "100402", "100403", "100501", "100502", "100601", "100701", "100801",
    "100901", "101001", "150101", "150102", "150103", "150104", "150105", "151001", "151002",
    "151003", "151004", "151005", "160201", "170501", "170601", "171001", "171002", "171101",
    "171102", "171201", "210101", "250301",
];

/// E0536: os unicos itens em que o ME/EPP que apura pelo Simples informa beneficio.
const ITENS_BENEFICIO_SN: [&str; 2] = ["0702", "0705"];

/// O tipo do beneficio informado (0 = sem beneficio). Sem `beneficio_tipo`, a reducao diz: em percentual so' o tipo 2 aceita
/// (E0577), em valor so' o 3 (E0565).
pub(super) fn tipo_beneficio(m: &TributacaoMunicipal) -> R<u8> {
    if m.beneficio_numero.is_empty() {
        return Ok(0);
    }
    match m.beneficio_tipo {
        Some(t) => en(t, &["1", "2", "3", "4"], "beneficio_tipo").map(|_| t),
        None => Ok(if m.beneficio_reducao_valor.is_some() {
            3
        } else {
            2
        }),
    }
}

/// Codigo, campo e motivo da regra que a DPS quebra.
type Recusa = (&'static str, &'static str, String);

/// As regras de regime que a DPS quebra, na ordem do Anexo I, com o municipio de incidencia `ativo` no Sistema Nacional ou nao.
fn recusas_regime(dps: &Dps, nt009: bool, ativo: bool) -> R<Vec<Recusa>> {
    let (pr, v, m) = (&dps.prestador, &dps.valores, &dps.valores.municipal);
    let (op, ap) = (pr.op_simples, pr.apuracao_sn);
    if !(1..=3).contains(&op)
        || !matches!(pr.regime_especial, 0..=6 | 9)
        || !(1..=4).contains(&m.tributacao)
        || !(1..=3).contains(&m.retencao)
        || ap.is_some_and(|a| !(1..=3).contains(&a))
    {
        return Ok(Vec::new()); // codigo fora da tabela: a montagem recusa com o campo dele
    }
    let (mei, especial, sem_iss, retido) = (
        op == 2,
        pr.regime_especial != 0,
        m.tributacao != 1,
        m.retencao != 1,
    );
    let pelo_sn = op == 3 && ap == Some(1);
    let fora_sn = op == 3 && !pelo_sn;
    let ct = ctribnac::normalizar(dps.servico.ctribnac.as_str(), false)
        .unwrap_or_else(|_| so_digitos(dps.servico.ctribnac.as_str()));
    let (bm, com_bm) = (tipo_beneficio(m)?, !m.beneficio_numero.is_empty());
    let aliq = m.aliquota.is_some();
    let falta_aliq = !aliq && !sem_iss; // sem incidencia, a E0602 proibe a aliquota: nao ha' o que cobrar
    let dd = v.deducao.as_ref();
    let padrao = dd.is_some_and(|d| d.percentual.is_some() || d.valor.is_some());
    // o vAjusteBCIBSCBSComExt (Release 2) e' do IBS/CBS e vai justamente na exportacao (tribISSQN 3): sozinho nao e' ajuste do ISSQN
    let ajusta = nt009 && (padrao || dd.is_some_and(|d| !d.ajustes.is_empty()));
    let deduz = dd.is_some() && !nt009;
    let repasse = dd.is_some_and(|d| {
        d.ajustes
            .iter()
            .any(|a| TIPO_AJUSTE_BC_REPASSE.contains(&a.tipo.as_str().trim()))
    });
    let fora_da_lista = pelo_sn && !SUBITENS_DEDUCAO_SN.contains(&ct.as_str());
    let federais = v.federal.as_ref().is_some_and(|f| {
        f.pis_cofins.is_some()
            || f.retencao_cp.is_some()
            || f.retencao_irrf.is_some()
            || f.retencao_csll.is_some()
    });
    let pf = dps.emitente == EMITENTE_PRESTADOR && so_alnum(&pr.pessoa.documento).len() == 11;
    let (c_ap, c_esp) = (
        "infDPS/prest/regTrib/regApTribSN",
        "infDPS/prest/regTrib/regEspTrib",
    );
    let (c_aj, c_ded, c_fed) = (
        "infDPS/valores/vAjusteBC",
        "infDPS/valores/vDedRed",
        "infDPS/valores/trib/tribFed",
    );
    let c_bm = "infDPS/valores/trib/tribMun/BM";
    let c_ret = "infDPS/valores/trib/tribMun/tpRetISSQN";
    let c_aliq = "infDPS/valores/trib/tribMun/pAliq";
    let sem = |r: &str| format!("servico imune, exportado ou sem incidencia {r}");
    let so_rep = |q: &str| {
        format!(
            "{q} so' ajusta a base por documento de repasse/reembolso (tpAjusteBC 101-105 ou 199)"
        )
    };
    let s = |t: &str| t.to_string();
    let regras: Vec<(bool, &'static str, &'static str, String)> = vec![
        (op != 3 && ap.is_some(), "E0162", c_ap, s("regime de apuracao do Simples so' existe para optante ME/EPP")),
        (op == 3 && ap.is_none(), "E0166", c_ap, s("optante ME/EPP precisa do regime de apuracao (1, 2 ou 3; pergunte ao contador)")),
        (especial && sem_iss, "E0172", c_esp, sem("nao leva regime especial (use 0)")),
        (mei && especial, "E0174", c_esp, s("MEI nao tem regime especial (use 0)")),
        (pelo_sn && especial, "E0175", c_esp, s("ME/EPP que apura tudo pelo Simples nao tem regime especial (use 0)")),
        // nt009: ajuste de BC
        (ajusta && sem_iss && !repasse, "E0435", c_aj, so_rep("servico imune, exportado ou sem incidencia")),
        (ajusta && mei, "E0436", c_aj, s("MEI nao informa ajuste de base de calculo")),
        (ajusta && especial && !repasse, "E0445", c_aj, so_rep("prestador com regime especial")),
        (ajusta && bm == 1 && !repasse, "E0448", c_aj, so_rep("com beneficio de isencao a nota")),
        (ajusta && (op == 1 || fora_sn) && !ativo && !repasse, "E0449", c_aj, so_rep("com o municipio fora do Sistema Nacional a nota")),
        // a E0455 abre excecao "apenas por documentos" de repasse; a E0452 (municipio nao Ativo) nao abre nenhuma
        (ajusta && fora_da_lista && ativo && (padrao || !repasse), "E0455", c_aj,
         s("ME/EPP que apura pelo Simples nao ajusta a base neste codigo de servico")),
        (ajusta && fora_da_lista && !ativo, "E0452", c_aj, s("ME/EPP que apura pelo Simples nao ajusta a base neste codigo de servico")),
        // producao: deducao/reducao
        (deduz && sem_iss, "E0435", c_ded, sem("nao tem deducao")),
        (deduz && mei, "E0436", c_ded, s("MEI nao informa deducao da base de calculo")),
        (deduz && especial, "E0438", c_ded, s("prestador com regime especial nao informa deducao da base de calculo")),
        (deduz && bm == 1, "E0439", c_ded, s("com beneficio de isencao a nota nao tem deducao")),
        (deduz && fora_da_lista, if ativo { "E0441" } else { "E0442" }, c_ded,
         s("ME/EPP que apura pelo Simples nao deduz da base neste codigo de servico")),
        // beneficio municipal
        (com_bm && sem_iss, "E0533", c_bm, sem("nao tem beneficio municipal")),
        (com_bm && mei, "E0534", c_bm, s("MEI nao informa beneficio municipal")),
        (com_bm && especial, "E0535", c_bm, s("prestador com regime especial nao informa beneficio municipal")),
        (com_bm && !ativo, "E0537", c_bm, s("beneficio municipal so' com o municipio ativo no Sistema Nacional")),
        (com_bm && pelo_sn && ativo && !ITENS_BENEFICIO_SN.contains(&ct.get(..4).unwrap_or(&ct)), "E0536", c_bm,
         s("ME/EPP que apura pelo Simples so' informa beneficio municipal nos servicos 07.02 e 07.05")),
        // retencao
        (retido && sem_iss, "E0580", c_ret, sem("nao tem ISS retido")),
        (retido && mei, "E0583", c_ret, s("MEI nao tem ISS retido")),
        (retido && especial, "E0588", c_ret, s("prestador com regime especial nao tem ISS retido")),
        (retido && bm == 1, "E0594", c_ret, s("com beneficio de isencao nao ha' ISS a reter")),
        (retido && !nt009 && ct == "220101", "E0596", c_ret, s("o servico 22.01.01 nao tem ISS retido")),
        // aliquota
        (aliq && mei, "E0600", c_aliq, s("MEI nao informa aliquota")),
        (aliq && sem_iss, "E0602", c_aliq, sem("nao informa aliquota")),
        (aliq && especial, "E0604", c_aliq, s("prestador com regime especial nao informa aliquota")),
        (aliq && (bm == 1 || bm == 4), "E0612", c_aliq,
         s("com beneficio de isencao ou aliquota diferenciada nao se informa aliquota")),
        (aliq && op == 1 && ativo, "E0617", c_aliq,
         s("nao optante do Simples nao informa aliquota com o municipio ativo no Sistema Nacional: vale a do municipio")),
        (falta_aliq && op == 1 && !ativo && !especial, "E0619", c_aliq,
         s("nao optante do Simples informa a aliquota com o municipio fora do Sistema Nacional")),
        (falta_aliq && pelo_sn && retido && ((bm != 1 && bm != 4) || !ativo), if ativo { "E0621" } else { "E0628" }, c_aliq,
         s("ME/EPP que apura pelo Simples informa a aliquota quando o ISS e' retido")),
        (aliq && pelo_sn && !retido, if ativo { "E0625" } else { "E0631" }, c_aliq,
         s("ME/EPP que apura pelo Simples so' informa aliquota quando o ISS e' retido")),
        (aliq && fora_sn && ativo, "E0635", c_aliq,
         s("ME/EPP que apura o ISS fora do Simples nao informa aliquota com o municipio ativo no Sistema Nacional: vale a do municipio")),
        (falta_aliq && fora_sn && !ativo, "E0640", c_aliq,
         s("ME/EPP que apura o ISS fora do Simples informa a aliquota com o municipio fora do Sistema Nacional")),
        // tributos federais: a E0675 fala do EMITENTE (com tomador ou intermediario emitindo fica com o SEFIN)
        (federais && !nt009 && pf, "E0675", c_fed, s("prestador pessoa fisica nao informa tributos federais")),
        (federais && mei, "E0676", c_fed, s("MEI nao informa tributos federais")),
    ];
    Ok(regras
        .into_iter()
        .filter(|r| r.0)
        .map(|r| (r.1, r.2, r.3))
        .collect())
}

/// Sem `convenio_ativo`, so' se recusa o que as duas situacoes do municipio recusam: a primeira regra comum as duas ou, sem ela, a
/// primeira de cada uma, com os dois codigos.
pub(super) fn regras_regime(dps: &Dps, nt009: bool) -> R<()> {
    let recusa = |r: &Recusa| regra(true, r.0, r.1, &r.2);
    if let Some(ativo) = dps.convenio_ativo {
        return recusas_regime(dps, nt009, ativo)?
            .first()
            .map_or(Ok(()), recusa);
    }
    let (dentro, fora) = (
        recusas_regime(dps, nt009, true)?,
        recusas_regime(dps, nt009, false)?,
    );
    let (Some(a), Some(b)) = (dentro.first(), fora.first()) else {
        return Ok(());
    };
    if let Some(comum) = dentro.iter().find(|r| fora.contains(r)) {
        return recusa(comum);
    }
    if a.2 == b.2 {
        return regra(true, &format!("{}/{}", a.0, b.0), a.1, &a.2);
    }
    Err(ErroNfse::novo(
        a.1,
        format!(
            "{} (regra {} do SEFIN); com o municipio fora do Sistema Nacional, {} (regra {})",
            a.2, a.0, b.2, b.0
        ),
    ))
}
