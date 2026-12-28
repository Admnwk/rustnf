// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a `Raiz` sabe dos pedidos do assistente: a tela, o numero do selo do menu e da linha do Inicio, e o que as outras
//! telas fazem quando uma confirmacao muda a pasta de notas.

use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, Entity, Window};
use rustnf_app::config::Config;

use super::pedidos::{EventoPedidos, TelaPedidos};
use super::raiz::{Raiz, Secao, Tela};
use crate::servicos::Servicos;

impl Raiz {
    /// A tela dos pedidos do assistente.
    pub(super) fn criar_tela_pedidos(
        servicos: &Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TelaPedidos> {
        let s = Arc::clone(servicos);
        cx.new(|cx| TelaPedidos::new(s, window, cx))
    }

    /// Liga a tela dos pedidos a janela (chamar uma vez, depois de criar a janela).
    pub(super) fn ligar_pedidos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = cx.subscribe_in(
            &self.pedidos.clone(),
            window,
            |this, _, evento: &EventoPedidos, _, cx| {
                match evento {
                    EventoPedidos::IrParaConfiguracoes => {
                        this.tela = Tela::Configuracoes;
                        this.secao = Secao::Notas;
                    }
                    EventoPedidos::Aguardando(n) => this.pedidos_aguardando = *n,
                    EventoPedidos::NotaMudou => {
                        // a pasta mudou: as listas leem de novo (a pessoa as encontra em dia)
                        this.notas.update(cx, |n, cx| n.recarregar(cx));
                        this.nfe.update(cx, |n, cx| n.recarregar(cx));
                        this.nfce.update(cx, |n, cx| n.recarregar(cx));
                        this.caixa.update(cx, |c, cx| c.recarregar_pendentes(cx));
                        this.recarregar_recebidas(cx);
                    }
                    EventoPedidos::IrParaNotas => {
                        this.notas.update(cx, |n, cx| n.mostrar_a_lista(cx));
                        this.nfe.update(cx, |n, cx| n.mostrar_a_lista(cx));
                        this.nfce.update(cx, |n, cx| n.mostrar_a_lista(cx));
                        this.ir_para(Tela::Notas, cx);
                    }
                }
                cx.notify();
            },
        );
        self.fixas.push(s);
    }

    /// Entrega a configuracao que vale a tela dos pedidos. `completa`: ha pasta de notas.
    pub(super) fn entregar_config_pedidos(&mut self, efetiva: &Config, cx: &mut Context<Self>) {
        let e = efetiva.clone();
        let com_pasta = !efetiva.notas.pasta.trim().is_empty();
        self.pedidos
            .update(cx, |p, cx| p.definir_config(e, com_pasta, cx));
    }

    /// Abre os pedidos: a lista le a pasta de novo para nao ficar atras do que o assistente pediu.
    pub(super) fn ao_abrir_tela_pedidos(&mut self, tela: Tela, cx: &mut Context<Self>) {
        if tela == Tela::Pedidos {
            self.pedidos.update(cx, |p, cx| p.recarregar(cx));
        }
    }
}
