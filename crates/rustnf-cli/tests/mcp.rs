// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! MCP em memoria (`POST /mcp`), na revisao 2026-07-28 da especificacao e na compatibilidade com a 2025-11-25:
//! `initialize`, `tools/list` com e sem emissao, `tools/call`, erros JSON-RPC, cabecalhos e `Origin`.

mod comum;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::Engine;
use comum::*;
use rustnf_app::notas::Notas;
use serde_json::{json, Value};

const MODERNA: &str = "2026-07-28";
const LEGADA: &str = "2025-11-25";

fn meta() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": MODERNA,
        "io.modelcontextprotocol/clientInfo": {"name": "TesteCliente", "version": "1.0.0"},
        "io.modelcontextprotocol/clientCapabilities": {}
    })
}

/// Requisicao da revisao moderna, com `_meta` e os cabecalhos espelhados.
fn moderna(metodo: &str, mut params: Value, extra: &[(&str, &str)]) -> Request<Body> {
    params["_meta"] = meta();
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

/// Requisicao da revisao anterior: sem `_meta`, so' o cabecalho de versao.
fn legada(metodo: &str, params: Value, extra: &[(&str, &str)]) -> Request<Body> {
    let corpo = json!({"jsonrpc": "2.0", "id": 7, "method": metodo, "params": params});
    let mut cab: Vec<(&str, &str)> = vec![
        ("content-type", "application/json"),
        ("mcp-protocol-version", LEGADA),
    ];
    cab.extend_from_slice(extra);
    requisicao("POST", "/mcp", &cab, corpo.to_string().into_bytes())
}

fn bruta(corpo: &str, cab: &[(&str, &str)]) -> Request<Body> {
    requisicao("POST", "/mcp", cab, corpo.as_bytes().to_vec())
}

fn nomes(v: &Value) -> Vec<String> {
    v["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

fn auth() -> String {
    format!("Bearer {TOKEN}")
}

#[tokio::test]
async fn initialize_e_initialized_na_revisao_anterior() {
    let app = app_leitura();
    let init = legada(
        "initialize",
        json!({"protocolVersion": LEGADA, "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}),
        &[],
    );
    // o initialize nao leva o cabecalho de versao: tira-o
    let (st, cab, corpo) = enviar(
        &app,
        bruta(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                    "params": {"protocolVersion": LEGADA, "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}})
                .to_string(),
            &[("content-type", "application/json")],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&corpo);
    assert_eq!(v["id"], 1);
    assert_eq!(v["result"]["protocolVersion"], LEGADA);
    assert!(v["result"]["capabilities"]["tools"].is_object());
    assert_eq!(v["result"]["serverInfo"]["name"], "rustnf");
    assert!(!cab.contains_key("mcp-session-id"));
    // com o cabecalho de versao tambem responde
    let (st, _, _) = enviar(&app, init).await;
    assert_eq!(st, StatusCode::OK);

    let (st, _, corpo) = enviar(
        &app,
        bruta(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            &[
                ("content-type", "application/json"),
                ("mcp-protocol-version", LEGADA),
            ],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED);
    assert!(corpo.is_empty());

    let (st, _, corpo) = enviar(
        &app,
        bruta(
            r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{}}"#,
            &[],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_do_corpo(&corpo)["error"]["code"], -32602);
}

#[tokio::test]
async fn ping_na_revisao_anterior() {
    let (st, _, corpo) = enviar(&app_leitura(), legada("ping", json!({}), &[])).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_do_corpo(&corpo)["result"], json!({}));
}

#[tokio::test]
async fn server_discover_na_revisao_moderna() {
    let (st, _, corpo) = enviar(&app_leitura(), moderna("server/discover", json!({}), &[])).await;
    assert_eq!(st, StatusCode::OK);
    let r = &json_do_corpo(&corpo)["result"];
    assert_eq!(r["resultType"], "complete");
    assert_eq!(r["supportedVersions"], json!([MODERNA, LEGADA]));
    assert!(r["capabilities"]["tools"].is_object());
    assert_eq!(r["ttlMs"], 0);
    assert_eq!(r["cacheScope"], "public");
    assert_eq!(
        r["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "rustnf"
    );
}

#[tokio::test]
async fn tools_list_sem_emissao_so_tem_as_de_leitura() {
    let app = app_leitura();
    for req in [
        moderna("tools/list", json!({}), &[]),
        legada("tools/list", json!({}), &[]),
    ] {
        let (st, _, corpo) = enviar(&app, req).await;
        assert_eq!(st, StatusCode::OK);
        let v = json_do_corpo(&corpo);
        assert_eq!(
            nomes(&v),
            [
                "calcular_cbs_ibs",
                "conferir_dps",
                "montar_dps",
                "gerar_danfse",
                "conferir_nfe",
                "montar_nfe",
                "gerar_danfe",
                "buscar_ncm",
                "explicar_retorno_nfe",
                "gerar_danfce"
            ]
        );
        for t in v["result"]["tools"].as_array().unwrap() {
            assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
            assert!(t["description"].is_string());
        }
    }
    // a lista da revisao moderna leva as dicas de cache; "private" porque varia com a autorizacao
    let (_, _, corpo) = enviar(&app, moderna("tools/list", json!({}), &[])).await;
    let r = &json_do_corpo(&corpo)["result"];
    assert_eq!(r["resultType"], "complete");
    assert_eq!(r["ttlMs"], 0);
    assert_eq!(r["cacheScope"], "private");
}

#[tokio::test]
async fn tools_list_com_emissao_so_mostra_as_de_emissao_com_o_bearer() {
    let app = app_emissao(Gravador::default());
    let (_, _, corpo) = enviar(&app, moderna("tools/list", json!({}), &[])).await;
    assert_eq!(nomes(&json_do_corpo(&corpo)).len(), 10);

    let a = auth();
    let (st, _, corpo) = enviar(
        &app,
        moderna("tools/list", json!({}), &[("authorization", a.as_str())]),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let n = nomes(&json_do_corpo(&corpo));
    assert_eq!(n.len(), 63); // 58 + as 5 das notas emitidas e do certificado
    for nome in [
        "emitir_nfse",
        "consultar_nfse",
        "cancelar_nfse",
        "consultar_dps",
        "consultar_evento",
        "registrar_evento",
        "atualizar_situacoes",
    ] {
        assert!(n.contains(&nome.to_string()), "faltou {nome}: {n:?}");
    }
    // a emissao nao exige o numero da DPS: a pasta de notas do servidor pode dar o proximo
    let v = json_do_corpo(&corpo);
    let exigidos = |nome: &str| {
        v["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == nome)
            .unwrap()["inputSchema"]["required"]
            .to_string()
    };
    // o pedido por referencia (cliente e servico) nao traz a DPS inteira: o cadastro e o emitente completam o resto
    assert!(exigidos("conferir_dps").contains("servico"));
    assert!(!exigidos("conferir_dps").contains("numero"));
    assert!(!exigidos("emitir_nfse").contains("numero"));

    let (st, _, _) = enviar(
        &app,
        moderna(
            "tools/list",
            json!({}),
            &[("authorization", "Bearer errado-errado-errado-errado-errado")],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn calcular_cbs_ibs_devolve_o_resultado_estruturado() {
    let previa = casos("reforma_previa.json");
    let args = json!({"tributos": previa["tributos"][0]["entrada"].clone()});
    let app = app_leitura();
    for req in [
        moderna(
            "tools/call",
            json!({"name": "calcular_cbs_ibs", "arguments": args}),
            &[],
        ),
        legada(
            "tools/call",
            json!({"name": "calcular_cbs_ibs", "arguments": args}),
            &[],
        ),
    ] {
        let (st, _, corpo) = enviar(&app, req).await;
        assert_eq!(st, StatusCode::OK);
        let r = &json_do_corpo(&corpo)["result"];
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(
            r["structuredContent"]["tributos"]["ibs"],
            previa["tributos"][0]["esperado"]["ibs"]
        );
        assert_eq!(r["content"][0]["type"], "text");
    }
}

#[tokio::test]
async fn entrada_invalida_de_ferramenta_e_resultado_com_iserror() {
    let (st, _, corpo) = enviar(
        &app_leitura(),
        moderna("tools/call", json!({"name": "calcular_cbs_ibs", "arguments": {"base": {"ano": 2026, "op_simples": 9}}}), &[]),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&corpo);
    assert!(v.get("error").is_none());
    assert_eq!(v["result"]["isError"], true);
}

#[tokio::test]
async fn conferir_dps_com_recusa_volta_como_iserror() {
    let app = app_leitura();
    let (ruim, campo) = dps_recusada();
    let (st, _, corpo) = enviar(
        &app,
        moderna(
            "tools/call",
            json!({"name": "conferir_dps", "arguments": ruim}),
            &[],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&corpo);
    assert!(
        v.get("error").is_none(),
        "regra fiscal nao e' erro de protocolo: {v}"
    );
    assert_eq!(v["result"]["isError"], true);
    assert!(v["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains(&campo));

    let (_, _, corpo) = enviar(
        &app,
        moderna(
            "tools/call",
            json!({"name": "conferir_dps", "arguments": dps_valida()}),
            &[],
        ),
    )
    .await;
    assert_eq!(json_do_corpo(&corpo)["result"]["isError"], false);
}

#[tokio::test]
async fn montar_dps_devolve_o_xml() {
    let (_, _, corpo) = enviar(
        &app_leitura(),
        legada(
            "tools/call",
            json!({"name": "montar_dps", "arguments": dps_valida()}),
            &[],
        ),
    )
    .await;
    let r = &json_do_corpo(&corpo)["result"];
    assert_eq!(r["isError"], false);
    assert_eq!(r["content"][0]["text"], xml_da_dps_valida());
}

#[tokio::test]
async fn gerar_danfse_devolve_o_pdf_em_base64_num_recurso() {
    let (st, _, corpo) = enviar(
        &app_leitura(),
        moderna("tools/call", json!({"name": "gerar_danfse", "arguments": {"xml": nfse_xml_para_danfse(), "canhoto": false}}), &[]),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let r = &json_do_corpo(&corpo)["result"];
    assert_eq!(r["isError"], false, "{r}");
    let recurso = &r["content"][1];
    assert_eq!(recurso["type"], "resource");
    assert_eq!(recurso["resource"]["mimeType"], "application/pdf");
    let pdf = base64::engine::general_purpose::STANDARD
        .decode(recurso["resource"]["blob"].as_str().unwrap())
        .unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
}

#[tokio::test]
async fn ferramentas_de_emissao_so_executam_com_a_opcao_e_o_bearer() {
    // servidor sem emissao: a ferramenta nao existe
    let (st, _, corpo) = enviar(
        &app_leitura(),
        moderna(
            "tools/call",
            json!({"name": "emitir_nfse", "arguments": dps_valida()}),
            &[],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_do_corpo(&corpo)["error"]["code"], -32602);

    // com emissao e sem Bearer: 401
    let ch = chave();
    let gravador = Gravador::novo(vec![
        ("POST", "/nfse".into(), autorizada(&ch)),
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
    let (st, _, _) = enviar(
        &app,
        moderna(
            "tools/call",
            json!({"name": "emitir_nfse", "arguments": dps_valida()}),
            &[],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert!(gravador.chamadas().is_empty());

    // com o Bearer: emite
    let a = auth();
    let (st, _, corpo) = enviar(
        &app,
        moderna(
            "tools/call",
            json!({"name": "emitir_nfse", "arguments": dps_valida()}),
            &[("authorization", a.as_str())],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let r = &json_do_corpo(&corpo)["result"];
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["status"], "autorizada");
    assert_eq!(r["structuredContent"]["chave"], ch);

    let (_, _, corpo) = enviar(
        &app,
        moderna(
            "tools/call",
            json!({"name": "cancelar_nfse", "arguments": {"chave": ch, "motivo": "1", "justificativa": "Valor digitado errado na nota"}}),
            &[("authorization", a.as_str())],
        ),
    )
    .await;
    let r = &json_do_corpo(&corpo)["result"];
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["status"], "registrado");

    // recusa de regra na emissao: resultado com isError, nao erro de protocolo
    let (ruim, _) = dps_recusada();
    let (_, _, corpo) = enviar(
        &app,
        moderna(
            "tools/call",
            json!({"name": "emitir_nfse", "arguments": ruim}),
            &[("authorization", a.as_str())],
        ),
    )
    .await;
    assert_eq!(json_do_corpo(&corpo)["result"]["isError"], true);
}

/// Chama uma ferramenta com o Bearer e devolve o `result`.
async fn chamar(app: &axum::Router, nome: &str, argumentos: Value) -> Value {
    let a = auth();
    let (st, _, corpo) = enviar(
        app,
        moderna(
            "tools/call",
            json!({"name": nome, "arguments": argumentos}),
            &[("authorization", a.as_str())],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&corpo));
    json_do_corpo(&corpo)["result"].clone()
}

#[tokio::test]
async fn emitir_consultar_e_cancelar_usam_o_emitente_e_a_pasta_de_notas() {
    let p = Pasta::nova();
    let pasta = p.caminho("notas");
    let notas = Notas::abrir(&pasta).unwrap();
    notas.confirmar_numero("1", 41).unwrap();
    let (ch, autorizada) = autorizada_completa(42);
    let gravador = Gravador::novo(vec![
        ("POST", "/nfse".into(), autorizada),
        ("GET", format!("/nfse/{ch}"), nota(&ch)),
        ("POST", "/eventos".into(), evento_registrado()),
    ]);
    let app = app_emissao_com_pasta(gravador.clone(), &pasta);

    let r = chamar(&app, "emitir_nfse", pedido_sem_emitente()).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["status"], "autorizada");
    assert_eq!(r["structuredContent"]["guardada"], true, "{r}");
    assert_eq!(r["structuredContent"]["numero_dps"], 42, "{r}");
    let xml = dps_enviada(&gravador, 0);
    assert!(
        xml.contains("<CNPJ>11222333000181</CNPJ>") && xml.contains("<nDPS>42</nDPS>"),
        "{xml}"
    );
    assert!(notas.ler_xml(&ch).is_ok());
    assert_eq!(notas.proximo_numero("1").unwrap(), 43);

    let r = chamar(&app, "consultar_nfse", json!({"chave": ch})).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["chave"], ch);
    assert_eq!(r["structuredContent"]["nfse"]["numero"], "77");

    let r = chamar(
        &app,
        "cancelar_nfse",
        json!({"chave": ch, "motivo": "1", "justificativa": "Valor digitado errado na nota"}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["status"], "registrado");
    assert_eq!(notas.listar().unwrap()[0].situacao.texto(), "cancelada");
}

#[tokio::test]
async fn conferir_e_emitir_dizem_o_campo_desconhecido() {
    let mut pedido = dps_valida();
    pedido["descontos"] = json!("10.00");
    let ch = chave();
    let app = app_emissao(Gravador::novo(vec![(
        "POST",
        "/nfse".into(),
        autorizada(&ch),
    )]));

    let r = chamar(&app, "conferir_dps", pedido.clone()).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["ok"], true);
    assert_eq!(
        r["structuredContent"]["campos_desconhecidos"],
        json!(["descontos"])
    );
    // pedido limpo: o resultado de sempre
    let r = chamar(&app, "conferir_dps", dps_valida()).await;
    assert_eq!(r["structuredContent"], json!({"ok": true}));

    // a emissao recusa o pedido com campo desconhecido (resultado com isError), sem chegar a Sefin
    let r = chamar(&app, "emitir_nfse", pedido).await;
    assert_eq!(r["isError"], true, "{r}");
    assert!(
        r["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("descontos"),
        "{r}"
    );
    // o pedido limpo emite
    let r = chamar(&app, "emitir_nfse", dps_valida()).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["status"], "autorizada");
}

#[tokio::test]
async fn consultar_nfse_e_ferramenta_de_emissao() {
    let ch = chave();
    // servidor sem emissao: a ferramenta nao existe
    let (st, _, corpo) = enviar(
        &app_leitura(),
        moderna(
            "tools/call",
            json!({"name": "consultar_nfse", "arguments": {"chave": ch}}),
            &[],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_do_corpo(&corpo)["error"]["code"], -32602);

    // com emissao e sem Bearer: 401, e nada sai para a rede
    let gravador = Gravador::default();
    let app = app_emissao(gravador.clone());
    let (st, _, _) = enviar(
        &app,
        moderna(
            "tools/call",
            json!({"name": "consultar_nfse", "arguments": {"chave": ch}}),
            &[],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert!(gravador.chamadas().is_empty());

    // nota que a Sefin nao acha e campo desconhecido: resultado com isError, nao erro de protocolo
    let r = chamar(&app, "consultar_nfse", json!({"chave": ch})).await;
    assert_eq!(r["isError"], true, "{r}");
    let r = chamar(&app, "consultar_nfse", json!({"chave": ch, "outro": 1})).await;
    assert_eq!(r["isError"], true, "{r}");
}

#[tokio::test]
async fn calcular_cbs_ibs_usa_as_aliquotas_da_configuracao() {
    let chamada_em = |data: &str| {
        let args = json!({"tributos": {"data": data, "cst": "000", "cclass_trib": "000001", "base": "100.00"}});
        moderna(
            "tools/call",
            json!({"name": "calcular_cbs_ibs", "arguments": args}),
            &[],
        )
    };
    let chamada = || chamada_em("2027-06-01");
    // sem aliquotas na configuracao, a previa de 2027 usa a CBS embutida (Res. SF 61/2026: 10,5 - 0,1 = 10,4)
    let (_, _, corpo) = enviar(&app_leitura(), chamada()).await;
    let r = &json_do_corpo(&corpo)["result"];
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(
        r["structuredContent"]["tributos"]["cbs"]["aliquota"],
        "10.40"
    );
    // 2028 ainda sem numero publicado: sem a configuracao recusa; com a do exemplo (cbs_referencia 8,8), 8,8 - 0,1 = 8,7
    let (_, _, corpo) = enviar(&app_leitura(), chamada_em("2028-06-01")).await;
    assert_eq!(json_do_corpo(&corpo)["result"]["isError"], true);
    let (_, _, corpo) = enviar(&app_leitura_com_aliquotas(), chamada_em("2028-06-01")).await;
    let r = &json_do_corpo(&corpo)["result"];
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(
        r["structuredContent"]["tributos"]["cbs"]["aliquota"],
        "8.70"
    );
}

#[tokio::test]
async fn ferramenta_desconhecida_e_erro_de_protocolo() {
    let (st, _, corpo) = enviar(
        &app_leitura(),
        moderna(
            "tools/call",
            json!({"name": "nao_existe", "arguments": {}}),
            &[],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_do_corpo(&corpo)["error"]["code"], -32602);
}

#[tokio::test]
async fn metodo_desconhecido_e_erro_json_rpc() {
    let app = app_leitura();
    let (st, _, corpo) = enviar(&app, moderna("resources/list", json!({}), &[])).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let v = json_do_corpo(&corpo);
    assert_eq!(v["error"]["code"], -32601);
    assert_eq!(v["id"], 1);
    assert_eq!(v["jsonrpc"], "2.0");

    let (st, _, corpo) = enviar(&app, legada("logging/setLevel", json!({}), &[])).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_do_corpo(&corpo)["error"]["code"], -32601);
}

#[tokio::test]
async fn origin_invalido_e_403_com_erro_json_rpc_sem_id() {
    let (st, _, corpo) = enviar(
        &app_leitura(),
        moderna(
            "tools/list",
            json!({}),
            &[("origin", "https://site.exemplo.com.br")],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let v = json_do_corpo(&corpo);
    assert!(v["error"]["message"].is_string());
    assert!(v.get("id").is_none());
    // origem local passa
    let (st, _, _) = enviar(
        &app_leitura(),
        moderna(
            "tools/list",
            json!({}),
            &[("origin", "http://localhost:6274")],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
}

#[tokio::test]
async fn cabecalhos_que_nao_batem_com_o_corpo_sao_400_32020() {
    let app = app_leitura();
    // Mcp-Method diferente do corpo
    let mut req = moderna("tools/list", json!({}), &[]);
    req.headers_mut()
        .insert("mcp-method", "tools/call".parse().unwrap());
    let (st, _, corpo) = enviar(&app, req).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(json_do_corpo(&corpo)["error"]["code"], -32020);

    // sem MCP-Protocol-Version
    let mut req = moderna("tools/list", json!({}), &[]);
    req.headers_mut().remove("mcp-protocol-version");
    let (st, _, corpo) = enviar(&app, req).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(json_do_corpo(&corpo)["error"]["code"], -32020);

    // Mcp-Name diferente do params.name
    let mut req = moderna(
        "tools/call",
        json!({"name": "montar_dps", "arguments": {}}),
        &[],
    );
    req.headers_mut()
        .insert("mcp-name", "outra".parse().unwrap());
    let (st, _, corpo) = enviar(&app, req).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(json_do_corpo(&corpo)["error"]["code"], -32020);
}

#[tokio::test]
async fn mcp_name_em_base64_e_decodificado() {
    let codificado = format!(
        "=?base64?{}?=",
        base64::engine::general_purpose::STANDARD.encode("conferir_dps")
    );
    let mut req = moderna(
        "tools/call",
        json!({"name": "conferir_dps", "arguments": dps_valida()}),
        &[],
    );
    req.headers_mut()
        .insert("mcp-name", codificado.parse().unwrap());
    let (st, _, corpo) = enviar(&app_leitura(), req).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_do_corpo(&corpo)["result"]["isError"], false);
}

#[tokio::test]
async fn versao_nao_suportada_lista_as_aceitas() {
    let corpo = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": {"_meta": {
        "io.modelcontextprotocol/protocolVersion": "1900-01-01",
        "io.modelcontextprotocol/clientCapabilities": {}
    }}});
    let (st, _, resp) = enviar(
        &app_leitura(),
        bruta(
            &corpo.to_string(),
            &[
                ("content-type", "application/json"),
                ("mcp-protocol-version", "1900-01-01"),
                ("mcp-method", "tools/list"),
            ],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let v = json_do_corpo(&resp);
    assert_eq!(v["error"]["code"], -32022);
    assert_eq!(v["error"]["data"]["supported"], json!([MODERNA, LEGADA]));
    assert_eq!(v["error"]["data"]["requested"], "1900-01-01");

    // cabecalho de versao desconhecido, sem _meta: tambem nao e' aceito
    let (st, _, resp) = enviar(
        &app_leitura(),
        bruta(
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/list"}"#,
            &[("mcp-protocol-version", "2024-11-05")],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(json_do_corpo(&resp)["error"]["code"], -32022);
}

#[tokio::test]
async fn meta_incompleto_e_400_32602() {
    let corpo = json!({"jsonrpc": "2.0", "id": 5, "method": "tools/list", "params": {"_meta": {
        "io.modelcontextprotocol/protocolVersion": MODERNA
    }}});
    let (st, _, resp) = enviar(
        &app_leitura(),
        bruta(
            &corpo.to_string(),
            &[
                ("mcp-protocol-version", MODERNA),
                ("mcp-method", "tools/list"),
            ],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(json_do_corpo(&resp)["error"]["code"], -32602);
}

#[tokio::test]
async fn corpo_malformado_ou_em_lote_e_recusado() {
    let app = app_leitura();
    let (st, _, corpo) = enviar(&app, bruta("{ isto nao e json", &[])).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let v = json_do_corpo(&corpo);
    assert_eq!(v["error"]["code"], -32700);
    assert!(v["id"].is_null());

    let (st, _, corpo) = enviar(
        &app,
        bruta(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#, &[]),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(json_do_corpo(&corpo)["error"]["code"], -32600);

    let (st, _, _) = enviar(&app, bruta(r#"{"id":1,"method":"ping"}"#, &[])).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn get_e_delete_no_endpoint_sao_405() {
    let app = app_leitura();
    for metodo in ["GET", "DELETE"] {
        let (st, _, _) = enviar(
            &app,
            requisicao(metodo, "/mcp", &[("accept", "text/event-stream")], vec![]),
        )
        .await;
        assert_eq!(st, StatusCode::METHOD_NOT_ALLOWED, "{metodo}");
    }
}

#[tokio::test]
async fn id_de_sessao_enviado_e_ignorado() {
    let (st, cab, _) = enviar(
        &app_leitura(),
        moderna("tools/list", json!({}), &[("mcp-session-id", "qualquer")]),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(!cab.contains_key("mcp-session-id"));
}

#[tokio::test]
async fn consultar_dps_pelo_id_ou_pelo_numero() {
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
    let p = Pasta::nova();
    let app = app_emissao_com_pasta(gravador, &p.caminho("notas"));
    let r = chamar(&app, "consultar_dps", json!({"id_dps": ID_DPS})).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["chave"], ch);
    // pelo numero: o emitente do servidor da municipio, CNPJ e serie
    let r = chamar(
        &app,
        "consultar_dps",
        json!({"numero": 42, "com_nota": true}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["id_dps"], ID_DPS);
    assert_eq!(r["structuredContent"]["nfse"]["numero"], "77");
    // sem id nem numero, e DPS sem nota
    let r = chamar(&app, "consultar_dps", json!({})).await;
    assert_eq!(r["isError"], true);
    let r = chamar(&app, "consultar_dps", json!({"id_dps": id_dps(9)})).await;
    assert_eq!(r["isError"], true);
}

#[tokio::test]
async fn consultar_evento_confere_o_evento_devolvido() {
    let ch = chave();
    let gravador = Gravador::novo(vec![(
        "GET",
        format!("/nfse/{ch}/eventos/101103/1"),
        evento_consultado(&ch, "101103", 1),
    )]);
    let app = app_emissao(gravador);
    let r = chamar(
        &app,
        "consultar_evento",
        json!({"chave": ch, "tipo": "101103"}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["evento"]["tipo"], "101103");
    assert_eq!(r["structuredContent"]["evento"]["sequencia"], "1");
    // nao existe a sequencia 2
    let r = chamar(
        &app,
        "consultar_evento",
        json!({"chave": ch, "tipo": "101103", "sequencia": 2}),
    )
    .await;
    assert_eq!(r["isError"], true);
    // argumento que nao existe
    let r = chamar(
        &app,
        "consultar_evento",
        json!({"chave": ch, "tipo": "101103", "x": 1}),
    )
    .await;
    assert_eq!(r["isError"], true);
}

#[tokio::test]
async fn registrar_evento_marca_a_pasta_e_recusa_o_cancelamento() {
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
    let r = chamar(
        &app,
        "registrar_evento",
        json!({"chave": ch, "tipo": "101103", "motivo": "1", "justificativa": "Valor digitado errado na nota"}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["status"], "registrado");
    assert_eq!(r["structuredContent"]["marcada"], true);
    assert_eq!(
        notas.listar().unwrap()[0].situacao.texto(),
        "em analise fiscal"
    );
    let antes = gravador.chamadas().len();
    for tipo in ["101101", "105104"] {
        let r = chamar(&app, "registrar_evento", json!({"chave": ch, "tipo": tipo})).await;
        assert_eq!(r["isError"], true, "{tipo}");
    }
    assert_eq!(gravador.chamadas().len(), antes);
}

#[tokio::test]
async fn atualizar_situacoes_pelo_mcp() {
    let p = Pasta::nova();
    let pasta = p.caminho("notas");
    let notas = Notas::abrir(&pasta).unwrap();
    let ch = guardar_nota_do_danfse(&notas);
    let gravador = Gravador::novo(vec![(
        "GET",
        format!("/nfse/{ch}/eventos/105102/1"),
        evento_consultado(&ch, "105102", 1),
    )]);
    let app = app_emissao_com_pasta(gravador, &pasta);
    let r = chamar(&app, "atualizar_situacoes", json!({"intervalo_ms": 0})).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["mudaram"][0]["para"], "substituida");
    assert_eq!(notas.listar().unwrap()[0].situacao.texto(), "substituida");
    let r = chamar(&app, "atualizar_situacoes", json!({"situacao": "suspensa"})).await;
    assert_eq!(r["isError"], true);
}

#[tokio::test]
async fn ferramentas_novas_exigem_o_bearer_e_nao_existem_sem_emissao() {
    let ch = chave();
    let app = app_emissao(Gravador::default());
    for (nome, args) in [
        ("consultar_dps", json!({"id_dps": ID_DPS})),
        ("consultar_evento", json!({"chave": ch, "tipo": "101103"})),
        ("registrar_evento", json!({"chave": ch, "tipo": "101103"})),
        ("atualizar_situacoes", json!({})),
    ] {
        let (st, _, _) = enviar(
            &app,
            moderna("tools/call", json!({"name": nome, "arguments": args}), &[]),
        )
        .await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{nome}");
    }
    let (st, _, corpo) = enviar(&app_leitura(), moderna("tools/list", json!({}), &[])).await;
    assert_eq!(st, StatusCode::OK);
    let n = nomes(&json_do_corpo(&corpo));
    for nome in [
        "consultar_dps",
        "consultar_evento",
        "registrar_evento",
        "atualizar_situacoes",
    ] {
        assert!(!n.contains(&nome.to_string()), "{nome} sem emissao: {n:?}");
    }
}

/// `chave_idempotencia` no `emitir_nfse`: sai do pedido antes da conferencia dos campos (nao e' campo da DPS) e a
/// repeticao com a mesma chave manda a MESMA DPS; a mesma chave com outro pedido volta como erro.
#[tokio::test]
async fn emitir_nfse_com_chave_idempotencia_repete_o_mesmo_numero() {
    let p = Pasta::nova();
    let pasta = p.caminho("notas");
    let notas = Notas::abrir(&pasta).unwrap();
    notas.confirmar_numero("1", 41).unwrap();
    let (_, r1) = autorizada_completa(42);
    let (_, r2) = autorizada_completa(42);
    let gravador = Gravador::novo(vec![
        ("POST", "/nfse".into(), r1),
        ("POST", "/nfse".into(), r2),
    ]);
    let app = app_emissao_com_pasta(gravador.clone(), &pasta);
    let mut pedido = pedido_sem_emitente();
    pedido["chave_idempotencia"] = json!("pedido-mcp-1");
    for _ in 0..2 {
        let r = chamar(&app, "emitir_nfse", pedido.clone()).await;
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(r["structuredContent"]["numero_dps"], 42, "{r}");
    }
    assert!(dps_enviada(&gravador, 1).contains("<nDPS>42</nDPS>"));
    assert_eq!(notas.proximo_numero("1").unwrap(), 43);
    pedido["valores"]["servico"] = json!("999.00");
    let r = chamar(&app, "emitir_nfse", pedido).await;
    assert_eq!(r["isError"], true, "{r}");
    assert!(r.to_string().contains("outro pedido"), "{r}");
    // o schema anuncia o campo
    let a = auth();
    let (_, _, corpo) = enviar(
        &app,
        moderna("tools/list", json!({}), &[("authorization", a.as_str())]),
    )
    .await;
    let lista = json_do_corpo(&corpo);
    for nome in ["emitir_nfse", "emitir_nfe", "emitir_nfce", "registrar_epec"] {
        let f = lista["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == nome)
            .unwrap_or_else(|| panic!("{nome}"));
        assert!(
            f["inputSchema"]["properties"]["chave_idempotencia"].is_object(),
            "{nome}"
        );
    }
}
