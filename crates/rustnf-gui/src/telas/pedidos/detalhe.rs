// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O detalhe de um pedido: a previa que a aplicacao montou (o ambiente em destaque primeiro), Confirmar e Recusar, o que a
//! confirmacao esta fazendo ou como terminou e o que se sabe de quem pediu e de quem decidiu.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, rgb, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, TestSupportExt as _,
};
use rustnf_app::aguardando::Estado;

use super::{Etapa, Fase, TelaPedidos};
use crate::modelo::agente_desfecho::DesfechoDoPedido;
use crate::modelo::agente_detalhe::{Bloco, DetalheDoPedido};
use crate::modelo::ambiente::Ambiente;
use crate::modelo::certificado::Gravidade;
use crate::modelo::chave::em_grupos;
use crate::telas::lista_recebidas::painel_do_detalhe;
use crate::telas::pecas::{
    botao_de_perigo, cor_da, faixa, linha_de_resumo, selo_de, titulo_do_bloco, Negrito as _,
};

/// O painel do detalhe: ao lado da lista ou, em janela estreita, como pagina.
pub(super) fn painel(
    t: &mut TelaPedidos,
    ao_lado: bool,
    cx: &mut Context<TelaPedidos>,
) -> AnyElement {
    let corpo = corpo(t, cx);
    let voltar = Button::new("pedidos-voltar-a-lista")
        .label("Voltar à lista")
        .icon(IconName::ChevronLeft)
        .outline()
        .small()
        .on_click(cx.listener(|this, _, _, cx| {
            this.detalhe_aberto = false;
            cx.notify();
        }));
    painel_do_detalhe("pedidos-painel-do-detalhe", ao_lado, corpo, voltar, cx)
}

fn sem_escolha(cx: &gpui_kit::App) -> AnyElement {
    div()
        .id("pedidos-sem-escolha")
        .test_support()
        .p_4()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child("Escolha um pedido na lista para ver o que o assistente pediu.")
        .into_any_element()
}

fn corpo(t: &mut TelaPedidos, cx: &mut Context<TelaPedidos>) -> AnyElement {
    let Some(d) = t.detalhe.clone() else {
        return sem_escolha(cx);
    };
    let Some((estado, abandonado)) = t
        .pedido_escolhido()
        .map(|a| (a.estado, a.abandonado(chrono::Utc::now())))
    else {
        return sem_escolha(cx);
    };
    let ambiente = if d.producao {
        Ambiente::Producao
    } else {
        Ambiente::Restrita
    };
    let cores = ambiente.cores();
    let situacao = selo_de(d.situacao.rotulo(), cor_da(d.situacao.gravidade(), cx));
    let muted = cx.theme().muted_foreground;
    let fase_do_pedido = match &t.fase {
        Fase::Trabalhando { id, .. } | Fase::Desfecho { id, .. } if *id == d.id => {
            Some(t.fase.clone())
        }
        _ => None,
    };
    // o limite que barra o pedido aparece antes mesmo de tentar confirmar
    let fase_do_pedido = match (fase_do_pedido, t.texto_do_limite()) {
        (None, Some(texto)) if estado == Estado::Aguardando => Some(Fase::Desfecho {
            id: d.id.clone(),
            desfecho: DesfechoDoPedido::AcimaDoLimite { texto },
        }),
        (outra, _) => outra,
    };
    let trabalhando = matches!(fase_do_pedido, Some(Fase::Trabalhando { .. }));
    // um pedido por vez: o clique em Confirmar durante a confirmacao de outro nao fazia nada
    let outro = !trabalhando && matches!(t.fase, Fase::Trabalhando { .. });
    let barrado = t.texto_do_limite().is_some() || outro;
    let acoes = acoes(t, &d, (estado, abandonado), trabalhando, barrado, cx);
    let espera_o_outro = outro.then(|| {
        div()
            .id("pedido-espera-o-anterior")
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(
                "Outro pedido está sendo confirmado: espere a resposta dele para confirmar este.",
            )
    });
    let recusa = (t.recusando && estado == Estado::Aguardando).then(|| campo_da_recusa(t, cx));
    v_flex()
        .id("pedidos-detalhe")
        .gap_4()
        .child(
            v_flex()
                .gap_2()
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().text_xl().font_semibold().child(d.titulo))
                        .child(situacao),
                )
                .child(
                    div()
                        .id("pedido-ambiente")
                        .w_full()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .text_sm()
                        .font_semibold()
                        .bg(rgb(cores.fundo))
                        .text_color(rgb(cores.texto))
                        .child(d.ambiente),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(format!("Pedido {}", d.id)),
                ),
        )
        .children(aviso_do_estado(estado, abandonado, cx))
        .child(acoes)
        .children(espera_o_outro)
        .children(recusa)
        .children(fase_do_pedido.map(|f| andamento(t, &f, cx)))
        .children(t.aviso.clone().map(|(g, texto)| {
            faixa(g, texto, cx)
                .id("pedidos-aviso-do-detalhe")
                .into_any_element()
        }))
        .children(d.blocos.iter().map(|b| bloco(b, cx)))
        .when(!d.avisos.is_empty(), |c| {
            c.child(
                v_flex()
                    .id("pedido-avisos")
                    .gap_1p5()
                    .child(titulo_do_bloco("Avisos da conferência", cx))
                    .children(
                        d.avisos
                            .iter()
                            .map(|a| faixa(Gravidade::Aviso, a.clone(), cx)),
                    ),
            )
        })
        .child(par_de_blocos("Sobre o pedido", &d.pedido, cx))
        .when(!d.desfecho.is_empty(), |c| {
            c.child(par_de_blocos("O que aconteceu", &d.desfecho, cx))
        })
        .into_any_element()
}

/// O que dizer quando o pedido nao espera mais ninguem.
fn aviso_do_estado(estado: Estado, abandonado: bool, cx: &gpui_kit::App) -> Option<AnyElement> {
    let (gravidade, texto) = match estado {
        Estado::Aguardando => return None,
        Estado::Executando if abandonado => (
            Gravidade::Aviso,
            "A confirmação deste pedido foi interrompida no meio: a nota PODE ter saído. Confira em Notas e em Consultar. \
             \"Confirmar de novo\" não duplica: se for uma nota de serviço, vai o mesmo número; as outras o programa não reenvia.",
        ),
        Estado::Executando => (
            Gravidade::Aviso,
            "Este pedido está sendo confirmado agora. Espere o resultado.",
        ),
        Estado::Confirmado => (Gravidade::Ok, "Este pedido já foi confirmado e executado."),
        Estado::Recusado => (Gravidade::Neutro, "Este pedido foi recusado. Nada foi emitido."),
        Estado::Expirado => (
            Gravidade::Neutro,
            "Este pedido passou da validade e expirou. Nada foi emitido; peça de novo ao assistente.",
        ),
        Estado::Falhou => (
            Gravidade::Erro,
            "A execução deste pedido não deu certo. Confira em Notas e em Consultar se a nota saiu antes de pedir de novo.",
        ),
    };
    Some(
        faixa(gravidade, texto, cx)
            .id("pedido-estado")
            .into_any_element(),
    )
}

/// Confirmar e Recusar: so' num pedido que espera.
fn acoes(
    t: &TelaPedidos,
    d: &DetalheDoPedido,
    (estado, abandonado): (Estado, bool),
    trabalhando: bool,
    barrado: bool,
    cx: &mut Context<TelaPedidos>,
) -> AnyElement {
    if estado != Estado::Aguardando && !abandonado {
        return div().into_any_element();
    }
    let producao = d.producao;
    let recusando = t.recusando;
    h_flex()
        .id("pedido-acoes")
        .gap_2()
        .child(
            Button::new("pedido-confirmar")
                .label(if abandonado {
                    "Confirmar de novo"
                } else {
                    "Confirmar"
                })
                .icon(IconName::Check)
                .loading(trabalhando)
                .disabled(trabalhando || recusando || barrado)
                .when(!producao, |b| b.primary())
                .when(producao, |b| botao_de_perigo(b, cx))
                .on_click(cx.listener(|this, _, window, cx| this.pedir_confirmacao(window, cx))),
        )
        .when(!abandonado, |c| {
            c.child(
                Button::new("pedido-recusar")
                    .label("Recusar")
                    .icon(IconName::Close)
                    .outline()
                    .disabled(trabalhando || recusando)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.comecar_a_recusar(window, cx)),
                    ),
            )
        })
        .into_any_element()
}

/// O campo do motivo, com o botao que so' liga com motivo escrito.
fn campo_da_recusa(t: &TelaPedidos, cx: &mut Context<TelaPedidos>) -> AnyElement {
    let pode = t.pode_recusar();
    v_flex()
        .id("pedido-recusa")
        .gap_2()
        .p_3()
        .rounded_md()
        .border_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .text_sm()
                .font_semibold()
                .child("Por que você recusa?"),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("O motivo é obrigatório. Fica no pedido e o assistente o lê."),
        )
        .child(Input::new(&t.motivo).id("pedido-motivo"))
        .child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("pedido-recusa-enviar")
                        .label("Recusar o pedido")
                        .primary()
                        .disabled(!pode)
                        .on_click(cx.listener(|this, _, window, cx| this.recusar(window, cx))),
                )
                .child(
                    Button::new("pedido-recusa-cancelar")
                        .label("Voltar")
                        .outline()
                        .on_click(cx.listener(|this, _, _, cx| this.desistir_de_recusar(cx))),
                ),
        )
        .into_any_element()
}

/// O que a confirmacao esta fazendo, ou como terminou.
fn andamento(t: &TelaPedidos, fase: &Fase, cx: &mut Context<TelaPedidos>) -> AnyElement {
    match fase {
        Fase::Parada => div().into_any_element(),
        Fase::Trabalhando { etapa, .. } => {
            let (passo, texto) = match etapa {
                Etapa::Certificado => (1, "Abrindo o certificado..."),
                Etapa::Enviando => (2, "Enviando e esperando a resposta..."),
            };
            v_flex()
                .id("pedido-passos")
                .gap_1()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .child(super::trabalhando(texto, cx).font_semibold())
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "Passo {passo} de 3: abrir o certificado, enviar, receber a resposta."
                        )),
                )
                .into_any_element()
        }
        Fase::Desfecho { desfecho, .. } => desfecho_na_tela(t, desfecho, cx),
    }
}

fn desfecho_na_tela(
    t: &TelaPedidos,
    desfecho: &DesfechoDoPedido,
    cx: &mut Context<TelaPedidos>,
) -> AnyElement {
    // um pedido por vez: com outro no ar, confirmar este nao faria nada
    let outro = matches!(t.fase, Fase::Trabalhando { .. });
    let g = desfecho.gravidade();
    let mut corpo = v_flex()
        .id("pedido-desfecho")
        .gap_2()
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(Icon::new(crate::telas::pecas::icone_da(g)).text_color(cor_da(g, cx)))
                .child(div().font_semibold().child(desfecho.titulo().to_string())),
        )
        .child(div().text_sm().child(desfecho.texto().to_string()));
    match desfecho {
        DesfechoDoPedido::Feito {
            numero,
            chave,
            abre_a_nota,
            ..
        } => {
            if let Some(n) = numero {
                corpo = corpo.child(linha_de_resumo("Número", n.clone(), cx));
            }
            if let Some(c) = chave {
                corpo = corpo.child(linha_de_resumo("Chave", em_grupos(c), cx));
            }
            if *abre_a_nota {
                corpo = corpo.child(
                    h_flex().child(
                        Button::new("pedido-abrir-notas")
                            .label("Ver em Notas")
                            .icon(IconName::Inbox)
                            .outline()
                            .small()
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(super::EventoPedidos::IrParaNotas)
                            })),
                    ),
                );
            }
        }
        DesfechoDoPedido::AcimaDoLimite { .. } => {
            corpo = corpo.child(
                h_flex().child(
                    Button::new("pedido-acima-do-limite")
                        .label("Confirmar mesmo assim")
                        .outline()
                        .small()
                        .disabled(outro)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.pedir_acima_do_limite(window, cx);
                        })),
                ),
            );
        }
        _ => {}
    }
    let cor = cor_da(g, cx);
    corpo
        .p_3()
        .rounded_md()
        .border_1()
        .border_color(cor.opacity(0.45))
        .bg(cor.opacity(0.10))
        .into_any_element()
}

fn bloco(b: &Bloco, cx: &gpui_kit::App) -> AnyElement {
    par_de_blocos(b.titulo, &b.linhas, cx)
}

fn par_de_blocos(titulo: &str, linhas: &[(String, String)], cx: &gpui_kit::App) -> AnyElement {
    v_flex()
        .gap_1p5()
        .child(titulo_do_bloco(titulo, cx))
        .children(
            linhas
                .iter()
                .map(|(r, v)| linha_de_resumo(r, v.clone(), cx)),
        )
        .into_any_element()
}
