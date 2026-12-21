// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O registro de quem pediu o que, na janela: o mes (seletor) e as linhas, da mais nova para a mais antiga. So' leitura; o
//! arquivo nunca guarda CPF ou CNPJ inteiro e nada aqui o "desmascara".

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, IconName, Sizable as _,
};
use gpui_kit::{
    div, px, uniform_list, AnyElement, AppContext as _, Context, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, Styled as _, UniformListScrollHandle,
};

use super::{Aba, TelaPedidos};
use crate::modelo::agente_pedidos::fuso_local;
use crate::modelo::agente_registro::{linhas_do_registro, mes_por_extenso, LinhaDoRegistro};
use crate::modelo::certificado::Gravidade;
use crate::modelo::nfe_resultados::contagem;
use crate::telas::lista_recebidas::{cabecalho_de_colunas, lendo_a_pasta};
use crate::telas::notas::{Carga, ALTURA_DA_LINHA};
use crate::telas::pecas::{cor_da, estado_vazio, faixa};

/// Quantos meses o seletor mostra (do mais novo para o mais antigo).
const MESES_NO_SELETOR: usize = 6;

/// O que a aba Registro leu.
pub(in crate::telas) struct EstadoDoRegistro {
    pub(in crate::telas) carga: Carga,
    pub(in crate::telas) linhas: Vec<LinhaDoRegistro>,
    pub(in crate::telas) meses: Vec<String>,
    /// O mes mostrado, `AAAA-MM`.
    pub(in crate::telas) mes: String,
    rolagem: UniformListScrollHandle,
    versao: u64,
}

impl Default for EstadoDoRegistro {
    fn default() -> Self {
        Self {
            carga: Carga::Nova,
            linhas: Vec::new(),
            meses: Vec::new(),
            mes: String::new(),
            rolagem: UniformListScrollHandle::new(),
            versao: 0,
        }
    }
}

impl TelaPedidos {
    /// Troca de aba. O registro le o mes ao abrir; a lista le a pasta de novo.
    pub(super) fn escolher_aba(&mut self, aba: Aba, cx: &mut Context<Self>) {
        if self.aba == aba {
            return;
        }
        self.aba = aba;
        match aba {
            Aba::Registro => self.carregar_registro(None, cx),
            Aba::Pedidos => self.recarregar(cx),
            Aba::Vendas => self.carregar_vendas(cx),
        }
        cx.notify();
    }

    /// Le o registro do mes (`None`: o mais novo), fora da tela.
    pub(super) fn carregar_registro(&mut self, mes: Option<String>, cx: &mut Context<Self>) {
        if !self.pronta {
            return;
        }
        if self.registro.carga != Carga::Pronta {
            self.registro.carga = Carga::Carregando;
        }
        self.registro.versao += 1;
        let versao = self.registro.versao;
        cx.notify();
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    let meses = servicos.meses_do_registro(&config);
                    let mes = mes.or_else(|| meses.first().cloned());
                    servicos
                        .ler_registro(&config, mes.as_deref())
                        .map(|linhas| (meses, mes, linhas))
                })
                .await;
            this.update(cx, |this, cx| {
                if this.registro.versao != versao {
                    return;
                }
                match r {
                    Ok((meses, mes, linhas)) => {
                        this.registro.linhas = linhas_do_registro(&linhas, fuso_local());
                        this.registro.mes = mes.unwrap_or_default();
                        this.registro.meses = meses;
                        this.registro.carga = Carga::Pronta;
                    }
                    Err(e) => this.registro.carga = Carga::Falha(e.texto()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// O que a tela fez entrou no registro: com a aba aberta, ele se atualiza.
    pub(super) fn registro_mudou(&mut self, cx: &mut Context<Self>) {
        if self.aba == Aba::Registro && self.registro.carga == Carga::Pronta {
            let mes = (!self.registro.mes.is_empty()).then(|| self.registro.mes.clone());
            self.carregar_registro(mes, cx);
        }
    }
}

/// A aba Registro inteira.
pub(super) fn corpo(t: &mut TelaPedidos, cx: &mut Context<TelaPedidos>) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let carga = t.registro.carga.clone();
    let seletor = h_flex()
        .id("registro-meses")
        .gap_2()
        .items_center()
        .flex_wrap()
        .child(div().text_sm().text_color(muted).child("Mês:"))
        .children(
            t.registro
                .meses
                .iter()
                .take(MESES_NO_SELETOR)
                .enumerate()
                .map(|(i, m)| {
                    let mes = m.clone();
                    let atual = *m == t.registro.mes;
                    Button::new(SharedString::from(format!("registro-mes-{i}")))
                        .label(mes_por_extenso(m))
                        .small()
                        .when_atual(atual)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.carregar_registro(Some(mes.clone()), cx);
                        }))
                }),
        )
        .child(div().flex_1())
        .child(
            Button::new("registro-atualizar")
                .label("Atualizar")
                .icon(IconName::RefreshCw)
                .outline()
                .small()
                .disabled(matches!(carga, Carga::Carregando))
                .on_click(cx.listener(|this, _, _, cx| {
                    let mes = (!this.registro.mes.is_empty()).then(|| this.registro.mes.clone());
                    this.carregar_registro(mes, cx);
                })),
        );
    let lista = match carga {
        Carga::Nova | Carga::Carregando => lendo_a_pasta("registro-carregando", cx),
        Carga::Falha(texto) => faixa(Gravidade::Erro, texto, cx)
            .id("registro-com-erro")
            .into_any_element(),
        Carga::Pronta if t.registro.linhas.is_empty() => estado_vazio(
            IconName::Inbox,
            "Nada no registro deste mês",
            "O registro guarda quem pediu o quê: cada pedido do assistente, cada confirmação e cada recusa. Ele é só para ler.",
            Vec::new(),
            cx,
        )
        .id("registro-vazio")
        .into_any_element(),
        Carga::Pronta => {
            let total = t.registro.linhas.len();
            v_flex()
                .size_full()
                .child(cabecalho_de_colunas(
                    "registro-cabecalho",
                    &[
                        ("Quando", Some(LARGURA_QUANDO), false),
                        ("Por onde", Some(LARGURA_POR_ONDE), false),
                        ("Quem pediu", Some(LARGURA_QUEM), false),
                        ("O quê", None, false),
                        ("Valor", Some(LARGURA_VALOR), true),
                        ("Resultado", Some(LARGURA_RESULTADO), false),
                    ],
                    cx,
                ))
                .child(
                    div().flex_1().min_h_0().child(
                        uniform_list(
                            "registro-lista",
                            total,
                            cx.processor(|this, intervalo: Range<usize>, _, cx| {
                                intervalo
                                    .filter_map(|i| {
                                        this.registro.linhas.get(i).cloned().map(|l| linha(i, &l, cx))
                                    })
                                    .collect::<Vec<AnyElement>>()
                            }),
                        )
                        .track_scroll(&t.registro.rolagem)
                        .size_full(),
                    ),
                )
                .into_any_element()
        }
    };
    let contagem_do_mes = match (&t.registro.carga, t.registro.linhas.len()) {
        (Carga::Pronta, n) => format!(
            "{} em {}.",
            contagem(n, "linha", "linhas"),
            mes_por_extenso(&t.registro.mes)
        ),
        _ => String::new(),
    };
    v_flex()
        .gap_3()
        .child(
            div()
                .text_sm()
                .text_color(muted)
                .child("Quem pediu o quê, por onde e com que resultado. Só leitura. O nome de quem pediu é o que ele declarou: ninguém o confere."),
        )
        .child(seletor)
        .child(div().id("registro-contagem").text_xs().text_color(muted).child(contagem_do_mes))
        .child(div().flex_1().flex_shrink_0().min_h(px(360.)).child(lista))
        .into_any_element()
}

const LARGURA_QUANDO: f32 = 100.0;
const LARGURA_POR_ONDE: f32 = 140.0;
const LARGURA_QUEM: f32 = 130.0;
const LARGURA_VALOR: f32 = 84.0;
const LARGURA_RESULTADO: f32 = 150.0;

fn linha(i: usize, l: &LinhaDoRegistro, cx: &mut Context<TelaPedidos>) -> AnyElement {
    let tema = cx.theme();
    let (borda, muted) = (tema.border, tema.muted_foreground);
    let cor = cor_da(l.gravidade, cx);
    div()
        .flex()
        .flex_row()
        .items_center()
        .id(SharedString::from(format!("registro-linha-{i}")))
        .h(px(ALTURA_DA_LINHA))
        .w_full()
        .px_3()
        .gap_3()
        .border_b_1()
        .border_color(borda)
        .child(
            div()
                .w(px(LARGURA_QUANDO))
                .flex_shrink_0()
                .text_sm()
                .whitespace_nowrap()
                .child(l.quando.clone()),
        )
        .child(
            div()
                .w(px(LARGURA_POR_ONDE))
                .flex_shrink_0()
                .text_sm()
                .truncate()
                .child(l.por_onde.clone()),
        )
        .child(
            div()
                .w(px(LARGURA_QUEM))
                .flex_shrink_0()
                .text_sm()
                .truncate()
                .child(l.quem.clone()),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().truncate().child(l.o_que.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .truncate()
                        .child(l.alvo.clone()),
                ),
        )
        .child(
            div()
                .w(px(LARGURA_VALOR))
                .flex_shrink_0()
                .text_sm()
                .text_right()
                .child(l.valor.clone()),
        )
        .child(
            div()
                .w(px(LARGURA_RESULTADO))
                .flex_shrink_0()
                .text_sm()
                .truncate()
                .text_color(cor)
                .child(l.resultado.clone()),
        )
        .into_any_element()
}

/// Marca o botao do mes mostrado.
trait Marcar {
    fn when_atual(self, atual: bool) -> Self;
}

impl Marcar for Button {
    fn when_atual(self, atual: bool) -> Self {
        if atual {
            self.primary()
        } else {
            self.outline()
        }
    }
}
