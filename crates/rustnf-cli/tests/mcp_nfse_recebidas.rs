// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As ferramentas MCP das NFS-e recebidas (`POST /mcp`), sobre o transporte de teste: quais aparecem com e sem o Bearer, uma
//! chamada por ferramenta, a recusa do ADN como `isError` e o campo desconhecido recusado sem chamada. Nenhum teste chama o
//! ADN.

mod comum;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use comum::adn_respostas::*;
use comum::*;
use rustnf_app::config::Emitente;
use rustnf_app::notas::Notas;
use rustnf_cli::http::{roteador, Config, Estado, Token};
use serde_json::{json, Value};

const MODERNA: &str = "2026-07-28";
const NOVAS: [&str; 3] = [
    "sincronizar_nfse_recebidas",
    "listar_nfse_recebidas",
    "mostrar_nfse_recebida",
];

fn app(pasta: &Pasta, respostas: Vec<Resp>) -> (Router, Gravador) {
    let gravador = Gravador::novo(roteiro(respostas));
    let estado = Estado::com_emissao(
        Config::default(),
        Arc::new(cliente(gravador.clone())),
        Token::novo(TOKEN.into()).unwrap(),
    )
    .com_emitente(Emitente {
        cnpj: TITULAR.into(),
        ..Emitente::default()
    })
    .com_notas(Some(Notas::abrir(pasta.caminho("notas")).unwrap()));
    (roteador(estado), gravador)
}

fn requisicao_mcp(metodo: &str, mut params: Value, extra: &[(&str, &str)]) -> Request<Body> {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": MODERNA,
        "io.modelcontextprotocol/clientInfo": {"name": "TesteCliente", "version": "1.0.0"},
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    let corpo = json!({"jsonrpc": "2.0", "id": 1, "method": metodo, "params": params});
    let nome = params["name"].as_str().map(str::to_string);
    let mut cab: Vec<(&str, &str)> = vec![
        ("content-type", "application/json"),
        ("accept", "application/json, text/event-stream"),
        ("mcp-protocol-version", MODERNA),
        ("mcp-method", metodo),
    ];
    if let Some(n) = nome.as_deref() {
        cab.push(("mcp-name", n));
    }
    cab.extend_from_slice(extra);
    requisicao("POST", "/mcp", &cab, corpo.to_string().into_bytes())
}

fn auth() -> String {
    format!("Bearer {TOKEN}")
}

/// `tools/call` com o Bearer; devolve o `result`.
async fn chamar(app: &Router, nome: &str, argumentos: Value) -> Value {
    let a = auth();
    let (st, _, corpo) = enviar(
        app,
        requisicao_mcp(
            "tools/call",
            json!({"name": nome, "arguments": argumentos}),
            &[("authorization", a.as_str())],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    json_do_corpo(&corpo)["result"].clone()
}

fn estruturado(r: &Value) -> Value {
    r["structuredContent"].clone()
}

#[tokio::test]
async fn as_tres_ferramentas_so_aparecem_com_a_emissao_e_o_bearer() {
    let p = Pasta::nova();
    let (app, _) = app(&p, vec![]);
    let (_, _, corpo) = enviar(&app, requisicao_mcp("tools/list", json!({}), &[])).await;
    let sem = json_do_corpo(&corpo)["result"]["tools"].clone();
    for n in NOVAS {
        assert!(
            !sem.as_array().unwrap().iter().any(|t| t["name"] == n),
            "{n} sem o Bearer"
        );
    }
    let a = auth();
    let (_, _, corpo) = enviar(
        &app,
        requisicao_mcp("tools/list", json!({}), &[("authorization", a.as_str())]),
    )
    .await;
    let com = json_do_corpo(&corpo)["result"]["tools"].clone();
    let achar = |n: &str| -> Value {
        com.as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == n)
            .unwrap_or_else(|| panic!("falta {n}"))
            .clone()
    };
    for n in NOVAS {
        let t = achar(n);
        assert_eq!(t["inputSchema"]["type"], "object");
        assert_eq!(t["inputSchema"]["additionalProperties"], false);
        assert!(!t["description"].as_str().unwrap().is_empty());
    }
    // a sincronizacao diz que so' le, e as de leitura dizem que nao usam a rede
    let d = |n: &str| achar(n)["description"].as_str().unwrap().to_string();
    assert!(d("sincronizar_nfse_recebidas").contains("SO LE"));
    assert!(d("sincronizar_nfse_recebidas").contains("nao muda a numeracao"));
    assert!(d("listar_nfse_recebidas").contains("nao usa a rede"));
    assert!(d("mostrar_nfse_recebida").contains("nao usa a rede"));
    assert_eq!(
        achar("mostrar_nfse_recebida")["inputSchema"]["required"],
        json!(["chave"])
    );
    // os nomes das NF-e continuam os seus
    assert!(com
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["name"] == "sincronizar_recebidas"));

    // sem --permitir-emissao nenhuma delas existe
    let leitura = roteador(Estado::somente_leitura(Config::default()));
    let (_, _, corpo) = enviar(
        &leitura,
        requisicao_mcp("tools/list", json!({}), &[("authorization", a.as_str())]),
    )
    .await;
    let n = json_do_corpo(&corpo)["result"]["tools"].clone();
    for nome in NOVAS {
        assert!(
            !n.as_array().unwrap().iter().any(|t| t["name"] == nome),
            "{nome}"
        );
    }
}

#[tokio::test]
async fn sincronizar_listar_e_mostrar_pelo_mcp() {
    let p = Pasta::nova();
    let tomador = chave_nfse(TERCEIRO, 5);
    let (app, gravador) = app(
        &p,
        vec![
            lote(vec![
                item_nfse(
                    1,
                    &tomador,
                    &nfse_do_adn(&tomador, TERCEIRO, TITULAR, "1", 5),
                ),
                item_cancelamento(2, &tomador),
            ]),
            nenhum(),
        ],
    );
    let r = chamar(&app, "sincronizar_nfse_recebidas", json!({})).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(estruturado(&r)["status"], "em_dia");
    assert_eq!(estruturado(&r)["tipos"]["notas"], 1);
    assert_eq!(estruturado(&r)["tipos"]["eventos"], 1);

    let r = chamar(
        &app,
        "listar_nfse_recebidas",
        json!({"situacao": "cancelada", "papel": "tomador"}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(estruturado(&r)["notas"][0]["chave"], tomador.as_str());
    let r = chamar(
        &app,
        "listar_nfse_recebidas",
        json!({"situacao": "autorizada"}),
    )
    .await;
    assert_eq!(estruturado(&r)["notas"].as_array().unwrap().len(), 0);

    let r = chamar(&app, "mostrar_nfse_recebida", json!({"chave": tomador})).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(estruturado(&r)["nota"]["situacao"], "cancelada");
    assert_eq!(estruturado(&r)["eventos"][0]["codigo"], "101101");

    // a segunda sincronizacao nao vai a rede
    let r = chamar(&app, "sincronizar_nfse_recebidas", json!({})).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(estruturado(&r)["status"], "aguarde");
    assert_eq!(gravador.chamadas().len(), 2);
}

#[tokio::test]
async fn a_recusa_e_o_campo_desconhecido_voltam_como_iserror() {
    let p = Pasta::nova();
    let (app, gravador) = app(&p, vec![recusa(400, "E2243", "consulta recusada")]);
    let r = chamar(&app, "sincronizar_nfse_recebidas", json!({})).await;
    assert_eq!(r["isError"], true, "{r}");
    assert_eq!(estruturado(&r)["status"], "rejeitada");
    assert_eq!(gravador.chamadas().len(), 1);

    for (nome, args) in [
        ("sincronizar_nfse_recebidas", json!({"lote": 1})),
        ("sincronizar_nfse_recebidas", json!({"lotes": 0})),
        ("listar_nfse_recebidas", json!({"situacao": "nada"})),
        ("listar_nfse_recebidas", json!({"papel": "socio"})),
        ("listar_nfse_recebidas", json!({"de": "10/2026"})),
        ("mostrar_nfse_recebida", json!({})),
        ("mostrar_nfse_recebida", json!({"chave": "123"})),
        (
            "mostrar_nfse_recebida",
            json!({"chave": "1", "extra": true}),
        ),
    ] {
        let r = chamar(&app, nome, args).await;
        assert_eq!(r["isError"], true, "{nome}: {r}");
    }
    assert_eq!(gravador.chamadas().len(), 1, "nenhuma recusa foi a rede");
}
