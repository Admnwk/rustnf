// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A tabela da NCM baixada do portal por cima da embutida (`ncm::usar_mais_nova`): so' a mais nova troca, e a troca
//! vale para a busca, a validacao e o aviso da montagem. Arquivo de teste proprio: a troca e' do processo inteiro.

use chrono::NaiveDate;
use rustnf::ncm::{self, Tabela};
use rustnf::nfe::montagem::{avisos, nota_de_json, TipoAviso};
use serde_json::{json, Value};

/// O formato do download do Siscomex, com uma linha de 8 digitos (e a arvore dela) que a embutida nao tem.
fn baixada(vigente: &str) -> Tabela {
    let v = json!({
        "Data_Ultima_Atualizacao_NCM": vigente,
        "Ato": "Resolucao Gecex n 999/2027",
        "Nomenclaturas": [
            {"Codigo": "12", "Descricao": "Sementes de teste.", "Data_Inicio": "01/01/2020", "Data_Fim": "31/12/9999"},
            {"Codigo": "1234", "Descricao": "- Graos de teste.", "Data_Inicio": "01/01/2020", "Data_Fim": "31/12/9999"},
            {"Codigo": "1234.56.78", "Descricao": "-- Grao novo de teste", "Data_Inicio": "01/01/2020", "Data_Fim": "31/12/9999"},
            {"Codigo": "0901.21.00", "Descricao": "--- Cafe torrado de teste", "Data_Inicio": "01/01/2020", "Data_Fim": "31/12/9999"}
        ]
    });
    Tabela::de_json(v.to_string().as_bytes()).unwrap()
}

/// Venda comum (SP, item 5102) emitida em 03/10/2026, com o NCM `ncm` no item.
fn venda_com(ncm: &str) -> Value {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos");
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("nfe_montar_transp.json")).unwrap())
            .unwrap();
    let mut p = v["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["nome"] == "transp_completo_por_veiculo")
        .unwrap()["entrada"]
        .clone();
    p.as_object_mut().unwrap().remove("transp");
    p["itens"][0]["ncm"] = json!(ncm);
    p
}

fn avisos_do_ncm(p: &Value) -> Vec<String> {
    avisos(&nota_de_json(p).unwrap())
        .into_iter()
        .filter(|a| a.tipo == TipoAviso::NcmForaDaTabela)
        .map(|a| a.mensagem)
        .collect()
}

#[test]
fn so_a_mais_nova_vai_por_cima_e_vale_para_busca_validacao_e_montagem() {
    let hoje = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
    let embutida = ncm::embutida();
    assert!(std::ptr::eq(ncm::tabela(), embutida), "comeca na embutida");
    assert_eq!(avisos_do_ncm(&venda_com("12345678")).len(), 1);

    // mais velha e sem data: fica a embutida
    assert!(!ncm::usar_mais_nova(baixada("Vigente em 01/01/2020")));
    assert!(!ncm::usar_mais_nova(baixada("sem data nenhuma")));
    assert!(std::ptr::eq(ncm::tabela(), embutida));
    // a da mesma data da embutida tambem nao troca
    let mesma = embutida
        .vigente_em()
        .unwrap()
        .format("Vigente em %d/%m/%Y")
        .to_string();
    assert!(!ncm::usar_mais_nova(baixada(&mesma)));
    assert!(std::ptr::eq(ncm::tabela(), embutida));

    // a mais nova troca: busca, validacao e montagem passam a usa-la
    assert!(ncm::usar_mais_nova(baixada("Vigente em 01/03/2027")));
    let t = ncm::tabela();
    assert!(!std::ptr::eq(t, embutida));
    assert_eq!(t.vigente_em(), NaiveDate::from_ymd_opt(2027, 3, 1));
    assert_eq!(t.ato(), "Resolucao Gecex n 999/2027");
    assert!(t.validar("12345678", hoje).ok());
    assert_eq!(t.buscar("grao novo", 10, hoje).ncm.len(), 1);
    assert!(avisos_do_ncm(&venda_com("12345678")).is_empty());
    // o que a baixada nao tem passa a avisar, com a data dela
    let m = avisos_do_ncm(&venda_com("22030000"));
    assert_eq!(m.len(), 1, "{m:?}");
    assert!(m[0].contains("tabela da NCM de 01/03/2027"), "{}", m[0]);
    // a embutida segue a mesma
    assert!(embutida.obter("12345678").is_none());

    // depois da troca, a referencia vale contra a baixada: igual ou mais velha nao volta
    assert!(!ncm::usar_mais_nova(baixada("Vigente em 01/03/2027")));
    assert!(!ncm::usar_mais_nova(baixada("Vigente em 20/12/2026")));
    assert!(std::ptr::eq(ncm::tabela(), t));
    assert!(ncm::usar_mais_nova(baixada("Vigente em 02/03/2027")));
    assert_eq!(
        ncm::tabela().vigente_em(),
        NaiveDate::from_ymd_opt(2027, 3, 2)
    );
}
