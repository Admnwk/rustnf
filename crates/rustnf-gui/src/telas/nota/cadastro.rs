// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A Nova nota e os cadastros: "Escolher cliente" e "Escolher servico" preenchem o tomador e o servico pela mesma conversao
//! do pedido por referencia (`modelo::cadastro_escolha`), com pergunta antes de trocar o que a pessoa ja digitou; "Guardar
//! como cliente" e "Guardar como servico" levam o que esta na nota para o formulario dos cadastros, que nada grava sem
//! Guardar. O pedido que sai da nota continua sendo o dos campos preenchidos, sem referencia ao cadastro: a nota nao muda
//! se o cadastro mudar depois.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    h_flex, v_flex, Disableable as _, IconName, Sizable as _, WindowExt as _,
};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};
use rustnf_app::cadastros::{Cliente, Servico};

use super::{EventoNota, NovaNota};
use crate::modelo::cadastro_escolha::{
    cliente_da_nota, cliente_para_nota, servico_da_nota, servico_para_nota,
    troca_o_servico_digitado, troca_o_tomador_digitado, CAMPOS_DO_SERVICO,
};
use crate::modelo::certificado::Gravidade;
use crate::modelo::nota::CampoNota;
use crate::telas::escolher_cadastro::{linha_do_cadastro, Alvo, EventoEscolha, PedidoDeCadastro};
use crate::telas::pecas::faixa;

impl NovaNota {
    /// Liga o dialogo de escolha a tela (chamar uma vez, ao criar a tela).
    pub(super) fn ligar_cadastro(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let escolher = self.escolher.clone();
        let s = cx.subscribe_in(
            &escolher,
            window,
            |this, _, evento: &EventoEscolha, window, cx| match evento {
                EventoEscolha::Cliente(c) => this.escolheu_cliente((**c).clone(), window, cx),
                EventoEscolha::Servico(s) => this.escolheu_servico((**s).clone(), window, cx),
                EventoEscolha::AbrirCadastros => {
                    cx.emit(EventoNota::Cadastro(PedidoDeCadastro::Abrir));
                }
            },
        );
        self.subs.push(s);
    }

    /// A nota voltou a ser outra (modelo, rascunho, limpar): o que dizia "do cadastro" deixa de valer.
    pub(super) fn esquecer_o_cadastro(&mut self) {
        self.origem_do_tomador = None;
        self.origem_do_servico = None;
        self.aviso_do_tomador = None;
        self.aviso_do_servico = None;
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

    /// Abre o dialogo de escolha de servico.
    pub(super) fn abrir_escolha_de_servico(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        let config = self.config.clone();
        self.escolher
            .update(cx, |e, cx| e.abrir(Alvo::Servico, &config, window, cx));
    }

    /// A pessoa clicou num cliente: se o tomador tem algo digitado que mudaria, pergunta antes.
    fn escolheu_cliente(&mut self, c: Cliente, window: &mut Window, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        if troca_o_tomador_digitado(&c, &self.dados) {
            self.pedir_troca_do_tomador(c, window, cx);
        } else {
            self.aplicar_cliente(&c, window, cx);
        }
    }

    /// A pessoa clicou num servico: se o servico tem algo digitado que mudaria, pergunta antes.
    fn escolheu_servico(&mut self, s: Servico, window: &mut Window, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        if troca_o_servico_digitado(&s, &self.dados, &self.ctx.emitente) {
            self.pedir_troca_do_servico(s, window, cx);
        } else {
            self.aplicar_servico(&s, window, cx);
        }
    }

    fn pedir_troca_do_tomador(&mut self, c: Cliente, window: &mut Window, cx: &mut Context<Self>) {
        let nova = cx.entity();
        window.open_alert_dialog(cx, move |alerta, _, _| {
            let (nova, c) = (nova.clone(), c.clone());
            alerta
                .title(format!(
                    "Trocar os dados do tomador pelos do cadastro {}?",
                    c.apelido
                ))
                .description("O que você preencheu do tomador e do endereço será substituído pelo que está no cadastro. Depois você ainda pode editar os campos.")
                .confirm()
                .ok_text("Trocar")
                .cancel_text("Manter o que digitei")
                .on_ok(move |_, window, cx| {
                    let c = c.clone();
                    nova.update(cx, |n, cx| n.aplicar_cliente(&c, window, cx));
                    true
                })
        });
    }

    fn pedir_troca_do_servico(&mut self, s: Servico, window: &mut Window, cx: &mut Context<Self>) {
        let nova = cx.entity();
        window.open_alert_dialog(cx, move |alerta, _, _| {
            let (nova, s) = (nova.clone(), s.clone());
            alerta
                .title(format!(
                    "Trocar os dados do serviço pelos do cadastro {}?",
                    s.codigo
                ))
                .description("A descrição e os códigos do serviço que você preencheu serão substituídos pelos do cadastro. O valor e a alíquota que você digitou ficam. Depois você ainda pode editar os campos.")
                .confirm()
                .ok_text("Trocar")
                .cancel_text("Manter o que digitei")
                .on_ok(move |_, window, cx| {
                    let s = s.clone();
                    nova.update(cx, |n, cx| n.aplicar_servico(&s, window, cx));
                    true
                })
        });
    }

    /// Poe o cliente do cadastro no tomador (a conversao e' a do pedido por referencia).
    pub(super) fn aplicar_cliente(
        &mut self,
        c: &Cliente,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.travado() {
            return;
        }
        match cliente_para_nota(c, &mut self.dados) {
            Ok(campos) => {
                for campo in campos {
                    let texto = self.dados.texto(campo);
                    self.por_no_campo(campo, &texto, window, cx);
                    self.marcas.remove(&campo);
                }
                self.tomador_preenchido = None;
                self.anotar_o_tomador();
                self.origem_do_tomador = Some(format!("Do cadastro: {}", c.apelido));
                self.aviso_do_tomador = None;
                self.mudou(cx);
            }
            Err(m) => {
                self.aviso_do_tomador = Some(m);
                cx.notify();
            }
        }
    }

    /// Poe o servico do cadastro nos campos do servico (a regra e' a do pedido por referencia).
    pub(super) fn aplicar_servico(
        &mut self,
        s: &Servico,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.travado() {
            return;
        }
        let feito = servico_para_nota(s, &mut self.dados, &self.ctx.emitente);
        for campo in CAMPOS_DO_SERVICO
            .into_iter()
            .chain([CampoNota::ValorServico, CampoNota::AliquotaIss])
        {
            let texto = self.dados.texto(campo);
            self.por_no_campo(campo, &texto, window, cx);
            self.marcas.remove(&campo);
        }
        self.busca.update(cx, |e, cx| e.set_value("", window, cx));
        self.resultados.clear();
        self.origem_do_servico = Some(format!("Do cadastro: {}", s.codigo));
        self.aviso_do_servico = (!feito.avisos.is_empty()).then(|| feito.avisos.join(" "));
        self.mudou(cx);
    }

    /// "Guardar como cliente": abre o formulario dos cadastros com o que esta no tomador. Nada e' gravado.
    fn guardar_como_cliente(&mut self, cx: &mut Context<Self>) {
        let form = cliente_da_nota(&self.dados);
        cx.emit(EventoNota::Cadastro(PedidoDeCadastro::GuardarCliente(
            Box::new(form),
        )));
    }

    /// "Guardar como servico": abre o formulario dos cadastros com o que esta no servico. Nada e' gravado.
    fn guardar_como_servico(&mut self, cx: &mut Context<Self>) {
        let form = servico_da_nota(&self.dados);
        cx.emit(EventoNota::Cadastro(PedidoDeCadastro::GuardarServico(
            Box::new(form),
        )));
    }

    /// Os botoes do cadastro no grupo do tomador, e a linha "Do cadastro: padaria".
    pub(super) fn barra_do_tomador(&self, cx: &mut Context<Self>) -> AnyElement {
        let travado = self.travado();
        let d = &self.dados;
        let nada_a_guardar = d.sem_tomador
            || (d.tomador_documento.trim().is_empty() && d.tomador_nome.trim().is_empty());
        let mut c = v_flex().gap_1p5().child(
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(
                    Button::new("nota-escolher-cliente")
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
                    Button::new("nota-guardar-cliente")
                        .label("Guardar como cliente")
                        .icon(IconName::Plus)
                        .ghost()
                        .small()
                        .disabled(travado || nada_a_guardar)
                        .on_click(cx.listener(|this, _, _, cx| this.guardar_como_cliente(cx))),
                ),
        );
        if let Some(t) = self.origem_do_tomador.clone().filter(|_| !d.sem_tomador) {
            c = c.child(linha_do_cadastro(t, "nota-tomador-do-cadastro", cx));
        }
        if let Some(a) = self.aviso_do_tomador.clone() {
            c = c.child(faixa(Gravidade::Aviso, a, cx).id("nota-aviso-do-cliente"));
        }
        c.into_any_element()
    }

    /// Os botoes do cadastro no grupo do servico, e a linha "Do cadastro: consulta".
    pub(super) fn barra_do_servico(&self, cx: &mut Context<Self>) -> AnyElement {
        let travado = self.travado();
        let d = &self.dados;
        let nada_a_guardar = d.descricao.trim().is_empty() && d.ctribnac.trim().is_empty();
        let mut c = v_flex().gap_1p5().child(
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(
                    Button::new("nota-escolher-servico")
                        .label("Escolher serviço")
                        .icon(IconName::BookOpen)
                        .outline()
                        .small()
                        .disabled(travado)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.abrir_escolha_de_servico(window, cx);
                        })),
                )
                .child(
                    Button::new("nota-guardar-servico")
                        .label("Guardar como serviço")
                        .icon(IconName::Plus)
                        .ghost()
                        .small()
                        .disabled(travado || nada_a_guardar)
                        .on_click(cx.listener(|this, _, _, cx| this.guardar_como_servico(cx))),
                ),
        );
        if let Some(t) = self.origem_do_servico.clone() {
            c = c.child(linha_do_cadastro(t, "nota-servico-do-cadastro", cx));
        }
        if let Some(a) = self.aviso_do_servico.clone() {
            c = c.child(faixa(Gravidade::Aviso, a, cx).id("nota-aviso-do-servico"));
        }
        c.into_any_element()
    }
}
