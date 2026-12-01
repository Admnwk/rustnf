// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Escolher cliente" e "Escolher servico": um dialogo com a busca do cadastro (a mesma `listar(busca)` da aplicacao) e a
//! lista com apelido, nome e documento MASCARADO. A pessoa CLICA em um: a janela nunca escolhe sozinha, nem quando a busca
//! devolve so' um. O que a Nova nota e a Nova NF-e fazem com a escolha mora nelas; aqui so' se escolhe.

use std::cell::Cell;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName, WindowExt as _};
use gpui_kit::{
    div, px, AnyElement, App, AppContext as _, Context, Entity, EventEmitter, Focusable as _,
    InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window,
};
use rustnf_app::cadastros::{Cliente, Servico};
use rustnf_app::config::Config;

use super::pecas::{faixa, Negrito as _};
use crate::modelo::cadastro_linhas::{linha_do_cliente, linha_do_servico};
use crate::modelo::certificado::Gravidade;
use crate::servicos::Servicos;

/// O que o dialogo escolhe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Alvo {
    /// Um cliente.
    Cliente,
    /// Um servico.
    Servico,
}

/// O que o dialogo diz a quem o abriu.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum EventoEscolha {
    /// A pessoa clicou neste cliente.
    Cliente(Box<Cliente>),
    /// A pessoa clicou neste servico.
    Servico(Box<Servico>),
    /// A lista esta vazia e a pessoa quer ir cadastrar.
    AbrirCadastros,
}

/// O que a nota (NFS-e ou NF-e) pede a janela em nome dos cadastros.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum PedidoDeCadastro {
    /// Abrir a tela dos cadastros.
    Abrir,
    /// "Guardar como cliente": o formulario do cliente novo, ja preenchido.
    GuardarCliente(Box<crate::modelo::cadastro_form::FormCliente>),
    /// "Guardar como servico".
    GuardarServico(Box<crate::modelo::cadastro_form::FormServico>),
}

/// O dialogo de escolha.
pub(super) struct EscolherCadastro {
    servicos: Arc<Servicos>,
    config: Config,
    alvo: Alvo,
    busca: Entity<InputState>,
    clientes: Vec<Cliente>,
    servicos_da_lista: Vec<Servico>,
    /// Quantos cadastros o tipo tem, sem busca.
    total: usize,
    leitura: Result<(), String>,
    lendo: bool,
    versao: u64,
    _subs: Vec<Subscription>,
}

impl EventEmitter<EventoEscolha> for EscolherCadastro {}

impl EscolherCadastro {
    pub(super) fn new(
        servicos: Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let busca = cx.new(|cx| InputState::new(window, cx).placeholder("Buscar"));
        let sub = cx.subscribe_in(&busca, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.ler(cx);
            }
        });
        Self {
            servicos,
            config: Config::default(),
            alvo: Alvo::Cliente,
            busca,
            clientes: Vec::new(),
            servicos_da_lista: Vec::new(),
            total: 0,
            leitura: Ok(()),
            lendo: true,
            versao: 0,
            _subs: vec![sub],
        }
    }

    /// Abre o dialogo para escolher um `alvo`, com a configuracao que vale. A lista e' lida da pasta neste instante.
    pub(super) fn abrir(
        &mut self,
        alvo: Alvo,
        config: &Config,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.alvo = alvo;
        self.config = config.clone();
        self.clientes.clear();
        self.servicos_da_lista.clear();
        self.total = 0;
        self.leitura = Ok(());
        self.lendo = true;
        let dica = match alvo {
            Alvo::Cliente => "Buscar por apelido, nome, documento ou e-mail",
            Alvo::Servico => "Buscar por código, descrição ou código de tributação",
        };
        self.busca.update(cx, |e, cx| {
            e.set_value("", window, cx);
            e.set_placeholder(dica, window, cx);
        });
        self.ler(cx);
        let ent = cx.entity();
        let primeira = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if primeira.replace(false) {
                let busca = ent.read(cx).busca.clone();
                busca.focus_handle(cx).focus(window, cx);
            }
            let c = ent.read(cx);
            let titulo = match c.alvo {
                Alvo::Cliente => "Escolher um cliente",
                Alvo::Servico => "Escolher um serviço",
            };
            let corpo = c.corpo(&ent, cx);
            dialog.title(titulo).w(px(620.)).child(corpo).footer(
                DialogFooter::new().child(
                    Button::new("escolher-cadastro-cancelar")
                        .label("Cancelar")
                        .outline()
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                ),
            )
        });
    }

    /// Le o cadastro (fora da tela), com a busca de agora. A busca e' a da aplicacao: a janela nao filtra de novo.
    fn ler(&mut self, cx: &mut Context<Self>) {
        self.versao += 1;
        let versao = self.versao;
        let termo = self.busca.read(cx).value().to_string();
        let alvo = self.alvo;
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    match alvo {
                        Alvo::Cliente => {
                            let total = servicos.listar_cadastro::<Cliente>(&config, "")?.len();
                            let lista = servicos.listar_cadastro::<Cliente>(&config, &termo)?;
                            Ok::<_, crate::servicos::ErroDoCadastro>((total, lista, Vec::new()))
                        }
                        Alvo::Servico => {
                            let total = servicos.listar_cadastro::<Servico>(&config, "")?.len();
                            let lista = servicos.listar_cadastro::<Servico>(&config, &termo)?;
                            Ok((total, Vec::new(), lista))
                        }
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                if this.versao != versao {
                    return;
                }
                this.lendo = false;
                match r {
                    Ok((total, c, s)) => {
                        this.total = total;
                        this.clientes = c;
                        this.servicos_da_lista = s;
                        this.leitura = Ok(());
                    }
                    Err(e) => this.leitura = Err(e.texto()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A pessoa clicou na linha `i`: avisa quem abriu e fecha.
    fn escolheu(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let evento = match self.alvo {
            Alvo::Cliente => self
                .clientes
                .get(i)
                .map(|c| EventoEscolha::Cliente(Box::new(c.clone()))),
            Alvo::Servico => self
                .servicos_da_lista
                .get(i)
                .map(|s| EventoEscolha::Servico(Box::new(s.clone()))),
        };
        if let Some(e) = evento {
            window.close_dialog(cx);
            cx.emit(e);
        }
    }

    /// Vai cadastrar: fecha e avisa.
    fn ir_cadastrar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        cx.emit(EventoEscolha::AbrirCadastros);
    }

    /// O que o dialogo mostra: a busca e a lista, ou o que falta.
    fn corpo(&self, ent: &Entity<Self>, cx: &App) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let (borda, hover) = (cx.theme().border, cx.theme().accent);
        let mut coluna = v_flex().gap_3().child(
            Input::new(&self.busca)
                .id("escolher-cadastro-busca")
                .prefix(Icon::new(IconName::Search)),
        );
        if let Err(t) = &self.leitura {
            return coluna
                .child(faixa(Gravidade::Erro, t.clone(), cx).id("escolher-cadastro-falha"))
                .into_any_element();
        }
        if self.lendo {
            return coluna
                .child(
                    div()
                        .id("escolher-cadastro-lendo")
                        .text_sm()
                        .text_color(muted)
                        .child("Lendo o cadastro..."),
                )
                .into_any_element();
        }
        if self.total == 0 {
            let (o_que, id) = match self.alvo {
                Alvo::Cliente => ("cliente", "escolher-cadastro-vazio-cliente"),
                Alvo::Servico => ("serviço", "escolher-cadastro-vazio-servico"),
            };
            let ir = ent.clone();
            return coluna
                .child(
                    v_flex()
                        .id(id)
                        .gap_2()
                        .items_start()
                        .child(div().text_sm().child(format!(
                            "Você ainda não guardou nenhum {o_que}. Guarde um em Clientes e serviços e ele aparece aqui."
                        )))
                        .child(
                            Button::new("escolher-cadastro-cadastrar")
                                .label("Abrir Clientes e serviços")
                                .primary()
                                .on_click(move |_, window, cx| {
                                    ir.update(cx, |e, cx| e.ir_cadastrar(window, cx));
                                }),
                        ),
                )
                .into_any_element();
        }
        let n = match self.alvo {
            Alvo::Cliente => self.clientes.len(),
            Alvo::Servico => self.servicos_da_lista.len(),
        };
        if n == 0 {
            return coluna
                .child(
                    div()
                        .id("escolher-cadastro-sem-resultado")
                        .text_sm()
                        .text_color(muted)
                        .child("Nada combina com a busca."),
                )
                .into_any_element();
        }
        let mut lista = v_flex()
            .id("escolher-cadastro-lista")
            .max_h(px(340.))
            .overflow_y_scroll()
            .rounded_md()
            .border_1()
            .border_color(borda);
        for i in 0..n.min(100) {
            let e = ent.clone();
            let linha = h_flex()
                .id(SharedString::from(format!("escolher-cadastro-{i}")))
                .gap_3()
                .items_center()
                .px_3()
                .py_2()
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_click(move |_, window, cx| {
                    e.update(cx, |e, cx| e.escolheu(i, window, cx));
                });
            lista = lista.child(match self.alvo {
                Alvo::Cliente => {
                    let l = linha_do_cliente(&self.clientes[i]);
                    linha.child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_baseline()
                                    .child(div().text_sm().font_semibold().child(l.apelido))
                                    .child(div().text_sm().text_color(muted).child(l.nome)),
                            )
                            .child(div().text_xs().text_color(muted).child(l.documento)),
                    )
                }
                Alvo::Servico => {
                    let l = linha_do_servico(&self.servicos_da_lista[i]);
                    let detalhe = [l.ctribnac, l.valor]
                        .into_iter()
                        .filter(|t| !t.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    linha.child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().font_semibold().child(l.codigo))
                            .child(div().text_sm().text_color(muted).child(l.descricao))
                            .child(div().text_xs().text_color(muted).child(detalhe)),
                    )
                }
            });
        }
        coluna = coluna.child(lista);
        if n > 100 {
            coluna = coluna.child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("Mostrando os 100 primeiros. Refine a busca para ver os outros."),
            );
        }
        coluna.into_any_element()
    }

    /// O que o dialogo mostra na lista (os testes).
    #[cfg(test)]
    pub(super) fn apelidos(&self) -> Vec<String> {
        match self.alvo {
            Alvo::Cliente => self.clientes.iter().map(|c| c.apelido.clone()).collect(),
            Alvo::Servico => self
                .servicos_da_lista
                .iter()
                .map(|s| s.codigo.clone())
                .collect(),
        }
    }

    /// Clica na linha `i` (os testes).
    #[cfg(test)]
    pub(super) fn clicar(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.escolheu(i, window, cx);
    }
}

/// A linha discreta "do cadastro: padaria", embaixo do grupo que foi preenchido pelo cadastro.
pub(super) fn linha_do_cadastro(texto: String, id: &'static str, cx: &App) -> AnyElement {
    div()
        .id(id)
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(texto)
        .into_any_element()
}
