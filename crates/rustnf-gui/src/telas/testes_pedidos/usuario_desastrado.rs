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
