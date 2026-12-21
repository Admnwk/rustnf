// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A ponte do Stripe para a NFS-e, sem rede: a assinatura do webhook, o evento e a sessao do Checkout que vira pedido.
//! As assinaturas esperadas foram calculadas fora do Rust (HMAC-SHA256 do Python), para nao conferir o codigo com ele
//! mesmo.

use rustnf_app::segredo::Segredo;
use rustnf_app::stripe::assinatura::{self, ErroAssinatura};
use rustnf_app::stripe::evento::{self, Acao};
use rustnf_app::stripe::nfse::{self, Decisao, Regras};
use serde_json::{json, Value};

const CORPO: &[u8] = br#"{"id":"evt_teste","object":"event"}"#;
const T: i64 = 1_766_000_000;
// hmac.new(b"whsec_teste_rustnf", b"1766000000." + CORPO, sha256)
const V1_CERTA: &str = "e226d922210a207f68a64718efa0861ff0a8b50e7afff745e59c657caeedf73f";
// a mesma conta com o segredo antigo (troca de segredo: o Stripe manda as duas por ate' 7 dias)
const V1_ANTIGA: &str = "291707219682fb99d5c8b97c02a79d8cc985f0b961268d07e5111a067b9a6081";

fn segredo() -> Segredo {
    Segredo::novo("whsec_teste_rustnf".into())
}

// ---------------------------------------------------------------- assinatura

#[test]
fn aceita_a_assinatura_certa() {
    let cab = format!("t={T},v1={V1_CERTA}");
    assert_eq!(
        assinatura::conferir(CORPO, &cab, &segredo(), T + 10),
        Ok(())
    );
}

#[test]
fn assinar_da_o_mesmo_cabecalho_que_o_stripe() {
    assert_eq!(
        assinatura::assinar(CORPO, &segredo(), T),
        format!("t={T},v1={V1_CERTA}")
    );
}

#[test]
fn aceita_se_qualquer_v1_confere() {
    let cab = format!("t={T},v1={V1_ANTIGA},v1={V1_CERTA}");
    assert_eq!(assinatura::conferir(CORPO, &cab, &segredo(), T), Ok(()));
    let cab = format!("t={T},v1={V1_CERTA},v1={V1_ANTIGA}");
    assert_eq!(assinatura::conferir(CORPO, &cab, &segredo(), T), Ok(()));
}

#[test]
fn recusa_o_corpo_mudado() {
    let cab = format!("t={T},v1={V1_CERTA}");
    let mudado = br#"{"id":"evt_teste","object":"evento"}"#;
    assert_eq!(
        assinatura::conferir(mudado, &cab, &segredo(), T),
        Err(ErroAssinatura::NaoConfere)
    );
}

#[test]
fn recusa_o_segredo_errado_e_o_horario_trocado() {
    let cab = format!("t={T},v1={V1_CERTA}");
    let outro = Segredo::novo("whsec_outro".into());
    assert_eq!(
        assinatura::conferir(CORPO, &cab, &outro, T),
        Err(ErroAssinatura::NaoConfere)
    );
    // o horario entra na conta: o mesmo v1 com outro `t` nao confere
    let cab = format!("t={},v1={V1_CERTA}", T + 1);
    assert_eq!(
        assinatura::conferir(CORPO, &cab, &segredo(), T + 1),
        Err(ErroAssinatura::NaoConfere)
    );
}

#[test]
fn recusa_o_aviso_velho_na_tolerancia_de_cinco_minutos() {
    let cab = format!("t={T},v1={V1_CERTA}");
    assert_eq!(assinatura::TOLERANCIA_S, 300);
    assert_eq!(
        assinatura::conferir(CORPO, &cab, &segredo(), T + 300),
        Ok(())
    );
    assert_eq!(
        assinatura::conferir(CORPO, &cab, &segredo(), T + 301),
        Err(ErroAssinatura::ForaDoPrazo)
    );
    // relogio da maquina atrasado: como nas bibliotecas do Stripe, so' o aviso velho e' recusado
    assert_eq!(
        assinatura::conferir(CORPO, &cab, &segredo(), T - 3600),
        Ok(())
    );
}

#[test]
fn so_o_esquema_v1_vale() {
    // v0 e' so' do ambiente de teste do Stripe e nao e' conferido
    let cab = format!("t={T},v0={V1_CERTA}");
    assert_eq!(
        assinatura::conferir(CORPO, &cab, &segredo(), T),
        Err(ErroAssinatura::Formato)
    );
    // esquema desconhecido junto do v1 nao atrapalha
    let cab = format!("t={T},v9=abc,v1={V1_CERTA}");
    assert_eq!(assinatura::conferir(CORPO, &cab, &segredo(), T), Ok(()));
    // v1 que nao e' hexadecimal nao confere, e o seguinte ainda vale
    let cab = format!("t={T},v1=zz,v1={V1_CERTA}");
    assert_eq!(assinatura::conferir(CORPO, &cab, &segredo(), T), Ok(()));
}

#[test]
fn o_horario_assinado_e_o_texto_do_t_e_o_primeiro_vale() {
    // o mesmo numero escrito de outro jeito nao e' o texto que o Stripe assinou
    let cab = format!("t=+{T},v1={V1_CERTA}");
    assert_eq!(
        assinatura::conferir(CORPO, &cab, &segredo(), T),
        Err(ErroAssinatura::NaoConfere)
    );
    let cab = format!("t={T},t={},v1={V1_CERTA}", T + 1);
    assert_eq!(assinatura::conferir(CORPO, &cab, &segredo(), T), Ok(()));
    let cab = format!("t={},t={T},v1={V1_CERTA}", T + 1);
    assert_eq!(
        assinatura::conferir(CORPO, &cab, &segredo(), T + 1),
        Err(ErroAssinatura::NaoConfere)
    );
}

#[test]
fn cabecalho_sem_horario_ou_sem_assinatura_e_formato() {
    for cab in [
        String::new(),
        format!("v1={V1_CERTA}"),
        format!("t=,v1={V1_CERTA}"),
        format!("t=ontem,v1={V1_CERTA}"),
        format!("t={T}"),
        format!("t={T},v1="),
        "lixo".to_string(),
    ] {
        assert_eq!(
            assinatura::conferir(CORPO, &cab, &segredo(), T),
            Err(ErroAssinatura::Formato),
            "{cab}"
        );
    }
}

#[test]
fn o_erro_nao_mostra_o_segredo() {
    let cab = format!("t={T},v1={V1_CERTA}");
    let e = assinatura::conferir(CORPO, &cab, &Segredo::novo("whsec_xyz".into()), T).unwrap_err();
    let texto = format!("{e} {e:?}");
    assert!(!texto.contains("whsec_xyz"), "{texto}");
    assert!(!e.to_string().is_empty());
}

// ---------------------------------------------------------------- evento

fn evento_json(tipo: &str, sessao: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "id": "evt_1",
        "object": "event",
        "type": tipo,
        "livemode": false,
        "created": T,
        "data": {"object": sessao}
    }))
    .unwrap()
}

fn sessao_do_evento(payment_status: &str, mode: &str) -> Value {
    json!({"id": "cs_test_a1", "object": "checkout.session", "mode": mode, "payment_status": payment_status})
}

#[test]
fn checkout_pago_pede_a_sessao() {
    for tipo in [
        "checkout.session.completed",
        "checkout.session.async_payment_succeeded",
    ] {
        let a = evento::ler(&evento_json(tipo, sessao_do_evento("paid", "payment"))).unwrap();
        assert_eq!(a.id, "evt_1");
        assert_eq!(a.tipo, tipo);
        assert!(!a.livemode);
        assert_eq!(a.acao, Acao::BuscarSessao("cs_test_a1".into()), "{tipo}");
    }
}

#[test]
fn boleto_ainda_nao_pago_espera_o_aviso_do_pagamento() {
    let a = evento::ler(&evento_json(
        "checkout.session.completed",
        sessao_do_evento("unpaid", "payment"),
    ))
    .unwrap();
    match a.acao {
        Acao::Ignorar(m) => assert!(m.contains("aguardando o pagamento"), "{m}"),
        outra => panic!("{outra:?}"),
    }
}

#[test]
fn o_que_nao_e_venda_paga_nao_gera_nota() {
    let casos = [
        (
            "checkout.session.completed",
            sessao_do_evento("no_payment_required", "payment"),
        ),
        (
            "checkout.session.completed",
            sessao_do_evento("paid", "subscription"),
        ),
        (
            "checkout.session.completed",
            sessao_do_evento("paid", "setup"),
        ),
        (
            "checkout.session.async_payment_failed",
            sessao_do_evento("unpaid", "payment"),
        ),
        ("charge.refunded", json!({"id": "ch_1", "object": "charge"})),
    ];
    for (tipo, sessao) in casos {
        let a = evento::ler(&evento_json(tipo, sessao)).unwrap();
        assert!(matches!(a.acao, Acao::Ignorar(_)), "{tipo}: {:?}", a.acao);
    }
}

#[test]
fn evento_que_nao_se_le_e_erro() {
    assert!(evento::ler(b"nao e' json").is_err());
    assert!(evento::ler(br#"{"id":"x","object":"charge"}"#).is_err());
    // so' o `object` errado: o resto e' de um checkout pago
    let mut nao_evento: Value = serde_json::from_slice(&evento_json(
        "checkout.session.completed",
        sessao_do_evento("paid", "payment"),
    ))
    .unwrap();
    nao_evento["object"] = json!("charge");
    assert!(evento::ler(&serde_json::to_vec(&nao_evento).unwrap()).is_err());
    assert!(evento::ler(br#"{"object":"event","type":"checkout.session.completed"}"#).is_err());
    // sessao paga sem id: nao ha o que buscar
    let sem_id = json!({"object": "checkout.session", "mode": "payment", "payment_status": "paid"});
    assert!(evento::ler(&evento_json("checkout.session.completed", sem_id)).is_err());
}

// ---------------------------------------------------------------- sessao -> pedido da NFS-e

fn campo_texto(key: &str, valor: &str) -> Value {
    json!({"key": key, "type": "text", "optional": false,
           "label": {"type": "custom", "custom": "CPF ou CNPJ"},
           "text": {"value": valor}, "numeric": null, "dropdown": null})
}

fn item(metadata_preco: Value, produto: Value) -> Value {
    json!({"id": "li_1", "object": "item", "description": "Consultoria", "quantity": 1, "currency": "brl",
           "amount_total": 15000,
           "price": {"id": "price_1", "object": "price", "metadata": metadata_preco, "product": produto}})
}

/// Uma sessao paga de R$ 150,00, como o Stripe devolve com `expand[]=line_items.data.price.product`.
fn sessao() -> Value {
    json!({
        "id": "cs_test_a1",
        "object": "checkout.session",
        "mode": "payment",
        "status": "complete",
        "payment_status": "paid",
        "currency": "brl",
        "amount_subtotal": 15000,
        "amount_total": 15000,
        "total_details": {"amount_discount": 0, "amount_shipping": 0, "amount_tax": 0},
        "livemode": false,
        "created": T,
        "custom_fields": [campo_texto("cpfcnpj", "529.982.247-25")],
        "customer_details": {"name": "Cliente Teste", "email": "cliente@exemplo.com.br", "address": null,
                             "tax_ids": []},
        "line_items": {"object": "list", "has_more": false,
                       "data": [item(json!({"rustnf_servico": "consultoria"}), json!("prod_1"))]}
    })
}

fn regras() -> Regras {
    Regras::nova(false)
}

fn emitir(d: Decisao) -> (String, Value) {
    match d {
        Decisao::Emitir { chave, pedido } => (chave, pedido),
        outra => panic!("{outra:?}"),
    }
}

fn faltou(d: Decisao) -> Vec<String> {
    match d {
        Decisao::Faltou { chave, motivos } => {
            assert_eq!(chave, "stripe-cs_test_a1");
            assert!(!motivos.is_empty());
            motivos
        }
        outra => panic!("{outra:?}"),
    }
}

fn ignorar(d: Decisao) -> String {
    match d {
        Decisao::Ignorar { motivo } => motivo,
        outra => panic!("{outra:?}"),
    }
}

#[test]
fn sessao_paga_vira_pedido_da_nfse() {
    let (chave, pedido) = emitir(nfse::pedido(&sessao(), &regras()));
    assert_eq!(chave, "stripe-cs_test_a1");
    assert_eq!(
        pedido,
        json!({
            "servico": "consultoria",
            "tomador": {"nome": "Cliente Teste", "documento": "52998224725", "email": "cliente@exemplo.com.br"},
            "valores": {"servico": "150.00"}
        })
    );
}

#[test]
fn a_base_da_configuracao_completa_o_pedido() {
    let mut r = regras();
    r.base = json!({"valores": {"total": {"percentual_sn": "4.50"}}, "informacoes_complementares": "Pago pelo site"});
    assert_eq!(r.conferir(), Ok(()));
    let (_, pedido) = emitir(nfse::pedido(&sessao(), &r));
    assert_eq!(
        pedido["valores"],
        json!({"total": {"percentual_sn": "4.50"}, "servico": "150.00"})
    );
    assert_eq!(pedido["informacoes_complementares"], "Pago pelo site");
    assert_eq!(pedido["servico"], "consultoria");
}

#[test]
fn a_base_nao_traz_quem_recebe_nem_o_servico_nem_o_valor() {
    for base in [
        json!({"tomador": {"nome": "X"}}),
        json!({"cliente": "padaria"}),
        json!({"servico": "outro"}),
        json!({"valores": {"servico": "1.00"}}),
        json!({"numero": 7}),
        json!("texto"),
    ] {
        let mut r = regras();
        r.base = base.clone();
        assert!(r.conferir().is_err(), "{base}");
        let m = faltou(nfse::pedido(&sessao(), &r));
        assert!(m.iter().any(|m| m.contains("[stripe]")), "{base}: {m:?}");
    }
}

#[test]
fn o_valor_e_o_que_o_cliente_pagou_em_centavos() {
    for (centavos, texto) in [
        (1, "0.01"),
        (99, "0.99"),
        (100_005, "1000.05"),
        (15000, "150.00"),
    ] {
        let mut s = sessao();
        s["amount_total"] = json!(centavos);
        let (_, pedido) = emitir(nfse::pedido(&s, &regras()));
        assert_eq!(pedido["valores"]["servico"], texto);
    }
    // com cupom: vale o total depois do desconto
    let mut s = sessao();
    s["amount_total"] = json!(12000);
    s["total_details"]["amount_discount"] = json!(3000);
    let (_, pedido) = emitir(nfse::pedido(&s, &regras()));
    assert_eq!(pedido["valores"]["servico"], "120.00");
}

#[test]
fn o_servico_vem_do_preco_do_produto_ou_do_padrao() {
    // do produto (expandido), quando o preco nao diz
    let mut s = sessao();
    s["line_items"]["data"][0] = item(
        json!({}),
        json!({"id": "prod_1", "object": "product",
                                                         "metadata": {"rustnf_servico": "aula"}}),
    );
    let (_, p) = emitir(nfse::pedido(&s, &regras()));
    assert_eq!(p["servico"], "aula");
    // o preco vence o produto
    s["line_items"]["data"][0]["price"]["metadata"] = json!({"rustnf_servico": "consultoria"});
    let (_, p) = emitir(nfse::pedido(&s, &regras()));
    assert_eq!(p["servico"], "consultoria");
    // sem nada no Stripe, o padrao da configuracao
    let mut s = sessao();
    s["line_items"]["data"][0] = item(json!({}), json!("prod_1"));
    let mut r = regras();
    r.servico_padrao = Some("revisao".into());
    let (_, p) = emitir(nfse::pedido(&s, &r));
    assert_eq!(p["servico"], "revisao");
    // e sem padrao, a pessoa emite pela tela
    let m = faltou(nfse::pedido(&s, &regras()));
    assert!(m.iter().any(|m| m.contains("rustnf_servico")), "{m:?}");
}

#[test]
fn servicos_diferentes_numa_compra_nao_cabem_numa_nfse() {
    let mut s = sessao();
    let outro = item(json!({"rustnf_servico": "aula"}), json!("prod_2"));
    s["line_items"]["data"].as_array_mut().unwrap().push(outro);
    let m = faltou(nfse::pedido(&s, &regras()));
    assert!(
        m.iter()
            .any(|m| m.contains("aula") && m.contains("consultoria")),
        "{m:?}"
    );
    // o mesmo servico em dois itens e' uma nota so', pelo total pago
    let mut s = sessao();
    let mesmo = item(json!({"rustnf_servico": "consultoria"}), json!("prod_2"));
    s["line_items"]["data"].as_array_mut().unwrap().push(mesmo);
    s["amount_total"] = json!(30000);
    let (_, p) = emitir(nfse::pedido(&s, &regras()));
    assert_eq!(p["valores"]["servico"], "300.00");
}

#[test]
fn documento_com_digito_errado_nao_vira_nota_e_nao_aparece_inteiro() {
    let mut s = sessao();
    s["custom_fields"] = json!([campo_texto("cpfcnpj", "529.982.247-26")]);
    let m = faltou(nfse::pedido(&s, &regras()));
    let todas = m.join(" | ");
    assert!(todas.contains("CPF/CNPJ"), "{todas}");
    assert!(!todas.contains("52998224726"), "{todas}");
    assert!(!todas.contains("982.247"), "{todas}");
}

#[test]
fn sem_documento_no_campo_usa_o_do_stripe_e_sem_nenhum_falta() {
    // o campo do Checkout vazio e o CNPJ em `tax_ids`: vale o CNPJ, com o nome da empresa
    let mut s = sessao();
    s["custom_fields"] = json!([]);
    s["customer_details"]["tax_ids"] = json!([{"type": "br_cnpj", "value": "11.222.333/0001-81"}]);
    s["customer_details"]["business_name"] = json!("Empresa Exemplo LTDA");
    let (_, p) = emitir(nfse::pedido(&s, &regras()));
    assert_eq!(p["tomador"]["documento"], "11222333000181");
    assert_eq!(p["tomador"]["nome"], "Empresa Exemplo LTDA");
    // documento de outro pais em `tax_ids` nao serve
    s["customer_details"]["tax_ids"] = json!([{"type": "eu_vat", "value": "DE123456789"}]);
    let m = faltou(nfse::pedido(&s, &regras()));
    assert!(m.iter().any(|m| m.contains("cpfcnpj")), "{m:?}");
}

#[test]
fn o_campo_do_documento_e_o_da_configuracao_e_aceita_o_numerico() {
    let mut s = sessao();
    s["custom_fields"] = json!([{"key": "documento", "type": "numeric", "optional": false,
                                 "numeric": {"value": "52998224725"}, "text": null, "dropdown": null}]);
    let m = faltou(nfse::pedido(&s, &regras()));
    assert!(m.iter().any(|m| m.contains("cpfcnpj")), "{m:?}");
    let mut r = regras();
    r.campo_documento = "documento".into();
    let (_, p) = emitir(nfse::pedido(&s, &r));
    assert_eq!(p["tomador"]["documento"], "52998224725");
}

#[test]
fn sem_nome_falta_e_os_motivos_vem_juntos() {
    let mut s = sessao();
    s["customer_details"]["name"] = Value::Null;
    s["custom_fields"] = json!([]);
    s["line_items"]["data"][0] = item(json!({}), json!("prod_1"));
    let m = faltou(nfse::pedido(&s, &regras()));
    assert_eq!(m.len(), 3, "{m:?}");
}

#[test]
fn email_estranho_fica_fora_da_nota() {
    for email in [
        json!("sem-arroba"),
        json!(format!("{}@exemplo.com.br", "a".repeat(70))),
        Value::Null,
    ] {
        let mut s = sessao();
        s["customer_details"]["email"] = email.clone();
        let (_, p) = emitir(nfse::pedido(&s, &regras()));
        assert!(p["tomador"].get("email").is_none(), "{email}");
    }
}

/// Uma mudanca na sessao de exemplo.
type Mexer = fn(&mut Value);

#[test]
fn o_que_a_nfse_nao_leva_fica_para_a_pessoa() {
    let casos: [(&str, Mexer); 5] = [
        ("moeda", |s| s["currency"] = json!("usd")),
        ("frete", |s| {
            s["total_details"]["amount_shipping"] = json!(1000)
        }),
        ("imposto", |s| s["total_details"]["amount_tax"] = json!(500)),
        ("itens", |s| s["line_items"]["has_more"] = json!(true)),
        ("valor", |s| s["amount_total"] = json!(0)),
    ];
    for (palavra, mexer) in casos {
        let mut s = sessao();
        mexer(&mut s);
        let m = faltou(nfse::pedido(&s, &regras()));
        assert!(m.iter().any(|m| m.contains(palavra)), "{palavra}: {m:?}");
    }
}

#[test]
fn pagamento_de_teste_nunca_vira_nota_de_producao() {
    let r = Regras::nova(true);
    let m = ignorar(nfse::pedido(&sessao(), &r));
    assert!(m.contains("teste"), "{m}");
}

#[test]
fn pagamento_real_com_o_emitente_em_homologacao_fica_para_a_pessoa() {
    let mut s = sessao();
    s["livemode"] = json!(true);
    let m = faltou(nfse::pedido(&s, &regras()));
    assert!(m.iter().any(|m| m.contains("homologacao")), "{m:?}");
    // e em producao vai
    let (chave, _) = emitir(nfse::pedido(&s, &Regras::nova(true)));
    assert_eq!(chave, "stripe-cs_test_a1");
}

#[test]
fn sessao_nao_paga_ou_de_outro_tipo_e_ignorada() {
    for mexer in [
        (|s: &mut Value| s["payment_status"] = json!("unpaid")) as Mexer,
        |s| s["mode"] = json!("subscription"),
        |s| s["object"] = json!("charge"),
        |s| s["id"] = json!("cs com espaco"),
        |s| s["id"] = Value::Null,
    ] {
        let mut s = sessao();
        mexer(&mut s);
        let _ = ignorar(nfse::pedido(&s, &regras()));
    }
}
