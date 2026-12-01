// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A lista dos pedidos: a barra (busca, contagem, atualizar, limpar), o cabecalho das colunas e cada linha.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
    WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, rgb, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _,
};

use super::TelaPedidos;
use crate::modelo::agente_pedidos::SituacaoDoPedido;
use crate::modelo::ambiente::Ambiente;
use crate::servicos::DIAS_DOS_DECIDIDOS;
use crate::telas::lista_recebidas::cabecalho_de_colunas;
use crate::telas::notas::ALTURA_DA_LINHA;
use crate::telas::pecas::{cor_da, selo_de, Negrito as _};

/// A coluna do instante do pedido e da validade.
const LARGURA_DO_QUANDO: f32 = 104.0;
/// A coluna do valor.
const LARGURA_DO_VALOR: f32 = 104.0;
/// A coluna de quem pediu.
const LARGURA_DE_QUEM: f32 = 172.0;
/// A coluna do selo da situacao: cabe "Em andamento" com folga.
const LARGURA_DO_SELO: f32 = 108.0;

pub(super) fn cabecalho_da_lista(cx: &gpui_kit::App) -> AnyElement {
    cabecalho_de_colunas(
        "pedidos-cabecalho-da-lista",
        &[
            ("Pedido em", Some(LARGURA_DO_QUANDO), false),
            ("O que e para quem", None, false),
            ("Valor", Some(LARGURA_DO_VALOR), true),
            ("Quem pediu", Some(LARGURA_DE_QUEM), false),
            ("Situação", Some(LARGURA_DO_SELO), true),
        ],
        cx,
    )
}

/// Uma linha da lista (a `i`-esima entre as que aparecem).
pub(super) fn linha(t: &TelaPedidos, i: usize, cx: &mut Context<TelaPedidos>) -> AnyElement {
    let Some(l) = t.lista.linha(i).cloned() else {
        return div().into_any_element();
    };
    let tema = cx.theme();
    let (borda, muted, selecionada, hover) = (
        tema.border,
        tema.muted_foreground,
        tema.accent,
        tema.accent.opacity(0.5),
    );
    let escolhida = t.escolhido.as_deref() == Some(l.id.as_str());
    let em_foco = t.em_foco == Some(i);
    let situacao = selo_de(l.situacao.rotulo(), cor_da(l.situacao.gravidade(), cx));
    let producao = l.producao;
    let cores = Ambiente::Producao.cores();
    let para_quem = if l.documento.is_empty() || l.documento == "***" {
        l.cliente.clone()
    } else {
        format!("{} · {}", l.cliente, l.documento)
    };
    // `div()` do kit (e nao `h_flex()`): so' ele deixa a linha ser achada pelos testes da janela
    div()
        .flex()
        .flex_row()
        .items_center()
        .id(SharedString::from(format!("pedido-linha-{i}")))
        .h(px(ALTURA_DA_LINHA))
        .w_full()
        .px_3()
        .gap_3()
        .border_b_1()
        .border_color(borda)
        .cursor_pointer()
        .when(escolhida || em_foco, |d| d.bg(selecionada))
        .when(!(escolhida || em_foco), |d| d.hover(move |s| s.bg(hover)))
        .child(
            v_flex()
                .w(px(LARGURA_DO_QUANDO))
                .flex_shrink_0()
                .child(
                    div()
                        .text_sm()
                        .whitespace_nowrap()
                        .child(l.pedido_em.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .whitespace_nowrap()
                        .text_color(muted)
                        .child(format!("vence {}", l.vence)),
                ),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().text_sm().truncate().child(l.o_que))
                        .when(producao, |d| {
                            d.child(
                                div()
                                    .flex_shrink_0()
                                    .px_1p5()
                                    .rounded_full()
                                    .text_xs()
                                    .font_semibold()
                                    .bg(rgb(cores.fundo))
                                    .text_color(rgb(cores.texto))
                                    .child("Produção"),
                            )
                        }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .truncate()
                        .child(para_quem),
                ),
        )
        .child(
            div()
                .w(px(LARGURA_DO_VALOR))
                .flex_shrink_0()
                .text_sm()
                .text_right()
                .child(l.valor.clone()),
        )
        .child(
            v_flex()
                .w(px(LARGURA_DE_QUEM))
                .flex_shrink_0()
                .child(div().text_sm().truncate().child(l.nome.clone()))
                .child(div().text_xs().text_color(muted).truncate().child(l.via)),
        )
        .child(
            h_flex()
                .w(px(LARGURA_DO_SELO))
                .flex_shrink_0()
                .justify_end()
                .child(situacao),
        )
        .on_click(cx.listener(move |this, _, window, cx| this.abrir(i, window, cx)))
        .into_any_element()
}

/// A barra: busca, contagem, atualizar e limpar os decididos antigos.
pub(super) fn barra(t: &mut TelaPedidos, cx: &mut Context<TelaPedidos>) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let contagem = if t.lista.vazia() {
        String::new()
    } else {
        t.lista.contagem()
    };
    let atualizando = t.atualizando;
    let limpando = t.limpando;
    let ha_decididos = t.pedidos.iter().any(|a| {
        SituacaoDoPedido::de(a.estado) != SituacaoDoPedido::Aguardando
            && SituacaoDoPedido::de(a.estado) != SituacaoDoPedido::EmAndamento
    });
    h_flex()
        .gap_3()
        .items_center()
        .flex_wrap()
        .child(
            div().flex_1().min_w(px(200.)).max_w(px(380.)).child(
                Input::new(&t.busca)
                    .id("pedidos-busca")
                    .prefix(Icon::new(IconName::Search).small()),
            ),
        )
        .child(
            div()
                .id("pedidos-contagem")
                .text_sm()
                .text_color(muted)
                .child(contagem),
        )
        .child(div().flex_1())
        .child(
            Button::new("pedidos-limpar-antigos")
                .label("Limpar decididos antigos")
                .icon(IconName::Delete)
                .outline()
                .small()
                .loading(limpando)
                .disabled(limpando || !ha_decididos)
                .on_click(cx.listener(|this, _, window, cx| pedir_para_limpar(this, window, cx))),
        )
        .child(
            Button::new("pedidos-atualizar")
                .label("Atualizar")
                .icon(IconName::RefreshCw)
                .outline()
                .small()
                .loading(atualizando)
                .disabled(atualizando)
                .on_click(cx.listener(|this, _, _, cx| this.recarregar(cx))),
        )
        .into_any_element()
}

/// Pergunta antes de apagar os pedidos ja decididos e antigos.
fn pedir_para_limpar(
    _: &mut TelaPedidos,
    window: &mut gpui_kit::Window,
    cx: &mut Context<TelaPedidos>,
) {
    let tela = cx.entity();
    window.open_alert_dialog(cx, move |alerta, _, _| {
        let tela = tela.clone();
        alerta
            .title("Apagar os pedidos antigos?")
            .description(format!(
                "Apaga os pedidos já decididos (confirmados, recusados, expirados ou que falharam) criados há mais de {DIAS_DOS_DECIDIDOS} dias. Os que ainda esperam você não são apagados. O registro de quem pediu o que continua."
            ))
            .confirm()
            .ok_text("Apagar")
            .cancel_text("Cancelar")
            .on_ok(move |_, window, cx| {
                tela.update(cx, |t, cx| t.limpar(window, cx));
                true
            })
    });
}
