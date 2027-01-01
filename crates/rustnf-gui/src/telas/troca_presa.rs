// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Trocaram de empresa com algo digitado, e a pasta da empresa de antes nao deixou guardar o rascunho. A tela segue com a empresa de
//! antes, sem enviar nada, ate' a pessoa guardar ou descartar: com a empresa nova por baixo, a venda de uma sairia pela outra.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{h_flex, v_flex, Sizable as _, WindowExt as _};
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, Styled as _, TestSupportExt as _, Window,
};
use rustnf_app::config::Config;

use super::pecas::faixa;
use crate::modelo::certificado::Gravidade;

/// Por que o botao de enviar nao envia.
pub(super) const NADA_SAI: &str = "O que está na tela é da empresa de antes, e o rascunho dela não gravou. Resolva o aviso do topo: nada sai até lá.";

/// Descartou, e o rascunho gravado antes ainda esta' na pasta da empresa de antes (ela nao deixa apagar): ele volta quando a
/// pessoa voltar a ela.
pub(super) fn avisar_se_ficou(de: &Config, arquivo: &str, window: &mut Window, cx: &mut App) {
    if crate::servicos::ha_arquivo(de, arquivo) {
        window.push_notification(
            Notification::warning("A pasta da empresa de antes não deixou apagar o rascunho gravado nela. Ao voltar para essa empresa ele aparece de novo: limpe-o por lá.")
                .title("Um rascunho antigo ficou"),
            cx,
        );
    }
}

/// O aviso, com as duas saidas. `prefixo` distingue os ids de cada tela; `o_que` e' "A nota da tela", "O cupom da tela".
pub(super) fn aviso_da_troca<T: 'static>(
    prefixo: &str,
    o_que: &str,
    de: &Config,
    tentar: fn(&mut T, &mut Window, &mut Context<T>),
    descartar: fn(&mut T, &mut Window, &mut Context<T>),
    cx: &mut Context<T>,
) -> AnyElement {
    let nome = de.emitente.nome.trim();
    let empresa = if nome.is_empty() {
        "da empresa de antes".to_string()
    } else {
        format!("de {nome}")
    };
    let id = |fim: &str| SharedString::from(format!("{prefixo}-troca-{fim}"));
    let texto = format!(
        "{o_que} é {empresa}. Você trocou de empresa, e não deu para guardar o rascunho na pasta de notas de antes. Nada sai daqui até você escolher: guardar o rascunho e trocar, ou descartar o que está na tela."
    );
    v_flex()
        .id(id("presa"))
        .test_support()
        .gap_2()
        .child(faixa(Gravidade::Aviso, texto, cx))
        .child(
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(
                    Button::new(id("tentar"))
                        .label("Tentar guardar de novo")
                        .primary()
                        .small()
                        .on_click(cx.listener(move |t, _, window, cx| tentar(t, window, cx))),
                )
                .child(
                    Button::new(id("descartar"))
                        .label("Descartar e trocar de empresa")
                        .outline()
                        .small()
                        .on_click(cx.listener(move |t, _, window, cx| descartar(t, window, cx))),
                ),
        )
        .into_any_element()
}
