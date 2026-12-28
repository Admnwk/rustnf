// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As ferramentas MCP dos cadastros de clientes, de servicos e de produtos (`POST /mcp`) e o pedido por referencia nas ferramentas de
//! emissao e de conferencia, sobre o emissor de teste: quais aparecem com e sem o Bearer, uma chamada por ferramenta, o que o
//! agente recebe quando a referencia e ambigua, e o fluxo listar, cadastrar, conferir e emitir. Nenhum teste chama a Sefin.

mod comum;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use comum::*;
use rustnf_app::cadastros::{Cadastros, Cliente, Modo, Servico};
use rustnf_app::notas::Notas;
use serde_json::{json, Value};

const MODERNA: &str = "2026-07-28";
const DE_CADASTRO: [&str; 15] = [
    "listar_clientes",
    "mostrar_cliente",
    "gravar_cliente",
    "apagar_cliente",
    "importar_clientes",
    "listar_servicos",
    "mostrar_servico",
    "gravar_servico",
    "apagar_servico",
    "importar_servicos",
    "listar_produtos",
    "mostrar_produto",
    "gravar_produto",
    "apagar_produto",
    "importar_produtos",
];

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

/// `tools/call` sem o Bearer; devolve o status e o corpo.
async fn chamar_sem_token(app: &Router, nome: &str, argumentos: Value) -> (StatusCode, Value) {
    let (st, _, corpo) = enviar(
        app,
        requisicao_mcp(
            "tools/call",
            json!({"name": nome, "arguments": argumentos}),
            &[],
        ),
    )
    .await;
    (st, json_do_corpo(&corpo))
}

fn texto(r: &Value) -> String {
    r["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn semear(pasta: &std::path::Path) {
    let cad = Cadastros::abrir(pasta).unwrap();
    for c in [
        json!({"apelido": "cliente-teste", "documento": "52998224725", "nome": "Cliente Teste"}),
        json!({"apelido": "pao-quente", "documento": "11222333000181", "nome": "Padaria Pao Quente LTDA"}),
        json!({"apelido": "pao-centro", "documento": "12345678909", "nome": "Pao Centro"}),
    ] {
        cad.clientes()
            .gravar(serde_json::from_value::<Cliente>(c).unwrap(), Modo::Criar)
            .unwrap();
    }
    cad.servicos()
        .gravar(
            serde_json::from_value::<Servico>(json!({
                "codigo": "revisao", "descricao": "Revisao", "ctribnac": "140101", "valor": "150,00"
            }))
            .unwrap(),
            Modo::Criar,
        )
        .unwrap();
}

fn cenario(respostas: Vec<(&'static str, String, Resp)>) -> (Pasta, Router, Gravador, Notas) {
    let pasta = Pasta::nova();
    let caminho = pasta.caminho("notas");
    let notas = Notas::abrir(&caminho).unwrap();
    notas.confirmar_numero("1", 41).unwrap();
    semear(&caminho);
    let gravador = Gravador::novo(respostas);
    let app = app_emissao_com_pasta(gravador.clone(), &caminho);
    (pasta, app, gravador, notas)
}

#[tokio::test]
async fn as_ferramentas_de_cadastro_so_aparecem_com_a_emissao_e_o_bearer_e_o_schema_explica() {
    let (_p, app, _, _) = cenario(vec![]);
    let (_, _, corpo) = enviar(&app, requisicao_mcp("tools/list", json!({}), &[])).await;
    let sem = json_do_corpo(&corpo)["result"]["tools"].clone();
    for n in DE_CADASTRO {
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
    for n in DE_CADASTRO {
        let t = achar(n);
        assert_eq!(t["inputSchema"]["type"], "object", "{n}");
        assert_eq!(t["inputSchema"]["additionalProperties"], false, "{n}");
        assert!(!t["description"].as_str().unwrap().is_empty(), "{n}");
        // cada campo do schema explica o que e': o agente le a descricao
        for (campo, p) in t["inputSchema"]["properties"].as_object().unwrap() {
            assert!(
                p["description"].as_str().is_some_and(|d| !d.is_empty()),
                "{n}.{campo} sem descricao"
            );
        }
    }
    // nenhuma delas diz que emite; as de leitura dizem que so' leem
    assert!(achar("gravar_cliente")["description"]
        .as_str()
        .unwrap()
        .contains("Nao emite nada"));
    assert!(achar("listar_clientes")["description"]
        .as_str()
        .unwrap()
        .contains("So le a pasta"));
    assert_eq!(
        achar("gravar_cliente")["inputSchema"]["required"],
        json!(["apelido", "nome"])
    );
    // o pedido de emissao ganha `cliente` e `servico` por referencia
    let emitir = achar("emitir_nfse")["inputSchema"].clone();
    assert!(emitir["properties"]["cliente"]["description"]
        .as_str()
        .unwrap()
        .contains("NUNCA escolhe"));
    assert_eq!(
        emitir["properties"]["servico"]["type"],
        json!(["string", "object"])
    );
    assert_eq!(emitir["required"], json!(["servico"]));
    for n in ["conferir_dps", "montar_dps"] {
        assert!(
            achar(n)["inputSchema"]["properties"]["cliente"].is_object(),
            "{n}"
        );
    }
    for n in ["conferir_nfe", "montar_nfe", "emitir_nfe", "emitir_nfce"] {
        assert!(
            achar(n)["inputSchema"]["properties"]["cliente"].is_object(),
            "{n}"
        );
        // cada item pode pedir o produto cadastrado
        assert!(
            achar(n)["inputSchema"]["properties"]["itens"]["items"]["properties"]["produto"]
                ["description"]
                .as_str()
                .is_some_and(|d| d.contains("NUNCA escolhe")),
            "{n}"
        );
    }
    assert_eq!(
        achar("gravar_produto")["inputSchema"]["required"],
        json!(["codigo", "descricao", "ncm", "unidade"])
    );
    // sem emissao no servidor, elas nao existem nem com o Bearer
    let leitura = app_leitura();
    let (_, _, corpo) = enviar(
        &leitura,
        requisicao_mcp("tools/list", json!({}), &[("authorization", a.as_str())]),
    )
    .await;
    let tools = json_do_corpo(&corpo)["result"]["tools"].clone();
    assert!(!tools
        .as_array()
        .unwrap()
        .iter()
        .any(|t| DE_CADASTRO.contains(&t["name"].as_str().unwrap())));
}

#[tokio::test]
async fn as_instrucoes_dizem_o_fluxo_do_agente() {
    let (_p, app, _, _) = cenario(vec![]);
    let (_, _, corpo) = enviar(&app, requisicao_mcp("server/discover", json!({}), &[])).await;
    let i = json_do_corpo(&corpo)["result"]["instructions"]
        .as_str()
        .unwrap()
        .to_string();
    for trecho in [
        "listar_clientes",
        "gravar_cliente",
        "conferir_dps",
        "emitir_nfse",
        "NUNCA escolhe",
    ] {
        assert!(i.contains(trecho), "faltou {trecho}: {i}");
    }
    let legada = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "T", "version": "1"}}
    });
    let (_, _, corpo) = enviar(
        &app,
        requisicao(
            "POST",
            "/mcp",
            &[
                ("content-type", "application/json"),
                ("accept", "application/json, text/event-stream"),
            ],
            legada.to_string().into_bytes(),
        ),
    )
    .await;
    let i = json_do_corpo(&corpo)["result"]["instructions"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        i.contains("listar_clientes") && i.contains("conferir_dps"),
        "{i}"
    );
}

#[tokio::test]
async fn sem_o_bearer_a_chamada_e_recusada_com_401() {
    let (_p, app, _, _) = cenario(vec![]);
    for n in DE_CADASTRO {
        let (st, v) = chamar_sem_token(&app, n, json!({})).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{n}");
        assert!(!v.to_string().contains("52998224725"));
    }
}

#[tokio::test]
async fn uma_chamada_por_ferramenta_de_cliente() {
    let (_p, app, _, _) = cenario(vec![]);
    let r = chamar(&app, "listar_clientes", json!({"busca": "pao"})).await;
    assert_eq!(r["isError"], false, "{r}");
    let lista = r["structuredContent"]["clientes"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(lista.len(), 2);
    assert!(
        lista
            .iter()
            .all(|c| c["documento"].as_str().unwrap().contains("***")),
        "{lista:?}"
    );
    let r = chamar(
        &app,
        "gravar_cliente",
        json!({"apelido": "novo", "documento": "52998224725", "nome": "Novo Cliente"}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    // apelido repetido (outra caixa) recusa; `trocar` troca o cadastro inteiro
    let r = chamar(
        &app,
        "gravar_cliente",
        json!({"apelido": "NOVO", "documento": "52998224725", "nome": "Outro"}),
    )
    .await;
    assert_eq!(r["isError"], true);
    assert!(texto(&r).contains("ja existe um cliente"), "{r}");
    let r = chamar(
        &app,
        "gravar_cliente",
        json!({"apelido": "NOVO", "documento": "52998224725", "nome": "Outro", "trocar": true}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    let r = chamar(&app, "mostrar_cliente", json!({"referencia": "novo"})).await;
    assert_eq!(r["structuredContent"]["nome"], "Outro");
    // referencia ambigua: o agente recebe a lista de candidatos, em palavras, e nenhum documento inteiro
    let r = chamar(&app, "mostrar_cliente", json!({"referencia": "pao"})).await;
    assert_eq!(r["isError"], true);
    let t = texto(&r);
    assert!(
        t.contains("casa com 2 cadastros")
            && t.contains("pao-quente")
            && t.contains("pao-centro")
            && t.contains("apelido exato"),
        "{t}"
    );
    assert!(
        !t.contains("11222333000181") && !t.contains("12345678909"),
        "{t}"
    );
    let r = chamar(&app, "apagar_cliente", json!({"apelido": "novo"})).await;
    assert_eq!(r["isError"], false, "{r}");
    let r = chamar(&app, "apagar_cliente", json!({"apelido": "novo"})).await;
    assert_eq!(r["isError"], true);
    // campo desconhecido e argumento errado: recusa em palavras
    let r = chamar(
        &app,
        "gravar_cliente",
        json!({"apelido": "x", "cpf": "1", "nome": "X"}),
    )
    .await;
    assert_eq!(r["isError"], true);
    let r = chamar(
        &app,
        "gravar_cliente",
        json!({"apelido": "x", "nome": "X", "documento": "52998224725", "trocar": "sim"}),
    )
    .await;
    assert_eq!(r["isError"], true);
    let r = chamar(&app, "listar_clientes", json!({"filtro": "x"})).await;
    assert_eq!(r["isError"], true);
}

#[tokio::test]
async fn uma_chamada_por_ferramenta_de_servico_e_importacao() {
    let (_p, app, _, _) = cenario(vec![]);
    let r = chamar(&app, "listar_servicos", json!({})).await;
    assert_eq!(r["structuredContent"]["servicos"][0]["codigo"], "revisao");
    let r = chamar(&app, "gravar_servico", json!({"codigo": "consulta", "descricao": "Consulta", "ctribnac": "040101", "ibscbs": {"cind_op": "100301", "cst": "000", "cclass_trib": "000001"}})).await;
    assert_eq!(r["isError"], false, "{r}");
    let r = chamar(&app, "mostrar_servico", json!({"referencia": "Consulta"})).await;
    assert_eq!(r["structuredContent"]["ibscbs"]["cst"], "000");
    let r = chamar(
        &app,
        "gravar_servico",
        json!({"codigo": "ruim", "descricao": "x", "ctribnac": "1"}),
    )
    .await;
    assert_eq!(r["isError"], true);
    // importar: CSV tudo ou nada
    let csv = "codigo;descricao;ctribnac;valor\ntroca;Troca de oleo;140101;80,00\nruim;Sem tributacao;;10\n";
    let r = chamar(&app, "importar_servicos", json!({"dados": csv})).await;
    assert_eq!(r["isError"], true);
    assert!(texto(&r).contains("linha 3"), "{r}");
    let r = chamar(&app, "listar_servicos", json!({"busca": "troca"})).await;
    assert_eq!(r["structuredContent"]["servicos"], json!([]));
    let bom = "codigo;descricao;ctribnac;valor\ntroca;Troca de oleo;140101;80,00\n";
    let r = chamar(
        &app,
        "importar_servicos",
        json!({"dados": bom, "formato": "csv"}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["criados"], 1);
    let r = chamar(
        &app,
        "importar_clientes",
        json!({"dados": r#"[{"apelido": "j", "documento": "52998224725", "nome": "J"}]"#}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    let r = chamar(&app, "apagar_servico", json!({"codigo": "troca"})).await;
    assert_eq!(r["isError"], false, "{r}");
}

#[tokio::test]
async fn o_fluxo_do_agente_conferir_e_emitir_por_referencia() {
    let (_, autorizada) = autorizada_completa(42);
    let (_p, app, gravador, notas) = cenario(vec![("POST", "/nfse".into(), autorizada)]);
    let pedido = json!({
        "cliente": "cliente-teste", "servico": "revisao",
        "valores": {"total": {"percentual_sn": "4.50"}},
        "emissao": "2026-10-02T10:00:00", "competencia": "2026-10-01"
    });
    // sem o Bearer, conferir por referencia nao abre o cadastro
    let (st, v) = chamar_sem_token(&app, "conferir_dps", pedido.clone()).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["result"]["isError"], true, "{v}");
    assert!(texto(&v["result"]).contains("token"), "{v}");
    assert!(
        !v.to_string().contains("52998224725") && !v.to_string().contains("Cliente Teste"),
        "{v}"
    );
    let (_, v) = chamar_sem_token(&app, "montar_dps", pedido.clone()).await;
    assert_eq!(v["result"]["isError"], true, "{v}");
    // com o Bearer, confere e diz o que usou
    let r = chamar(&app, "conferir_dps", pedido.clone()).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(
        r["structuredContent"]["cliente"]["apelido"],
        "cliente-teste"
    );
    assert_eq!(r["structuredContent"]["servico"]["codigo"], "revisao");
    assert!(gravador.chamadas().is_empty());
    assert_eq!(notas.proximo_numero("1").unwrap(), 42);
    // monta o XML
    let r = chamar(&app, "montar_dps", pedido.clone()).await;
    assert!(texto(&r).contains("<CPF>52998224725</CPF>"), "{r}");
    // so' entao emite
    let r = chamar(&app, "emitir_nfse", pedido.clone()).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["status"], "autorizada");
    assert_eq!(r["structuredContent"]["cliente"]["nome"], "Cliente Teste");
    assert_eq!(notas.proximo_numero("1").unwrap(), 43);
    // referencia ambigua na emissao: isError com os candidatos, nenhuma chamada nova a Sefin
    let antes = gravador.chamadas().len();
    let mut ambiguo = pedido.clone();
    ambiguo["cliente"] = json!("pao");
    let r = chamar(&app, "emitir_nfse", ambiguo).await;
    assert_eq!(r["isError"], true);
    assert!(texto(&r).contains("casa com 2 cadastros"), "{r}");
    assert_eq!(gravador.chamadas().len(), antes);
    // `tomador` junto de `cliente`
    let mut dois = pedido;
    dois["tomador"] = json!({"nome": "X", "documento": "52998224725"});
    let r = chamar(&app, "emitir_nfse", dois).await;
    assert_eq!(r["isError"], true);
    assert!(texto(&r).contains("use cliente ou tomador"), "{r}");
}

#[tokio::test]
async fn conferir_dps_sem_referencia_segue_aberto_sem_o_bearer() {
    let (_p, app, _, _) = cenario(vec![]);
    let (st, v) = chamar_sem_token(&app, "conferir_dps", dps_valida()).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["result"]["isError"], false);
}

#[tokio::test]
async fn uma_chamada_por_ferramenta_de_produto() {
    let (_p, app, _, _) = cenario(vec![]);
    let r = chamar(&app, "listar_produtos", json!({})).await;
    assert_eq!(r["structuredContent"]["produtos"], json!([]), "{r}");
    let r = chamar(
        &app,
        "gravar_produto",
        json!({"codigo": "cafe", "descricao": "Cafe torrado 500g", "ncm": "0901.21.00", "unidade": "un",
               "gtin": "7891000100103", "icms": {"codigo": "102", "orig": 0}, "pis": {"cst": "49"}, "cofins": {"cst": "49"}}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    let r = chamar(&app, "mostrar_produto", json!({"referencia": "torrado"})).await;
    assert_eq!(r["structuredContent"]["ncm"], "09012100", "{r}");
    assert_eq!(r["structuredContent"]["icms"]["orig"], 0, "{r}");
    // GTIN com o digito verificador errado: recusado em palavras
    let r = chamar(
        &app,
        "gravar_produto",
        json!({"codigo": "x", "descricao": "X", "ncm": "09012100", "unidade": "UN", "gtin": "7891000100104"}),
    )
    .await;
    assert_eq!(r["isError"], true);
    assert!(texto(&r).contains("gtin"), "{r}");
    let csv = "codigo;descricao;ncm;unidade;icms.codigo;pis.cst;cofins.cst\nacucar;Acucar 1kg;17019900;UN;102;49;49\n";
    let r = chamar(&app, "importar_produtos", json!({"dados": csv})).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["criados"], 1);
    let r = chamar(&app, "listar_produtos", json!({"busca": "1701"})).await;
    assert_eq!(
        r["structuredContent"]["produtos"][0]["codigo"], "acucar",
        "{r}"
    );
    let r = chamar(&app, "apagar_produto", json!({"codigo": "acucar"})).await;
    assert_eq!(r["isError"], false, "{r}");
    let r = chamar(&app, "apagar_produto", json!({"codigo": "caf"})).await;
    assert_eq!(r["isError"], true, "nunca apaga por aproximacao: {r}");
}
