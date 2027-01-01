// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Confirmar um pedido: o dialogo que repete em uma frase o que vai acontecer, a senha do certificado (se nao estiver no
//! cofre), o envio fora da linha da tela, o desfecho e a segunda confirmacao de quem quer passar do limite que configurou.
//! O que confirma de verdade e' `rustnf_app::agente::confirmar`: ele confere os limites de novo, reserva o pedido ANTES da
//! rede e so' deixa uma confirmacao passar.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::{h_flex, v_flex, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, rgb, AppContext as _, Context, InteractiveElement as _, ParentElement as _,
    Styled as _, Subscription, Window,
};
use rustnf_app::agente::Acao;
use rustnf_app::aguardando::Estado;
use rustnf_app::erro::Erro;
use rustnf_app::segredo::Segredo;

use super::{Etapa, EventoPedidos, Fase, TelaPedidos};
use crate::fora;
use crate::modelo::agente_desfecho::DesfechoDoPedido;
use crate::modelo::agente_detalhe::{frase_da_confirmacao, frase_do_acima_do_limite};
use crate::modelo::ambiente::{Ambiente, CORES_DA_DEMONSTRACAO, SELO_DA_DEMONSTRACAO};
use crate::servicos::{confirmar_pedido, MotorDaJanela};
use crate::telas::pecas::botao_de_perigo;
use crate::telas::pecas::Negrito as _;
use crate::telas::senha::{classificar, Credencial, DialogoSenha, EventoSenha};

impl TelaPedidos {
    /// Abre o dialogo que repete o que vai acontecer. So' num pedido que espera.
    pub(super) fn pedir_confirmacao(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.pedido_escolhido().cloned() else {
            return;
        };
        let espera = a.estado == Estado::Aguardando || a.abandonado(chrono::Utc::now());
        if !espera || matches!(self.fase, Fase::Trabalhando { .. }) {
            return;
        }
        let frase = frase_da_confirmacao(&a);
        let fim = if a.estado == Estado::Aguardando {
            "A nota sai assim que você confirmar. Para desistir, escolha Voltar."
        } else {
            "A tentativa anterior PODE ter saído: confira em Notas antes de confirmar de novo. Para desistir, escolha Voltar."
        };
        let producao = a.ambiente.starts_with("producao:");
        let ambiente = if producao {
            Ambiente::Producao
        } else {
            Ambiente::Restrita
        };
        let demonstracao = self.servicos.demonstracao();
        let tela = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let cores = ambiente.cores();
            let tela = tela.clone();
            dialog
                .title("Confirmar o pedido do assistente")
                .w(px(540.))
                .child(
                    v_flex()
                        .gap_3()
                        .child(
                            h_flex().gap_2().items_center().child(
                                div()
                                    .id("pedido-selo-da-confirmacao")
                                    .px_3()
                                    .py_1()
                                    .rounded_full()
                                    .text_sm()
                                    .font_semibold()
                                    .bg(rgb(cores.fundo))
                                    .text_color(rgb(cores.texto))
                                    .child(ambiente.selo()),
                            ),
                        )
                        .when(demonstracao, |d| {
                            d.child(
                                div()
                                    .id("pedido-aviso-de-demonstracao")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .text_sm()
                                    .font_semibold()
                                    .bg(rgb(CORES_DA_DEMONSTRACAO.fundo))
                                    .text_color(rgb(CORES_DA_DEMONSTRACAO.texto))
                                    .child(SELO_DA_DEMONSTRACAO),
                            )
                        })
                        .child(
                            div()
                                .id("pedido-frase-da-confirmacao")
                                .text_sm()
                                .child(frase.clone()),
                        )
                        .child(div().text_xs().child(fim)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("pedido-confirmar-voltar")
                                .label("Voltar")
                                .outline()
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("pedido-confirmar-ok")
                                .label(if producao {
                                    "Confirmar em produção"
                                } else {
                                    "Confirmar"
                                })
                                .when(producao, |b| botao_de_perigo(b, cx))
                                .when(!producao, |b| b.primary())
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    tela.update(cx, |t, cx| t.confirmar(false, None, window, cx));
                                }),
                        ),
                )
        });
    }

    /// A segunda confirmacao de quem quer passar do limite: so' dela sai a confirmacao `acima_do_limite`.
    pub(super) fn pedir_acima_do_limite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(texto) = self.texto_do_limite() else {
            return;
        };
        let frase = frase_do_acima_do_limite(texto.trim_end_matches('.'));
        let tela = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let tela = tela.clone();
            dialog
                .title("Confirmar acima do limite?")
                .w(px(540.))
                .child(
                    div()
                        .id("pedido-frase-do-limite")
                        .text_sm()
                        .child(frase.clone()),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("pedido-acima-voltar")
                                .label("Voltar")
                                .outline()
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            botao_de_perigo(Button::new("pedido-acima-ok"), cx)
                                .label("Sim, confirmar acima do limite")
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    tela.update(cx, |t, cx| t.confirmar(true, None, window, cx));
                                }),
                        ),
                )
        });
    }

    /// Confirma o pedido escolhido. `acima`: a pessoa ja confirmou duas vezes que quer passar do limite. Duas chamadas
    /// seguidas fazem UM envio: a segunda ve a confirmacao em andamento e nao faz nada (e a aplicacao ainda recusa a
    /// segunda reserva do mesmo pedido).
    pub(in crate::telas) fn confirmar(
        &mut self,
        acima: bool,
        digitada: Option<Segredo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.escolhido.clone() else {
            return;
        };
        self.confirmar_o(id, acima, digitada, window, cx);
    }

    /// Confirma o pedido `id`, que nao e' necessariamente o que esta aberto agora: enquanto o certificado abria ou a senha era
    /// digitada, a pessoa pode ter clicado em outro.
    fn confirmar_o(
        &mut self,
        id: String,
        acima: bool,
        digitada: Option<Segredo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(a) = self.pedidos.iter().find(|a| a.id == id).cloned() else {
            return;
        };
        let espera = a.estado == Estado::Aguardando || a.abandonado(chrono::Utc::now());
        if matches!(self.fase, Fase::Trabalhando { .. }) || !espera {
            return;
        }
        let Some(acao) = Acao::de_nome(&a.acao) else {
            self.fase = Fase::Desfecho {
                id,
                desfecho: DesfechoDoPedido::Falhou {
                    texto: "Este pedido pede algo que esta versão do programa não conhece.".into(),
                },
            };
            cx.notify();
            return;
        };
        self.fase = Fase::Trabalhando {
            id: id.clone(),
            etapa: Etapa::Certificado,
        };
        self.aviso = None;
        window.refresh();
        cx.notify();
        let servicos = std::sync::Arc::clone(&self.servicos);
        let config = self.config.clone();
        let quem = servicos.quem_da_janela();
        let usada = digitada.or_else(|| {
            self.senha_da_sessao
                .as_ref()
                .map(|s| Segredo::novo(s.expor().to_string()))
        });
        let digitou = usada.is_some();
        let para_guardar = usada.as_ref().map(|s| Segredo::novo(s.expor().to_string()));
        cx.spawn_in(window, async move |this, cx| {
            let (s2, c2) = (std::sync::Arc::clone(&servicos), config.clone());
            let preparo = cx
                .background_spawn(async move { s2.preparar_confirmacao(&c2, usada.as_ref()) })
                .await;
            let preparo = match classificar(preparo, digitou) {
                Credencial::Pronta(p) => *p,
                Credencial::PedirSenha(erro) => {
                    let id = id.clone();
                    this.update_in(cx, |this, window, cx| {
                        this.fase = Fase::Parada;
                        this.pedir_senha(id, acima, erro, window, cx);
                    })
                    .ok();
                    return;
                }
                Credencial::Falhou(texto) => {
                    let id = id.clone();
                    this.update_in(cx, |this, window, cx| {
                        this.aplicar(id, DesfechoDoPedido::NaoEnviado { texto }, window, cx);
                    })
                    .ok();
                    return;
                }
            };
            // o que fala com a Sefin ou com a SEFAZ se monta ANTES de reservar o pedido: se o certificado ou o CSC nao
            // servem, o pedido continua esperando
            let (s3, c3) = (std::sync::Arc::clone(&servicos), config.clone());
            let motor = cx
                .background_spawn(async move { MotorDaJanela::para(&s3, c3, acao, preparo) })
                .await;
            let motor = match motor {
                Ok(m) => m,
                Err(e) => {
                    let id = id.clone();
                    this.update_in(cx, |this, window, cx| {
                        this.aplicar(
                            id,
                            DesfechoDoPedido::NaoEnviado { texto: e.texto() },
                            window,
                            cx,
                        );
                    })
                    .ok();
                    return;
                }
            };
            let id_da_fase = id.clone();
            this.update_in(cx, |this, window, cx| {
                if para_guardar.is_some() {
                    this.senha_da_sessao = para_guardar;
                }
                this.fase = Fase::Trabalhando {
                    id: id_da_fase,
                    etapa: Etapa::Enviando,
                };
                window.refresh();
                cx.notify();
            })
            .ok();
            let r = match fora::rede(confirmar_pedido(motor, quem, id.clone(), acima)) {
                Some(tarefa) => tarefa.await.unwrap_or(Err(Erro::Interno)),
                None => Err(Erro::Interno),
            };
            let desfecho = DesfechoDoPedido::de(acao.nome(), &r);
            this.update_in(cx, |this, window, cx| {
                this.aplicar(id, desfecho, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Guarda como a confirmacao terminou, avisa as outras telas e le a pasta de novo.
    pub(super) fn aplicar(
        &mut self,
        id: String,
        desfecho: DesfechoDoPedido,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // "Nada foi enviado" vale so' para esta tentativa: o pedido abandonado no meio de outra pode ja' ter saido
        let abandonado = (self.pedidos.iter()).any(|a| {
            a.id == id && a.estado != Estado::Aguardando && a.abandonado(chrono::Utc::now())
        });
        let desfecho = match desfecho {
            DesfechoDoPedido::NaoEnviado { texto } if abandonado => DesfechoDoPedido::Falhou {
                texto: format!("{texto} Esta tentativa não enviou nada, mas a anterior PODE ter saído: confira em Notas antes de emitir outra."),
            },
            d => d,
        };
        if matches!(desfecho, DesfechoDoPedido::Feito { .. }) {
            self.senha_da_sessao = None;
        }
        if !matches!(
            desfecho,
            DesfechoDoPedido::AcimaDoLimite { .. } | DesfechoDoPedido::NaoEnviado { .. }
        ) {
            cx.emit(EventoPedidos::NotaMudou);
        }
        self.fase = Fase::Desfecho { id, desfecho };
        self.recarregar(cx);
        self.registro_mudou(cx);
        self.trocar_se_terminou(cx);
        window.refresh();
        cx.notify();
    }

    /// Pede a senha do certificado (veja `telas::senha`): ela vale so' para esta confirmacao e nao e' guardada.
    fn pedir_senha(
        &mut self,
        id: String,
        acima: bool,
        erro: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let desligado = self.servicos.cofre_desligado();
        let dialogo = cx.new(|cx| DialogoSenha::new(desligado, erro, window, cx));
        let sub: Subscription = cx.subscribe_in(
            &dialogo,
            window,
            |this, dialogo, evento: &EventoSenha, window, cx| {
                this.sub_senha = None;
                let pedida = this.senha_pedida.take();
                if let (EventoSenha::Usada, Some((_, id, acima))) = (evento, pedida) {
                    let senha = dialogo.update(cx, |d, _| d.tomar());
                    this.confirmar_o(id, acima, senha, window, cx);
                }
                this.trocar_se_terminou(cx);
            },
        );
        self.sub_senha = Some(sub);
        self.senha_pedida = Some((dialogo.clone(), id, acima));
        DialogoSenha::abrir(&dialogo, window, cx);
    }
}
