// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes do "Escolher cliente", "Escolher servico" e "Guardar como" na Nova nota e na Nova NF-e, com os cadastros que a
//! demonstracao semeia pela camada de aplicacao. Nenhum toca o cofre real, a pasta do usuario nem a rede.

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};

use super::cadastros::Edicao;
use super::testes_cadastros::{
    cenario, clicar, clicar_no_dialogo, clientes_do_disco, digitar, esperar_de_novo_sem_salvar,
    existe, servicos_do_disco, Cenario,
};
use super::testes_notas::esperar_ate;
use super::Tela;
use crate::modelo::cadastro_form::{CampoCliente, CampoServico};
use crate::modelo::nfe_fiscal::Contribuinte;

// ---------------------------------------------------------------- escolher na Nova nota

fn pronta_a_nova_nota(cx: &mut TestAppContext, c: &Cenario) {
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::NovaNota, cx)));
    cx.run_until_parked();
    let nova = c.nova.clone();
    esperar_ate(cx, "a Nova nota pronta", move |cx| {
        cx.update(|cx| nova.read(cx).pronta)
    });
}

/// Abre "Escolher cliente" na Nova nota e espera a lista do dialogo.
fn abrir_a_escolha(cx: &mut TestAppContext, c: &Cenario, botao: &'static str, quantos: usize) {
    clicar(cx, c, botao);
    let nova = c.nova.clone();
    esperar_ate(cx, "a lista do dialogo", move |cx| {
        cx.update(|cx| nova.read(cx).escolher.read(cx).apelidos().len() == quantos)
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn escolher_cliente_preenche_o_tomador_so_no_clique(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nota(cx, &c);
    abrir_a_escolha(cx, &c, "nota-escolher-cliente", 4);
    // a busca devolve um so': a janela NAO escolhe sozinha
    digitar(cx, &c, "escolher-cadastro-busca", "padaria");
    let nova = c.nova.clone();
    esperar_ate(cx, "a busca do dialogo", move |cx| {
        cx.update(|cx| nova.read(cx).escolher.read(cx).apelidos() == ["padaria"])
    });
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone()),
        ""
    );
    clicar(cx, &c, "escolher-cadastro-0");
    let d = cx.update(|cx| c.nova.read(cx).dados.clone());
    assert_eq!(d.tomador_nome, "Padaria Pao Quente LTDA");
    assert_eq!(d.tomador_documento, "11.222.333/0001-81");
    assert_eq!(d.end_cep, "01001-000");
    assert_eq!(d.end_municipio, "3550308");
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).origem_do_tomador.clone()),
        Some("Do cadastro: padaria".to_string())
    );
    // os campos continuam editaveis: o documento muda e a linha "do cadastro" some
    digitar(cx, &c, "nota-tomador-nome", "Outro nome");
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone()),
        "Outro nome"
    );
}

#[gpui_kit::test]
fn com_tomador_digitado_pergunta_antes_de_trocar(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nota(cx, &c);
    digitar(cx, &c, "nota-tomador-nome", "Digitado a mao");
    abrir_a_escolha(cx, &c, "nota-escolher-cliente", 4);
    clicar(cx, &c, "escolher-cadastro-3");
    // a pergunta esta na tela e o que foi digitado ainda esta la
    assert!(existe(cx, &c, "dialog"));
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone()),
        "Digitado a mao"
    );
    // "Manter o que digitei"
    clicar_no_dialogo(cx, &c, "cancel");
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone()),
        "Digitado a mao"
    );
    // de novo, e agora "Trocar"
    abrir_a_escolha(cx, &c, "nota-escolher-cliente", 4);
    clicar(cx, &c, "escolher-cadastro-3");
    clicar_no_dialogo(cx, &c, "ok");
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone()),
        "Padaria Pao Quente LTDA"
    );
}

#[gpui_kit::test]
fn cliente_do_exterior_nao_cabe_na_nova_nota_e_nada_muda(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nota(cx, &c);
    digitar(cx, &c, "nota-tomador-nome", "Digitado a mao");
    abrir_a_escolha(cx, &c, "nota-escolher-cliente", 4);
    clicar(cx, &c, "escolher-cadastro-0");
    let (nome, aviso) = cx.update(|cx| {
        let n = c.nova.read(cx);
        (n.dados.tomador_nome.clone(), n.aviso_do_tomador.clone())
    });
    assert_eq!(nome, "Digitado a mao");
    assert!(aviso.is_some_and(|a| a.contains("é do exterior")));
}

#[gpui_kit::test]
fn escolher_servico_preenche_e_o_valor_digitado_fica(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nota(cx, &c);
    digitar(cx, &c, "nota-valor-servico", "99,90");
    abrir_a_escolha(cx, &c, "nota-escolher-servico", 3);
    // "revisao" tem valor padrao de R$ 450,00: o valor digitado vence
    clicar(cx, &c, "escolher-cadastro-1");
    let d = cx.update(|cx| c.nova.read(cx).dados.clone());
    assert_eq!(d.descricao, "Revisão geral do equipamento");
    assert_eq!(d.ctribnac, "14.01.01");
    assert_eq!(d.valor_servico, "99,90");
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).origem_do_servico.clone()),
        Some("Do cadastro: revisao".to_string())
    );
    // com o valor vazio, o do cadastro entra
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("nota-valor-servico", cx);
        window.press("ctrl-a", cx);
        window.press("backspace", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.valor_servico.clone()),
        ""
    );
    abrir_a_escolha(cx, &c, "nota-escolher-servico", 3);
    clicar(cx, &c, "escolher-cadastro-1");
    // o servico ja era o mesmo: sem pergunta, o valor entra
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.valor_servico.clone()),
        "450,00"
    );
}

#[gpui_kit::test]
fn guardar_como_cliente_abre_o_formulario_preenchido_sem_gravar(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nota(cx, &c);
    assert!(
        cx.update_window(c.janela.into(), |_, window, cx| {
            window.render_frame(cx);
            window.find("nota-guardar-cliente").disabled()
        })
        .unwrap()
            == Some(true),
        "sem tomador, nada a guardar"
    );
    digitar(cx, &c, "nota-tomador-documento", "12345678909");
    digitar(cx, &c, "nota-tomador-nome", "Joao de Ensaio");
    clicar(cx, &c, "nota-guardar-cliente");
    assert_eq!(cx.update(|cx| c.raiz.read(cx).tela), Tela::Cadastros);
    let (edicao, doc, apelido) = cx.update(|cx| {
        let t = c.tela.read(cx);
        (
            t.edicao.clone(),
            t.texto_do_cliente(CampoCliente::Documento),
            t.texto_do_cliente(CampoCliente::Apelido),
        )
    });
    assert_eq!(edicao, Edicao::NovoCliente);
    assert_eq!(doc, "123.456.789-09");
    assert_eq!(apelido, "Joao de Ensaio");
    assert_eq!(
        clientes_do_disco(&c).len(),
        4,
        "nada e' gravado sem Guardar"
    );
    // so' o clique em Guardar grava
    clicar(cx, &c, "cliente-guardar");
    esperar_de_novo_sem_salvar(cx, &c);
    assert_eq!(clientes_do_disco(&c).len(), 5);
}

#[gpui_kit::test]
fn guardar_como_servico_leva_a_descricao_e_os_codigos(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nota(cx, &c);
    digitar(cx, &c, "nota-ctribnac", "140101");
    clicar(cx, &c, "nota-guardar-servico");
    assert_eq!(cx.update(|cx| c.raiz.read(cx).tela), Tela::Cadastros);
    let (edicao, ctribnac) = cx.update(|cx| {
        let t = c.tela.read(cx);
        (t.edicao.clone(), t.texto_do_servico(CampoServico::Ctribnac))
    });
    assert_eq!(edicao, Edicao::NovoServico);
    assert_eq!(ctribnac, "14.01.01");
    assert_eq!(servicos_do_disco(&c).len(), 3);
}

// ---------------------------------------------------------------- escolher na Nova NF-e

fn pronta_a_nova_nfe(cx: &mut TestAppContext, c: &Cenario) {
    cx.update(|cx| {
        c.raiz.update(cx, |r, cx| {
            r.ir_para(Tela::NovaNota, cx);
            r.escolher_notas(crate::modelo::nfe_lista::EscolhaDeNotas::Nfe, cx);
        })
    });
    cx.run_until_parked();
    let nova = c.nova_nfe.clone();
    esperar_ate(cx, "a Nova NF-e pronta", move |cx| {
        cx.update(|cx| nova.read(cx).pronta)
    });
}

#[gpui_kit::test]
fn escolher_cliente_na_nfe_preenche_pela_conversao_do_pedido(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nfe(cx, &c);
    clicar(cx, &c, "nfe-escolher-cliente");
    let nova = c.nova_nfe.clone();
    esperar_ate(cx, "a lista do dialogo", move |cx| {
        cx.update(|cx| nova.read(cx).escolher.read(cx).apelidos().len() == 4)
    });
    cx.run_until_parked();
    // o cliente do exterior e' recusado em palavras, sem preencher nada
    clicar(cx, &c, "escolher-cadastro-0");
    let (doc, aviso) = cx.update(|cx| {
        let n = c.nova_nfe.read(cx);
        (n.dados.documento.clone(), n.aviso_do_cliente.clone())
    });
    assert_eq!(doc, "");
    assert!(aviso.is_some_and(|a| a.contains("é do exterior") && a.contains("a Nova NF-e")));
    // o cliente com inscricao estadual vira a escolha de contribuinte da tela
    clicar(cx, &c, "nfe-escolher-cliente");
    let nova = c.nova_nfe.clone();
    esperar_ate(cx, "a lista do dialogo", move |cx| {
        cx.update(|cx| nova.read(cx).escolher.read(cx).apelidos().len() == 4)
    });
    cx.run_until_parked();
    clicar(cx, &c, "escolher-cadastro-2");
    let d = cx.update(|cx| c.nova_nfe.read(cx).dados.clone());
    assert_eq!(d.documento, "11222333000181");
    assert_eq!(d.nome, "Mercado Bom Preco LTDA");
    assert_eq!(d.ie, "111111111111");
    assert_eq!(d.contribuinte, Some(Contribuinte::ComIe));
    assert_eq!(d.cod_municipio, "3550308");
    assert_eq!(
        cx.update(|cx| c.nova_nfe.read(cx).origem_do_cliente.clone()),
        Some("Do cadastro: mercado".to_string())
    );
    // "Guardar como cliente" abre o formulario com o que esta na tela
    clicar(cx, &c, "nfe-guardar-cliente");
    assert_eq!(cx.update(|cx| c.raiz.read(cx).tela), Tela::Cadastros);
    assert_eq!(
        cx.update(|cx| c
            .tela
            .read(cx)
            .texto_do_cliente(CampoCliente::InscricaoEstadual)),
        "111111111111"
    );
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).form_cliente.indicador_ie),
        Some(1)
    );
}
