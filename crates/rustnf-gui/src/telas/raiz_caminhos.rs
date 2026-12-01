// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A escolha de um arquivo ou de uma pasta pelo dialogo do sistema (o certificado e a pasta das notas), e o caminho
//! escolhido que volta para o campo.

use gpui_kit::{Context, PathPromptOptions, Window};

use super::raiz::Raiz;
use crate::modelo::campo::Campo;

impl Raiz {
    pub(super) fn escolher(
        &mut self,
        campo: Campo,
        pasta: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let recebe = cx.prompt_for_paths(PathPromptOptions {
            files: !pasta,
            directories: pasta,
            multiple: false,
            prompt: Some(
                if pasta {
                    "Escolher a pasta"
                } else {
                    "Escolher o certificado"
                }
                .into(),
            ),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(caminhos))) = recebe.await {
                if let Some(caminho) = caminhos.into_iter().next() {
                    this.update_in(cx, |this, window, cx| {
                        this.definir_caminho(campo, &caminho, window, cx);
                    })
                    .ok();
                }
            }
        })
        .detach();
    }

    /// Poe um caminho escolhido no campo.
    pub(super) fn definir_caminho(
        &mut self,
        campo: Campo,
        caminho: &std::path::Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let texto = caminho.to_string_lossy().into_owned();
        let entrada = match campo {
            Campo::NotasPasta => self.entradas.notas.clone(),
            _ => self.entradas.pfx.clone(),
        };
        let normal = self.formulario.definir(campo, &texto);
        entrada.update(cx, |estado, cx| estado.set_value(normal, window, cx));
        self.erros_externos.remove(&campo);
        self.resultado_cert = None;
        self.resultado_conexao = None;
        if campo == Campo::Pfx {
            self.atualizar_certificado(cx);
        }
        cx.notify();
    }
}
