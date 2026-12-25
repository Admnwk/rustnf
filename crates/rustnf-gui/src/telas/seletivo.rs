// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O bloco "Imposto Seletivo" do produto, o mesmo na Nova NF-e e em Produtos: so' aparece no produto da lista oficial, e so'
//! pergunta o que a situacao escolhida pede. As regras sao de [`crate::modelo::nfe_seletivo`].

use std::rc::Rc;

use chrono::NaiveDate;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::form::v_form;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
};

use super::pecas::{campo, Negrito as _};
use crate::modelo::nfe_campos::CampoItem;
use crate::modelo::nfe_nova::ItemNfe;
use crate::modelo::nfe_seletivo::{
    excecoes, nome_da_situacao, perguntas, situacoes, situacoes_regulares, sujeito, Escolha,
    JA_TRIBUTADO, PRIMEIRA_VENDA,
};

/// O que a tela faz com a resposta clicada.
type AoEscolher = Rc<dyn Fn(Escolha, &mut App)>;

/// O que a tela entrega ao bloco.
pub(super) struct Bloco<'a> {
    /// O comeco dos ids dos controles.
    pub(super) id: String,
    pub(super) item: &'a ItemNfe,
    /// O dia da tabela.
    pub(super) dia: NaiveDate,
    /// Mostra todas as situacoes da tabela, e nao so' as duas comuns.
    pub(super) todas: bool,
    /// E' uma venda (pede a base e a quantidade) ou o cadastro.
    pub(super) venda: bool,
    pub(super) travado: bool,
    /// A conta, em uma linha.
    pub(super) conta: Option<String>,
    pub(super) escolher: AoEscolher,
}

impl Bloco<'_> {
    /// Uma lista de respostas, uma por linha: o nome oficial e' comprido e quebra a linha.
    fn lista(&self, nome: &str, respostas: Vec<(Escolha, String)>, cx: &App) -> AnyElement {
        let tema = cx.theme();
        v_flex()
            .id(SharedString::from(format!("{}-{nome}-grupo", self.id)))
            .gap_1()
            .children(respostas.into_iter().enumerate().map(|(k, (e, texto))| {
                let marcada = e.marcada(self.item);
                let escolher = Rc::clone(&self.escolher);
                div()
                    .id(SharedString::from(format!("{}-{nome}-{k}", self.id)))
                    .test_support()
                    .w_full()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(if marcada { tema.primary } else { tema.border })
                    .text_sm()
                    .when(marcada, |d| d.font_semibold())
                    .when(!self.travado, |d| {
                        d.cursor_pointer()
                            .on_click(move |_, _, cx| escolher(e.clone(), cx))
                    })
                    .child(texto)
            }))
            .into_any_element()
    }

    /// O bloco; `None` no produto que nao esta' na lista. `texto_do` da' o campo de digitar.
    pub(super) fn desenhar(
        self,
        texto_do: impl Fn(CampoItem) -> AnyElement,
        cx: &App,
    ) -> Option<AnyElement> {
        if !sujeito(self.item, self.dia) {
            return None;
        }
        let muted = cx.theme().muted_foreground;
        let s = &self.item.seletivo;
        let apoio = |t: String| div().text_xs().text_color(muted).child(t);
        let mut col = v_flex()
            .id(SharedString::from(self.id.clone()))
.test_support()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .child(div().text_sm().font_semibold().child("Imposto Seletivo"))
            .child(apoio(format!(
                "Este produto está na lista do Imposto Seletivo, que vale nas notas a partir de {}. O imposto se paga uma vez só, na primeira venda de quem fabrica ou importa.",
                self.dia_da_tabela()
            )));
        let exc = excecoes(self.item, self.dia);
        if !exc.is_empty() {
            let respostas = exc
                .into_iter()
                .map(|(c, t)| (Escolha::Excecao(c), t))
                .collect();
            col = col
                .child(div().text_sm().child("Qual é o produto na TIPI?"))
                .child(self.lista("excecao", respostas, cx));
        }
        let comuns = [
            ("revendo", JA_TRIBUTADO, "Compro pronto e revendo"),
            ("fabrico", PRIMEIRA_VENDA, "Fabrico ou importo"),
        ];
        col =
            col.child(div().text_sm().child("Nesta venda, a sua empresa..."))
                .child(h_flex().flex_wrap().gap_2().children(comuns.map(
                    |(id, codigo, rotulo)| {
                        let e = Escolha::Situacao(codigo.to_string());
                        let marcada = e.marcada(self.item);
                        let escolher = Rc::clone(&self.escolher);
                        Button::new(SharedString::from(format!("{}-{id}", self.id)))
                            .label(rotulo)
                            .small()
                            .when(marcada, |b| b.primary())
                            .when(!marcada, |b| b.outline())
                            .disabled(self.travado)
                            .on_click(move |_, _, cx| escolher(e.clone(), cx))
                    },
                )));
        match nome_da_situacao(&s.classe) {
            Some(nome) => {
                col = col.child(apoio(format!("Situação {}: {nome}", s.classe)));
            }
            None if !self.todas => {
                let onde = if self.venda {
                    "abra os Detalhes fiscais"
                } else {
                    "veja todas as situações"
                };
                col = col.child(apoio(format!(
                    "Exportação, suspensão, pequeno produtor e outros casos: {onde}."
                )));
            }
            None => {}
        }
        if self.todas {
            let respostas = situacoes(self.item, self.dia)
                .into_iter()
                .map(|(c, n)| (Escolha::Situacao(c.clone()), format!("{c}: {n}")))
                .collect();
            col = col
                .child(
                    div()
                        .text_sm()
                        .child("Todas as situações da tabela oficial (cClassTribIS)"),
                )
                .child(self.lista("situacao", respostas, cx));
        }
        let p = perguntas(self.item, self.dia);
        if p.regular {
            let respostas = situacoes_regulares(self.item, self.dia)
                .into_iter()
                .map(|(c, n)| (Escolha::Regular(c.clone()), format!("{c}: {n}")))
                .collect();
            col = col
                .child(div().text_sm().child("E como seria sem a suspensão?"))
                .child(self.lista("regular", respostas, cx));
        }
        let mut campos = Vec::new();
        let mut pergunta = |rotulo: String, ajuda: String, obrigatorio: bool, c: CampoItem| {
            campos.push(
                campo(rotulo, obrigatorio, Some(ajuda.into()), None, texto_do(c)).col_span(1),
            );
        };
        if p.teor {
            pergunta(
                "Teor alcoólico (%)".into(),
                "O do rótulo, com até 1 casa.".into(),
                true,
                CampoItem::SeletivoTeor,
            );
        }
        if p.aliquota {
            pergunta(
                "Alíquota do Imposto Seletivo (%)".into(),
                "A tabela oficial não traz a do veículo: digite a do modelo.".into(),
                true,
                CampoItem::SeletivoAliquota,
            );
        }
        if p.litros {
            pergunta(
                "Litros de álcool no ano anterior".into(),
                "Quanto álcool a empresa vendeu no ano anterior: a redução do pequeno produtor depende disso.".into(),
                true,
                CampoItem::SeletivoLitros,
            );
        }
        if let Some(unidade) = p.quantidade.filter(|_| self.venda) {
            pergunta(
                "Quantidade de vintenas".into(),
                format!("Quantas vintenas (20 cigarros; unidade {unidade} da tabela) a venda tem."),
                true,
                CampoItem::SeletivoQuantidade,
            );
        }
        if let Some((regra, automatica)) = p.base.filter(|_| self.venda) {
            pergunta(
                "Base do Imposto Seletivo (R$)".into(),
                regra.into(),
                !automatica,
                CampoItem::SeletivoBase,
            );
        }
        if !campos.is_empty() {
            col = col.child(v_form().columns(2).children(campos));
        }
        if let Some(c) = &self.conta {
            col = col.child(
                div()
                    .id(SharedString::from(format!("{}-conta", self.id)))
                    .test_support()
                    .text_sm()
                    .child(c.clone()),
            );
        }
        Some(col.into_any_element())
    }

    fn dia_da_tabela(&self) -> String {
        crate::modelo::nfe_seletivo::inicio_da_tabela()
            .unwrap_or(self.dia)
            .format("%d/%m/%Y")
            .to_string()
    }
}
