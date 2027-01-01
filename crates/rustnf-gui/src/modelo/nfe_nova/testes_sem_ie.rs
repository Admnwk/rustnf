// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O emitente sem inscricao estadual (`[nfe].ie` vazia), contribuinte exclusivo do IBS/CBS (NT 2026.007 v1.11): o pedido
//! do assistente vai sem ICMS e com o grupo IBSCBS em cada produto, e passa pela montagem ESTRITA da aplicacao
//! (`rustnf_app::nfe::montar_pedido`), a mesma conferencia da janela.

use rustnf_app::config::Config;
use rustnf_app::nfe::{montar_pedido, preparar, Montado};
use rustnf_app::notas::nfe::NotasNfe;
use serde_json::Value;

use super::testes::{contexto, dados_basicos, CNPJ};
use super::*;
use crate::modelo::nfe_difal::nota_exige_o_grupo;
use crate::testes_comuns::PastaTemporaria;

/// Salvador (BA), para a venda a consumidor final de outro estado.
const BA: &str = "2927408";

fn config_sem_ie(pasta: &PastaTemporaria, ie: &str) -> Config {
    let texto = format!(
        "[emitente]\ncnpj = \"{CNPJ}\"\nnome = \"LOJA DE TESTE LTDA\"\ninscricao_municipal = \"123456\"\nmunicipio = \"3550308\"\nop_simples = 3\nregime_apuracao = 1\n\
         [notas]\npasta = '{}'\n\
         [nfe]\nuf = \"SP\"\nie = \"{ie}\"\ncrt = 3\nserie = \"1\"\nregime_pis_cofins = \"nao_cumulativo\"\n\
         [nfe.endereco]\nlogradouro = \"Rua das Flores\"\nnumero = \"100\"\nbairro = \"Centro\"\nmunicipio = \"Sao Paulo\"\ncep = \"01001000\"\n",
        pasta.caminho().join("notas").to_string_lossy()
    );
    Config::de_texto(&texto).unwrap()
}

fn montar(p: Value) -> Result<Montado, String> {
    let pasta = PastaTemporaria::nova("nfe-sem-ie");
    let config = config_sem_ie(&pasta, "");
    let notas = NotasNfe::abrir(config.notas.pasta.trim()).unwrap();
    montar_pedido(&config, Some(&notas), p, true).map_err(|e| e.mensagem())
}

fn ctx() -> ContextoNfe {
    ContextoNfe {
        sem_ie: true,
        ..contexto(3, Some(RegimePisCofins::NaoCumulativo))
    }
}

/// A nota de 15/12/2026: os valores do IBS, da CBS, do PIS e da COFINS destes testes sao os daquele dia.
fn de_2026(d: &DadosNfe) -> Montado {
    let c = ContextoNfe {
        hoje: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
        ..ctx()
    };
    let pedido = pedido(d, &c).unwrap_or_else(|e| panic!("{e:?}"));
    let pasta = PastaTemporaria::nova("nfe-sem-ie-2026");
    let config = config_sem_ie(&pasta, "");
    let notas = NotasNfe::abrir(config.notas.pasta.trim()).unwrap();
    let agora = "2026-12-15T15:00:00Z".parse().unwrap();
    let p = preparar(&config, Some(&notas), pedido, agora, true, false)
        .unwrap_or_else(|e| panic!("{}", e.mensagem()));
    let m = rustnf::nfe::montagem::montar(&p.nota).unwrap();
    Montado {
        xml: m.xml,
        chave: m.chave,
        serie: p.serie,
        numero: p.numero,
        totais: m.totais,
        avisos: m.avisos,
        desconhecidos: p.desconhecidos,
    }
}

/// Sem as perguntas do ICMS (a aliquota vazia nao e' pendencia) e com a venda de bem do ativo, que sai sem a IE.
fn sem_icms(mut d: DadosNfe) -> DadosNfe {
    for i in &mut d.itens {
        i.aliquota_icms.clear();
        i.cfop = Some("5551".into());
    }
    d
}

/// 159: a venda comum nao sai sem a IE, nem pela tabela nem com o CFOP digitado; com a IE, sai.
#[test]
fn a_venda_comum_sem_ie_e_pendencia_do_produto() {
    let mut d = dados_basicos();
    let da_159 = |d: &DadosNfe, c: &ContextoNfe| {
        let todas = pendencias(d, c);
        todas
            .into_iter()
            .find(|p| p.mensagem.contains("sem inscrição estadual"))
    };
    let p = da_159(&d, &ctx()).unwrap();
    assert!(p.mensagem.contains("CFOP 5102"), "{p:?}");
    assert!(p.como_resolver.contains("(5551); comodato"), "{p:?}");
    assert!(pedido(&d, &ctx()).is_err());
    d.itens[0].cfop = Some("5.102".into());
    assert!(da_159(&d, &ctx()).is_some());
    assert!(da_159(&d, &contexto(3, Some(RegimePisCofins::NaoCumulativo))).is_none());
    assert!(da_159(&sem_icms(d), &ctx()).is_none());
}

#[test]
fn o_contexto_sem_ie_vem_da_ie_vazia_na_configuracao() {
    let pasta = PastaTemporaria::nova("nfe-sem-ie-ctx");
    let hoje = chrono::Utc::now().date_naive();
    assert!(ContextoNfe::de_config(&config_sem_ie(&pasta, ""), hoje, 1).sem_ie);
    assert!(!ContextoNfe::de_config(&config_sem_ie(&pasta, "000180374400"), hoje, 1).sem_ie);
    assert!(!ContextoNfe::de_config(&config_sem_ie(&pasta, "ISENTO"), hoje, 1).sem_ie);
}

#[test]
fn venda_sem_ie_sai_sem_icms_e_com_ibscbs() {
    let d = sem_icms(dados_basicos());
    let c = ctx();
    let p = pedido(&d, &c).unwrap_or_else(|e| panic!("{e:?}"));
    let it = &p["itens"][0];
    assert!(it.get("icms").is_none(), "{it}");
    assert_eq!(it["ibscbs"]["cst"], "000");
    assert_eq!(it["ibscbs"]["cclass_trib"], "000001");
    let m = montar(p).unwrap_or_else(|e| panic!("{e}"));
    assert!(!m.xml.contains("<IE>"), "{}", m.xml);
    assert!(!m.xml.contains("<ICMS>"), "{}", m.xml);
    assert!(
        m.xml
            .contains("<IBSCBS><CST>000</CST><cClassTrib>000001</cClassTrib>"),
        "{}",
        m.xml
    );
}

#[test]
fn o_mesmo_pedido_com_icms_a_biblioteca_recusa_com_a_161() {
    let mut d = dados_basicos();
    d.itens[0].aliquota_icms = "18".into();
    let com_icms = pedido(&d, &contexto(3, Some(RegimePisCofins::NaoCumulativo))).unwrap();
    let erro = montar(com_icms).unwrap_err();
    assert!(erro.contains("N01-10"), "{erro}");
}

#[test]
fn venda_a_consumidor_de_outro_estado_sem_ie_nao_pede_o_difal() {
    let mut d = sem_icms(dados_basicos());
    d.entrega = Entrega::Propria;
    d.cod_municipio = BA.into();
    d.cep = "40020000".into();
    d.logradouro = "Rua Chile".into();
    d.bairro = "Centro".into();
    d.itens[0].cfop = Some("6551".into());
    let c = ctx();
    assert!(!nota_exige_o_grupo(&d, &c));
    let p = pedido(&d, &c).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(p["itens"][0].get("icms_uf_dest").is_none());
    let m = montar(p).unwrap_or_else(|e| panic!("{e}"));
    assert!(!m.xml.contains("<ICMSUFDest>"), "{}", m.xml);
}

#[test]
fn classificacao_digitada_vale_e_a_incompleta_e_pendencia() {
    let mut d = sem_icms(dados_basicos());
    let c = ctx();
    d.itens[0].class_trib = "12345".into();
    assert!(pedido(&d, &c).is_err());
    assert!(pendencias(&d, &c)
        .iter()
        .any(|p| p.mensagem.contains("classificação do IBS/CBS")));
    d.itens[0].class_trib = "000001".into();
    assert!(pedido(&d, &c).is_ok());
}

#[test]
fn o_resumo_da_conferencia_mostra_a_cbs_e_o_ibs() {
    let c = crate::modelo::nfe_emissao::conferencia(Ok(de_2026(&sem_icms(dados_basicos()))));
    assert!(c.limpa(), "{c:?}");
    // R$ 31,80 menos o PIS e a COFINS = 28,86, em 2026: CBS 0,9% (LC 214, art. 346) e IBS estadual 0,1% (art. 343), na lista depois da COFINS
    let par = |n: &str, v: &str| (n.to_string(), v.to_string());
    assert_eq!(
        c.impostos,
        [
            par("PIS", "0,52"),
            par("COFINS", "2,42"),
            par("CBS", "0,26"),
            par("IBS", "0,03")
        ],
    );
}

#[test]
fn cbs_zerada_fica_de_fora_e_o_ibs_vem_antes_dos_tributos_aproximados() {
    let xml = de_2026(&sem_icms(dados_basicos())).xml;
    let sem_cbs = xml.replace(
        "<vCBS>0.26</vCBS><vCredPres>",
        "<vCBS>0.00</vCBS><vCredPres>",
    );
    assert_ne!(sem_cbs, xml, "o total da CBS mudou de forma no XML");
    let par = |n: &str, v: &str| (n.to_string(), v.to_string());
    let antes = vec![par("COFINS", "2,42"), par("Tributos aproximados", "5,00")];
    assert_eq!(
        crate::modelo::nfe_emissao::com_ibs_e_cbs(antes.clone(), &sem_cbs),
        [
            par("COFINS", "2,42"),
            par("IBS", "0,03"),
            par("Tributos aproximados", "5,00")
        ],
    );
    assert_eq!(
        crate::modelo::nfe_emissao::com_ibs_e_cbs(antes.clone(), &xml),
        [
            par("COFINS", "2,42"),
            par("CBS", "0,26"),
            par("IBS", "0,03"),
            par("Tributos aproximados", "5,00")
        ],
    );
    // XML que nao se le: a lista fica como veio
    assert_eq!(
        crate::modelo::nfe_emissao::com_ibs_e_cbs(antes.clone(), "<x/>"),
        antes
    );
}

/// A correcao de dezembro feita em janeiro leva as aliquotas do dia da emissao, e nao as do ano novo.
#[test]
fn a_correcao_usa_o_dia_da_emissao() {
    let mut d = sem_icms(dados_basicos());
    let mut c = ctx();
    c.hoje = chrono::NaiveDate::from_ymd_opt(2027, 1, 2).unwrap();
    let dia = |d: &DadosNfe| pedido(d, &c).unwrap()["itens"][0]["ibscbs"]["data"].clone();
    assert_eq!(dia(&d), "2027-01-02");
    d.corrige = Some(CorrecaoNfe {
        emissao: "2026-12-30".into(),
        ..CorrecaoNfe::default()
    });
    assert_eq!(dia(&d), "2026-12-30");
}
