// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O agente de IA que PEDE e a pessoa que CONFIRMA: perfis de token, pedidos aguardando, limites e o registro de quem
//! pediu o que. Tudo em memoria, sobre o emissor de teste e uma pasta temporaria; nenhum teste chama a Sefin.

mod comum;

use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use axum::Router;
use comum::*;
use rustnf_app::cadastros::{Cadastros, Cliente, Modo, Servico};
use rustnf_app::config::Limites as LimitesConfig;
use rustnf_app::limites::{hoje, Limites};
use rustnf_app::notas::{Notas, Registro, Situacao};
use rustnf_cli::acesso::{Classe, Contexto, Perfil, Tokens};
use rustnf_cli::http::{roteador, Config, Estado, Token};
use serde_json::{json, Value};

const TOKEN_PREPARAR: &str = "token-de-preparar-com-bem-mais-de-trinta-e-dois-caracteres";
const TOKEN_LEITURA: &str = "token-de-leitura-com-bem-mais-de-trinta-e-dois-caracteres";

struct Cenario {
    _pasta: Pasta,
    caminho: PathBuf,
    app: Router,
    gravador: Gravador,
}

fn semear(pasta: &Path) {
    let cad = Cadastros::abrir(pasta).unwrap();
    cad.clientes()
        .gravar(
            serde_json::from_value::<Cliente>(json!({
                "apelido": "cliente-teste", "documento": "52998224725", "nome": "Cliente Teste",
                "inscricao_municipal": "998877", "email": "cliente@exemplo.com.br"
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

fn estado(gravador: &Gravador, caminho: &Path, limites: &LimitesConfig) -> Estado {
    let tokens = Tokens::com(
        Token::novo(TOKEN.into()).unwrap(),
        Some(Token::novo(TOKEN_PREPARAR.into()).unwrap()),
        Some(Token::novo(TOKEN_LEITURA.into()).unwrap()),
    )
    .unwrap();
    Estado::com_emissao(
        Config::default(),
        emissor_de_teste(gravador.clone()),
        Token::novo(TOKEN.into()).unwrap(),
    )
    .com_tokens(tokens)
    .com_emitente(config_de_exemplo().emitente)
    .com_notas(Some(Notas::abrir(caminho).unwrap()))
    .com_agente(Limites::da_config(limites).unwrap(), 24)
}

fn cenario(respostas: Vec<(&'static str, String, Resp)>, limites: &LimitesConfig) -> Cenario {
    cenario_com(respostas, limites, std::time::Duration::ZERO)
}

/// Como `cenario`, com o "envio" demorando `atraso`: duas confirmacoes de verdade ao mesmo tempo.
fn cenario_com(
    respostas: Vec<(&'static str, String, Resp)>,
    limites: &LimitesConfig,
    atraso: std::time::Duration,
) -> Cenario {
    let pasta = Pasta::nova();
    let caminho = pasta.caminho("notas");
    Notas::abrir(&caminho)
        .unwrap()
        .confirmar_numero("1", 41)
        .unwrap();
    semear(&caminho);
    let gravador = Gravador::novo(respostas).com_atraso(atraso);
    let app = roteador(estado(&gravador, &caminho, limites));
    Cenario {
        _pasta: pasta,
        caminho,
        app,
        gravador,
    }
}

fn sem_limites() -> LimitesConfig {
    LimitesConfig::default()
}

fn duas_notas() -> Vec<(&'static str, String, Resp)> {
    vec![
        ("POST", "/nfse".into(), autorizada_completa(42).1),
        ("POST", "/nfse".into(), autorizada_completa(43).1),
    ]
}

async fn chamar(
    app: &Router,
    metodo: &str,
    rota: &str,
    token: Option<&str>,
    corpo: Option<&Value>,
    extra: &[(&str, &str)],
) -> (StatusCode, Value) {
    let auth = token.map(|t| format!("Bearer {t}"));
    let mut cab: Vec<(&str, &str)> = extra.to_vec();
    if let Some(a) = auth.as_deref() {
        cab.push(("authorization", a));
    }
    if corpo.is_some() {
        cab.push(("content-type", "application/json"));
    }
    let req = requisicao(
        metodo,
        rota,
        &cab,
        corpo
            .map(|c| c.to_string().into_bytes())
            .unwrap_or_default(),
    );
    let (st, _, resp) = enviar(app, req).await;
    (st, json_do_corpo(&resp))
}

fn pedido_por_referencia() -> Value {
    json!({
        "cliente": "cliente-teste",
        "servico": "revisao",
        "valores": {"total": {"percentual_sn": "4.50"}},
        "emissao": "2026-10-02T10:00:00",
        "competencia": "2026-10-01"
    })
}

/// Prepara o pedido padrao com o token de preparar e devolve o id.
async fn preparar(c: &Cenario) -> String {
    let (st, v) = chamar(
        &c.app,
        "POST",
        "/emitir",
        Some(TOKEN_PREPARAR),
        Some(&pedido_por_referencia()),
        &[("x-rustnf-solicitante", "agente-de-teste")],
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED, "{v}");
    v["id"].as_str().unwrap().to_string()
}

fn envios_da_nfse(gravador: &Gravador) -> usize {
    gravador
        .chamadas()
        .iter()
        .filter(|(m, u)| m == "POST" && u.contains("/nfse"))
        .count()
}

fn arquivo_do_pedido(c: &Cenario, id: &str) -> PathBuf {
    c.caminho.join("aguardando").join(format!("{id}.json"))
}

fn linhas_da_trilha(c: &Cenario) -> Vec<Value> {
    let mut todas = Vec::new();
    let pasta = c.caminho.join("trilha");
    if let Ok(entradas) = std::fs::read_dir(pasta) {
        for e in entradas.flatten() {
            let texto = std::fs::read_to_string(e.path()).unwrap();
            todas.extend(
                texto
                    .lines()
                    .map(|l| serde_json::from_str::<Value>(l).unwrap()),
            );
        }
    }
    todas
}

fn gravar_nota_de_hoje(caminho: &Path, n: u64, valor: &str, situacao: Situacao) {
    let chave =
        rustnf::chave_dfe::montar_nfse(3_550_308, "11222333000181", 900 + n, "2611", Some(1), 2)
            .unwrap();
    Notas::abrir(caminho)
        .unwrap()
        .guardar(
            &Registro {
                chave,
                numero: n.to_string(),
                serie: "1".into(),
                numero_dps: "1".into(),
                emissao: format!("{}T09:00:00-03:00", hoje()),
                valor_servico: valor.into(),
                situacao,
                tomador_documento: String::new(),
                tomador_nome: String::new(),
            },
            "<a/>",
        )
        .unwrap();
}

// ------------------------------------------------------------------------------------------------ perfis (HTTP)

#[tokio::test]
async fn os_tres_perfis_nas_rotas() {
    let c = cenario(vec![], &sem_limites());
    // 401: sem token, em toda classe
    for (m, r) in [
        ("GET", "/clientes"),
        ("POST", "/emitir"),
        ("PUT", "/clientes/x"),
        ("GET", "/aguardando"),
        ("POST", "/aguardando/0123456789abcdef/confirmar"),
        ("GET", "/trilha"),
    ] {
        let (st, v) = chamar(&c.app, m, r, None, None, &[]).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{m} {r}: {v}");
    }
    // 401: token que nao e' de perfil nenhum
    let (st, _) = chamar(
        &c.app,
        "GET",
        "/clientes",
        Some("x-errado-com-mais-de-trinta-e-dois-caracteres"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    // leitura: le (200) e nada mais (403)
    for (m, r) in [
        ("GET", "/clientes"),
        ("GET", "/aguardando"),
        ("GET", "/nfce/status"),
    ] {
        let (st, v) = chamar(&c.app, m, r, Some(TOKEN_LEITURA), None, &[]).await;
        assert_ne!(st, StatusCode::FORBIDDEN, "{m} {r}: {v}");
        assert_ne!(st, StatusCode::UNAUTHORIZED, "{m} {r}: {v}");
    }
    for (m, r, corpo) in [
        ("POST", "/emitir", Some(pedido_por_referencia())),
        ("PUT", "/clientes/x", Some(json!({}))),
        ("POST", "/cancelar", Some(json!({}))),
        ("POST", "/nfe/emitir", Some(json!({}))),
        ("POST", "/aguardando/0123456789abcdef/confirmar", None),
        ("GET", "/trilha", None),
    ] {
        let (st, v) = chamar(&c.app, m, r, Some(TOKEN_LEITURA), corpo.as_ref(), &[]).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{m} {r}: {v}");
        assert_eq!(v["erro"]["codigo"], "sem_permissao");
    }
    let (_, v) = chamar(
        &c.app,
        "POST",
        "/emitir",
        Some(TOKEN_LEITURA),
        Some(&pedido_por_referencia()),
        &[],
    )
    .await;
    assert!(
        v["erro"]["mensagem"].as_str().unwrap().contains("so' le"),
        "{v}"
    );
    // preparar: grava cadastro e PEDE (202), mas nao decide nem le o registro
    let (st, v) = chamar(
        &c.app,
        "POST",
        "/emitir",
        Some(TOKEN_PREPARAR),
        Some(&pedido_por_referencia()),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED, "{v}");
    for (m, r) in [
        ("POST", "/aguardando/0123456789abcdef/confirmar"),
        ("POST", "/aguardando/0123456789abcdef/recusar"),
        ("GET", "/trilha"),
    ] {
        let (st, v) = chamar(
            &c.app,
            m,
            r,
            Some(TOKEN_PREPARAR),
            Some(&json!({"motivo": "x"})),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{m} {r}: {v}");
    }
    // emitir: tudo
    let (st, v) = chamar(&c.app, "GET", "/trilha", Some(TOKEN), None, &[]).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(envios_da_nfse(&c.gravador), 0);
}

// ------------------------------------------------------------------------------------- pedido aguardando (HTTP)

#[tokio::test]
async fn preparar_guarda_o_pedido_sem_chamar_o_emissor_e_mascara_o_documento() {
    let c = cenario(duas_notas(), &sem_limites());
    let (st, v) = chamar(
        &c.app,
        "POST",
        "/emitir",
        Some(TOKEN_PREPARAR),
        Some(&pedido_por_referencia()),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED, "{v}");
    assert_eq!(v["estado"], "aguardando");
    assert_eq!(v["mensagem"], "aguardando a confirmacao de uma pessoa");
    let id = v["id"].as_str().unwrap();
    assert_eq!(id.len(), 16);
    assert!(v["valido_ate"].as_str().unwrap().ends_with('Z'));
    assert_eq!(v["ambiente"], "producao restrita: teste");
    assert_eq!(v["valor_total"], "150.00");
    assert_eq!(v["cliente"]["nome"], "Cliente Teste");
    assert_eq!(v["cliente"]["documento"], "529.***.***-25");
    assert!(
        !v.to_string().contains("52998224725"),
        "documento inteiro na previa: {v}"
    );
    // nada foi para a Sefin
    assert!(c.gravador.chamadas().is_empty());
    assert!(arquivo_do_pedido(&c, id).exists());
    // o agente acompanha pela leitura
    let (st, m) = chamar(
        &c.app,
        "GET",
        &format!("/aguardando/{id}"),
        Some(TOKEN_LEITURA),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{m}");
    assert_eq!(m["estado"], "aguardando");
}

#[tokio::test]
async fn se_a_conferencia_recusa_nao_cria_aguardando() {
    let c = cenario(vec![], &sem_limites());
    let mut p = pedido_por_referencia();
    p["servico"] = json!("nao-existe");
    let (st, v) = chamar(
        &c.app,
        "POST",
        "/emitir",
        Some(TOKEN_PREPARAR),
        Some(&p),
        &[],
    )
    .await;
    assert!(st.is_client_error(), "{v}");
    assert!(
        !c.caminho.join("aguardando").exists()
            || std::fs::read_dir(c.caminho.join("aguardando"))
                .unwrap()
                .count()
                == 0
    );
}

#[tokio::test]
async fn cadastro_alterado_depois_nao_muda_o_pedido() {
    let c = cenario(duas_notas(), &sem_limites());
    let id = preparar(&c).await;
    // o cadastro muda DEPOIS do pedido
    let cad = Cadastros::abrir(&c.caminho).unwrap();
    cad.clientes()
        .gravar(
            serde_json::from_value::<Cliente>(json!({
                "apelido": "cliente-teste", "documento": "52998224725", "nome": "Nome Trocado"
            }))
            .unwrap(),
            Modo::Trocar,
        )
        .unwrap();
    let (st, v) = chamar(
        &c.app,
        "POST",
        &format!("/aguardando/{id}/confirmar"),
        Some(TOKEN),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["aguardando"]["estado"], "confirmado");
    let xml = dps_enviada(&c.gravador, 0);
    assert!(xml.contains("<xNome>Cliente Teste</xNome>"), "{xml}");
    assert!(!xml.contains("Nome Trocado"), "{xml}");
}

#[tokio::test]
async fn confirmar_executa_uma_vez_em_sequencia_e_em_paralelo() {
    let c = cenario(duas_notas(), &sem_limites());
    // em sequencia
    let a = preparar(&c).await;
    let (st, v) = chamar(
        &c.app,
        "POST",
        &format!("/aguardando/{a}/confirmar"),
        Some(TOKEN),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "autorizada", "{v}");
    let (st, v) = chamar(
        &c.app,
        "POST",
        &format!("/aguardando/{a}/confirmar"),
        Some(TOKEN),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    assert!(
        v["erro"]["mensagem"]
            .as_str()
            .unwrap()
            .contains("já foi confirmado"),
        "{v}"
    );
    assert_eq!(envios_da_nfse(&c.gravador), 1);
    // em paralelo, com o envio demorando: as duas chamadas se sobrepoem de verdade
    let c = cenario_com(
        duas_notas(),
        &sem_limites(),
        std::time::Duration::from_millis(400),
    );
    let b = preparar(&c).await;
    let rota = format!("/aguardando/{b}/confirmar");
    let ((s1, _), (s2, _)) = tokio::join!(
        chamar(&c.app, "POST", &rota, Some(TOKEN), None, &[]),
        chamar(&c.app, "POST", &rota, Some(TOKEN), None, &[]),
    );
    let mut ss = [s1, s2];
    ss.sort();
    assert_eq!(ss, [StatusCode::OK, StatusCode::BAD_REQUEST]);
    assert_eq!(
        envios_da_nfse(&c.gravador),
        1,
        "o pedido paralelo enviou duas vezes"
    );
    // o pedido guardado diz o que aconteceu
    let (_, m) = chamar(
        &c.app,
        "GET",
        &format!("/aguardando/{b}"),
        Some(TOKEN_LEITURA),
        None,
        &[],
    )
    .await;
    assert_eq!(m["estado"], "confirmado");
    assert!(m["documento"].as_str().is_some(), "{m}");
}

#[tokio::test]
async fn expirado_recusado_e_ja_decidido_nao_confirmam() {
    let c = cenario(duas_notas(), &sem_limites());
    // expirado: a validade passou
    let a = preparar(&c).await;
    let caminho = arquivo_do_pedido(&c, &a);
    let mut v: Value = serde_json::from_slice(&std::fs::read(&caminho).unwrap()).unwrap();
    v["valido_ate"] = json!("2020-01-01T00:00:00Z");
    std::fs::write(&caminho, v.to_string()).unwrap();
    let (st, e) = chamar(
        &c.app,
        "POST",
        &format!("/aguardando/{a}/confirmar"),
        Some(TOKEN),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["erro"]["mensagem"].as_str().unwrap().contains("expirou"),
        "{e}"
    );
    let (_, m) = chamar(
        &c.app,
        "GET",
        &format!("/aguardando/{a}"),
        Some(TOKEN_LEITURA),
        None,
        &[],
    )
    .await;
    assert_eq!(m["estado"], "expirado");
    // recusado
    let b = preparar(&c).await;
    let (st, r) = chamar(
        &c.app,
        "POST",
        &format!("/aguardando/{b}/recusar"),
        Some(TOKEN),
        Some(&json!({"motivo": "valor errado"})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{r}");
    assert_eq!(r["estado"], "recusado");
    let (st, e) = chamar(
        &c.app,
        "POST",
        &format!("/aguardando/{b}/confirmar"),
        Some(TOKEN),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["erro"]["mensagem"].as_str().unwrap().contains("recusado"),
        "{e}"
    );
    let (_, m) = chamar(
        &c.app,
        "GET",
        &format!("/aguardando/{b}"),
        Some(TOKEN_LEITURA),
        None,
        &[],
    )
    .await;
    assert_eq!(m["motivo"], "valor errado");
    // id que nao e' do programa
    let (st, _) = chamar(
        &c.app,
        "POST",
        "/aguardando/..%2Fx/confirmar",
        Some(TOKEN),
        None,
        &[],
    )
    .await;
    assert!(st.is_client_error());
    assert_eq!(envios_da_nfse(&c.gravador), 0);
}

// ------------------------------------------------------------------------------------------------------ limites

fn limites(nota: &str, dia: &str, notas: Option<u32>) -> LimitesConfig {
    LimitesConfig {
        valor_maximo_nota: nota.into(),
        valor_maximo_dia: dia.into(),
        notas_maximo_dia: notas,
    }
}

#[tokio::test]
async fn limite_por_nota_recusa_cedo_com_o_numero_que_estourou_em_todo_perfil() {
    let c = cenario(duas_notas(), &limites("100,00", "", None));
    for token in [TOKEN_PREPARAR, TOKEN] {
        let (st, v) = chamar(
            &c.app,
            "POST",
            "/emitir",
            Some(token),
            Some(&pedido_por_referencia()),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        let m = v["erro"]["mensagem"].as_str().unwrap();
        assert!(m.contains("R$ 150,00") && m.contains("R$ 100,00"), "{m}");
    }
    assert!(c.gravador.chamadas().is_empty());
    assert!(
        !c.caminho.join("aguardando").exists()
            || std::fs::read_dir(c.caminho.join("aguardando"))
                .unwrap()
                .count()
                == 0
    );
}

#[tokio::test]
async fn limite_do_dia_conta_a_cancelada() {
    let c = cenario(duas_notas(), &limites("", "200,00", None));
    gravar_nota_de_hoje(&c.caminho, 1, "100.00", Situacao::Cancelada);
    let (st, v) = chamar(
        &c.app,
        "POST",
        "/emitir",
        Some(TOKEN_PREPARAR),
        Some(&pedido_por_referencia()),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert!(
        v["erro"]["mensagem"]
            .as_str()
            .unwrap()
            .contains("já saiu R$ 100,00"),
        "{v}"
    );
    // sem a nota de hoje, cabe, e a previa diz quanto ja saiu
    let c2 = cenario(duas_notas(), &limites("", "200,00", None));
    let (st, v) = chamar(
        &c2.app,
        "POST",
        "/emitir",
        Some(TOKEN_PREPARAR),
        Some(&pedido_por_referencia()),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED, "{v}");
    assert_eq!(v["limites"]["ja_saiu_hoje"], "R$ 0,00");
}

#[tokio::test]
async fn limite_de_quantidade_do_dia() {
    let c = cenario(duas_notas(), &limites("", "", Some(1)));
    gravar_nota_de_hoje(&c.caminho, 1, "10.00", Situacao::Autorizada);
    let (st, v) = chamar(
        &c.app,
        "POST",
        "/emitir",
        Some(TOKEN),
        Some(&pedido_por_referencia()),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert!(
        v["erro"]["mensagem"]
            .as_str()
            .unwrap()
            .contains("limite de notas do dia"),
        "{v}"
    );
    assert_eq!(envios_da_nfse(&c.gravador), 0);
}

#[tokio::test]
async fn limite_vale_de_novo_na_confirmacao_e_a_pessoa_pode_passar_por_cima() {
    let gravador_notas = duas_notas();
    let c = cenario(gravador_notas, &limites("", "200,00", None));
    let id = preparar(&c).await;
    // depois do pedido, outra nota saiu e o dia estourou
    gravar_nota_de_hoje(&c.caminho, 1, "100.00", Situacao::Autorizada);
    let (st, v) = chamar(
        &c.app,
        "POST",
        &format!("/aguardando/{id}/confirmar"),
        Some(TOKEN),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(envios_da_nfse(&c.gravador), 0);
    let (_, m) = chamar(
        &c.app,
        "GET",
        &format!("/aguardando/{id}"),
        Some(TOKEN_LEITURA),
        None,
        &[],
    )
    .await;
    assert_eq!(
        m["estado"], "aguardando",
        "recusa por limite nao gasta o pedido"
    );
    // a pessoa, na linha de comando, passa por cima (--acima-do-limite) e isso vai para o registro
    let estado = estado(&c.gravador, &c.caminho, &limites("", "200,00", None));
    let mut ctx = Contexto::local();
    ctx.acima_do_limite = true;
    let (a, s) = estado.confirmar(&ctx, &id).await.unwrap();
    assert!(s.erro.is_none(), "{s:?}");
    assert_eq!(a.estado.texto(), "confirmado");
    assert_eq!(envios_da_nfse(&c.gravador), 1);
    let linhas = linhas_da_trilha(&c);
    assert!(
        linhas
            .iter()
            .any(|l| l["acao"] == "acima_do_limite" && l["alvo"] == id.as_str()),
        "{linhas:?}"
    );
}

#[tokio::test]
async fn emissao_direta_pela_linha_de_comando_nao_tem_limite() {
    let pasta = Pasta::nova();
    let caminho = pasta.caminho("notas");
    let base = std::fs::read_to_string(exemplo()).unwrap();
    let toml = format!(
        "{}\n[limites]\nvalor_maximo_nota = '1,00'\n",
        base.replace(
            "pasta = \"notas\"",
            &format!("pasta = '{}'", caminho.display())
        )
    );
    let arquivo = pasta.escrever("rustnf.toml", toml.as_bytes());
    let efetiva = rustnf_app::config::Efetiva::carregar(Some(Path::new(&arquivo))).unwrap();
    let gravador = Gravador::novo(vec![("POST", "/nfse".into(), autorizada_completa(1).1)]);
    let emissor = emissor_de_teste(gravador.clone());
    let r = rustnf_cli::cli::emitir_valor(emissor.as_ref(), pedido_sem_emitente(), &efetiva, None)
        .await;
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(envios_da_nfse(&gravador), 1);
}

// ----------------------------------------------------------------------------------------------- registro (trilha)

#[tokio::test]
async fn o_registro_tem_uma_linha_por_acao_e_nenhum_segredo() {
    let c = cenario(duas_notas(), &sem_limites());
    let id = preparar(&c).await;
    chamar(
        &c.app,
        "POST",
        &format!("/aguardando/{id}/confirmar"),
        Some(TOKEN),
        None,
        &[("x-rustnf-solicitante", "ana")],
    )
    .await;
    chamar(
        &c.app,
        "POST",
        "/emitir",
        Some(TOKEN_LEITURA),
        Some(&pedido_por_referencia()),
        &[],
    )
    .await;
    chamar(
        &c.app,
        "DELETE",
        "/clientes/cliente-teste",
        Some(TOKEN_PREPARAR),
        None,
        &[],
    )
    .await;
    let linhas = linhas_da_trilha(&c);
    let acoes = |acao: &str, fase: &str| {
        linhas
            .iter()
            .filter(|l| l["acao"] == acao && l["fase"] == fase)
            .count()
    };
    assert_eq!(acoes("emitir_nfse", "pedido"), 1);
    assert_eq!(acoes("emitir_nfse", "resultado"), 1);
    assert_eq!(acoes("confirmar_aguardando", "pedido"), 1);
    assert_eq!(acoes("confirmar_aguardando", "resultado"), 1);
    assert_eq!(acoes("apagar_cliente", "pedido"), 1);
    assert_eq!(acoes("apagar_cliente", "resultado"), 1);
    // a recusa por perfil
    assert!(
        linhas.iter().any(|l| l["perfil"] == "leitura"
            && l["resultado"] == "recusado"
            && l["codigo"] == "perfil"),
        "{linhas:?}"
    );
    // o solicitante e' o declarado, marcado como tal; o perfil e' o nome, nunca o token
    let criacao = linhas
        .iter()
        .find(|l| l["acao"] == "emitir_nfse" && l["fase"] == "pedido")
        .unwrap();
    assert_eq!(criacao["solicitante"]["nome"], "agente-de-teste");
    assert_eq!(criacao["solicitante"]["declarado"], true);
    assert_eq!(criacao["perfil"], "preparar");
    assert_eq!(criacao["face"], "http");
    let confirmacao = linhas
        .iter()
        .find(|l| l["acao"] == "confirmar_aguardando" && l["fase"] == "pedido")
        .unwrap();
    assert_eq!(confirmacao["solicitante"]["nome"], "ana");
    assert_eq!(confirmacao["alvo"], id.as_str());
    // nada de segredo, documento inteiro nem XML no arquivo
    let bruto: String = std::fs::read_dir(c.caminho.join("trilha"))
        .unwrap()
        .flatten()
        .map(|e| std::fs::read_to_string(e.path()).unwrap())
        .collect();
    for proibido in [
        TOKEN,
        TOKEN_PREPARAR,
        TOKEN_LEITURA,
        "52998224725",
        "529.",
        "<?xml",
        "<NFSe",
        "<DPS",
        "Rua ",
    ] {
        assert!(
            !bruto.contains(proibido),
            "a trilha tem {proibido}: {bruto}"
        );
    }
    // `GET /trilha` devolve o que esta no arquivo
    let (st, v) = chamar(&c.app, "GET", "/trilha", Some(TOKEN), None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["linhas"].as_array().unwrap().len(), linhas.len(), "{v}");
}

#[tokio::test]
async fn sem_o_registro_o_efeito_nao_acontece() {
    let c = cenario(duas_notas(), &sem_limites());
    // um ARQUIVO no lugar da pasta `trilha`: nao ha como gravar
    std::fs::write(c.caminho.join("trilha"), b"x").unwrap();
    let (st, v) = chamar(
        &c.app,
        "POST",
        "/emitir",
        Some(TOKEN),
        Some(&pedido_por_referencia()),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::INTERNAL_SERVER_ERROR, "{v}");
    assert_eq!(envios_da_nfse(&c.gravador), 0);
    let (st, _) = chamar(
        &c.app,
        "POST",
        "/emitir",
        Some(TOKEN_PREPARAR),
        Some(&pedido_por_referencia()),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        !c.caminho.join("aguardando").exists()
            || std::fs::read_dir(c.caminho.join("aguardando"))
                .unwrap()
                .count()
                == 0
    );
}

// ------------------------------------------------------------------------------------------------------- MCP

const MODERNA: &str = "2026-07-28";

async fn mcp(
    app: &Router,
    token: Option<&str>,
    metodo: &str,
    mut params: Value,
) -> (StatusCode, Value) {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": MODERNA,
        "io.modelcontextprotocol/clientInfo": {"name": "AgenteDeTeste", "version": "2.0"},
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    let nome = params["name"].as_str().map(str::to_string);
    let corpo = json!({"jsonrpc": "2.0", "id": 1, "method": metodo, "params": params});
    let auth = token.map(|t| format!("Bearer {t}"));
    let mut cab: Vec<(&str, &str)> = vec![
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
    let (st, _, resp) = enviar(
        app,
        requisicao("POST", "/mcp", &cab, corpo.to_string().into_bytes()),
    )
    .await;
    (st, json_do_corpo(&resp))
}

async fn nomes_das_ferramentas(app: &Router, token: Option<&str>) -> Vec<String> {
    let (st, v) = mcp(app, token, "tools/list", json!({})).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    v["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn tools_list_mostra_so_o_que_o_perfil_alcanca_e_nenhuma_ferramenta_confirma() {
    let c = cenario(vec![], &sem_limites());
    let livre = nomes_das_ferramentas(&c.app, None).await;
    let leitura = nomes_das_ferramentas(&c.app, Some(TOKEN_LEITURA)).await;
    let preparar = nomes_das_ferramentas(&c.app, Some(TOKEN_PREPARAR)).await;
    let emitir = nomes_das_ferramentas(&c.app, Some(TOKEN)).await;
    let tem = |l: &[String], n: &str| l.iter().any(|x| x == n);
    assert!(tem(&livre, "calcular_cbs_ibs") && !tem(&livre, "listar_clientes"));
    assert!(tem(&leitura, "consultar_nfse") && tem(&leitura, "listar_aguardando"));
    assert!(!tem(&leitura, "emitir_nfse") && !tem(&leitura, "gravar_cliente"));
    assert!(tem(&preparar, "emitir_nfse") && tem(&preparar, "gravar_cliente"));
    assert!(tem(&emitir, "emitir_nfse") && tem(&emitir, "mostrar_aguardando"));
    assert!(
        emitir.len() >= preparar.len()
            && preparar.len() > leitura.len()
            && leitura.len() > livre.len()
    );
    // NENHUMA ferramenta confirma ou recusa, em perfil nenhum
    for lista in [&livre, &leitura, &preparar, &emitir] {
        for n in lista {
            assert!(
                !n.contains("confirm") && !n.contains("recus"),
                "ferramenta que decide: {n}"
            );
        }
    }
    assert!(rustnf_cli::mcp::todas().all(|f| f.classe != Classe::Decisao));
    // no perfil preparar a descricao diz que a chamada cria um pedido aguardando
    let (_, v) = mcp(&c.app, Some(TOKEN_PREPARAR), "tools/list", json!({})).await;
    let emitir_nfse = v["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "emitir_nfse")
        .unwrap();
    assert!(emitir_nfse["description"]
        .as_str()
        .unwrap()
        .contains("AGUARDANDO"));
    // e o perfil emitir nao leva o aviso
    let (_, v) = mcp(&c.app, Some(TOKEN), "tools/list", json!({})).await;
    let emitir_nfse = v["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "emitir_nfse")
        .unwrap();
    assert!(!emitir_nfse["description"]
        .as_str()
        .unwrap()
        .contains("NESTE TOKEN"));
}

#[tokio::test]
async fn mcp_com_preparar_vira_aguardando_e_com_leitura_e_403() {
    let c = cenario(duas_notas(), &sem_limites());
    let (st, v) = mcp(
        &c.app,
        Some(TOKEN_PREPARAR),
        "tools/call",
        json!({"name": "emitir_nfse", "arguments": pedido_por_referencia()}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let r = &v["result"];
    assert_eq!(r["isError"], false, "{v}");
    assert_eq!(r["structuredContent"]["estado"], "aguardando");
    let id = r["structuredContent"]["id"].as_str().unwrap().to_string();
    assert!(c.gravador.chamadas().is_empty());
    // o solicitante do `clientInfo` ficou registrado como declarado
    let linhas = linhas_da_trilha(&c);
    assert!(
        linhas.iter().any(|l| l["face"] == "mcp"
            && l["transporte"] == "http"
            && l["solicitante"]["nome"] == "AgenteDeTeste 2.0"),
        "{linhas:?}"
    );
    // acompanhar
    let (_, m) = mcp(
        &c.app,
        Some(TOKEN_PREPARAR),
        "tools/call",
        json!({"name": "mostrar_aguardando", "arguments": {"id": id}}),
    )
    .await;
    assert_eq!(
        m["result"]["structuredContent"]["estado"], "aguardando",
        "{m}"
    );
    let (_, l) = mcp(
        &c.app,
        Some(TOKEN_LEITURA),
        "tools/call",
        json!({"name": "listar_aguardando", "arguments": {}}),
    )
    .await;
    assert_eq!(
        l["result"]["structuredContent"]["aguardando"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "{l}"
    );
    // leitura nao emite: 403 em palavras
    let (st, e) = mcp(
        &c.app,
        Some(TOKEN_LEITURA),
        "tools/call",
        json!({"name": "emitir_nfse", "arguments": pedido_por_referencia()}),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "{e}");
    assert!(
        e["erro"]["mensagem"].as_str().unwrap().contains("so' le"),
        "{e}"
    );
    // nem grava cadastro
    let (st, _) = mcp(
        &c.app,
        Some(TOKEN_LEITURA),
        "tools/call",
        json!({"name": "apagar_cliente", "arguments": {"apelido": "cliente-teste"}}),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    // sem token: 401 numa ferramenta que pede token
    let (st, _) = mcp(
        &c.app,
        None,
        "tools/call",
        json!({"name": "emitir_nfse", "arguments": pedido_por_referencia()}),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert!(c.gravador.chamadas().is_empty());
}

#[tokio::test]
async fn as_instrucoes_do_mcp_seguem_o_perfil() {
    let c = cenario(vec![], &sem_limites());
    let instrucoes = |v: &Value| {
        v["result"]["instructions"]
            .as_str()
            .unwrap_or("")
            .to_string()
    };
    let (_, d) = mcp(&c.app, Some(TOKEN_PREPARAR), "server/discover", json!({})).await;
    let texto = instrucoes(&d);
    assert!(
        texto.contains("aguardando a confirmacao de uma pessoa"),
        "{texto}"
    );
    assert!(texto.contains("NUNCA tente confirmar"), "{texto}");
    let (_, d) = mcp(&c.app, Some(TOKEN), "server/discover", json!({})).await;
    assert!(instrucoes(&d).contains("emite direto"));
    let (_, d) = mcp(&c.app, Some(TOKEN_LEITURA), "server/discover", json!({})).await;
    assert!(instrucoes(&d).contains("so' le"));
}

#[test]
fn cada_ferramenta_de_efeito_e_uma_acao_e_cada_acao_e_uma_ferramenta_de_efeito() {
    use rustnf_cli::http::Acao;
    for f in rustnf_cli::mcp::todas() {
        let e_acao = Acao::de_nome(f.nome).is_some();
        assert_eq!(
            e_acao,
            f.classe == Classe::Efeito,
            "{}: classe {:?}",
            f.nome,
            f.classe
        );
    }
    for a in Acao::TODAS {
        // `baixar_recebida` com `ciencia` e' a unica acao que nao e' uma ferramenta de efeito por si: a ferramenta so' le
        // sem a flag, e com ela entra por esta acao (testada em `baixar_com_ciencia_*`)
        if a == Acao::BaixarComCiencia {
            assert_eq!(
                rustnf_cli::mcp::buscar("baixar_recebida").map(|f| f.classe),
                Some(Classe::Leitura)
            );
            continue;
        }
        let f = rustnf_cli::mcp::buscar(a.nome())
            .unwrap_or_else(|| panic!("{} nao e' ferramenta", a.nome()));
        assert_eq!(f.classe, Classe::Efeito);
    }
    // so' o perfil emitir executa direto
    assert!(Perfil::Emitir.executa_direto() && !Perfil::Preparar.executa_direto());
}

#[tokio::test]
async fn perfis_com_o_mesmo_valor_ou_preparar_sem_pasta_nao_sobem() {
    let pasta = Pasta::nova();
    let toml = pasta.escrever(
        "rustnf.toml",
        b"[emitente]\ncnpj = '11222333000181'\nnome = 'Empresa Ficticia'\n",
    );
    let exe = env!("CARGO_BIN_EXE_rustnf");
    let com_pasta = pasta.escrever(
        "com_pasta.toml",
        format!(
            "[notas]\npasta = '{}'\n[emitente]\ncnpj = '11222333000181'\nnome = 'Empresa Ficticia'\n",
            pasta.caminho("notas").display()
        )
        .as_bytes(),
    );
    let rodar = |toml: &str, extra: &[(&str, &str)], args: &[&str]| {
        let mut cmd = std::process::Command::new(exe);
        cmd.args([
            "--config",
            toml,
            "serve",
            "--permitir-emissao",
            "--porta",
            "0",
        ])
        .args(args)
        .env("RUSTNF_COFRE", "desligado");
        for (k, v) in extra {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    };
    // tokens de dois perfis com o mesmo valor
    let iguais = rodar(
        &com_pasta,
        &[("A_TOKEN", TOKEN), ("B_TOKEN", TOKEN)],
        &["--token-env", "A_TOKEN", "--token-preparar-env", "B_TOKEN"],
    );
    assert!(!iguais.status.success());
    let erro = String::from_utf8_lossy(&iguais.stderr);
    assert!(erro.contains("mesmo valor"), "{erro}");
    // preparar sem pasta de notas
    let sem_pasta = rodar(
        &toml,
        &[("A_TOKEN", TOKEN), ("B_TOKEN", TOKEN_PREPARAR)],
        &["--token-env", "A_TOKEN", "--token-preparar-env", "B_TOKEN"],
    );
    assert!(!sem_pasta.status.success());
    let erro = String::from_utf8_lossy(&sem_pasta.stderr);
    assert!(
        erro.contains("preparar precisa da pasta de notas"),
        "{erro}"
    );
    // token de perfil sem emissao
    let sem_emissao = std::process::Command::new(exe)
        .args([
            "--config",
            &toml,
            "serve",
            "--token-preparar-env",
            "B_TOKEN",
        ])
        .env("RUSTNF_COFRE", "desligado")
        .env("B_TOKEN", TOKEN_PREPARAR)
        .output()
        .unwrap();
    assert!(!sem_emissao.status.success());
}

// ------------------------------------------------------------------------------- fail-closed e baixar com ciencia

#[tokio::test]
async fn rota_fora_da_tabela_de_classes_exige_o_token_de_emitir() {
    let c = cenario(vec![], &sem_limites());
    // nenhuma destas esta em `classes.rs`: a classe e' a mais restrita (so' emitir), nunca aberta
    for (m, r) in [
        ("GET", "/rota-que-nao-existe"),
        ("DELETE", "/emitir"),
        ("PATCH", "/clientes/x"),
    ] {
        let (st, v) = chamar(&c.app, m, r, None, None, &[]).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{m} {r}: {v}");
        for t in [TOKEN_LEITURA, TOKEN_PREPARAR] {
            let (st, v) = chamar(&c.app, m, r, Some(t), None, &[]).await;
            assert_eq!(st, StatusCode::FORBIDDEN, "{m} {r}: {v}");
        }
        let (st, _) = chamar(&c.app, m, r, Some(TOKEN), None, &[]).await;
        assert_ne!(st, StatusCode::UNAUTHORIZED);
        assert_ne!(st, StatusCode::FORBIDDEN);
    }
}

/// A especificacao manda o endpoint responder 405 a `GET` e `DELETE` (nao ha fluxo SSE aqui), com ou sem token: o
/// portao de acesso nao pode trocar o 405 por 401 ou 403 (o cliente de terceiros abre o `GET` logo depois do initialize).
#[tokio::test]
async fn get_e_delete_no_endpoint_mcp_sao_405_com_emissao_e_com_qualquer_token() {
    let c = cenario(vec![], &sem_limites());
    for metodo in ["GET", "DELETE"] {
        for token in [None, Some(TOKEN_LEITURA), Some(TOKEN_PREPARAR), Some(TOKEN)] {
            let auth = token.map(|t| format!("Bearer {t}"));
            let mut cab = vec![("accept", "text/event-stream")];
            if let Some(a) = auth.as_deref() {
                cab.push(("authorization", a));
            }
            let (st, _, _) = enviar(&c.app, requisicao(metodo, "/mcp", &cab, vec![])).await;
            assert_eq!(st, StatusCode::METHOD_NOT_ALLOWED, "{metodo} com {token:?}");
        }
    }
}

const PROTOCOLO_DO_EVENTO: &str = "Evento registrado e vinculado a NF-e";

fn roteiro_de_baixa(
    chave: &str,
    proc: &str,
) -> Vec<(&'static str, comum::nfe_respostas::Resposta)> {
    use comum::dfe_respostas::*;
    use comum::nfe_respostas::*;
    vec![
        // a sincronizacao, a consulta da baixa, o evento da ciencia e a consulta que traz a nota completa
        (DIST, lote(1, 1, &[doc_resumo(1, chave)])),
        (DIST, lote(2, 2, &[doc_resumo(2, chave)])),
        (
            "NFeRecepcaoEvento4",
            evento("135", PROTOCOLO_DO_EVENTO, NPROT),
        ),
        (DIST, lote(3, 3, &[doc_completa(3, proc)])),
        // a leitura sem ciencia, no fim
        (DIST, lote(4, 4, &[doc_completa(4, proc)])),
    ]
}

/// O contrato diz de cada rota o mesmo que o portao faz, nas que a classe sozinha nao explica.
#[tokio::test]
async fn o_openapi_diz_quando_a_rota_aberta_pede_o_token_e_quando_a_leitura_tem_efeito() {
    let p = Pasta::nova();
    let (app, _) = comum::nfe_respostas::app_nfe_agente(&p, vec![], TOKEN_PREPARAR, TOKEN_LEITURA);
    let (_, doc) = chamar(&app, "GET", "/openapi.json", None, None, &[]).await;
    for rota in [
        "/dps/conferir",
        "/dps/montar",
        "/nfe/conferir",
        "/nfe/montar",
    ] {
        let corpo = json!({"cliente": "cliente-teste"});
        let (st, v) = chamar(&app, "POST", rota, None, Some(&corpo), &[]).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{rota}: {v}");
        let op = &doc["paths"][rota]["post"];
        assert_eq!(op["security"], json!([{}, {"bearer": []}]), "{rota}");
        assert!(op["responses"]["401"].is_object(), "{rota}");
        assert!(op["description"].as_str().unwrap().contains("referencia"));
    }
    let corpo = json!({"chave": "1".repeat(44), "ciencia": true});
    let rota = "/nfe/recebidas/baixar";
    let (st, v) = chamar(&app, "POST", rota, Some(TOKEN_LEITURA), Some(&corpo), &[]).await;
    assert_eq!(st, StatusCode::FORBIDDEN, "{v}");
    let op = &doc["paths"][rota]["post"];
    assert!(op["description"]
        .as_str()
        .unwrap()
        .contains("EFEITO FISCAL"));
    assert!(op["parameters"].to_string().contains("Solicitante"));
    let aviso = &doc["paths"]["/webhooks/stripe"]["post"]["description"];
    assert!(aviso.as_str().unwrap().contains("--permitir-emissao"));
}

#[tokio::test]
async fn baixar_com_ciencia_e_efeito_fiscal_e_sem_ciencia_so_le() {
    use comum::dfe_respostas::nota_recebida;
    use comum::nfe_respostas::{app_nfe_agente, config_nfe};
    let p = Pasta::nova();
    let (proc, chave) = nota_recebida(&config_nfe(&p), 1);
    let (app, gravador) = app_nfe_agente(
        &p,
        roteiro_de_baixa(&chave, &proc),
        TOKEN_PREPARAR,
        TOKEN_LEITURA,
    );
    // sincroniza (so' le): consome a 1a resposta
    let (st, v) = chamar(
        &app,
        "POST",
        "/nfe/recebidas/sincronizar",
        Some(TOKEN_LEITURA),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(gravador.restantes(), 4);
    let corpo = json!({"chave": chave, "ciencia": true});
    // leitura: 403, e o evento nao sai
    let (st, v) = chamar(
        &app,
        "POST",
        "/nfe/recebidas/baixar",
        Some(TOKEN_LEITURA),
        Some(&corpo),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(
        gravador.restantes(),
        4,
        "o token de leitura registrou o evento"
    );
    // preparar: vira pedido aguardando, o evento nao sai
    let (st, v) = chamar(
        &app,
        "POST",
        "/nfe/recebidas/baixar",
        Some(TOKEN_PREPARAR),
        Some(&corpo),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED, "{v}");
    assert_eq!(v["estado"], "aguardando");
    assert_eq!(v["acao"], "baixar_recebida_com_ciencia");
    assert_eq!(
        gravador.restantes(),
        4,
        "o token de preparar registrou o evento"
    );
    // a pessoa confirma: o evento sai, pelo mesmo caminho
    let id = v["id"].as_str().unwrap();
    let (st, v) = chamar(
        &app,
        "POST",
        &format!("/aguardando/{id}/confirmar"),
        Some(TOKEN),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(gravador.restantes(), 1);
    // sem ciencia e' leitura: o token de leitura passa
    let (st, v) = chamar(
        &app,
        "POST",
        "/nfe/recebidas/baixar",
        Some(TOKEN_LEITURA),
        Some(&json!({"chave": chave})),
        &[],
    )
    .await;
    assert_ne!(st, StatusCode::FORBIDDEN, "{v}");
    assert_ne!(st, StatusCode::ACCEPTED, "{v}");
}

#[tokio::test]
async fn baixar_com_ciencia_pelo_mcp_segue_o_mesmo_perfil() {
    use comum::dfe_respostas::nota_recebida;
    use comum::nfe_respostas::{app_nfe_agente, config_nfe};
    let p = Pasta::nova();
    let (proc, chave) = nota_recebida(&config_nfe(&p), 1);
    let (app, gravador) = app_nfe_agente(
        &p,
        roteiro_de_baixa(&chave, &proc),
        TOKEN_PREPARAR,
        TOKEN_LEITURA,
    );
    chamar(
        &app,
        "POST",
        "/nfe/recebidas/sincronizar",
        Some(TOKEN),
        None,
        &[],
    )
    .await;
    assert_eq!(gravador.restantes(), 4);
    let args = json!({"name": "baixar_recebida", "arguments": {"chave": chave, "ciencia": true}});
    let (st, e) = mcp(&app, Some(TOKEN_LEITURA), "tools/call", args.clone()).await;
    assert_eq!(st, StatusCode::FORBIDDEN, "{e}");
    let (st, r) = mcp(&app, Some(TOKEN_PREPARAR), "tools/call", args.clone()).await;
    assert_eq!(st, StatusCode::OK, "{r}");
    assert_eq!(
        r["result"]["structuredContent"]["estado"], "aguardando",
        "{r}"
    );
    assert_eq!(gravador.restantes(), 4, "o evento saiu sem confirmacao");
    let (st, r) = mcp(&app, Some(TOKEN), "tools/call", args).await;
    assert_eq!(st, StatusCode::OK, "{r}");
    assert_ne!(
        r["result"]["structuredContent"]["estado"], "aguardando",
        "{r}"
    );
    assert_eq!(
        gravador.restantes(),
        1,
        "o token de emitir nao registrou o evento"
    );
    // sem ciencia o token de leitura chama a ferramenta (nao e' 403)
    let (st, _) = mcp(
        &app,
        Some(TOKEN_LEITURA),
        "tools/call",
        json!({"name": "baixar_recebida", "arguments": {"chave": chave}}),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
}

#[tokio::test]
async fn a_previa_da_nfe_traz_o_emitente_da_configuracao_quando_o_pedido_nao_o_traz() {
    use comum::nfe_respostas::{app_nfe_agente, pedido_nfe};
    let p = Pasta::nova();
    let (app, gravador) = app_nfe_agente(&p, Vec::new(), TOKEN_PREPARAR, TOKEN_LEITURA);
    let pedido = pedido_nfe();
    assert!(pedido.get("emit").is_none(), "o pedido nao traz o emitente");
    let (st, v) = chamar(
        &app,
        "POST",
        "/nfe/emitir",
        Some(TOKEN_PREPARAR),
        Some(&pedido),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED, "{v}");
    assert_eq!(v["emitente"]["nome"], "LOJA DE TESTE LTDA", "{v}");
    assert_eq!(v["emitente"]["documento"], "11.***.***/****-81", "{v}");
    assert_eq!(gravador.restantes(), 0, "preparar nao fala com a SEFAZ");
}

#[tokio::test]
async fn comprovante_de_entrega_preparado_mascara_o_recebedor_e_nao_mostra_a_imagem() {
    use base64::Engine;
    use comum::nfe_respostas::{app_nfe_agente, envio, evento, pedido_nfe, NPROT};
    let p = Pasta::nova();
    let (app, gravador) = app_nfe_agente(
        &p,
        vec![
            (
                "NFeAutorizacao4",
                envio("100", "Autorizado o uso da NF-e", NPROT),
            ),
            (
                "NFeRecepcaoEvento4",
                evento(
                    "135",
                    "Evento registrado e vinculado a NF-e",
                    "135260000000060",
                ),
            ),
        ],
        TOKEN_PREPARAR,
        TOKEN_LEITURA,
    );
    let (st, v) = chamar(
        &app,
        "POST",
        "/nfe/emitir",
        Some(TOKEN),
        Some(&pedido_nfe()),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let chave = v["chave"].as_str().unwrap().to_string();
    let imagem = base64::engine::general_purpose::STANDARD.encode(b"assinatura do recebedor");
    let corpo = json!({"chave": chave, "imagem_base64": imagem, "documento": "52998224725", "nome": "Maria da Conceicao", "entregue_em": "2026-10-03T08:30:00-03:00"});
    // leitura: 403
    let (st, v) = chamar(
        &app,
        "POST",
        "/nfe/entrega/comprovar",
        Some(TOKEN_LEITURA),
        Some(&corpo),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "{v}");
    // preparar: aguardando, nada vai a SEFAZ
    let (st, v) = chamar(
        &app,
        "POST",
        "/nfe/entrega/comprovar",
        Some(TOKEN_PREPARAR),
        Some(&corpo),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED, "{v}");
    assert_eq!(v["acao"], "comprovar_entrega_nfe");
    assert_eq!(v["recebedor"]["documento"], "529.***.***-25", "{v}");
    assert_eq!(v["imagem"], "23 bytes", "{v}");
    assert!(
        !v.to_string().contains("52998224725"),
        "documento inteiro: {v}"
    );
    assert!(!v.to_string().contains(&imagem), "a imagem na previa: {v}");
    assert_eq!(
        gravador.restantes(),
        1,
        "o token de preparar registrou o evento"
    );
    // a pessoa confirma: o evento sai, pelo mesmo caminho
    let id = v["id"].as_str().unwrap();
    let (st, v) = chamar(
        &app,
        "POST",
        &format!("/aguardando/{id}/confirmar"),
        Some(TOKEN),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(gravador.restantes(), 0);
}
