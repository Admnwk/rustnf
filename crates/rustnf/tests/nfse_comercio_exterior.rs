// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O grupo `comExt` da DPS: quando a Sefin o exige (E0330 e E0331), os valores 0 que ela recusa (E0333, E0341, E0343, E0345) e a
//! declaracao que o `movTempBens` pede (E0352, E0354, E0356). Anexo I da Producao Restrita, de 20/10/2026 (leiaute de producao) e de
//! 10/12/2026 (1.02).

use chrono::NaiveDate;
use rustnf::nfse::{montar_no_dia, Dps, ErroNfse};
use serde_json::{json, Value};

/// A mesma nota nos dois leiautes: os campos que mudam de nome entre eles vao em `do_leiaute`.
const LEIAUTES: [&str; 2] = ["producao", "nt009"];

fn comext(leiaute: &str) -> Value {
    let mut c = json!({"modo": 1, "vinculo": 0, "moeda": "220", "mec_prestador": "01", "mec_tomador": "01",
                       "mov_temp_bens": 1, "mdic": 0});
    if leiaute == "producao" {
        c["valor_moeda"] = json!("200.00");
    }
    c
}

fn pedido(leiaute: &str) -> Value {
    json!({
        "leiaute": leiaute, "ambiente": 2, "emissao": "2026-12-15T10:00:00-03:00", "cmun_emissor": "3550308",
        "serie": "1", "numero": "1",
        "prestador": {"documento": "11222333000181", "op_simples": 2},
        "tomador": {"nome": "Client Inc", "nif": "US-998877",
                    "endereco": {"pais": "US", "cod_postal": "10001", "cidade": "New York", "estado": "NY",
                                 "logradouro": "5th Avenue", "numero": "1", "bairro": "Manhattan"}},
        "servico": {"ctribnac": "010101", "descricao": "Programa sob encomenda", "cnbs": "115021000",
                    "comercio_exterior": comext(leiaute)},
        "valores": {"servico": "1000.00", "municipal": {"tributacao": 3, "pais_resultado": "US", "retencao": 1}}
    })
}

fn monta(p: &Value) -> Result<String, ErroNfse> {
    let d: Dps = serde_json::from_value(p.clone()).unwrap();
    montar_no_dia(&d, NaiveDate::from_ymd_opt(2026, 12, 15).unwrap())
}

#[track_caller]
fn recusa(p: &Value, regra: &str, campo: &str) {
    let e = monta(p).expect_err(regra);
    assert!(e.mensagem.contains(regra), "esperava {regra}: {e}");
    assert_eq!(e.campo, format!("infDPS/serv/{campo}"), "{e}");
}

#[test]
fn a_exportacao_completa_sai_nos_dois_leiautes() {
    for l in LEIAUTES {
        let xml = monta(&pedido(l)).unwrap_or_else(|e| panic!("{l}: {e}"));
        assert!(
            xml.contains("<mecAFComexP>01</mecAFComexP><mecAFComexT>01</mecAFComexT><movTempBens>1</movTempBens>"),
            "{l}: {xml}"
        );
    }
}

#[test]
fn o_servico_com_o_exterior_sem_o_grupo_e_recusado_antes_do_envio() {
    for l in LEIAUTES {
        // o tomador de fora
        let mut p = pedido(l);
        p["servico"]["comercio_exterior"] = Value::Null;
        p["valores"]["municipal"] = json!({"tributacao": 1, "retencao": 1});
        recusa(&p, "E0330", "comExt");
        // o intermediario de fora
        let fora = p["tomador"].clone();
        p["tomador"] = json!({"documento": "52998224725", "nome": "Cliente"});
        p["intermediario"] = fora;
        recusa(&p, "E0330", "comExt");
        // a prestacao fora do pais
        p["intermediario"] = Value::Null;
        p["servico"]["pais_prestacao"] = json!("US");
        recusa(&p, "E0330", "comExt");
        // o ISSQN de exportacao, com todo mundo no Brasil
        p["servico"]["pais_prestacao"] = json!("");
        p["valores"]["municipal"] = json!({"tributacao": 3, "pais_resultado": "US", "retencao": 1});
        recusa(&p, "E0330", "comExt");
    }
}

#[test]
fn o_servico_no_brasil_segue_sem_o_grupo() {
    for l in LEIAUTES {
        let mut p = pedido(l);
        p["servico"]["comercio_exterior"] = Value::Null;
        p["tomador"] = json!({"documento": "52998224725", "nome": "Cliente"});
        p["valores"]["municipal"] = json!({"tributacao": 1, "retencao": 1});
        let xml = monta(&p).unwrap_or_else(|e| panic!("{l}: {e}"));
        assert!(!xml.contains("comExt"));
        // o pais Brasil tambem nao pede o grupo: a recusa e' a de sempre, porque no Brasil se informa o municipio
        for brasil in ["BR", "br"] {
            p["servico"]["pais_prestacao"] = json!(brasil);
            let e = monta(&p).expect_err(brasil);
            assert!(e.mensagem.contains("E0304"), "{l} {brasil}: {e}");
        }
    }
}

#[test]
fn a_importacao_emitida_pelo_tomador_pede_o_grupo() {
    for l in LEIAUTES {
        for quem in [2, 3] {
            let mut p = pedido(l);
            let fora = p["tomador"]["endereco"].clone();
            p["emitente"] = json!(quem);
            p["motivo_emissao_ti"] = json!(1);
            p["tomador"] = json!({"documento": "11222333000262", "nome": "Cliente"});
            p["intermediario"] = json!({"documento": "52998224725", "nome": "Intermediario"});
            p["prestador"] = json!({"nif": "US-998877", "nome": "Provider Inc", "endereco": fora, "op_simples": 1});
            p["servico"]["comercio_exterior"] = Value::Null;
            p["valores"]["municipal"] = json!({"tributacao": 1, "retencao": 1});
            recusa(&p, "E0331", "comExt");
        }
    }
}

#[test]
fn o_valor_zero_que_a_sefin_recusa_para_aqui_e_diz_o_que_informar() {
    for l in LEIAUTES {
        for (campo, zeros, regra, no_xml) in [
            ("modo", vec![json!(0)], "E0333", "mdPrestacao"),
            (
                "mec_prestador",
                vec![json!("00"), json!("0"), json!("")],
                "E0341",
                "mecAFComexP",
            ),
            (
                "mec_tomador",
                vec![json!("00"), json!("0"), json!("")],
                "E0343",
                "mecAFComexT",
            ),
            ("mov_temp_bens", vec![json!(0)], "E0345", "movTempBens"),
        ] {
            for zero in zeros {
                let mut p = pedido(l);
                p["servico"]["comercio_exterior"][campo] = zero;
                recusa(&p, regra, &format!("comExt/{no_xml}"));
            }
            // quem nao informa o campo cai na mesma recusa
            let mut p = pedido(l);
            p["servico"]["comercio_exterior"]
                .as_object_mut()
                .unwrap()
                .remove(campo);
            recusa(&p, regra, &format!("comExt/{no_xml}"));
        }
    }
}

#[test]
fn a_movimentacao_de_bens_pede_a_declaracao_dela_tambem_no_leiaute_de_producao() {
    let p = |bens: u8, di: &str, re: &str| {
        let mut p = pedido("producao");
        let c = &mut p["servico"]["comercio_exterior"];
        c["mov_temp_bens"] = json!(bens);
        c["num_di"] = json!(di);
        c["num_re"] = json!(re);
        p
    };
    recusa(&p(2, "", ""), "E0352", "comExt/nDI");
    recusa(&p(2, "", "123"), "E0352", "comExt/nDI");
    recusa(&p(1, "123", ""), "E0354", "comExt/nDI");
    recusa(&p(1, "", "123"), "E0354", "comExt/nDI");
    recusa(&p(3, "", ""), "E0356", "comExt/nRE");
    recusa(&p(3, "123", ""), "E0356", "comExt/nRE");
    assert!(monta(&p(2, "123", "")).unwrap().contains("<nDI>123</nDI>"));
    assert!(monta(&p(3, "", "123")).unwrap().contains("<nRE>123</nRE>"));
}
