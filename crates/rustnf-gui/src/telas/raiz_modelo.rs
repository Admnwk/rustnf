// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Usar como modelo": o que a `Raiz` faz quando a pessoa leva os dados de uma nota para a Nova nota.

use gpui_kit::component::notification::Notification;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{Context, Window};

use super::nota::Modelo;
use super::raiz::{Raiz, Tela};
use crate::modelo::nfe_lista::EscolhaDeNotas;
use crate::modelo::nota::DadosNota;

impl Raiz {
    /// "Usar como modelo": leva os dados da nota para a Nova nota. Com algo digitado, pergunta antes de substituir;
    /// com uma tentativa de emissao pendente, nao substitui.
    pub(super) fn usar_como_modelo(
        &mut self,
        dados: DadosNota,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // a nota de servico vai para a Nova nota de servico: a escolha volta para NFS-e
        self.escolher_notas(EscolhaDeNotas::Nfse, cx);
        let resposta = self
            .nova
            .update(cx, |n, cx| n.receber_modelo(dados, window, cx));
        match resposta {
            Modelo::Aplicado => self.ir_para(Tela::NovaNota, cx),
            Modelo::Recusado(texto) => {
                window.push_notification(
                    Notification::warning(texto).title("Não foi possível usar como modelo"),
                    cx,
                );
            }
            Modelo::PedirConfirmacao(dados) => {
                let raiz = cx.entity();
                window.open_alert_dialog(cx, move |alerta, _, _| {
                    let (raiz, dados) = (raiz.clone(), dados.clone());
                    alerta
                        .title("Substituir o que você preencheu?")
                        .description(
                            "A Nova nota tem dados preenchidos. Usar a nota escolhida como modelo apaga o que está no formulário e o rascunho salvo.",
                        )
                        .confirm()
                        .ok_text("Substituir")
                        .cancel_text("Manter o formulário")
                        .on_ok(move |_, window, cx| {
                            let dados = (*dados).clone();
                            raiz.update(cx, |r, cx| {
                                r.nova.update(cx, |n, cx| n.usar_modelo(dados, true, window, cx));
                                r.ir_para(Tela::NovaNota, cx);
                            });
                            true
                        })
                });
            }
        }
    }
}
