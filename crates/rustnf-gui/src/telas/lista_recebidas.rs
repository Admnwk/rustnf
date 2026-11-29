// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que as listas de notas RECEBIDAS (as NF-e e as NFS-e) desenham igual: o cabecalho das colunas, o "lendo a pasta", a linha
//! da ultima busca e da espera, o painel do detalhe (ao lado ou como pagina) e o aviso com botao. Cada lista decide as
//! colunas, os textos e o que cada clique faz; aqui so' a forma, para as duas nao divergirem.

use gpui_kit::component::button::Button;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _,
};

use super::notas::LARGURA_DO_DETALHE;
use super::pecas::{cor_da, faixa, Negrito as _};
use crate::modelo::certificado::Gravidade;

/// Uma coluna da lista: o titulo, a largura (`None`: ocupa o que sobra) e se o texto vai a direita.
pub(super) type Coluna = (&'static str, Option<f32>, bool);

/// O cabecalho das colunas da lista.
pub(super) fn cabecalho_de_colunas(id: &'static str, colunas: &[Coluna], cx: &App) -> AnyElement {
    let tema = cx.theme();
    let (borda, muted) = (tema.border, tema.muted_foreground);
    h_flex()
        .id(id)
        .w_full()
        .h(px(32.))
        .px_3()
        .gap_3()
        .items_center()
        .border_b_1()
        .border_color(borda)
        .children(colunas.iter().map(|(titulo, largura, direita)| {
            div()
                .when_some(*largura, |d, w| d.w(px(w)).flex_shrink_0())
                .when(largura.is_none(), |d| d.flex_1().min_w_0())
                .when(*direita, |d| d.text_right())
                .text_xs()
                .font_semibold()
                .text_color(muted)
                .child(titulo.to_uppercase())
        }))
        .into_any_element()
}

/// "Lendo a pasta de notas...", enquanto a lista carrega.
pub(super) fn lendo_a_pasta(id: &'static str, cx: &App) -> AnyElement {
    h_flex()
        .id(id)
        .p_8()
        .gap_2()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(Icon::new(IconName::LoaderCircle))
        .child("Lendo a pasta de notas...")
        .into_any_element()
}

/// A ultima busca e, se o Ambiente Nacional mandou esperar, ate quando.
pub(super) fn linha_da_fila(
    id_da_ultima: &'static str,
    id_da_espera: &'static str,
    ultima: String,
    espera: Option<String>,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    v_flex()
        .gap_0p5()
        .child(
            div()
                .id(id_da_ultima)
                .text_xs()
                .text_color(muted)
                .child(ultima),
        )
        .children(espera.map(|t| {
            div()
                .id(id_da_espera)
                .text_xs()
                .font_semibold()
                .text_color(cor_da(Gravidade::Aviso, cx))
                .child(t)
        }))
        .into_any_element()
}

/// O painel do detalhe: ao lado da lista (com a rolagem propria) ou, em janela estreita, como pagina com o botao `voltar`.
pub(super) fn painel_do_detalhe(
    id_da_rolagem: &'static str,
    ao_lado: bool,
    corpo: AnyElement,
    voltar: Button,
    cx: &App,
) -> AnyElement {
    let rolavel = div()
        .id(id_da_rolagem)
        .size_full()
        .overflow_y_scroll()
        .p_5()
        .child(corpo);
    if ao_lado {
        div()
            .w(px(LARGURA_DO_DETALHE))
            .flex_shrink_0()
            .h_full()
            .border_l_1()
            .border_color(cx.theme().border)
            .child(rolavel)
            .into_any_element()
    } else {
        v_flex()
            .size_full()
            .child(h_flex().px_6().pt_5().child(voltar))
            .child(div().flex_1().min_h_0().child(rolavel))
            .into_any_element()
    }
}

/// Um aviso em destaque com titulo, o que fazer e, se quiser, um botao (o aviso da numeracao).
pub(super) fn aviso_com_botao(
    id: &'static str,
    gravidade: Gravidade,
    titulo: &str,
    texto: &str,
    botao: Option<Button>,
    cx: &App,
) -> AnyElement {
    faixa(gravidade, "", cx)
        .id(id)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_semibold()
                                .child(titulo.to_string()),
                        )
                        .children(botao),
                )
                .child(div().child(texto.to_string())),
        )
        .into_any_element()
}

/// A ultima parte do rodape do detalhe: de onde vem o que se le.
pub(super) fn nota_de_rodape(texto: &'static str, cx: &App) -> AnyElement {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(texto)
        .into_any_element()
}
