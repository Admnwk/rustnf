// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os dialogos da Nova nota: confirmar a emissao (com o ambiente em destaque), pedir a senha do certificado, limpar o
//! formulario e desistir de uma tentativa sem resposta. Esc fecha qualquer um.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, rgb, AppContext as _, Context, InteractiveElement as _, ParentElement as _,
    Styled as _, TestSupportExt as _, Window,
};

use super::{Fase, NovaNota};
use crate::modelo::ambiente::{CORES_DA_DEMONSTRACAO, SELO_DA_DEMONSTRACAO};
use crate::modelo::certificado::Gravidade;
use crate::modelo::mascara::documento_para_resumo;
use crate::modelo::pedido::PedidoCongelado;
use crate::modelo::previa::reais_ou_traco;
use crate::telas::pecas::{botao_de_perigo, faixa, linha_de_resumo, Negrito as _};
use crate::telas::senha::{DialogoSenha, EventoSenha};

/// O que a confirmacao mostra: tomador, servico, valor e valor liquido, e a DPS que vai ser usada.
struct ResumoDaConfirmacao {
    tomador: String,
    servico: String,
    valor: String,
    liquido: String,
    dps: String,
    competencia: String,
    iss: &'static str,
    /// A competencia nao e' do mes de hoje: o imposto vai para o mes dela.
    outro_mes: Option<String>,
}

/// O aviso da competencia fora do mes de hoje (`DD/MM/AAAA` as duas): o rascunho de ontem, ou a nota comecada antes da meia-noite
/// do ultimo dia do mes.
fn competencia_de_outro_mes(competencia: &str, hoje: &str) -> Option<String> {
    let mes = |d: &str| d.get(3..).map(str::to_owned);
    (mes(competencia)? != mes(hoje)?).then(|| {
        format!(
            "A competência é {competencia}, e hoje é {hoje}: o imposto desta nota vai para o mês da competência. Se o serviço é de hoje, volte e corrija a data."
        )
    })
}

impl NovaNota {
    fn resumo_da_confirmacao(&self) -> ResumoDaConfirmacao {
        let d = &self.dados;
        let tomador = if d.sem_tomador {
            "Sem tomador identificado".to_string()
        } else {
            format!(
                "{} ({})",
                d.tomador_nome.trim(),
                documento_para_resumo(&d.documento_do_tomador())
            )
        };
        let t = crate::modelo::previa::totais(d);
        let descricao: String = d.descricao.split_whitespace().collect::<Vec<_>>().join(" ");
        let curta: String = descricao.chars().take(90).collect();
        let servico = format!(
            "{} - {}{}",
            d.ctribnac,
            curta,
            if descricao.chars().count() > 90 {
                "..."
            } else {
                ""
            }
        );
        ResumoDaConfirmacao {
            tomador,
            servico,
            // o valor que a previa nao calculou aparece como "-" (antes R$ 0,00 na confirmacao da nota)
            valor: reais_ou_traco(t.servico),
            liquido: reais_ou_traco(t.liquido),
            competencia: d.competencia.clone(),
            iss: if d.retencao == 1 {
                "Não retido"
            } else {
                "Retido pelo tomador"
            },
            outro_mes: competencia_de_outro_mes(&d.competencia, &self.ctx.hoje()),
            dps: format!(
                "DPS nº {}, série {}",
                self.numero_provisorio,
                self.ctx.serie()
            ),
        }
    }

    /// O dialogo de confirmacao: ambiente em destaque (as cores do selo) e, em producao, a marcacao explicita.
    pub(in crate::telas) fn abrir_confirmacao(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let nova = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let n = nova.read(cx);
            let ambiente = n.ambiente();
            let cores = ambiente.cores();
            let demonstracao = n.servicos.demonstracao();
            let exige = n.exige_valor_fiscal();
            let marcado = n.valor_fiscal_entendido;
            let pode = n.pode_confirmar();
            let r = n.resumo_da_confirmacao();
            let igual = n.nota_igual.clone().flatten();
            let producao = exige;
            let nova_marcar = nova.clone();
            let nova_emitir = nova.clone();
            dialog
                .title("Confirmar a emissão")
                .w(px(540.))
                .child(
                    v_flex()
                        .gap_3()
                        .child(
                            h_flex().gap_2().items_center().child(
                                div()
                                    .id("selo-da-confirmacao")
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
                                    .id("aviso-de-demonstracao")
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
                        .child(div().text_sm().child(ambiente.efeito()))
                        .child(
                            v_flex()
                                .gap_2()
                                .p_3()
                                .rounded_md()
                                .border_1()
                                .border_color(cx.theme().border)
                                .child(linha_de_resumo("Tomador", r.tomador, cx))
                                .child(linha_de_resumo("Serviço", r.servico, cx))
                                .child(linha_de_resumo("Valor", r.valor, cx))
                                .child(linha_de_resumo("Valor líquido", r.liquido, cx))
                                .child(linha_de_resumo("Competência", r.competencia, cx))
                                .child(linha_de_resumo("ISS", r.iss.to_string(), cx))
                                .child(linha_de_resumo("Numeração", r.dps, cx)),
                        )
                        .when_some(r.outro_mes, |d, aviso| {
                            d.child(
                                faixa(Gravidade::Aviso, aviso, cx)
                                    .id("competencia-de-outro-mes")
                                    .test_support(),
                            )
                        })
                        .when_some(igual, |d, aviso| {
                            d.child(
                                faixa(Gravidade::Aviso, aviso, cx)
                                    .id("nota-igual")
                                    .test_support(),
                            )
                        })
                        .when(exige, |d| {
                            d.child(
                                Checkbox::new("entendo-valor-fiscal")
                                    .label("Entendo que esta nota tem valor fiscal")
                                    .checked(marcado)
                                    .on_click(move |marcou: &bool, window, cx| {
                                        nova_marcar.update(cx, |n, cx| {
                                            n.valor_fiscal_entendido = *marcou;
                                            cx.notify();
                                        });
                                        window.refresh();
                                    }),
                            )
                        }),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("cancelar-emissao")
                                .label("Cancelar")
                                .outline()
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("confirmar-emissao")
                                .label(if producao {
                                    "Emitir em produção"
                                } else {
                                    "Emitir nota"
                                })
                                .when(producao, |b| botao_de_perigo(b, cx))
                                .when(!producao, |b| b.primary())
                                .disabled(!pode)
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    nova_emitir.update(cx, |n, cx| n.confirmar_emissao(window, cx));
                                }),
                        ),
                )
        });
    }

    /// Pede a senha do certificado (veja `telas::senha`): ela vale so' para esta emissao, nao e' guardada e o campo e'
    /// esvaziado ao usar.
    pub(in crate::telas) fn pedir_senha(
        &mut self,
        tentativa: PedidoCongelado,
        erro: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let desligado = self.servicos.cofre_desligado();
        let dialogo = cx.new(|cx| DialogoSenha::new(desligado, erro, window, cx));
        self.sub_senha = Some(cx.subscribe_in(
            &dialogo,
            window,
            |this, dialogo, evento: &EventoSenha, window, cx| match evento {
                EventoSenha::Usada => {
                    let senha = dialogo.update(cx, |d, _| d.tomar());
                    this.sub_senha = None;
                    if let Some((_, tentativa)) = this.senha_pedida.take() {
                        this.iniciar_envio(Some(tentativa), senha, window, cx);
                    }
                }
                EventoSenha::Fechada => {
                    this.senha_pedida = None;
                    this.sub_senha = None;
                    // a troca de empresa que esperava vale agora
                    cx.notify();
                }
            },
        ));
        self.senha_pedida = Some((dialogo.clone(), tentativa));
        DialogoSenha::abrir(&dialogo, window, cx);
    }

    /// Pergunta antes de limpar o formulario.
    pub(in crate::telas) fn pedir_para_limpar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.travado() || self.dados.vazio(&self.ctx.hoje()) {
            return;
        }
        let nova = cx.entity();
        window.open_alert_dialog(cx, move |alerta, _, _| {
            let nova = nova.clone();
            alerta
                .title("Limpar o formulário?")
                .description("Tudo o que foi preenchido e o rascunho salvo serão apagados.")
                .confirm()
                .ok_text("Limpar")
                .cancel_text("Cancelar")
                .on_ok(move |_, window, cx| {
                    nova.update(cx, |n, cx| n.limpar(window, cx));
                    true
                })
        });
    }

    /// Pergunta antes de desistir de uma tentativa sem resposta, com o aviso de que a nota pode ter sido autorizada.
    pub(in crate::telas) fn pedir_para_desistir(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Fase::Pendente { tentativa, .. } = &self.fase else {
            return;
        };
        let aviso = crate::modelo::emissao::aviso_de_desistir(&tentativa.serie, tentativa.numero);
        let nova = cx.entity();
        window.open_alert_dialog(cx, move |alerta, _, _| {
            let nova = nova.clone();
            alerta
                .title("Desistir desta tentativa?")
                .description(aviso.clone())
                .confirm()
                .ok_text("Desistir")
                .cancel_text("Voltar")
                .on_ok(move |_, _, cx| {
                    nova.update(cx, |n, cx| n.desistir(cx));
                    true
                })
        });
    }
}

#[cfg(test)]
mod testes {
    use super::competencia_de_outro_mes;

    #[test]
    fn a_competencia_de_outro_mes_e_avisada() {
        assert!(competencia_de_outro_mes("31/12/2026", "01/01/2027").is_some());
        assert!(competencia_de_outro_mes("05/01/2026", "05/01/2027").is_some());
        assert!(competencia_de_outro_mes("02/01/2027", "31/01/2027").is_none());
        assert!(competencia_de_outro_mes("", "31/01/2027").is_none());
    }
}
