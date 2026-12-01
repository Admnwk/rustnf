// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes do pedido por referencia: o cadastro completa o pedido e o que o pedido traz vale sobre ele.

use serde_json::json;

use super::referencias::{
    pedido_do_servico, resolver_nfe, resolver_nfse, resolver_para_conferir, tem_referencia,
    tem_referencia_nfe,
};
use super::{Cadastros, Cliente, Endereco, IbsCbsDoServico, Modo, Servico};
use crate::config::Emitente;
use crate::erro::Erro;
use crate::notas::Notas;
use crate::testes_comuns::PastaTemporaria;

/// Uma pasta com dois clientes parecidos ("Pao Quente" e "Pao Centro") e dois servicos.
fn pasta() -> PastaTemporaria {
    let pasta = PastaTemporaria::nova("cad-referencias");
    let cad = Cadastros::abrir(pasta.caminho()).unwrap();
    let c = cad.clientes();
    c.gravar(
        Cliente {
            apelido: "padaria".into(),
            documento: "11222333000181".into(),
            nome: "Padaria Pao Quente LTDA".into(),
            inscricao_municipal: "4455".into(),
            endereco: Some(Endereco {
                logradouro: "Rua A".into(),
                numero: "10".into(),
                bairro: "Centro".into(),
                cmun: "3550308".into(),
                cep: "01001000".into(),
                municipio: "Sao Paulo".into(),
                ..Endereco::default()
            }),
            email: "p@x.com.br".into(),
            ..Cliente::default()
        },
        Modo::Criar,
    )
    .unwrap();
    c.gravar(
        Cliente {
            apelido: "pao-centro".into(),
            documento: "52998224725".into(),
            nome: "Pao Centro".into(),
            ..Cliente::default()
        },
        Modo::Criar,
    )
    .unwrap();
    let s = cad.servicos();
    s.gravar(
        Servico {
            codigo: "consulta".into(),
            descricao: "Consulta de rotina".into(),
            ctribnac: "040101".into(),
            valor: "150.00".into(),
            aliquota: "2.5".into(),
            ibscbs: Some(IbsCbsDoServico {
                cind_op: "100301".into(),
                cst: "000".into(),
                cclass_trib: "000001".into(),
            }),
            ..Servico::default()
        },
        Modo::Criar,
    )
    .unwrap();
    s.gravar(
        Servico {
            codigo: "revisao".into(),
            descricao: "Revisao periodica".into(),
            ctribnac: "140101".into(),
            ..Servico::default()
        },
        Modo::Criar,
    )
    .unwrap();
    pasta
}

#[test]
fn cliente_e_servico_completam_tomador_e_servico() {
    let pasta = pasta();
    let mut p = json!({"cliente": "padaria", "servico": "consulta"});
    let u = resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap();
    assert_eq!(
        p,
        json!({
            "tomador": {
                "nome": "Padaria Pao Quente LTDA",
                "documento": "11222333000181",
                "im": "4455",
                "email": "p@x.com.br",
                "endereco": {"logradouro": "Rua A", "numero": "10", "bairro": "Centro", "cmun": "3550308", "cep": "01001000"}
            },
            "prestador": {"op_simples": 1},
            "servico": {"descricao": "Consulta de rotina", "ctribnac": "040101"},
            "valores": {"servico": "150.00", "municipal": {"aliquota": "2.5"}},
            "ibscbs": {"cind_op": "100301", "cst": "000", "cclass_trib": "000001"}
        })
    );
    // o que volta para quem pediu: o cliente com o documento mascarado, e o servico
    assert_eq!(
        u.cliente.unwrap(),
        json!({"apelido": "padaria", "nome": "Padaria Pao Quente LTDA", "documento": "11.***.***/****-81"})
    );
    assert_eq!(
        u.servico.unwrap(),
        json!({"codigo": "consulta", "descricao": "Consulta de rotina"})
    );
}

#[test]
fn o_campo_explicito_do_pedido_vence_o_cadastro() {
    let pasta = pasta();
    let mut p = json!({
        "cliente": "padaria",
        "servico": {"codigo": "consulta", "descricao": "Revisao de 10 mil km", "cnbs": "123456789"},
        "valores": {"servico": "99,90", "municipal": {"aliquota": "3"}},
        "ibscbs": {"cst": "200"}
    });
    resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap();
    assert_eq!(p["servico"]["descricao"], "Revisao de 10 mil km");
    assert_eq!(p["servico"]["ctribnac"], "040101");
    assert!(p["servico"].get("codigo").is_none());
    assert_eq!(p["valores"]["servico"], "99,90");
    assert_eq!(p["valores"]["municipal"]["aliquota"], "3");
    assert_eq!(p["ibscbs"]["cst"], "200");
    assert_eq!(p["ibscbs"]["cclass_trib"], "000001");
}

#[test]
fn so_servico_ou_so_cliente() {
    let pasta = pasta();
    // `servico` objeto sem `codigo` nao e' referencia: fica como o pedido o trouxe
    let mut p =
        json!({"cliente": "pao-centro", "servico": {"ctribnac": "999999", "descricao": "x"}});
    let u = resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap();
    assert!(u.servico.is_none());
    assert_eq!(p["servico"]["ctribnac"], "999999");
    assert_eq!(p["tomador"]["nome"], "Pao Centro");
    let mut p = json!({"servico": "revisao", "tomador": {"documento": "52998224725", "nome": "Quem quiser"}});
    let u = resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap();
    assert!(u.cliente.is_none());
    assert_eq!(p["tomador"]["nome"], "Quem quiser");
    assert_eq!(p["servico"]["ctribnac"], "140101");
}

#[test]
fn tomador_junto_de_cliente_e_recusado() {
    let pasta = pasta();
    let mut p = json!({"cliente": "padaria", "tomador": {"nome": "Outro"}});
    let e = resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap_err();
    assert!(
        e.mensagem()
            .starts_with("use cliente ou tomador, nao os dois"),
        "{e}"
    );
    // `tomador: null` nao conta
    let mut p = json!({"cliente": "padaria", "tomador": null});
    resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap();
    assert_eq!(p["tomador"]["documento"], "11222333000181");
}

#[test]
fn referencia_ambigua_ou_inexistente_recusa_sem_mexer_no_pedido() {
    let pasta = pasta();
    let original = json!({"cliente": "pao", "servico": "consulta"});
    let mut p = original.clone();
    let m = resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default())
        .unwrap_err()
        .mensagem();
    assert!(m.contains("casa com 2 cadastros"), "{m}");
    assert!(
        m.contains("padaria (Padaria Pao Quente LTDA, 11.***.***/****-81)"),
        "{m}"
    );
    assert!(m.contains("pao-centro (Pao Centro, 529.***.***-25)"), "{m}");
    assert!(!m.contains("11222333000181"), "{m}");
    assert_eq!(p, original);
    let mut p = json!({"cliente": "padaria", "servico": "naoexiste"});
    let e = resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap_err();
    assert!(matches!(&e, Erro::Entrada(m) if m.contains("servico 'naoexiste' nao cadastrado")));
    assert_eq!(p["cliente"], "padaria");
    let mut p = json!({"cliente": "Fulano"});
    let e = resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap_err();
    assert!(matches!(&e, Erro::Entrada(m) if m.contains("cliente 'Fulano' nao cadastrado")));
}

#[test]
fn referencia_que_nao_e_texto_e_recusada() {
    let pasta = pasta();
    for p in [
        json!({"cliente": 3}),
        json!({"cliente": ""}),
        json!({"cliente": {"apelido": "padaria"}}),
        json!({"servico": {"codigo": 7}}),
    ] {
        let mut p = p;
        let e = resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap_err();
        assert!(matches!(e, Erro::Entrada(_)), "{p}");
    }
}

#[test]
fn sem_pasta_de_notas_a_referencia_e_recusada_em_palavras() {
    let mut p = json!({"cliente": "padaria"});
    let m = resolver_nfse(&mut p, None, &Emitente::default())
        .unwrap_err()
        .mensagem();
    assert!(
        m.contains("configure a pasta de notas para usar cadastros"),
        "{m}"
    );
    let m = resolver_nfe(&mut json!({"cliente": "padaria"}), None, 55)
        .unwrap_err()
        .mensagem();
    assert!(
        m.contains("configure a pasta de notas para usar cadastros"),
        "{m}"
    );
}

#[test]
fn pedido_sem_referencia_fica_exatamente_como_esta() {
    let pasta = pasta();
    let original = json!({
        "servico": {"ctribnac": "140101", "descricao": "x"},
        "tomador": {"nome": "A", "documento": "52998224725"},
        "cliente": null
    });
    assert!(!tem_referencia(&original) && !tem_referencia_nfe(&original));
    let mut p = original.clone();
    let u = resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap();
    assert!(u.vazio());
    let mut esperado = original;
    esperado.as_object_mut().unwrap().remove("cliente");
    assert_eq!(p, esperado);
    // sem pasta tambem: nao ha o que recusar
    let mut p = json!({"servico": {"descricao": "x"}});
    assert!(resolver_nfse(&mut p, None, &Emitente::default())
        .unwrap()
        .vazio());
    let mut p = json!([1, 2]);
    assert!(resolver_nfse(&mut p, None, &Emitente::default())
        .unwrap()
        .vazio());
    assert!(tem_referencia(&json!({"servico": "x"})));
    assert!(tem_referencia(&json!({"servico": {"codigo": "x"}})));
    assert!(tem_referencia_nfe(&json!({"cliente": "x"})));
}

#[test]
fn o_arquivo_torto_recusa_o_pedido() {
    let pasta = pasta();
    std::fs::write(
        pasta.caminho().join("cadastros").join("clientes.json"),
        "torto",
    )
    .unwrap();
    let mut p = json!({"cliente": "padaria"});
    let e = resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap_err();
    assert!(e.mensagem().contains("ilegivel"));
}

#[test]
fn nfe_e_nfce_usam_o_cliente_como_destinatario() {
    let pasta = pasta();
    let mut p = json!({"cliente": "Padaria", "itens": []});
    let u = resolver_nfe(&mut p, Some(pasta.caminho()), 55).unwrap();
    assert_eq!(p["dest"]["documento"], "11222333000181");
    assert_eq!(p["dest"]["ind_ie_dest"], 9);
    assert_eq!(p["dest"]["endereco"]["cod_municipio"], "3550308");
    assert_eq!(p["dest"]["endereco"]["uf"], "SP");
    assert!(p.get("cliente").is_none() && p["itens"] == json!([]));
    assert_eq!(u.cliente.unwrap()["apelido"], "padaria");
    // consumidor da NFC-e
    let mut p = json!({"cliente": "52998224725"});
    resolver_nfe(&mut p, Some(pasta.caminho()), 65).unwrap();
    assert_eq!(
        p["dest"],
        json!({"documento": "52998224725", "nome": "Pao Centro", "ind_ie_dest": 9})
    );
}

#[test]
fn nfe_dest_junto_de_cliente_ambiguo_e_inexistente_recusam() {
    let pasta = pasta();
    let m = resolver_nfe(
        &mut json!({"cliente": "padaria", "dest": {"nome": "X"}}),
        Some(pasta.caminho()),
        55,
    )
    .unwrap_err()
    .mensagem();
    assert!(m.starts_with("use cliente ou dest, nao os dois"), "{m}");
    let m = resolver_nfe(&mut json!({"cliente": "pao"}), Some(pasta.caminho()), 65)
        .unwrap_err()
        .mensagem();
    assert!(m.contains("casa com 2 cadastros"), "{m}");
    let e = resolver_nfe(&mut json!({"cliente": "z"}), Some(pasta.caminho()), 65).unwrap_err();
    assert!(matches!(e, Erro::Entrada(_)));
    // sem `cliente` nada muda
    let mut p = json!({"dest": {"nome": "X"}});
    assert!(resolver_nfe(&mut p, None, 55).unwrap().vazio());
}

#[test]
fn cliente_do_exterior_so_na_nfse() {
    let pasta = pasta();
    let cad = Cadastros::abrir(pasta.caminho()).unwrap();
    cad.clientes()
        .gravar(
            Cliente {
                apelido: "fora".into(),
                nome: "Foreign Ltd".into(),
                nif: "AB123".into(),
                ..Cliente::default()
            },
            Modo::Criar,
        )
        .unwrap();
    let m = resolver_nfe(&mut json!({"cliente": "fora"}), Some(pasta.caminho()), 55)
        .unwrap_err()
        .mensagem();
    assert!(m.contains("exterior"), "{m}");
    let mut p = json!({"cliente": "fora"});
    resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap();
    assert_eq!(p["tomador"], json!({"nome": "Foreign Ltd", "nif": "AB123"}));
}

#[test]
fn conferir_completa_tambem_com_o_emitente_e_o_numero_provisorio() {
    let pasta = pasta();
    let emitente = Emitente {
        cnpj: "11222333000181".into(),
        nome: "OFICINA TESTE".into(),
        municipio: "3550308".into(),
        serie: "1".into(),
        ..Emitente::default()
    };
    let mut p = json!({"cliente": "padaria", "servico": "consulta"});
    let u = resolver_para_conferir(&mut p, Some(pasta.caminho()), &emitente).unwrap();
    assert!(!u.vazio());
    assert_eq!(p["prestador"]["documento"], "11222333000181");
    assert_eq!(p["cmun_emissor"], "3550308");
    assert_eq!(p["numero"], 1);
    // so' leu o numero: nao reservou
    assert_eq!(
        Notas::abrir(pasta.caminho())
            .unwrap()
            .proximo_numero("1")
            .unwrap(),
        1
    );
    // o numero do pedido vale
    let mut p = json!({"cliente": "padaria", "numero": 77});
    resolver_para_conferir(&mut p, Some(pasta.caminho()), &emitente).unwrap();
    assert_eq!(p["numero"], 77);
    // sem referencia, o pedido fica como esta (sem emitente)
    let mut p = json!({"servico": {"descricao": "x"}});
    resolver_para_conferir(&mut p, Some(pasta.caminho()), &emitente).unwrap();
    assert_eq!(p, json!({"servico": {"descricao": "x"}}));
}

#[test]
fn a_aliquota_do_cadastro_segue_a_regra_do_regime_do_emitente() {
    let pasta = pasta();
    // (op_simples, retencao do pedido, aliquota explicita do pedido, o que a DPS leva)
    let casos: [(u8, u8, Option<&str>, Option<&str>); 6] = [
        (2, 1, None, None),           // MEI: nunca
        (2, 2, None, None),           // MEI: nunca, nem com retencao
        (3, 1, None, None),           // ME/EPP sem retencao: nao vai
        (3, 2, None, Some("2.5")),    // ME/EPP com retencao: vai
        (1, 1, None, Some("2.5")),    // nao optante: vai
        (2, 1, Some("3"), Some("3")), // a do pedido vai como veio, mesmo onde a do cadastro nao iria
    ];
    for (op, retencao, explicita, esperada) in casos {
        let emitente = Emitente {
            op_simples: op,
            ..Emitente::default()
        };
        let mut municipal = json!({"retencao": retencao});
        if let Some(a) = explicita {
            municipal["aliquota"] = json!(a);
        }
        let mut p = json!({"servico": "consulta", "valores": {"municipal": municipal}});
        resolver_nfse(&mut p, Some(pasta.caminho()), &emitente).unwrap();
        assert_eq!(
            p["valores"]["municipal"]
                .get("aliquota")
                .and_then(|a| a.as_str()),
            esperada,
            "op_simples {op}, retencao {retencao}"
        );
        // sem `valores` no pedido o servico os cria (tem valor padrao) e a regra vale igual
        let mut p = json!({"servico": "consulta"});
        resolver_nfse(&mut p, Some(pasta.caminho()), &emitente).unwrap();
        assert_eq!(p["valores"]["servico"], "150.00");
    }
    // regime especial tambem tira a aliquota; tributacao que nao e' 1 tambem
    let mut p = json!({"servico": "consulta", "prestador": {"regime_especial": 1}});
    resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap();
    assert!(p["valores"]["municipal"].get("aliquota").is_none(), "{p}");
    let mut p = json!({"servico": "consulta", "valores": {"municipal": {"tributacao": 2}}});
    resolver_nfse(&mut p, Some(pasta.caminho()), &Emitente::default()).unwrap();
    assert!(p["valores"]["municipal"].get("aliquota").is_none(), "{p}");
}

#[test]
fn a_funcao_do_servico_e_o_resolver_dao_o_mesmo_pedido() {
    let pasta = pasta();
    let servicos = Cadastros::abrir(pasta.caminho()).unwrap().servicos();
    // cada regime e cada base de pedido: o que o resolver entrega para `"servico": "<codigo>"` e o que a funcao
    // publica entrega para o mesmo servico sobre a mesma base sao o mesmo pedido
    let emitentes = [
        Emitente::default(),
        Emitente {
            op_simples: 2,
            ..Emitente::default()
        },
        Emitente {
            op_simples: 3,
            aliquota_iss: "3".into(),
            ..Emitente::default()
        },
    ];
    let bases = [
        json!({}),
        json!({"valores": {"municipal": {"tributacao": 1, "retencao": 2}}}),
        json!({"valores": {"servico": "99.90", "municipal": {"retencao": 1}}, "servico": {"descricao": "Do pedido"}}),
        json!({"valores": {"municipal": {"tributacao": 4}}}),
    ];
    for codigo in ["consulta", "revisao"] {
        let servico = servicos.resolver(codigo).unwrap();
        for emitente in &emitentes {
            for base in &bases {
                let mut pelo_resolver = base.clone();
                pelo_resolver["servico"] = match base.get("servico") {
                    Some(o) => {
                        let mut o = o.clone();
                        o["codigo"] = json!(codigo);
                        o
                    }
                    None => json!(codigo),
                };
                resolver_nfse(&mut pelo_resolver, Some(pasta.caminho()), emitente).unwrap();
                let pela_funcao = pedido_do_servico(&servico, base, emitente);
                assert_eq!(pela_funcao, pelo_resolver, "{codigo} {emitente:?} {base}");
            }
        }
    }
}

#[test]
fn a_funcao_do_servico_nao_mexe_na_base_e_aceita_base_que_nao_e_objeto() {
    let servico = Servico {
        codigo: "x".into(),
        descricao: "Servico X".into(),
        ctribnac: "040101".into(),
        valor: "10.00".into(),
        ..Servico::default()
    };
    let base = json!({"valores": {"municipal": {"retencao": 2}}});
    let antes = base.clone();
    let p = pedido_do_servico(&servico, &base, &Emitente::default());
    assert_eq!(base, antes);
    assert_eq!(p["servico"]["descricao"], "Servico X");
    assert_eq!(p["valores"]["servico"], "10.00");
    let p = pedido_do_servico(&servico, &json!(null), &Emitente::default());
    assert_eq!(p["servico"]["ctribnac"], "040101");
}

#[test]
fn a_ordem_da_aliquota_e_pedido_depois_servico_depois_emitente() {
    let pasta = pasta();
    let emitente = Emitente {
        op_simples: 1,
        aliquota_iss: "3".into(),
        ..Emitente::default()
    };
    // o pedido traz `valores`: o padrao do emitente nao pode chegar antes da aliquota do servico cadastrado
    let mut p = json!({"servico": "consulta", "valores": {"municipal": {"retencao": 2}}});
    resolver_nfse(&mut p, Some(pasta.caminho()), &emitente).unwrap();
    assert_eq!(p["valores"]["municipal"]["aliquota"], "2.5", "{p}");
    // servico sem aliquota propria: vale o padrao do emitente
    let mut p = json!({"servico": "revisao", "valores": {"servico": "10.00", "municipal": {"retencao": 2}}});
    resolver_nfse(&mut p, Some(pasta.caminho()), &emitente).unwrap();
    assert_eq!(p["valores"]["municipal"]["aliquota"], "3", "{p}");
    // a do pedido vence as duas
    let mut p =
        json!({"servico": "consulta", "valores": {"municipal": {"retencao": 2, "aliquota": "4"}}});
    resolver_nfse(&mut p, Some(pasta.caminho()), &emitente).unwrap();
    assert_eq!(p["valores"]["municipal"]["aliquota"], "4", "{p}");
}
