// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a `Raiz` sabe da ponte do Stripe: os campos da secao Stripe das Configuracoes (que gravam pela mesma via das
//! outras secoes, num arquivo so'), os dois segredos no cofre (guardar, ver se estao guardados, apagar: nunca mostrar) e
//! o "Testar" da chave. O valor de um segredo mora so' no campo de senha da tela, no `Segredo` do momento de guardar e
//! no cofre.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{AppContext as _, Context, Entity, Window};
use rustnf_app::config::Config;
use rustnf_app::segredo::Segredo;
use rustnf_app::stripe::cofre::{self, Qual};

use super::raiz::Raiz;
use crate::fora;
use crate::modelo::certificado::Gravidade;
use crate::modelo::stripe_config::{CampoStripe, EstadoSegredo};
use crate::servicos::resultado_do_teste;

/// Os campos de texto da secao Stripe e os dois de senha (nunca mostram o que foi digitado).
pub(super) struct EntradasStripe {
    pub(super) por_campo: BTreeMap<CampoStripe, Entity<InputState>>,
    webhook: Entity<InputState>,
    chave: Entity<InputState>,
}

impl EntradasStripe {
    /// O campo de senha do segredo.
    pub(super) fn segredo(&self, q: Qual) -> &Entity<InputState> {
        match q {
            Qual::Webhook => &self.webhook,
            Qual::Chave => &self.chave,
        }
    }
}

/// O estado dos dois segredos no cofre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SegredosStripe {
    webhook: EstadoSegredo,
    chave: EstadoSegredo,
    /// A ultima leitura pedida.
    versao: u64,
}

impl Default for SegredosStripe {
    fn default() -> Self {
        Self {
            webhook: EstadoSegredo::Verificando,
            chave: EstadoSegredo::Verificando,
            versao: 0,
        }
    }
}

impl SegredosStripe {
    /// O estado de um.
    pub(super) fn de(&self, q: Qual) -> EstadoSegredo {
        match q {
            Qual::Webhook => self.webhook,
            Qual::Chave => self.chave,
        }
    }

    fn definir(&mut self, q: Qual, e: EstadoSegredo) {
        match q {
            Qual::Webhook => self.webhook = e,
            Qual::Chave => self.chave = e,
        }
    }
}

fn dica(c: CampoStripe) -> &'static str {
    match c {
        CampoStripe::ServicoPadrao => "Ex.: consultoria",
        CampoStripe::CampoDocumento => "cpfcnpj",
    }
}

impl Raiz {
    /// Os campos da secao Stripe, ainda vazios.
    pub(super) fn criar_entradas_stripe(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> EntradasStripe {
        let por_campo = CampoStripe::TODOS
            .into_iter()
            .map(|c| {
                (
                    c,
                    cx.new(|cx| InputState::new(window, cx).placeholder(dica(c))),
                )
            })
            .collect();
        let senha = |dica: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(dica).masked(true))
        };
        let webhook = senha("Cole aqui o whsec_... do endpoint", window, cx);
        let chave = senha("Cole aqui a rk_... da chave restrita", window, cx);
        EntradasStripe {
            por_campo,
            webhook,
            chave,
        }
    }

    /// O campo de texto da secao Stripe.
    pub(super) fn entrada_stripe(&self, c: CampoStripe) -> Option<&Entity<InputState>> {
        self.entradas_stripe.por_campo.get(&c)
    }

    /// Liga os campos da secao Stripe (chamar uma vez, depois de criar a janela).
    pub(super) fn ligar_stripe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pares: Vec<(CampoStripe, Entity<InputState>)> = self
            .entradas_stripe
            .por_campo
            .iter()
            .map(|(c, e)| (*c, e.clone()))
            .collect();
        for (campo, e) in pares {
            let s = cx.subscribe_in(
                &e,
                window,
                move |this, entrada, evento: &InputEvent, window, cx| {
                    if matches!(evento, InputEvent::Change) {
                        let texto = entrada.read(cx).value().to_string();
                        let normal = this.form_stripe.definir(campo, &texto);
                        if normal != texto {
                            entrada.update(cx, |estado, cx| estado.set_value(normal, window, cx));
                        }
                        cx.notify();
                    }
                },
            );
            self.fixas.push(s);
        }
    }

    /// Poe nos campos da tela o texto do formulario do Stripe (sem disparar `Change` de volta) e esvazia os de senha.
    pub(super) fn sincronizar_stripe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for c in CampoStripe::TODOS {
            let texto = self.form_stripe.dados.texto(c).to_string();
            if let Some(e) = self.entrada_stripe(c) {
                e.update(cx, |estado, cx| estado.set_value(texto, window, cx));
            }
        }
        for q in Qual::OS_DOIS {
            self.entradas_stripe
                .segredo(q)
                .update(cx, |estado, cx| estado.set_value("", window, cx));
        }
        self.resultado_stripe = None;
    }

    /// Le fora da tela se os dois estao guardados (nunca o valor).
    pub(super) fn atualizar_segredos_stripe(&mut self, efetiva: Config, cx: &mut Context<Self>) {
        let servicos = Arc::clone(&self.servicos);
        // leituras sobrepostas (salvar, guardar, apagar): so' a ultima pedida vale
        self.segredos_stripe.versao += 1;
        let versao = self.segredos_stripe.versao;
        cx.spawn(async move |this, cx| {
            let estados = cx
                .background_spawn(async move {
                    Qual::OS_DOIS.map(|q| (q, servicos.estado_do_segredo_stripe(&efetiva, q)))
                })
                .await;
            this.update(cx, |this, cx| {
                if this.segredos_stripe.versao != versao {
                    return;
                }
                for (q, e) in estados {
                    this.segredos_stripe.definir(q, e);
                }
                cx.notify();
            })
            // CALADO-OK: a janela fechou antes do fim; nao ha tela para mostrar o resultado
            .ok();
        })
        .detach();
    }

    /// A configuracao gravada, com as variaveis por cima: o emitente sob o qual o `rustnf serve` procura os segredos.
    /// Com o CNPJ/CPF do emitente mudado no formulario e ainda nao salvo, `Err` com a frase: guardar sob o documento
    /// velho (ou o novo) deixaria a tela e o servidor olhando para itens diferentes do cofre.
    fn config_do_stripe(&self) -> Result<Config, String> {
        let f = self.config_para_gravar();
        let s = &self.salvo;
        if (f.emitente.cnpj.trim(), f.emitente.cpf.trim())
            != (s.emitente.cnpj.trim(), s.emitente.cpf.trim())
        {
            return Err(
                "O CNPJ/CPF do emitente mudou e ainda não foi salvo: salve as configurações antes de mexer nos segredos do Stripe (eles ficam no cofre sob esse documento)."
                    .into(),
            );
        }
        Ok(self.servicos.efetiva(s))
    }

    /// A configuracao para guardar, apagar ou testar; `None` (com a frase na tela) se o emitente mudou sem salvar.
    fn config_ou_aviso(&mut self, cx: &mut Context<Self>) -> Option<Config> {
        match self.config_do_stripe() {
            Ok(c) => Some(c),
            Err(t) => {
                self.resultado_stripe = Some((Gravidade::Erro, t));
                cx.notify();
                None
            }
        }
    }

    /// "Guardar no cofre": confere o valor e o guarda; o campo e' esvaziado de qualquer jeito.
    pub(super) fn guardar_segredo_stripe(
        &mut self,
        q: Qual,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ocupado.stripe {
            return;
        }
        let texto = self.entradas_stripe.segredo(q).read(cx).value().to_string();
        let Some(config) = self.config_ou_aviso(cx) else {
            return;
        };
        let servicos = Arc::clone(&self.servicos);
        self.ocupado.stripe = true;
        self.resultado_stripe = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let segredo = Segredo::novo(texto);
            let r = cx
                .background_spawn(
                    async move { servicos.guardar_segredo_stripe(&config, q, &segredo) },
                )
                .await;
            this.update_in(cx, |this, window, cx| {
                this.ocupado.stripe = false;
                this.entradas_stripe
                    .segredo(q)
                    .update(cx, |e, cx| e.set_value("", window, cx));
                match r {
                    Ok(()) => {
                        this.resultado_stripe = Some((
                            Gravidade::Ok,
                            format!("{} guardado no cofre deste computador.", nome(q)),
                        ));
                        window.push_notification(
                            Notification::success("Guardado no cofre do Windows.").title(nome(q)),
                            cx,
                        );
                    }
                    Err(e) => this.resultado_stripe = Some((Gravidade::Erro, e.texto())),
                }
                let efetiva = this.servicos.efetiva(&this.salvo);
                this.atualizar_segredos_stripe(efetiva, cx);
                cx.notify();
            })
            // CALADO-OK: a janela fechou antes do fim; nao ha tela para mostrar o resultado
            .ok();
        })
        .detach();
    }

    /// "Apagar do cofre".
    pub(super) fn apagar_segredo_stripe(
        &mut self,
        q: Qual,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ocupado.stripe {
            return;
        }
        let Some(config) = self.config_ou_aviso(cx) else {
            return;
        };
        let servicos = Arc::clone(&self.servicos);
        self.ocupado.stripe = true;
        self.resultado_stripe = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let r = cx
                .background_spawn(async move { servicos.apagar_segredo_stripe(&config, q) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.ocupado.stripe = false;
                match r {
                    Ok(()) => {
                        this.resultado_stripe =
                            Some((Gravidade::Ok, format!("{} apagado do cofre.", nome(q))));
                        window.push_notification(
                            Notification::info("Apagado do cofre do Windows."),
                            cx,
                        );
                    }
                    Err(e) => this.resultado_stripe = Some((Gravidade::Erro, e.texto())),
                }
                let efetiva = this.servicos.efetiva(&this.salvo);
                this.atualizar_segredos_stripe(efetiva, cx);
                cx.notify();
            })
            // CALADO-OK: a janela fechou antes do fim; nao ha tela para mostrar o resultado
            .ok();
        })
        .detach();
    }

    /// "Testar a chave no Stripe": le uma sessao do Checkout com a chave do cofre, sem mudar nada no Stripe.
    pub(super) fn testar_stripe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ocupado.stripe {
            return;
        }
        let Some(config) = self.config_ou_aviso(cx) else {
            return;
        };
        let servicos = Arc::clone(&self.servicos);
        self.ocupado.stripe = true;
        self.resultado_stripe = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let c2 = config.clone();
            let s2 = Arc::clone(&servicos);
            let chave = cx
                .background_spawn(async move { s2.chave_stripe_para_testar(&c2) })
                .await;
            let resultado = match chave {
                Err(e) => (Gravidade::Erro, e.texto()),
                Ok(chave) => {
                    let modo = cofre::modo_da_chave(&chave);
                    let producao = config.sefin.ambiente.trim() == "producao";
                    let futuro = servicos.stripe().testar(chave, config.stripe.versao());
                    // a falha do proprio programa nao se passa por falta de internet: cada uma tem a sua frase
                    match fora::rede(futuro) {
                        Some(t) => match t.await {
                            Ok(r) => resultado_do_teste(r, modo, producao).para_tela(),
                            Err(_) => (
                                Gravidade::Erro,
                                "A conferência foi interrompida antes do fim: tente de novo."
                                    .to_string(),
                            ),
                        },
                        None => (
                            Gravidade::Erro,
                            "Não foi possível preparar a chamada de rede.".to_string(),
                        ),
                    }
                }
            };
            this.update_in(cx, |this, _, cx| {
                this.ocupado.stripe = false;
                this.resultado_stripe = Some(resultado);
                cx.notify();
            })
            // CALADO-OK: a janela fechou antes do fim; nao ha tela para mostrar o resultado
            .ok();
        })
        .detach();
    }
}

fn nome(q: Qual) -> &'static str {
    match q {
        Qual::Webhook => "Segredo do webhook",
        Qual::Chave => "Chave restrita",
    }
}
