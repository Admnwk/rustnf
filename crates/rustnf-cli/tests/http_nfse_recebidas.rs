// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As rotas `/recebidas` em memoria, sobre o transporte de teste e uma pasta temporaria: o que exige o Bearer e a emissao, a
//! sincronizacao e cada desfecho dela, a lista, a nota, o cursor e o campo desconhecido. Nenhum teste chama o ADN.

mod comum;

use std::sync::Arc;

use axum::http::StatusCode;
use axum::Router;
use comum::adn_respostas::*;
use comum::*;
use rustnf_app::config::Emitente;
use rustnf_app::notas::Notas;
use rustnf_cli::http::{roteador, Config, Estado, Token};
use serde_json::{json, Value};

fn emitente() -> Emitente {
    Emitente {
        cnpj: TITULAR.into(),
        ..Emitente::default()
    }
}

fn estado(pasta: &Pasta, gravador: &Gravador, com_pasta: bool) -> Estado {
    let e = Estado::com_emissao(
        Config::default(),
        Arc::new(cliente(gravador.clone())),
        Token::novo(TOKEN.into()).unwrap(),
    )
    .com_emitente(emitente());
    if com_pasta {
        e.com_notas(Some(Notas::abrir(pasta.caminho("notas")).unwrap()))
    } else {
        e
    }
}

fn app(pasta: &Pasta, respostas: Vec<Resp>) -> (Router, Gravador) {
    let gravador = Gravador::novo(roteiro(respostas));
    (roteador(estado(pasta, &gravador, true)), gravador)
}

fn get(rota: &str, token: bool) -> axum::http::Request<axum::body::Body> {
    let auth = format!("Bearer {TOKEN}");
    let cab: Vec<(&str, &str)> = if token {
        vec![("authorization", auth.as_str())]
    } else {
        vec![]
    };
    requisicao("GET", rota, &cab, vec![])
}

fn post_vazio(rota: &str) -> axum::http::Request<axum::body::Body> {
    let auth = format!("Bearer {TOKEN}");
    requisicao("POST", rota, &[("authorization", auth.as_str())], vec![])
}

/// Duas notas (titular tomador e titular emitente) e um cancelamento da primeira, e o fim da fila.
fn fila_de_exemplo() -> (Vec<Resp>, String, String) {
    let tomador = chave_nfse(TERCEIRO, 5);
    let emitente = chave_nfse(TITULAR, 6);
    let respostas = vec![
        lote(vec![
            item_nfse(
                1,
                &tomador,
                &nfse_do_adn(&tomador, TERCEIRO, TITULAR, "1", 5),
            ),
            item_nfse(
                2,
                &emitente,
                &nfse_do_adn(&emitente, TITULAR, TERCEIRO, "1", 6),
            ),
            item_cancelamento(3, &tomador),
        ]),
        nenhum(),
    ];
    (respostas, tomador, emitente)
}

#[tokio::test]
async fn sem_emissao_as_rotas_nao_existem_e_sem_o_bearer_sao_401() {
    let p = Pasta::nova();
    let gravador = Gravador::novo(vec![]);
    let leitura = roteador(Estado::somente_leitura(Config::default()));
    let rotas = [
        ("GET", "/recebidas"),
        ("GET", "/recebidas/cursor"),
        ("GET", "/recebidas/qualquer"),
        ("POST", "/recebidas/sincronizar"),
    ];
    for (metodo, rota) in rotas {
        let (st, _, _) = enviar(&leitura, requisicao(metodo, rota, &[], vec![])).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{metodo} {rota}");
    }
    let (app, _) = app(&p, vec![]);
    for (metodo, rota) in rotas {
        let (st, _, _) = enviar(&app, requisicao(metodo, rota, &[], vec![])).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{metodo} {rota}");
    }
    assert!(gravador.chamadas().is_empty());
}

#[tokio::test]
async fn sincronizar_lista_mostra_e_diz_o_cursor() {
    let p = Pasta::nova();
    let (respostas, tomador, emitente) = fila_de_exemplo();
    let (app, gravador) = app(&p, respostas);

    // sem corpo vale o padrao
    let (st, _, corpo) = enviar(&app, post_vazio("/recebidas/sincronizar")).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    let v = json_do_corpo(&corpo);
    assert_eq!(v["status"], "em_dia");
    assert_eq!(v["tipos"]["notas"], 2);
    assert_eq!(v["tipos"]["eventos"], 1);
    assert_eq!(v["papeis"]["tomador"], 1);
    assert_eq!(v["papeis"]["emitente"], 1);
    assert_eq!(v["ult_nsu"], "3");
    assert_eq!(v["espera_ate"], "2026-11-29T10:00:00-03:00");
    // a nota do titular como emitente, de DPS 6 e serie 1, fora da pasta de emitidas: o aviso da numeracao
    assert!(
        v["avisos"][0]
            .as_str()
            .unwrap()
            .contains("numero 6 foi usada fora do rustnf"),
        "{v}"
    );
    assert_eq!(gravador.chamadas().len(), 2);

    // a segunda sincronizacao nao vai a rede: ainda nao e' hora (200, status aguarde)
    let (st, _, corpo) = enviar(&app, post_vazio("/recebidas/sincronizar")).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_do_corpo(&corpo)["status"], "aguarde");
    assert_eq!(gravador.chamadas().len(), 2);

    let (st, _, corpo) = enviar(&app, get("/recebidas", true)).await;
    assert_eq!(st, StatusCode::OK);
    let notas = json_do_corpo(&corpo)["notas"].clone();
    assert_eq!(notas.as_array().unwrap().len(), 2);

    let (_, _, corpo) = enviar(&app, get("/recebidas?situacao=cancelada", true)).await;
    let c = json_do_corpo(&corpo)["notas"].clone();
    assert_eq!(c.as_array().unwrap().len(), 1);
    assert_eq!(c[0]["chave"], tomador.as_str());
    let (_, _, corpo) = enviar(
        &app,
        get("/recebidas?papel=emitente&de=2026-10&ate=2026-10", true),
    )
    .await;
    let e = json_do_corpo(&corpo)["notas"].clone();
    assert_eq!(e[0]["chave"], emitente.as_str());
    // a busca vem com a codificacao da URL: o espaco (%20) e' parte do texto
    for (busca, quantas) in [("cliente%20fict", 2), ("cliente%20xyz", 0)] {
        let (_, _, corpo) = enviar(&app, get(&format!("/recebidas?busca={busca}"), true)).await;
        assert_eq!(
            json_do_corpo(&corpo)["notas"].as_array().unwrap().len(),
            quantas,
            "{busca}"
        );
    }

    let (st, _, corpo) = enviar(&app, get(&format!("/recebidas/{tomador}"), true)).await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&corpo);
    assert_eq!(v["nota"]["situacao"], "cancelada");
    assert_eq!(v["eventos"][0]["codigo"], "101101");

    // a rota fixa vence a da chave
    let (st, _, corpo) = enviar(&app, get("/recebidas/cursor", true)).await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&corpo);
    assert_eq!(v["cursores"][0]["ult_nsu"], "3");
    assert_eq!(v["eventos_sem_nota"], 0);
}

#[tokio::test]
async fn cada_desfecho_que_nao_e_sucesso_tem_o_seu_status_http() {
    for (resposta, http, codigo) in [
        (recusa(400, "E2243", "consulta recusada"), 422, "recusa"),
        (recusa(403, "E2210", "certificado invalido"), 422, "recusa"),
        (Resp::R(500, Vec::new()), 502, "sefin"),
    ] {
        let p = Pasta::nova();
        let (app, _) = app(&p, vec![resposta]);
        let (st, _, corpo) = enviar(&app, post_vazio("/recebidas/sincronizar")).await;
        assert_eq!(st.as_u16(), http, "{}", String::from_utf8_lossy(&corpo));
        let v = json_do_corpo(&corpo);
        assert_eq!(v["erro"]["codigo"], codigo);
        // o resultado completo vem junto do erro
        assert!(v["status"].is_string(), "{v}");
    }
}

#[tokio::test]
async fn campo_desconhecido_lotes_fora_da_faixa_e_filtro_torto_sao_400_sem_chamada() {
    let p = Pasta::nova();
    let (app, gravador) = app(&p, vec![]);
    let auth = format!("Bearer {TOKEN}");
    for corpo in [json!({"lotes": 1, "extra": 2}), json!({"lotes": 0})] {
        let (st, _, _) = enviar(
            &app,
            requisicao(
                "POST",
                "/recebidas/sincronizar",
                &[
                    ("authorization", auth.as_str()),
                    ("content-type", "application/json"),
                ],
                corpo.to_string().into_bytes(),
            ),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{corpo}");
    }
    for rota in [
        "/recebidas?papel=socio",
        "/recebidas?situacao=denegada",
        "/recebidas?de=10/2026",
        "/recebidas/123",
    ] {
        let (st, _, corpo) = enviar(&app, get(rota, true)).await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "{rota}: {}",
            String::from_utf8_lossy(&corpo)
        );
    }
    assert!(gravador.chamadas().is_empty());
}

#[tokio::test]
async fn nota_que_nao_esta_na_pasta_e_404() {
    let p = Pasta::nova();
    let (app, _) = app(&p, vec![]);
    let rota = format!("/recebidas/{}", chave_nfse(TERCEIRO, 99));
    let (st, _, _) = enviar(&app, get(&rota, true)).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn sem_pasta_de_notas_o_que_configurar_e_dito() {
    let p = Pasta::nova();
    let gravador = Gravador::novo(vec![]);
    let app = roteador(estado(&p, &gravador, false));
    for (metodo, rota) in [
        ("GET", "/recebidas"),
        ("GET", "/recebidas/cursor"),
        ("POST", "/recebidas/sincronizar"),
    ] {
        let auth = format!("Bearer {TOKEN}");
        let (st, _, corpo) = enviar(
            &app,
            requisicao(metodo, rota, &[("authorization", auth.as_str())], vec![]),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{metodo} {rota}");
        let v: Value = json_do_corpo(&corpo);
        assert!(
            v["erro"]["mensagem"]
                .as_str()
                .unwrap()
                .contains("[notas].pasta"),
            "{v}"
        );
    }
    assert!(gravador.chamadas().is_empty());
}
