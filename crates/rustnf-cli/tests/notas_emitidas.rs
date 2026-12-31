// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As rotas `/notas` e `/certificado`, as ferramentas do MCP que fazem o mesmo e as marcas (`annotations`) de cada
//! ferramenta por perfil. Nenhuma delas usa a rede: o transporte de teste nao tem resposta nenhuma.

mod comum;

use axum::http::StatusCode;
use axum::Router;
use comum::*;
use rustnf_app::notas::{EmTeste, Notas};
use rustnf_cli::acesso::{Classe, Tokens};
use rustnf_cli::http::{roteador, Config, Estado, Token};
use rustnf_cli::mcp::Uso;
use serde_json::{json, Value};

const LEITURA: &str = "token-de-leitura-com-bem-mais-de-trinta-e-dois-caracteres";
const PREPARAR: &str = "token-de-preparar-com-bem-mais-de-trinta-e-dois-caracteres";
const MODERNA: &str = "2026-07-28";

/// O servidor com uma NFS-e na pasta (a do contrato do DANFSe) e os tres perfis.
fn app(p: &Pasta) -> Router {
    let notas = Notas::abrir(p.caminho("notas")).unwrap();
    guardar_nota_do_danfse(&notas);
    let tokens = Tokens::com(
        Token::novo(TOKEN.into()).unwrap(),
        Some(Token::novo(PREPARAR.into()).unwrap()),
        Some(Token::novo(LEITURA.into()).unwrap()),
    )
    .unwrap();
    roteador(
        Estado::com_emissao(
            Config::default(),
            emissor_de_teste(Gravador::default()),
            Token::novo(TOKEN.into()).unwrap(),
        )
        .com_tokens(tokens)
        .com_emitente(config_de_exemplo().emitente)
        .com_certificado(a1())
        .com_notas(Some(notas)),
    )
}

/// O mes da nota guardada, pela competencia.
fn mes(p: &Pasta) -> String {
    let notas = Notas::abrir(p.caminho("notas")).unwrap();
    let r = notas.listar().unwrap().remove(0);
    notas.competencia(&r).unwrap().unwrap()
}

async fn get(app: &Router, rota: &str, token: &str) -> (StatusCode, Value) {
    let a = format!("Bearer {token}");
    let (st, _, c) = enviar(
        app,
        requisicao("GET", rota, &[("authorization", a.as_str())], vec![]),
    )
    .await;
    (st, json_do_corpo(&c))
}

async fn mcp(app: &Router, token: Option<&str>, metodo: &str, mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": MODERNA,
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    let nome = params["name"].as_str().map(str::to_string);
    let corpo = json!({"jsonrpc": "2.0", "id": 1, "method": metodo, "params": params});
    let auth = token.map(|t| format!("Bearer {t}"));
    let mut cab = vec![
        ("content-type", "application/json"),
        ("accept", "application/json, text/event-stream"),
        ("mcp-protocol-version", MODERNA),
        ("mcp-method", metodo),
    ];
    if let Some(n) = nome.as_deref() {
        cab.push(("mcp-name", n));
    }
    if let Some(a) = auth.as_deref() {
        cab.push(("authorization", a));
    }
    let (st, _, r) = enviar(
        app,
        requisicao("POST", "/mcp", &cab, corpo.to_string().into_bytes()),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&r));
    json_do_corpo(&r)["result"].clone()
}

async fn ferramenta(app: &Router, nome: &str, args: Value) -> Value {
    mcp(
        app,
        Some(LEITURA),
        "tools/call",
        json!({"name": nome, "arguments": args}),
    )
    .await
}

const ROTAS: [&str; 5] = [
    "/notas?modelo=nfse",
    "/notas/totais",
    "/notas/pacote",
    "/notas/numeros",
    "/certificado",
];

#[tokio::test]
async fn sem_emissao_as_rotas_nao_existem_e_sem_o_bearer_sao_401() {
    let p = Pasta::nova();
    let (com, sem) = (app(&p), app_leitura());
    for rota in ROTAS {
        let (st, _, _) = enviar(&sem, requisicao("GET", rota, &[], vec![])).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{rota}");
        let (st, _, _) = enviar(&com, requisicao("GET", rota, &[], vec![])).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{rota}");
    }
}

#[tokio::test]
async fn a_lista_os_totais_e_a_numeracao_pela_api_com_o_token_de_leitura() {
    let p = Pasta::nova();
    let (app, mes) = (app(&p), mes(&p));
    let (st, v) = get(&app, "/notas?modelo=nfse&limite=10", LEITURA).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!((&v["total"], &v["faltam"]), (&json!(1), &json!(0)));
    let doc = v["notas"][0]["tomador_documento"].as_str().unwrap();
    assert!(doc.contains('*'), "{doc}");

    let (st, v) = get(&app, &format!("/notas/totais?mes={mes}"), LEITURA).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["nfse"]["notas"], 1);
    assert_eq!(v["mes"], mes);

    let (st, v) = get(&app, "/notas/numeros?modelo=nfe", LEITURA).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["nfe"]["proximo"], 1);
}

#[tokio::test]
async fn parametro_desconhecido_repetido_ou_que_nao_e_numero_e_400() {
    let p = Pasta::nova();
    let app = app(&p);
    for rota in [
        "/notas",
        "/notas?modelo=nfse&situacoes=cancelada",
        "/notas?modelo=nfse&modelo=nfe",
        "/notas?modelo=nfse&limite=muitas",
        "/notas/totais?periodo=2026-11",
        "/notas/pacote?mes=11-2026",
        "/notas/numeros?modelo=cte",
    ] {
        let (st, v) = get(&app, rota, TOKEN).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{rota}: {v}");
        // quem escreveu uma URL nao mandou JSON, e le portugues
        let m = v["erro"]["mensagem"].as_str().unwrap_or_default();
        assert!(!m.is_empty(), "{rota}");
        for estranho in ["JSON", "unknown", "missing", "expected"] {
            assert!(!m.contains(estranho), "{rota}: {m}");
        }
    }
}

#[tokio::test]
async fn o_pacote_sai_como_zip_e_o_mes_vazio_e_404() {
    let p = Pasta::nova();
    let (app, mes) = (app(&p), mes(&p));
    let a = format!("Bearer {LEITURA}");
    let (st, cab, corpo) = enviar(
        &app,
        requisicao(
            "GET",
            &format!("/notas/pacote?mes={mes}"),
            &[("authorization", a.as_str())],
            vec![],
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cab["content-type"], "application/zip");
    assert_eq!(
        cab["content-disposition"],
        format!("attachment; filename=\"notas-{mes}.zip\"").as_str()
    );
    assert!(corpo.starts_with(b"PK"));
    let (st, v) = get(&app, "/notas/pacote?mes=2001-01", LEITURA).await;
    assert_eq!(st, StatusCode::NOT_FOUND, "{v}");
}

#[tokio::test]
async fn a_nota_de_teste_fica_fora_dos_totais_do_servidor_em_producao() {
    let p = Pasta::nova();
    let notas = Notas::abrir(p.caminho("notas")).unwrap();
    guardar_nota_do_danfse(&notas);
    let r = notas.listar().unwrap().remove(0);
    let de_teste = notas.de_homologacao(&r);
    let mes = mes(&p);
    let app = roteador(
        Estado::com_emissao(
            Config::default(),
            emissor_de_teste(Gravador::default()),
            Token::novo(TOKEN.into()).unwrap(),
        )
        .com_em_teste(EmTeste::default())
        .com_notas(Some(notas)),
    );
    let (_, v) = get(&app, &format!("/notas/totais?mes={mes}"), TOKEN).await;
    let fora = u64::from(de_teste);
    assert_eq!(v["homologacao_fora"], fora, "{v}");
    assert_eq!(v["nfse"]["notas"], 1 - fora, "{v}");
}

#[tokio::test]
async fn o_certificado_diz_a_validade_sem_a_chave() {
    let p = Pasta::nova();
    let (st, v) = get(&app(&p), "/certificado", LEITURA).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["valido_ate"].as_str().unwrap().len(), 10);
    assert!(!v.to_string().contains("PRIVATE"));
}

#[tokio::test]
async fn as_ferramentas_devolvem_o_mesmo_que_as_rotas() {
    let p = Pasta::nova();
    let (app, mes) = (app(&p), mes(&p));
    for (nome, args, rota) in [
        (
            "listar_notas",
            json!({"modelo": "nfse"}),
            "/notas?modelo=nfse".to_string(),
        ),
        (
            "totais_do_mes",
            json!({"mes": mes}),
            format!("/notas/totais?mes={mes}"),
        ),
        ("numeros_das_notas", json!({}), "/notas/numeros".to_string()),
        ("mostrar_certificado", json!({}), "/certificado".to_string()),
    ] {
        let r = ferramenta(&app, nome, args).await;
        assert_eq!(r["isError"], false, "{nome}: {r}");
        assert_eq!(
            r["structuredContent"],
            get(&app, &rota, TOKEN).await.1,
            "{nome}"
        );
        let r = ferramenta(&app, nome, json!({"inventado": 1})).await;
        assert_eq!(r["isError"], true, "{nome} aceitou campo desconhecido");
    }
}

#[tokio::test]
async fn o_pacote_pelo_mcp_fica_na_pasta_de_notas_e_diz_onde() {
    let p = Pasta::nova();
    let (app, mes) = (app(&p), mes(&p));
    let r = ferramenta(&app, "pacote_do_mes", json!({"mes": mes})).await;
    assert_eq!(r["isError"], false, "{r}");
    let caminho = std::path::PathBuf::from(r["structuredContent"]["caminho"].as_str().unwrap());
    assert_eq!(
        caminho,
        p.caminho("notas")
            .join("pacotes")
            .join(format!("notas-{mes}.zip"))
    );
    assert!(std::fs::read(&caminho).unwrap().starts_with(b"PK"));
    let r = ferramenta(&app, "pacote_do_mes", json!({"mes": "2001-01"})).await;
    assert_eq!(r["isError"], true, "{r}");
    // o pacote na pasta nao atrapalha quem refaz o indice
    let feito = Notas::abrir(p.caminho("notas"))
        .unwrap()
        .reindexar()
        .unwrap();
    assert_eq!((feito.notas, feito.ignorados), (1, 0));
}

async fn marcas(app: &Router, token: Option<&str>) -> Vec<(String, Value)> {
    mcp(app, token, "tools/list", json!({})).await["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["name"].as_str().unwrap().to_string(),
                t["annotations"].clone(),
            )
        })
        .collect()
}

#[tokio::test]
async fn as_marcas_dizem_o_que_so_le_e_o_que_tem_efeito_fiscal() {
    let p = Pasta::nova();
    let app = app(&p);
    let emitir = marcas(&app, Some(TOKEN)).await;
    let preparar = marcas(&app, Some(PREPARAR)).await;
    let leitura = marcas(&app, Some(LEITURA)).await;
    let de = |l: &[(String, Value)], n: &str| {
        l.iter()
            .find(|(nome, _)| nome == n)
            .unwrap_or_else(|| panic!("falta {n}"))
            .1
            .clone()
    };
    // toda ferramenta diz as quatro: o padrao da especificacao para a que falta e' o pior caso
    for (nome, m) in emitir.iter().chain(&preparar).chain(&leitura) {
        for marca in [
            "readOnlyHint",
            "destructiveHint",
            "idempotentHint",
            "openWorldHint",
        ] {
            assert!(m[marca].is_boolean(), "{nome}: {marca}");
        }
        assert!(
            !(m["readOnlyHint"] == true && m["destructiveHint"] == true),
            "{nome} se contradiz"
        );
    }
    // o que tem efeito fiscal pede confirmacao; o que so' calcula ou le, nao
    for n in [
        "emitir_nfse",
        "cancelar_nfe",
        "inutilizar_nfe",
        "baixar_recebida",
    ] {
        assert_eq!(de(&emitir, n)["readOnlyHint"], false, "{n}");
        assert_eq!(de(&emitir, n)["destructiveHint"], true, "{n}");
    }
    for n in ["calcular_cbs_ibs", "totais_do_mes", "listar_clientes"] {
        assert_eq!(de(&emitir, n)["readOnlyHint"], true, "{n}");
        assert_eq!(de(&emitir, n)["openWorldHint"], false, "{n}");
    }
    assert_eq!(de(&emitir, "consultar_nfse")["openWorldHint"], true);
    // atualiza a pasta: nao e' so' leitura, mas tambem nao estraga nada
    assert_eq!(de(&emitir, "consultar_nfe")["readOnlyHint"], false);
    assert_eq!(de(&emitir, "consultar_nfe")["destructiveHint"], false);
    assert_eq!(de(&emitir, "apagar_cliente")["destructiveHint"], true);
    // no preparar a emissao so' cria um pedido que espera uma pessoa; no leitura, baixar_recebida so' baixa
    assert_eq!(de(&preparar, "emitir_nfse")["destructiveHint"], false);
    assert_eq!(de(&preparar, "emitir_nfse")["readOnlyHint"], false);
    assert_eq!(de(&leitura, "baixar_recebida")["destructiveHint"], false);
    // sem a ciencia ela baixa de verdade, em qualquer perfil: dizer que nao fala com ninguem enganaria o cliente
    for perfil in [&emitir, &preparar, &leitura] {
        assert_eq!(de(perfil, "baixar_recebida")["openWorldHint"], true);
        assert_eq!(de(perfil, "baixar_recebida")["readOnlyHint"], false);
    }
    assert_eq!(de(&preparar, "baixar_recebida")["destructiveHint"], false);
}

#[test]
fn a_marca_de_cada_ferramenta_combina_com_a_classe() {
    for f in rustnf_cli::mcp::todas() {
        let combina = match f.classe {
            Classe::Livre => f.uso == Uso::Local,
            Classe::Efeito => f.uso == Uso::Fiscal,
            Classe::Cadastro => f.uso == Uso::Cadastro,
            // com `ciencia` ela registra um evento fiscal
            Classe::Leitura if f.nome == "baixar_recebida" => f.uso == Uso::Baixa,
            Classe::Leitura => !matches!(f.uso, Uso::Fiscal | Uso::Baixa | Uso::Cadastro),
            Classe::Decisao => false,
        };
        assert!(combina, "{}: {:?} e {:?}", f.nome, f.classe, f.uso);
    }
}

/// Onde as recebidas comecam nao volta atras, e o token que so' le nao decide isso pela empresa.
#[tokio::test]
async fn o_token_de_leitura_nao_escolhe_o_comeco_das_recebidas() {
    let p = Pasta::nova();
    let app = app(&p);
    let pedido = json!({"desde": "2026-12-01"});
    let a = format!("Bearer {LEITURA}");
    let (st, _, c) = enviar(
        &app,
        requisicao(
            "POST",
            "/recebidas/sincronizar",
            &[
                ("authorization", a.as_str()),
                ("content-type", "application/json"),
            ],
            pedido.to_string().into_bytes(),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "{}", String::from_utf8_lossy(&c));
    let r = ferramenta(&app, "sincronizar_nfse_recebidas", pedido).await;
    assert_eq!(r["isError"], true, "{r}");
    assert!(r.to_string().contains("nao tem volta"), "{r}");
}
