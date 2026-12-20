// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Buscar NCM": um dialogo com a busca na tabela da NCM embutida (`modelo::ncm_busca`) e a lista com o codigo e a
//! arvore da descricao. A pessoa CLICA em um: a janela nunca escolhe sozinha, nem quando a busca devolve so' um. A Nova
//! NF-e (cartao do produto) e a tela Produtos usam o mesmo dialogo; o que fazem com o codigo mora nelas.

use std::cell::Cell;

use chrono::NaiveDate;
use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{v_flex, ActiveTheme as _, Icon, IconName, WindowExt as _};
use gpui_kit::{
    div, px, AnyElement, App, AppContext as _, Context, Entity, EventEmitter, Focusable as _,
    InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
};

use super::pecas::Negrito as _;
use crate::modelo::ncm_busca::{buscar_ncm, ResultadoNcm};

/// O que o dialogo diz a quem o abriu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EventoNcm {
    /// A pessoa clicou neste NCM (8 digitos).
    Escolheu(String),
}

/// O dialogo.
pub(super) struct BuscarNcm {
    busca: Entity<InputState>,
    /// O dia da vigencia (hoje, em Brasilia, de quem abriu).
    data: NaiveDate,
    resultado: ResultadoNcm,
    versao: u64,
    _subs: Vec<Subscription>,
}

impl EventEmitter<EventoNcm> for BuscarNcm {}

impl BuscarNcm {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let busca = cx.new(|cx| {
            InputState::new(window, cx).placeholder(
                "O que é o produto (camiseta de algodão, cerveja) ou os primeiros dígitos",
            )
        });
        let sub = cx.subscribe_in(&busca, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.buscar(cx);
            }
        });
        Self {
            busca,
            data: NaiveDate::default(),
            resultado: ResultadoNcm::default(),
            versao: 0,
            _subs: vec![sub],
        }
    }

    /// Abre o dialogo ja buscando `termo` (a descricao do produto, se houver) com a tabela vigente em `data`.
    pub(super) fn abrir(
        &mut self,
        termo: &str,
        data: NaiveDate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.data = data;
        self.resultado = ResultadoNcm::default();
        let termo = termo.trim().to_string();
        self.busca
            .update(cx, |e, cx| e.set_value(termo, window, cx));
        self.buscar(cx);
        let ent = cx.entity();
        let primeira = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if primeira.replace(false) {
                let busca = ent.read(cx).busca.clone();
                busca.focus_handle(cx).focus(window, cx);
            }
            let corpo = ent.read(cx).corpo(&ent, cx);
            dialog
                .title("Buscar o NCM do produto")
                .w(px(720.))
                .child(corpo)
                .footer(
                    DialogFooter::new().child(
                        Button::new("buscar-ncm-cancelar")
                            .label("Cancelar")
                            .outline()
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
                )
        });
    }

    /// Busca fora da tela (a 1a busca monta o indice da tabela), com o texto de agora; a resposta velha e' descartada.
    fn buscar(&mut self, cx: &mut Context<Self>) {
        self.versao += 1;
        let versao = self.versao;
        let termo = self.busca.read(cx).value().to_string();
        let data = self.data;
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move { buscar_ncm(&termo, data) })
                .await;
            this.update(cx, |this, cx| {
                if this.versao == versao {
                    this.resultado = r;
                    cx.notify();
                }
            })
            // CALADO-OK: a tela que abriu o dialogo fechou durante a busca; nao ha lista onde mostrar o resultado
            .ok();
        })
        .detach();
    }

    /// A pessoa clicou na linha `i`: avisa quem abriu e fecha.
    fn escolheu(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(o) = self.resultado.opcoes.get(i) {
            let codigo = o.codigo.clone();
            window.close_dialog(cx);
            cx.emit(EventoNcm::Escolheu(codigo));
        }
    }

    /// O que o dialogo mostra: a explicacao, a busca, a lista e o rodape.
    fn corpo(&self, ent: &Entity<Self>, cx: &App) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let (borda, hover) = (cx.theme().border, cx.theme().accent);
        let tabela = rustnf::ncm::tabela();
        let quando = tabela.vigente_em().map_or_else(String::new, |d| {
            format!(", vigente em {} ({})", d.format("%d/%m/%Y"), tabela.ato())
        });
        let mut coluna = v_flex()
            .gap_3()
            .child(div().text_sm().text_color(muted).child(format!(
                "Escreva o que é o produto ou os primeiros dígitos do código e clique no que combina. A lista vem da \
                 tabela oficial da NCM{quando}; na dúvida entre dois, pergunte ao seu contador."
            )))
            .child(
                Input::new(&self.busca)
                    .id("buscar-ncm-busca")
                    .prefix(Icon::new(IconName::Search)),
            );
        if !self.resultado.opcoes.is_empty() {
            let mut lista = v_flex()
                .id("buscar-ncm-lista")
                .max_h(px(380.))
                .overflow_y_scroll()
                .rounded_md()
                .border_1()
                .border_color(borda);
            for (i, o) in self.resultado.opcoes.iter().enumerate() {
                let e = ent.clone();
                lista = lista.child(
                    v_flex()
                        .id(SharedString::from(format!("buscar-ncm-{i}")))
                        .test_support()
                        .px_3()
                        .py_2()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .on_click(move |_, window, cx| {
                            e.update(cx, |e, cx| e.escolheu(i, window, cx));
                        })
                        .child(div().text_sm().font_semibold().child(o.formatado.clone()))
                        .child(div().text_xs().text_color(muted).child(o.descricao.clone())),
                );
            }
            coluna = coluna.child(lista);
        }
        if let Some(r) = self.resultado.rodape() {
            coluna = coluna.child(
                div()
                    .id("buscar-ncm-rodape")
                    .text_xs()
                    .text_color(muted)
                    .child(r),
            );
        }
        coluna.into_any_element()
    }

    /// O texto da busca (os testes).
    #[cfg(test)]
    pub(super) fn termo(&self, cx: &App) -> String {
        self.busca.read(cx).value().to_string()
    }

    /// Os codigos da lista (os testes).
    #[cfg(test)]
    pub(super) fn codigos(&self) -> Vec<String> {
        self.resultado
            .opcoes
            .iter()
            .map(|o| o.codigo.clone())
            .collect()
    }
}
