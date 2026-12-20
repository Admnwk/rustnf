// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tabela da NCM: os casos de `casos/ncm.json` (recorte do download oficial + 1 linha fabricada) e a tabela embutida
//! (`dados/ncm.json`, vigente em 20/12/2026).

use chrono::NaiveDate;
use rustnf::ncm::{self, Situacao, Tabela};
use serde_json::Value;

fn casos() -> Value {
    serde_json::from_str(include_str!("casos/ncm.json")).unwrap()
}

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn amostra(c: &Value) -> Tabela {
    Tabela::de_json(c["amostra"].to_string().as_bytes()).unwrap()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

#[test]
fn o_cabecalho_da_amostra() {
    let c = casos();
    let t = amostra(&c);
    let cab = &c["cabecalho"];
    assert_eq!(t.vigente_em(), Some(d(s(&cab[0]))));
    assert_eq!(t.ato(), s(&cab[1]));
    assert_eq!(t.len() as u64, cab[2].as_u64().unwrap());
}

#[test]
fn validar_os_casos() {
    let c = casos();
    let t = amostra(&c);
    let data = d(s(&c["data"]));
    for caso in c["validar"].as_array().unwrap() {
        let (entrada, esp) = (s(&caso[0]), &caso[1]);
        let r = t.validar(entrada, data);
        let visto = (
            r.ok(),
            r.situacao.codigo(),
            r.ncm.as_str(),
            r.descricao.as_str(),
            r.ressalva(),
        );
        let esperado = (
            esp[0].as_bool().unwrap(),
            s(&esp[1]),
            s(&esp[2]),
            s(&esp[3]),
            esp[4].as_bool().unwrap(),
        );
        assert_eq!(visto, esperado, "validar({entrada:?})");
    }
}

#[test]
fn formatar_limpar_e_arvore() {
    let c = casos();
    for caso in c["formatar"].as_array().unwrap() {
        assert_eq!(
            ncm::formatar(s(&caso[0])),
            s(&caso[1]),
            "formatar({})",
            caso[0]
        );
    }
    for caso in c["limpar"].as_array().unwrap() {
        assert_eq!(
            ncm::limpar_descricao(s(&caso[0])),
            s(&caso[1]),
            "limpar({})",
            caso[0]
        );
    }
    let t = amostra(&c);
    for caso in c["arvore"].as_array().unwrap() {
        assert_eq!(
            t.descricao_completa(s(&caso[0]), ncm::SEPARADOR),
            s(&caso[1]),
            "arvore({})",
            caso[0]
        );
    }
}

#[test]
fn buscar_os_casos() {
    let c = casos();
    let t = amostra(&c);
    let data = d(s(&c["data"]));
    for caso in c["buscar"].as_array().unwrap() {
        let achados: Vec<&str> = t
            .buscar(s(&caso[0]), ncm::LIMITE_BUSCA, data)
            .ncm
            .iter()
            .map(|n| n.codigo.as_str())
            .collect();
        let esperado: Vec<&str> = caso[1].as_array().unwrap().iter().map(s).collect();
        assert_eq!(achados, esperado, "buscar({})", caso[0]);
    }
}

#[test]
fn o_que_nao_e_a_tabela_e_recusado() {
    let c = casos();
    for caso in c["erros"].as_array().unwrap() {
        let r = Tabela::de_json(s(&caso[1]).as_bytes());
        assert_eq!(
            r.err().map(|e| e.codigo),
            Some(s(&caso[2])),
            "erro {}",
            caso[0]
        );
    }
}

#[test]
fn acento_antes_da_data_do_cabecalho_nao_derruba_a_leitura() {
    // A data e' procurada byte a byte; fatiar a string no meio de uma letra acentuada entraria em panico.
    let json = r#"{"Data_Ultima_Atualizacao_NCM": "Vigência é 15/10/2026", "Ato": "Resolução",
        "Nomenclaturas": [{"Codigo": "2203.00.00", "Descricao": "Cervejas de malte.",
        "Data_Inicio": "01/04/2022", "Data_Fim": "31/12/9999"}]}"#;
    let t = Tabela::de_json(json.as_bytes()).unwrap();
    assert_eq!(t.vigente_em(), Some(d("2026-10-15")));
    assert_eq!(t.obter("22030000").unwrap().inicio, Some(d("2022-04-01")));
}

fn uma_linha(inicio: &str, fim: &str) -> String {
    format!(
        r#"{{"Nomenclaturas": [{{"Codigo": "2203.00.00", "Descricao": "Cervejas de malte.",
        "Data_Inicio": "{inicio}", "Data_Fim": "{fim}"}}]}}"#
    )
}

#[test]
fn data_de_vigencia_ilegivel_recusa_a_tabela() {
    // Uma data de fim corrompida nao pode virar vigencia aberta: o NCM vencido passaria por vigente.
    for (inicio, fim) in [
        ("01/01/2020", "31/02/2020"),
        ("01/01/2020", "fim"),
        ("01/01/2020", "2020-12-31"),
        ("32/01/2020", "31/12/9999"),
        ("Início 01/04/2022", "31/12/9999"),
        ("01/01/2020", "99/99/9999"),
        ("01/01/2020", "31/02/9999"),
    ] {
        let e = Tabela::de_json(uma_linha(inicio, fim).as_bytes()).err();
        assert_eq!(
            e.as_ref().map(|e| e.codigo),
            Some("formato"),
            "{inicio} {fim}"
        );
        assert!(
            e.unwrap().detalhe.starts_with("22030000: Data_"),
            "{inicio} {fim}"
        );
    }
    // Vazio e ano 9999 sao "sem limite"; data valida vale.
    let t = Tabela::de_json(uma_linha("", "31/12/9999").as_bytes()).unwrap();
    let n = t.obter("22030000").unwrap();
    assert_eq!((n.inicio, n.fim), (None, None));
    let t = Tabela::de_json(uma_linha("01/01/2020", "31/12/2020").as_bytes()).unwrap();
    assert!(!t.obter("22030000").unwrap().vigente(d("2021-01-01")));
}

#[test]
fn a_busca_diz_quantos_casaram_alem_do_limite() {
    let t = ncm::tabela();
    let b = t.buscar("camiseta", 3, d("2026-12-20"));
    assert_eq!(b.ncm.len(), 3);
    assert!(b.total > 3 && b.cortada(), "{}", b.total);
    let todos = t.buscar("camiseta", b.total, d("2026-12-20"));
    assert_eq!((todos.ncm.len(), todos.cortada()), (b.total, false));
    assert_eq!(t.buscar("", 3, d("2026-12-20")).total, 0);
}

#[test]
fn a_tabela_embutida_e_a_de_20_12_2026() {
    let t = ncm::tabela();
    assert_eq!(t.len(), 15157);
    assert_eq!(t.folhas(), 10516);
    assert_eq!(t.vigente_em(), Some(d("2026-12-20")));
    assert_eq!(t.ato(), "Resolução Gecex nº 948/2026");
}

#[test]
fn a_tabela_embutida_valida_e_descreve() {
    let t = ncm::tabela();
    let hoje = d("2026-12-20");
    let r = t.validar("2203.00.00", hoje);
    assert_eq!(r.situacao, Situacao::Valido);
    assert!(
        r.descricao.ends_with("Cervejas de malte."),
        "{}",
        r.descricao
    );
    assert_eq!(t.validar("12345678", hoje).situacao, Situacao::Inexistente);
    // Codigo fora da tabela nao ganha a descricao dos niveis de cima: 2203.00.99 nao existe, o capitulo 22 sim.
    assert_eq!(t.descricao_completa("2203.00.99", ncm::SEPARADOR), "");
    assert_eq!(t.arvore("2203.00.99").len(), 1);
    // HTML e espaco nao separavel saem da descricao.
    let n = t.obter("8471.30.12").unwrap();
    assert!(
        n.descricao
            .starts_with("De peso inferior a 3,5 kg, com tela de área superior a 140 cm2"),
        "{}",
        n.descricao
    );
}

#[test]
fn o_leigo_acha_a_camiseta_de_algodao_pela_descricao() {
    let t = ncm::tabela();
    let achados: Vec<String> = t
        .buscar("camiseta algodão", ncm::LIMITE_BUSCA, d("2026-12-20"))
        .ncm
        .iter()
        .map(|n| n.formatado())
        .collect();
    assert!(achados.contains(&"6109.10.00".to_string()), "{achados:?}");
    // Sem acento e em maiusculas acha o mesmo.
    let de_novo: Vec<String> = t
        .buscar("CAMISETA ALGODAO", ncm::LIMITE_BUSCA, d("2026-12-20"))
        .ncm
        .iter()
        .map(|n| n.formatado())
        .collect();
    assert_eq!(achados, de_novo);
}
