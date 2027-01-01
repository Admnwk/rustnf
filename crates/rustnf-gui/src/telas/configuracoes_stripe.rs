// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A secao "Stripe" das Configuracoes: o modo da ponte (desligada, aguardar a confirmacao, emitir na hora), o servico
//! padrao e o campo do CPF/CNPJ no Checkout (gravam pelo mesmo Salvar das outras secoes), os dois segredos (campos de
//! senha que gravam no cofre; a tela so' diz "guardado" ou "nao guardado"), o "Testar" da chave e o que fazer no painel
//! do Stripe. Quem recebe o aviso do Stripe e' o `rustnf serve`: a janela so' configura.

use gpui_kit::component::button::{Button, ButtonVariants as _, Toggle, ToggleGroup};
use gpui_kit::component::form::{v_form, Field};
use gpui_kit::component::input::Input;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, IconName};
use gpui_kit::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, Styled as _, TestSupportExt as _,
};
use rustnf_app::stripe::cofre::Qual;

use super::pecas::{campo, faixa};
use super::raiz::Raiz;
use crate::modelo::certificado::Gravidade;
use crate::modelo::stripe_config::{CampoStripe, EstadoSegredo, ModoPonte, MODOS};

/// A cor da faixa do estado de um segredo.
fn gravidade_do(estado: EstadoSegredo) -> Gravidade {
    match estado {
        EstadoSegredo::Guardado => Gravidade::Ok,
        EstadoSegredo::NaoGuardado | EstadoSegredo::SemDocumento | EstadoSegredo::Verificando => {
            Gravidade::Aviso
        }
        EstadoSegredo::SemCofre | EstadoSegredo::CofreFora => Gravidade::Erro,
    }
}

/// O id de cada segredo na tela.
fn id(q: Qual) -> &'static str {
    match q {
        Qual::Webhook => "webhook",
        Qual::Chave => "chave",
    }
}

impl Raiz {
    fn campo_stripe(
        &self,
        c: CampoStripe,
        rotulo: &'static str,
        ajuda: &'static str,
        id: &'static str,
    ) -> Field {
        let erro = self.form_stripe.erros().remove(&c);
        let controle = match self.entrada_stripe(c) {
            Some(e) => Input::new(e).id(id).into_any_element(),
            None => div().into_any_element(),
        };
        campo(
            rotulo,
            false,
            Some(SharedString::from(ajuda)),
            erro,
            controle,
        )
    }

    fn secao_stripe_modo(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let modo = self.form_stripe.dados.modo;
        let modos = ToggleGroup::new("stripe-modo")
            .segmented()
            .single()
            .children(MODOS.iter().enumerate().map(|(i, (m, r))| {
                Toggle::new(SharedString::from(format!("stripe-modo-{i}")))
                    .label(*r)
                    .checked(modo == *m)
            }))
            .on_click(cx.listener(|this, estados: &Vec<bool>, _, cx| {
                if let Some((m, _)) = estados.iter().position(|e| *e).and_then(|i| MODOS.get(i)) {
                    this.form_stripe.dados.modo = *m;
                }
                cx.notify();
            }));
        let faixa_do_modo = match modo {
            ModoPonte::Desligada => faixa(
                Gravidade::Aviso,
                "Desligada: o servidor não recebe o aviso do Stripe, mesmo com os segredos guardados.",
                cx,
            ),
            ModoPonte::Aguardar => faixa(
                Gravidade::Ok,
                "Cada venda paga vira um pedido em Pedidos, que só sai como nota quando alguém confirma.",
                cx,
            ),
            ModoPonte::Emitir => faixa(
                Gravidade::Aviso,
                "A nota sai na hora, sem ninguém conferir, dentro dos limites do dia do arquivo de configuração. Comece por \"Aguardar a confirmação\".",
                cx,
            ),
        };
        v_flex()
            .gap_3()
            .child(self.titulo_do_grupo(
                "Venda paga no Stripe vira NFS-e",
                Some("Quando o Stripe avisa que um pagamento do Checkout foi aprovado, o servidor do rustnf monta a NFS-e com o CPF ou CNPJ, o nome e o valor pago."),
                cx,
            ))
            .child(
                v_form()
                    .columns(2)
                    .child(campo("O que fazer com a venda paga", true, None, None, modos).col_span(2))
                    .child(self.campo_stripe(
                        CampoStripe::ServicoPadrao,
                        "Serviço padrão",
                        "O código do serviço no cadastro de serviços, quando o preço no Stripe não diz (metadata rustnf_servico).",
                        "stripe-servico-padrao",
                    ))
                    .child(self.campo_stripe(
                        CampoStripe::CampoDocumento,
                        "Campo do CPF/CNPJ no Checkout",
                        "A chave do campo personalizado do Checkout com o CPF ou CNPJ. Vazio: cpfcnpj.",
                        "stripe-campo-documento",
                    )),
            )
            .child(faixa_do_modo.id("stripe-faixa-do-modo"))
            .into_any_element()
    }

    fn linha_do_segredo(
        &mut self,
        q: Qual,
        com_estado: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let estado = self.segredos_stripe.de(q);
        let ocupado = self.ocupado.stripe;
        let sem_cofre = estado == EstadoSegredo::SemCofre;
        let (rotulo, ajuda) = match q {
            Qual::Webhook => (
                "Segredo do webhook (whsec_...)",
                "No painel do Stripe: Desenvolvedores, Webhooks, o endpoint do rustnf, \"Segredo de assinatura\".",
            ),
            Qual::Chave => (
                "Chave restrita (rk_...)",
                "No painel do Stripe: Desenvolvedores, Chaves de API, \"Criar chave restrita\", só com leitura de Checkout Sessions e de Products. A chave secreta (sk_...) é recusada.",
            ),
        };
        let entrada = self.entradas_stripe.segredo(q).clone();
        let muted = cx.theme().muted_foreground;
        v_flex()
            .gap_2()
            .children(com_estado.then(|| {
                faixa(gravidade_do(estado), estado.texto(q), cx)
                    .id(SharedString::from(format!("stripe-estado-{}", id(q))))
                    .test_support()
            }))
            .child(
                h_flex()
                    .gap_2()
                    .items_end()
                    // min_w_0: o campo encolhe e os botoes ficam sempre ao lado da entrada, dentro da janela
                    .child(
                        div().flex_1().min_w_0().child(campo(
                            rotulo,
                            false,
                            None,
                            None,
                            Input::new(&entrada)
                                .id(SharedString::from(format!("stripe-{}", id(q))))
                                .disabled(sem_cofre),
                        )),
                    )
                    .child(
                        Button::new(SharedString::from(format!("stripe-guardar-{}", id(q))))
                            .label("Guardar no cofre")
                            .icon(IconName::Check)
                            .primary()
                            .loading(ocupado)
                            .disabled(ocupado || sem_cofre)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.guardar_segredo_stripe(q, window, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("stripe-apagar-{}", id(q))))
                            .label("Apagar")
                            .icon(IconName::Delete)
                            .outline()
                            .disabled(ocupado || estado != EstadoSegredo::Guardado)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.confirmar_e_apagar(
                                    "Apagar este segredo do Stripe?",
                                    "O painel do Stripe não mostra a mesma chave de novo: para voltar a usar, você terá de criar outra lá.".into(),
                                    move |r, window, cx| r.apagar_segredo_stripe(q, window, cx),
                                    window,
                                    cx,
                                );
                            })),
                    ),
            )
            // a ajuda embaixo da linha inteira: os botoes ficam alinhados com o campo, nao com o texto
            .child(div().text_xs().text_color(muted).child(ajuda))
            .into_any_element()
    }

    fn secao_stripe_segredos(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ocupado = self.ocupado.stripe;
        let chave_guardada = self.segredos_stripe.de(Qual::Chave) == EstadoSegredo::Guardado;
        let resultado = self.resultado_stripe.clone();
        // cofre desligado ou fora, sem documento, conferindo: a mesma frase vale para os dois e aparece uma vez so'
        let (w, c) = (
            self.segredos_stripe.de(Qual::Webhook),
            self.segredos_stripe.de(Qual::Chave),
        );
        let comum = (w == c && !matches!(w, EstadoSegredo::Guardado | EstadoSegredo::NaoGuardado))
            .then_some(w);
        let webhook = self.linha_do_segredo(Qual::Webhook, comum.is_none(), cx);
        let chave = self.linha_do_segredo(Qual::Chave, comum.is_none(), cx);
        v_flex()
            .gap_3()
            .child(self.titulo_do_grupo(
                "Os dois segredos do Stripe",
                Some("Ficam no cofre de senhas do Windows deste computador, para este emitente: nunca aparecem na tela nem vão ao arquivo de configuração."),
                cx,
            ))
            .children(comum.map(|e| {
                faixa(gravidade_do(e), e.texto(Qual::Webhook), cx).id("stripe-estado-comum")
                    .test_support()
            }))
            .child(webhook)
            .child(chave)
            .child(
                h_flex().gap_2().child(
                    Button::new("stripe-testar")
                        .label("Testar a chave no Stripe")
                        .icon(IconName::Globe)
                        .outline()
                        .loading(ocupado)
                        .disabled(ocupado || !chave_guardada)
                        .on_click(cx.listener(|this, _, window, cx| this.testar_stripe(window, cx))),
                ),
            )
            .children(resultado.map(|(g, t)| faixa(g, t, cx).id("stripe-resultado")))
            .into_any_element()
    }

    fn secao_stripe_como_ligar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let passo = |t: &'static str| div().text_sm().child(t);
        v_flex()
            .gap_2()
            .child(self.titulo_do_grupo("Para ligar", None, cx))
            .child(passo("1. No Stripe, crie o endpoint do webhook com o endereço público do seu servidor terminado em /webhooks/stripe e marque os eventos checkout.session.completed e checkout.session.async_payment_succeeded."))
            .child(passo("2. No Checkout, crie o campo personalizado obrigatório cpfcnpj para o CPF ou CNPJ de quem compra, e ligue a coleta do endereço de cobrança (traz o nome)."))
            .child(passo("3. Guarde os dois segredos acima e salve as configurações."))
            .child(passo("4. Neste computador, com este mesmo usuário do Windows, rode o servidor: rustnf serve --permitir-emissao --token-env <variável com o token de emitir>. Ele lê os segredos do cofre. O servidor escuta só neste computador; para o Stripe chegar até ele, use um proxy com HTTPS ou um túnel."))
            .child(
                div().text_xs().text_color(muted).child(
                    "A chave e o webhook são da mesma conta e do mesmo modo do Stripe (teste ou produção). O pagamento de teste nunca vira nota de produção.",
                ),
            )
            .into_any_element()
    }

    /// A secao Stripe das Configuracoes.
    pub(super) fn secao_stripe(&mut self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .id("stripe-configuracoes")
            .gap_6()
            .child(self.secao_stripe_modo(cx))
            .child(self.secao_stripe_segredos(cx))
            .child(self.secao_stripe_como_ligar(cx))
            .into_any_element()
    }
}
