// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A Nova NF-e e os cadastros: "Escolher cliente" preenche o cliente pela mesma conversao do pedido por referencia
//! (`Cliente::para_dest(55)`, em `modelo::cadastro_escolha`), com pergunta antes de trocar o que a pessoa ja digitou; o
//! indicador da inscricao estadual do cadastro vira a escolha de contribuinte da tela. "Guardar como cliente" leva o que
//! esta na tela para o formulario dos cadastros, que nada grava sem Guardar.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    h_flex, v_flex, Disableable as _, IconName, Sizable as _, WindowExt as _,
};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};
use rustnf_app::cadastros::Cliente;

use super::{EventoNovaNfe, NovaNfe};
use crate::modelo::cadastro_escolha::{
    cliente_da_nfe, cliente_para_nfe, troca_o_cliente_digitado, CAMPOS_DO_CLIENTE_NFE,
};
use crate::modelo::certificado::Gravidade;
use crate::telas::escolher_cadastro::{linha_do_cadastro, Alvo, EventoEscolha, PedidoDeCadastro};
use crate::telas::pecas::faixa;

impl NovaNfe {
    /// Liga o dialogo de escolha a tela (chamar uma vez, ao criar a tela).
    pub(super) fn ligar_cadastro(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let escolher = self.escolher.clone();
        let s = cx.subscribe_in(
            &escolher,
            window,
            |this, _, evento: &EventoEscolha, window, cx| match evento {
                EventoEscolha::Cliente(c) => this.escolheu_cliente((**c).clone(), window, cx),
                EventoEscolha::Servico(_) => {}
                EventoEscolha::AbrirCadastros => {
                    cx.emit(EventoNovaNfe::Cadastro(PedidoDeCadastro::Abrir));
                }
            },
        );
        self.subs.push(s);
    }

    /// O que dizia "do cadastro" deixa de valer (modelo, rascunho, limpar, outro documento).
    pub(super) fn esquecer_o_cadastro(&mut self) {
        self.origem_do_cliente = None;
        self.aviso_do_cliente = None;
    }

    /// Abre o dialogo de escolha de cliente.
    pub(super) fn abrir_escolha_de_cliente(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        let config = self.config.clone();
        self.escolher
            .update(cx, |e, cx| e.abrir(Alvo::Cliente, &config, window, cx));
    }

    /// A pessoa clicou num cliente: se o cliente da tela tem algo digitado que mudaria, pergunta antes.
    fn escolheu_cliente(&mut self, c: Cliente, window: &mut Window, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        if troca_o_cliente_digitado(&c, &self.dados) {
            let nova = cx.entity();
            window.open_alert_dialog(cx, move |alerta, _, _| {
                let (nova, c) = (nova.clone(), c.clone());
                alerta
                    .title(format!(
                        "Trocar os dados do cliente pelos do cadastro {}?",
                        c.apelido
                    ))
                    .description("O que você preencheu do cliente e do endereço será substituído pelo que está no cadastro. Depois você ainda pode editar os campos.")
                    .confirm()
                    .ok_text("Trocar")
                    .cancel_text("Manter o que digitei")
                    .on_ok(move |_, window, cx| {
                        let c = c.clone();
                        nova.update(cx, |n, cx| n.aplicar_cliente(&c, window, cx));
                        true
                    })
            });
        } else {
            self.aplicar_cliente(&c, window, cx);
        }
    }

    /// Poe o cliente do cadastro na tela (a conversao e' a do pedido por referencia). Recusa em palavras, sem preencher pela
    /// metade.
    pub(super) fn aplicar_cliente(
        &mut self,
        c: &Cliente,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.travado() {
            return;
        }
        match cliente_para_nfe(c, &mut self.dados) {
            Ok(_) => {
                for campo in CAMPOS_DO_CLIENTE_NFE {
                    let texto = campo.texto(&self.dados);
                    self.por_no_campo(campo, &texto, window, cx);
                }
                self.cliente_buscado = None;
                self.cliente_preenchido = None;
                self.anotar_o_cliente();
                self.origem_do_cliente = Some(format!("Do cadastro: {}", c.apelido));
                self.aviso_do_cliente = None;
                self.mudou(cx);
            }
            Err(m) => {
                self.aviso_do_cliente = Some(m);
                cx.notify();
            }
        }
    }

    /// "Guardar como cliente": abre o formulario dos cadastros com o que esta na tela. Nada e' gravado.
    fn guardar_como_cliente(&mut self, cx: &mut Context<Self>) {
        let form = cliente_da_nfe(&self.dados);
        cx.emit(EventoNovaNfe::Cadastro(PedidoDeCadastro::GuardarCliente(
            Box::new(form),
        )));
    }

    /// Os botoes do cadastro no passo do cliente, a linha "Do cadastro: padaria" e o aviso da recusa.
    pub(super) fn barra_do_cliente(&self, cx: &mut Context<Self>) -> AnyElement {
        let travado = self.travado();
        let nada_a_guardar =
            self.dados.documento.trim().is_empty() && self.dados.nome.trim().is_empty();
        let mut c = v_flex().gap_1p5().child(
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(
                    Button::new("nfe-escolher-cliente")
                        .label("Escolher cliente")
                        .icon(IconName::User)
                        .outline()
                        .small()
                        .disabled(travado)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.abrir_escolha_de_cliente(window, cx);
                        })),
                )
                .child(
                    Button::new("nfe-guardar-cliente")
                        .label("Guardar como cliente")
                        .icon(IconName::Plus)
                        .ghost()
                        .small()
                        .disabled(travado || nada_a_guardar)
                        .on_click(cx.listener(|this, _, _, cx| this.guardar_como_cliente(cx))),
                ),
        );
        if let Some(t) = self.origem_do_cliente.clone() {
            c = c.child(linha_do_cadastro(t, "nfe-cliente-do-cadastro", cx));
        }
        if let Some(a) = self.aviso_do_cliente.clone() {
            c = c.child(faixa(Gravidade::Aviso, a, cx).id("nfe-aviso-do-cliente"));
        }
        c.into_any_element()
    }
}
