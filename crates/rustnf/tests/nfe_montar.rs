// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Montagem da NF-e (modelo 55): `tests/casos/nfe_montar*.json`. Cada caso traz o pedido, o XML esperado, a chave, os
//! totais e a lista de rejeicoes do `conferir`; cada erro traz o campo (e a rejeicao, quando ha) que a montagem tem de
//! apontar. O XML esperado dos casos foi validado no XSD oficial da NF-e 4.00 (pacote PL_010h v1.03) fora do
//! repositorio.

use std::collections::BTreeMap;
use std::path::PathBuf;

use rustnf::nfe::montagem::{
    campos_conhecidos, campos_desconhecidos, conferir, montar, nota_de_json, nota_de_json_estrito,
};
use rustnf::nfe::{conferir as conferir_lida, ler};
use serde_json::{json, Value};

fn pasta_casos() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos")
}

/// Todos os arquivos `nfe_montar*.json`, em ordem.
fn arquivos() -> Vec<(String, Value)> {
    let mut v: Vec<(String, Value)> = std::fs::read_dir(pasta_casos())
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            n.starts_with("nfe_montar") && n.ends_with(".json")
        })
        .map(|p| {
            let nome = p.file_name().unwrap().to_string_lossy().to_string();
            let c: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
            (nome, c)
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

fn secao<'a>(c: &'a Value, nome: &str) -> &'a [Value] {
    c[nome].as_array().map_or(&[], Vec::as_slice)
}

fn lista(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect()
}

/// Os casos de janeiro e fevereiro de 2027 daqui sao os do inicio da cobranca da LC 214/2025 (1o/1/2027).
fn pela_lei(f: impl FnOnce()) {
    use rustnf::reforma::calendario::{com_inicio_fixo_em, INICIO_COBRANCA_LEI};
    com_inicio_fixo_em(INICIO_COBRANCA_LEI, f);
}

#[test]
fn os_casos_montam_o_xml_a_chave_e_os_totais_esperados() {
    pela_lei(|| {
        let mut n = 0;
        for (arq, c) in arquivos() {
            for caso in secao(&c, "casos") {
                let nome = format!("{arq}:{}", caso["nome"].as_str().unwrap());
                let nota = nota_de_json(&caso["entrada"]).unwrap_or_else(|e| panic!("{nome}: {e}"));
                let m = montar(&nota).unwrap_or_else(|e| panic!("{nome}: {e} [{}]", e.campo));
                assert_eq!(m.xml, caso["xml"].as_str().unwrap(), "{nome}: xml");
                assert_eq!(m.chave, caso["chave"].as_str().unwrap(), "{nome}: chave");
                let totais: BTreeMap<String, String> =
                    serde_json::from_value(caso["totais"].clone()).unwrap();
                assert_eq!(m.totais, totais, "{nome}: totais");
                assert_eq!(
                    conferir(&nota),
                    lista(&caso["conferir"]),
                    "{nome}: conferir"
                );
                if let Some(esperados) = caso.get("avisos") {
                    let obtidos: Vec<String> = m
                        .avisos
                        .iter()
                        .map(|a| {
                            let item = a.item.map_or("-".to_string(), |i| i.to_string());
                            format!("{}:{item}", a.tipo.codigo())
                        })
                        .collect();
                    assert_eq!(obtidos, lista(esperados), "{nome}: avisos");
                }
                n += 1;
            }
        }
        assert_eq!(n, 233);
    });
}

#[test]
fn as_regras_devolvem_a_lista_de_rejeicoes_esperada() {
    let mut n = 0;
    for (arq, c) in arquivos() {
        for caso in secao(&c, "regras") {
            let nome = format!("{arq}:{}", caso["nome"].as_str().unwrap());
            let nota = nota_de_json(&caso["entrada"]).unwrap_or_else(|e| panic!("{nome}: {e}"));
            assert_eq!(conferir(&nota), lista(&caso["conferir"]), "{nome}");
            n += 1;
        }
    }
    assert_eq!(n, 7);
}

#[test]
fn cada_erro_aponta_o_campo_e_a_rejeicao_esperados() {
    pela_lei(|| {
        let mut n = 0;
        for (arq, c) in arquivos() {
            for caso in secao(&c, "erros") {
                let nome = format!("{arq}:{}", caso["nome"].as_str().unwrap());
                let r = nota_de_json(&caso["entrada"]).and_then(|nota| montar(&nota));
                let Err(e) = r else {
                    panic!("{nome}: a montagem devia recusar");
                };
                assert_eq!(e.campo, caso["campo"].as_str().unwrap(), "{nome}: {e}");
                if let Some(regra) = caso["regra"].as_str() {
                    assert_eq!(e.regra, regra, "{nome}: {e}");
                }
                n += 1;
            }
        }
        assert_eq!(n, 380);
    });
}

/// C17-42 (NT 2026.007 v1.11): a NFC-e sem IE e' recusada "ate 2033" -- 31/12/2032 recusa (156); 03/01/2033 monta, e
/// com o ICMS (a N01-10 e' so' do modelo 55).
#[test]
fn nfce_sem_ie_so_a_partir_de_2033() {
    let c: Value = serde_json::from_str(
        &std::fs::read_to_string(pasta_casos().join("nfe_montar_sem_ie.json")).unwrap(),
    )
    .unwrap();
    let mut ent = secao(&c, "erros")
        .iter()
        .find(|e| e["nome"] == "nfce_sem_ie_156")
        .unwrap()["entrada"]
        .clone();
    ent["emissao"] = json!("2032-12-31T23:59:00-03:00");
    let r = nota_de_json(&ent).and_then(|n| montar(&n));
    assert_eq!(r.err().map(|e| e.regra), Some("156".to_string()));
    ent["emissao"] = json!("2033-01-03T10:00:00-03:00");
    let m = nota_de_json(&ent)
        .and_then(|n| montar(&n))
        .unwrap_or_else(|e| panic!("2033: {e}"));
    assert!(!m.xml.contains("<IE>") && m.xml.contains("<ICMS>"), "2033");
}

/// O XML montado volta pela leitura que ja existe: a chave, os itens, os totais e as partes conferem, e a conferencia
/// interna (chave x `ide`, totais x soma dos itens) nao acha divergencia.
#[test]
fn o_xml_montado_volta_pela_leitura() {
    pela_lei(|| {
        let mut n = 0;
        for (arq, c) in arquivos() {
            for caso in secao(&c, "casos") {
                let nome = format!("{arq}:{}", caso["nome"].as_str().unwrap());
                let nota = nota_de_json(&caso["entrada"]).unwrap();
                let m = montar(&nota).unwrap();
                let lida = ler(m.xml.as_bytes()).unwrap_or_else(|e| panic!("{nome}: {e}"));
                assert_eq!(lida.chave, m.chave, "{nome}");
                assert!(lida.chave_erro.is_none(), "{nome}: chave");
                assert_eq!(lida.itens.len(), nota.itens.len(), "{nome}: itens");
                assert_eq!(lida.emit.documento, nota.emit.documento, "{nome}: emit");
                assert_eq!(
                    lida.total.v("vNF").to_string(),
                    m.totais["vNF"],
                    "{nome}: vNF"
                );
                assert_eq!(lida.ide.numero as i64, nota.numero, "{nome}: nNF");
                assert_eq!(lida.versao, "4.00", "{nome}");
                // a unica divergencia que a leitura acusa e' o aviso da nota de homologacao
                let mut divergencias = conferir_lida(&lida);
                divergencias.retain(|d| !d.starts_with("nota de homologacao"));
                assert!(divergencias.is_empty(), "{nome}: {divergencias:?}");
                n += 1;
            }
        }
        assert_eq!(n, 233);
    });
}

fn pedido_basico() -> Value {
    json!({
        "modelo": 55, "serie": 1, "numero": 10, "emissao": "2026-10-03T09:00:00-03:00",
        "nat_op": "VENDA", "cmun_fg": "3550308", "codigo": 12345670,
        "emit": {"documento": "11222333000181", "nome": "LOJA DE TESTE LTDA", "crt": 1,
                 "ie": "000180374400",
                 "endereco": {"logradouro": "Rua das Flores", "numero": "100", "bairro": "Centro",
                              "cod_municipio": "3550308", "municipio": "Sao Paulo", "uf": "SP",
                              "cep": "01001000"}},
        "dest": {"documento": "52998224725", "nome": "CLIENTE TESTE", "ind_ie_dest": 9,
                 "endereco": {"logradouro": "Rua A", "numero": "1", "bairro": "Centro",
                              "cod_municipio": "3550308", "municipio": "Sao Paulo", "uf": "SP"}},
        "ind_final": 1, "ind_pres": 1,
        "itens": [{"codigo": "1", "descricao": "Cafe torrado 500g", "ncm": "09012100", "cfop": "5102",
                   "unidade": "UN", "quantidade": "2", "valor_unitario": "15.90",
                   "icms": {"codigo": "102"}, "pis": {"cst": "49"}, "cofins": {"cst": "49"}}],
        "pagamentos": [{"t_pag": "01", "valor": "31.80"}]
    })
}

/// Texto colado com o acento separado da letra (forma decomposta, NFD) sai como o composto: sem `?` no XML, com ou
/// sem `remover_acento`.
#[test]
fn acento_separado_da_letra_nao_vira_interrogacao() {
    for remover in [true, false] {
        let mut p = pedido_basico();
        p["remover_acento"] = json!(remover);
        p["itens"][0]["descricao"] = json!("PA\u{303}O DE QUEIJO DA CONCEIC\u{327}A\u{303}O");
        let xml = montar(&nota_de_json(&p).unwrap()).unwrap().xml;
        let esperado = if remover {
            "<xProd>PAO DE QUEIJO DA CONCEICAO</xProd>"
        } else {
            "<xProd>PÃO DE QUEIJO DA CONCEIÇÃO</xProd>"
        };
        assert!(xml.contains(esperado), "remover_acento {remover}: {xml}");
        assert!(!xml.contains('?'), "remover_acento {remover}");
    }
}

/// MOC 7.00, Anexo I, I05-10/I05-20: oito zeros nao e' NCM (778); o de servico e' "00".
#[test]
fn ncm_de_oito_zeros_e_recusado_antes_da_sefaz() {
    let mut p = pedido_basico();
    p["itens"][0]["ncm"] = json!("0000.00.00");
    let e = montar(&nota_de_json(&p).unwrap()).unwrap_err();
    assert_eq!(e.regra, "778", "{e:?}");
    assert!(e.to_string().contains("informa 00"), "{e}");
    p["itens"][0]["ncm"] = json!("09012100");
    assert!(montar(&nota_de_json(&p).unwrap()).is_ok());
}

#[test]
fn a_mesma_entrada_da_o_mesmo_xml() {
    let nota = nota_de_json(&pedido_basico()).unwrap();
    let a = montar(&nota).unwrap();
    let b = montar(&nota).unwrap();
    assert_eq!(a.xml, b.xml);
    assert_eq!(a.chave, b.chave);
    assert_eq!(&a.chave[35..43], "12345670");
}

#[test]
fn sem_cnf_no_pedido_a_montagem_recusa_em_vez_de_sortear() {
    let mut p = pedido_basico();
    p.as_object_mut().unwrap().remove("codigo");
    let e = montar(&nota_de_json(&p).unwrap()).unwrap_err();
    assert_eq!(e.campo, "cNF");
}

#[test]
fn o_ver_proc_padrao_e_o_da_biblioteca() {
    let m = montar(&nota_de_json(&pedido_basico()).unwrap()).unwrap();
    let esperado = format!("<verProc>rustnf {}</verProc>", env!("CARGO_PKG_VERSION"));
    assert!(m.xml.contains(&esperado), "{}", m.xml);
}

#[test]
fn modelo_desconhecido_e_recusado_com_erro_claro() {
    let mut p = pedido_basico();
    p["modelo"] = json!(59);
    let e = montar(&nota_de_json(&p).unwrap()).unwrap_err();
    assert_eq!(e.campo, "mod");
    assert!(e.mensagem.contains("55 (NF-e) ou 65 (NFC-e)"), "{e}");
    let lista = conferir(&nota_de_json(&p).unwrap());
    assert_eq!(lista.len(), 1);
    assert!(lista[0].starts_with("entrada: modelo 59"), "{lista:?}");
}

#[test]
fn campo_desconhecido_vira_aviso_e_no_modo_estrito_recusa() {
    let mut p = pedido_basico();
    p["itens"][0]["icms"]["cstt"] = json!("00");
    p["emitt"] = json!({});
    // o pedido ainda monta (o campo e' ignorado) e a lista de avisos aponta cada um
    assert!(montar(&nota_de_json(&p).unwrap()).is_ok());
    assert_eq!(
        campos_desconhecidos(&p),
        vec!["emitt".to_string(), "itens[1].icms.cstt".to_string()]
    );
    let e = nota_de_json_estrito(&p).unwrap_err();
    assert_eq!(e.campo, "emitt");
    assert!(e.mensagem.contains("itens[1].icms.cstt"), "{e}");
    assert!(nota_de_json_estrito(&pedido_basico()).is_ok());
}

/// A documentacao do pedido cita todo campo que o pedido conhece (e o esquema nao some campo sem a doc acompanhar).
#[test]
fn a_documentacao_do_pedido_cita_todo_campo_conhecido() {
    let doc = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/NFE_PEDIDO.md"),
    )
    .unwrap();
    let faltam: Vec<String> = campos_conhecidos()
        .into_iter()
        .filter(|c| !doc.contains(&format!("`{c}`")))
        .collect();
    assert!(faltam.is_empty(), "campos sem documentacao: {faltam:?}");
}

/// Simples Nacional sem regime regular (CRT 1, sem `tpRegimeIBSCBS`): pela tabela da secao 2.3 da NT 2026.005 o item vai
/// SEM `gIBSCBS` e COM `gTribSN` (`gIBSSN` e `gCBSSN`), mesmo que o CST exija o `gIBSCBS`.
#[test]
fn simples_sem_regime_regular_leva_gtribsn_e_nao_leva_gibscbs() {
    let mut p = pedido_basico();
    p["emissao"] = json!("2026-11-20T10:00:00-03:00");
    p["itens"][0]["c_ativ_sn"] = json!("01");
    p["itens"][0]["ibscbs"] = json!({
        "cst": "000", "cclass_trib": "000001", "vbc": "31.80", "data": "2026-11-20",
        "trib_sn": {"ibs": {"p": "0.50", "v": "0.16"}, "cbs": {"p": "1.20", "v": "0.38"}}
    });
    let m = montar(&nota_de_json(&p).unwrap()).unwrap();
    assert!(!m.xml.contains("<gIBSCBS>"), "{}", m.xml);
    assert!(m.xml.contains(
        "<IBSCBS><CST>000</CST><cClassTrib>000001</cClassTrib><gTribSN><gIBSSN><pIBSSN>0.5000</pIBSSN>\
         <vIBSSN>0.16</vIBSSN></gIBSSN><gCBSSN><pCBSSN>1.2000</pCBSSN><vCBSSN>0.38</vCBSSN></gCBSSN></gTribSN></IBSCBS>"
    ));
    assert!(m.xml.contains(
        "<IBSCBSTot><vBCIBSCBS>0.00</vBCIBSCBS><gTribSN><vIBSSN>0.16</vIBSSN><vCBSSN>0.38</vCBSSN></gTribSN></IBSCBSTot>"
    ));
    // mesmo emitente, mas com o regime regular (tpRegimeIBSCBS 1): o gIBSCBS volta e o gTribSN sai
    let mut regular = p.clone();
    regular["emit"]["tp_regime_ibscbs"] = json!(1);
    regular["itens"][0]["ibscbs"]
        .as_object_mut()
        .unwrap()
        .remove("trib_sn");
    let m2 = montar(&nota_de_json(&regular).unwrap()).unwrap();
    assert!(m2.xml.contains("<gIBSCBS>"));
    assert!(!m2.xml.contains("<gTribSN>"));
}

/// Quem monta o item pela API, sem a marca do Simples sem regime regular, nao consegue gerar o XML errado: a montagem
/// recusa o `gIBSCBS` nesse regime.
#[test]
fn a_montagem_recusa_o_gibscbs_no_simples_sem_regime_regular() {
    use rustnf::reforma::calculo::{ibscbs_do_item, EntradaItem, PValor, TribSn};
    let mut p = pedido_basico();
    p["emissao"] = json!("2026-11-20T10:00:00-03:00");
    let mut nota = nota_de_json(&p).unwrap();
    let e = EntradaItem {
        cst: "000".into(),
        cclass_trib: "000001".into(),
        vbc: "31.80".into(),
        data: "2026-11-20".into(),
        trib_sn: Some(TribSn {
            ibs: Some(PValor {
                p: Some("0.50".into()),
                v: Some("0.16".into()),
            }),
            cbs: Some(PValor {
                p: Some("1.20".into()),
                v: Some("0.38".into()),
            }),
        }),
        ..EntradaItem::default()
    };
    nota.itens[0].ibscbs = Some(ibscbs_do_item(&e).unwrap());
    let err = montar(&nota).unwrap_err();
    assert_eq!(err.campo, "gIBSCBS", "{err}");
}

/// NT 2026.005 v1.01: a tabela da secao 2.3 so' vale em producao a partir de 14/12/2026 (o `gTribSN` nem existe no
/// schema antes disso). Ate 13/12, em producao, o Simples sem regime regular (CRT 1) e o MEI (CRT 4) montam o item
/// como na NT 2025.002: `gIBSCBS` pelo CST, sem `gTribSN`. Em homologacao a tabela ja' vale.
#[test]
fn simples_em_producao_antes_de_14_12_monta_o_gibscbs_pelo_cst() {
    for crt in [1, 4] {
        let mut p = pedido_basico();
        p["tp_amb"] = json!(1);
        p["emit"]["crt"] = json!(crt);
        p["emissao"] = json!("2026-12-13T23:59:00-03:00");
        p["itens"][0]["ibscbs"] = json!({
            "cst": "000", "cclass_trib": "000001", "vbc": "31.80", "data": "2026-12-13"
        });
        let m = montar(&nota_de_json(&p).unwrap()).unwrap_or_else(|e| panic!("CRT {crt}: {e}"));
        assert!(m.xml.contains("<gIBSCBS>"), "CRT {crt}: {}", m.xml);
        assert!(!m.xml.contains("<gTribSN>"), "CRT {crt}");
        // 14/12 em producao (e antes disso em homologacao): a tabela vale e o item sem gTribSN e' recusado
        for (amb, dia) in [(1, "2026-12-14"), (2, "2026-12-13")] {
            let mut q = p.clone();
            q["tp_amb"] = json!(amb);
            q["emissao"] = json!(format!("{dia}T00:01:00-03:00"));
            q["itens"][0]["ibscbs"]["data"] = json!(dia);
            let r = nota_de_json(&q).and_then(|n| montar(&n));
            assert!(r.is_err(), "CRT {crt}, tpAmb {amb}, {dia}: montou");
        }
    }
}

/// P2 3.1 (varredura de 15/12): o vProd informado que difere de vUnCom x qCom em mais de R$ 0,01 e' recusado (MOC 7.0,
/// Anexo I, I11-10, rejeicao 629); ate' R$ 0,01 passa (nota *4). Antes ele ia para a nota como estava.
#[test]
fn a_saida_nao_vem_antes_da_emissao() {
    // P3 (varredura de 15/12): MOC 7.0 Anexo I, rejeicoes 506 e 505
    let mut p = pedido_basico();
    p["saida"] = json!("2026-10-03T14:00:00-03:00");
    assert!(montar(&nota_de_json(&p).unwrap()).is_ok());
    p["saida"] = json!("2026-10-02T14:00:00-03:00");
    let e = montar(&nota_de_json(&p).unwrap()).unwrap_err();
    assert_eq!((e.campo.as_str(), e.regra.as_str()), ("dhSaiEnt", "506"));
    // entrada (tpNF 0): so' os 30 dias antes da emissao
    p["tp_nf"] = json!(0);
    assert!(montar(&nota_de_json(&p).unwrap())
        .err()
        .is_none_or(|e| e.regra != "506"));
    p["saida"] = json!("2026-08-20T14:00:00-03:00");
    let e = montar(&nota_de_json(&p).unwrap()).unwrap_err();
    assert_eq!((e.campo.as_str(), e.regra.as_str()), ("dhSaiEnt", "505"));
}

#[test]
fn vprod_informado_confere_com_o_unitario_vezes_a_quantidade() {
    let mut p = pedido_basico();
    p["itens"][0]["valor_produto"] = json!("31.81");
    assert!(
        montar(&nota_de_json(&p).unwrap()).is_ok(),
        "R$ 0,01 de tolerancia"
    );
    p["itens"][0]["valor_produto"] = json!("31.90");
    let e = montar(&nota_de_json(&p).unwrap()).unwrap_err();
    assert_eq!(e.regra, "629", "{e:?}");
    // a unidade tributavel com outra conta: 630
    let mut p = pedido_basico();
    p["itens"][0]["quantidade_trib"] = json!("1");
    p["itens"][0]["valor_unitario_trib"] = json!("15.90");
    let e = montar(&nota_de_json(&p).unwrap()).unwrap_err();
    assert_eq!(e.regra, "630", "{e:?}");
}

/// Sim/nao do pedido com valor que nao e' `true`/`false` e' recusado pelo campo; antes virava o padrao calado
/// (`"remover_acento": "false"` tirava os acentos; `"partilha": 1` saia sem a partilha). O texto `"true"`/`"false"` vale.
#[test]
fn sim_nao_com_outro_valor_e_recusado_pelo_campo() {
    let mut p = pedido_basico();
    p["remover_acento"] = json!("false");
    p["itens"][0]["descricao"] = json!("P\u{c3}O");
    assert!(montar(&nota_de_json(&p).unwrap())
        .unwrap()
        .xml
        .contains("<xProd>P\u{c3}O</xProd>"));
    // o texto vale o mesmo que o booleano
    for k in ["partilha", "repasse"] {
        let lida = |b: Value| {
            let mut p = pedido_basico();
            p["itens"][0]["icms"][k] = b;
            format!("{:?}", nota_de_json(&p).unwrap())
        };
        assert_eq!(lida(json!("true")), lida(json!(true)), "{k}");
        assert_ne!(lida(json!("true")), lida(json!(false)), "{k}");
    }
    for ruim in [json!(0), json!("nao")] {
        let mut p = pedido_basico();
        p["remover_acento"] = ruim.clone();
        assert_eq!(
            nota_de_json(&p).unwrap_err().campo,
            "remover_acento",
            "{ruim}"
        );
        for k in ["partilha", "repasse"] {
            let mut p = pedido_basico();
            p["itens"][0]["icms"][k] = ruim.clone();
            assert_eq!(nota_de_json(&p).unwrap_err().campo, k, "{ruim}");
        }
    }
}

/// Revisao cega 16/12: o vProd negativo de 29 digitos saturava a conta em `i128::MIN` e o modulo estourava (parava o
/// programa tambem na versao de entrega, que liga `overflow-checks`). Agora e' recusado pelo campo.
#[test]
fn vprod_absurdo_e_recusado_sem_parar_o_programa() {
    for v in [
        "-99999999999999999999999999999",
        "99999999999999999999999999999",
        "-0.0000000000000000000000000001",
    ] {
        let mut p = pedido_basico();
        // 4 + 10 casas: a conta alinha o vProd por 10^14 e satura
        p["itens"][0]["quantidade"] = json!("1.0000");
        p["itens"][0]["valor_unitario"] = json!("1.0000000000");
        p["itens"][0]["valor_produto"] = json!(v);
        let r = std::panic::catch_unwind(|| nota_de_json(&p).and_then(|n| montar(&n)));
        let r = r.unwrap_or_else(|_| panic!("{v}: parou o programa"));
        assert!(r.is_err(), "{v}: montou");
    }
}

/// `1.000...0` e' 1: com 18 zeros depois da virgula, a multiplicacao passava do que cabe na conta e o produto de R$ 1000,00
/// saia por R$ 170,14, sem erro nem aviso.
#[test]
fn os_zeros_a_direita_nao_mudam_o_valor_da_nota() {
    for zeros in [0, 2, 10, 17, 18, 19, 24] {
        let z = "0".repeat(zeros);
        let ponto = if zeros == 0 { "" } else { "." };
        let mut p = pedido_basico();
        p["pagamentos"] = json!([{"t_pag": "01", "valor": "1000.00"}]);
        p["itens"][0]["quantidade"] = json!(format!("1{ponto}{z}"));
        p["itens"][0]["valor_unitario"] = json!(format!("1000{ponto}{z}"));
        let m = montar(&nota_de_json(&p).unwrap()).unwrap();
        assert!(
            m.xml.contains("<vProd>1000.00</vProd>") && m.xml.contains("<vNF>1000.00</vNF>"),
            "{zeros} zeros: {}",
            m.xml
        );
    }
}

/// O desconto maior que o item nao passa, ainda que outro item o compense no total (MOC 7.0, Anexo I, I17-10, rejeicao 483). Antes
/// a nota ia e a SEFAZ a recusava.
#[test]
fn o_desconto_nao_passa_do_valor_do_item() {
    let mut p = pedido_basico();
    let mut outro = p["itens"][0].clone();
    outro["codigo"] = json!("OUTRO");
    p["itens"].as_array_mut().unwrap().push(outro);
    let regra = |desconto: &str| {
        let mut p = p.clone();
        p["itens"][0]["desconto"] = json!(desconto);
        montar(&nota_de_json(&p).unwrap()).err().map(|e| e.regra)
    };
    assert_eq!(regra("31.81").as_deref(), Some("483"));
    // o item inteiro de brinde: essa regra nao o recusa
    assert_ne!(regra("31.80").as_deref(), Some("483"));
}
