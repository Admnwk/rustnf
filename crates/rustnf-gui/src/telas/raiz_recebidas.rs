// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a `Raiz` sabe das notas recebidas: as NF-e (as compras: a lista em Notas, o dialogo de buscar, baixar e responder) e as NFS-e (a lista dos servicos), e a
//! configuracao que chega a eles. A escolha "Recebidas" do seletor mora com as outras em `raiz_nfe`.

use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, Entity, Window};
use rustnf_app::config::Config;

use super::nfse_recebidas::{EventoNfseRecebidas, TelaNfseRecebidas};
use super::raiz::{Raiz, Secao, Tela};
use super::recebidas::{EventoRecebidas, TelaRecebidas};
use super::recebidas_dialogo::DialogoRecebidas;
use crate::modelo::passos::configuracao_completa;
use crate::servicos::Servicos;

/// As telas das notas recebidas: a das NF-e (com o dialogo dela) e a das NFS-e.
pub(super) struct TelasRecebidas {
    pub(super) lista: Entity<TelaRecebidas>,
    pub(super) dialogo: Entity<DialogoRecebidas>,
    pub(super) nfse: Entity<TelaNfseRecebidas>,
}

impl Raiz {
    /// A lista de NF-e recebidas e o dialogo dela.
    pub(super) fn criar_telas_recebidas(
        servicos: &Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TelasRecebidas {
        let s = Arc::clone(servicos);
        let dialogo = cx.new(|cx| DialogoRecebidas::new(s, window, cx));
        let (s, d) = (Arc::clone(servicos), dialogo.clone());
        let lista = cx.new(|cx| TelaRecebidas::new(s, d, window, cx));
        let s = Arc::clone(servicos);
        let nfse = cx.new(|cx| TelaNfseRecebidas::new(s, window, cx));
        TelasRecebidas {
            lista,
            dialogo,
            nfse,
        }
    }

    /// Liga a lista de recebidas a janela (chamar uma vez, depois de criar a janela).
    pub(super) fn ligar_recebidas(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = cx.subscribe_in(
            &self.recebidas.lista.clone(),
            window,
            |this, _, evento: &EventoRecebidas, _, cx| {
                let EventoRecebidas::IrParaConfiguracoes = evento;
                this.tela = Tela::Configuracoes;
                this.secao = Secao::Nfe;
                cx.notify();
            },
        );
        self.fixas.push(s);
        let s = cx.subscribe_in(
            &self.recebidas.nfse.clone(),
            window,
            |this, _, evento: &EventoNfseRecebidas, _, cx| {
                match evento {
                    EventoNfseRecebidas::IrParaConfiguracoes => {
                        this.tela = Tela::Configuracoes;
                        this.secao = Secao::Emitente;
                    }
                    EventoNfseRecebidas::NumeracaoAjustada(n) => {
                        // a Nova nota e as Configuracoes mostram o numero da proxima DPS
                        this.proximo_dps = Some(*n);
                        this.nova.update(cx, |nova, cx| nova.atualizar_numero(cx));
                    }
                }
                cx.notify();
            },
        );
        self.fixas.push(s);
    }

    /// Entrega a configuracao que vale a lista e ao dialogo das recebidas.
    pub(super) fn entregar_config_recebidas(
        &mut self,
        efetiva: &Config,
        pronta: bool,
        cx: &mut Context<Self>,
    ) {
        let e = efetiva.clone();
        self.recebidas
            .dialogo
            .update(cx, |d, cx| d.definir_config(e, cx));
        let e = efetiva.clone();
        self.recebidas
            .lista
            .update(cx, |l, cx| l.definir_config(e, pronta, cx));
        let e = efetiva.clone();
        let completa = configuracao_completa(&self.salvo);
        self.recebidas
            .nfse
            .update(cx, |l, cx| l.definir_config(e, completa, cx));
    }

    /// Le a pasta das recebidas de novo (a pessoa escolheu "Recebidas").
    pub(super) fn recarregar_recebidas(&mut self, cx: &mut Context<Self>) {
        self.recebidas.lista.update(cx, |l, cx| l.recarregar(cx));
    }

    /// Le a pasta das NFS-e recebidas de novo (a pessoa escolheu "Serviços (recebidas)").
    pub(super) fn recarregar_nfse_recebidas(&mut self, cx: &mut Context<Self>) {
        self.recebidas.nfse.update(cx, |l, cx| l.recarregar(cx));
    }
}
