// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a tela dos cadastros mostra de cada lista: as abas, a barra de busca e a lista de clientes ou de servicos, com o
//! estado vazio que explica para que serve e oferece o primeiro cadastro.

use gpui_kit::component::button::{Button, ButtonVariants as _, Toggle, ToggleGroup};
use gpui_kit::component::input::Input;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, Styled as _, TestSupportExt as _,
};

use super::{Aba, Edicao, Leitura, TelaCadastros};
use crate::modelo::cadastro_linhas::{clientes, linha_do_cliente, linha_do_servico, servicos};
use crate::modelo::certificado::Gravidade;
use crate::telas::pecas::{faixa, Negrito as _};

/// Quantas linhas a lista desenha de uma vez; o resto aparece refinando a busca.
pub(in crate::telas) const LIMITE_DA_LISTA: usize = 100;

const ABAS: [(Aba, &str); 2] = [(Aba::Clientes, "Clientes"), (Aba::Servicos, "Serviços")];

impl TelaCadastros {
    /// As duas abas, cada uma com o que tem.
    pub(in crate::telas) fn abas(&self, cx: &mut Context<Self>) -> AnyElement {
        let atual = self.aba;
        let (nc, ns) = (self.total_de_clientes, self.total_de_servicos);
        ToggleGroup::new("cadastros-abas")
            .segmented()
            .single()
            .children(ABAS.iter().enumerate().map(|(i, (aba, rotulo))| {
                let n = if *aba == Aba::Clientes { nc } else { ns };
                Toggle::new(SharedString::from(format!("cadastros-aba-{i}")))
                    .label(format!("{rotulo} · {n}"))
                    .checked(atual == *aba)
            }))
            .on_click(cx.listener(|this, estados: &Vec<bool>, window, cx| {
                if let Some((aba, _)) = estados.iter().position(|e| *e).and_then(|i| ABAS.get(i)) {
                    this.escolher_aba(*aba, window, cx);
                }
            }))
            .into_any_element()
    }

    /// A busca e os botoes da aba.
    pub(in crate::telas) fn barra(&self, cx: &mut Context<Self>) -> AnyElement {
        let (id_novo, rotulo_novo) = match self.aba {
            Aba::Clientes => ("cadastros-novo-cliente", "Cliente novo"),
            Aba::Servicos => ("cadastros-novo-servico", "Serviço novo"),
        };
        let aba = self.aba;
        h_flex()
            .gap_2()
            .flex_wrap()
            .child(
                div()
                    .flex_1()
                    .min_w(gpui_kit::px(220.))
                    .child(Input::new(&self.busca).id("cadastros-busca")),
            )
            .child(
                Button::new(id_novo)
                    .label(rotulo_novo)
                    .icon(IconName::Plus)
                    .primary()
                    .on_click(cx.listener(move |this, _, window, cx| match aba {
                        Aba::Clientes => this.novo_cliente(window, cx),
                        Aba::Servicos => this.novo_servico(window, cx),
                    })),
            )
            .child(
                Button::new("cadastros-importar-exportar")
                    .label("Importar ou exportar")
                    .icon(IconName::FolderOpen)
                    .outline()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.alternar_arquivos(window, cx);
                    })),
            )
            .child(
                Button::new("cadastros-atualizar")
                    .label("Atualizar")
                    .icon(IconName::RefreshCw)
                    .ghost()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.aviso = None;
                        this.recarregar(cx);
                    })),
            )
            .into_any_element()
    }

    /// A lista da aba aberta: falha de leitura, estado vazio, busca sem resultado ou as linhas.
    pub(in crate::telas) fn lista(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        match &self.leitura {
            Leitura::Lendo => {
                return div()
                    .id("cadastros-lendo")
                    .text_sm()
                    .text_color(muted)
                    .child("Lendo os cadastros...")
                    .into_any_element();
            }
            Leitura::Falha(t) => {
                return faixa(Gravidade::Erro, t.clone(), cx)
                    .id("cadastros-falha")
                    .into_any_element();
            }
            Leitura::Pronta => {}
        }
        let (achados, total) = match self.aba {
            Aba::Clientes => (self.clientes.len(), self.total_de_clientes),
            Aba::Servicos => (self.servicos_achados.len(), self.total_de_servicos),
        };
        if total == 0 {
            return self.lista_vazia(cx);
        }
        if achados == 0 {
            return div()
                .id("cadastros-sem-resultado")
                .text_sm()
                .text_color(muted)
                .child(match self.aba {
                    Aba::Clientes => "Nenhum cliente combina com a busca.",
                    Aba::Servicos => "Nenhum serviço combina com a busca.",
                })
                .into_any_element();
        }
        let mostrados = achados.min(LIMITE_DA_LISTA);
        let mut linhas = v_flex().gap_2().id("cadastros-lista");
        match self.aba {
            Aba::Clientes => {
                for (i, c) in self.clientes.iter().take(mostrados).enumerate() {
                    linhas = linhas.child(self.linha_de_cliente(i, c, cx));
                }
            }
            Aba::Servicos => {
                for (i, s) in self.servicos_achados.iter().take(mostrados).enumerate() {
                    linhas = linhas.child(self.linha_de_servico(i, s, cx));
                }
            }
        }
        let quantos = match self.aba {
            Aba::Clientes => clientes(achados),
            Aba::Servicos => servicos(achados),
        };
        let rodape = if achados > mostrados {
            format!("Mostrando {mostrados} de {quantos}. Refine a busca para ver os outros.")
        } else {
            quantos
        };
        v_flex()
            .gap_2()
            .child(linhas)
            .child(
                div()
                    .id("cadastros-contagem")
                    .text_xs()
                    .text_color(muted)
                    .child(rodape),
            )
            .into_any_element()
    }

    /// O estado vazio: para que serve a aba e como comecar.
    fn lista_vazia(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let (titulo, texto, id_novo, rotulo_novo) = match self.aba {
            Aba::Clientes => (
                "Nenhum cliente guardado ainda",
                "Guarde quem volta sempre: na hora da nota você escolhe o cliente da lista, sem digitar o CPF ou o CNPJ, o nome e o endereço de novo. O assistente de IA também usa esta lista: basta dizer o apelido.",
                "cadastros-vazio-novo-cliente",
                "Cliente novo",
            ),
            Aba::Servicos => (
                "Nenhum serviço guardado ainda",
                "Guarde o que você presta com frequência: a descrição, o código de tributação e o valor. Na hora da nota você escolhe o serviço da lista. O assistente de IA também usa esta lista: basta dizer o código.",
                "cadastros-vazio-novo-servico",
                "Serviço novo",
            ),
        };
        let aba = self.aba;
        v_flex()
            .id("cadastros-vazio")
            .test_support()
            .gap_3()
            .items_start()
            .p_5()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(div().font_semibold().child(titulo))
            .child(div().text_sm().text_color(muted).child(texto))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new(id_novo)
                            .label(rotulo_novo)
                            .icon(IconName::Plus)
                            .primary()
                            .on_click(cx.listener(move |this, _, window, cx| match aba {
                                Aba::Clientes => this.novo_cliente(window, cx),
                                Aba::Servicos => this.novo_servico(window, cx),
                            })),
                    )
                    .child(
                        Button::new("cadastros-vazio-importar")
                            .label("Importar")
                            .icon(IconName::FolderOpen)
                            .outline()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.alternar_arquivos(window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn linha_de_cliente(
        &self,
        i: usize,
        c: &rustnf_app::cadastros::Cliente,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let l = linha_do_cliente(c);
        let (apelido, apelido_apagar) = (c.apelido.clone(), c.apelido.clone());
        let detalhe = [l.documento.clone(), l.local.clone(), l.email.clone()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let em_edicao = self.edicao == Edicao::EditarCliente(c.apelido.clone());
        h_flex()
            .id(SharedString::from(format!("cliente-linha-{i}")))
            .test_support()
            .gap_3()
            .items_center()
            .justify_between()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .when(em_edicao, |d| d.bg(cx.theme().accent))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_baseline()
                            .child(div().text_sm().font_semibold().child(l.apelido))
                            .child(div().text_sm().text_color(muted).child(l.nome)),
                    )
                    .child(div().text_xs().text_color(muted).child(detalhe)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new(SharedString::from(format!("cliente-editar-{i}")))
                            .label("Editar")
                            .outline()
                            .small()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.editar_cliente(&apelido, window, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("cliente-apagar-{i}")))
                            .label("Apagar")
                            .icon(IconName::Delete)
                            .ghost()
                            .small()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pedir_para_apagar_cliente(&apelido_apagar, window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn linha_de_servico(
        &self,
        i: usize,
        s: &rustnf_app::cadastros::Servico,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let l = linha_do_servico(s);
        let (codigo, codigo_apagar) = (s.codigo.clone(), s.codigo.clone());
        let detalhe = [format!("Código {}", l.ctribnac), l.valor.clone()]
            .into_iter()
            .filter(|t| !t.is_empty() && t != "Código ")
            .collect::<Vec<_>>()
            .join(" · ");
        let em_edicao = self.edicao == Edicao::EditarServico(s.codigo.clone());
        h_flex()
            .id(SharedString::from(format!("servico-linha-{i}")))
            .test_support()
            .gap_3()
            .items_center()
            .justify_between()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .when(em_edicao, |d| d.bg(cx.theme().accent))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(div().text_sm().font_semibold().child(l.codigo))
                    .child(div().text_sm().text_color(muted).child(l.descricao))
                    .child(div().text_xs().text_color(muted).child(detalhe)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new(SharedString::from(format!("servico-editar-{i}")))
                            .label("Editar")
                            .outline()
                            .small()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.editar_servico(&codigo, window, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("servico-apagar-{i}")))
                            .label("Apagar")
                            .icon(IconName::Delete)
                            .ghost()
                            .small()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pedir_para_apagar_servico(&codigo_apagar, window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }
}
