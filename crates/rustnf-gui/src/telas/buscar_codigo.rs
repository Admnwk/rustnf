// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Buscar NCM" e "Buscar classificacao": um dialogo com a busca numa tabela oficial embutida (o [`Catalogo`]: a NCM
//! em `modelo::ncm_busca`, a `cClassTrib` da NF-e em `modelo::class_trib_busca`) e a lista com o codigo e o que ele e'.
//! A pessoa CLICA em um: a janela nunca escolhe sozinha, nem quando a busca devolve so' um. A Nova NF-e (cartao do
//! produto) e a tela Produtos usam o mesmo dialogo; o que fazem com o codigo mora nelas.

use std::cell::Cell;
use std::sync::Arc;

use chrono::NaiveDate;
use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, WindowExt as _,
};
use gpui_kit::{
    div, px, AnyElement, App, AppContext as _, Context, Entity, EventEmitter, Focusable as _,
    InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
};

use super::pecas::Negrito as _;
use crate::modelo::busca_codigo::ResultadoBusca;
use crate::modelo::class_trib_busca::{buscar_class_trib, DICA_NADA_CLASS_TRIB};
use crate::modelo::ncm_busca::{buscar_ncm, DICA_NADA_NCM};
use crate::servicos::TabelaNcm;

/// Em que tabela o dialogo busca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Catalogo {
    /// A NCM (8 digitos) do produto.
    Ncm,
    /// A classificacao do IBS/CBS (`cClassTrib`, 6 digitos) do produto da NF-e.
    ClassTrib,
}

impl Catalogo {
    /// O comeco dos ids do dialogo (os testes clicam por eles).
    fn prefixo(self) -> &'static str {
        match self {
            Self::Ncm => "buscar-ncm",
            Self::ClassTrib => "buscar-ctrib",
        }
    }

    fn titulo(self) -> &'static str {
        match self {
            Self::Ncm => "Buscar o NCM do produto",
            Self::ClassTrib => "Buscar a classificação do IBS/CBS",
        }
    }

    fn dica_do_campo(self) -> &'static str {
        match self {
            Self::Ncm => "O que é o produto (camiseta de algodão, cerveja) ou os primeiros dígitos",
            Self::ClassTrib => {
                "O caso (alimentação, medicamentos, exportação) ou os primeiros dígitos"
            }
        }
    }

    fn dica_do_nada(self) -> &'static str {
        match self {
            Self::Ncm => DICA_NADA_NCM,
            Self::ClassTrib => DICA_NADA_CLASS_TRIB,
        }
    }

    /// A frase em cima da busca: o que fazer e de onde vem a lista.
    fn explicacao(self) -> String {
        match self {
            Self::Ncm => {
                let tabela = rustnf::ncm::tabela();
                let quando = tabela.vigente_em().map_or_else(String::new, |d| {
                    format!(", vigente em {} ({})", d.format("%d/%m/%Y"), tabela.ato())
                });
                format!(
                    "Escreva o que é o produto ou os primeiros dígitos do código e clique no que combina. A lista vem \
                     da tabela oficial da NCM{quando}; na dúvida entre dois, pergunte ao seu contador."
                )
            }
            Self::ClassTrib => "Escreva o caso da venda ou os primeiros dígitos do código e clique no que combina. A \
                                lista vem da tabela oficial de classificação tributária do IBS e da CBS, só com as \
                                que valem na NF-e hoje. Sem caso especial, deixe vazio: 000001, tributação integral. \
                                Na dúvida entre duas, pergunte ao seu contador."
                .into(),
        }
    }

    fn buscar(self, termo: &str, data: NaiveDate) -> ResultadoBusca {
        match self {
            Self::Ncm => buscar_ncm(termo, data),
            Self::ClassTrib => buscar_class_trib(termo, data),
        }
    }
}

/// O que o dialogo diz a quem o abriu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EventoBusca {
    /// A pessoa clicou neste codigo (so' digitos).
    Escolheu(String),
}

/// O dialogo.
pub(super) struct BuscarCodigo {
    catalogo: Catalogo,
    busca: Entity<InputState>,
    /// O dia da vigencia (hoje, em Brasilia, de quem abriu).
    data: NaiveDate,
    resultado: ResultadoBusca,
    versao: u64,
    /// "Atualizar a tabela" (so' na NCM): quem atualiza e a pasta de notas onde a tabela baixada fica.
    atualizacao: Option<(Arc<dyn TabelaNcm>, String)>,
    /// A atualizacao esta em curso (o botao fica desligado).
    atualizando: bool,
    /// O que a ultima atualizacao disse.
    aviso_tabela: Option<String>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<EventoBusca> for BuscarCodigo {}

impl BuscarCodigo {
    pub(super) fn new(catalogo: Catalogo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let busca = cx.new(|cx| InputState::new(window, cx).placeholder(catalogo.dica_do_campo()));
        let sub = cx.subscribe_in(&busca, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.buscar(cx);
            }
        });
        Self {
            catalogo,
            busca,
            data: NaiveDate::default(),
            resultado: ResultadoBusca::default(),
            versao: 0,
            atualizacao: None,
            atualizando: false,
            aviso_tabela: None,
            _subs: vec![sub],
        }
    }

    /// Abre o dialogo ja buscando `termo` (a descricao do produto, se houver; vazio, so' a busca) com a tabela vigente
    /// em `data`.
    pub(super) fn abrir(
        &mut self,
        termo: &str,
        data: NaiveDate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.data = data;
        self.resultado = ResultadoBusca::default();
        if !self.atualizando {
            self.aviso_tabela = None;
        }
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
            let (corpo, catalogo) = (ent.read(cx).corpo(&ent, cx), ent.read(cx).catalogo);
            let (pode_atualizar, atualizando) = {
                let e = ent.read(cx);
                (e.atualizacao.is_some(), e.atualizando)
            };
            let e = ent.clone();
            let atualizar = pode_atualizar.then(|| {
                Button::new(SharedString::from(format!(
                    "{}-atualizar",
                    catalogo.prefixo()
                )))
                .label(if atualizando {
                    "Atualizando a tabela..."
                } else {
                    "Atualizar a tabela"
                })
                .icon(IconName::RefreshCw)
                .outline()
                .disabled(atualizando)
                .on_click(move |_, _, cx| e.update(cx, |e, cx| e.atualizar_tabela(cx)))
            });
            dialog
                .title(catalogo.titulo())
                .w(px(720.))
                .child(corpo)
                .footer(
                    DialogFooter::new().children(atualizar).child(
                        Button::new(SharedString::from(format!(
                            "{}-cancelar",
                            catalogo.prefixo()
                        )))
                        .label("Cancelar")
                        .outline()
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
                )
        });
    }

    /// Liga "Atualizar a tabela" (so' no catalogo da NCM): `ncm` baixa e grava na `pasta` de notas.
    pub(super) fn permitir_atualizar(&mut self, ncm: Arc<dyn TabelaNcm>, pasta: String) {
        if self.catalogo == Catalogo::Ncm {
            self.atualizacao = Some((ncm, pasta));
        }
    }

    /// "Atualizar a tabela": baixa do portal fora da tela; o dialogo diz o que houve e, com a tabela nova em uso,
    /// refaz a busca. So' no clique (vai a rede).
    fn atualizar_tabela(&mut self, cx: &mut Context<Self>) {
        let Some((ncm, pasta)) = self.atualizacao.clone().filter(|_| !self.atualizando) else {
            return;
        };
        self.atualizando = true;
        self.aviso_tabela = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = match crate::fora::rede(ncm.atualizar(pasta)) {
                // a tarefa que caiu e a falta do runtime da rede sao do programa, nao da internet
                Some(tarefa) => tarefa
                    .await
                    .unwrap_or(Err(rustnf_app::ncm::ErroAtualizacao::Interno)),
                None => Err(rustnf_app::ncm::ErroAtualizacao::Interno),
            };
            this.update(cx, |this, cx| {
                this.atualizando = false;
                this.aviso_tabela = Some(match &r {
                    Ok(a) => a.frase(),
                    Err(e) => e.frase(),
                });
                if matches!(r, Ok(rustnf_app::ncm::Atualizacao::Atualizada { .. })) {
                    this.buscar(cx);
                }
                cx.notify();
            })
            // CALADO-OK: a tela que abriu o dialogo fechou durante a atualizacao; a tabela nova ja' esta em uso e a
            // proxima busca a mostra
            .ok();
        })
        .detach();
    }

    /// Busca fora da tela (a 1a busca monta o indice da tabela), com o texto de agora; a resposta velha e' descartada.
    fn buscar(&mut self, cx: &mut Context<Self>) {
        self.versao += 1;
        let versao = self.versao;
        let termo = self.busca.read(cx).value().to_string();
        let (data, catalogo) = (self.data, self.catalogo);
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move { catalogo.buscar(&termo, data) })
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
            cx.emit(EventoBusca::Escolheu(codigo));
        }
    }

    /// O que o dialogo mostra: a explicacao, a busca, a lista e o rodape.
    fn corpo(&self, ent: &Entity<Self>, cx: &App) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let (borda, hover) = (cx.theme().border, cx.theme().accent);
        let prefixo = self.catalogo.prefixo();
        let mut coluna = v_flex()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(self.catalogo.explicacao()),
            )
            .children(self.aviso_tabela.clone().map(|a| {
                div()
                    .id(SharedString::from(format!("{prefixo}-aviso-tabela")))
                    .test_support()
                    .text_sm()
                    .child(a)
            }))
            .child(
                Input::new(&self.busca)
                    .id(SharedString::from(format!("{prefixo}-busca")))
                    .prefix(Icon::new(IconName::Search)),
            );
        if !self.resultado.opcoes.is_empty() {
            let mut lista = v_flex()
                .id(SharedString::from(format!("{prefixo}-lista")))
                .max_h(px(380.))
                .overflow_y_scroll()
                .rounded_md()
                .border_1()
                .border_color(borda);
            for (i, o) in self.resultado.opcoes.iter().enumerate() {
                let e = ent.clone();
                lista =
                    lista.child(
                        v_flex()
                            .id(SharedString::from(format!("{prefixo}-{i}")))
                            .test_support()
                            .px_3()
                            .py_2()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .on_click(move |_, window, cx| {
                                e.update(cx, |e, cx| e.escolheu(i, window, cx));
                            })
                            .child(div().text_sm().font_semibold().child(o.formatado.clone()))
                            .children((!o.descricao.is_empty()).then(|| {
                                div().text_xs().text_color(muted).child(o.descricao.clone())
                            })),
                    );
            }
            coluna = coluna.child(lista);
        }
        if let Some(r) = self.resultado.rodape(self.catalogo.dica_do_nada()) {
            coluna = coluna.child(
                div()
                    .id(SharedString::from(format!("{prefixo}-rodape")))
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

    /// O que a ultima atualizacao da tabela disse (os testes).
    #[cfg(test)]
    pub(super) fn aviso_tabela(&self) -> Option<String> {
        self.aviso_tabela.clone()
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
