// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O NCM do item contra a tabela da NCM embutida: fora dela (ou fora da vigencia na data de emissao) a montagem AVISA
//! (rejeicao 778, NCM inexistente) e nao recusa, porque a tabela embutida envelhece.

use rustnf::nfe::montagem::{avisos, montar, nota_de_json, TipoAviso};
use serde_json::{json, Value};

/// Venda comum (`finNFe` 1), SP, item 5102, NCM 0901.21.00, emitida em 03/10/2026.
fn venda() -> Value {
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
    p
}

fn com_ncm(mut p: Value, ncm: &str) -> Value {
    p["itens"][0]["ncm"] = json!(ncm);
    p
}

fn do_ncm(p: &Value) -> Vec<String> {
    avisos(&nota_de_json(p).unwrap())
        .into_iter()
        .filter(|a| a.tipo == TipoAviso::NcmForaDaTabela)
        .map(|a| {
            assert_eq!(a.item, Some(1));
            assert_eq!(a.tipo.codigo(), "ncm_fora_da_tabela");
            a.mensagem
        })
        .collect()
}

#[test]
fn ncm_da_tabela_nao_avisa() {
    assert!(do_ncm(&venda()).is_empty());
    assert!(do_ncm(&com_ncm(venda(), "2203.00.00")).is_empty());
}

#[test]
fn ncm_fora_da_tabela_vira_aviso_778_e_nao_recusa() {
    let p = com_ncm(venda(), "12345678");
    let m = do_ncm(&p);
    assert_eq!(m.len(), 1, "{m:?}");
    assert!(
        m[0].contains("item 1: o NCM 1234.56.78 nao esta na tabela da NCM de 20/12/2026"),
        "{}",
        m[0]
    );
    assert!(m[0].contains("rejeicao 778"), "{}", m[0]);
    assert!(montar(&nota_de_json(&p).unwrap()).is_ok());
}

#[test]
fn ncm_desdobrado_que_saiu_da_tabela_vira_aviso() {
    // 9401.30.00 (assentos giratorios) foi desdobrado em 9401.31.00 e 9401.39.00 na NCM de 2022.
    assert_eq!(do_ncm(&com_ncm(venda(), "94013000")).len(), 1);
    assert!(do_ncm(&com_ncm(venda(), "94013900")).is_empty());
}

#[test]
fn ncm_antes_do_inicio_da_vigencia_vira_aviso() {
    // 3824.99.83 comeca em 01/11/2026 na tabela.
    let mut p = com_ncm(venda(), "38249983");
    p["emissao"] = json!("2026-10-31T10:00:00-03:00");
    let m = do_ncm(&p);
    assert_eq!(m.len(), 1, "{m:?}");
    assert!(m[0].contains("nao esta vigente em 2026-10-31"), "{}", m[0]);
    p["emissao"] = json!("2026-11-01T10:00:00-03:00");
    assert!(do_ncm(&p).is_empty());
}

#[test]
fn servico_e_genero_nao_passam_pela_tabela() {
    assert!(do_ncm(&com_ncm(venda(), "00")).is_empty());
    assert!(do_ncm(&com_ncm(venda(), "99")).is_empty());
}
