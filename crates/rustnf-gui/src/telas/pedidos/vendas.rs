// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A aba "Vendas do Stripe": as vendas pagas no Stripe que nao viraram nota sozinhas (o que falta para a nota: o CPF ou
//! o CNPJ, o servico no cadastro, a moeda...). A pessoa corrige o que falta (e reenvia o aviso pelo painel do Stripe) ou emite a
//! nota pela Nova nota e marca "Ja resolvi", que tira a venda da lista com a linha no registro. A aba so' aparece com a
//! ponte do Stripe ligada ou com alguma venda esperando.

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, IconName, Sizable as _,
};
use gpui_kit::{
    div, AnyElement, AppContext as _, ClipboardItem, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Styled as _, TestSupportExt as _,
};

use super::TelaPedidos;
use crate::modelo::agente_pedidos::fuso_local;
use crate::modelo::certificado::Gravidade;
use crate::modelo::stripe_vendas::VendaPendente;
use crate::telas::lista_recebidas::lendo_a_pasta;
use crate::telas::notas::Carga;
use crate::telas::pecas::{estado_vazio, faixa};

/// O que a aba leu e o que esta acontecendo nela.
pub(in crate::telas) struct EstadoDasVendas {
    pub(in crate::telas) carga: Carga,
    pub(in crate::telas) lista: Vec<VendaPendente>,
    /// A chave da venda cujo "Ja resolvi" espera a confirmacao.
    pub(in crate::telas) confirmando: Option<String>,
    pub(in crate::telas) resolvendo: bool,
    /// O que o ultimo "Ja resolvi" respondeu.
    pub(in crate::telas) aviso: Option<(Gravidade, String)>,
    versao: u64,
}

impl Default for EstadoDasVendas {
    fn default() -> Self {
        Self {
            carga: Carga::Nova,
            lista: Vec::new(),
            confirmando: None,
            resolvendo: false,
            aviso: None,
            versao: 0,
        }
    }
}

impl TelaPedidos {
    /// A ponte do Stripe esta ligada, ou ha venda esperando: a aba aparece.
    pub(super) fn mostrar_vendas(&self) -> bool {
        self.config.stripe.modo().is_some() || !self.vendas.lista.is_empty()
    }

    /// Le as vendas pendentes da pasta, fora da tela.
    pub(super) fn carregar_vendas(&mut self, cx: &mut Context<Self>) {
        if !self.pronta {
            return;
        }
        if self.vendas.carga != Carga::Pronta {
            self.vendas.carga = Carga::Carregando;
        }
        self.vendas.versao += 1;
        let versao = self.vendas.versao;
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move { servicos.listar_pendencias_stripe(&config) })
                .await;
            this.update(cx, |this, cx| {
                if this.vendas.versao != versao {
                    return;
                }
                match r {
                    Ok(lista) => {
                        let fuso = fuso_local();
                        this.vendas.lista =
                            lista.iter().map(|p| VendaPendente::de(p, fuso)).collect();
                        this.vendas.carga = Carga::Pronta;
                        let ainda = this.vendas.confirmando.clone();
                        if ainda.is_some_and(|c| !this.vendas.lista.iter().any(|v| v.chave == c)) {
                            this.vendas.confirmando = None;
                        }
                    }
                    Err(e) => this.vendas.carga = Carga::Falha(e.texto()),
                }
                cx.notify();
            })
            // CALADO-OK: a janela fechou antes do fim; nao ha tela para mostrar a lista
            .ok();
        })
        .detach();
    }

    /// "Ja resolvi" confirmado: tira a venda da lista (com a linha no registro) e le a pasta de novo.
    fn resolver_venda(&mut self, chave: String, cx: &mut Context<Self>) {
        if self.vendas.resolvendo {
            return;
        }
        self.vendas.resolvendo = true;
        self.vendas.aviso = None;
        cx.notify();
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        cx.spawn(async move |this, cx| {
            let c2 = chave.clone();
            let r = cx
                .background_spawn(async move { servicos.resolver_pendencia_stripe(&config, &c2) })
                .await;
            this.update(cx, |this, cx| {
                this.vendas.resolvendo = false;
                this.vendas.confirmando = None;
                this.vendas.aviso = Some(match r {
                    Ok(true) => (
                        Gravidade::Ok,
                        "Venda tirada da lista. O registro guarda quem resolveu.".to_string(),
                    ),
                    Ok(false) => (
                        Gravidade::Aviso,
                        "Essa venda já não estava na lista (o aviso seguinte do Stripe pode tê-la resolvido)."
                            .to_string(),
                    ),
                    Err(e) => (Gravidade::Erro, e.texto()),
                });
                this.carregar_vendas(cx);
            })
            // CALADO-OK: a janela fechou antes do fim; a venda ja saiu (ou nao) da pasta, e a lista se le ao abrir
            .ok();
        })
        .detach();
    }
}

fn cartao(
    i: usize,
    v: &VendaPendente,
    t: &TelaPedidos,
    cx: &mut Context<TelaPedidos>,
) -> AnyElement {
    let tema = cx.theme();
    let (borda, muted) = (tema.border, tema.muted_foreground);
    let confirmando = t.vendas.confirmando.as_deref() == Some(v.chave.as_str());
    let resolvendo = t.vendas.resolvendo;
    let sessao = v.sessao.clone();
    let chave = v.chave.clone();
    let acoes = if confirmando {
        let chave = chave.clone();
        // a pergunta numa linha propria: em janela estreita os botoes nunca saem do cartao
        v_flex()
            .gap_2()
            .child(div().text_sm().child("Tirar da lista? Faça isso só depois de emitir a nota (ou se a venda não pede nota)."))
            .child(
                h_flex().gap_2().child(
                Button::new(SharedString::from(format!("venda-confirmar-{i}")))
                    .label("Tirar da lista")
                    .icon(IconName::Check)
                    .primary()
                    .small()
                    .loading(resolvendo)
                    .disabled(resolvendo)
                    .on_click(cx.listener(move |this, _, _, cx| this.resolver_venda(chave.clone(), cx))),
            )
            .child(
                Button::new(SharedString::from(format!("venda-cancelar-{i}")))
                    .label("Cancelar")
                    .outline()
                    .small()
                    .disabled(resolvendo)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.vendas.confirmando = None;
                        cx.notify();
                    })),
            ))
    } else {
        h_flex()
            .gap_2()
            .child(
                Button::new(SharedString::from(format!("venda-copiar-{i}")))
                    .label("Copiar o código da venda")
                    .icon(IconName::Copy)
                    .outline()
                    .small()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(sessao.clone()));
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("venda-resolvi-{i}")))
                    .label("Já resolvi")
                    .icon(IconName::CircleCheck)
                    .outline()
                    .small()
                    .disabled(resolvendo)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.vendas.confirmando = Some(chave.clone());
                        this.vendas.aviso = None;
                        cx.notify();
                    })),
            )
    };
    v_flex()
        .id(SharedString::from(format!("venda-{i}")))
        .test_support()
        .gap_2()
        .p_4()
        .rounded_md()
        .border_1()
        .border_color(borda)
        .child(
            h_flex()
                .gap_3()
                .items_center()
                .child(div().text_lg().child(v.valor.clone()))
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(format!("paga em {}", v.quando)),
                ),
        )
        .child(
            v_flex().gap_1().children(
                v.motivos
                    .iter()
                    .map(|m| div().text_sm().child(format!("• {m}"))),
            ),
        )
        .child(
            div()
                .text_xs()
                .text_color(muted)
                .child(format!("Código da venda no Stripe: {}", v.sessao)),
        )
        .child(acoes)
        .into_any_element()
}

/// O corpo da aba.
pub(super) fn corpo(t: &mut TelaPedidos, cx: &mut Context<TelaPedidos>) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let explicacao = div().text_sm().text_color(muted).child(
        "Vendas pagas no Stripe que não viraram nota sozinhas. Emita a nota pela Nova nota e marque \"Já resolvi\"; ou corrija o que falta (o cadastro do serviço, o serviço padrão em Configurações, Stripe) e, no painel do Stripe, reenvie o evento desta venda. Se foi falta de resposta, o Stripe repete o aviso sozinho por até 3 dias.",
    );
    let aviso = t
        .vendas
        .aviso
        .clone()
        .map(|(g, texto)| faixa(g, texto, cx).id("vendas-aviso").test_support());
    let lista = match t.vendas.carga.clone() {
        Carga::Nova | Carga::Carregando => lendo_a_pasta("vendas-carregando", cx),
        Carga::Falha(texto) => faixa(Gravidade::Erro, texto, cx)
            .id("vendas-com-erro")
            .into_any_element(),
        Carga::Pronta if t.vendas.lista.is_empty() => estado_vazio(
            IconName::Inbox,
            "Nenhuma venda esperando",
            "Toda venda paga no Stripe virou nota ou pedido para confirmar na aba Pedidos.",
            Vec::new(),
            cx,
        )
        .id("vendas-vazio")
        .test_support()
        .into_any_element(),
        Carga::Pronta => {
            let lista = t.vendas.lista.clone();
            v_flex()
                .gap_3()
                .children(lista.iter().enumerate().map(|(i, v)| cartao(i, v, t, cx)))
                .into_any_element()
        }
    };
    v_flex()
        .id("vendas-stripe")
        .gap_3()
        .child(explicacao)
        .children(aviso)
        .child(lista)
        .into_any_element()
}
