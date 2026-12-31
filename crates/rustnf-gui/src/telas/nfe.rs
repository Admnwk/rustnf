// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As NF-e da pasta de notas (venda de mercadoria): a lista (lida fora da linha da tela e desenhada so' no que cabe na
//! janela), a busca, o filtro, o destaque das notas sem resposta com o botao Retomar, e o detalhe ao lado (ou como
//! pagina, em janela estreita). E' o desenho da lista da NFS-e, com as colunas da NF-e. O que decide mora em
//! `modelo::nfe_lista`; o cancelamento, a carta, a inutilizacao e a retomada moram em `nfe_dialogo`.

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _, Toggle, ToggleGroup};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, uniform_list, AnyElement, AppContext as _, Context, Entity, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, ScrollStrategy,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    UniformListScrollHandle, Window,
};
use rustnf_app::config::Config;

use super::nfe_dialogo::{DialogoNfe, EventoDialogoNfe, Operacao};
use super::notas::{Carga, ALTURA_DA_LINHA, LARGURA_DO_DETALHE, LARGURA_PARA_DETALHE_AO_LADO};
use super::pacote::PacoteDoMes;
use super::pecas::{cabecalho, estado_vazio, faixa, selo_da_situacao_nfe, selo_de, Negrito as _};
use crate::modelo::certificado::Gravidade;
use crate::modelo::nfe_lista::{ARetomar, FiltroNfe, ListaNfe};
use crate::servicos::{Documento, ErroTela, Servicos};
use crate::telas::LARGURA_DA_LATERAL;

pub(super) mod detalhe;

/// O que a tela pede a janela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EventoNfe {
    /// Abrir as Configuracoes, na secao da NF-e (o que falta configurar).
    IrParaConfiguracoes,
    /// Usar a NF-e da chave como modelo da Nova NF-e.
    UsarComoModelo(String),
    /// Corrigir, na Nova NF-e, a nota em EPEC da chave, que a SEFAZ recusou.
    Corrigir(String),
}

/// A tela das NF-e.
pub(super) struct TelaNfe {
    servicos: Arc<Servicos>,
    /// A NF-e (pasta `nfe/`) ou a NFC-e (pasta `nfce/`): e' o mesmo desenho, com o que muda no modelo 65.
    documento: Documento,
    config: Config,
    /// A configuracao da NF-e esta completa (a comum mais a UF): sem isso a tela explica o que falta.
    pronta: bool,
    pub(super) carga: Carga,
    atualizando: bool,
    reler: bool,
    pub(super) lista: ListaNfe,
    busca: Entity<InputState>,
    pub(super) dialogo: Entity<DialogoNfe>,
    /// O dialogo "Pacote do mes para o contador" (o mesmo das tres telas).
    pub(super) pacote: Entity<PacoteDoMes>,
    /// A chave da nota escolhida.
    pub(super) escolhida: Option<String>,
    em_foco: Option<usize>,
    pub(super) detalhe_aberto: bool,
    rolagem: UniformListScrollHandle,
    foco: FocusHandle,
    versao: u64,
    detalhe: detalhe::Conteudo,
    versao_do_detalhe: u64,
    danfe: detalhe::EstadoDoDanfe,
    /// O que a pessoa precisa saber do ultimo DANFE ou cupom gerado desta nota.
    aviso_do_danfe: Option<&'static str>,
    erro: Option<String>,
    chave_copiada: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<EventoNfe> for TelaNfe {}

impl TelaNfe {
    pub(super) fn new(
        servicos: Arc<Servicos>,
        dialogo: Entity<DialogoNfe>,
        documento: Documento,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let busca =
            cx.new(|cx| InputState::new(window, cx).placeholder("Nome, CPF/CNPJ, nº ou chave"));
        let s1 = cx.subscribe_in(
            &busca,
            window,
            |this, entrada, evento: &InputEvent, window, cx| match evento {
                InputEvent::Change => {
                    let texto = entrada.read(cx).value().to_string();
                    this.lista.definir_busca(&texto);
                    this.em_foco = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } if this.lista.quantas() > 0 => {
                    this.abrir(this.em_foco.unwrap_or(0), window, cx);
                }
                _ => {}
            },
        );
        let pacote = {
            let servicos = Arc::clone(&servicos);
            cx.new(|cx| PacoteDoMes::new(servicos, window, cx))
        };
        let s2 = cx.subscribe_in(&dialogo, window, |this, _, _: &EventoDialogoNfe, _, cx| {
            this.recarregar(cx);
            this.reler_o_detalhe(cx);
        });
        Self {
            servicos,
            documento,
            config: Config::default(),
            pronta: false,
            carga: Carga::Nova,
            atualizando: false,
            reler: false,
            lista: ListaNfe::default(),
            busca,
            dialogo,
            pacote,
            escolhida: None,
            em_foco: None,
            detalhe_aberto: false,
            rolagem: UniformListScrollHandle::new(),
            foco: cx.focus_handle(),
            versao: 0,
            detalhe: detalhe::Conteudo::Vazio,
            versao_do_detalhe: 0,
            danfe: detalhe::EstadoDoDanfe::Parado,
            aviso_do_danfe: None,
            erro: None,
            chave_copiada: false,
            _subs: vec![s1, s2],
        }
    }

    /// O detalhe da nota escolhida ja foi lido (os testes esperam por ele).
    #[cfg(test)]
    pub(super) fn detalhe_pronto(&self) -> bool {
        matches!(self.detalhe, detalhe::Conteudo::Lida(_))
    }

    /// A janela entrega a configuracao (a efetiva) quando ela chega ou muda. `pronta`: a NF-e pode ser usada.
    pub(super) fn definir_config(&mut self, config: Config, pronta: bool, cx: &mut Context<Self>) {
        let mudou = self.config.notas.pasta != config.notas.pasta;
        let para_o_pacote = config.clone();
        self.pacote
            .update(cx, |p, _| p.definir_config(para_o_pacote));
        self.config = config;
        self.pronta = pronta;
        if pronta && (self.carga == Carga::Nova || mudou) {
            // o texto que a caixa de busca mostra continua valendo na lista da outra pasta
            let busca = self.busca.read(cx).value().to_string();
            self.lista = ListaNfe::default();
            self.lista.definir_busca(&busca);
            self.escolhida = None;
            self.detalhe = detalhe::Conteudo::Vazio;
            self.recarregar(cx);
        }
        cx.notify();
    }

    /// Volta a' lista: o detalhe que ficou aberto e' de outra nota, e quem veio de uma emissao quer ver a dela.
    pub(super) fn mostrar_a_lista(&mut self, cx: &mut Context<Self>) {
        self.detalhe_aberto = false;
        cx.notify();
    }

    /// Le a pasta de notas de novo, fora da tela. A lista, a busca, o filtro e a nota escolhida continuam como estavam.
    pub(super) fn recarregar(&mut self, cx: &mut Context<Self>) {
        if !self.pronta {
            return;
        }
        if self.atualizando {
            self.reler = true;
            return;
        }
        self.atualizando = true;
        if self.carga != Carga::Pronta {
            self.carga = Carga::Carregando;
        }
        cx.notify();
        self.versao += 1;
        let versao = self.versao;
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        let documento = self.documento;
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    match documento {
                        Documento::Nfe => servicos.listar_nfe(&config),
                        Documento::Nfce => servicos.listar_nfce(&config),
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                this.atualizando = false;
                if std::mem::take(&mut this.reler) {
                    this.recarregar(cx);
                    return;
                }
                if this.versao != versao {
                    return;
                }
                match r {
                    Ok(registros) => {
                        // o foco e' da nota, nao da posicao: as que chegam empurram as outras
                        let focada = (this.em_foco)
                            .and_then(|i| this.lista.linha(i).map(|l| l.chave.clone()));
                        this.lista = this.lista.recarregada(&registros);
                        this.em_foco = focada.and_then(|c| {
                            (0..this.lista.quantas())
                                .find(|i| this.lista.linha(*i).is_some_and(|l| l.chave == c))
                        });
                        this.carga = Carga::Pronta;
                    }
                    Err(e) => this.carga = Carga::Falha(e.texto()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Abre o detalhe da nota na posicao `i` entre as visiveis.
    pub(super) fn abrir(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chave) = self.lista.linha(i).map(|l| l.chave.clone()) else {
            return;
        };
        self.em_foco = Some(i);
        self.escolhida = Some(chave.clone());
        self.detalhe_aberto = true;
        self.ler_o_detalhe(&chave, cx);
        self.foco.focus(window, cx);
        cx.notify();
    }

    fn mover_foco(&mut self, passo: isize, cx: &mut Context<Self>) {
        let total = self.lista.quantas();
        if total == 0 {
            return;
        }
        let atual = self.em_foco.map_or(-1, |i| isize::try_from(i).unwrap_or(0));
        let novo = (atual + passo).clamp(0, isize::try_from(total).unwrap_or(1) - 1);
        let novo = usize::try_from(novo).unwrap_or(0);
        self.em_foco = Some(novo);
        self.rolagem.scroll_to_item(novo, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn ao_apertar(&mut self, tecla: &str, window: &mut Window, cx: &mut Context<Self>) {
        match tecla {
            "down" => self.mover_foco(1, cx),
            "up" => self.mover_foco(-1, cx),
            "enter" => {
                if let Some(i) = self.em_foco {
                    self.abrir(i, window, cx);
                }
            }
            "escape" if self.detalhe_aberto => {
                self.detalhe_aberto = false;
                cx.notify();
            }
            _ => {}
        }
    }

    fn escolher_filtro(&mut self, filtro: FiltroNfe, cx: &mut Context<Self>) {
        self.lista.definir_filtro(filtro);
        self.em_foco = None;
        cx.notify();
    }

    fn limpar_a_busca(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busca.update(cx, |e, cx| e.set_value("", window, cx));
        self.lista.definir_busca("");
        self.lista.definir_filtro(FiltroNfe::Todas);
        cx.notify();
    }

    fn retomar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.lista.a_resolver();
        self.dialogo.update(cx, |d, cx| {
            d.iniciar(Operacao::Retomar, None, n, window, cx)
        });
    }

    fn inutilizar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialogo.update(cx, |d, cx| {
            d.iniciar(Operacao::Inutilizar, None, ARetomar::default(), window, cx)
        });
    }

    // ---------------------------------------------------------------- desenho

    fn linha(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(l) = self.lista.linha(i).cloned() else {
            return div().into_any_element();
        };
        let tema = cx.theme();
        let (borda, muted, selecionada, hover, aviso) = (
            tema.border,
            tema.muted_foreground,
            tema.accent,
            tema.accent.opacity(0.5),
            super::pecas::cor_da(Gravidade::Aviso, cx),
        );
        let escolhida = self.escolhida.as_deref() == Some(l.chave.as_str());
        let em_foco = self.em_foco == Some(i);
        let nome = if l.destinatario.is_empty() {
            if self.documento == Documento::Nfce {
                "Consumidor não identificado".to_string()
            } else {
                "(destinatário não identificado)".to_string()
            }
        } else {
            l.destinatario.clone()
        };
        let segunda = Some(match l.chamada {
            Some(chamada) => (chamada.to_string(), aviso),
            None => (l.documento.clone(), muted),
        });
        // `div()` do kit (e nao `h_flex()`): so' ele deixa a linha ser achada pelos testes da janela
        div()
            .flex()
            .flex_row()
            .items_center()
            .id(SharedString::from(format!("nfe-{i}")))
            .h(px(ALTURA_DA_LINHA))
            .w_full()
            .px_3()
            .gap_3()
            .border_b_1()
            .border_color(borda)
            .cursor_pointer()
            .when(escolhida || em_foco, |d| d.bg(selecionada))
            .when(!(escolhida || em_foco), |d| d.hover(move |s| s.bg(hover)))
            .child(
                div()
                    .w(px(84.))
                    .flex_shrink_0()
                    .text_sm()
                    .child(l.data.clone()),
            )
            .child(
                v_flex()
                    .w(px(72.))
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child(format!("nº {}", l.numero)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("série {}", l.serie)),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().truncate().child(nome))
                    .children(
                        segunda.map(|(t, cor)| div().text_xs().text_color(cor).truncate().child(t)),
                    ),
            )
            .child(
                div()
                    .w(px(112.))
                    .flex_shrink_0()
                    .text_sm()
                    .text_right()
                    .child(format!("R$ {}", l.valor)),
            )
            .child(
                h_flex()
                    .w(px(136.))
                    .flex_shrink_0()
                    .justify_end()
                    .child(if l.offline {
                        selo_de(l.rotulo, cx.theme().warning)
                    } else {
                        selo_da_situacao_nfe(l.situacao, cx)
                    }),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.abrir(i, window, cx)))
            .into_any_element()
    }

    fn cabecalho_da_lista(&self, cx: &mut Context<Self>) -> AnyElement {
        let tema = cx.theme();
        let (borda, muted) = (tema.border, tema.muted_foreground);
        let titulo = |t: &'static str, w: Option<f32>, direita: bool| {
            div()
                .when_some(w, |d, w| d.w(px(w)).flex_shrink_0())
                .when(w.is_none(), |d| d.flex_1().min_w_0())
                .when(direita, |d| d.text_right())
                .text_xs()
                .font_semibold()
                .text_color(muted)
                .child(t.to_uppercase())
        };
        h_flex()
            .id("nfe-cabecalho-da-lista")
            .w_full()
            .h(px(32.))
            .px_3()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(borda)
            .child(titulo("Data", Some(84.), false))
            .child(titulo("Nota", Some(72.), false))
            .child(titulo("Destinatário", None, false))
            .child(titulo("Valor", Some(112.), true))
            .child(titulo("Situação", Some(136.), true))
            .into_any_element()
    }

    fn barra(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let atual = self.lista.filtro();
        let filtro = ToggleGroup::new("nfe-filtro")
            .segmented()
            .single()
            .children(FiltroNfe::TODOS.iter().enumerate().map(|(i, f)| {
                Toggle::new(SharedString::from(format!("nfe-filtro-{i}")))
                    .label(f.rotulo())
                    .checked(atual == *f)
            }))
            .on_click(cx.listener(|this, estados: &Vec<bool>, _, cx| {
                if let Some(f) = estados
                    .iter()
                    .position(|e| *e)
                    .and_then(|i| FiltroNfe::TODOS.get(i))
                {
                    this.escolher_filtro(*f, cx);
                }
            }));
        let contagem = if self.lista.vazia() {
            String::new()
        } else {
            self.lista.contagem()
        };
        h_flex()
            .gap_3()
            .items_center()
            .flex_wrap()
            .child(
                div().flex_1().min_w(px(200.)).max_w(px(340.)).child(
                    Input::new(&self.busca)
                        .id("nfe-busca")
                        .prefix(Icon::new(IconName::Search).small()),
                ),
            )
            .child(filtro)
            .child(
                div()
                    .id("nfe-contagem")
                    .text_sm()
                    .text_color(muted)
                    .child(contagem),
            )
            .child(div().flex_1())
            .child(
                Button::new("nfe-pacote-do-mes")
                    .label("Pacote do mês para o contador")
                    .icon(IconName::FolderOpen)
                    .outline()
                    .small()
                    .disabled(self.config.notas.pasta.trim().is_empty())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.pacote.update(cx, |p, cx| p.abrir(window, cx));
                    })),
            )
            // a aplicacao so' inutiliza numeros da NF-e (o `inutNFe` que ela monta e' do modelo 55): a NFC-e nao oferece
            .when(self.documento == Documento::Nfe, |d| {
                d.child(
                    Button::new("nfe-inutilizar")
                        .label("Inutilizar números")
                        .icon(IconName::Ban)
                        .outline()
                        .small()
                        .disabled(!self.pronta)
                        .on_click(cx.listener(|this, _, window, cx| this.inutilizar(window, cx))),
                )
            })
            .child(
                Button::new("nfe-atualizar")
                    .label("Atualizar")
                    .icon(IconName::RefreshCw)
                    .outline()
                    .small()
                    .loading(self.atualizando)
                    .disabled(self.atualizando)
                    .on_click(cx.listener(|this, _, _, cx| this.recarregar(cx))),
            )
            .into_any_element()
    }

    /// O destaque das notas sem resposta: o que aconteceu e o botao Retomar.
    fn faixa_dos_pendentes(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a_retomar = self.lista.a_resolver();
        let n = a_retomar.total;
        if n == 0 || self.carga != Carga::Pronta {
            return None;
        }
        Some(
            v_flex()
                .id("nfe-pendentes")
                .gap_2()
                .child(faixa(
                    Gravidade::Aviso,
                    format!(
                        "{} {} {}",
                        if self.documento == Documento::Nfce {
                            crate::modelo::nfe_resultados::contagem(
                                n,
                                "NFC-e aguarda a SEFAZ (sem resposta ou emitida sem internet).",
                                "NFC-e aguardam a SEFAZ (sem resposta ou emitidas sem internet).",
                            )
                        } else {
                            crate::modelo::nfe_resultados::contagem(
                                n,
                                "nota enviada sem resposta da SEFAZ.",
                                "notas enviadas sem resposta da SEFAZ.",
                            )
                        },
                        if n == 1 {
                            "Ela pode ou não ter sido autorizada."
                        } else {
                            "Elas podem ou não ter sido autorizadas."
                        },
                        a_retomar.o_que_faz()
                    ),
                    cx,
                ))
                .child(
                    h_flex().child(
                        Button::new("nfe-retomar")
                            .label("Retomar as notas sem resposta")
                            .icon(IconName::RefreshCw)
                            .primary()
                            .on_click(cx.listener(|this, _, window, cx| this.retomar(window, cx))),
                    ),
                )
                .into_any_element(),
        )
    }

    /// A linha de totais acima da lista: o que esta na lista (busca e filtro ja aplicados).
    fn linha_de_totais(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (self.carga == Carga::Pronta && !self.lista.vazia()).then(|| {
            div()
                .id("nfe-totais")
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(self.lista.frase_dos_totais())
                .into_any_element()
        })
    }

    fn corpo_da_lista(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        match self.carga.clone() {
            Carga::Nova | Carga::Carregando => h_flex()
                .id("nfe-carregando")
                .p_8()
                .gap_2()
                .text_sm()
                .text_color(muted)
                .child(Icon::new(IconName::LoaderCircle))
                .child("Lendo a pasta de notas...")
                .into_any_element(),
            Carga::Falha(texto) => v_flex()
                .id("nfe-com-erro")
                .gap_3()
                .p_4()
                .child(faixa(Gravidade::Erro, texto, cx))
                .child(
                    h_flex().child(
                        Button::new("nfe-tentar-de-novo")
                            .label("Tentar de novo")
                            .icon(IconName::RefreshCw)
                            .primary()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.carga = Carga::Nova;
                                this.recarregar(cx);
                            })),
                    ),
                )
                .into_any_element(),
            Carga::Pronta if self.lista.vazia() => estado_vazio(
                IconName::Inbox,
                if self.documento == Documento::Nfce {
                    "Nenhuma NFC-e na pasta ainda"
                } else {
                    "Nenhuma NF-e na pasta ainda"
                },
                if self.documento == Documento::Nfce {
                    "Os cupons emitidos no Caixa aparecem aqui, com o cupom para abrir, conferir na SEFAZ e cancelar."
                } else {
                    "As NF-e autorizadas pela SEFAZ aparecem aqui. Emita pela Nova nota (NF-e) ou pela linha de comando (rustnf nfe emitir) e as notas aparecem nesta lista."
                },
                Vec::new(),
                cx,
            )
            .id("nfe-vazia")
            .into_any_element(),
            Carga::Pronta if self.lista.sem_resultado() => estado_vazio(
                IconName::Search,
                "Nenhuma nota encontrada",
                "Nenhuma nota da pasta bate com a busca e o filtro. Confira o texto ou limpe a busca.",
                vec![Button::new("nfe-limpar-busca")
                    .label("Limpar a busca")
                    .outline()
                    .on_click(cx.listener(|this, _, window, cx| this.limpar_a_busca(window, cx)))
                    .into_any_element()],
                cx,
            )
            .id("nfe-sem-resultado")
            .into_any_element(),
            Carga::Pronta => {
                let total = self.lista.quantas();
                v_flex()
                    .size_full()
                    .child(self.cabecalho_da_lista(cx))
                    .child(
                        div().flex_1().min_h_0().child(
                            uniform_list(
                                "nfe-lista",
                                total,
                                cx.processor(|this, intervalo: Range<usize>, _, cx| {
                                    intervalo
                                        .map(|i| this.linha(i, cx))
                                        .collect::<Vec<AnyElement>>()
                                }),
                            )
                            .track_scroll(&self.rolagem)
                            .size_full(),
                        ),
                    )
                    .into_any_element()
            }
        }
    }

    fn coluna_da_lista(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let corpo = self.corpo_da_lista(cx);
        let pendentes = self.faixa_dos_pendentes(cx);
        v_flex()
            .size_full()
            .gap_3()
            .px_6()
            .py_4()
            .child(if self.documento == Documento::Nfce {
                cabecalho(
                    "NFC-e (cupom do caixa)",
                    "Os cupons da pasta de notas, do mais recente para o mais antigo. Enter abre o detalhe.",
                    cx,
                )
            } else {
                cabecalho(
                    "NF-e (venda de mercadoria)",
                    "As NF-e da pasta de notas, da mais recente para a mais antiga. Enter abre o detalhe.",
                    cx,
                )
            })
            .child(self.barra(cx))
            .when(self.config.notas.pasta.trim().is_empty(), |d| {
                d.child(
                    div()
                        .id("nfe-pacote-sem-pasta")
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "Pacote do mês indisponível. {}",
                            ErroTela::Pasta.texto()
                        )),
                )
            })
            .children(self.linha_de_totais(cx))
            .children(pendentes)
            .child(div().flex_1().min_h_0().child(corpo))
            .into_any_element()
    }

    fn painel_do_detalhe(&mut self, ao_lado: bool, cx: &mut Context<Self>) -> AnyElement {
        let borda = cx.theme().border;
        let corpo = self.corpo_do_detalhe(cx);
        let rolavel = div()
            .id("nfe-painel-do-detalhe")
            .size_full()
            .overflow_y_scroll()
            .p_5()
            .child(corpo);
        if ao_lado {
            div()
                .w(px(LARGURA_DO_DETALHE))
                .flex_shrink_0()
                .h_full()
                .border_l_1()
                .border_color(borda)
                .child(rolavel)
                .into_any_element()
        } else {
            v_flex()
                .size_full()
                .child(
                    h_flex().px_6().pt_5().child(
                        Button::new("nfe-voltar-a-lista")
                            .label("Voltar à lista")
                            .icon(IconName::ChevronLeft)
                            .outline()
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.detalhe_aberto = false;
                                cx.notify();
                            })),
                    ),
                )
                .child(div().flex_1().min_h_0().child(rolavel))
                .into_any_element()
        }
    }

    /// O que falta configurar, com o botao que leva as Configuracoes.
    fn falta_configurar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        estado_vazio(
            IconName::Settings,
            if self.documento == Documento::Nfce {
                "Falta configurar a NFC-e"
            } else {
                "Falta configurar a NF-e"
            },
            "Para ver e mexer nas notas, informe nas Configurações, na seção NF-e, a UF do emitente. Os dados do emitente, o certificado e a pasta de notas são os mesmos da NFS-e.",
            vec![Button::new("nfe-ir-para-configuracoes")
                .label("Abrir as configurações da NF-e")
                .icon(IconName::Settings)
                .primary()
                .on_click(cx.listener(|_, _, _, cx| cx.emit(EventoNfe::IrParaConfiguracoes)))
                .into_any_element()],
            cx,
        )
        .id("nfe-falta-configurar")
        .into_any_element()
    }
}

impl Render for TelaNfe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let largura = window.viewport_size().width - px(LARGURA_DA_LATERAL);
        let ao_lado = largura >= px(LARGURA_PARA_DETALHE_AO_LADO);
        let base = div()
            .id("tela-nfe")
            .key_context("TelaNotas")
            .track_focus(&self.foco)
            .size_full()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                this.ao_apertar(ev.keystroke.key.as_str(), window, cx);
            }));
        if !self.pronta {
            return base.child(self.falta_configurar(cx));
        }
        if ao_lado {
            let lista = self.coluna_da_lista(cx);
            let detalhe = self.painel_do_detalhe(true, cx);
            base.child(
                h_flex()
                    .size_full()
                    .child(div().flex_1().min_w_0().h_full().child(lista))
                    .child(detalhe),
            )
        } else if self.detalhe_aberto && !matches!(self.detalhe, detalhe::Conteudo::Vazio) {
            base.child(self.painel_do_detalhe(false, cx))
        } else {
            base.child(self.coluna_da_lista(cx))
        }
    }
}
