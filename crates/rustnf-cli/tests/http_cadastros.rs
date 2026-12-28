// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As rotas `/clientes` e `/servicos` e o pedido por referencia (`cliente` e `servico`) nas rotas de emissao, em memoria,
//! sobre o emissor de teste e uma pasta temporaria. Nenhum teste chama a Sefin nem a SEFAZ.

mod comum;

use axum::http::StatusCode;
use axum::Router;
use comum::nfce_respostas::*;
use comum::nfe_respostas::*;
use comum::*;
use rustnf_app::cadastros::{Cadastros, Cliente, Modo, Produto, Servico};
use rustnf_app::notas::Notas;
use rustnf_cli::http::{roteador, Config, Estado};
use serde_json::{json, Value};

fn com_token(
    metodo: &str,
    rota: &str,
    corpo: Option<&Value>,
) -> axum::http::Request<axum::body::Body> {
    let auth = format!("Bearer {TOKEN}");
    let mut cab = vec![("authorization", auth.as_str())];
    if corpo.is_some() {
        cab.push(("content-type", "application/json"));
    }
    requisicao(
        metodo,
        rota,
        &cab,
        corpo
            .map(|c| c.to_string().into_bytes())
            .unwrap_or_default(),
    )
}

fn sem_token(metodo: &str, rota: &str) -> axum::http::Request<axum::body::Body> {
    requisicao(metodo, rota, &[], Vec::new())
}

async fn chamar(
    app: &Router,
    metodo: &str,
    rota: &str,
    corpo: Option<&Value>,
) -> (StatusCode, Value) {
    let (st, _, resp) = enviar(app, com_token(metodo, rota, corpo)).await;
    (st, json_do_corpo(&resp))
}

fn confeitaria() -> Value {
    json!({
        "apelido": "confeitaria",
        "documento": "11.222.333/0001-81",
        "nome": "Confeitaria Doce Vida LTDA",
        "endereco": {"cmun": "3550308", "cep": "01001-000", "logradouro": "Rua A", "numero": "10", "bairro": "Centro"}
    })
}

/// A pasta de notas com o cliente e o servico da maioria dos testes.
fn semear(pasta: &std::path::Path) {
    let cad = Cadastros::abrir(pasta).unwrap();
    let c = cad.clientes();
    c.gravar(
        serde_json::from_value::<Cliente>(json!({
            "apelido": "cliente-teste", "documento": "52998224725", "nome": "Cliente Teste",
            "inscricao_municipal": "998877", "email": "cliente@exemplo.com.br"
        }))
        .unwrap(),
        Modo::Criar,
    )
    .unwrap();
    c.gravar(
        serde_json::from_value::<Cliente>(json!({
            "apelido": "pao-quente", "documento": "11222333000181", "nome": "Padaria Pao Quente LTDA",
            "inscricao_estadual": "ISENTO",
            "endereco": {"cmun": "3550308", "cep": "01001000", "logradouro": "Rua A", "numero": "10",
                         "bairro": "Centro", "municipio": "Sao Paulo"}
        }))
        .unwrap(),
        Modo::Criar,
    )
    .unwrap();
    c.gravar(
        serde_json::from_value::<Cliente>(json!({
            "apelido": "pao-centro", "documento": "12345678909", "nome": "Pao Centro"
        }))
        .unwrap(),
        Modo::Criar,
    )
    .unwrap();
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

/// O pedido que so' diz quem e o cliente e qual o servico.
fn pedido_por_referencia() -> Value {
    json!({
        "cliente": "cliente-teste",
        "servico": "revisao",
        "valores": {"total": {"percentual_sn": "4.50"}},
        "emissao": "2026-10-02T10:00:00",
        "competencia": "2026-10-01"
    })
}

struct Cenario {
    _pasta: Pasta,
    app: Router,
    gravador: Gravador,
    notas: Notas,
}

fn cenario(respostas: Vec<(&'static str, String, Resp)>) -> Cenario {
    let pasta = Pasta::nova();
    let caminho = pasta.caminho("notas");
    let notas = Notas::abrir(&caminho).unwrap();
    notas.confirmar_numero("1", 41).unwrap();
    semear(&caminho);
    let gravador = Gravador::novo(respostas);
    let app = app_emissao_com_pasta(gravador.clone(), &caminho);
    Cenario {
        _pasta: pasta,
        app,
        gravador,
        notas,
    }
}

#[tokio::test]
async fn todas_as_rotas_de_cadastro_exigem_o_token() {
    let c = cenario(vec![]);
    let rotas = [
        ("GET", "/clientes"),
        ("GET", "/clientes/confeitaria"),
        ("PUT", "/clientes/confeitaria"),
        ("DELETE", "/clientes/confeitaria"),
        ("POST", "/clientes/importar"),
        ("GET", "/servicos"),
        ("GET", "/servicos/revisao"),
        ("PUT", "/servicos/revisao"),
        ("DELETE", "/servicos/revisao"),
        ("POST", "/servicos/importar"),
        ("GET", "/produtos"),
        ("GET", "/produtos/cafe"),
        ("PUT", "/produtos/cafe"),
        ("DELETE", "/produtos/cafe"),
        ("POST", "/produtos/importar"),
    ];
    for (metodo, rota) in rotas {
        // sem token e com token errado: 401 e nenhum dado
        let (st, _, corpo) = enviar(&c.app, sem_token(metodo, rota)).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{metodo} {rota}");
        let texto = String::from_utf8_lossy(&corpo);
        assert!(
            !texto.contains("52998224725") && !texto.contains("Cliente Teste"),
            "{texto}"
        );
        let errado = requisicao(
            metodo,
            rota,
            &[("authorization", "Bearer errado-errado-errado-errado-errado")],
            vec![],
        );
        let (st, _, _) = enviar(&c.app, errado).await;
        assert_eq!(
            st,
            StatusCode::UNAUTHORIZED,
            "{metodo} {rota} com token errado"
        );
    }
    // nada foi apagado nem gravado pelas chamadas recusadas
    let cad = Cadastros::abrir(c.notas.pasta()).unwrap();
    assert_eq!(cad.clientes().listar("").unwrap().len(), 3);
    assert_eq!(cad.servicos().listar("").unwrap().len(), 1);
}

#[tokio::test]
async fn servidor_so_de_leitura_nao_tem_as_rotas_de_cadastro() {
    let app = roteador(Estado::somente_leitura(Config::default()));
    for rota in ["/clientes", "/servicos", "/clientes/confeitaria"] {
        let (st, _, _) = enviar(&app, sem_token("GET", rota)).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{rota}");
    }
}

#[tokio::test]
async fn sem_pasta_de_notas_o_cadastro_diz_para_configurar() {
    let gravador = Gravador::default();
    let app = app_emissao(gravador);
    let (st, v) = chamar(&app, "GET", "/clientes", None).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    assert!(
        v["erro"]["mensagem"]
            .as_str()
            .unwrap()
            .contains("configure a pasta de notas para usar cadastros"),
        "{v}"
    );
    // e o pedido por referencia, tambem
    let (st, v) = chamar(
        &app,
        "POST",
        "/emitir",
        Some(&json!({"cliente": "x", "servico": "y"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    assert!(
        v["erro"]["mensagem"]
            .as_str()
            .unwrap()
            .contains("configure a pasta de notas"),
        "{v}"
    );
}

#[tokio::test]
async fn cliente_criado_lido_trocado_e_apagado_pelo_http() {
    let c = cenario(vec![]);
    let (st, v) = chamar(&c.app, "PUT", "/clientes/confeitaria", Some(&confeitaria())).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["cliente"]["documento"], "11222333000181");
    // o mesmo apelido de novo: recusado, e o erro diz como trocar
    let (st, v) = chamar(&c.app, "PUT", "/clientes/confeitaria", Some(&confeitaria())).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    assert!(
        v["erro"]["mensagem"]
            .as_str()
            .unwrap()
            .contains("ja existe um cliente"),
        "{v}"
    );
    // outra caixa e outro acento: tambem
    let mut outro = confeitaria();
    outro["apelido"] = json!("CONFEITARIA");
    let (st, _) = chamar(&c.app, "PUT", "/clientes/CONFEITARIA", Some(&outro)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    // `?trocar=true` troca o cadastro inteiro
    let mut novo = confeitaria();
    novo["nome"] = json!("Confeitaria Nova");
    novo.as_object_mut().unwrap().remove("endereco");
    let (st, v) = chamar(
        &c.app,
        "PUT",
        "/clientes/confeitaria?trocar=true",
        Some(&novo),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let (st, v) = chamar(&c.app, "GET", "/clientes/confeitaria", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["nome"], "Confeitaria Nova");
    assert!(v.get("endereco").is_none(), "{v}");
    // trocar o que nao existe: recusado
    let (st, _) = chamar(
        &c.app,
        "PUT",
        "/clientes/fantasma?trocar=true",
        Some(&json!({"nome": "X", "documento": "52998224725"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    // apagar
    let (st, v) = chamar(&c.app, "DELETE", "/clientes/confeitaria", None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["apagado"]["apelido"], "confeitaria");
    let (st, v) = chamar(&c.app, "DELETE", "/clientes/confeitaria", None).await;
    assert_eq!(st, StatusCode::NOT_FOUND, "{v}");
    let (st, _) = chamar(&c.app, "GET", "/clientes/confeitaria", None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn o_apelido_do_corpo_tem_de_ser_o_da_rota_e_o_documento_ruim_e_recusado() {
    let c = cenario(vec![]);
    let (st, v) = chamar(&c.app, "PUT", "/clientes/outro", Some(&confeitaria())).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    assert!(
        v["erro"]["mensagem"]
            .as_str()
            .unwrap()
            .contains("difere do da rota"),
        "{v}"
    );
    let mut ruim = confeitaria();
    ruim["documento"] = json!("11222333000182");
    let (st, v) = chamar(&c.app, "PUT", "/clientes/confeitaria", Some(&ruim)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(
        v["erro"]["mensagem"]
            .as_str()
            .unwrap()
            .contains("digito verificador"),
        "{v}"
    );
    // o apelido vem da rota quando o corpo nao o traz; campo desconhecido e' recusado
    let (st, v) = chamar(
        &c.app,
        "PUT",
        "/clientes/sem-apelido-no-corpo",
        Some(&json!({"nome": "X", "documento": "52998224725"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let (st, v) = chamar(
        &c.app,
        "PUT",
        "/clientes/z",
        Some(&json!({"nome": "X", "documento": "52998224725", "cpf": "1"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    let (st, _) = chamar(&c.app, "PUT", "/clientes/z", Some(&json!([1]))).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_lista_mascara_o_documento_e_a_busca_entende_acento_e_percentual() {
    let c = cenario(vec![]);
    let (st, v) = chamar(&c.app, "GET", "/clientes", None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let apelidos: Vec<&str> = v["clientes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["apelido"].as_str().unwrap())
        .collect();
    assert_eq!(apelidos, ["cliente-teste", "pao-centro", "pao-quente"]);
    assert_eq!(v["clientes"][0]["documento"], "529.***.***-25");
    assert!(!v.to_string().contains("52998224725"), "{v}");
    // busca por parte do nome, com acento e espaco codificados
    let (_, v) = chamar(&c.app, "GET", "/clientes?busca=P%C3%83O%20Quente", None).await;
    assert_eq!(v["clientes"].as_array().unwrap().len(), 1, "{v}");
    let (_, v) = chamar(&c.app, "GET", "/clientes?busca=pao+centro", None).await;
    assert_eq!(v["clientes"][0]["apelido"], "pao-centro");
    let (_, v) = chamar(&c.app, "GET", "/clientes?busca=nadaquever", None).await;
    assert_eq!(v["clientes"], json!([]));
    // o servico
    let (_, v) = chamar(&c.app, "GET", "/servicos", None).await;
    assert_eq!(v["servicos"][0]["codigo"], "revisao");
    assert_eq!(v["servicos"][0]["valor"], "150.00");
}

#[tokio::test]
async fn mostrar_por_nome_ambiguo_lista_os_candidatos_e_nao_escolhe() {
    let c = cenario(vec![]);
    let (st, v) = chamar(&c.app, "GET", "/clientes/pao", None).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    let m = v["erro"]["mensagem"].as_str().unwrap();
    assert!(
        m.contains("casa com 2 cadastros")
            && m.contains("11.***.***/****-81")
            && m.contains("123.***.***-09"),
        "{m}"
    );
    assert!(
        !m.contains("11222333000181") && !m.contains("12345678909"),
        "{m}"
    );
    // por nome unico, pelo documento e pelo apelido: acha
    for referencia in ["quente", "11.222.333%2F0001-81", "Pao-Quente"] {
        let (st, v) = chamar(&c.app, "GET", &format!("/clientes/{referencia}"), None).await;
        assert_eq!(st, StatusCode::OK, "{referencia}: {v}");
        assert_eq!(v["apelido"], "pao-quente");
    }
    let (st, _) = chamar(&c.app, "GET", "/clientes/ninguem", None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn importar_csv_e_json_pelo_http_tudo_ou_nada() {
    let c = cenario(vec![]);
    let csv = "apelido;documento;nome\r\nana;52998224725;Ana\r\nbia;12345678909;Bia\r\n";
    let req = |rota: &str, corpo: &str| {
        let auth = format!("Bearer {TOKEN}");
        requisicao(
            "POST",
            rota,
            &[("authorization", auth.as_str())],
            corpo.as_bytes().to_vec(),
        )
    };
    let (st, _, resp) = enviar(&c.app, req("/clientes/importar", csv)).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&resp));
    let v = json_do_corpo(&resp);
    assert_eq!(
        (v["criados"].as_u64(), v["substituidos"].as_u64()),
        (Some(2), Some(0))
    );
    // o mesmo arquivo de novo: o apelido que existe recusa o lote
    let (st, _, resp) = enviar(&c.app, req("/clientes/importar", csv)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(json_do_corpo(&resp)["erro"]["mensagem"]
        .as_str()
        .unwrap()
        .contains("ja existe um cliente"));
    // `?substituir=true` troca
    let (st, _, resp) = enviar(&c.app, req("/clientes/importar?substituir=true", csv)).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&resp));
    assert_eq!(json_do_corpo(&resp)["substituidos"], 2);
    // uma linha ruim: nada entra, e a mensagem diz a linha
    let ruim = "apelido;documento;nome\r\nnova;52998224725;Nova\r\nruim;123;Documento curto\r\n";
    let (st, _, resp) = enviar(&c.app, req("/clientes/importar", ruim)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let m = json_do_corpo(&resp)["erro"]["mensagem"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        m.contains("linha 3: documento") && m.contains("nada foi gravado"),
        "{m}"
    );
    let (_, v) = chamar(&c.app, "GET", "/clientes?busca=nova", None).await;
    assert_eq!(v["clientes"], json!([]));
    // JSON, com o formato dito na query
    let (st, _, resp) = enviar(
        &c.app,
        req(
            "/servicos/importar?formato=json",
            r#"[{"codigo": "troca", "descricao": "Troca de oleo", "ctribnac": "140101"}]"#,
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&resp));
    let (st, _, _) = enviar(&c.app, req("/servicos/importar?formato=xml", "x")).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn servico_pelo_http_com_ibscbs_e_valor() {
    let c = cenario(vec![]);
    let corpo = json!({"descricao": "Consulta", "ctribnac": "04.01.01", "valor": "150,5",
                       "ibscbs": {"cind_op": "100301", "cst": "000", "cclass_trib": "000001"}});
    let (st, v) = chamar(&c.app, "PUT", "/servicos/consulta", Some(&corpo)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["servico"]["ctribnac"], "040101");
    assert_eq!(v["servico"]["valor"], "150.5");
    let (st, v) = chamar(
        &c.app,
        "PUT",
        "/servicos/ruim",
        Some(&json!({"descricao": "x", "ctribnac": "12"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(
        v["erro"]["mensagem"].as_str().unwrap().contains("ctribnac"),
        "{v}"
    );
    let (st, _) = chamar(&c.app, "DELETE", "/servicos/consulta", None).await;
    assert_eq!(st, StatusCode::OK);
}

#[tokio::test]
async fn emitir_por_referencia_completa_a_dps_e_devolve_o_que_usou() {
    let (ch, autorizada) = autorizada_completa(42);
    let c = cenario(vec![("POST", "/nfse".into(), autorizada)]);
    let (st, v) = chamar(&c.app, "POST", "/emitir", Some(&pedido_por_referencia())).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "autorizada", "{v}");
    assert_eq!(v["numero_dps"], 42);
    // o que o programa usou do cadastro, com o documento mascarado
    assert_eq!(
        v["cliente"],
        json!({"apelido": "cliente-teste", "nome": "Cliente Teste", "documento": "529.***.***-25"})
    );
    assert_eq!(
        v["servico"],
        json!({"codigo": "revisao", "descricao": "Revisao"})
    );
    // a DPS enviada a Sefin tem o tomador, o servico e o valor do cadastro, e o prestador do emitente
    let xml = dps_enviada(&c.gravador, 0);
    for trecho in [
        "<CPF>52998224725</CPF>",
        "<xNome>Cliente Teste</xNome>",
        "<IM>998877</IM>",
        "<email>cliente@exemplo.com.br</email>",
        "<cTribNac>140101</cTribNac>",
        "<xDescServ>Revisao</xDescServ>",
        "<vServ>150",
        "<CNPJ>11222333000181</CNPJ>",
        "<nDPS>42</nDPS>",
    ] {
        assert!(xml.contains(trecho), "faltou {trecho} em {xml}");
    }
    assert!(c.notas.ler_xml(&ch).is_ok());
}

#[tokio::test]
async fn o_campo_explicito_do_pedido_vence_o_cadastro_na_emissao() {
    let (_, autorizada) = autorizada_completa(42);
    let c = cenario(vec![("POST", "/nfse".into(), autorizada)]);
    let mut p = pedido_por_referencia();
    p["servico"] = json!({"codigo": "revisao", "descricao": "Revisao de 10 mil km"});
    p["valores"]["servico"] = json!("99.90");
    let (st, v) = chamar(&c.app, "POST", "/emitir", Some(&p)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let xml = dps_enviada(&c.gravador, 0);
    assert!(
        xml.contains("<xDescServ>Revisao de 10 mil km</xDescServ>"),
        "{xml}"
    );
    assert!(xml.contains("<vServ>99.90</vServ>"), "{xml}");
    assert!(xml.contains("<cTribNac>140101</cTribNac>"), "{xml}");
    assert_eq!(v["servico"]["descricao"], "Revisao");
}

#[tokio::test]
async fn referencia_ambigua_ou_inexistente_recusa_sem_chamar_a_sefin() {
    let c = cenario(vec![]);
    for (campo, valor, trecho) in [
        ("cliente", "pao", "casa com 2 cadastros"),
        ("cliente", "ninguem", "'ninguem' nao cadastrado"),
        ("servico", "naoexiste", "'naoexiste' nao cadastrado"),
    ] {
        let mut p = pedido_por_referencia();
        p[campo] = json!(valor);
        let (st, v) = chamar(&c.app, "POST", "/emitir", Some(&p)).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
        let m = v["erro"]["mensagem"].as_str().unwrap();
        assert!(m.contains(trecho), "{m}");
        assert!(
            !m.contains("11222333000181") && !m.contains("12345678909"),
            "{m}"
        );
    }
    // o numero nao andou e a Sefin nao foi chamada
    assert!(c.gravador.chamadas().is_empty());
    assert_eq!(c.notas.proximo_numero("1").unwrap(), 42);
}

#[tokio::test]
async fn tomador_junto_de_cliente_e_campo_desconhecido_seguem_recusados() {
    let c = cenario(vec![]);
    let mut p = pedido_por_referencia();
    p["tomador"] = json!({"nome": "Outro", "documento": "12345678909"});
    let (st, v) = chamar(&c.app, "POST", "/emitir", Some(&p)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    assert!(
        v["erro"]["mensagem"]
            .as_str()
            .unwrap()
            .contains("use cliente ou tomador, nao os dois"),
        "{v}"
    );
    // nome errado de campo continua recusado, mesmo com o cadastro completando o resto
    let mut p = pedido_por_referencia();
    p["valorez"] = json!("10");
    let (st, v) = chamar(&c.app, "POST", "/emitir", Some(&p)).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["erro"]["campo"], "valorez");
    assert!(c.gravador.chamadas().is_empty());
}

#[tokio::test]
async fn conferir_e_montar_por_referencia_pedem_o_token_e_devolvem_o_que_usaram() {
    let c = cenario(vec![]);
    let p = pedido_por_referencia();
    for rota in ["/dps/conferir", "/dps/montar"] {
        // sem o token, o cadastro nao se abre: nem para conferir
        let (st, _, corpo) = enviar(&c.app, post_json(rota, &p)).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{rota}");
        assert!(!String::from_utf8_lossy(&corpo).contains("52998224725"));
    }
    let (st, v) = chamar(&c.app, "POST", "/dps/conferir", Some(&p)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["ok"], true);
    assert_eq!(v["cliente"]["apelido"], "cliente-teste");
    assert_eq!(v["servico"]["codigo"], "revisao");
    let (st, v) = chamar(&c.app, "POST", "/dps/montar", Some(&p)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let xml = v["xml"].as_str().unwrap();
    assert!(
        xml.contains("<CPF>52998224725</CPF>") && xml.contains("<cTribNac>140101</cTribNac>"),
        "{xml}"
    );
    // conferir nao gasta numero nem chama a Sefin
    assert!(c.gravador.chamadas().is_empty());
    assert_eq!(c.notas.proximo_numero("1").unwrap(), 42);
    // o pedido sem referencia segue aberto, como sempre foi
    let (st, _, _) = enviar(&c.app, post_json("/dps/conferir", &dps_valida())).await;
    assert_eq!(st, StatusCode::OK);
}

#[tokio::test]
async fn servidor_sem_emissao_recusa_conferir_por_referencia_em_palavras() {
    let app = app_leitura();
    let (st, _, corpo) = enviar(
        &app,
        post_json("/dps/conferir", &json!({"cliente": "x", "servico": "y"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(json_do_corpo(&corpo)["erro"]["mensagem"]
        .as_str()
        .unwrap()
        .contains("emissao e o token"));
    let (st, _, _) = enviar(&app, post_json("/dps/conferir", &dps_valida())).await;
    assert_eq!(st, StatusCode::OK);
}

#[tokio::test]
async fn nfe_por_cliente_completa_o_destinatario() {
    let p = Pasta::nova();
    semear(&p.caminho("notas"));
    let (app, gravador, notas) =
        app_nfe(&p, vec![("NFeAutorizacao4", envio("100", OK_NFE, NPROT))]);
    let mut pedido = pedido_nfe();
    pedido.as_object_mut().unwrap().remove("dest");
    pedido["cliente"] = json!("quente");
    // sem o token nao confere
    let (st, _, _) = enviar(&app, post_json("/nfe/conferir", &pedido)).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, v) = chamar(&app, "POST", "/nfe/montar", Some(&pedido)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let xml = v["xml"].as_str().unwrap();
    assert!(
        xml.contains("<CNPJ>11222333000181</CNPJ>") && xml.contains("<indIEDest>2</indIEDest>"),
        "{xml}"
    );
    assert_eq!(v["cliente"]["apelido"], "pao-quente");
    let (st, v) = chamar(&app, "POST", "/nfe/conferir", Some(&pedido)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["cliente"]["documento"], "11.***.***/****-81");
    // dest junto de cliente, e referencia ambigua: recusados antes de qualquer envio
    let mut dois = pedido.clone();
    dois["dest"] = json!({"documento": "52998224725", "nome": "X", "ind_ie_dest": 9});
    let (st, v) = chamar(&app, "POST", "/nfe/emitir", Some(&dois)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    pedido["cliente"] = json!("pao");
    let (st, v) = chamar(&app, "POST", "/nfe/emitir", Some(&pedido)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    assert_eq!(gravador.restantes(), 1);
    // emite
    pedido["cliente"] = json!("pao-quente");
    let (st, v) = chamar(&app, "POST", "/nfe/emitir", Some(&pedido)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["cliente"]["apelido"], "pao-quente");
    assert_eq!(gravador.restantes(), 0);
    assert_eq!(notas.listar().unwrap().len(), 1);
}

#[tokio::test]
async fn nfce_por_cliente_completa_o_consumidor() {
    let p = Pasta::nova();
    semear(&p.caminho("notas"));
    let (app, gravador, notas) =
        app_nfce(&p, vec![("NFeAutorizacao4", envio("100", OK_NFE, NPROT))]);
    let mut pedido = pedido_nfce();
    pedido["cliente"] = json!("cliente-teste");
    let (st, v) = chamar(&app, "POST", "/nfce/emitir", Some(&pedido)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "autorizada", "{v}");
    assert_eq!(v["cliente"]["apelido"], "cliente-teste");
    assert_eq!(gravador.restantes(), 0);
    assert_eq!(notas.listar().unwrap().len(), 1);
    // o cliente nao encontrado recusa sem gastar numero
    let mut pedido = pedido_nfce();
    pedido["cliente"] = json!("ninguem");
    let (st, v) = chamar(&app, "POST", "/nfce/emitir", Some(&pedido)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    assert_eq!(notas.listar().unwrap().len(), 1);
}

const OK_NFE: &str = "Autorizado o uso da NF-e";

/// O cafe do pedido de teste da NF-e, cadastrado como produto.
fn cafe() -> Value {
    json!({"codigo": "1", "descricao": "Cafe torrado 500g", "ncm": "09012100", "cfop": "5102", "unidade": "UN",
           "valor_unitario": "15,90", "icms": {"codigo": "102"}, "pis": {"cst": "49"}, "cofins": {"cst": "49"}})
}

/// Cadastra o cafe direto na pasta de notas (o servidor de teste da NF-e le os cadastros pela configuracao da NF-e).
fn cadastrar_cafe(pasta: &std::path::Path) {
    Cadastros::abrir(pasta)
        .unwrap()
        .produtos()
        .gravar(
            serde_json::from_value::<Produto>(cafe()).unwrap(),
            Modo::Criar,
        )
        .unwrap();
}

#[tokio::test]
async fn produto_criado_lido_e_apagado_pelo_http() {
    let c = cenario(vec![]);
    let (st, v) = chamar(&c.app, "PUT", "/produtos/1", Some(&cafe())).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let (st, v) = chamar(&c.app, "GET", "/produtos?busca=torrado", None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["produtos"][0]["valor_unitario"], "15.90", "{v}");
    let (st, v) = chamar(&c.app, "GET", "/produtos/1", None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["icms"], json!({"codigo": "102"}), "{v}");
    // o codigo do corpo tem de ser o da rota
    let (st, v) = chamar(&c.app, "PUT", "/produtos/2", Some(&cafe())).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    let (st, _) = chamar(&c.app, "DELETE", "/produtos/1", None).await;
    assert_eq!(st, StatusCode::OK);
    let (_, v) = chamar(&c.app, "GET", "/produtos", None).await;
    assert_eq!(v["produtos"], json!([]));
}

#[tokio::test]
async fn o_item_da_nfe_pelo_cadastro_de_produtos() {
    let p = Pasta::nova();
    semear(&p.caminho("notas"));
    cadastrar_cafe(&p.caminho("notas"));
    let (app, gravador, notas) =
        app_nfe(&p, vec![("NFeAutorizacao4", envio("100", OK_NFE, NPROT))]);
    // o XML do item pelo cadastro e' o mesmo do item escrito por inteiro
    // o codigo numerico fixo (cNF): sem ele, cada montagem sorteia o seu
    let mut base = pedido_nfe();
    base["codigo"] = json!(12_345_670);
    let (st, inteiro) = chamar(&app, "POST", "/nfe/montar", Some(&base)).await;
    assert_eq!(st, StatusCode::OK, "{inteiro}");
    let mut pedido = base.clone();
    pedido["itens"] = json!([{"produto": "cafe torrado", "quantidade": "2"}]);
    // sem o token o pedido com produto nao confere: o cadastro so' abre com o token
    let (st, _, _) = enviar(&app, post_json("/nfe/montar", &pedido)).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, v) = chamar(&app, "POST", "/nfe/montar", Some(&pedido)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["xml"], inteiro["xml"]);
    assert_eq!(
        v["produtos"],
        json!([{"item": 1, "codigo": "1", "descricao": "Cafe torrado 500g"}])
    );
    // produto que nao existe: recusado antes do envio, com o numero do item
    let mut ruim = pedido.clone();
    ruim["itens"][0]["produto"] = json!("acucar");
    let (st, v) = chamar(&app, "POST", "/nfe/emitir", Some(&ruim)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    assert!(v.to_string().contains("itens[1].produto"), "{v}");
    assert_eq!(gravador.restantes(), 1);
    // emite
    let (st, v) = chamar(&app, "POST", "/nfe/emitir", Some(&pedido)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["produtos"][0]["codigo"], "1", "{v}");
    assert_eq!(gravador.restantes(), 0);
    assert_eq!(notas.listar().unwrap().len(), 1);
}

#[tokio::test]
async fn nfce_pelo_produto_completa_o_item() {
    let p = Pasta::nova();
    semear(&p.caminho("notas"));
    cadastrar_cafe(&p.caminho("notas"));
    let (app, gravador, notas) =
        app_nfce(&p, vec![("NFeAutorizacao4", envio("100", OK_NFE, NPROT))]);
    let mut pedido = pedido_nfce();
    pedido["itens"] = json!([{"produto": "1", "quantidade": "2"}]);
    let (st, v) = chamar(&app, "POST", "/nfce/emitir", Some(&pedido)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "autorizada", "{v}");
    assert_eq!(v["produtos"][0]["item"], 1, "{v}");
    assert_eq!(gravador.restantes(), 0);
    assert_eq!(notas.listar().unwrap().len(), 1);
}
