// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os dois segredos do Stripe no cofre: guardar, saber se estao, ler para o servidor e apagar, sempre por emitente e
//! sem nunca repetir o valor numa mensagem.

use rustnf_app::cofre::{Cofre, CofreEmMemoria};
use rustnf_app::config::Config;
use rustnf_app::erro::Erro;
use rustnf_app::segredo::Segredo;
use rustnf_app::stripe::cofre::{self, ModoDaChave, Qual};

const WEBHOOK: &str = concat!("whsec_", "TesteDoWebhook0123456789");
const CHAVE: &str = concat!("rk_test_", "TesteDaChaveRestrita0123");

fn config(cnpj: &str) -> Config {
    let mut c = Config::default();
    c.emitente.cnpj = cnpj.into();
    c
}

fn s(v: &str) -> Segredo {
    Segredo::novo(v.into())
}

#[test]
fn guardar_ler_e_apagar_cada_um_no_seu_lugar() {
    let mem = CofreEmMemoria::novo();
    let c = config("11222333000181");
    for q in Qual::OS_DOIS {
        assert!(!cofre::existe(&mem, &c, q).unwrap());
        assert!(cofre::ler(&mem, &c, q).unwrap().is_none());
    }
    cofre::guardar(&mem, &c, Qual::Webhook, &s(WEBHOOK)).unwrap();
    assert!(cofre::existe(&mem, &c, Qual::Webhook).unwrap());
    assert!(!cofre::existe(&mem, &c, Qual::Chave).unwrap());
    cofre::guardar(&mem, &c, Qual::Chave, &s(CHAVE)).unwrap();
    assert_eq!(
        cofre::ler(&mem, &c, Qual::Webhook)
            .unwrap()
            .unwrap()
            .expor(),
        WEBHOOK
    );
    assert_eq!(
        cofre::ler(&mem, &c, Qual::Chave).unwrap().unwrap().expor(),
        CHAVE
    );
    // o item tem nome proprio por emitente: outro CNPJ nao enxerga
    assert_eq!(
        mem.ler("stripe-webhook:11222333000181")
            .unwrap()
            .unwrap()
            .expor(),
        WEBHOOK
    );
    assert_eq!(
        mem.ler("stripe-chave:11222333000181")
            .unwrap()
            .unwrap()
            .expor(),
        CHAVE
    );
    let outro = config("99888777000166");
    assert!(!cofre::existe(&mem, &outro, Qual::Webhook).unwrap());
    // apagar um nao apaga o outro
    cofre::apagar(&mem, &c, Qual::Webhook).unwrap();
    assert!(!cofre::existe(&mem, &c, Qual::Webhook).unwrap());
    assert!(cofre::existe(&mem, &c, Qual::Chave).unwrap());
    // apagar o que nao esta nao e' erro
    cofre::apagar(&mem, &c, Qual::Webhook).unwrap();
}

#[test]
fn o_emitente_sem_documento_nao_tem_lugar_no_cofre() {
    let mem = CofreEmMemoria::novo();
    let erro = cofre::guardar(&mem, &Config::default(), Qual::Webhook, &s(WEBHOOK)).unwrap_err();
    assert!(matches!(erro, Erro::Uso(_)), "{erro:?}");
    assert!(erro.to_string().contains("CNPJ ou CPF"), "{erro}");
    // com CPF serve
    let mut c = Config::default();
    c.emitente.cpf = "52998224725".into();
    cofre::guardar(&mem, &c, Qual::Webhook, &s(WEBHOOK)).unwrap();
    assert!(mem.ler("stripe-webhook:52998224725").unwrap().is_some());
}

#[test]
fn o_valor_errado_e_recusado_sem_ser_repetido() {
    let mem = CofreEmMemoria::novo();
    let c = config("11222333000181");
    let casos: [(Qual, &str, &str); 7] = [
        (
            Qual::Webhook,
            concat!("rk_test_", "trocado0123456789"),
            "whsec_",
        ),
        (Qual::Webhook, "abcdefghijklmnop", "whsec_"),
        (
            Qual::Chave,
            concat!("sk_test_", "ChaveSecretaInteira0123"),
            "RESTRITA",
        ),
        (
            Qual::Chave,
            concat!("sk_live_", "ChaveSecretaInteira0123"),
            "RESTRITA",
        ),
        (Qual::Chave, "pk_test_ChavePublicavel012345", "rk_"),
        (Qual::Chave, "rk_test_com espaco no meio", "espaco"),
        (Qual::Webhook, "whsec_ab1", "curto"),
    ];
    for (q, valor, esperado) in casos {
        let erro = cofre::guardar(&mem, &c, q, &s(valor)).unwrap_err();
        let texto = erro.to_string();
        assert!(matches!(erro, Erro::Entrada(_)), "{valor}: {erro:?}");
        assert!(texto.contains(esperado), "{valor}: {texto}");
        assert!(!texto.contains(valor), "repetiu o valor: {texto}");
        assert!(!cofre::existe(&mem, &c, q).unwrap(), "{valor} foi guardado");
    }
    for vazio in ["", "   "] {
        let erro = cofre::conferir(Qual::Chave, &s(vazio)).unwrap_err();
        assert!(erro.to_string().contains("vazi"), "{erro}");
    }
    // caractere de controle e fora do ASCII
    for ruim in [
        "whsec_abc\ndef0123456",
        concat!("whsec_", "abcdef0123456\u{e9}"),
    ] {
        assert!(
            cofre::conferir(Qual::Webhook, &s(ruim)).is_err(),
            "{ruim:?}"
        );
    }
    // grande demais
    let longo = format!("rk_test_{}", "a".repeat(600));
    assert!(cofre::conferir(Qual::Chave, &s(&longo)).is_err());
}

#[test]
fn o_que_estava_no_cofre_e_conferido_de_novo_ao_ler() {
    // um item gravado por fora (ou de uma versao que nao conferia) nunca chega ao servidor
    let mem = CofreEmMemoria::novo();
    let c = config("11222333000181");
    mem.guardar(
        "stripe-chave:11222333000181",
        &s(concat!("sk_live_", "ChaveSecretaInteira0123")),
    )
    .unwrap();
    let erro = cofre::ler(&mem, &c, Qual::Chave).unwrap_err();
    assert!(erro.to_string().contains("RESTRITA"), "{erro}");
    assert!(!erro.to_string().contains("sk_live_Chave"), "{erro}");
    // existe diz que ha item (a tela mostra "guardado" e o servidor recusa com o motivo)
    assert!(cofre::existe(&mem, &c, Qual::Chave).unwrap());
}

#[test]
fn o_modo_da_conta_pela_chave() {
    assert_eq!(
        cofre::modo_da_chave(&s(concat!("rk_test_", "abc0123456789"))),
        Some(ModoDaChave::Teste)
    );
    assert_eq!(
        cofre::modo_da_chave(&s(concat!("rk_live_", "abc0123456789"))),
        Some(ModoDaChave::Producao)
    );
    assert_eq!(cofre::modo_da_chave(&s("rk_abc0123456789")), None);
    assert_eq!(
        cofre::modo_da_chave(&s(concat!("whsec_", "abc0123456789"))),
        None
    );
}

#[test]
fn o_cofre_desligado_diz_o_que_fazer_para_o_stripe() {
    let desligado = rustnf_app::cofre::CofreDesligado;
    let c = config("11222333000181");
    let erro = cofre::ler(&desligado, &c, Qual::Chave).unwrap_err();
    let texto = erro.to_string();
    // nao manda usar --senha-env (que e' do certificado)
    assert!(!texto.contains("--senha"), "{texto}");
    assert!(texto.contains("--stripe-chave-env"), "{texto}");
    let erro = cofre::ler(&desligado, &c, Qual::Webhook).unwrap_err();
    assert!(erro.to_string().contains("--stripe-segredo-env"), "{erro}");
}

#[test]
fn os_nomes_para_a_tela() {
    assert!(Qual::Webhook.nome().contains("whsec_"));
    assert!(Qual::Chave.nome().contains("rk_"));
    assert_eq!(Qual::OS_DOIS, [Qual::Webhook, Qual::Chave]);
}

#[test]
fn o_aviso_quando_a_conta_e_o_ambiente_nao_combinam() {
    let teste = Some(ModoDaChave::Teste);
    let producao = Some(ModoDaChave::Producao);
    assert!(cofre::aviso_do_modo(teste, true)
        .unwrap()
        .contains("modo de teste"));
    assert!(cofre::aviso_do_modo(producao, false)
        .unwrap()
        .contains("pendencia"));
    assert!(cofre::aviso_do_modo(teste, false).is_none());
    assert!(cofre::aviso_do_modo(producao, true).is_none());
    assert!(cofre::aviso_do_modo(None, true).is_none());
    assert!(cofre::aviso_do_modo(None, false).is_none());
}

#[test]
fn o_valor_colado_com_espacos_nas_pontas_e_guardado_limpo() {
    let mem = CofreEmMemoria::novo();
    let c = config("11222333000181");
    cofre::guardar(&mem, &c, Qual::Chave, &s(&format!("  {CHAVE}\r\n"))).unwrap();
    assert_eq!(
        cofre::ler(&mem, &c, Qual::Chave).unwrap().unwrap().expor(),
        CHAVE
    );
}
