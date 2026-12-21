// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As abas da tela: os pedidos, o registro e, com a ponte do Stripe ligada ou alguma venda esperando, as vendas do
//! Stripe (no fim, para as outras manterem o lugar).

use gpui_kit::component::button::{Toggle, ToggleGroup};
use gpui_kit::{AnyElement, Context, IntoElement as _, SharedString};

use super::{Aba, TelaPedidos};
use crate::modelo::stripe_vendas::rotulo_da_aba;

/// As abas que a tela mostra agora, na ordem.
fn abas_visiveis(t: &TelaPedidos) -> Vec<(Aba, String)> {
    let mut abas = vec![
        (Aba::Pedidos, "Pedidos".to_string()),
        (Aba::Registro, "Registro".to_string()),
    ];
    // a aba aberta nao some debaixo da pessoa (a ultima venda resolvida com a ponte desligada)
    if t.mostrar_vendas() || t.aba == Aba::Vendas {
        abas.push((Aba::Vendas, rotulo_da_aba(t.vendas.lista.len())));
    }
    abas
}

pub(super) fn abas(t: &TelaPedidos, cx: &mut Context<TelaPedidos>) -> AnyElement {
    let atual = t.aba;
    let visiveis = abas_visiveis(t);
    let ordem: Vec<Aba> = visiveis.iter().map(|(a, _)| *a).collect();
    ToggleGroup::new("pedidos-abas")
        .segmented()
        .single()
        .children(visiveis.into_iter().enumerate().map(|(i, (aba, rotulo))| {
            Toggle::new(SharedString::from(format!("pedidos-aba-{i}")))
                .label(rotulo)
                .checked(atual == aba)
        }))
        .on_click(cx.listener(move |this, estados: &Vec<bool>, _, cx| {
            if let Some(aba) = estados.iter().position(|e| *e).and_then(|i| ordem.get(i)) {
                this.escolher_aba(*aba, cx);
            }
        }))
        .into_any_element()
}
