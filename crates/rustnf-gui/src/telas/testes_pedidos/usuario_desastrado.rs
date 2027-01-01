// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que uma pessoa apressada faz de verdade: troca a empresa com a tela aberta, clica em outra coisa no meio, corrige o
//! documento. Cada teste afirma o certo, e falhava antes do conserto.

use super::*;

#[gpui_kit::test]
fn a_senha_confirma_o_pedido_que_a_pessoa_confirmou(cx: &mut TestAppContext) {
    let c = normal(cx);
    c.servicos.apagar_senha(&c.config).unwrap();
    abrir(cx, &c, &c.ids.nfse_restrita);
    clicar(cx, &c, "pedido-confirmar");
    // confirma A e, com o certificado abrindo, clica em B na lista
    let tela = c.tela.clone();
    let b = c.ids.cancelamento.clone();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("pedido-confirmar-ok", cx);
        let i = {
            let t = tela.read(cx);
            (0..t.lista.quantas())
                .find(|i| t.lista.linha(*i).is_some_and(|l| l.id == b))
                .unwrap()
        };
        tela.update(cx, |t, cx| t.abrir(i, window, cx));
    })
    .unwrap();
    esperar_ate(cx, "o pedido da senha", |cx| {
        cx.run_until_parked();
        existe(cx, &c, "senha-da-emissao")
    });
    digitar(cx, &c, "senha-da-emissao", SENHA);
    clicar(cx, &c, "usar-senha");
    esperar_ate(cx, "o pedido A confirmado", |cx| {
        cx.run_until_parked();
        estado_do_pedido(&c, &c.ids.nfse_restrita) == Estado::Confirmado
    });
    assert_eq!(
        estado_do_pedido(&c, &c.ids.cancelamento),
        Estado::Aguardando,
        "o pedido B (cancelar nota) foi executado sem confirmacao"
    );
}

/// Um pedido estragado escondia todos os outros, e a tela nao dava saida.
#[gpui_kit::test]
fn um_pedido_estragado_sai_do_caminho_e_os_outros_voltam(cx: &mut TestAppContext) {
    let c = normal(cx);
    mostrar(cx, &c);
    let pasta = std::path::Path::new(c.config.notas.pasta.trim()).join("aguardando");
    let id = c.ids.cancelamento.clone();
    let arquivo = std::fs::read_dir(&pasta)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.file_name().unwrap().to_string_lossy().contains(&id))
        .unwrap();
    std::fs::write(&arquivo, b"{estragado").unwrap();
    cx.update(|cx| {
        c.tela.update(cx, |t, cx| {
            t.carga = Carga::Nova;
            t.recarregar(cx);
        });
    });
    let tela = c.tela.clone();
    esperar_ate(cx, "o aviso do pedido estragado", move |cx| {
        cx.update(|cx| matches!(tela.read(cx).carga, Carga::Falha(_)))
    });
    clicar(cx, &c, "pedidos-tirar-estragados");
    esperar_a_lista(cx, &c, 6);
}

/// Trocaram de empresa com a senha do certificado pedida: o pedido conferido sai pela empresa dele, e a troca vale depois.
#[gpui_kit::test]
fn a_troca_de_empresa_espera_a_confirmacao_do_pedido(cx: &mut TestAppContext) {
    let c = normal(cx);
    c.servicos.apagar_senha(&c.config).unwrap();
    abrir(cx, &c, &c.ids.nfse_restrita);
    clicar(cx, &c, "pedido-confirmar");
    clicar(cx, &c, "pedido-confirmar-ok");
    esperar_ate(cx, "o pedido da senha", |cx| {
        cx.run_until_parked();
        existe(cx, &c, "senha-da-emissao")
    });
    let mut b = c.config.clone();
    b.emitente.cnpj = "11222333000262".into();
    b.notas.pasta = (c._pasta.caminho().join("empresa-b"))
        .to_string_lossy()
        .into_owned();
    cx.update(|cx| {
        c.tela.update(cx, |t, cx| {
            t.definir_config(b.clone(), true, cx);
            assert!(t.config_que_espera.is_some());
        });
    });
    digitar(cx, &c, "senha-da-emissao", SENHA);
    clicar(cx, &c, "usar-senha");
    let tela = c.tela.clone();
    esperar_ate(cx, "a troca depois da confirmacao", move |cx| {
        cx.run_until_parked();
        cx.update(|cx| tela.read(cx).config_que_espera.is_none())
    });
    assert_eq!(
        estado_do_pedido(&c, &c.ids.nfse_restrita),
        Estado::Confirmado
    );
    assert!(existe(cx, &c, "pedidos-aviso"));
    let aviso = cx.update(|cx| c.tela.read(cx).aviso.clone()).unwrap().1;
    assert!(aviso.starts_with("Pedido da empresa de antes"), "{aviso}");
}

/// Com outro pedido a caminho da Sefin, "Confirmar mesmo assim" fica desligado: o clique nao faria nada.
#[gpui_kit::test]
fn com_outro_pedido_no_ar_o_acima_do_limite_fica_desligado(cx: &mut TestAppContext) {
    use crate::telas::pedidos::Etapa;
    let c = normal(cx);
    abrir(cx, &c, &c.ids.acima_do_limite);
    let tela = c.tela.clone();
    esperar_ate(cx, "o limite do pedido", move |cx| {
        cx.update(|cx| tela.read(cx).limite_do_pedido.is_some())
    });
    let no_ar = |sim: bool, cx: &mut TestAppContext| {
        cx.update(|cx| {
            c.tela.update(cx, |t, cx| {
                t.fase = if sim {
                    Fase::Trabalhando {
                        id: c.ids.nfse_restrita.clone(),
                        etapa: Etapa::Enviando,
                    }
                } else {
                    Fase::Parada
                };
                cx.notify();
            })
        });
    };
    let desligado = |cx: &mut TestAppContext| {
        cx.update_window(c.janela.into(), |_, window, cx| {
            window.render_frame(cx);
            window.find("pedido-acima-do-limite").disabled()
        })
        .unwrap()
    };
    no_ar(true, cx);
    assert_eq!(desligado(cx), Some(true));
    clicar(cx, &c, "pedido-acima-do-limite");
    assert!(!existe(cx, &c, "pedido-acima-ok"));
    no_ar(false, cx);
    assert_ne!(desligado(cx), Some(true));
    clicar(cx, &c, "pedido-acima-do-limite");
    assert!(existe(cx, &c, "pedido-acima-ok"));
}
