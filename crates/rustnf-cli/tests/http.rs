// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! API HTTP em memoria (`tower::ServiceExt::oneshot`): cada rota, teto de corpo, tempo limite, rotas de emissao
//! ausentes sem a opcao, Bearer, envelope de erro e ausencia de CORS. Nada abre porta nem fala com a rede.

mod comum;

use std::time::Duration;

use axum::http::StatusCode;
use comum::*;
use rustnf::chave_dfe;
use rustnf_app::notas::Notas;
use rustnf_cli::http::{roteador, Config, Estado, Token};
use serde_json::{json, Value};

#[tokio::test]
async fn health_diz_se_a_emissao_esta_ligada() {
    let (st, _, corpo) = enviar(&app_leitura(), requisicao("GET", "/health", &[], vec![])).await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&corpo);
    assert_eq!(v["status"], "ok");
    assert_eq!(v["emissao"], false);
    let (_, _, corpo) = enviar(
        &app_emissao(Gravador::default()),
        requisicao("GET", "/health", &[], vec![]),
    )
    .await;
    assert_eq!(json_do_corpo(&corpo)["emissao"], true);
}

#[tokio::test]
async fn o_openapi_sai_sem_token_e_igual_com_e_sem_emissao() {
    let mut vistos = Vec::new();
    for app in [app_leitura(), app_emissao(Gravador::default())] {
        let (st, _, corpo) = enviar(&app, requisicao("GET", "/openapi.json", &[], vec![])).await;
        assert_eq!(st, StatusCode::OK);
        vistos.push(json_do_corpo(&corpo));
    }
    assert_eq!(vistos[0], vistos[1]);
    let v = &vistos[0];
    assert_eq!(v["openapi"], "3.1.0");
    assert_eq!(v["info"]["version"], env!("CARGO_PKG_VERSION"));
    let emitir = &v["paths"]["/nfe/emitir"]["post"];
    assert_eq!(emitir["operationId"], "emitir_nfe");
    assert!(emitir["responses"]["202"].is_object());
    // a referencia que aponta para o nada quebra o gerador de cliente
    let texto = v.to_string();
    for r in texto.split("\"$ref\":\"#").skip(1) {
        let alvo = r.split('"').next().unwrap_or_default();
        assert!(v.pointer(alvo).is_some(), "{alvo} nao existe");
    }
}

#[tokio::test]
async fn calcular_base_tributos_e_os_dois_juntos() {
    let app = app_leitura();
    let previa = casos("reforma_previa.json");
    let base = previa["bases"][0]["entrada"].clone();
    let (st, _, corpo) = enviar(&app, post_json("/calcular", &json!({"base": base}))).await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&corpo);
    assert_eq!(
        v["bases"]["regime_regular"],
        previa["bases"][0]["regime_regular"]
    );
    assert_eq!(v["recusado"], false);

    let tributos = previa["tributos"][0]["entrada"].clone();
    let (st, _, corpo) = enviar(&app, post_json("/calcular", &json!({"tributos": tributos}))).await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&corpo);
    assert_eq!(
        v["tributos"]["ibs"],
        previa["tributos"][0]["esperado"]["ibs"]
    );

    // os dois juntos, sem tributos.base: vale a base do regime regular calculada
    let (st, _, corpo) = enviar(
        &app,
        post_json(
            "/calcular",
            &json!({"base": base, "tributos": {"data": "2026-10-20", "cst": "000", "cclass_trib": "000001"}}),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    let v = json_do_corpo(&corpo);
    assert_eq!(v["tributos"]["base"], v["bases"]["regime_regular"]);
}

#[tokio::test]
async fn calcular_recusa_entrada_ruim() {
    let app = app_leitura();
    let (st, _, corpo) = enviar(&app, post_json("/calcular", &json!({}))).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(json_do_corpo(&corpo)["erro"]["codigo"], "entrada_invalida");
    let (st, _, _) = enviar(
        &app,
        post_json(
            "/calcular",
            &json!({"base": {"ano": 2026, "op_simples": 9}}),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _, corpo) = enviar(
        &app,
        post_json(
            "/calcular",
            &json!({"tributos": {"data": "2026-10-20", "cst": "000", "cclass_trib": "000001"}}),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(json_do_corpo(&corpo)["erro"]["campo"], "tributos.base");
}

#[tokio::test]
async fn dps_conferir_e_montar() {
    let app = app_leitura();
    let (st, _, corpo) = enviar(&app, post_json("/dps/conferir", &dps_valida())).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_do_corpo(&corpo), json!({"ok": true}));

    let (st, _, corpo) = enviar(&app, post_json("/dps/montar", &dps_valida())).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_do_corpo(&corpo)["xml"], xml_da_dps_valida());

    let (ruim, campo) = dps_recusada();
    let (st, _, corpo) = enviar(&app, post_json("/dps/conferir", &ruim)).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let v = json_do_corpo(&corpo);
    assert_eq!(v["erro"]["codigo"], "recusa");
    assert_eq!(v["erro"]["campo"], campo);
    let (st, _, _) = enviar(&app, post_json("/dps/montar", &ruim)).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn danfse_devolve_pdf() {
    let app = app_leitura();
    let req = requisicao(
        "POST",
        "/danfse?situacao=cancelada&canhoto=false",
        &[("content-type", "application/xml")],
        nfse_xml_para_danfse().into_bytes(),
    );
    let (st, cab, corpo) = enviar(&app, req).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cab["content-type"], "application/pdf");
    assert!(corpo.starts_with(b"%PDF-"));

    let (st, _, corpo) = enviar(
        &app,
        requisicao("POST", "/danfse", &[], b"<nao-e-nfse/>".to_vec()),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(json_do_corpo(&corpo)["erro"]["codigo"], "entrada_invalida");
    let (st, _, _) = enviar(
        &app,
        requisicao("POST", "/danfse?situacao=outra", &[], b"<x/>".to_vec()),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn corpo_acima_do_teto_e_413_com_envelope() {
    let config = Config {
        limite_corpo: 100,
        ..Config::default()
    };
    let app = app_leitura_com(config);
    let grande = vec![b' '; 500];
    let (st, _, corpo) = enviar(&app, requisicao("POST", "/calcular", &[], grande.clone())).await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(json_do_corpo(&corpo)["erro"]["codigo"], "corpo_grande");
    // com o Content-Length declarado, a recusa vem antes de ler o corpo
    let (st, _, _) = enviar(
        &app,
        requisicao("POST", "/calcular", &[("content-length", "500")], grande),
    )
    .await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn sem_a_opcao_as_rotas_de_emissao_nem_existem() {
    let app = app_leitura();
    let chave = chave();
    let auth = format!("Bearer {TOKEN}");
    for (metodo, rota) in [
        ("POST", "/emitir".to_string()),
        ("POST", "/cancelar".to_string()),
        ("GET", format!("/nfse/{chave}")),
        ("GET", format!("/dps/{ID_DPS}")),
        ("GET", format!("/nfse/{chave}/eventos/101103/1")),
        ("POST", "/eventos".to_string()),
        ("POST", "/notas/atualizar".to_string()),
    ] {
        for cab in [vec![], vec![("authorization", auth.as_str())]] {
            let (st, _, corpo) =
                enviar(&app, requisicao(metodo, &rota, &cab, b"{}".to_vec())).await;
            assert_eq!(st, StatusCode::NOT_FOUND, "{metodo} {rota}");
            assert_eq!(json_do_corpo(&corpo)["erro"]["codigo"], "nao_encontrada");
        }
    }
}

#[tokio::test]
async fn emissao_exige_bearer() {
    let app = app_emissao(Gravador::default());
    let chave = chave();
    let errado = "Bearer errado-errado-errado-errado-errado-errado";
    let rotas = [
        ("POST", "/emitir".to_string()),
        ("POST", "/cancelar".to_string()),
        ("GET", format!("/nfse/{chave}")),
        ("GET", format!("/dps/{ID_DPS}")),
        ("GET", format!("/nfse/{chave}/eventos/101103/1")),
        ("POST", "/eventos".to_string()),
        ("POST", "/notas/atualizar".to_string()),
    ];
    for (metodo, rota) in &rotas {
        let (st, cab, corpo) = enviar(&app, requisicao(metodo, rota, &[], b"{}".to_vec())).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "sem token: {rota}");
        assert_eq!(cab["www-authenticate"], "Bearer");
        assert_eq!(json_do_corpo(&corpo)["erro"]["codigo"], "nao_autorizado");
        let (st, _, _) = enviar(
            &app,
            requisicao(metodo, rota, &[("authorization", errado)], b"{}".to_vec()),
        )
        .await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "token errado: {rota}");
    }
}

#[tokio::test]
async fn emitir_consultar_e_cancelar_com_transporte_de_teste() {
    let ch = chave();
    let gravador = Gravador::novo(vec![
        ("POST", "/nfse".into(), autorizada(&ch)),
        ("GET", format!("/nfse/{ch}"), nota(&ch)),
        (
            "POST",
            "/eventos".into(),
            json_resp(
                201,
                json!({"eventoXmlGZipB64": rustnf::nfse::compactar("<evento/>")}),
            ),
        ),
    ]);
    let app = app_emissao(gravador.clone());

    let (st, _, corpo) = enviar(&app, post_json_token("/emitir", &dps_valida())).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    let v = json_do_corpo(&corpo);
    assert_eq!(v["status"], "autorizada");
    assert_eq!(v["chave"], ch);
    assert_eq!(v["nfse"]["numero"], "77");
    assert!(!String::from_utf8_lossy(&corpo).contains("Signature"));

    let auth = format!("Bearer {TOKEN}");
    let (st, _, corpo) = enviar(
        &app,
        requisicao(
            "GET",
            &format!("/nfse/{ch}"),
            &[("authorization", auth.as_str())],
            vec![],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&corpo);
    assert_eq!(v["chave"], ch);
    // a consulta pela chave confere o cancelamento (os quatro eventos que tiram a nota de valor; aqui todos 404)
    assert_eq!(v["cancelada"], false, "{v}");

    let (st, _, corpo) = enviar(
        &app,
        post_json_token(
            "/cancelar",
            &json!({"chave": ch, "motivo": "1", "justificativa": "Valor digitado errado na nota"}),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    assert_eq!(json_do_corpo(&corpo)["status"], "registrado");
    assert_eq!(gravador.chamadas().len(), 7, "{:?}", gravador.chamadas());
}

#[tokio::test]
async fn emitir_e_cancelar_usam_o_emitente_e_a_pasta_de_notas_da_configuracao() {
    let p = Pasta::nova();
    let pasta = p.caminho("notas");
    let notas = Notas::abrir(&pasta).unwrap();
    // a pasta ja tem as notas ate a 41: a proxima DPS e' a 42
    notas.confirmar_numero("1", 41).unwrap();
    let (ch, autorizada) = autorizada_completa(42);
    let gravador = Gravador::novo(vec![
        ("POST", "/nfse".into(), autorizada),
        ("POST", "/eventos".into(), evento_registrado()),
    ]);
    let app = app_emissao_com_pasta(gravador.clone(), &pasta);

    let (st, _, corpo) = enviar(&app, post_json_token("/emitir", &pedido_sem_emitente())).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    let v = json_do_corpo(&corpo);
    assert_eq!(v["status"], "autorizada", "{v}");
    assert_eq!(v["guardada"], true, "{v}");
    assert_eq!(v["numero_dps"], 42, "{v}");

    // o que foi enviado a Sefin tem os dados do emitente e o numero da pasta
    let xml = dps_enviada(&gravador, 0);
    for trecho in [
        "<CNPJ>11222333000181</CNPJ>",
        "<nDPS>42</nDPS>",
        "<cLocEmi>3550308</cLocEmi>",
        "<IM>123456</IM>",
    ] {
        assert!(xml.contains(trecho), "faltou {trecho} em {xml}");
    }

    // a nota ficou na pasta, e a numeracao avancou
    assert!(notas.ler_xml(&ch).is_ok());
    assert_eq!(notas.proximo_numero("1").unwrap(), 43);
    assert_eq!(notas.listar().unwrap()[0].situacao.texto(), "autorizada");

    // o cancelamento registrado marca a nota na pasta
    let (st, _, corpo) = enviar(
        &app,
        post_json_token(
            "/cancelar",
            &json!({"chave": ch, "motivo": "1", "justificativa": "Valor digitado errado na nota"}),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    assert_eq!(json_do_corpo(&corpo)["status"], "registrado");
    assert_eq!(notas.listar().unwrap()[0].situacao.texto(), "cancelada");
}

#[tokio::test]
async fn duas_emissoes_ao_mesmo_tempo_nao_pegam_o_mesmo_numero() {
    let p = Pasta::nova();
    let pasta = p.caminho("notas");
    let notas = Notas::abrir(&pasta).unwrap();
    notas.confirmar_numero("1", 41).unwrap();
    let (_, r1) = autorizada_completa(42);
    let (_, r2) = autorizada_completa(43);
    let gravador = Gravador::novo(vec![
        ("POST", "/nfse".into(), r1),
        ("POST", "/nfse".into(), r2),
    ])
    .com_atraso(Duration::from_millis(50));
    let app = app_emissao_com_pasta(gravador.clone(), &pasta);

    let (a, b) = tokio::join!(
        enviar(&app, post_json_token("/emitir", &pedido_sem_emitente())),
        enviar(&app, post_json_token("/emitir", &pedido_sem_emitente())),
    );
    let mut numeros = Vec::new();
    for (st, _, corpo) in [a, b] {
        assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
        numeros.push(json_do_corpo(&corpo)["numero_dps"].as_u64().unwrap());
    }
    numeros.sort_unstable();
    assert_eq!(numeros, [42, 43]);
    assert!(dps_enviada(&gravador, 0).contains("<nDPS>42</nDPS>"));
    assert!(dps_enviada(&gravador, 1).contains("<nDPS>43</nDPS>"));
    assert_eq!(notas.proximo_numero("1").unwrap(), 44);
}

#[tokio::test]
async fn sem_emitente_e_sem_pasta_o_emitir_segue_como_era() {
    // servidor sem `[emitente]` e sem pasta de notas: o pedido completo emite e a resposta nao fala em pasta
    let ch = chave();
    let app = app_emissao(Gravador::novo(vec![(
        "POST",
        "/nfse".into(),
        autorizada(&ch),
    )]));
    let (st, _, corpo) = enviar(&app, post_json_token("/emitir", &dps_valida())).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    let v = json_do_corpo(&corpo);
    assert!(
        v.get("guardada").is_none() && v.get("numero_dps").is_none(),
        "{v}"
    );

    // e o pedido sem numero continua recusado pela montagem, sem chegar a rede
    let gravador = Gravador::default();
    let app = app_emissao(gravador.clone());
    let mut pedido = dps_valida();
    pedido.as_object_mut().unwrap().remove("numero");
    let (st, _, _) = enviar(&app, post_json_token("/emitir", &pedido)).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(gravador.chamadas().is_empty());
}

/// O pedido valido com um campo de nome errado na raiz e outro dentro de `valores`.
fn pedido_com_nome_errado() -> Value {
    let mut v = dps_valida();
    v["descontos"] = json!("10.00");
    v["valores"]["desconto_incondicional"] = json!("5.00");
    v
}

#[tokio::test]
async fn campo_desconhecido_volta_na_resposta_e_e_recusado_com_estrito() {
    let app = app_leitura();
    let pedido = pedido_com_nome_errado();
    let esperado = json!(["descontos", "valores.desconto_incondicional"]);

    let (st, _, corpo) = enviar(&app, post_json("/dps/conferir", &pedido)).await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&corpo);
    assert_eq!(v["ok"], true);
    assert_eq!(v["campos_desconhecidos"], esperado);
    let (st, _, corpo) = enviar(&app, post_json("/dps/montar", &pedido)).await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&corpo);
    assert_eq!(v["xml"], xml_da_dps_valida());
    assert_eq!(v["campos_desconhecidos"], esperado);

    // pedido limpo: a resposta e' a de sempre
    let (_, _, corpo) = enviar(&app, post_json("/dps/conferir", &dps_valida())).await;
    assert_eq!(json_do_corpo(&corpo), json!({"ok": true}));

    // ?estrito=true: 422 com o campo
    for rota in ["/dps/conferir?estrito=true", "/dps/montar?estrito=true"] {
        let (st, _, corpo) = enviar(&app, post_json(rota, &pedido)).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{rota}");
        assert_eq!(
            json_do_corpo(&corpo)["erro"]["campo"],
            "descontos",
            "{rota}"
        );
    }
    let (st, _, _) = enviar(&app, post_json("/dps/conferir?estrito=true", &dps_valida())).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _, _) = enviar(&app, post_json("/dps/conferir?estrito=talvez", &pedido)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn emitir_recusa_o_campo_desconhecido_e_com_estrito_false_emite_e_avisa() {
    let ch = chave();
    let gravador = Gravador::novo(vec![("POST", "/nfse".into(), autorizada(&ch))]);
    let app = app_emissao(gravador.clone());
    let pedido = pedido_com_nome_errado();

    // por padrao (e com ?estrito=true): 422 e nada sai para a rede
    for rota in ["/emitir", "/emitir?estrito=true"] {
        let (st, _, corpo) = enviar(&app, post_json_token(rota, &pedido)).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{rota}");
        assert_eq!(json_do_corpo(&corpo)["erro"]["campo"], "descontos");
    }
    assert!(gravador.chamadas().is_empty());

    // com ?estrito=false: emite, e a resposta diz o que foi ignorado
    let (st, _, corpo) = enviar(&app, post_json_token("/emitir?estrito=false", &pedido)).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    let v = json_do_corpo(&corpo);
    assert_eq!(v["status"], "autorizada");
    assert_eq!(
        v["campos_desconhecidos"],
        json!(["descontos", "valores.desconto_incondicional"])
    );
}

#[tokio::test]
async fn calcular_usa_as_aliquotas_da_configuracao() {
    let pedido = json!({"tributos": {"data": "2027-06-01", "cst": "000", "cclass_trib": "000001", "base": "100.00"}});
    // sem aliquotas na configuracao, a previa de 2027 usa a CBS embutida (Res. SF 61/2026: 10,5 - 0,1 = 10,4)
    let (st, _, corpo) = enviar(&app_leitura(), post_json("/calcular", &pedido)).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    assert_eq!(
        json_do_corpo(&corpo)["tributos"]["cbs"]["aliquota"],
        "10.40"
    );
    // 2028 ainda sem numero publicado: sem a configuracao recusa; com a do exemplo (cbs_referencia 8,8), 8,8 - 0,1 = 8,7
    let pedido = json!({"tributos": {"data": "2028-06-01", "cst": "000", "cclass_trib": "000001", "base": "100.00"}});
    let (st, _, _) = enviar(&app_leitura(), post_json("/calcular", &pedido)).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let (st, _, corpo) = enviar(
        &app_leitura_com_aliquotas(),
        post_json("/calcular", &pedido),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    assert_eq!(json_do_corpo(&corpo)["tributos"]["cbs"]["aliquota"], "8.70");
}

#[tokio::test]
async fn recusa_de_regra_nao_chega_a_sefin() {
    let gravador = Gravador::default();
    let app = app_emissao(gravador.clone());
    let (ruim, campo) = dps_recusada();
    let (st, _, corpo) = enviar(&app, post_json_token("/emitir", &ruim)).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(json_do_corpo(&corpo)["erro"]["campo"], campo);
    assert!(gravador.chamadas().is_empty());
}

#[tokio::test]
async fn rejeicao_da_sefin_vira_422_sem_xml_assinado() {
    let gravador = Gravador::novo(vec![(
        "POST",
        "/nfse".into(),
        json_resp(
            400,
            json!({"erros": [{"codigo": "E0310", "descricao": "cTribNac"}]}),
        ),
    )]);
    let app = app_emissao(gravador);
    let (st, _, corpo) = enviar(&app, post_json_token("/emitir", &dps_valida())).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let texto = String::from_utf8_lossy(&corpo).to_string();
    assert!(texto.contains("E0310"), "{texto}");
    assert!(
        !texto.contains("Signature") && !texto.contains("<DPS"),
        "{texto}"
    );
}

#[tokio::test]
async fn falha_de_rede_vira_502_e_nao_encontrada_404() {
    let gravador = Gravador::novo(vec![(
        "POST",
        "/nfse".into(),
        Resp::F(rustnf::nfse::sefin::FalhaRede::Rede("sem conexao".into())),
    )]);
    let app = app_emissao(gravador);
    let (st, _, corpo) = enviar(&app, post_json_token("/emitir", &dps_valida())).await;
    assert!(st == StatusCode::BAD_GATEWAY, "{st}");
    assert_eq!(json_do_corpo(&corpo)["erro"]["codigo"], "sefin");

    let auth = format!("Bearer {TOKEN}");
    let (st, _, _) = enviar(
        &app,
        requisicao(
            "GET",
            &format!("/nfse/{}", chave()),
            &[("authorization", auth.as_str())],
            vec![],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn tempo_limite_vira_504() {
    // o envio cai na rede: o cliente consulta a DPS em seguida (uma 2a chamada), o que so' acontece se a emissao seguiu
    let gravador = Gravador::novo(vec![(
        "POST",
        "/nfse".into(),
        Resp::F(rustnf::nfse::sefin::FalhaRede::Rede("caiu".into())),
    )])
    .com_atraso(Duration::from_millis(400));
    let config = Config {
        tempo_limite: Duration::from_millis(50),
        ..Config::default()
    };
    let espia = gravador.clone();
    let app = app_emissao_com(gravador, config);
    let (st, _, corpo) = enviar(&app, post_json_token("/emitir", &dps_valida())).await;
    assert_eq!(st, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(json_do_corpo(&corpo)["erro"]["codigo"], "tempo_esgotado");
    // a resposta saiu, mas a emissao NAO foi cortada no meio: ela segue ate' o fim (aqui, o envio cai e o cliente vai
    // consultar a DPS). Antes, o tempo limite derrubava a emissao com a nota pendente e o numero gasto.
    let antes = espia.chamadas().len();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(
        espia.chamadas().len() > antes,
        "a emissao parou no tempo limite: {:?}",
        espia.chamadas()
    );
}

/// O pedido que estourou o tempo limite ESPERANDO a vez na fila (atras de uma emissao lenta) recebe o 504 e nunca chega a
/// Sefin depois: quem repete o pedido nao emite duas notas.
#[tokio::test]
async fn quem_estoura_o_tempo_na_fila_nao_emite_depois() {
    let gravador = Gravador::default().com_atraso(Duration::from_millis(600));
    let espia = gravador.clone();
    let config = Config {
        tempo_limite: Duration::from_millis(300),
        ..Config::default()
    };
    let app = app_emissao_com(gravador, config);
    let (a, b) = tokio::join!(
        enviar(&app, post_json_token("/emitir", &dps_valida())),
        async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            enviar(&app, post_json_token("/emitir", &dps_valida())).await
        }
    );
    assert_eq!(a.0, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(b.0, StatusCode::GATEWAY_TIMEOUT);
    tokio::time::sleep(Duration::from_millis(2000)).await;
    let envios = espia
        .chamadas()
        .iter()
        .filter(|(m, u)| m == "POST" && u.contains("/nfse"))
        .count();
    assert_eq!(envios, 1, "{:?}", espia.chamadas());
}

#[tokio::test]
async fn nunca_ha_cabecalho_cors() {
    let app = app_emissao(Gravador::default());
    let pedidos = [
        requisicao(
            "GET",
            "/health",
            &[("origin", "http://localhost:3000")],
            vec![],
        ),
        requisicao(
            "OPTIONS",
            "/calcular",
            &[
                ("origin", "http://localhost:3000"),
                ("access-control-request-method", "POST"),
            ],
            vec![],
        ),
        post_json("/calcular", &json!({})),
        requisicao("GET", "/nao-existe", &[], vec![]),
    ];
    for req in pedidos {
        let (_, cab, _) = enviar(&app, req).await;
        assert!(
            cab.keys()
                .all(|k| !k.as_str().starts_with("access-control-")),
            "cabecalhos: {cab:?}"
        );
    }
}

#[tokio::test]
async fn origin_de_fora_e_403_em_toda_rota() {
    let app = app_leitura();
    for rota in ["/health", "/calcular"] {
        let (st, _, corpo) = enviar(
            &app,
            requisicao(
                "POST",
                rota,
                &[("origin", "https://site.exemplo.com.br")],
                b"{}".to_vec(),
            ),
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{rota}");
        assert_eq!(json_do_corpo(&corpo)["erro"]["codigo"], "origem_invalida");
    }
}

#[tokio::test]
async fn erro_de_rota_e_de_metodo_tem_o_envelope_unico() {
    let app = app_leitura();
    let (st, _, corpo) = enviar(&app, requisicao("GET", "/nao-existe", &[], vec![])).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let v: Value = json_do_corpo(&corpo);
    assert!(v["erro"]["codigo"].is_string() && v["erro"]["mensagem"].is_string());
    let (st, _, corpo) = enviar(&app, requisicao("GET", "/calcular", &[], vec![])).await;
    assert_eq!(st, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(
        json_do_corpo(&corpo)["erro"]["codigo"],
        "metodo_nao_permitido"
    );
}

#[tokio::test]
async fn json_invalido_nao_ecoa_caminho_nem_segredo() {
    let app = app_leitura();
    let (st, _, corpo) = enviar(
        &app,
        requisicao("POST", "/dps/conferir", &[], b"{ nao e json".to_vec()),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let texto = String::from_utf8_lossy(&corpo).to_lowercase();
    assert!(
        !texto.contains("\\") && !texto.contains("c:/") && !texto.contains("senha"),
        "{texto}"
    );
}

fn get_com_token(rota: &str) -> axum::http::Request<axum::body::Body> {
    let auth = format!("Bearer {TOKEN}");
    requisicao("GET", rota, &[("authorization", auth.as_str())], vec![])
}

#[tokio::test]
async fn consulta_da_dps_pelo_id() {
    let ch = chave();
    let gravador = Gravador::novo(vec![
        (
            "GET",
            format!("/dps/{}", &ID_DPS[3..]),
            dps_achada(ID_DPS, &ch),
        ),
        (
            "GET",
            format!("/dps/{}", &ID_DPS[3..]),
            dps_achada(ID_DPS, &ch),
        ),
        ("GET", format!("/nfse/{ch}"), nota(&ch)),
    ]);
    let app = app_emissao(gravador.clone());
    let (st, _, corpo) = enviar(&app, get_com_token(&format!("/dps/{ID_DPS}"))).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    let v = json_do_corpo(&corpo);
    assert_eq!(v["chave"], ch);
    assert_eq!(v["id_dps"], ID_DPS);
    assert!(v["nfse"].is_null());
    // com a nota
    let (st, _, corpo) = enviar(&app, get_com_token(&format!("/dps/{ID_DPS}?com_nota=true"))).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_do_corpo(&corpo)["nfse"]["numero"], "77");
    // a DPS que nao gerou nota: 404; Id fora da forma: 422 sem sair
    let (st, _, corpo) = enviar(&app, get_com_token(&format!("/dps/{}", id_dps(9)))).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(json_do_corpo(&corpo)["erro"]["codigo"], "nao_encontrada");
    let antes = gravador.chamadas().len();
    let (st, _, _) = enviar(&app, get_com_token("/dps/DPS123")).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(gravador.chamadas().len(), antes);
}

/// 200 sem a chave e 404 de proxy: a Sefin nao disse que a nota nao existe. E' falha de comunicacao (502), nem "nao
/// encontrada" (404) nem recusa do pedido (422).
#[tokio::test]
async fn consulta_da_dps_sem_resposta_da_sefin_e_502() {
    for resposta in [
        json_resp(200, json!({})),
        json_resp(404, json!({"erro": "Not Found"})),
    ] {
        let app = app_emissao(Gravador::novo(vec![("GET", "/dps/".into(), resposta)]));
        let (st, _, corpo) = enviar(&app, get_com_token(&format!("/dps/{ID_DPS}"))).await;
        let texto = String::from_utf8_lossy(&corpo).into_owned();
        assert_eq!(st, StatusCode::BAD_GATEWAY, "{texto}");
        assert!(texto.contains("onsulte de novo"), "{texto}");
    }
}

#[tokio::test]
async fn consulta_de_evento_pela_chave_o_tipo_e_a_sequencia() {
    let ch = chave();
    let outra = chave_dfe::montar_nfse(3550308, "11222333000181", 43, "2610", Some(1), 2).unwrap();
    let gravador = Gravador::novo(vec![
        (
            "GET",
            format!("/nfse/{ch}/eventos/101103/1"),
            evento_consultado(&ch, "101103", 1),
        ),
        (
            "GET",
            format!("/nfse/{outra}/eventos/101103/1"),
            evento_consultado(&ch, "101103", 1),
        ),
    ]);
    let app = app_emissao(gravador);
    let (st, _, corpo) = enviar(&app, get_com_token(&format!("/nfse/{ch}/eventos/101103/1"))).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    let v = json_do_corpo(&corpo);
    assert_eq!(v["status"], "ok");
    assert_eq!(v["evento"]["tipo"], "101103");
    assert_eq!(v["evento"]["chave"], ch);
    // nao existe
    let (st, _, _) = enviar(&app, get_com_token(&format!("/nfse/{ch}/eventos/101103/2"))).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // a Sefin respondeu com o evento de outra nota: 502, nunca "ok"
    let (st, _, corpo) = enviar(
        &app,
        get_com_token(&format!("/nfse/{outra}/eventos/101103/1")),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::BAD_GATEWAY,
        "{}",
        String::from_utf8_lossy(&corpo)
    );
    // sequencia que nao e' numero
    let (st, _, _) = enviar(&app, get_com_token(&format!("/nfse/{ch}/eventos/101103/x"))).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn registro_de_evento_marca_a_pasta_e_recusa_o_que_o_contribuinte_nao_pede() {
    let p = Pasta::nova();
    let pasta = p.caminho("notas");
    let notas = Notas::abrir(&pasta).unwrap();
    let ch = guardar_nota_do_danfse(&notas);
    let gravador = Gravador::novo(vec![(
        "POST",
        "/eventos".into(),
        evento_registrado_de(&ch, "101103"),
    )]);
    let app = app_emissao_com_pasta(gravador.clone(), &pasta);
    let corpo = json!({"chave": ch, "tipo": "101103", "motivo": "1", "justificativa": "Valor digitado errado na nota"});
    let (st, _, resp) = enviar(&app, post_json_token("/eventos", &corpo)).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&resp));
    let v = json_do_corpo(&resp);
    assert_eq!(v["status"], "registrado");
    assert_eq!(v["evento"]["tipo"], "101103");
    assert_eq!(v["marcada"], true);
    assert_eq!(
        notas.listar().unwrap()[0].situacao.texto(),
        "em analise fiscal"
    );
    // cancelamento e eventos do fisco: 422 antes de qualquer chamada
    let antes = gravador.chamadas().len();
    for tipo in ["101101", "105104", "105102"] {
        let (st, _, resp) = enviar(
            &app,
            post_json_token("/eventos", &json!({"chave": ch, "tipo": tipo})),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{tipo}");
        assert_eq!(json_do_corpo(&resp)["erro"]["codigo"], "recusa");
    }
    assert_eq!(gravador.chamadas().len(), antes);
    // campo desconhecido
    let (st, _, _) = enviar(
        &app,
        post_json_token("/eventos", &json!({"chave": ch, "tipo": "101103", "x": 1})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn atualizacao_em_lote_pela_api() {
    let p = Pasta::nova();
    let pasta = p.caminho("notas");
    let notas = Notas::abrir(&pasta).unwrap();
    let ch = guardar_nota_do_danfse(&notas);
    let gravador = Gravador::novo(vec![(
        "GET",
        format!("/nfse/{ch}/eventos/101101/1"),
        evento_consultado(&ch, "101101", 1),
    )]);
    let app = app_emissao_com_pasta(gravador, &pasta);
    let (st, _, resp) = enviar(
        &app,
        post_json_token("/notas/atualizar", &json!({"intervalo_ms": 0})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&resp));
    let v = json_do_corpo(&resp);
    assert_eq!(v["conferidas"], 1);
    assert_eq!(v["mudaram"][0]["chave"], ch);
    assert_eq!(v["mudaram"][0]["de"], "autorizada");
    assert_eq!(v["mudaram"][0]["para"], "cancelada");
    assert_eq!(notas.listar().unwrap()[0].situacao.texto(), "cancelada");
    // filtro com campo que nao existe
    let (st, _, _) = enviar(
        &app,
        post_json_token("/notas/atualizar", &json!({"mes": "2026-10"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

/// A atualizacao das situacoes espera entre duas consultas (ate' um minuto) e nao segura a emissao.
#[tokio::test]
async fn atualizar_as_situacoes_nao_segura_a_emissao() {
    let p = Pasta::nova();
    let pasta = p.caminho("notas");
    let notas = Notas::abrir(&pasta).unwrap();
    guardar_nota_do_danfse(&notas);
    let gravador = Gravador::default();
    let espia = gravador.clone();
    let app = app_emissao_com_pasta(gravador, &pasta);
    let outra = app.clone();
    let atualizacao = tokio::spawn(async move {
        enviar(
            &outra,
            post_json_token("/notas/atualizar", &json!({"intervalo_ms": 60000})),
        )
        .await
    });
    let consultou = || espia.chamadas().iter().any(|(m, _)| m == "GET");
    for _ in 0..200 {
        if consultou() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        consultou() && !atualizacao.is_finished(),
        "a atualizacao tem de estar no meio"
    );
    let emissao = enviar(&app, post_json_token("/emitir", &dps_valida()));
    tokio::time::timeout(Duration::from_secs(20), emissao)
        .await
        .expect("a emissao ficou presa atras da atualizacao");
    assert!(espia
        .chamadas()
        .iter()
        .any(|(m, u)| m == "POST" && u.contains("/nfse")));
    assert!(!atualizacao.is_finished());
    atualizacao.abort();
}

#[tokio::test]
async fn atualizacao_sem_pasta_de_notas_e_pedido_invalido() {
    let app = app_emissao(Gravador::default());
    let (st, _, resp) = enviar(&app, post_json_token("/notas/atualizar", &json!({}))).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(json_do_corpo(&resp)["erro"]["mensagem"]
        .as_str()
        .unwrap()
        .contains("pasta de notas"));
}

fn post_com_chave(rota: &str, corpo: &Value, chave: &str) -> axum::http::Request<axum::body::Body> {
    let auth = format!("Bearer {TOKEN}");
    requisicao(
        "POST",
        rota,
        &[
            ("content-type", "application/json"),
            ("authorization", auth.as_str()),
            ("idempotency-key", chave),
        ],
        corpo.to_string().into_bytes(),
    )
}

/// O caso que motivou a chave (A1 da varredura erros-basicos 15/12): a emissao passa do tempo limite (504) e continua;
/// quem pede de novo com a MESMA `Idempotency-Key` recebe 409 enquanto a primeira esta no ar e, depois, a repeticao sai
/// com o MESMO numero de DPS. Sem a chave, a repeticao pegava o numero seguinte: segunda nota.
#[tokio::test]
async fn idempotency_key_repetida_depois_do_504_nao_emite_segunda_nota() {
    let p = Pasta::nova();
    let pasta = p.caminho("notas");
    let notas = Notas::abrir(&pasta).unwrap();
    notas.confirmar_numero("1", 41).unwrap();
    let (_, r1) = autorizada_completa(42);
    let (_, r2) = autorizada_completa(42);
    let gravador = Gravador::novo(vec![
        ("POST", "/nfse".into(), r1),
        ("POST", "/nfse".into(), r2),
    ])
    .com_atraso(Duration::from_millis(400));
    let config = Config {
        tempo_limite: Duration::from_millis(100),
        ..Config::default()
    };
    let app = roteador(
        Estado::com_emissao(
            config,
            emissor_de_teste(gravador.clone()),
            Token::novo(TOKEN.into()).unwrap(),
        )
        .com_emitente(config_de_exemplo().emitente)
        .com_notas(Some(Notas::abrir(&pasta).unwrap())),
    );
    let pedido = pedido_sem_emitente();

    let (st, _, _) = enviar(&app, post_com_chave("/emitir", &pedido, "venda-1")).await;
    assert_eq!(st, StatusCode::GATEWAY_TIMEOUT);
    // a primeira segue no ar: a repeticao e' recusada na hora, sem chegar a Sefin
    let (st, _, corpo) = enviar(&app, post_com_chave("/emitir", &pedido, "venda-1")).await;
    assert_eq!(
        st,
        StatusCode::CONFLICT,
        "{}",
        String::from_utf8_lossy(&corpo)
    );
    let v = json_do_corpo(&corpo);
    assert_eq!(v["erro"]["codigo"], "conflito", "{v}");
    assert!(
        v["erro"]["mensagem"]
            .as_str()
            .unwrap()
            .contains("em andamento"),
        "{v}"
    );

    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(
        notas.proximo_numero("1").unwrap(),
        43,
        "a primeira terminou"
    );
    // terminada a primeira, a repeticao manda a MESMA DPS (a Sefin devolve a nota que ja existe)
    let config = Config::default();
    let app = roteador(
        Estado::com_emissao(
            config,
            emissor_de_teste(gravador.clone()),
            Token::novo(TOKEN.into()).unwrap(),
        )
        .com_emitente(config_de_exemplo().emitente)
        .com_notas(Some(Notas::abrir(&pasta).unwrap())),
    );
    let (st, _, corpo) = enviar(&app, post_com_chave("/emitir", &pedido, "venda-1")).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    assert_eq!(json_do_corpo(&corpo)["numero_dps"], 42);
    assert!(dps_enviada(&gravador, 0).contains("<nDPS>42</nDPS>"));
    let envios: Vec<usize> = (0..gravador.corpos.lock().unwrap().len()).collect();
    assert!(
        envios
            .iter()
            .all(|&i| dps_enviada(&gravador, i).contains("<nDPS>42</nDPS>")),
        "toda DPS enviada foi a 42"
    );
    assert_eq!(notas.proximo_numero("1").unwrap(), 43, "nenhum numero novo");

    // a mesma chave com outro pedido: 409, nada enviado
    let antes = gravador.chamadas().len();
    let mut outro = pedido.clone();
    outro["valores"]["servico"] = json!("999.00");
    let (st, _, corpo) = enviar(&app, post_com_chave("/emitir", &outro, "venda-1")).await;
    assert_eq!(
        st,
        StatusCode::CONFLICT,
        "{}",
        String::from_utf8_lossy(&corpo)
    );
    assert_eq!(gravador.chamadas().len(), antes);
    // chave fora do formato: 400
    let (st, _, _) = enviar(&app, post_com_chave("/emitir", &pedido, "com espaco")).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}
