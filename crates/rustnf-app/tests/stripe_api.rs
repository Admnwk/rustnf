// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A ponte do Stripe com a rede e a pasta: a busca da sessao na API (contra um Stripe local de teste), as pendencias
//! que ficam para a pessoa e a secao `[stripe]` da configuracao.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rustnf_app::config::{Config, ErroConfig, ModoStripe};
use rustnf_app::segredo::Segredo;
use rustnf_app::stripe::api::{Api, ErroApi, Sessoes};
use rustnf_app::stripe::nfse::{self, Decisao};
use rustnf_app::stripe::pendencias::{self, Pendencia};
use serde_json::{json, Value};

// ---------------------------------------------------------------- um Stripe local

/// Responde cada conexao pela primeira linha do pedido: `(trecho do caminho, status, corpo)`; o primeiro que casa vale.
/// Guarda o que chegou (linha e cabecalhos) para o teste conferir.
fn stripe_local(
    respostas: Vec<(&'static str, u16, Value)>,
    vezes: usize,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let pedidos = Arc::new(Mutex::new(Vec::new()));
    let guardados = Arc::clone(&pedidos);
    std::thread::spawn(move || {
        for _ in 0..vezes {
            let Ok((mut s, _)) = l.accept() else { return };
            let mut buf = vec![0u8; 16 * 1024];
            let n = s.read(&mut buf).unwrap_or(0);
            let pedido = String::from_utf8_lossy(&buf[..n]).to_string();
            let linha = pedido.lines().next().unwrap_or("").to_string();
            guardados.lock().unwrap().push(pedido);
            let (status, corpo) = respostas
                .iter()
                .find(|(trecho, _, _)| linha.contains(trecho))
                .map_or(
                    (404, json!({"error": {"type": "invalid_request_error"}})),
                    |(_, s, c)| (*s, c.clone()),
                );
            let corpo = corpo.to_string();
            let r = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{corpo}",
                corpo.len()
            );
            let _ = s.write_all(r.as_bytes());
        }
    });
    (base, pedidos)
}

fn api(base: &str) -> Api {
    Api::nova(Segredo::novo("rk_test_rustnf".into()), None).com_base(base)
}

fn sessao_sem_itens() -> Value {
    json!({"id": "cs_test_a1", "object": "checkout.session", "mode": "payment", "payment_status": "paid",
           "currency": "brl", "amount_total": 15000, "livemode": false,
           "total_details": {"amount_discount": 0, "amount_shipping": 0, "amount_tax": 0},
           "custom_fields": [{"key": "cpfcnpj", "type": "text", "text": {"value": "52998224725"}}],
           "customer_details": {"name": "Cliente Teste", "tax_ids": []}})
}

fn itens() -> Value {
    json!({"object": "list", "has_more": false, "url": "/v1/checkout/sessions/cs_test_a1/line_items",
           "data": [{"id": "li_1", "object": "item", "quantity": 1, "amount_total": 15000,
                     "price": {"id": "price_1", "metadata": {},
                               "product": {"id": "prod_1", "metadata": {"rustnf_servico": "consultoria"}}}}]})
}

fn rodar<T>(f: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

#[test]
fn a_sessao_vem_com_os_itens_e_vira_pedido() {
    let (base, pedidos) = stripe_local(
        vec![
            ("/v1/checkout/sessions/cs_test_a1/line_items", 200, itens()),
            ("/v1/checkout/sessions/cs_test_a1 ", 200, sessao_sem_itens()),
        ],
        2,
    );
    let s = rodar(api(&base).sessao("cs_test_a1")).unwrap();
    assert_eq!(s["line_items"], itens());
    let Decisao::Emitir { pedido, .. } = nfse::pedido(&s, &nfse::Regras::nova(false)) else {
        panic!("{s}");
    };
    assert_eq!(pedido["servico"], "consultoria");
    // a chave vai so' no Authorization; os itens vem com o produto expandido, ate' 100 por pagina
    let pedidos = pedidos.lock().unwrap();
    assert_eq!(pedidos.len(), 2);
    for p in pedidos.iter() {
        assert!(p.starts_with("GET /v1/checkout/sessions/cs_test_a1"), "{p}");
        let p = p.to_ascii_lowercase();
        assert!(
            p.contains("authorization: bearer rk_test_rustnf\r\n"),
            "{p}"
        );
        assert!(!p.lines().next().unwrap().contains("rk_test"), "{p}");
        assert!(!p.contains("stripe-version"), "{p}");
    }
    let itens = pedidos.iter().find(|p| p.contains("/line_items")).unwrap();
    let linha = itens.lines().next().unwrap();
    assert!(linha.contains("limit=100"), "{linha}");
    assert!(linha.contains("expand%5B%5D=data.price.product"), "{linha}");
}

#[test]
fn a_versao_da_api_vai_no_cabecalho_quando_configurada() {
    let (base, pedidos) = stripe_local(
        vec![
            ("/line_items", 200, itens()),
            ("/v1/checkout/sessions/", 200, sessao_sem_itens()),
        ],
        2,
    );
    let a = Api::nova(
        Segredo::novo("rk_test_rustnf".into()),
        Some("2026-12-16.teste".into()),
    )
    .com_base(&base);
    rodar(a.sessao("cs_test_a1")).unwrap();
    for p in pedidos.lock().unwrap().iter() {
        assert!(
            p.to_ascii_lowercase()
                .contains("stripe-version: 2026-12-16.teste\r\n"),
            "{p}"
        );
    }
}

#[test]
fn chave_recusada_e_sessao_que_nao_existe_sao_de_configuracao() {
    for status in [401u16, 403, 404] {
        let (base, _) = stripe_local(vec![("/v1/", status, json!({"error": {}}))], 1);
        let e = rodar(api(&base).sessao("cs_test_a1")).unwrap_err();
        assert_eq!(e, ErroApi::Recusada(status));
        assert!(!e.to_string().contains("rk_test"), "{e}");
    }
}

#[test]
fn stripe_fora_do_ar_e_para_repetir() {
    for status in [429u16, 500, 503] {
        let (base, _) = stripe_local(vec![("/v1/", status, json!({}))], 1);
        assert_eq!(
            rodar(api(&base).sessao("cs_test_a1")).unwrap_err(),
            ErroApi::Indisponivel
        );
    }
    // ninguem escutando
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    drop(l);
    assert_eq!(
        rodar(api(&base).sessao("cs_test_a1")).unwrap_err(),
        ErroApi::Indisponivel
    );
    assert!(ErroApi::Indisponivel.repetir());
    // a chave recusada tambem: depois de a pessoa corrigir, o aviso repetido passa
    assert!(ErroApi::Recusada(401).repetir());
    assert!(!ErroApi::Formato.repetir());
    assert!(!ErroApi::Id.repetir());
}

#[test]
fn resposta_que_nao_e_o_json_esperado_e_formato() {
    // a sessao de outro objeto, e a lista de itens que nao e' lista
    let (base, _) = stripe_local(
        vec![
            ("/line_items", 200, itens()),
            ("/v1/", 200, json!({"id": "cs_test_a1", "object": "charge"})),
        ],
        2,
    );
    assert_eq!(
        rodar(api(&base).sessao("cs_test_a1")).unwrap_err(),
        ErroApi::Formato
    );
    let (base, _) = stripe_local(
        vec![
            ("/line_items", 200, json!({"object": "item"})),
            ("/v1/", 200, sessao_sem_itens()),
        ],
        2,
    );
    assert_eq!(
        rodar(api(&base).sessao("cs_test_a1")).unwrap_err(),
        ErroApi::Formato
    );
}

#[test]
fn lista_de_itens_sem_data_e_corpo_grande_sao_formato() {
    let (base, _) = stripe_local(
        vec![
            ("/line_items", 200, json!({"object": "list", "data": {}})),
            ("/v1/", 200, sessao_sem_itens()),
        ],
        2,
    );
    assert_eq!(
        rodar(api(&base).sessao("cs_test_a1")).unwrap_err(),
        ErroApi::Formato
    );
    // acima do teto do corpo
    let mut grande = sessao_sem_itens();
    grande["metadata"] = json!({"x": "a".repeat(rustnf_app::stripe::api::TETO_DO_CORPO)});
    let (base, _) = stripe_local(vec![("/v1/", 200, grande)], 1);
    assert_eq!(
        rodar(api(&base).sessao("cs_test_a1")).unwrap_err(),
        ErroApi::Formato
    );
}

#[test]
fn id_fora_da_forma_do_stripe_nem_vai_a_rede() {
    let (base, pedidos) = stripe_local(vec![], 1);
    for id in ["", "cs/../../v1/charges", "cs test", "cs?x=1"] {
        assert_eq!(
            rodar(api(&base).sessao(id)).unwrap_err(),
            ErroApi::Id,
            "{id}"
        );
    }
    assert!(pedidos.lock().unwrap().is_empty());
}

#[test]
fn testar_a_chave_le_uma_sessao_da_lista() {
    let (base, pedidos) = stripe_local(
        vec![(
            "/v1/checkout/sessions?limit=1",
            200,
            json!({"object": "list", "data": [], "has_more": false}),
        )],
        1,
    );
    rodar(api(&base).testar()).unwrap();
    assert!(pedidos.lock().unwrap()[0].starts_with("GET /v1/checkout/sessions?limit=1 "));
    let (base, _) = stripe_local(vec![("/v1/", 401, json!({}))], 1);
    assert_eq!(
        rodar(api(&base).testar()).unwrap_err(),
        ErroApi::Recusada(401)
    );
    let (base, _) = stripe_local(
        vec![("/v1/", 200, json!({"object": "checkout.session"}))],
        1,
    );
    assert_eq!(rodar(api(&base).testar()).unwrap_err(), ErroApi::Formato);
}

#[test]
fn a_api_de_verdade_e_a_do_stripe() {
    assert_eq!(rustnf_app::stripe::api::BASE, "https://api.stripe.com");
    // o Debug nao mostra a chave
    let texto = format!("{:?}", api("http://127.0.0.1:9"));
    assert!(!texto.contains("rk_test"), "{texto}");
}

// ---------------------------------------------------------------- pendencias

static CONTADOR: AtomicUsize = AtomicUsize::new(0);

struct Pasta(PathBuf);

impl Pasta {
    fn nova() -> Self {
        let p = std::env::temp_dir().join(format!(
            "rustnf-stripe-pend-{}-{}",
            std::process::id(),
            CONTADOR.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for Pasta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pendencia(chave: &str, quando: &str) -> Pendencia {
    Pendencia {
        chave: chave.into(),
        quando: quando.into(),
        valor: Some("150.00".into()),
        motivos: vec!["o pagamento nao trouxe CPF/CNPJ".into()],
    }
}

#[test]
fn a_pendencia_fica_na_pasta_uma_por_sessao() {
    let pasta = Pasta::nova();
    assert!(pendencias::listar(&pasta.0).unwrap().is_empty());
    pendencias::gravar(
        &pasta.0,
        &pendencia("stripe-cs_test_b", "2026-12-20T10:00:00Z"),
    )
    .unwrap();
    pendencias::gravar(
        &pasta.0,
        &pendencia("stripe-cs_test_a", "2026-12-20T09:00:00Z"),
    )
    .unwrap();
    // o mesmo pagamento avisado de novo troca a pendencia, nao duplica
    let mut de_novo = pendencia("stripe-cs_test_b", "2026-12-20T11:00:00Z");
    de_novo.motivos = vec!["outro motivo".into()];
    pendencias::gravar(&pasta.0, &de_novo).unwrap();
    let lista = pendencias::listar(&pasta.0).unwrap();
    assert_eq!(
        lista,
        vec![
            pendencia("stripe-cs_test_a", "2026-12-20T09:00:00Z"),
            de_novo
        ]
    );
    assert!(pasta
        .0
        .join("stripe")
        .join("pendencias")
        .join("stripe-cs_test_a.json")
        .is_file());
    // resolvida, sai
    assert!(pendencias::apagar(&pasta.0, "stripe-cs_test_a").unwrap());
    assert!(!pendencias::apagar(&pasta.0, "stripe-cs_test_a").unwrap());
    assert_eq!(pendencias::listar(&pasta.0).unwrap().len(), 1);
}

#[test]
fn chave_que_nao_e_do_stripe_nao_vira_caminho() {
    let pasta = Pasta::nova();
    for chave in [
        "../fora",
        "stripe-cs_a/../../x",
        "",
        "stripe-cs a",
        "cs_test_a",
    ] {
        assert!(
            pendencias::gravar(&pasta.0, &pendencia(chave, "2026-12-20T10:00:00Z")).is_err(),
            "{chave}"
        );
        assert!(pendencias::apagar(&pasta.0, chave).is_err(), "{chave}");
    }
    assert!(!pasta.0.join("fora.json").exists());
}

#[test]
fn arquivo_estranho_na_pasta_das_pendencias_aparece_na_lista_e_nao_some() {
    let pasta = Pasta::nova();
    pendencias::gravar(
        &pasta.0,
        &pendencia("stripe-cs_test_a", "2026-12-20T10:00:00Z"),
    )
    .unwrap();
    // o temporario de uma gravacao interrompida nao e' pendencia
    let tmp = pasta
        .0
        .join("stripe")
        .join("pendencias")
        .join(".stripe-cs_test_y.json.1.1.tmp");
    std::fs::write(&tmp, "pela metade").unwrap();
    assert_eq!(pendencias::listar(&pasta.0).unwrap().len(), 1);
    let ruim = pasta
        .0
        .join("stripe")
        .join("pendencias")
        .join("stripe-cs_test_z.json");
    std::fs::write(&ruim, "nao e' json").unwrap();
    // nao esconde a venda boa nem some: entra na lista com o motivo
    let lista = pendencias::listar(&pasta.0).unwrap();
    assert_eq!(lista.len(), 2);
    let estranha = lista
        .iter()
        .find(|p| p.chave == "stripe-cs_test_z")
        .unwrap();
    assert!(estranha.motivos[0].contains("estragado"), "{estranha:?}");
    assert!(lista.iter().any(|p| p.chave == "stripe-cs_test_a"));
    assert!(ruim.is_file());
}

#[test]
fn o_valor_da_pendencia_e_o_que_o_cliente_pagou() {
    assert_eq!(nfse::reais(&sessao_sem_itens()), Some("150.00".into()));
    let mut s = sessao_sem_itens();
    s["currency"] = json!("usd");
    assert_eq!(nfse::reais(&s), None);
    s["currency"] = json!("brl");
    s["amount_total"] = json!(0);
    assert_eq!(nfse::reais(&s), None);
    s["amount_total"] = json!(7);
    assert_eq!(nfse::reais(&s), Some("0.07".into()));
}

// ---------------------------------------------------------------- [stripe]

fn config(texto: &str) -> Result<Config, ErroConfig> {
    let c = Config::de_texto(texto)?;
    c.validar()?;
    Ok(c)
}

fn campo_invalido(texto: &str) -> String {
    match config(texto) {
        Err(ErroConfig::Invalido { secao, campo, .. }) => {
            assert_eq!(secao, "stripe");
            campo
        }
        outro => panic!("{outro:?}"),
    }
}

#[test]
fn sem_a_secao_a_ponte_fica_desligada() {
    let c = config("").unwrap();
    assert_eq!(c.stripe.modo(), None);
    // e nao aparece no arquivo gravado
    assert!(!c.para_toml().unwrap().contains("stripe"));
}

#[test]
fn a_secao_vira_as_regras_do_pedido() {
    let c = config(
        r#"
[stripe]
modo = "aguardar"
servico_padrao = "consultoria"
campo_documento = "documento"

[stripe.base.valores.total]
percentual_sn = "4.50"
"#,
    )
    .unwrap();
    assert_eq!(c.stripe.modo(), Some(ModoStripe::Aguardar));
    let r = c.stripe.regras(true);
    assert!(r.producao);
    assert_eq!(r.campo_documento, "documento");
    assert_eq!(r.servico_padrao.as_deref(), Some("consultoria"));
    assert_eq!(
        r.base,
        json!({"valores": {"total": {"percentual_sn": "4.50"}}})
    );
    // e volta igual ao arquivo
    let de_novo = config(&c.para_toml().unwrap()).unwrap();
    assert_eq!(de_novo.stripe, c.stripe);
    assert_eq!(
        config("[stripe]\nmodo = \"emitir\"").unwrap().stripe.modo(),
        Some(ModoStripe::Emitir)
    );
}

#[test]
fn padroes_da_secao() {
    let c = config("[stripe]\nmodo = \"aguardar\"").unwrap();
    let r = c.stripe.regras(false);
    assert_eq!(r.campo_documento, nfse::CAMPO_DOCUMENTO);
    assert_eq!(r.servico_padrao, None);
    assert_eq!(r.base, json!({}));
}

#[test]
fn valores_que_nao_servem_apontam_o_campo() {
    assert_eq!(campo_invalido("[stripe]\nmodo = \"automatico\""), "modo");
    assert_eq!(
        campo_invalido("[stripe]\nmodo = \"aguardar\"\ncampo_documento = \"cpf_cnpj\""),
        "campo_documento"
    );
    assert_eq!(
        campo_invalido("[stripe]\nmodo = \"aguardar\"\nversao_api = \"2026 12\""),
        "versao_api"
    );
    assert_eq!(
        campo_invalido("[stripe]\nmodo = \"aguardar\"\n[stripe.base]\ntomador = \"x\""),
        "base"
    );
    assert_eq!(
        campo_invalido("[stripe]\nmodo = \"aguardar\"\n[stripe.base.valores]\nservico = \"1.00\""),
        "base"
    );
    // campo desconhecido na secao e' erro de sintaxe, como no resto do arquivo (segredo nunca vai no arquivo)
    assert!(matches!(
        config("[stripe]\nsegredo = \"whsec_x\""),
        Err(ErroConfig::Sintaxe { .. })
    ));
}

#[test]
fn resolver_a_pendencia_registra_quem_resolveu_e_tira_da_pasta() {
    use rustnf_app::agente::Quem;
    use rustnf_app::trilha::{Solicitante, Trilha};
    let pasta = Pasta::nova();
    pendencias::gravar(
        &pasta.0,
        &pendencia("stripe-cs_test_a", "2026-12-20T10:00:00Z"),
    )
    .unwrap();
    let quem = Quem::janela(Solicitante::declarado("maria"));
    assert!(pendencias::resolver(&pasta.0, "stripe-cs_test_a", &quem).unwrap());
    assert!(pendencias::listar(&pasta.0).unwrap().is_empty());
    // o registro guarda quem resolveu e qual venda, antes e depois
    let linhas = Trilha::abrir(&pasta.0)
        .ler(None, chrono::Utc::now())
        .unwrap();
    let nossas: Vec<_> = linhas
        .iter()
        .filter(|l| l["acao"] == "resolver_pendencia_stripe")
        .collect();
    assert_eq!(nossas.len(), 2, "{linhas:?}");
    assert!(nossas
        .iter()
        .all(|l| l["alvo"] == "stripe-cs_test_a" && l["solicitante"]["nome"] == "maria"));
    assert_eq!(nossas[1]["resultado"], "ok");
    // a que nao existe: nada a fazer, nada registrado
    assert!(!pendencias::resolver(&pasta.0, "stripe-cs_test_a", &quem).unwrap());
    let depois = Trilha::abrir(&pasta.0)
        .ler(None, chrono::Utc::now())
        .unwrap();
    assert_eq!(depois.len(), linhas.len());
    // a chave fora da forma e' recusada sem virar caminho
    let erro = pendencias::resolver(&pasta.0, "../fora", &quem).unwrap_err();
    assert!(erro.to_string().contains("stripe-"), "{erro}");
}

#[test]
fn dois_ja_resolvi_ao_mesmo_tempo_resolvem_a_venda_uma_vez_so() {
    use rustnf_app::agente::Quem;
    use rustnf_app::trilha::{Solicitante, Trilha};
    use std::sync::{Arc, Barrier};
    let pasta = Pasta::nova();
    pendencias::gravar(
        &pasta.0,
        &pendencia("stripe-cs_test_corrida", "2026-12-20T10:00:00Z"),
    )
    .unwrap();
    let largada = Arc::new(Barrier::new(8));
    let fios: Vec<_> = (0..8)
        .map(|i| {
            let (p, largada) = (pasta.0.clone(), Arc::clone(&largada));
            std::thread::spawn(move || {
                let quem = Quem::janela(Solicitante::declarado(&format!("pessoa{i}")));
                largada.wait();
                pendencias::resolver(&p, "stripe-cs_test_corrida", &quem).unwrap()
            })
        })
        .collect();
    let resolveram = fios
        .into_iter()
        .map(|f| f.join().unwrap())
        .filter(|r| *r)
        .count();
    assert_eq!(resolveram, 1);
    let linhas = Trilha::abrir(&pasta.0)
        .ler(None, chrono::Utc::now())
        .unwrap();
    let ok = linhas
        .iter()
        .filter(|l| l["acao"] == "resolver_pendencia_stripe" && l["resultado"] == "ok")
        .count();
    assert_eq!(ok, 1, "{linhas:?}");
}

/// Varias leituras juntas da venda cujo pedido sumiu: todas a mostram, uma vez so'. A que a pessoa ja' resolveu nao volta.
#[test]
fn a_venda_do_pedido_perdido_volta_uma_vez_e_a_resolvida_nao() {
    for rodada in 0..20 {
        let pasta = Pasta::nova();
        let raiz = pasta.0.clone();
        let chave = format!("stripe-cs_test_{rodada}");
        pendencias::esperar(&raiz, &chave, "00112233aabbccdd", None).unwrap();
        let largada = std::sync::Barrier::new(4);
        std::thread::scope(|s| {
            let leituras: Vec<_> = (0..4)
                .map(|_| {
                    s.spawn(|| {
                        largada.wait();
                        pendencias::listar(&raiz).map(|l| l.len())
                    })
                })
                .collect();
            for l in leituras {
                assert_eq!(l.join().unwrap().unwrap(), 1, "rodada {rodada}");
            }
        });
        let quem =
            rustnf_app::agente::Quem::janela(rustnf_app::trilha::Solicitante::declarado("maria"));
        assert!(pendencias::resolver(&raiz, &chave, &quem).unwrap());
        pendencias::esperar(&raiz, &chave, "00112233aabbccdd", None).unwrap();
        assert!(pendencias::listar(&raiz).unwrap().is_empty());
    }
}
