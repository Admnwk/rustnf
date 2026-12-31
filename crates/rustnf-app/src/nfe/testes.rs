// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A emissao: o pedido completado pela configuracao e um teste por desfecho, com as regras de numeracao.

use serde_json::json;

use super::testes_comuns::*;
use super::{completar_pedido, emitir, Contexto};
use crate::disco::falha::{self, Defeito};
use crate::erro::Erro;
use crate::notas::nfe::Situacao;
use crate::notas::ErroNotas;
use crate::testes_comuns::PastaTemporaria;

#[test]
fn o_pedido_e_completado_com_o_emitente_a_uf_o_ambiente_e_o_numero_da_pasta() {
    let pasta = PastaTemporaria::nova("nfe-completar");
    let config = config(&pasta);
    let mut p = pedido();
    completar_pedido(&mut p, &config, Some(7), agora(), false).unwrap();
    assert_eq!(p["emit"]["documento"], "11222333000181");
    assert_eq!(p["emit"]["nome"], "LOJA DE TESTE LTDA");
    assert_eq!(p["emit"]["crt"], 1);
    assert_eq!(p["emit"]["ie"], "000180374400");
    assert_eq!(p["emit"]["endereco"]["uf"], "SP");
    assert_eq!(p["emit"]["endereco"]["cod_municipio"], "3550308");
    assert_eq!(p["cmun_fg"], "3550308");
    assert_eq!(p["tp_amb"], 2, "homologacao e' o padrao");
    assert_eq!(p["serie"], "1");
    assert_eq!(p["numero"], 7);
    assert_eq!(p["modelo"], 55);
    assert!(p["codigo"].as_u64().is_some(), "o cNF e' gerado");
    // o que o pedido traz vale
    assert_eq!(p["emissao"], "2026-10-03T09:00:00-03:00");
}

#[test]
fn o_pedido_vence_a_configuracao_e_a_data_ausente_sai_em_brasilia_com_a_folga() {
    let pasta = PastaTemporaria::nova("nfe-vence");
    let config = config(&pasta);
    let mut p = json!({"serie": 9, "numero": 12, "tp_amb": 1, "codigo": 12345670,
                       "emit": {"nome": "OUTRO NOME", "crt": 3}});
    completar_pedido(&mut p, &config, Some(99), agora(), false).unwrap();
    assert_eq!(p["serie"], 9);
    assert_eq!(p["numero"], 12);
    assert_eq!(p["tp_amb"], 1);
    assert_eq!(p["codigo"], 12345670);
    assert_eq!(p["emit"]["nome"], "OUTRO NOME");
    assert_eq!(p["emit"]["crt"], 3);
    // 12:00 UTC menos a folga de 60 s do [sefin], em horario de Brasilia
    assert_eq!(p["emissao"], "2026-10-03T08:59:00-03:00");
}

#[test]
fn o_simples_no_regime_regular_leva_o_tpregime_do_dia_da_opcao_em_diante() {
    let pasta = PastaTemporaria::nova("nfe-regular");
    let mut config = config(&pasta);
    config.nfe.ibscbs_regular_desde = "2027-01-01".into();
    let tp = |config: &crate::config::Config, p: serde_json::Value| {
        let mut p = p;
        completar_pedido(&mut p, config, Some(1), agora(), false).unwrap();
        p["emit"]["tp_regime_ibscbs"].clone()
    };
    let no_dia = |dia: &str, emit: serde_json::Value| {
        let mut p = pedido();
        p["emissao"] = json!(format!("{dia}T09:00:00-03:00"));
        p["emit"] = emit;
        p
    };
    assert_eq!(tp(&config, no_dia("2027-01-01", json!({}))), json!(1));
    assert_eq!(tp(&config, no_dia("2026-12-31", json!({}))), json!(null));
    // o CRT em texto e' o mesmo CRT, e o dia e' o do fuso da UF: 1h de 1o/1 em UTC ainda e' a vespera em SP
    assert_eq!(
        tp(&config, no_dia("2027-01-01", json!({"crt": "1"}))),
        json!(1)
    );
    let mut em_utc = no_dia("2027-01-01", json!({}));
    em_utc["emissao"] = json!("2027-01-01T01:00:00Z");
    assert_eq!(tp(&config, em_utc), json!(null));
    // o pedido manda: outro CRT, ou o campo dele
    assert_eq!(
        tp(&config, no_dia("2027-01-01", json!({"crt": 3}))),
        json!(null)
    );
    for crt in [1, 3] {
        let dele = json!({"crt": crt, "tp_regime_ibscbs": 2});
        assert_eq!(tp(&config, no_dia("2027-01-01", dele)), json!(2));
    }
    // a emissao que nao se le nao liga o regime
    for estragada in ["2027-99-99", "2027-01-01T09:00:00"] {
        let mut p = no_dia("2027-01-01", json!({}));
        p["emissao"] = json!(estragada);
        assert_eq!(tp(&config, p), json!(null), "{estragada}");
    }
    config.nfe.ibscbs_regular_desde.clear();
    assert_eq!(tp(&config, no_dia("2027-01-01", json!({}))), json!(null));
}

#[test]
fn contingencia_svc_poe_o_tpemis_da_uf_o_motivo_e_a_data_de_entrada() {
    let pasta = PastaTemporaria::nova("nfe-svc");
    let mut config = config(&pasta);
    config.nfe.contingencia = "svc".into();
    config.nfe.motivo_contingencia = "Falha de internet na matriz".into();
    let mut p = pedido();
    completar_pedido(&mut p, &config, Some(1), agora(), false).unwrap();
    // SP e' atendida pela SVC-AN (tpEmis 6)
    assert_eq!(p["tp_emis"], 6);
    assert_eq!(p["x_just"], "Falha de internet na matriz");
    assert_eq!(p["dh_cont"], p["emissao"]);
}

/// O endereco em texto era trocado calado pelo da configuracao, e a nota saia sem o que o pedido trazia.
#[test]
fn o_emitente_que_nao_e_objeto_e_recusado_e_o_vazio_se_completa() {
    let pasta = PastaTemporaria::nova("nfe-emit-forma");
    let config = config(&pasta);
    let completado = |emit: serde_json::Value| {
        let mut p = pedido();
        p["emit"] = emit;
        completar_pedido(&mut p, &config, Some(7), agora(), false).map(|()| p["emit"].clone())
    };
    for (emit, campo) in [
        (json!("x"), "emit"),
        (json!([]), "emit"),
        (json!({"endereco": "Rua X, 10"}), "endereco"),
    ] {
        match completado(emit.clone()) {
            Err(Erro::Entrada(t)) => assert!(t.starts_with(&format!("{campo}: ")), "{t}"),
            outro => panic!("{emit}: {outro:?}"),
        }
    }
    let certo = completado(json!({})).unwrap();
    for vazio in [
        json!(null),
        json!(""),
        json!({"endereco": null}),
        json!({"endereco": " "}),
    ] {
        assert_eq!(completado(vazio.clone()).unwrap(), certo, "{vazio}");
    }
}

#[test]
fn sem_dado_de_configuracao_o_erro_diz_onde_informar() {
    let pasta = PastaTemporaria::nova("nfe-faltas");
    let mut config = config(&pasta);
    config.nfe.uf = String::new();
    let erro = completar_pedido(&mut pedido(), &config, Some(1), agora(), false).unwrap_err();
    assert!(
        matches!(erro, Erro::Uso(ref m) if m.contains("[nfe].uf")),
        "{erro}"
    );
    let mut config = crate::nfe::testes_comuns::config(&pasta);
    config.nfe.crt = 0;
    let erro = completar_pedido(&mut pedido(), &config, Some(1), agora(), false).unwrap_err();
    assert!(
        matches!(erro, Erro::Uso(ref m) if m.contains("[nfe].crt")),
        "{erro}"
    );
}

#[tokio::test]
async fn autorizada_guarda_o_nfeproc_gasta_o_numero_e_manda_o_emitente_da_configuracao() {
    let c = Cenario::novo(
        "nfe-aut",
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    assert_eq!(e.situacao, Some(Situacao::Autorizada));
    assert_eq!((e.serie.as_str(), e.numero), ("1", 1));
    assert!(e.erro().is_none());
    assert!(e.frase().contains("guardada na pasta"), "{}", e.frase());
    let j = e.para_json();
    assert_eq!(j["status"], "autorizada");
    assert_eq!(j["protocolo"], NPROT);
    assert_eq!(j["guardada"], true);

    let r = c.notas.registro(&e.chave).unwrap();
    assert_eq!(r.situacao, Situacao::Autorizada);
    assert_eq!(r.protocolo, NPROT);
    assert_eq!(r.valor, "31.80");
    // em homologacao a biblioteca poe o texto do MOC no nome do destinatario
    assert_eq!(
        r.destinatario_nome,
        "NF-E EMITIDA EM AMBIENTE DE HOMOLOGACAO - SEM VALOR FISCAL"
    );
    let dir = c.pasta.caminho().join("notas/nfe/2026/10");
    assert!(dir.join(format!("{}-procNFe.xml", e.chave)).is_file());
    assert!(
        !dir.join(format!("{}-NFe.xml", e.chave)).exists(),
        "a copia assinada de antes sai quando o nfeProc entra"
    );
    assert!(c.notas.ler_xml(&e.chave).unwrap().contains("<nfeProc"));
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 2);

    // o que foi para a SEFAZ tem os dados da configuracao
    let corpo = &c.gravador.corpos()[0];
    for trecho in [
        "<CNPJ>11222333000181</CNPJ>",
        "<IE>000180374400</IE>",
        "<UF>SP</UF>",
        "<CRT>1</CRT>",
        "<tpAmb>2</tpAmb>",
    ] {
        assert!(corpo.contains(trecho), "faltou {trecho}");
    }
}

#[tokio::test]
async fn pedido_do_65_na_pasta_do_55_e_recusado_e_nao_toca_a_pasta() {
    let c = Cenario::novo("nfe-modelo65", vec![]);
    for modelo in [json!(65), json!("65")] {
        let mut p = pedido();
        p["modelo"] = modelo.clone();
        let erro = emitir(&c.ctx(), p, true).await.unwrap_err();
        assert!(
            matches!(&erro, Erro::Entrada(m) if m.contains("modelo 55") && m.contains("rustnf nfce")),
            "{modelo}: {erro:?}"
        );
    }
    assert!(c.notas.listar().unwrap().is_empty());
    assert_eq!(
        c.notas.proximo_numero(HOM, "1").unwrap(),
        1,
        "nada reservado"
    );
}

#[tokio::test]
async fn rejeitada_nao_gasta_o_numero_e_a_mesma_numeracao_serve_ao_pedido_corrigido() {
    let c = Cenario::novo(
        "nfe-rej",
        vec![(
            AUT,
            envio("225", "Rejeicao: Falha no Schema XML do lote de NFe", ""),
        )],
    );
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    assert_eq!(e.situacao, None, "a rejeitada sai da pasta");
    let erro = e.erro().unwrap();
    assert_eq!(erro.codigo_saida(), 3);
    assert!(e.frase().contains("continua livre"), "{}", e.frase());
    assert_eq!(e.para_json()["status"], "rejeitada");
    assert!(c.notas.listar().unwrap().is_empty());
    assert_eq!(
        c.notas.proximo_numero(HOM, "1").unwrap(),
        1,
        "rejeitada nao consome"
    );
    let dir = c.pasta.caminho().join("notas/nfe/2026/10");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nada ficou");

    // o mesmo numero, corrigido, e' autorizado
    c.roteiro(vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))]);
    let e2 = emitir(&c.ctx(), pedido(), true).await.unwrap();
    assert_eq!(e2.numero, 1);
    assert_eq!(e2.situacao, Some(Situacao::Autorizada));
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 2);
}

#[tokio::test]
async fn denegada_gasta_o_numero_e_e_recusa_de_regra() {
    let c = Cenario::novo(
        "nfe-den",
        vec![(
            AUT,
            envio(
                "302",
                "Uso Denegado: Irregularidade fiscal do destinatario",
                NPROT,
            ),
        )],
    );
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    assert_eq!(e.situacao, Some(Situacao::Denegada));
    assert_eq!(e.erro().unwrap().codigo_saida(), 3);
    assert_eq!(e.para_json()["status"], "denegada");
    assert_eq!(
        c.notas.proximo_numero(HOM, "1").unwrap(),
        2,
        "denegada gasta o numero"
    );
    assert_eq!(
        c.notas.registro(&e.chave).unwrap().situacao,
        Situacao::Denegada
    );
    assert!(c.notas.ler_xml(&e.chave).unwrap().contains("<nfeProc"));
}

#[tokio::test]
async fn numero_ja_autorizado_com_outra_chave_gasta_o_numero_sem_guardar_nota() {
    let c = Cenario::novo(
        "nfe-539",
        vec![(
            AUT,
            envio(
                "539",
                "Rejeicao: Duplicidade de NF-e com diferenca na Chave de Acesso",
                "",
            ),
        )],
    );
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    assert_eq!(e.situacao, None);
    assert_eq!(e.para_json()["status"], "numero_ja_usado");
    assert!(c.notas.listar().unwrap().is_empty());
    assert_eq!(
        c.notas.proximo_numero(HOM, "1").unwrap(),
        2,
        "a SEFAZ tem o numero 1"
    );
}

#[tokio::test]
async fn sem_resposta_a_nota_fica_pendente_na_pasta_e_o_numero_segue_reservado() {
    let c = Cenario::novo("nfe-pend", vec![(AUT, tempo()), (CON, tempo())]);
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    assert_eq!(e.situacao, Some(Situacao::Pendente));
    assert_eq!(e.erro().unwrap().codigo_saida(), 4);
    assert!(e.frase().contains("PENDENTE"), "{}", e.frase());
    assert!(e.para_json()["guardada"].as_bool().unwrap());
    let r = c.notas.registro(&e.chave).unwrap();
    assert_eq!(r.situacao, Situacao::Pendente);
    assert_eq!(r.desde, agora().timestamp());
    let dir = c.pasta.caminho().join("notas/nfe/2026/10");
    assert!(dir.join(format!("{}-NFe.xml", e.chave)).is_file());
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 2);
}

#[tokio::test]
async fn a_nfe_ja_esta_gravada_como_pendente_quando_a_rede_e_tocada() {
    // o transporte que, ao receber o envio, olha a pasta: a NF-e assinada e o indice ja tem de estar la
    let c = Cenario::novo("nfe-antes", vec![]);
    let raiz = c.pasta.caminho().join("notas/nfe");
    let confere = move |corpo: &str| {
        // o envio leva a chave no Id da NF-e; a consulta, no chNFe
        let chave = if corpo.contains("<enviNFe") {
            entre(corpo, "Id=\"NFe", "\"")
        } else {
            entre(corpo, "<chNFe>", "</chNFe>")
        }
        .to_string();
        assert_eq!(chave.len(), 44);
        let assinada = raiz.join(format!("2026/10/{chave}-NFe.xml"));
        assert!(assinada.is_file(), "a NF-e assinada nao estava na pasta");
        assert!(std::fs::read_to_string(assinada)
            .unwrap()
            .contains("<Signature"));
        let indice = std::fs::read_to_string(raiz.join("indice.json")).unwrap();
        assert!(
            indice.contains(&chave) && indice.contains("\"pendente\""),
            "{indice}"
        );
        tempo()
    };
    let confere2 = confere.clone();
    c.roteiro(vec![
        (AUT, Resp::Din(Box::new(confere))),
        (CON, Resp::Din(Box::new(confere2))),
    ]);
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    assert_eq!(e.situacao, Some(Situacao::Pendente));
}

#[tokio::test]
async fn numero_ja_gasto_ou_pendente_e_recusado_antes_da_rede() {
    let c = Cenario::novo(
        "nfe-ocupado",
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    emitir(&c.ctx(), pedido(), true).await.unwrap();
    let mut p = pedido();
    p["numero"] = json!(1);
    let erro = emitir(&c.ctx(), p, true).await.unwrap_err();
    assert_eq!(erro.codigo_saida(), 3);
    assert!(erro.to_string().contains("ja foi gasto"), "{erro}");
    assert_eq!(c.gravador.servicos(), vec![AUT], "nada foi enviado de novo");
}

#[tokio::test]
async fn pedido_que_a_conferencia_recusa_nao_gasta_numero_nem_vai_a_rede() {
    let c = Cenario::novo("nfe-confere", vec![]);
    let mut p = pedido();
    p["itens"][0]["ncm"] = json!("123");
    let erro = emitir(&c.ctx(), p, true).await.unwrap_err();
    assert_eq!(erro.codigo_saida(), 3, "{erro}");
    assert!(c.notas.listar().unwrap().is_empty());
    assert!(c.gravador.servicos().is_empty());
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 1);
}

#[tokio::test]
async fn campo_desconhecido_e_recusado_por_padrao_e_ignorado_com_aviso_quando_admitido() {
    let c = Cenario::novo(
        "nfe-desc",
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    let mut p = pedido();
    p["campo_inventado"] = json!("x");
    let erro = emitir(&c.ctx(), p.clone(), true).await.unwrap_err();
    assert_eq!(erro.codigo_saida(), 3);
    assert!(erro.to_string().contains("campo_inventado"), "{erro}");
    let e = emitir(&c.ctx(), p, false).await.unwrap();
    assert_eq!(e.desconhecidos, vec!["campo_inventado".to_string()]);
    assert_eq!(e.para_json()["campos_desconhecidos"][0], "campo_inventado");
}

#[tokio::test]
async fn sem_pasta_de_notas_a_emissao_recusa_em_vez_de_perder_a_chave() {
    let c = Cenario::novo("nfe-sem-pasta", vec![]);
    let ctx = Contexto::novo(&c.cliente, &c.certificado, &c.config, None).com_agora(agora());
    let erro = emitir(&ctx, pedido(), true).await.unwrap_err();
    assert!(
        matches!(erro, Erro::Uso(ref m) if m.contains("pasta de notas")),
        "{erro}"
    );
    assert!(c.gravador.servicos().is_empty());
}

#[tokio::test]
async fn aviso_da_montagem_volta_junto_e_nao_impede_a_nota() {
    // PIS/COFINS no regime cumulativo com CST 01 e aliquota que nao e' a do regime, so' no CRT 3
    let c = Cenario::com(
        "nfe-aviso",
        "",
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    let mut config = c.config.clone();
    config.nfe.crt = 3;
    config.nfe.regime_pis_cofins = "cumulativo".into();
    let ctx =
        Contexto::novo(&c.cliente, &c.certificado, &config, Some(&c.notas)).com_agora(agora());
    let mut p = pedido();
    p["itens"][0]["icms"] = json!({"codigo": "00", "orig": 0, "mod_bc": 3, "vbc": "31.80", "p_icms": "18", "v_icms": "5.72"});
    p["itens"][0]["pis"] =
        json!({"cst": "01", "vbc": "31.80", "aliquota": "1.65", "valor": "0.52"});
    p["itens"][0]["cofins"] =
        json!({"cst": "01", "vbc": "31.80", "aliquota": "7.60", "valor": "2.42"});
    let e = emitir(&ctx, p, true).await.unwrap();
    assert_eq!(e.situacao, Some(Situacao::Autorizada));
    assert!(
        e.avisos
            .iter()
            .any(|a| a.tipo.codigo() == "pis_cofins_regime"),
        "{:?}",
        e.avisos
    );
    assert_eq!(e.para_json()["avisos"][0]["codigo"], "pis_cofins_regime");
}

/// Sem `[nfe].ie` o emitente e' contribuinte exclusivo do IBS/CBS (NT 2026.007): o cliente da SEFAZ vai a SVRS.
#[test]
fn sem_ie_na_configuracao_liga_o_cliente_da_svrs() {
    let pasta = PastaTemporaria::nova("nfe-sem-ie-cliente");
    let mut c = config(&pasta);
    assert!(!super::config_sefaz(&c).unwrap().sem_ie);
    c.nfe.ie = String::new();
    assert!(super::config_sefaz(&c).unwrap().sem_ie);
}

/// Em producao, o endereco trocado tem de ser do governo, na NF-e e na NFC-e (que tem o ambiente dela).
#[test]
fn em_producao_a_nota_so_vai_a_endereco_do_governo() {
    let pasta = PastaTemporaria::nova("nfe-endereco-producao");
    let mut c = config(&pasta);
    c.nfe
        .urls
        .insert("consulta".into(), "http://127.0.0.1:4050/x".into());
    for (nfe, nfce) in [
        ("homologacao", "homologacao"),
        ("producao", "homologacao"),
        ("homologacao", "producao"),
    ] {
        c.nfe.ambiente = nfe.into();
        c.nfce.ambiente = nfce.into();
        for (ambiente, r) in [
            (nfe, super::config_sefaz(&c)),
            (nfce, super::config_sefaz(&c.como_nfce())),
        ] {
            assert_eq!(r.is_ok(), ambiente == "homologacao", "{nfe} {nfce}");
            if let Err(e) = r {
                assert_eq!(e.codigo_saida(), 2);
                let e = e.to_string();
                assert!(
                    e.contains("127.0.0.1:4050") && e.contains("[nfe.urls]"),
                    "{e}"
                );
            }
        }
    }
    c.nfe.ambiente = "producao".into();
    c.nfe.urls.insert(
        "consulta".into(),
        "https://nova.fazenda.sp.gov.br/ws/x.asmx".into(),
    );
    assert!(super::config_sefaz(&c).is_ok());
}

/// A1 vencido nao assina: a emissao recusa antes de montar, sem gravar a pendente nem gastar o numero (antes a nota ia
/// assinada a SEFAZ, que a recusava, e a pendente ficava na pasta).
#[tokio::test]
async fn certificado_vencido_recusa_antes_de_gravar_a_pendente() {
    use chrono::TimeZone;
    let c = Cenario::novo("nfe-a1-vencido", vec![]);
    let pfx = rustnf::assinatura::cert_a1::gerar_teste(
        "11222333000181",
        "LOJA DE TESTE",
        "teste",
        30,
        true,
        false,
        chrono::Utc.with_ymd_and_hms(2025, 1, 1, 0, 0, 0).unwrap(),
    )
    .unwrap();
    let vencido = rustnf::assinatura::cert_a1::carregar(&pfx, "teste").unwrap();
    let ctx = Contexto::novo(&c.cliente, &vencido, &c.config, Some(&c.notas)).com_agora(agora());
    let erro = emitir(&ctx, pedido(), true).await.unwrap_err();
    assert!(erro.to_string().contains("vencido"), "{erro}");
    assert!(c.gravador.servicos().is_empty());
    assert!(c.notas.listar().unwrap().is_empty());
}

/// A SEFAZ autorizou e a pasta nao gravou o resultado: a resposta tem de dizer que a nota SAIU, com a chave. Antes ela virava
/// um erro seco de pasta, e quem repetia a venda fazia a segunda nota.
#[tokio::test]
async fn a_autorizada_que_a_pasta_nao_grava_volta_com_a_chave_e_nao_como_erro() {
    let c = Cenario::novo("nfe-aut-sem-gravar", vec![]);
    let (resposta, presa) = e_a_pasta_nao_grava(
        envio("100", "Autorizado o uso da NF-e", NPROT),
        c.notas.pasta(),
    );
    c.roteiro(vec![(AUT, resposta)]);
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    drop(presa.lock().unwrap().take());
    assert!(e.erro().is_none(), "a nota foi autorizada");
    let j = e.para_json();
    assert_eq!(j["chave"], e.chave.as_str(), "{j}");
    assert_eq!(j["status"], "autorizada", "{j}");
    assert_eq!(j["situacao"], "pendente", "{j}");
    assert_eq!(j["guardada"], false, "{j}");
    let frase = j["frase"].as_str().unwrap();
    assert!(
        frase.contains("NAO emita outra") && frase.contains(&e.chave),
        "{frase}"
    );
    // a retomada, com a pasta livre, guarda a mesma nota
    c.roteiro(vec![(
        CON,
        consulta("100", "Autorizado o uso da NF-e", NPROT),
    )]);
    let ctx = c.ctx().com_agora(agora() + chrono::Duration::seconds(5));
    super::retomar(&ctx).await.unwrap();
    let lista = c.notas.listar().unwrap();
    assert_eq!(lista.len(), 1);
    assert_eq!(
        (lista[0].chave.as_str(), lista[0].situacao),
        (e.chave.as_str(), Situacao::Autorizada)
    );
}

/// A recusa que a pasta nao grava: a nota segue pendente, e a frase nao diz que o numero esta livre.
#[tokio::test]
async fn a_rejeitada_que_a_pasta_nao_grava_diz_que_segue_pendente() {
    let c = Cenario::novo("nfe-rej-sem-gravar", vec![]);
    let (resposta, presa) = e_a_pasta_nao_grava(
        envio("225", "Rejeicao: Falha no Schema XML do lote de NFe", ""),
        c.notas.pasta(),
    );
    c.roteiro(vec![(AUT, resposta)]);
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    drop(presa.lock().unwrap().take());
    assert!(e.erro().is_some());
    let frase = e.para_json()["frase"].as_str().unwrap().to_string();
    assert!(frase.contains("nao gravou a recusa"), "{frase}");
    assert_eq!(
        c.notas.registro(&e.chave).unwrap().situacao,
        Situacao::Pendente
    );
}

/// A SEFAZ denegou, e a pasta nao gravou: a resposta manda retomar e nao diz que guardou, na nota comum e na do EPEC.
#[tokio::test]
async fn a_denegada_que_a_pasta_nao_gravou_manda_retomar() {
    let mut sem_gravar = 0;
    for n in 1..400 {
        let c = Cenario::novo("nfe-denegada-sem-gravar-na-emissao", vec![]);
        c.roteiro(vec![(AUT, envio("302", "Uso Denegado", NPROT))]);
        falha::ligar(Defeito::SoLeitura, n);
        let r = emitir(&c.ctx(), pedido(), true).await;
        if falha::desligar().is_none() {
            break;
        }
        let Ok(mut e) = r else { continue };
        if c.notas.registro(&e.chave).unwrap().situacao == Situacao::Denegada {
            continue;
        }
        sem_gravar += 1;
        for s in [Situacao::Pendente, Situacao::Epec] {
            e.situacao = Some(s);
            let v = e.para_json();
            let frase = v["frase"].as_str().unwrap();
            assert!(frase.contains("nao gravou o resultado"), "{n}: {frase}");
            assert!(frase.contains("retome os pendentes"), "{n}: {frase}");
            assert_eq!(v["guardada"], json!(false), "{n}: {v}");
        }
    }
    assert!(sem_gravar > 0);
}

/// A SEFAZ tem a chave com outro conteudo: a nota fica na lista como ela esta la, e o XML daqui nao se entrega como o que vale,
/// nem depois de refazer o indice.
#[tokio::test]
async fn o_xml_que_a_sefaz_nao_autorizou_nao_passa_pelo_da_nota() {
    for (cstat, situacao) in [("100", Situacao::Autorizada), ("302", Situacao::Denegada)] {
        let c = Cenario::novo(&format!("nfe-outro-conteudo-{cstat}"), vec![]);
        let base = envio(cstat, "Resposta da SEFAZ", NPROT);
        c.roteiro(vec![(
            AUT,
            Resp::Din(Box::new(move |corpo| {
                let Resp::Din(f) = &base else { unreachable!() };
                let Resp::R(st, b) = f(corpo) else {
                    unreachable!()
                };
                let de = format!("<cStat>{cstat}<");
                let para = format!("<digVal>qZk+NkcGgWq6PiVxeFDCbJzQ2J0=</digVal>{de}");
                Resp::R(st, String::from_utf8(b).unwrap().replace(&de, &para).into())
            })),
        )]);
        let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
        let frase = e.para_json()["frase"].as_str().unwrap().to_string();
        assert_eq!(
            frase.contains("OUTRO conteudo") && frase.contains("portal da SEFAZ"),
            cstat == "100",
            "{frase}"
        );
        let confere = || {
            let r = c.notas.registro(&e.chave).unwrap();
            assert_eq!((r.situacao, r.outro_conteudo), (situacao, true));
            assert_eq!(c.notas.ler_xml(&e.chave), Err(ErroNotas::OutroConteudo));
            // o que foi enviado nao se perde
            assert!(c.notas.ler_assinada(&e.chave).unwrap().is_some());
        };
        confere();
        assert_eq!(e.para_json()["outro_conteudo"], json!(true));
        // a consulta sem o XML para comparar (o arquivo preso) nao tira a marca
        c.notas
            .concluir(&e.chave, situacao, None, NPROT, cstat)
            .unwrap();
        confere();
        // nem a consulta cujo protocolo vem sem o `digVal`: nao ha prova de que este XML e' o da nota
        if situacao == Situacao::Autorizada {
            c.roteiro(vec![(CON, consulta("100", "Autorizado", NPROT))]);
            let lida = super::consultar(&c.ctx(), &e.chave).await.unwrap();
            let v = lida.para_json();
            assert_eq!(v["outro_conteudo"], json!(true));
            assert!(v["frase"].as_str().unwrap().contains("OUTRO"), "{v}");
            confere();
            // o resumo vazio tambem nao prova
            for proc in ["<nfeProc/>", "<nfeProc><digVal></digVal></nfeProc>"] {
                c.notas
                    .concluir(&e.chave, situacao, Some(proc), NPROT, cstat)
                    .unwrap();
                confere();
            }
        }
        c.notas.reindexar().unwrap();
        confere();
        let destino = c.notas.pasta().join("saida");
        let r = c.notas.registro(&e.chave).unwrap();
        assert_eq!(
            c.notas.exportar(&[r], &destino).unwrap().sem_xml,
            std::slice::from_ref(&e.chave)
        );
        // sem indice nenhum, ela volta como pendente: a consulta da retomada a acerta
        for f in ["indice.json", "indice.anterior.json"] {
            std::fs::remove_file(c.notas.pasta().join(f)).unwrap();
        }
        c.notas.reindexar().unwrap();
        assert_eq!(
            c.notas.registro(&e.chave).unwrap().situacao,
            Situacao::Pendente
        );
    }
}
