// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a `Raiz` sabe dos cadastros de clientes e de servicos: a tela, a configuracao que chega a ela, o que a tela pede
//! (ir as Configuracoes) e o que a Nova nota e a Nova NF-e pedem ("Guardar como cliente", "Guardar como servico").

use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, Entity, Window};
use rustnf_app::config::Config;

use super::cadastros::{EventoCadastros, TelaCadastros};
use super::escolher_cadastro::PedidoDeCadastro;
use super::raiz::{Raiz, Secao, Tela};
use crate::servicos::Servicos;

impl Raiz {
    /// A tela dos cadastros.
    pub(super) fn criar_tela_cadastros(
        servicos: &Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TelaCadastros> {
        let s = Arc::clone(servicos);
        cx.new(|cx| TelaCadastros::new(s, window, cx))
    }

    /// Liga a tela dos cadastros a janela (chamar uma vez, depois de criar a janela).
    pub(super) fn ligar_cadastros(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = cx.subscribe_in(
            &self.cadastros.clone(),
            window,
            |this, _, evento: &EventoCadastros, _, cx| {
                let EventoCadastros::IrParaConfiguracoes = evento;
                this.tela = Tela::Configuracoes;
                this.secao = Secao::Notas;
                cx.notify();
            },
        );
        self.fixas.push(s);
    }

    /// Entrega a configuracao que vale a tela dos cadastros. Os cadastros moram na pasta de notas.
    pub(super) fn entregar_config_cadastros(&mut self, efetiva: &Config, cx: &mut Context<Self>) {
        let e = efetiva.clone();
        let com_pasta = !efetiva.notas.pasta.trim().is_empty();
        self.cadastros
            .update(cx, |c, cx| c.definir_config(e, com_pasta, cx));
    }

    /// Abre os cadastros: a lista le a pasta de novo (o assistente ou outro processo pode ter gravado).
    pub(super) fn ao_abrir_tela_cadastros(&mut self, tela: Tela, cx: &mut Context<Self>) {
        if tela == Tela::Cadastros {
            self.cadastros.update(cx, |c, cx| c.recarregar(cx));
        }
    }

    /// A Nova nota ou a Nova NF-e pede algo dos cadastros: abre a tela, com o formulario preenchido quando e' "Guardar como".
    pub(super) fn pedido_de_cadastro(
        &mut self,
        pedido: PedidoDeCadastro,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ir_para(Tela::Cadastros, cx);
        match pedido {
            PedidoDeCadastro::Abrir => {}
            PedidoDeCadastro::GuardarCliente(form) => self
                .cadastros
                .update(cx, |c, cx| c.novo_cliente_com(*form, window, cx)),
            PedidoDeCadastro::GuardarServico(form) => self
                .cadastros
                .update(cx, |c, cx| c.novo_servico_com(*form, window, cx)),
        }
    }
}
