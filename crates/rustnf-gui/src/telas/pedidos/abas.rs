// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As duas abas da tela: os pedidos e o registro.

use gpui_kit::component::button::{Toggle, ToggleGroup};
use gpui_kit::{AnyElement, Context, IntoElement as _, SharedString};

use super::{Aba, TelaPedidos};

const ABAS: [(Aba, &str); 2] = [(Aba::Pedidos, "Pedidos"), (Aba::Registro, "Registro")];

pub(super) fn abas(t: &TelaPedidos, cx: &mut Context<TelaPedidos>) -> AnyElement {
    let atual = t.aba;
    ToggleGroup::new("pedidos-abas")
        .segmented()
        .single()
        .children(ABAS.iter().enumerate().map(|(i, (aba, rotulo))| {
            Toggle::new(SharedString::from(format!("pedidos-aba-{i}")))
                .label(*rotulo)
                .checked(atual == *aba)
        }))
        .on_click(cx.listener(|this, estados: &Vec<bool>, _, cx| {
            if let Some((aba, _)) = estados.iter().position(|e| *e).and_then(|i| ABAS.get(i)) {
                this.escolher_aba(*aba, cx);
            }
        }))
        .into_any_element()
}
