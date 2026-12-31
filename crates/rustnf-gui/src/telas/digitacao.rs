// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que toda tela faz com o texto de um campo: trocar pelo normalizado sem perder o cursor, e o dinheiro, que se digita livre
//! e so' ganha a mascara ao sair do campo.

use gpui_kit::component::input::InputState;
use gpui_kit::{App, Entity, Window};

use crate::modelo::mascara::{arrumar_dinheiro, cursor_depois_da_mascara, dinheiro_para_editar};

/// Troca o texto do campo (sem disparar `Change`) e deixa o cursor depois das mesmas letras. No fim do texto ele fica no fim.
pub(super) fn reescrever(e: &Entity<InputState>, normal: &str, window: &mut Window, cx: &mut App) {
    e.update(cx, |e, cx| {
        let antes = e.value().to_string();
        let marcado = e.selected_range();
        e.set_value(normal.to_string(), window, cx);
        if marcado.start < antes.len() {
            let de = |p| cursor_depois_da_mascara(&antes, p, normal);
            e.set_selected_range(de(marcado.start)..de(marcado.end), cx);
        }
    });
}

/// Entrou num campo de dinheiro: o milhar sai, para o Backspace nao transformar `1.234` em `1.23`.
pub(super) fn entrar_no_dinheiro(e: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    let texto = e.read(cx).value().to_string();
    let livre = dinheiro_para_editar(&texto);
    if livre != texto {
        reescrever(e, &livre, window, cx);
    }
}

/// Saiu do campo de dinheiro: o valor aparece por inteiro (`12.50` -> `12,50`). Devolve o texto que ficou.
pub(super) fn sair_do_dinheiro(
    e: &Entity<InputState>,
    window: &mut Window,
    cx: &mut App,
) -> String {
    let texto = e.read(cx).value().to_string();
    let normal = arrumar_dinheiro(&texto);
    if normal != texto {
        reescrever(e, &normal, window, cx);
    }
    normal
}
