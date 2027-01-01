// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As telas: so' desenho e ligacao de eventos. O que decide (mascara, conferencia, estado do certificado, passos) mora
//! em `modelo`; o que mexe em disco, cofre e rede mora em `servicos`.

mod assistente;
mod buscar_codigo;
mod cadastros;
mod caixa;
mod campos;
mod cancelar;
mod conferir;
mod configuracoes;
mod configuracoes_nfce;
mod configuracoes_nfe;
mod configuracoes_stripe;
mod consultar;
mod detalhe;
mod detalhe_blocos;
mod digitacao;
mod escolher_cadastro;
mod historico;
mod inicio;
mod layout;
mod lista_recebidas;
mod nfe;
mod nfe_dialogo;
mod nfe_nova;
mod nfse_recebidas;
mod nota;
mod nota_vazia;
mod notas;
mod pacote;
mod pecas;
mod pedidos;
mod previa;
mod produtos;
mod raiz;
mod raiz_cadastros;
mod raiz_caminhos;
mod raiz_certificado;
mod raiz_modelo;
mod raiz_nfce;
mod raiz_nfe;
mod raiz_numero;
mod raiz_pedidos;
mod raiz_primeiro_uso;
mod raiz_recebidas;
mod raiz_stripe;
mod rascunho;
mod recebidas;
mod recebidas_dialogo;
mod rolagem;
mod seletivo;
mod senha;
#[cfg(test)]
mod testes;
#[cfg(test)]
mod testes_cadastros;
#[cfg(test)]
mod testes_cadastros_escolher;
#[cfg(test)]
mod testes_caixa;
#[cfg(test)]
mod testes_eventos;
#[cfg(test)]
mod testes_nfe;
#[cfg(test)]
mod testes_nfe_nova;
#[cfg(test)]
mod testes_nfse_recebidas;
#[cfg(test)]
mod testes_nota;
#[cfg(test)]
mod testes_notas;
#[cfg(test)]
mod testes_pacote;
#[cfg(test)]
mod testes_pedidos;
#[cfg(test)]
mod testes_recebidas;
#[cfg(test)]
mod testes_stripe;
mod troca_presa;

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::{set_locale, TitleBar};
use gpui_kit::{
    actions, px, size, App, AppContext as _, Context, Entity, KeyBinding, TitlebarOptions,
    WindowBounds, WindowOptions,
};

pub use raiz::{Raiz, Secao, Tela};

use crate::servicos::Servicos;

actions!(
    rustnf_gui,
    [
        SalvarConfiguracao,
        DescartarConfiguracao,
        IrParaNovaNota,
        IrParaNotas,
        IrParaConsultar,
        IrParaPrevia,
        EmitirNota,
        EmitirCupom,
        RolarAcima,
        RolarAbaixo,
        PaginaAcima,
        PaginaAbaixo,
        IrAoTopo,
        IrAoFim
    ]
);

/// Largura da barra lateral.
const LARGURA_DA_LATERAL: f32 = 224.0;

/// Largura minima da area de conteudo para o painel de conferencia ficar ao lado do formulario; abaixo disso ele vai
/// para baixo.
const LARGURA_PARA_PAINEL_AO_LADO: f32 = 880.0;

/// Tamanho inicial da janela.
const LARGURA: f32 = 1120.0;
const ALTURA: f32 = 780.0;

/// Tamanho minimo: abaixo disso os formularios nao cabem.
const LARGURA_MINIMA: f32 = 940.0;
const ALTURA_MINIMA: f32 = 620.0;

/// Registra os atalhos de teclado: Ctrl+S salva e Ctrl+Shift+D descarta nas Configuracoes, Ctrl+N abre a Nova nota,
/// Ctrl+Enter emite nela, Ctrl+L abre as Notas (a lista), Ctrl+K a Consulta e Ctrl+P a Previa. As setas,
/// PageUp/PageDown e Ctrl+Home/Ctrl+End rolam a tela aberta; PageUp/PageDown rolam a tela tambem com o foco num campo
/// (registrados depois dos do campo, valem por cima deles).
pub fn registrar_atalhos(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-s", SalvarConfiguracao, Some("Raiz")),
        KeyBinding::new("ctrl-shift-d", DescartarConfiguracao, Some("Raiz")),
        KeyBinding::new("ctrl-n", IrParaNovaNota, Some("Raiz")),
        KeyBinding::new("ctrl-l", IrParaNotas, Some("Raiz")),
        KeyBinding::new("ctrl-k", IrParaConsultar, Some("Raiz")),
        KeyBinding::new("ctrl-p", IrParaPrevia, Some("Raiz")),
        KeyBinding::new("ctrl-enter", EmitirNota, Some("NovaNota")),
        KeyBinding::new("ctrl-enter", EmitirCupom, Some("Caixa")),
        KeyBinding::new("up", RolarAcima, Some("Raiz")),
        KeyBinding::new("down", RolarAbaixo, Some("Raiz")),
        KeyBinding::new("pageup", PaginaAcima, Some("Raiz")),
        KeyBinding::new("pagedown", PaginaAbaixo, Some("Raiz")),
        KeyBinding::new("ctrl-home", IrAoTopo, Some("Raiz")),
        KeyBinding::new("ctrl-end", IrAoFim, Some("Raiz")),
        KeyBinding::new("pageup", PaginaAcima, Some("Input")),
        KeyBinding::new("pagedown", PaginaAbaixo, Some("Input")),
    ]);
}

/// As opcoes da janela principal: barra de titulo propria, tamanho inicial e minimo. Na demonstracao o titulo leva
/// "(demonstracao)".
#[must_use]
pub fn opcoes_da_janela(cx: &App, demonstracao: bool) -> WindowOptions {
    let base = TitleBar::window_options();
    WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(
                if demonstracao {
                    "rustnf (demonstração)"
                } else {
                    "rustnf"
                }
                .into(),
            ),
            ..TitleBar::title_bar_options()
        }),
        window_bounds: Some(WindowBounds::centered(
            None,
            size(px(LARGURA), px(ALTURA)),
            cx,
        )),
        window_min_size: Some(size(px(LARGURA_MINIMA), px(ALTURA_MINIMA))),
        ..base
    }
}

/// Inicia os componentes, o idioma e os atalhos; chamar uma vez, antes de abrir a janela.
pub fn iniciar(cx: &mut App) {
    gpui_kit::init(cx);
    set_locale("pt-BR");
    registrar_atalhos(cx);
}

/// Pede a janela principal. A janela abre numa volta seguinte do laco do GPUI: a tarefa termina quando ela estiver
/// aberta, com o erro do GPUI se nao puder abrir. Largar a tarefa antes disso cancela o pedido.
pub fn abrir_janela(
    servicos: Arc<Servicos>,
    cx: &mut App,
) -> gpui_kit::Task<gpui_kit::Result<(gpui_kit::AnyWindowHandle, Entity<Raiz>)>> {
    let opcoes = opcoes_da_janela(cx, servicos.demonstracao());
    gpui_kit::open_window(opcoes, cx, move |window, cx| {
        let raiz = cx.new(|cx: &mut Context<Raiz>| Raiz::new(servicos, window, cx));
        let fraca = raiz.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            fraca
                .update(cx, |r, cx| r.pode_fechar(window, cx))
                .unwrap_or(true)
        });
        raiz
    })
}

/// Abre a janela e roda ate ela ser fechada.
pub fn executar(config: Option<PathBuf>) {
    executar_com(Arc::new(Servicos::do_sistema(config)));
}

/// Abre a janela com os `servicos` dados e roda ate ela ser fechada.
pub fn executar_com(servicos: Arc<Servicos>) {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            iniciar(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let janela = abrir_janela(servicos, cx);
            cx.spawn(async move |cx| {
                if janela.await.is_err() {
                    eprintln!("rustnf-gui: nao foi possivel abrir a janela.");
                    cx.update(|cx| cx.quit());
                    return;
                }
                cx.update(|cx| cx.activate(true));
            })
            .detach();
        });
}
