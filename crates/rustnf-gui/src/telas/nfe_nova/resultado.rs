// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O passo "Conferir e enviar" (o resumo em palavras, os erros e avisos com o que fazer, o ambiente em destaque, a marcacao
//! de producao, a verificacao da SEFAZ e a contingencia EPEC) e as telas de desfecho: autorizada, sem resposta, SEFAZ fora,
//! recusada, EPEC. Nada aqui chama a rede: so' desenha o estado e liga os botoes a `envio`.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, App, Context, Div, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _,
};

use super::envio::{MOTIVO_MAX, MOTIVO_MIN};
use super::passos::centrada;
use super::{Etapa, NovaNfe};
use crate::modelo::certificado::Gravidade;
use crate::modelo::chave::em_grupos;
use crate::modelo::mascara::{centavos_para_dinheiro, documento_para_resumo};
use crate::modelo::nfe_config::ResultadoSefaz;
use crate::modelo::nfe_emissao::{
    a_original_do_epec, aviso_de_pendentes_ao_enviar, depois_do_epec, por_que_nao_ha_epec,
    DesfechoNfeEmissao, JA_TEM_NOTA, OUTRO_CONTEUDO, O_QUE_E_EPEC, TEXTO_SEFAZ_FORA,
    TEXTO_SEM_RESPOSTA,
};
use crate::modelo::nfe_guia::DIAS_DA_PREVISAO;
use crate::modelo::nfe_nova::{PassoNfe, PendenciaNfe};
use crate::modelo::nfe_resultados::contagem;
use crate::telas::pecas::{
    bloco_do_guia, botao_de_perigo, cartao, cor_da, faixa, grupo, linha_de_resumo, Negrito as _,
};

impl NovaNfe {
    /// O que esta acontecendo enquanto envia.
    pub(super) fn cartao_enviando(&self, etapa: Etapa, cx: &mut Context<Self>) -> AnyElement {
        let texto = match etapa {
            Etapa::Certificado => "Abrindo o certificado...",
            Etapa::Enviando => "Enviando a nota para a SEFAZ. Não feche a janela.",
            Etapa::Epec => {
                "Registrando a contingência (EPEC) no Ambiente Nacional. Não feche a janela."
            }
            Etapa::Retomando => "Consultando a SEFAZ pela mesma chave...",
        };
        cartao(cx)
            .id("nfe-enviando")
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(IconName::LoaderCircle))
                    .child(div().text_sm().child(texto)),
            )
            .into_any_element()
    }

    /// O que a ultima retomada pediu das outras notas, uma faixa para cada.
    pub(super) fn pedidos_das_outras(&self, cx: &App) -> Vec<AnyElement> {
        (self.outras.iter())
            .map(|l| {
                faixa(
                    l.gravidade,
                    format!("Nota nº {}: {}", l.numero, l.texto),
                    cx,
                )
                .id("nfe-outra-da-retomada")
                .test_support()
                .into_any_element()
            })
            .collect()
    }

    /// O aviso da ultima tentativa que nao deu certo (recusa da SEFAZ, nada enviado, EPEC recusado).
    pub(super) fn faixa_da_rejeicao(
        &mut self,
        r: &DesfechoNfeEmissao,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let corpo: AnyElement = match r {
            DesfechoNfeEmissao::Rejeitada {
                cstat,
                motivo,
                o_que_fazer,
                guia,
                ..
            } => v_flex()
                .gap_1()
                .child(div().font_semibold().child("A SEFAZ recusou a nota"))
                .child(div().child(motivo.clone()))
                .when(!cstat.is_empty(), |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("Código {cstat}")),
                    )
                })
                .when_some(guia.as_ref(), |d, g| {
                    d.child(bloco_do_guia(g, cx).id("nfe-guia-da-rejeicao").pt_1())
                })
                .when(!o_que_fazer.is_empty(), |d| {
                    d.child(div().text_sm().child(o_que_fazer.clone()))
                })
                .into_any_element(),
            DesfechoNfeEmissao::Recusada { pendencias } => {
                let mut col = v_flex()
                    .gap_1()
                    .child(div().font_semibold().child("Nada foi enviado"));
                for p in pendencias {
                    col = col.child(self.linha_de_pendencia(p, cx));
                }
                col.into_any_element()
            }
            DesfechoNfeEmissao::EpecRecusado { texto } => v_flex()
                .gap_1()
                .child(
                    div()
                        .font_semibold()
                        .child("A contingência não foi registrada"),
                )
                .child(div().child(texto.clone()))
                .into_any_element(),
            DesfechoNfeEmissao::ConfiraNaLista { texto, .. } => v_flex()
                .gap_1()
                .child(div().font_semibold().child("Esta venda já foi enviada"))
                .child(div().child(texto.clone()))
                .into_any_element(),
            _ => div().into_any_element(),
        };
        // a venda que ja tem nota, ou que pode ter: a saida e' uma nota em branco, sem levar esta identidade
        let ja_tem_nota = match r {
            DesfechoNfeEmissao::ConfiraNaLista { .. } => true,
            DesfechoNfeEmissao::Recusada { pendencias } => {
                (pendencias.iter()).any(|p| p.mensagem.contains(JA_TEM_NOTA))
            }
            _ => false,
        };
        faixa(Gravidade::Erro, "", cx)
            .id("nfe-rejeicao")
            .child(div().flex_1().min_w_0().child(corpo))
            .when(ja_tem_nota && !self.resposta_da_outra, |f| {
                f.child(
                    Button::new("nfe-nota-em-branco")
                        .label("Começar nota em branco")
                        .ghost()
                        .small()
                        .disabled(self.travado())
                        .on_click(cx.listener(|this, _, window, cx| this.limpar(window, cx))),
                )
            })
            .child(
                Button::new("nfe-fechar-rejeicao")
                    .label("Entendi")
                    .ghost()
                    .small()
                    .disabled(self.travado())
                    .on_click(cx.listener(|this, _, _, cx| this.fechar_rejeicao(cx))),
            )
            .into_any_element()
    }

    /// Uma pendencia: o que esta errado, o que fazer e o botao que leva ao passo.
    fn linha_de_pendencia(&self, p: &PendenciaNfe, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let passo = p.passo;
        let travado = self.travado();
        h_flex()
            .gap_3()
            .items_start()
            .justify_between()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(div().text_sm().child(p.mensagem.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(p.como_resolver.clone()),
                    ),
            )
            .when(passo != self.passo || p.item.is_some(), |d| {
                d.child(
                    Button::new(SharedString::from(format!(
                        "nfe-ir-{}-{}",
                        passo.indice(),
                        p.mensagem.len()
                    )))
                    .label(format!("Ir para \"{}\"", passo.titulo()))
                    .outline()
                    .small()
                    .disabled(travado)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ir_para_o_passo(passo, window, cx);
                    })),
                )
            })
            .into_any_element()
    }

    // ---------------------------------------------------------------- passo 5: conferir e enviar

    /// O resumo da nota em palavras.
    fn resumo_da_nota(&self, cx: &mut Context<Self>) -> AnyElement {
        let d = &self.dados;
        let t = d.totais(&self.ctx);
        let destino = d
            .frase_do_destino(&self.ctx)
            .map_or_else(String::new, |x| format!(" · venda {x}"));
        let mut col = v_flex()
            .gap_2()
            .id("nfe-resumo")
            .child(grupo("Resumo", None, cx))
            .child(linha_de_resumo(
                "Cliente",
                format!(
                    "{} ({}){destino}",
                    d.nome.trim(),
                    documento_para_resumo(&d.documento_limpo())
                ),
                cx,
            ));
        for (i, it) in d.itens.iter().enumerate() {
            col = col.child(linha_de_resumo(
                if i == 0 { "Produtos" } else { "" },
                format!(
                    "{} x {} - {}: R$ {}",
                    it.quantidade.trim(),
                    it.unidade.trim(),
                    it.descricao.trim(),
                    it.liquido_centavos()
                        .map_or_else(|| "-".to_string(), centavos_para_dinheiro)
                ),
                cx,
            ));
        }
        col = col
            .child(linha_de_resumo("Recebeu", d.pagamento.rotulo(), cx))
            .child(linha_de_resumo("Entrega", d.entrega.rotulo(), cx))
            .child(linha_de_resumo(
                "Total",
                div()
                    .font_semibold()
                    .child(format!("R$ {}", centavos_para_dinheiro(t.total))),
                cx,
            ));
        for (nome, valor) in &self.conferencia.impostos {
            col = col.child(linha_de_resumo(nome, format!("R$ {valor}"), cx));
        }
        if self.conferencia.numero > 0 {
            col = col.child(linha_de_resumo(
                "Número",
                format!(
                    "nº {}, série {}",
                    self.conferencia.numero, self.conferencia.serie
                ),
                cx,
            ));
        }
        col.into_any_element()
    }

    /// A marcacao de producao: sem ela, o botao de enviar nao habilita e nenhuma chamada sai.
    fn marcacao_de_producao(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.exige_efeito_fiscal() {
            return None;
        }
        Some(
            Checkbox::new("nfe-entendo-efeito-fiscal")
                .label("Entendo que a nota tem efeito fiscal")
                .checked(self.entendo)
                .disabled(self.travado())
                .on_click(cx.listener(|this, marcou: &bool, _, cx| {
                    this.entendo = *marcou;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    /// A SEFAZ esta fora do ar? A pergunta, a resposta e, se a SEFAZ nao responde, a contingencia.
    fn bloco_da_sefaz(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let verificando = self.verificando;
        let status = self.status.clone();
        let mut col = v_flex()
            .id("nfe-bloco-da-sefaz")
            .gap_2()
            .child(grupo(
                "A SEFAZ está fora do ar?",
                Some("Só pergunta se o serviço responde; nada é emitido."),
                cx,
            ))
            .child(
                h_flex().child(
                    Button::new("nfe-verificar-sefaz")
                        .label(if verificando {
                            "Verificando..."
                        } else {
                            "Verificar a SEFAZ"
                        })
                        .icon(IconName::RefreshCw)
                        .outline()
                        .small()
                        .disabled(verificando || self.travado() || !self.pronta)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.verificar_a_sefaz(window, cx)),
                        ),
                ),
            );
        if let Some(s) = &status {
            let g = if s.ok() {
                Gravidade::Ok
            } else {
                Gravidade::Aviso
            };
            col = col.child(faixa(g, s.texto(), cx).id("nfe-resposta-da-sefaz"));
        }
        if self.epec_aberto
            && matches!(
                status,
                Some(ResultadoSefaz::Parado { .. } | ResultadoSefaz::SemResposta)
            )
        {
            col = col.child(self.cartao_da_contingencia(muted, cx));
        }
        col.into_any_element()
    }

    /// A contingencia EPEC: o que e', quando usar, o motivo e o botao.
    fn cartao_da_contingencia(
        &mut self,
        muted: gpui_kit::Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let n = self.texto_do_motivo(cx).chars().count();
        let pode = self.pode_epec(cx);
        let producao = self.exige_efeito_fiscal();
        let motivo = Input::new(&self.motivo).id("nfe-motivo-da-contingencia");
        let pendentes = self.pendentes;
        let mut c = v_flex()
            .id("nfe-contingencia")
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .child(div().font_semibold().child("Emitir em contingência (EPEC)"))
            .child(div().text_sm().child(O_QUE_E_EPEC))
            .child(div().text_xs().text_color(muted).child(
                "Use só quando a SEFAZ da sua UF está mesmo fora do ar. O motivo fica registrado na nota.",
            ));
        if pendentes > 0 {
            c = c.child(
                faixa(Gravidade::Aviso, por_que_nao_ha_epec(pendentes), cx)
                    .id("nfe-sem-epec-com-pendente"),
            );
        } else {
            c = c
                .child(motivo)
                .child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(format!("{n} de {MOTIVO_MIN} a {MOTIVO_MAX} letras.")),
                )
                .child(
                    h_flex().child(
                        Button::new("nfe-emitir-epec")
                            .label("Emitir em contingência (EPEC)")
                            .when(producao, |b| botao_de_perigo(b, cx))
                            .when(!producao, |b| b.primary())
                            .disabled(!pode)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.emitir_em_contingencia(window, cx);
                            })),
                    ),
                );
            if producao && !self.entendo {
                c = c.child(div().text_xs().text_color(muted).child(
                    "Em produção, marque \"Entendo que a nota tem efeito fiscal\" acima para habilitar o botão.",
                ));
            }
        }
        c.into_any_element()
    }

    /// O passo "Conferir e enviar".
    pub(super) fn passo_conferir(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ambiente = self.ambiente();
        let producao = self.exige_efeito_fiscal();
        let pode = self.pode_enviar();
        let conferindo = self.conferindo;
        let erros = self.conferencia.erros.clone();
        let avisos = self.conferencia.avisos.clone();
        let nao_conferiu = !conferindo && erros.is_empty() && self.conferencia.total.is_empty();
        let muted = cx.theme().muted_foreground;
        let mut col = v_flex().gap_4().child(self.resumo_da_nota(cx));
        if conferindo {
            col = col.child(
                h_flex()
                    .id("nfe-conferindo")
                    .gap_2()
                    .items_center()
                    .child(Icon::new(IconName::LoaderCircle))
                    .child(
                        div()
                            .text_sm()
                            .child("Conferindo a nota com as regras da SEFAZ..."),
                    ),
            );
        }
        if nao_conferiu {
            col = col.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().text_sm().child("A nota ainda não foi conferida."))
                    .child(
                        Button::new("nfe-conferir-de-novo")
                            .label("Conferir agora")
                            .outline()
                            .small()
                            .on_click(cx.listener(|this, _, window, cx| this.conferir(window, cx))),
                    ),
            );
        }
        if !erros.is_empty() {
            let mut lista =
                v_flex()
                    .gap_2()
                    .id("nfe-erros-da-conferencia")
                    .child(div().font_semibold().child(if erros.len() == 1 {
                        "Antes de enviar, falta resolver uma coisa".to_string()
                    } else {
                        format!("Antes de enviar, faltam {} coisas", erros.len())
                    }));
            for e in &erros {
                lista = lista.child(self.linha_de_pendencia(e, cx));
            }
            col = col
                .child(faixa(Gravidade::Erro, "", cx).child(div().flex_1().min_w_0().child(lista)));
        }
        if !avisos.is_empty() {
            let mut lista = v_flex().gap_1().id("nfe-avisos-da-conferencia").child(
                div().font_semibold().child(if avisos.len() == 1 {
                    "Um ponto de atenção (não impede o envio)".to_string()
                } else {
                    format!("{} pontos de atenção (não impedem o envio)", avisos.len())
                }),
            );
            for a in &avisos {
                lista = lista.child(div().text_sm().child(match a.item {
                    Some(i) => format!("Produto {}: {}", i + 1, a.texto),
                    None => a.texto.clone(),
                }));
            }
            col = col.child(
                faixa(Gravidade::Aviso, "", cx).child(div().flex_1().min_w_0().child(lista)),
            );
        }
        let previsao = self.conferencia.previsao.clone();
        if !previsao.is_empty() {
            let mut lista = v_flex().gap_1().id("nfe-previsao-da-conferencia").child(
                div().font_semibold().child(format!(
                    "Hoje a nota passa, mas uma regra que entra nos próximos {DIAS_DA_PREVISAO} dias vai recusá-la"
                )),
            );
            for p in &previsao {
                lista = lista.child(div().text_sm().child(p.clone()));
            }
            col = col.child(
                faixa(Gravidade::Aviso, "", cx).child(div().flex_1().min_w_0().child(lista)),
            );
        }
        let cores = ambiente.cores();
        col = col.child(
            h_flex()
                .id("nfe-ambiente-do-envio")
                .gap_3()
                .items_center()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .px_3()
                        .py_1()
                        .rounded_full()
                        .text_sm()
                        .font_semibold()
                        .bg(gpui_kit::rgb(cores.fundo))
                        .text_color(gpui_kit::rgb(cores.texto))
                        .child(crate::modelo::nfe_config::selo_do_ambiente_da_nfe(ambiente)),
                )
                .child(div().text_sm().child(if self.servicos.demonstracao_nfe() {
                    "Demonstração: nada é enviado de verdade."
                } else {
                    ambiente.efeito()
                })),
        );
        if let Some(m) = self.marcacao_de_producao(cx) {
            col = col.child(m);
        }
        // a nota que se corrige tambem esta na conta
        let outras = self
            .pendentes
            .saturating_sub(usize::from(self.dados.corrige.is_some()));
        if outras > 0 {
            col = col.child(
                faixa(Gravidade::Aviso, aviso_de_pendentes_ao_enviar(outras), cx)
                    .id("nfe-enviar-com-pendente"),
            );
        }
        col = col
            .child(
                h_flex().gap_2().items_center().child(
                    Button::new("nfe-enviar")
                        .label(if producao {
                            "Enviar a NF-e (vale de verdade)"
                        } else {
                            "Enviar a NF-e (teste)"
                        })
                        .icon(IconName::ArrowRight)
                        .when(producao, |b| botao_de_perigo(b, cx))
                        .when(!producao, |b| b.primary())
                        .disabled(!pode)
                        .on_click(cx.listener(|this, _, window, cx| this.enviar(window, cx))),
                ),
            )
            .when(producao && !self.entendo, |d| {
                d.child(div().text_xs().text_color(muted).child(
                    "Em produção o botão só habilita depois da marcação acima. Nada sai sem ela.",
                ))
            })
            .child(self.bloco_da_sefaz(cx));
        col.into_any_element()
    }

    // ---------------------------------------------------------------- desfechos

    fn titulo_de_desfecho(
        &self,
        icone: IconName,
        cor: gpui_kit::Hsla,
        titulo: String,
        cx: &mut Context<Self>,
    ) -> Div {
        let _ = cx;
        h_flex()
            .gap_3()
            .items_center()
            .child(Icon::new(icone).large().text_color(cor))
            .child(div().text_xl().font_semibold().child(titulo))
    }

    fn quadro_da_chave(&self, chave: &str, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let copiada = self.copiada;
        v_flex()
            .gap_1p5()
            .child(div().text_sm().text_color(muted).child("Chave de acesso"))
            .child(
                div()
                    .id("nfe-chave-de-acesso")
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().muted)
                    .text_sm()
                    .child(em_grupos(chave)),
            )
            .child(
                h_flex().child(
                    Button::new("nfe-copiar-chave")
                        .label(if copiada {
                            "Chave copiada"
                        } else {
                            "Copiar a chave"
                        })
                        .icon(if copiada {
                            IconName::Check
                        } else {
                            IconName::Copy
                        })
                        .outline()
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| this.copiar_chave(cx))),
                ),
            )
            .into_any_element()
    }

    fn botoes_de_desfecho(&self, nova: bool, retomar: bool, cx: &mut Context<Self>) -> AnyElement {
        let producao = self.exige_efeito_fiscal();
        let pode_retomar = !producao || self.entendo;
        h_flex()
            .gap_2()
            .flex_wrap()
            .when(retomar, |d| {
                d.child(
                    Button::new("nfe-retomar")
                        .label("Retomar agora")
                        .icon(IconName::RefreshCw)
                        .primary()
                        .disabled(!pode_retomar)
                        .on_click(cx.listener(|this, _, window, cx| this.retomar(window, cx))),
                )
            })
            .child(
                Button::new("nfe-ver-na-lista")
                    .label("Ver na lista de notas")
                    .icon(IconName::Inbox)
                    .when(nova, |b| b.outline())
                    .when(!nova && !retomar, |b| b.primary())
                    .when(!nova && retomar, |b| b.outline())
                    .on_click(cx.listener(|this, _, _, cx| this.ver_na_lista(cx))),
            )
            .when(self.pode_voltar_a_venda(), |d| {
                let outra_empresa = self
                    .config_que_espera
                    .as_ref()
                    .is_some_and(|(c, _)| crate::servicos::outra_empresa(&self.config, c));
                d.when(outra_empresa, |d| {
                    d.child(
                        div()
                            .id("nfe-venda-da-empresa-de-antes")
                            .test_support()
                            .text_sm()
                            .child("As Configurações mudaram depois deste envio: ao voltar, esta venda fica no rascunho da empresa de antes."),
                    )
                })
                .child(
                    Button::new("nfe-voltar-a-venda")
                        .label("Voltar a esta venda")
                        .icon(IconName::ArrowLeft)
                        .outline()
                        .on_click(cx.listener(|this, _, _, cx| this.voltar_a_venda(cx))),
                )
            })
            .when(nova, |d| {
                d.child(
                    Button::new("nfe-nova-nota-limpa")
                        .label("Nova NF-e")
                        .icon(IconName::Plus)
                        .primary()
                        .on_click(cx.listener(|this, _, window, cx| this.nova_nfe(window, cx))),
                )
            })
            .into_any_element()
    }

    /// A venda da nota sem resposta que nao pode esperar: a contingencia no lugar dela.
    fn contingencia_no_lugar(&mut self, numero: &str, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let n = self.texto_do_motivo(cx).chars().count();
        let pode = self.pode_epec_no_lugar(cx);
        let producao = self.exige_efeito_fiscal();
        v_flex()
            .id("nfe-contingencia-no-lugar")
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .child(div().font_semibold().child("A venda não pode esperar?"))
            .child(div().text_sm().child(format!(
                "Se a SEFAZ da sua UF continua fora do ar, esta venda pode sair em contingência (EPEC), com número novo. {}",
                a_original_do_epec(numero)
            )))
            .child(Input::new(&self.motivo).id("nfe-motivo-da-contingencia"))
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(format!("{n} de {MOTIVO_MIN} a {MOTIVO_MAX} letras.")),
            )
            .child(
                h_flex().child(
                    Button::new("nfe-epec-no-lugar")
                        .label("Emitir em contingência no lugar desta")
                        .when(producao, |b| botao_de_perigo(b, cx))
                        .when(!producao, |b| b.outline())
                        .disabled(!pode)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.emitir_em_contingencia(window, cx);
                        })),
                ),
            )
            .into_any_element()
    }

    /// A tela do desfecho: autorizada, sem resposta, SEFAZ fora, denegada, numero ja usado ou EPEC registrado.
    pub(super) fn tela_do_desfecho(
        &mut self,
        d: DesfechoNfeEmissao,
        titulo: Div,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tema = cx.theme();
        let (sucesso, muted) = (tema.success, tema.muted_foreground);
        let aviso = cor_da(Gravidade::Aviso, cx);
        let erro = cx.theme().danger;
        let producao = self.exige_efeito_fiscal();
        let marcacao = self.marcacao_de_producao(cx);
        let mut caixa = cartao(cx).id("nfe-desfecho").gap_4();
        let (nova, retomar) = (d.concluiu() || !d.deixa_pendente(), d.deixa_pendente());
        match &d {
            DesfechoNfeEmissao::Autorizada {
                chave,
                numero,
                serie,
                protocolo,
                guardada,
                recuperada,
                avisos,
            } => {
                caixa = caixa
                    .child(self.titulo_de_desfecho(
                        IconName::CircleCheck,
                        sucesso,
                        format!("NF-e nº {numero} autorizada"),
                        cx,
                    ))
                    .child(linha_de_resumo("Série", serie.clone(), cx))
                    .child(linha_de_resumo("Protocolo", protocolo.clone(), cx))
                    .child(self.quadro_da_chave(chave, cx));
                if *recuperada {
                    caixa = caixa.child(faixa(
                        Gravidade::Neutro,
                        "A resposta da SEFAZ se perdeu e a consulta achou a nota: é a mesma nota, sem duplicidade.",
                        cx,
                    ));
                }
                if *guardada {
                    caixa = caixa.child(faixa(
                        Gravidade::Ok,
                        "A nota está guardada na pasta de notas. O DANFE abre na lista de notas.",
                        cx,
                    ));
                } else if !avisos.iter().any(|a| a == OUTRO_CONTEUDO) {
                    caixa = caixa.child(faixa(
                        Gravidade::Aviso,
                        "A nota foi autorizada, mas não ficou guardada como autorizada na pasta. Consulte-a na lista de notas.",
                        cx,
                    ));
                }
                for a in avisos {
                    caixa = caixa.child(faixa(Gravidade::Aviso, a.clone(), cx));
                }
                if let Some(a) = self.aviso_dos_produtos.clone() {
                    caixa = caixa.child(faixa(Gravidade::Aviso, a, cx));
                }
                if let Some(n) = self.produtos_guardados.filter(|n| *n > 0) {
                    caixa = caixa.child(faixa(
                        Gravidade::Neutro,
                        format!(
                            "{} no cadastro de produtos.",
                            contagem(
                                n,
                                "produto entrou ou foi atualizado",
                                "produtos entraram ou foram atualizados"
                            )
                        ),
                        cx,
                    ));
                }
            }
            DesfechoNfeEmissao::EpecRegistrado {
                chave,
                numero,
                serie,
                protocolo,
                aviso: da_pasta,
                na_pasta,
            } => {
                caixa = caixa
                    .child(self.titulo_de_desfecho(
                        IconName::TriangleAlert,
                        aviso,
                        format!("NF-e nº {numero} em contingência (EPEC)"),
                        cx,
                    ))
                    .child(linha_de_resumo("Série", serie.clone(), cx))
                    .child(linha_de_resumo(
                        "Protocolo do EPEC",
                        if protocolo.is_empty() {
                            "não está na pasta de notas".to_string()
                        } else {
                            protocolo.clone()
                        },
                        cx,
                    ))
                    .child(self.quadro_da_chave(chave, cx))
                    .children(da_pasta.clone().map(|a| {
                        faixa(Gravidade::Aviso, a, cx)
                            .id("nfe-epec-fora-da-pasta")
                            .test_support()
                    }))
                    // sem a nota na pasta nao ha o que retomar: o aviso acima ja diz o que fazer
                    .children(na_pasta.then(|| {
                        faixa(Gravidade::Aviso, depois_do_epec(da_pasta.is_none()), cx)
                            .id("nfe-depois-do-epec")
                            .test_support()
                    }));
            }
            DesfechoNfeEmissao::SemResposta {
                chave,
                numero,
                serie,
                outra_nota,
            } => {
                caixa = caixa
                    .child(self.titulo_de_desfecho(
                        IconName::TriangleAlert,
                        aviso,
                        "Sem resposta da SEFAZ".to_string(),
                        cx,
                    ))
                    .child(div().text_sm().child(TEXTO_SEM_RESPOSTA))
                    .children(outra_nota.map(|t| div().text_sm().child(t)))
                    .child(linha_de_resumo(
                        "Nota",
                        format!("nº {numero}, série {serie}"),
                        cx,
                    ))
                    .child(self.quadro_da_chave(chave, cx));
            }
            DesfechoNfeEmissao::SefazFora {
                chave,
                numero,
                serie,
                motivo,
            } => {
                caixa = caixa
                    .child(self.titulo_de_desfecho(
                        IconName::TriangleAlert,
                        aviso,
                        "A SEFAZ está fora do ar".to_string(),
                        cx,
                    ))
                    .child(div().text_sm().child(motivo.clone()))
                    .child(div().text_sm().child(TEXTO_SEFAZ_FORA))
                    .child(linha_de_resumo(
                        "Nota",
                        format!("nº {numero}, série {serie}"),
                        cx,
                    ))
                    .child(self.quadro_da_chave(chave, cx));
            }
            DesfechoNfeEmissao::Denegada { motivo, guia } => {
                caixa = caixa
                    .child(self.titulo_de_desfecho(IconName::CircleAlert, erro, "A SEFAZ negou o uso da nota".to_string(), cx))
                    .child(div().text_sm().child(motivo.clone()))
                    // a orientacao do codigo diz de quem e' a irregularidade; sem ela, a frase geral
                    .child(match guia {
                        Some(g) => bloco_do_guia(g, cx).id("nfe-guia-da-denegacao").into_any_element(),
                        None => div().text_sm().child(
                            "O número foi gasto e esta nota não vale. Fale com o seu contador sobre a situação do cliente ou do emitente na SEFAZ e emita outra nota depois.",
                        ).into_any_element(),
                    });
            }
            DesfechoNfeEmissao::RecusaSemGravar {
                chave,
                numero,
                serie,
                texto,
            } => {
                caixa = caixa
                    .child(self.titulo_de_desfecho(
                        IconName::CircleAlert,
                        erro,
                        "A SEFAZ recusou, e a nota segue pendente".to_string(),
                        cx,
                    ))
                    .child(div().text_sm().child(texto.clone()))
                    .child(linha_de_resumo(
                        "Nota",
                        format!("nº {numero}, série {serie}"),
                        cx,
                    ))
                    .child(self.quadro_da_chave(chave, cx));
            }
            DesfechoNfeEmissao::ConfiraNaLista { texto, .. } => {
                caixa = caixa
                    .child(self.titulo_de_desfecho(
                        IconName::TriangleAlert,
                        aviso,
                        "Confira esta venda na lista de notas".to_string(),
                        cx,
                    ))
                    .child(
                        div()
                            .id("nfe-confira-na-lista")
                            .test_support()
                            .text_sm()
                            .child(texto.clone()),
                    );
            }
            DesfechoNfeEmissao::NumeroJaUsado { texto } => {
                caixa = caixa
                    .child(self.titulo_de_desfecho(
                        IconName::CircleAlert,
                        erro,
                        "O número já estava usado".to_string(),
                        cx,
                    ))
                    .child(div().text_sm().child(texto.clone()));
            }
            _ => {}
        }
        // o EPEC no lugar de outra nota, registrado ou ainda sem resposta: o que fazer com a primeira
        let ligada = (self.original.as_deref()).and_then(DesfechoNfeEmissao::substituivel);
        if let Some((_, numero)) = ligada.filter(|_| {
            retomar
                || matches!(
                    d,
                    DesfechoNfeEmissao::EpecRegistrado { .. }
                        | DesfechoNfeEmissao::Autorizada { .. }
                )
        }) {
            caixa = caixa.child(
                faixa(Gravidade::Aviso, a_original_do_epec(numero), cx)
                    .id("nfe-original-do-epec")
                    .test_support(),
            );
        }
        // resolvida esta, o que a mesma retomada pediu das outras (a trocada pelo EPEC, por exemplo) nao se perde
        if !retomar || self.retomada.is_none() {
            caixa = caixa.children(self.pedidos_das_outras(cx));
        }
        if let Some(t) = &self.nao_saiu {
            caixa = caixa.child(
                faixa(Gravidade::Erro, t.clone(), cx)
                    .id("nfe-nao-saiu")
                    .test_support(),
            );
        }
        if retomar {
            if let Some(r) = self.retomada.clone() {
                let g = r.gravidade;
                let mut col = v_flex()
                    .gap_1()
                    .id("nfe-resumo-da-retomada")
                    .child(div().child(r.texto.clone()));
                for l in &r.linhas {
                    col = col.child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("Nota nº {}: {}", l.numero, l.texto)),
                    );
                }
                caixa = caixa.child(faixa(g, "", cx).child(div().flex_1().min_w_0().child(col)));
            }
            if producao {
                caixa = caixa.children(marcacao);
            }
        }
        caixa = caixa.child(self.botoes_de_desfecho(nova, retomar, cx));
        if let Some((_, numero)) = d.substituivel().filter(|_| self.dados.corrige.is_none()) {
            caixa = caixa.child(self.contingencia_no_lugar(numero, cx));
        }
        let _: Option<PassoNfe> = None;
        div()
            .id("nfe-resultado")
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(680.))
                    .mx_auto()
                    .gap_5()
                    .px_6()
                    .py_8()
                    .child(centrada(titulo))
                    .child(caixa),
            )
            .into_any_element()
    }
}
