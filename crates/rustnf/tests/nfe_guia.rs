// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O guia da emissao: a orientacao de cada retorno da SEFAZ (`nfe::orientacao`) e a previsao do que muda para uma
//! nota pelo calendario das Notas Tecnicas (`montagem::previsao`). Pedidos com documentos e nomes ficticios.

use chrono::NaiveDate;
use rustnf::nfe::cstat::Classe;
use rustnf::nfe::montagem::{nota_de_json, previsao, previsao_do_pedido, Mudanca};
use rustnf::nfe::orientacao::{especificos, orientar, Passo};
use rustnf::nfe::vigencias::Ambiente::{Homologacao, Producao};
use serde_json::{json, Value};

fn dia(t: &str) -> NaiveDate {
    NaiveDate::parse_from_str(t, "%Y-%m-%d").unwrap()
}

/// O caso `debito_06_previsto_2026` de `nfe_montar_fin.json` (nota de debito com IBS/CBS), como base.
fn base() -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/nfe_montar_fin.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == "debito_06_previsto_2026")
        .unwrap()["entrada"]
        .clone()
}

/// Nota de debito do tipo `deb` emitida no `dia`, no ambiente dado (a mesma do teste da B25.1-30).
fn debito(deb: &str, dia_: &str, tp_amb: i64) -> Value {
    let mut v = base();
    v["emissao"] = json!(format!("{dia_}T10:00:00-03:00"));
    v["tp_amb"] = json!(tp_amb);
    v["tp_nf_debito"] = json!(deb);
    let i = v["itens"][0].as_object_mut().unwrap();
    for k in ["v_icms_previsto", "pis", "cofins", "ipi"] {
        i.remove(k);
    }
    v["itens"][0]["cfop"] = json!("5949");
    v["itens"][0]["ibscbs"]["data"] = json!(dia_);
    v
}

fn com_novas<'a>(ms: &'a [Mudanca], cstat: &str) -> Vec<&'a Mudanca> {
    ms.iter()
        .filter(|m| m.novas.iter().any(|r| r.cstat == cstat))
        .collect()
}

#[test]
fn previsao_acha_o_bloqueio_do_debito_03_no_dia_da_producao() {
    let n = nota_de_json(&debito("03", "2026-12-08", 1)).unwrap();
    let ms = previsao(&n, dia("2026-12-08"), 30);
    let com = com_novas(&ms, "1289");
    assert_eq!(com.len(), 1, "{ms:#?}");
    let m = com[0];
    assert_eq!((m.dia, m.ambiente), (dia("2026-12-14"), Producao));
    assert!(
        m.regras.iter().any(|v| v.chave == "nt2025_002.v1_60"),
        "{:?}",
        m.regras
    );
    assert!(m.afeta() && !m.virada_do_ano);
    // a montagem parou no dia (1289): a recusa da vespera (1200, UB14-70) pode so' ter ficado sem conferir, entao nada
    // e' dado como resolvido e o dia sai parcial
    assert!(m.resolvidas.is_empty() && m.parcial, "{m:?}");
    // so' a 1289 e' nova: a 1038 ja' vinha na vespera
    let novas: Vec<&str> = m.novas.iter().map(|r| r.cstat.as_str()).collect();
    assert_eq!(novas, ["1289"]);
    // a nota de producao so' e' conferida em producao
    assert!(ms.iter().all(|m| m.ambiente == Producao));
}

#[test]
fn nota_de_homologacao_e_conferida_tambem_em_producao() {
    let n = nota_de_json(&debito("03", "2026-12-01", 2)).unwrap();
    let ms = previsao(&n, dia("2026-12-01"), 30);
    let com: Vec<(NaiveDate, _)> = com_novas(&ms, "1289")
        .iter()
        .map(|m| (m.dia, m.ambiente))
        .collect();
    assert_eq!(
        com,
        [
            (dia("2026-12-07"), Homologacao),
            (dia("2026-12-14"), Producao)
        ],
        "{ms:#?}"
    );
}

#[test]
fn a_janela_nao_inclui_hoje_e_inclui_o_ultimo_dia() {
    let n = nota_de_json(&debito("03", "2026-12-14", 1)).unwrap();
    // no proprio dia da mudanca, ela ja' vale: nao ha previsao para ela
    assert!(com_novas(&previsao(&n, dia("2026-12-14"), 10), "1289").is_empty());
    let n = nota_de_json(&debito("03", "2026-12-08", 1)).unwrap();
    assert_eq!(
        com_novas(&previsao(&n, dia("2026-12-08"), 6), "1289").len(),
        1
    );
    assert!(com_novas(&previsao(&n, dia("2026-12-08"), 5), "1289").is_empty());
}

#[test]
fn so_o_primeiro_de_janeiro_e_virada_do_ano() {
    let n = nota_de_json(&base()).unwrap();
    let ms = previsao(&n, dia("2026-11-20"), 45);
    let dias: Vec<(String, bool)> = ms
        .iter()
        .map(|m| (m.dia.to_string(), m.virada_do_ano))
        .collect();
    // 01/12 (DANFE da Reforma) e' dia 1, mas nao de janeiro
    assert!(
        dias.contains(&("2026-12-01".to_string(), false)),
        "{dias:?}"
    );
    assert!(dias.contains(&("2027-01-01".to_string(), true)), "{dias:?}");
    assert!(
        dias.iter()
            .filter(|(_, v)| *v)
            .all(|(d, _)| d == "2027-01-01"),
        "{dias:?}"
    );
}

/// O inicio da cobranca do IBS/CBS e' dia de mudanca mesmo fora de 1o de janeiro: a virada de 2027 e' em marco.
#[test]
fn o_inicio_da_cobranca_entra_na_previsao() {
    let mut v = base();
    v["emissao"] = json!("2026-12-28T10:00:00-03:00");
    let n = nota_de_json(&v).unwrap();
    let inicio = n.inicio_cobranca;
    assert_eq!(inicio, dia("2027-03-01"));
    let ms = previsao(&n, dia("2026-12-28"), 90);
    let dias: Vec<NaiveDate> = ms
        .iter()
        .filter(|m| m.inicio_da_cobranca)
        .map(|m| m.dia)
        .collect();
    assert!(
        !dias.is_empty() && dias.iter().all(|d| *d == inicio),
        "{dias:?}"
    );
    // o inicio e' o da nota, nao o do processo: lida por outro inicio, e' o dela que entra
    let mut outra = n.clone();
    outra.inicio_cobranca = dia("2027-06-01");
    let ms = previsao(&outra, dia("2027-05-20"), 20);
    assert!(ms.iter().any(|m| m.dia == dia("2027-06-01")
        && m.inicio_da_cobranca
        && !m.virada_do_ano
        && m.regras.is_empty()));
}

/// Revisao cega 2543504: o IBS/CBS se calcula na leitura, e a nota ja' lida segue com as aliquotas do dia dela. O pedido
/// relido em cada data acusa as aliquotas de teste informadas a mao, que deixam de ser as da lei em 1o/3/2027; sem elas,
/// a leitura usa as da data e nada se acusa.
#[test]
fn o_pedido_e_relido_com_as_aliquotas_de_cada_data() {
    let no_inicio = |ms: &[Mudanca]| -> Vec<String> {
        ms.iter()
            .filter(|m| m.inicio_da_cobranca && m.ambiente == Producao)
            .flat_map(|m| m.novas.iter().map(|r| r.texto.clone()))
            .collect()
    };
    let mut v = base();
    v["emissao"] = json!("2027-02-20T10:00:00-03:00");
    v["tp_amb"] = json!(1);
    v["itens"][0]["ibscbs"]["data"] = json!("2027-02-20");
    let hoje = dia("2027-02-20");
    let da_lei = no_inicio(&previsao_do_pedido(&v, hoje, 15).unwrap());
    assert!(
        !da_lei.iter().any(|t| t.contains("UB18-10")),
        "sem aliquota no pedido, valem as da data: {da_lei:?}"
    );
    v["itens"][0]["ibscbs"]["aliquotas"] = json!({"ibs_uf": "0.1", "ibs_mun": "0", "cbs": "0.9"});
    let a_mao = no_inicio(&previsao_do_pedido(&v, hoje, 15).unwrap());
    assert!(a_mao.iter().any(|t| t.contains("UB18-10")), "{a_mao:?}");
    // o mesmo dia escrito sem o zero, como a leitura aceita, tambem acompanha
    v["itens"][0]["ibscbs"]["data"] = json!("2027-2-20");
    let sem_zero = no_inicio(&previsao_do_pedido(&v, hoje, 15).unwrap());
    assert_eq!(sem_zero, a_mao);
    // o mes ou o ano da emissao acompanha; outro mes, nao
    for data in ["2027-02", "2027"] {
        v["itens"][0]["ibscbs"]["data"] = json!(data);
        assert_eq!(
            no_inicio(&previsao_do_pedido(&v, hoje, 15).unwrap()),
            a_mao,
            "{data}"
        );
    }
    v["itens"][0]["ibscbs"]["data"] = json!("2027-01");
    // com a data de outro mes o item se le do mesmo jeito; quem acusa e' a nota, pela data da emissao dela
    let outro_mes = no_inicio(&previsao_do_pedido(&v, hoje, 15).unwrap());
    assert!(
        !outro_mes.iter().any(|t| t.contains("UB18-10"))
            && outro_mes
                .iter()
                .any(|t| t.contains("na data da emissao, pIBSUF 0.1000% em 2027")),
        "{outro_mes:?}"
    );
    // a nota ja' lida nao tem como saber: fica com o IBS/CBS do dia da leitura
    let lida = no_inicio(&previsao(&nota_de_json(&v).unwrap(), hoje, 15));
    assert!(
        !lida
            .iter()
            .any(|t| t.contains("UB18-10") || t.contains("na data da emissao")),
        "{lida:?}"
    );
    // a data do item que nao e' a da emissao (outro fato gerador) fica como veio
    v["itens"][0]["ibscbs"]["data"] = json!("2027-02-19");
    let outra = no_inicio(&previsao_do_pedido(&v, hoje, 15).unwrap());
    assert!(!outra.iter().any(|t| t.contains("UB18-10")), "{outra:?}");
}

/// A NFC-e simples de `nfce_montar.json`.
fn nfce() -> Value {
    let p =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfce_montar.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    c["base"].clone()
}

#[test]
fn nfce_com_recusa_de_varejo_sai_parcial_em_todo_dia() {
    let boa = nota_de_json(&nfce()).unwrap();
    let ms = previsao(&boa, dia("2026-10-03"), 90);
    assert!(ms.iter().any(|m| !m.parcial), "{ms:#?}");
    // com data de saida (705) a conferencia da NFC-e para nas regras de varejo: nada depois delas foi visto
    let mut v = nfce();
    v["saida"] = json!("2026-10-03T09:00:00-03:00");
    let ruim = nota_de_json(&v).unwrap();
    let ms = previsao(&ruim, dia("2026-10-03"), 90);
    assert!(!ms.is_empty());
    assert!(
        ms.iter().all(|m| m.parcial && m.resolvidas.is_empty()),
        "{ms:#?}"
    );
}

#[test]
fn nota_sem_mudanca_nao_e_afetada() {
    // o debito 06 da base segue aceito depois de 14/12
    let n = nota_de_json(&base()).unwrap();
    let ms = previsao(&n, dia("2026-12-08"), 3);
    assert!(ms.iter().all(|m| !m.afeta()), "{ms:#?}");
}

#[test]
fn orientacao_da_rejeicao_sem_tabela_vem_da_classe() {
    // 535 (total do frete) nao tem orientacao propria: vale a geral da rejeicao
    let o = orientar(
        "0535",
        "Rejeicao: Total do Frete difere do somatorio dos itens [nItem:2]",
    );
    assert_eq!(o.cstat, "535");
    assert_eq!(o.classe, Classe::Rejeitada);
    assert_eq!(o.item, Some(2));
    assert_eq!(o.passo, Passo::Corrigir);
    assert!(!o.mensagem.is_empty());
    assert!(o.o_que_houve.contains("número continua livre"), "{o:?}");
    assert!(!o.especifica && o.regra.is_empty() && o.campo.is_none());
    // o 778 tem orientacao propria, com o campo
    let o = orientar("778", "");
    assert_eq!((o.especifica, o.campo.as_deref()), (true, Some("NCM")));
}

#[test]
fn orientacao_especifica_de_processamento_e_denegacao() {
    let o = orientar("105", "");
    assert!(o.especifica);
    assert_eq!(o.passo, Passo::Aguardar);
    let o = orientar("301", "");
    assert_eq!((o.classe, o.passo), (Classe::Denegada, Passo::Encerrado));
    assert!(o.o_que_fazer.contains("Não reenvie"), "{o:?}");
    let o = orientar("109", "");
    assert_eq!(o.passo, Passo::Contingencia);
}

#[test]
fn codigo_desconhecido_manda_consultar() {
    let o = orientar("1555", "");
    assert_eq!(
        (o.classe, o.passo, o.especifica),
        (Classe::Desconhecida, Passo::Consultar, false)
    );
    assert!(o.mensagem.is_empty());
}

#[test]
fn todo_codigo_de_processamento_e_denegacao_tem_orientacao_propria() {
    let esp = especificos();
    for e in rustnf::nfe::cstat::todos() {
        if matches!(e.classe, Classe::Rejeitada) {
            continue;
        }
        assert!(
            esp.contains(&e.cstat.as_str()),
            "{} sem orientacao",
            e.cstat
        );
    }
}
