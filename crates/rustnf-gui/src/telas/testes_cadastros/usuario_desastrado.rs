// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que uma pessoa apressada faz com os cadastros: clica em outro com um aberto, e edita o que outro programa ja' mudou.

use super::*;

fn nome_na_tela(cx: &mut TestAppContext, c: &Cenario) -> String {
    cx.update(|cx| c.tela.read(cx).texto_do_cliente(CampoCliente::Nome))
}

/// Novo ou Editar com um cadastro aberto e mexido pergunta antes; sem mexer, troca direto.
#[gpui_kit::test]
fn abrir_outro_cadastro_pergunta_antes_de_largar_o_digitado(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    clicar(cx, &c, "cliente-editar-0");
    clicar(cx, &c, "cliente-editar-1");
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).edicao.clone()),
        Edicao::EditarCliente("maria".into()),
        "nada foi digitado: nao ha' o que perguntar"
    );
    digitar(cx, &c, "cliente-Nome", "MARIA DIGITADA");
    for id in ["cliente-editar-0", "cadastros-novo-cliente"] {
        clicar(cx, &c, id);
        assert_eq!(nome_na_tela(cx, &c), "MARIA DIGITADA", "{id}");
        clicar_no_dialogo(cx, &c, "cancel");
        assert_eq!(nome_na_tela(cx, &c), "MARIA DIGITADA", "{id}");
    }
    clicar(cx, &c, "cliente-editar-0");
    clicar_no_dialogo(cx, &c, "ok");
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).edicao.clone()),
        Edicao::EditarCliente("acme".into())
    );
    assert!(clientes_do_disco(&c)
        .iter()
        .all(|c| c.nome != "MARIA DIGITADA"));
}

/// O que o assistente gravou depois da leitura da tela nao e' desfeito pelo Guardar da tela.
#[gpui_kit::test]
fn o_cadastro_mudado_por_fora_nao_e_desfeito(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    let cadastros = Cadastros::abrir(c.config.notas.pasta.trim()).unwrap();
    let mut maria = clientes_do_disco(&c)
        .into_iter()
        .find(|c| c.apelido == "maria")
        .unwrap();
    maria.email = "novo@exemplo.com.br".into();
    (cadastros.clientes())
        .gravar(maria, rustnf_app::cadastros::Modo::Trocar)
        .unwrap();
    // a lista da tela ainda e' a de antes
    clicar(cx, &c, "cliente-editar-1");
    digitar(cx, &c, "cliente-Nome", "Maria da Tela");
    clicar(cx, &c, "cliente-guardar");
    esperar_de_novo_sem_salvar(cx, &c);
    let erro = cx
        .update(|cx| c.tela.read(cx).erro_geral.clone())
        .expect("a recusa e' dita");
    assert!(erro.contains("mudou"), "{erro}");
    let maria = clientes_do_disco(&c)
        .into_iter()
        .find(|c| c.apelido == "maria")
        .unwrap();
    assert_eq!(maria.email, "novo@exemplo.com.br");
    assert_ne!(maria.nome, "Maria da Tela");
}

/// Apagar um servico pergunta antes, e so' tira o servico daquela linha.
#[gpui_kit::test]
fn apagar_um_servico_pelo_botao_tira_so_ele(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    clicar(cx, &c, "cadastros-aba-1");
    let tela = c.tela.clone();
    esperar_ate(cx, "os servicos", move |cx| {
        cx.update(|cx| tela.read(cx).servicos_achados.len() == 3)
    });
    let sai = cx.update(|cx| c.tela.read(cx).servicos_achados[1].codigo.clone());
    clicar(cx, &c, "servico-apagar-1");
    clicar_no_dialogo(cx, &c, "cancel");
    assert_eq!(servicos_do_disco(&c).len(), 3);
    clicar(cx, &c, "servico-apagar-1");
    clicar_no_dialogo(cx, &c, "ok");
    let tela = c.tela.clone();
    esperar_ate(cx, "o servico apagado", move |cx| {
        cx.update(|cx| tela.read(cx).servicos_achados.len() == 2)
    });
    let ficaram = servicos_do_disco(&c);
    assert!(ficaram.len() == 2 && ficaram.iter().all(|s| s.codigo != sai));
}
