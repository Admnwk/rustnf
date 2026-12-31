// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a tela das NFS-e recebidas faz alem de ler a pasta: "Buscar notas novas" (o certificado, a senha pedida so' se nao esta
//! no cofre, a chamada ao Ambiente Nacional fora da linha da tela) e o ajuste da numeracao da DPS, com a pergunta antes. A espera
//! entre buscas e' da biblioteca: este arquivo nunca a contorna.

use std::sync::Arc;

use gpui_kit::component::notification::Notification;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{AppContext as _, Context, Window};
use rustnf_app::segredo::Segredo;

use super::{EventoNfseRecebidas, TelaNfseRecebidas};
use crate::fora;
use crate::modelo::nfse_recebidas_resultados::DesfechoBuscaNfse;
use crate::servicos::buscar_nfse_recebidas;
use crate::telas::senha::{classificar, Credencial, DialogoSenha, EventoSenha};

/// O que a busca esta fazendo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::telas) enum Etapa {
    /// Abrindo o certificado.
    Certificado,
    /// Falando com o Ambiente Nacional.
    Enviando,
}

impl Etapa {
    pub(super) fn texto(self) -> &'static str {
        match self {
            Self::Certificado => "Abrindo o certificado...",
            Self::Enviando => "Buscando as notas no Ambiente Nacional...",
        }
    }
}

impl TelaNfseRecebidas {
    /// "Buscar notas novas". Antes da hora (o Ambiente Nacional mandou esperar), nada sai.
    pub(in crate::telas) fn buscar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pronta
            || self.buscando.is_some()
            || self.fila.esperando(self.servicos.agora()).is_some()
        {
            return;
        }
        self.executar(None, window, cx);
    }

    fn executar(&mut self, digitada: Option<Segredo>, window: &mut Window, cx: &mut Context<Self>) {
        if self.buscando.is_some() {
            return;
        }
        self.buscando = Some(Etapa::Certificado);
        self.ultima_resposta = None;
        window.refresh();
        cx.notify();
        let servicos = Arc::clone(&self.servicos);
        let fabrica = servicos.fabrica();
        let config = self.config.clone();
        let trocas = self.trocas;
        let usada = digitada.or_else(|| {
            self.senha_da_sessao
                .as_ref()
                .map(|s| Segredo::novo(s.expor().to_string()))
        });
        let digitou = usada.is_some();
        let para_guardar = usada.as_ref().map(|s| Segredo::novo(s.expor().to_string()));
        cx.spawn_in(window, async move |this, cx| {
            let (s2, c2) = (Arc::clone(&servicos), config.clone());
            let preparo = cx
                .background_spawn(async move { s2.preparar_nfse_recebidas(&c2, usada.as_ref()) })
                .await;
            let preparo = match classificar(preparo, digitou) {
                Credencial::Pronta(p) => *p,
                Credencial::PedirSenha(erro) => {
                    this.update_in(cx, |this, window, cx| {
                        this.buscando = None;
                        // com a empresa trocada nada saiu, e a senha a pedir seria a da outra
                        if this.trocas == trocas {
                            this.pedir_senha(erro, window, cx);
                        }
                        cx.notify();
                    })
                    .ok();
                    return;
                }
                Credencial::Falhou(texto) => {
                    this.update_in(cx, |this, window, cx| {
                        this.terminar(DesfechoBuscaNfse::Recusado { texto }, trocas, window, cx);
                    })
                    .ok();
                    return;
                }
            };
            this.update(cx, |this, cx| {
                if para_guardar.is_some() && this.trocas == trocas {
                    this.senha_da_sessao = para_guardar;
                }
                this.buscando = Some(Etapa::Enviando);
                cx.notify();
            })
            .ok();
            let resultado = match fora::rede(buscar_nfse_recebidas(fabrica, preparo, config)) {
                Some(tarefa) => tarefa
                    .await
                    .unwrap_or_else(|_| DesfechoBuscaNfse::SemResposta {
                        texto: "A chamada ao Ambiente Nacional foi interrompida.".into(),
                    }),
                None => DesfechoBuscaNfse::Recusado {
                    texto: "Não foi possível preparar a chamada de rede.".into(),
                },
            };
            this.update_in(cx, |this, window, cx| {
                this.terminar(resultado, trocas, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// A busca terminou: a tela mostra o resultado ate a proxima acao e, se a pasta mudou, le de novo. `trocas`: as da hora em
    /// que ela saiu; se a empresa mudou depois, a resposta nao e' desta tela: ela vai num aviso que diz de quem e' e nao some
    /// sozinho, e a pasta se le de novo (a pessoa pode ter voltado a' empresa da busca).
    fn terminar(
        &mut self,
        d: DesfechoBuscaNfse,
        trocas: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buscando = None;
        if self.trocas != trocas {
            window.push_notification(
                Notification::info(d.texto())
                    .title(format!("Busca da empresa de antes: {}", d.titulo()))
                    .autohide(false),
                cx,
            );
            self.recarregar(cx);
            cx.notify();
            return;
        }
        if d.mexeu_na_pasta() {
            self.recarregar(cx);
        }
        self.ultima_resposta = Some(d);
        cx.notify();
    }

    fn pedir_senha(&mut self, erro: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let desligado = self.servicos.cofre_desligado();
        let dialogo = cx.new(|cx| DialogoSenha::new(desligado, erro, window, cx));
        self.sub_senha = Some(cx.subscribe_in(
            &dialogo,
            window,
            |this, dialogo, evento: &EventoSenha, window, cx| {
                this.sub_senha = None;
                if let (EventoSenha::Usada, Some(_)) = (evento, this.senha_pedida.take()) {
                    let senha = dialogo.update(cx, |d, _| d.tomar());
                    this.executar(senha, window, cx);
                }
            },
        ));
        self.senha_pedida = Some(dialogo.clone());
        DialogoSenha::abrir(&dialogo, window, cx);
    }

    // ---------------------------------------------------------------- numeracao

    /// "Continuar do numero N": pergunta antes de mudar a numeracao, porque ela nao volta atras.
    pub(super) fn pedir_a_numeracao(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.aviso.clone() else {
            return;
        };
        let (tela, trocas) = (cx.entity(), self.trocas);
        window.open_alert_dialog(cx, move |alerta, _, _| {
            let (tela, proximo) = (tela.clone(), a.proximo);
            alerta
                .title(a.pergunta())
                .description(a.explicacao())
                .confirm()
                .ok_text(a.botao())
                .cancel_text("Cancelar")
                .on_ok(move |_, window, cx| {
                    tela.update(cx, |t, cx| {
                        // o numero e' da empresa em que a pergunta se abriu
                        if t.trocas == trocas {
                            t.ajustar_a_numeracao(proximo, window, cx);
                        }
                    });
                    true
                })
        });
    }

    pub(in crate::telas) fn ajustar_a_numeracao(
        &mut self,
        proximo: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ajustando {
            return;
        }
        self.ajustando = true;
        cx.notify();
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        let desta = config.clone();
        cx.spawn_in(window, async move |this, cx| {
            let r = cx
                .background_spawn(async move { servicos.definir_proximo(&config, proximo) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.ajustando = false;
                match r {
                    // a janela ja usa outra pasta de notas (ou outra serie): o numero nao e' o dela
                    Ok(n) if !this.servicos.mesma_numeracao(&desta, &this.config) => {
                        window.push_notification(
                            Notification::success(format!(
                                "Na pasta de notas de antes, a próxima DPS será a nº {n}."
                            ))
                            .title("Numeração alterada"),
                            cx,
                        );
                        this.recarregar(cx);
                    }
                    Ok(n) => {
                        this.aviso = None;
                        window.push_notification(
                            Notification::success(format!("A próxima DPS será a nº {n}."))
                                .title("Numeração alterada"),
                            cx,
                        );
                        cx.emit(EventoNfseRecebidas::NumeracaoAjustada(n));
                        this.recarregar(cx);
                    }
                    Err(e) => window.push_notification(
                        Notification::warning(e.texto())
                            .title("Não foi possível ajustar a numeração"),
                        cx,
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
