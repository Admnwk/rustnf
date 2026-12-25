// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O esqueleto da janela: barra de titulo com o selo de ambiente, barra lateral, area de conteudo e barra de estado.

use gpui_kit::component::sidebar::{
    Sidebar, SidebarFooter, SidebarGroup, SidebarMenu, SidebarMenuItem,
};
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _, TitleBar,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, rgb, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Styled as _, Window,
};

use super::pecas::{cor_da, faixa, icone_da, Negrito as _};
use super::raiz::{Estado, Raiz, Tela};
use super::rolagem::{revelar, Passo};
use super::{
    DescartarConfiguracao, IrAoFim, IrAoTopo, IrParaConsultar, IrParaNotas, IrParaNovaNota,
    IrParaPrevia, PaginaAbaixo, PaginaAcima, RolarAbaixo, RolarAcima, SalvarConfiguracao,
};
use crate::modelo::ambiente::{
    Ambiente, CORES_DA_DEMONSTRACAO, SELO_DA_DEMONSTRACAO, SELO_NAO_OFICIAL,
};
use crate::modelo::certificado::Gravidade;
use crate::modelo::nfe_config::selo_do_ambiente_da_nfe;

/// O numero do selo do menu: ate 99, e depois "99+".
pub(super) fn texto_do_selo(n: usize) -> String {
    if n > 99 {
        "99+".to_string()
    } else {
        n.to_string()
    }
}

impl Raiz {
    /// O ambiente em vigor, para o selo.
    fn ambiente_do_selo(&self) -> Ambiente {
        self.info.as_ref().map_or_else(
            || Ambiente::de_config(&self.salvo.sefin.ambiente),
            |i| i.ambiente,
        )
    }

    /// O documento que esta na tela vai a um endereco que nao e' do governo? A NFC-e usa os enderecos da NF-e.
    pub(super) fn em_endereco_nao_oficial(&self) -> bool {
        let c = self.servicos.efetiva(&self.salvo);
        if self.mostrando_a_nfce() || self.mostrando_a_nfe() {
            c.nfe.endereco_nao_oficial().is_some()
        } else {
            c.sefin.endereco_nao_oficial().is_some()
        }
    }

    fn barra_de_titulo(&self) -> TitleBar {
        let ambiente = self.ambiente_do_selo();
        let (rotulo_do_selo, cores) = if self.servicos.demonstracao() {
            (SELO_DA_DEMONSTRACAO, CORES_DA_DEMONSTRACAO)
        } else if self.em_endereco_nao_oficial() {
            (SELO_NAO_OFICIAL, CORES_DA_DEMONSTRACAO)
        } else if self.mostrando_a_nfce() {
            // o cupom tem o ambiente dele: o selo mostra o do documento que esta na tela
            let a = self.ambiente_da_nfce_em_vigor();
            (selo_do_ambiente_da_nfe(a), a.cores())
        } else if self.mostrando_a_nfe() {
            // o selo mostra o ambiente do documento que esta na tela: o da NF-e e' outro campo
            let a = self.ambiente_da_nfe_em_vigor();
            (selo_do_ambiente_da_nfe(a), a.cores())
        } else {
            (ambiente.selo(), ambiente.cores())
        };
        TitleBar::new()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().text_sm().font_semibold().child("rustnf"))
                    .child(
                        div()
                            .text_xs()
                            .opacity(0.6)
                            .child("emissor de notas fiscais"),
                    ),
            )
            .child(
                div()
                    .id("selo-de-ambiente")
                    .mr_3()
                    .px_2p5()
                    .py_0p5()
                    .rounded_full()
                    .text_xs()
                    .font_semibold()
                    .bg(rgb(cores.fundo))
                    .text_color(rgb(cores.texto))
                    .child(rotulo_do_selo),
            )
    }

    fn lateral(&self, cx: &mut Context<Self>) -> Sidebar<SidebarGroup<SidebarMenu>> {
        let tela = self.tela;
        Sidebar::new("lateral")
            .w(px(224.))
            .collapsible(false)
            .child(
                SidebarGroup::new("Menu").child(
                    SidebarMenu::new()
                        .child(
                            SidebarMenuItem::new("Início")
                                .icon(IconName::LayoutDashboard)
                                .active(tela == Tela::Inicio)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ir_para(Tela::Inicio, cx);
                                })),
                        )
                        .child(
                            SidebarMenuItem::new("Nova nota")
                                .icon(IconName::FileText)
                                .active(tela == Tela::NovaNota)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ir_para(Tela::NovaNota, cx);
                                })),
                        )
                        .child(
                            SidebarMenuItem::new("Caixa")
                                .icon(IconName::Building2)
                                .active(tela == Tela::Caixa)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ir_para(Tela::Caixa, cx);
                                })),
                        )
                        .child(
                            SidebarMenuItem::new("Notas")
                                .icon(IconName::Inbox)
                                .active(tela == Tela::Notas)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ir_para(Tela::Notas, cx);
                                })),
                        )
                        .child(
                            SidebarMenuItem::new("Produtos")
                                .icon(IconName::BookOpen)
                                .active(tela == Tela::Produtos)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ir_para(Tela::Produtos, cx);
                                })),
                        )
                        .child(
                            SidebarMenuItem::new("Clientes e serviços")
                                .icon(IconName::User)
                                .active(tela == Tela::Cadastros)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ir_para(Tela::Cadastros, cx);
                                })),
                        )
                        .child(
                            SidebarMenuItem::new("Consultar")
                                .icon(IconName::Search)
                                .active(tela == Tela::Consultar)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ir_para(Tela::Consultar, cx);
                                })),
                        )
                        .child(self.item_dos_pedidos(cx))
                        .child(
                            SidebarMenuItem::new("Prévia")
                                .icon(IconName::ChartPie)
                                .active(tela == Tela::Previa)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ir_para(Tela::Previa, cx);
                                })),
                        )
                        .child(
                            SidebarMenuItem::new("Configurações")
                                .icon(IconName::Settings)
                                .active(tela == Tela::Configuracoes)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ir_para(Tela::Configuracoes, cx);
                                })),
                        ),
                ),
            )
            .footer(
                SidebarFooter::new().child(
                    div()
                        .text_xs()
                        .opacity(0.6)
                        .child(format!("Versão {}", env!("CARGO_PKG_VERSION"))),
                ),
            )
    }

    /// "Pedidos do assistente", com o numero dos que esperam a confirmacao.
    fn item_dos_pedidos(&self, cx: &mut Context<Self>) -> SidebarMenuItem {
        let n = self.pedidos_aguardando;
        let item = SidebarMenuItem::new("Pedidos")
            .icon(IconName::Bot)
            .active(self.tela == Tela::Pedidos)
            .on_click(cx.listener(|this, _, _, cx| {
                this.ir_para(Tela::Pedidos, cx);
            }));
        if n == 0 {
            return item;
        }
        item.suffix(move |_, cx| {
            let tema = cx.theme();
            div()
                .id("selo-de-pedidos")
                .px_1p5()
                .rounded_full()
                .text_xs()
                .font_semibold()
                .bg(tema.primary)
                .text_color(tema.primary_foreground)
                .child(texto_do_selo(n))
        })
    }

    fn barra_de_estado(&self, cx: &mut Context<Self>) -> StatusBar {
        let gravidade = self.cert.gravidade();
        let cor = cor_da(gravidade, cx);
        let tema = cx.theme();
        StatusBar::new()
            .left(
                h_flex()
                    .id("estado-do-certificado")
                    .gap_1p5()
                    .items_center()
                    .child(Icon::new(icone_da(gravidade)).small().text_color(cor))
                    .child(div().text_color(cor).child(self.cert.texto())),
            )
            .right(
                h_flex()
                    .gap_3()
                    .items_center()
                    .text_color(tema.muted_foreground)
                    .when(self.servicos.cofre_desligado(), |d| {
                        d.child(div().child("Cofre de senhas desligado"))
                    })
                    .when_some(self.info.as_ref(), |d, i| {
                        d.child(div().child(if i.nome.is_empty() {
                            "sem arquivo".to_string()
                        } else if i.novo {
                            format!("{} (novo)", i.nome)
                        } else {
                            i.nome.clone()
                        }))
                    }),
            )
    }

    fn conteudo(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match &self.estado {
            Estado::Carregando => v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .text_color(cx.theme().muted_foreground)
                .child(Icon::new(IconName::LoaderCircle).large())
                .child("Lendo a configuração...")
                .into_any_element(),
            Estado::Falha(texto) => {
                let texto = texto.clone();
                v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .p_8()
                    .child(
                        v_flex()
                            .max_w(px(560.))
                            .gap_3()
                            .child(div().text_xl().font_semibold().child("Não foi possível abrir a configuração"))
                            .child(faixa(Gravidade::Erro, texto, cx))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Corrija o arquivo (o mesmo que a linha de comando usa) ou abra o programa com --config <arquivo>."),
                            )
                            .child(
                                gpui_kit::component::button::Button::new("tentar-de-novo")
                                    .label("Tentar de novo")
                                    .outline()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.carregar(window, cx);
                                    })),
                            ),
                    )
                    .into_any_element()
            }
            Estado::Pronto => match self.tela {
                Tela::Inicio => self.tela_inicio(window, cx),
                Tela::NovaNota => self.tela_nova_nota(cx),
                Tela::Caixa => self.tela_caixa(cx),
                Tela::Notas => self.tela_notas(cx),
                Tela::Consultar => self.tela_consultar(cx),
                Tela::Produtos => self.produtos.clone().into_any_element(),
                Tela::Cadastros => self.cadastros.clone().into_any_element(),
                Tela::Previa => self.previa.clone().into_any_element(),
                Tela::Pedidos => self.pedidos.clone().into_any_element(),
                Tela::Configuracoes => self.tela_configuracoes(window, cx),
            },
        }
    }
}

impl Render for Raiz {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fundo = cx.theme().background;
        let texto = cx.theme().foreground;
        let titulo = self.barra_de_titulo();
        let lateral = self.lateral(cx);
        let conteudo = self.conteudo(window, cx);
        let rolagem = self.rolagem_da_tela(cx);
        let estado = self.barra_de_estado(cx);
        v_flex()
            .id("raiz")
            .key_context("Raiz")
            .size_full()
            .bg(fundo)
            .text_color(texto)
            .on_action(cx.listener(|this, _: &SalvarConfiguracao, window, cx| {
                if this.tela == Tela::Configuracoes {
                    this.salvar(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &DescartarConfiguracao, window, cx| {
                if this.tela == Tela::Configuracoes {
                    this.descartar(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &IrParaNovaNota, _, cx| {
                this.ir_para(Tela::NovaNota, cx);
            }))
            .on_action(cx.listener(|this, _: &IrParaNotas, _, cx| {
                this.ir_para(Tela::Notas, cx);
            }))
            .on_action(cx.listener(|this, _: &IrParaConsultar, _, cx| {
                this.ir_para(Tela::Consultar, cx);
            }))
            .on_action(cx.listener(|this, _: &IrParaPrevia, _, cx| {
                this.ir_para(Tela::Previa, cx);
            }))
            .on_action(cx.listener(|this, _: &RolarAcima, _, cx| {
                if !this.rolar_tela(Passo::LinhaAcima, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &RolarAbaixo, _, cx| {
                if !this.rolar_tela(Passo::LinhaAbaixo, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &PaginaAcima, _, cx| {
                if !this.rolar_tela(Passo::PaginaAcima, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &PaginaAbaixo, _, cx| {
                if !this.rolar_tela(Passo::PaginaAbaixo, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &IrAoTopo, _, cx| {
                if !this.rolar_tela(Passo::Topo, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &IrAoFim, _, cx| {
                if !this.rolar_tela(Passo::Fim, cx) {
                    cx.propagate();
                }
            }))
            .child(titulo)
            .child(h_flex().flex_1().min_h_0().child(lateral).child(
                div().flex_1().min_w_0().h_full().child(match rolagem {
                    // o campo que ganha o foco aparece na tela
                    Some(r) => revelar(&r, conteudo).into_any_element(),
                    None => conteudo,
                }),
            ))
            .child(estado)
    }
}
