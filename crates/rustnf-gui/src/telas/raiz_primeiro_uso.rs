// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O primeiro uso da janela: os tres passos (emitente, certificado, pasta de notas) e o que acontece ao voltar, continuar e
//! concluir. Tudo que pode demorar roda fora da linha da tela.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::notification::Notification;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{AppContext as _, Context, Window};

use super::raiz::{Aviso, Raiz};
use super::raiz_nfe::{avisar_que_mudou, Testado};
use crate::modelo::campo::Campo;
use crate::modelo::passos::Passo;
use crate::servicos::ErroTela;

impl Raiz {
    pub(super) fn voltar(&mut self, cx: &mut Context<Self>) {
        if let Some(anterior) = self.passo.anterior() {
            self.passo = anterior;
            self.tentou_continuar = false;
            self.aviso = None;
            cx.notify();
        }
    }

    /// "Continuar" (ou "Concluir", no ultimo passo): confere o passo e segue.
    pub(super) fn continuar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ocupado.passo {
            return;
        }
        self.tentou_continuar = true;
        self.aviso = None;
        if !self.formulario.erros_do_passo(self.passo).vazio() || !self.erros_externos.is_empty() {
            cx.notify();
            return;
        }
        match self.passo {
            Passo::Emitente => self.seguir(cx),
            Passo::Certificado => self.conferir_certificado_do_passo(window, cx),
            Passo::Notas => self.concluir(window, cx),
        }
    }

    pub(super) fn seguir(&mut self, cx: &mut Context<Self>) {
        if let Some(proximo) = self.passo.proximo() {
            self.passo = proximo;
            self.tentou_continuar = false;
        }
        cx.notify();
    }

    /// Passo 2: a senha tem de abrir o certificado; e vai para o cofre.
    pub(super) fn conferir_certificado_do_passo(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let config = self.formulario.para_config();
        let digitada = self.senha_digitada(cx);
        let testado = Testado::novo(&config, self.senha_digitada(cx));
        let servicos = Arc::clone(&self.servicos);
        self.ocupado.passo = true;
        self.erros_externos.remove(&Campo::Pfx);
        self.erros_externos.remove(&Campo::Senha);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let r: Result<(Option<ErroTela>, Vec<String>), ErroTela> = cx
                .background_spawn(async move {
                    // o vencido (ou ainda nao valido) nao emite nada: o passo nao segue com ele. O de outro CNPJ avisa
                    let info = servicos.testar_certificado(&config, digitada.as_ref())?;
                    if let Some(problema) = info.problema {
                        return Err(ErroTela::Certificado(problema));
                    }
                    let guardou = match digitada {
                        // so' guarda a senha que de fato abre o certificado
                        Some(senha) => {
                            if servicos.cofre_desligado() {
                                Ok(Some(ErroTela::Cofre(
                                    rustnf_app::cofre::ErroCofre::Desligado,
                                )))
                            } else {
                                servicos.guardar_senha(&config, &senha)?;
                                Ok(None)
                            }
                        }
                        None => Ok(None),
                    };
                    guardou.map(|g| (g, info.avisos))
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.ocupado.passo = false;
                let agora = Testado::novo(&this.formulario.para_config(), this.senha_digitada(cx));
                if !testado.vale_para(&agora) {
                    // o que se conferiu nao e' o que esta' na tela: o passo nao segue com um certificado que ninguem abriu
                    avisar_que_mudou(window, cx);
                    this.atualizar_certificado(cx);
                    cx.notify();
                    return;
                }
                if this.passo != Passo::Certificado {
                    // a pessoa voltou um passo: seguir daqui a tiraria de onde ela esta'
                    this.atualizar_certificado(cx);
                    cx.notify();
                    return;
                }
                match r {
                    Ok((aviso, avisos)) => {
                        if !avisos.is_empty() {
                            window.push_notification(
                                Notification::warning(avisos.join(" "))
                                    .title("Confira o certificado")
                                    .autohide(false),
                                cx,
                            );
                        }
                        if let Some(a) = aviso {
                            window.push_notification(
                                Notification::warning(a.texto()).title("Senha não guardada"),
                                cx,
                            );
                        }
                        this.entradas
                            .senha
                            .update(cx, |e, cx| e.set_value("", window, cx));
                        this.atualizar_certificado(cx);
                        this.seguir(cx);
                    }
                    Err(erro) => {
                        this.erro_no_campo(&erro);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Passo 3: confere a pasta, grava o arquivo e termina.
    pub(super) fn concluir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let erros = self.formulario.erros();
        if let Some(primeiro) = erros.primeira() {
            self.aviso = Some(Aviso {
                erro: true,
                texto: format!("Corrija antes de concluir: {primeiro}"),
            });
            cx.notify();
            return;
        }
        let config = self.formulario.para_config();
        let servicos = Arc::clone(&self.servicos);
        let pasta = config.notas.pasta.clone();
        let a_gravar = config.clone();
        self.ocupado.passo = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    servicos.conferir_pasta(&pasta)?;
                    servicos.salvar(&a_gravar)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.ocupado.passo = false;
                match r {
                    Ok(()) => {
                        this.formulario.marcar_salvo(&config);
                        this.salvo = config;
                        window.push_notification(
                            Notification::success("O rustnf está configurado e pronto para uso.")
                                .title("Configuração salva"),
                            cx,
                        );
                        this.atualizar_certificado(cx);
                        this.entregar_config(window, cx);
                    }
                    Err(erro) => this.erro_no_campo(&erro),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Caminho sugerido para as notas: uma pasta `notas` ao lado do arquivo de configuracao.
    pub(super) fn pasta_sugerida(&self) -> Option<PathBuf> {
        self.servicos
            .local_do_arquivo()
            .and_then(|p| p.parent().map(|d| d.join("notas")))
    }
}
