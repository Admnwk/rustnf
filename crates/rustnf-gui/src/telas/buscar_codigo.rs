// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Buscar NCM", "Buscar classificacao" e "Buscar municipio": um dialogo com a busca numa tabela oficial embutida (o [`Catalogo`]: a NCM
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
use crate::modelo::class_trib_busca::{
    buscar_class_trib, sugestoes_pelo_ncm, SugestaoDoNcm, DICA_NADA_CLASS_TRIB,
};
use crate::modelo::municipio_busca::{buscar_municipio, DICA_NADA_MUNICIPIO};
use crate::modelo::ncm_busca::{buscar_ncm, DICA_NADA_NCM};
use crate::servicos::TabelaNcm;

/// Em que tabela o dialogo busca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Catalogo {
    /// A NCM (8 digitos) do produto.
    Ncm,
    /// A classificacao do IBS/CBS (`cClassTrib`, 6 digitos) do produto da NF-e.
    ClassTrib,
    /// O codigo IBGE (7 digitos) do municipio, pelo nome.
    Municipio,
}

impl Catalogo {
    /// O comeco dos ids do dialogo (os testes clicam por eles).
    fn prefixo(self) -> &'static str {
        match self {
            Self::Ncm => "buscar-ncm",
            Self::ClassTrib => "buscar-ctrib",
            Self::Municipio => "buscar-municipio",
        }
    }

    fn titulo(self) -> &'static str {
        match self {
            Self::Ncm => "Buscar o NCM do produto",
            Self::ClassTrib => "Buscar a classificação do IBS/CBS",
            Self::Municipio => "Buscar o município",
        }
    }

    fn dica_do_campo(self) -> &'static str {
        match self {
            Self::Ncm => "O que é o produto (camiseta de algodão, cerveja) ou os primeiros dígitos",
            Self::ClassTrib => {
                "O caso (alimentação, medicamentos, exportação) ou os primeiros dígitos"
            }
            Self::Municipio => "O nome do município, com a UF se quiser (uberaba mg)",
        }
    }

    fn dica_do_nada(self) -> &'static str {
        match self {
            Self::Ncm => DICA_NADA_NCM,
            Self::ClassTrib => DICA_NADA_CLASS_TRIB,
            Self::Municipio => DICA_NADA_MUNICIPIO,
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
            Self::Municipio => {
                "Escreva o nome do município e clique nele: o código do IBGE vai para o campo.".into()
            }
        }
    }

    fn buscar(self, termo: &str, data: NaiveDate) -> ResultadoBusca {
        match self {
            Self::Ncm => buscar_ncm(termo, data),
            Self::ClassTrib => buscar_class_trib(termo, data),
            Self::Municipio => buscar_municipio(termo),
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
    /// So' na classificacao: o NCM do produto (8 digitos ou vazio) e o que a LC 214 diz dele.
    ncm_do_produto: String,
    sugestoes: Vec<SugestaoDoNcm>,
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
            ncm_do_produto: String::new(),
            sugestoes: Vec::new(),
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
        self.sugestoes = if self.catalogo == Catalogo::ClassTrib {
            sugestoes_pelo_ncm(&self.ncm_do_produto, data)
        } else {
            Vec::new()
        };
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

    /// So' na classificacao: o NCM do produto, para o dialogo mostrar o que a LC 214 diz dele (vale no proximo `abrir`).
    pub(super) fn sugerir_pelo_ncm(&mut self, ncm: &str) {
        self.ncm_do_produto = ncm.chars().filter(char::is_ascii_digit).collect();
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
            // a tela que abriu o dialogo fechou durante a atualizacao; a tabela nova ja' esta em uso
            // CALADO-OK: a proxima busca mostra a tabela nova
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

    /// A pessoa clicou na classificacao `j` da sugestao `k`: avisa quem abriu e fecha.
    fn escolheu_sugestao(
        &mut self,
        k: usize,
        j: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(o) = self.sugestoes.get(k).and_then(|s| s.opcoes.get(j)) {
            let codigo = o.codigo.clone();
            window.close_dialog(cx);
            cx.emit(EventoBusca::Escolheu(codigo));
        }
    }

    /// O que a LC 214 diz do NCM do produto (so' na classificacao com o NCM de 8 digitos): os itens da lei que o citam,
    /// cada um com o texto e as classificacoes clicaveis; ou que a lei nao o cita.
    fn pelo_ncm(&self, ent: &Entity<Self>, cx: &App) -> Option<AnyElement> {
        if self.catalogo != Catalogo::ClassTrib || self.ncm_do_produto.len() != 8 {
            return None;
        }
        let muted = cx.theme().muted_foreground;
        let (borda, hover) = (cx.theme().border, cx.theme().accent);
        let prefixo = self.catalogo.prefixo();
        let ncm = rustnf::ncm::formatar(&self.ncm_do_produto);
        if self.sugestoes.is_empty() {
            return Some(
                div()
                    .id(SharedString::from(format!("{prefixo}-sem-sugestao")))
                    .test_support()
                    .text_sm()
                    .child(format!(
                        "A LC 214 não cita o NCM {ncm} nos anexos de redução. Sem outro caso especial, deixe vazio: \
                         000001, tributação integral."
                    ))
                    .into_any_element(),
            );
        }
        let mut bloco = v_flex()
            .id(SharedString::from(format!("{prefixo}-sugestoes")))
            .test_support()
            .gap_2()
            .max_h(px(280.))
            .overflow_y_scroll()
            .child(div().text_sm().font_semibold().child(format!(
                "Pelo NCM {ncm}, a LC 214 cita o produto em (leia a condição e escolha):"
            )));
        for (k, s) in self.sugestoes.iter().enumerate() {
            let mut caixa = v_flex()
                .gap_1()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(borda)
                .child(div().text_sm().font_semibold().child(s.onde.clone()))
                .child(div().text_xs().text_color(muted).child(s.anexo.clone()))
                .child(div().text_sm().child(s.texto.clone()));
            if s.opcoes.is_empty() {
                caixa = caixa.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child("Nenhuma classificação deste anexo vale na NF-e hoje."),
                );
            }
            for (j, o) in s.opcoes.iter().enumerate() {
                let e = ent.clone();
                caixa = caixa.child(
                    div()
                        .id(SharedString::from(format!("{prefixo}-sugestao-{k}-{j}")))
                        .test_support()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(move |st| st.bg(hover))
                        .on_click(move |_, window, cx| {
                            e.update(cx, |e, cx| e.escolheu_sugestao(k, j, window, cx));
                        })
                        .text_sm()
                        .child(o.formatado.clone()),
                );
            }
            bloco = bloco.child(caixa);
        }
        Some(bloco.into_any_element())
    }

    /// O que o dialogo mostra: a explicacao, o que a LC 214 diz do NCM (na classificacao), a busca, a lista e o rodape.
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
            .children(self.pelo_ncm(ent, cx))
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

    /// Os codigos de cada sugestao pelo NCM (os testes).
    #[cfg(test)]
    pub(super) fn sugeridos(&self) -> Vec<(String, Vec<String>)> {
        self.sugestoes
            .iter()
            .map(|s| {
                (
                    s.onde.clone(),
                    s.opcoes.iter().map(|o| o.codigo.clone()).collect(),
                )
            })
            .collect()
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
