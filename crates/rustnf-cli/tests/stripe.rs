// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O aviso do Stripe no servidor (`POST /webhooks/stripe`): a venda paga vira pedido aguardando ou nota, uma vez so', e
//! o que falta vira pendencia. Em memoria, sobre o emissor de teste, uma API do Stripe de teste e uma pasta temporaria.

mod comum;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::http::StatusCode;
use axum::Router;
use comum::*;
use rustnf::nfse::sefin::FalhaRede;
use rustnf_app::cadastros::{Cadastros, Modo, Servico};
use rustnf_app::config::{Limites as LimitesConfig, ModoStripe};
use rustnf_app::limites::Limites;
use rustnf_app::notas::Notas;
use rustnf_app::segredo::Segredo;
use rustnf_app::stripe::api::{ErroApi, Sessoes};
use rustnf_app::stripe::assinatura;
use rustnf_app::stripe::nfse::Regras;
use rustnf_cli::http::{roteador, Config, Estado, PonteStripe, Token};
use serde_json::{json, Value};

const SEGREDO: &str = "whsec_teste_da_ponte";

/// A API do Stripe de teste: a sessao de cada id, e quantas vezes foi pedida.
#[derive(Clone, Default)]
struct StripeDeTeste {
    sessoes: Arc<Mutex<HashMap<String, Result<Value, ErroApi>>>>,
    pedidas: Arc<Mutex<usize>>,
}

impl StripeDeTeste {
    fn com(&self, id: &str, r: Result<Value, ErroApi>) {
        self.sessoes.lock().unwrap().insert(id.into(), r);
    }
}

#[async_trait]
impl Sessoes for StripeDeTeste {
    async fn sessao(&self, id: &str) -> Result<Value, ErroApi> {
        *self.pedidas.lock().unwrap() += 1;
        self.sessoes
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .unwrap_or(Err(ErroApi::Recusada(404)))
    }
}

struct Cenario {
    _pasta: Pasta,
    caminho: PathBuf,
    app: Router,
    gravador: Gravador,
    stripe: StripeDeTeste,
}

fn cenario_com(modo: ModoStripe, roteiro: Roteiro, limites: &LimitesConfig) -> Cenario {
    let pasta = Pasta::nova();
    let caminho = pasta.caminho("notas");
    Notas::abrir(&caminho)
        .unwrap()
        .confirmar_numero("1", 41)
        .unwrap();
    Cadastros::abrir(&caminho)
        .unwrap()
        .servicos()
        .gravar(
            serde_json::from_value::<Servico>(json!({
                "codigo": "revisao", "descricao": "Revisao", "ctribnac": "140101"
            }))
            .unwrap(),
            Modo::Criar,
        )
        .unwrap();
    let gravador = Gravador::novo(roteiro);
    let stripe = StripeDeTeste::default();
    let mut regras = Regras::nova(false);
    regras.base = json!({
        "valores": {"total": {"percentual_sn": "4.50"}},
        "emissao": "2026-10-02T10:00:00",
        "competencia": "2026-10-01"
    });
    let estado = Estado::com_emissao(
        Config::default(),
        emissor_de_teste(gravador.clone()),
        Token::novo(TOKEN.into()).unwrap(),
    )
    .com_emitente(config_de_exemplo().emitente)
    .com_notas(Some(Notas::abrir(&caminho).unwrap()))
    .com_agente(Limites::da_config(limites).unwrap(), 24)
    .com_stripe(PonteStripe {
        segredo: Segredo::novo(SEGREDO.into()),
        sessoes: Arc::new(stripe.clone()),
        regras,
        modo,
    });
    Cenario {
        _pasta: pasta,
        caminho,
        app: roteador(estado),
        gravador,
        stripe,
    }
}

fn cenario(modo: ModoStripe) -> Cenario {
    cenario_com(
        modo,
        vec![("POST", "/nfse".into(), autorizada_completa(42).1)],
        &LimitesConfig::default(),
    )
}

/// A sessao paga de R$ 150,00 com tudo o que a NFS-e precisa.
fn sessao(id: &str) -> Value {
    json!({
        "id": id, "object": "checkout.session", "mode": "payment", "payment_status": "paid",
        "currency": "brl", "amount_total": 15000, "livemode": false,
        "total_details": {"amount_discount": 0, "amount_shipping": 0, "amount_tax": 0},
        "custom_fields": [{"key": "cpfcnpj", "type": "text", "text": {"value": "529.982.247-25"}}],
        "customer_details": {"name": "Cliente Teste", "email": "cliente@exemplo.com.br", "tax_ids": []},
        "line_items": {"object": "list", "has_more": false, "data": [
            {"price": {"metadata": {"rustnf_servico": "revisao"}, "product": "prod_1"}}
        ]}
    })
}

fn corpo_do_evento(tipo: &str, id: &str, pago: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "id": "evt_1", "object": "event", "type": tipo, "livemode": false,
        "data": {"object": {"id": id, "object": "checkout.session", "mode": "payment", "payment_status": pago}}
    }))
    .unwrap()
}

async fn avisar_com(c: &Cenario, corpo: Vec<u8>, assinatura: &str) -> (StatusCode, Value) {
    let req = requisicao(
        "POST",
        "/webhooks/stripe",
        &[
            ("content-type", "application/json"),
            ("stripe-signature", assinatura),
        ],
        corpo,
    );
    let (st, _, resp) = enviar(&c.app, req).await;
    (st, json_do_corpo(&resp))
}

/// O aviso do pagamento da sessao `id`, assinado agora.
async fn avisar(c: &Cenario, id: &str) -> (StatusCode, Value) {
    let corpo = corpo_do_evento("checkout.session.completed", id, "paid");
    let cab = assinatura::assinar(
        &corpo,
        &Segredo::novo(SEGREDO.into()),
        chrono::Utc::now().timestamp(),
    );
    avisar_com(c, corpo, &cab).await
}

async fn get_token(c: &Cenario, rota: &str) -> (StatusCode, Value) {
    let auth = format!("Bearer {TOKEN}");
    let req = requisicao("GET", rota, &[("authorization", auth.as_str())], vec![]);
    let (st, _, resp) = enviar(&c.app, req).await;
    (st, json_do_corpo(&resp))
}

fn envios(c: &Cenario) -> usize {
    c.gravador
        .chamadas()
        .iter()
        .filter(|(m, u)| m == "POST" && u.contains("/nfse"))
        .count()
}

fn aguardando(c: &Cenario) -> usize {
    std::fs::read_dir(c.caminho.join("aguardando")).map_or(0, |d| {
        d.filter(|e| {
            e.as_ref()
                .is_ok_and(|e| e.path().extension().is_some_and(|x| x == "json"))
        })
        .count()
    })
}

fn pendencias(c: &Cenario) -> Vec<rustnf_app::stripe::pendencias::Pendencia> {
    rustnf_app::stripe::pendencias::listar(&c.caminho).unwrap()
}

// ---------------------------------------------------------------- a assinatura e o evento

#[tokio::test]
async fn aviso_sem_a_assinatura_certa_e_recusado_sem_ir_ao_stripe() {
    let c = cenario(ModoStripe::Aguardar);
    c.stripe.com("cs_test_a1", Ok(sessao("cs_test_a1")));
    let corpo = corpo_do_evento("checkout.session.completed", "cs_test_a1", "paid");
    let agora = chrono::Utc::now().timestamp();
    let errado = assinatura::assinar(&corpo, &Segredo::novo("whsec_outro".into()), agora);
    let velho = assinatura::assinar(&corpo, &Segredo::novo(SEGREDO.into()), agora - 3600);
    for cab in [errado.as_str(), velho.as_str(), "lixo"] {
        let (st, v) = avisar_com(&c, corpo.clone(), cab).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
        assert_eq!(v["erro"]["codigo"], "assinatura_invalida");
    }
    // sem o cabecalho
    let req = requisicao("POST", "/webhooks/stripe", &[], corpo);
    let (st, _, _) = enviar(&c.app, req).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(*c.stripe.pedidas.lock().unwrap(), 0);
    assert_eq!(aguardando(&c), 0);
}

#[tokio::test]
async fn aviso_que_nao_e_venda_paga_responde_ok_e_nao_faz_nada() {
    let c = cenario(ModoStripe::Emitir);
    let agora = chrono::Utc::now().timestamp();
    for (tipo, pago) in [
        ("checkout.session.completed", "unpaid"),
        ("charge.refunded", "paid"),
    ] {
        let corpo = corpo_do_evento(tipo, "cs_test_a1", pago);
        let cab = assinatura::assinar(&corpo, &Segredo::novo(SEGREDO.into()), agora);
        let (st, v) = avisar_com(&c, corpo, &cab).await;
        assert_eq!(st, StatusCode::OK, "{v}");
        assert!(v["ignorado"].is_string(), "{v}");
    }
    // assinado, mas nao e' um evento
    let corpo = b"{\"object\":\"charge\"}".to_vec();
    let cab = assinatura::assinar(&corpo, &Segredo::novo(SEGREDO.into()), agora);
    let (st, v) = avisar_com(&c, corpo, &cab).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    assert_eq!(*c.stripe.pedidas.lock().unwrap(), 0);
    assert_eq!(envios(&c), 0);
}

// ---------------------------------------------------------------- a venda paga

#[tokio::test]
async fn no_modo_aguardar_a_venda_vira_um_pedido_aguardando_so() {
    let c = cenario(ModoStripe::Aguardar);
    c.stripe.com("cs_test_a1", Ok(sessao("cs_test_a1")));
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let id = v["aguardando"]["id"].as_str().unwrap().to_string();
    // o Stripe repete o aviso: o mesmo pedido, nenhum outro
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["aguardando"]["id"], id.as_str());
    assert_eq!(aguardando(&c), 1);
    assert_eq!(envios(&c), 0);
    // quem pediu e' o Stripe, no registro do pedido
    let (st, v) = get_token(&c, &format!("/aguardando/{id}")).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["pediu"]["solicitante_declarado"], "stripe", "{v}");
    // a pessoa confirma, e a nota sai com o tomador do pagamento
    let auth = format!("Bearer {TOKEN}");
    let req = requisicao(
        "POST",
        &format!("/aguardando/{id}/confirmar"),
        &[("authorization", auth.as_str())],
        vec![],
    );
    let (st, _, resp) = enviar(&c.app, req).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&resp));
    assert_eq!(envios(&c), 1);
    let xml = dps_enviada(&c.gravador, 0);
    assert!(xml.contains("<CPF>52998224725</CPF>"), "{xml}");
    assert!(xml.contains("<xNome>Cliente Teste</xNome>"), "{xml}");
    assert!(xml.contains("<vServ>150.00</vServ>"), "{xml}");
}

/// O aviso repetido no modo `emitir` segue a regra da chave de idempotencia da NFS-e (`rustnf_app::idempotencia`): a
/// repeticao vai a Sefin com o MESMO numero de DPS (e a Sefin devolve a nota que ja existe), nunca com outro.
#[tokio::test]
async fn no_modo_emitir_a_nota_sai_uma_vez_so() {
    let c = cenario_com(
        ModoStripe::Emitir,
        vec![
            ("POST", "/nfse".into(), autorizada_completa(42).1),
            ("POST", "/nfse".into(), autorizada_completa(42).1),
        ],
        &LimitesConfig::default(),
    );
    c.stripe.com("cs_test_a1", Ok(sessao("cs_test_a1")));
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert!(v["emitida"].is_object(), "{v}");
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert!(v["emitida"].is_object(), "{v}");
    assert_eq!(envios(&c), 2);
    for i in 0..2 {
        let xml = dps_enviada(&c.gravador, i);
        assert!(xml.contains("<nDPS>42</nDPS>"), "{xml}");
    }
    assert_eq!(
        Notas::abrir(&c.caminho)
            .unwrap()
            .proximo_numero("1")
            .unwrap(),
        43
    );
    assert_eq!(aguardando(&c), 0);
    assert!(pendencias(&c).is_empty());
}

// ---------------------------------------------------------------- o que fica para a pessoa

#[tokio::test]
async fn dado_que_falta_vira_pendencia_e_sai_dela_quando_a_venda_completa() {
    let c = cenario(ModoStripe::Aguardar);
    let mut sem_cpf = sessao("cs_test_a1");
    sem_cpf["custom_fields"] = json!([]);
    c.stripe.com("cs_test_a1", Ok(sem_cpf));
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["pendencia"], "stripe-cs_test_a1");
    let p = pendencias(&c);
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].valor.as_deref(), Some("150.00"));
    assert!(p[0].motivos.iter().any(|m| m.contains("CPF/CNPJ")), "{p:?}");
    // a lista pela API, com o token
    let (st, v) = get_token(&c, "/stripe/pendencias").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["pendencias"][0]["chave"], "stripe-cs_test_a1");
    let req = requisicao("GET", "/stripe/pendencias", &[], vec![]);
    assert_eq!(enviar(&c.app, req).await.0, StatusCode::UNAUTHORIZED);
    // a venda corrigida no Stripe e avisada de novo vira pedido, e a pendencia sai
    c.stripe.com("cs_test_a1", Ok(sessao("cs_test_a1")));
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert!(v["aguardando"].is_object(), "{v}");
    assert!(pendencias(&c).is_empty());
}

#[tokio::test]
async fn servico_que_nao_esta_no_cadastro_vira_pendencia() {
    let c = cenario(ModoStripe::Emitir);
    let mut s = sessao("cs_test_a1");
    s["line_items"]["data"][0]["price"]["metadata"]["rustnf_servico"] = json!("inexistente");
    c.stripe.com("cs_test_a1", Ok(s));
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let p = pendencias(&c);
    assert!(
        p[0].motivos.iter().any(|m| m.contains("inexistente")),
        "{p:?}"
    );
    assert_eq!(envios(&c), 0);
}

#[tokio::test]
async fn acima_do_limite_vira_pendencia_sem_emitir() {
    let limites = LimitesConfig {
        valor_maximo_nota: "100,00".into(),
        ..LimitesConfig::default()
    };
    let c = cenario_com(ModoStripe::Emitir, vec![], &limites);
    c.stripe.com("cs_test_a1", Ok(sessao("cs_test_a1")));
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(pendencias(&c).len(), 1);
    assert_eq!(envios(&c), 0);
}

#[tokio::test]
async fn stripe_ou_sefin_sem_responder_pedem_o_aviso_de_novo() {
    // o Stripe fora do ar, e a chave recusada (que a pessoa corrige): 503 e a pendencia
    for erro in [ErroApi::Indisponivel, ErroApi::Recusada(401)] {
        let c = cenario(ModoStripe::Emitir);
        c.stripe.com("cs_test_a1", Err(erro));
        let (st, v) = avisar(&c, "cs_test_a1").await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{v}");
        assert_eq!(pendencias(&c).len(), 1);
    }
    // a resposta do Stripe fora do formato: repetir nao resolve
    let c = cenario(ModoStripe::Emitir);
    c.stripe.com("cs_test_a1", Err(ErroApi::Formato));
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(pendencias(&c).len(), 1);
    // a Sefin sem responder na emissao: 503, e o aviso repetido nao emite duas vezes
    let c = cenario_com(
        ModoStripe::Emitir,
        vec![(
            "POST",
            "/nfse".into(),
            Resp::F(FalhaRede::Rede("caiu".into())),
        )],
        &LimitesConfig::default(),
    );
    c.stripe.com("cs_test_a1", Ok(sessao("cs_test_a1")));
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{v}");
    assert_eq!(pendencias(&c).len(), 1);
}

/// A pessoa emitiu a nota pela tela e marcou "Ja resolvi"; o aviso repetido nao emite a segunda, nem
/// devolve a venda para a lista.
#[tokio::test]
async fn venda_resolvida_a_mao_nao_sai_de_novo_no_aviso_repetido() {
    for modo in [ModoStripe::Emitir, ModoStripe::Aguardar] {
        let c = cenario(modo);
        c.stripe.com("cs_test_a1", Err(ErroApi::Indisponivel));
        let (st, _) = avisar(&c, "cs_test_a1").await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
        let chave = pendencias(&c)[0].chave.clone();
        let quem = rustnf_app::agente::Quem {
            face: rustnf_app::trilha::Face::Janela,
            perfil: "local",
            solicitante: rustnf_app::trilha::Solicitante::declarado("janela"),
            acima_do_limite: false,
            transporte: None,
        };
        assert!(rustnf_app::stripe::pendencias::resolver(&c.caminho, &chave, &quem).unwrap());
        for resposta in [Err(ErroApi::Indisponivel), Ok(sessao("cs_test_a1"))] {
            c.stripe.com("cs_test_a1", resposta);
            let (st, v) = avisar(&c, "cs_test_a1").await;
            assert_eq!(st, StatusCode::OK, "{v}");
            assert_eq!(v["ignorado"], "a venda ja foi resolvida a mao");
        }
        assert_eq!(
            (envios(&c), aguardando(&c), pendencias(&c).len()),
            (0, 0, 0)
        );
    }
}

/// Enquanto alguem resolve a venda (a pessoa no "Ja resolvi", ou outro aviso emitindo), o aviso nao emite: o Stripe repete depois.
#[tokio::test]
async fn com_a_venda_sendo_resolvida_o_aviso_nao_emite() {
    use rustnf_app::stripe::pendencias::VendaNoAr;
    let c = cenario(ModoStripe::Emitir);
    c.stripe.com("cs_test_a1", Ok(sessao("cs_test_a1")));
    let venda = VendaNoAr::tomar(&c.caminho, "stripe-cs_test_a1")
        .unwrap()
        .unwrap();
    let mut sem_itens = sessao("cs_test_a1");
    sem_itens["line_items"] = Value::Null;
    // nem a venda com dado faltando, nem o Stripe fora do ar, poem na lista a venda que outro esta' resolvendo
    for resposta in [
        Ok(sem_itens),
        Err(ErroApi::Indisponivel),
        Err(ErroApi::Formato),
        Ok(sessao("cs_test_a1")),
    ] {
        c.stripe.com("cs_test_a1", resposta);
        let (st, v) = avisar(&c, "cs_test_a1").await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{v}");
        assert_eq!((envios(&c), pendencias(&c).len()), (0, 0));
    }
    drop(venda);
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert!(v["emitida"].is_object(), "{v}");
}

#[tokio::test]
async fn a_mesma_venda_com_outro_pedido_pede_o_aviso_de_novo_e_fica_pendente() {
    let c = cenario(ModoStripe::Aguardar);
    c.stripe.com("cs_test_a1", Ok(sessao("cs_test_a1")));
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    // a venda mudou no Stripe depois do pedido: a chave da sessao ja e' de outro pedido
    let mut outra = sessao("cs_test_a1");
    outra["customer_details"]["name"] = json!("Outro Nome");
    c.stripe.com("cs_test_a1", Ok(outra));
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{v}");
    assert_eq!(aguardando(&c), 1);
    let p = pendencias(&c);
    assert!(
        p[0].motivos.iter().any(|m| m.contains("idempotencia")),
        "{p:?}"
    );
}

#[tokio::test]
async fn sem_a_ponte_a_rota_nao_existe() {
    let pasta = Pasta::nova();
    let app = app_emissao_com_pasta(Gravador::novo(vec![]), &pasta.caminho("notas"));
    let corpo = corpo_do_evento("checkout.session.completed", "cs_test_a1", "paid");
    let cab = assinatura::assinar(
        &corpo,
        &Segredo::novo(SEGREDO.into()),
        chrono::Utc::now().timestamp(),
    );
    let req = requisicao(
        "POST",
        "/webhooks/stripe",
        &[("stripe-signature", cab.as_str())],
        corpo,
    );
    let (st, _, _) = enviar(&app, req).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // nem a lista das pendencias
    let auth = format!("Bearer {TOKEN}");
    let req = requisicao(
        "GET",
        "/stripe/pendencias",
        &[("authorization", auth.as_str())],
        vec![],
    );
    let (st, _, _) = enviar(&app, req).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

// ---------------------------------------------------------------- rustnf serve

#[test]
fn serve_confere_os_segredos_do_stripe_antes_de_subir() {
    let pasta = Pasta::nova();
    let vazia = Pasta::nova();
    let exe = env!("CARGO_BIN_EXE_rustnf");
    let base = format!(
        "[notas]\npasta = '{}'\n[emitente]\ncnpj = '11222333000181'\nnome = 'Empresa Ficticia'\n[sefin]\nambiente = 'restrita'\n",
        pasta.caminho("notas").display()
    );
    let com_stripe = pasta.escrever(
        "com.toml",
        format!("{base}[stripe]\nmodo = 'aguardar'\n").as_bytes(),
    );
    let sem_stripe = pasta.escrever("sem.toml", base.as_bytes());
    let sem_pasta = pasta.escrever(
        "sem_pasta.toml",
        b"[emitente]\ncnpj = '11222333000181'\nnome = 'Empresa Ficticia'\n[stripe]\nmodo = 'aguardar'\n",
    );
    let rodar = |toml: &str, envs: &[(&str, &str)], args: &[&str]| {
        let mut cmd = std::process::Command::new(exe);
        isolar(&mut cmd, &vazia.0);
        cmd.args(["--config", toml, "serve", "--porta", "0"])
            .args(args)
            .env("A_TOKEN", TOKEN);
        for (k, v) in envs {
            cmd.env(k, v);
        }
        let s = cmd.output().unwrap();
        assert!(!s.status.success());
        String::from_utf8_lossy(&s.stderr).to_string()
    };
    let emissao = ["--permitir-emissao", "--token-env", "A_TOKEN"];
    let os_dois = ["--stripe-segredo-env", "S_WH", "--stripe-chave-env", "S_RK"];
    let bons = [
        ("S_WH", concat!("whsec_", "SegredoDeTeste0123")),
        ("S_RK", concat!("rk_test_", "ChaveDeTeste0123")),
    ];
    // so' um dos dois: o outro vem do cofre, aqui desligado, e a mensagem diz a opcao que falta
    let e = rodar(
        &com_stripe,
        &bons,
        &[&emissao[..], &["--stripe-segredo-env", "S_WH"]].concat(),
    );
    assert!(e.contains("--stripe-chave-env"), "{e}");
    assert!(!e.contains("--senha"), "{e}");
    // a chave secreta inteira
    let e = rodar(
        &com_stripe,
        &[
            ("S_WH", concat!("whsec_", "SegredoDeTeste0123")),
            ("S_RK", concat!("sk_test_", "ChaveSecreta0123")),
        ],
        &[&emissao[..], &os_dois[..]].concat(),
    );
    assert!(e.contains("chave RESTRITA"), "{e}");
    assert!(!e.contains("ChaveSecreta0123"), "{e}");
    // o segredo que nao e' do webhook
    let e = rodar(
        &com_stripe,
        &[
            ("S_WH", "abcdefghijklmn"),
            ("S_RK", concat!("rk_test_", "ChaveDeTeste0123")),
        ],
        &[&emissao[..], &os_dois[..]].concat(),
    );
    assert!(e.contains("whsec_") && e.contains("S_WH"), "{e}");
    // a variavel vazia
    let e = rodar(
        &com_stripe,
        &[("S_WH", concat!("whsec_", "SegredoDeTeste0123"))],
        &[&emissao[..], &os_dois[..]].concat(),
    );
    assert!(e.contains("S_RK"), "{e}");
    // os segredos sem o [stripe]
    let e = rodar(&sem_stripe, &bons, &[&emissao[..], &os_dois[..]].concat());
    assert!(e.contains("[stripe]"), "{e}");
    // sem a pasta de notas
    let e = rodar(&sem_pasta, &bons, &[&emissao[..], &os_dois[..]].concat());
    assert!(e.contains("pasta de notas"), "{e}");
    // o [stripe] ligado sem os segredos (nem na variavel, nem no cofre) nao sobe calado
    let e = rodar(&com_stripe, &bons, &emissao);
    assert!(e.contains("--stripe-segredo-env"), "{e}");
    assert!(e.contains("cofre"), "{e}");
    // sem a emissao
    let e = rodar(&com_stripe, &bons, &os_dois);
    assert!(e.contains("--permitir-emissao"), "{e}");
}

// ---------------------------------------------------------------- rustnf stripe pendencias

#[test]
fn rustnf_stripe_pendencias_lista_e_resolve_com_registro() {
    let pasta = Pasta::nova();
    let vazia = Pasta::nova();
    let notas = pasta.caminho("notas");
    let toml = pasta.escrever(
        "c.toml",
        format!(
            "[notas]\npasta = '{}'\n[emitente]\ncnpj = '11222333000181'\n",
            notas.display()
        )
        .as_bytes(),
    );
    std::fs::create_dir_all(&notas).unwrap();
    rustnf_app::stripe::pendencias::gravar(
        &notas,
        &rustnf_app::stripe::pendencias::Pendencia {
            chave: "stripe-cs_test_pendente".into(),
            quando: "2026-12-21T10:00:00Z".into(),
            valor: Some("150.00".into()),
            motivos: vec!["sem CPF/CNPJ".into()],
        },
    )
    .unwrap();
    let exe = env!("CARGO_BIN_EXE_rustnf");
    let rodar = |args: &[&str]| {
        let mut cmd = std::process::Command::new(exe);
        isolar(&mut cmd, &vazia.0);
        cmd.args(["--config", toml.as_str(), "stripe", "pendencias"])
            .args(args);
        cmd.output().unwrap()
    };
    let s = rodar(&[]);
    assert!(s.status.success(), "{}", String::from_utf8_lossy(&s.stderr));
    let v: Value = serde_json::from_slice(&s.stdout).unwrap();
    assert_eq!(v["pendencias"][0]["chave"], "stripe-cs_test_pendente");
    assert_eq!(v["pendencias"][0]["valor"], "150.00");
    let s = rodar(&["--resolver", "stripe-cs_test_pendente"]);
    assert!(s.status.success(), "{}", String::from_utf8_lossy(&s.stderr));
    let v: Value = serde_json::from_slice(&s.stdout).unwrap();
    assert_eq!(v["resolvida"], true);
    assert!(rustnf_app::stripe::pendencias::listar(&notas)
        .unwrap()
        .is_empty());
    let trilha = rustnf_app::trilha::Trilha::abrir(&notas)
        .ler(None, chrono::Utc::now())
        .unwrap();
    assert!(trilha
        .iter()
        .any(|l| l["acao"] == "resolver_pendencia_stripe" && l["face"] == "cli"));
    // a segunda vez: nada a resolver, saida 2
    let s = rodar(&["--resolver", "stripe-cs_test_pendente"]);
    assert_eq!(s.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&s.stderr).contains("rustnf stripe pendencias"));
}

/// A venda esperava um pedido que venceu, e o aviso repetido emitiu a nota: ela nao volta para a lista como nao confirmada.
#[tokio::test]
async fn a_venda_que_ja_tem_nota_nao_volta_pelo_pedido_antigo() {
    use rustnf_app::stripe::pendencias::esperar;
    let c = cenario(ModoStripe::Emitir);
    c.stripe.com("cs_test_a1", Ok(sessao("cs_test_a1")));
    esperar(&c.caminho, "stripe-cs_test_a1", "00112233aabbccdd", None).unwrap();
    let (st, v) = avisar(&c, "cs_test_a1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert!(v["emitida"].is_object(), "{v}");
    assert!(pendencias(&c).is_empty());
}
