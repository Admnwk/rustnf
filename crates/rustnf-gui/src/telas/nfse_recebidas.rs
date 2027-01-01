// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As NFS-e RECEBIDAS (as notas de servico que o Ambiente Nacional guarda em nome da empresa: as que ela contratou, as emitidas
//! em nome dela por outro sistema e as de que ela e' intermediaria): a lista (lida fora da linha da tela e desenhada so' no que
//! cabe na janela), a busca, o filtro por papel, o botao "Buscar notas novas" com a ultima busca e a espera do Ambiente Nacional,
//! o aviso da numeracao e o detalhe ao lado (ou como pagina, em janela estreita). E' o desenho da lista das NF-e recebidas
//! (`lista_recebidas` tem o que as duas desenham igual), com as colunas de quem presta e contrata servico. So' LE: nenhum
//! evento e' registrado. O que decide mora em `modelo::nfse_recebidas`; ler e buscar moram em `servicos::nfse_recebidas`.

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _, Toggle, ToggleGroup};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, uniform_list, AnyElement, AppContext as _, Context, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, ScrollStrategy,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    UniformListScrollHandle, Window,
};
use rustnf_app::config::Config;

use super::lista_recebidas::{
    aviso_com_botao, cabecalho_de_colunas, lendo_a_pasta, linha_da_fila, painel_do_detalhe,
};
use super::notas::{Carga, ALTURA_DA_LINHA, LARGURA_PARA_DETALHE_AO_LADO};
use super::pecas::{cabecalho, cor_da, estado_vazio, faixa, selo_de};
use super::senha::DialogoSenha;
use crate::modelo::certificado::Gravidade;
use crate::modelo::nfse_recebidas::{
    papel_gravidade, papel_na_lista, situacao_gravidade, situacao_na_lista, AvisoDeNumeracao,
    FilaNfse, FiltroNfseRecebidas, ListaNfseRecebidas,
};
use crate::modelo::nfse_recebidas_resultados::DesfechoBuscaNfse;
use crate::servicos::Servicos;
use crate::telas::LARGURA_DA_LATERAL;

mod busca;
mod detalhe;

use busca::Etapa;

/// A largura da coluna da data: cabe "DD/MM/AAAA" e "comp. MM/AAAA" sem quebrar.
const LARGURA_DA_DATA: f32 = 104.0;
/// A largura da coluna do selo da situacao: cabe o rotulo mais largo ("Substituída") com folga.
const LARGURA_DO_SELO_DA_SITUACAO: f32 = 104.0;
/// A largura da coluna do selo do papel: cabe "Intermediário" com folga.
const LARGURA_DO_SELO_DO_PAPEL: f32 = 112.0;

/// O que a tela pede a janela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EventoNfseRecebidas {
    /// Abrir as Configuracoes (o que falta configurar).
    IrParaConfiguracoes,
    /// A numeracao da DPS foi ajustada: o proximo numero e' este (a Nova nota e as Configuracoes leem de novo).
    NumeracaoAjustada(u64),
}

/// A tela das NFS-e recebidas.
pub(super) struct TelaNfseRecebidas {
    servicos: Arc<Servicos>,
    pub(super) config: Config,
    /// A configuracao esta completa: sem isso a tela explica o que falta.
    pronta: bool,
    pub(super) carga: Carga,
    atualizando: bool,
    reler: bool,
    pub(super) lista: ListaNfseRecebidas,
    /// A ultima busca e a espera do Ambiente Nacional, como a pasta tem.
    pub(super) fila: FilaNfse,
    /// A numeracao de DPS usada fora do programa, se ha (vale ate a pessoa ajustar).
    pub(super) aviso: Option<AvisoDeNumeracao>,
    pub(super) numeracao_nao_lida: bool,
    /// O que a ultima busca respondeu (fica na tela ate a proxima acao).
    pub(super) ultima_resposta: Option<DesfechoBuscaNfse>,
    /// A busca esta rodando.
    pub(super) buscando: Option<Etapa>,
    /// Quantas vezes a empresa, a pasta ou o ambiente mudou: a busca que sai de um nao responde no outro.
    trocas: u64,
    ajustando: bool,
    busca: Entity<InputState>,
    /// A chave da nota escolhida.
    pub(super) escolhida: Option<String>,
    em_foco: Option<usize>,
    detalhe_aberto: bool,
    rolagem: UniformListScrollHandle,
    foco: FocusHandle,
    versao: u64,
    detalhe: detalhe::Conteudo,
    versao_do_detalhe: u64,
    danfse: detalhe::EstadoDoDanfse,
    erro: Option<String>,
    chave_copiada: bool,
    senha_pedida: Option<Entity<DialogoSenha>>,
    sub_senha: Option<Subscription>,
    _subs: Vec<Subscription>,
}

impl gpui_kit::EventEmitter<EventoNfseRecebidas> for TelaNfseRecebidas {}

impl TelaNfseRecebidas {
    pub(super) fn new(
        servicos: Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let busca =
            cx.new(|cx| InputState::new(window, cx).placeholder("Nome, CPF/CNPJ, número ou chave"));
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
        Self {
            servicos,
            config: Config::default(),
            pronta: false,
            carga: Carga::Nova,
            atualizando: false,
            reler: false,
            lista: ListaNfseRecebidas::default(),
            fila: FilaNfse::default(),
            aviso: None,
            numeracao_nao_lida: false,
            ultima_resposta: None,
            buscando: None,
            trocas: 0,
            ajustando: false,
            busca,
            escolhida: None,
            em_foco: None,
            detalhe_aberto: false,
            rolagem: UniformListScrollHandle::new(),
            foco: cx.focus_handle(),
            versao: 0,
            detalhe: detalhe::Conteudo::Vazio,
            versao_do_detalhe: 0,
            danfse: detalhe::EstadoDoDanfse::Parado,
            erro: None,
            chave_copiada: false,
            senha_pedida: None,
            sub_senha: None,
            _subs: vec![s1],
        }
    }

    /// O detalhe da nota escolhida ja foi lido (os testes esperam por ele).
    #[cfg(test)]
    pub(super) fn detalhe_pronto(&self) -> bool {
        matches!(self.detalhe, detalhe::Conteudo::Lida(_))
    }

    /// A janela entrega a configuracao (a efetiva) quando ela chega ou muda. `pronta`: a configuracao esta completa.
    pub(super) fn definir_config(&mut self, config: Config, pronta: bool, cx: &mut Context<Self>) {
        let mudou = self.config.emitente.cnpj != config.emitente.cnpj
            || self.config.emitente.cpf != config.emitente.cpf
            || self.config.notas.pasta != config.notas.pasta
            || self.config.sefin.ambiente != config.sefin.ambiente;
        self.config = config;
        self.pronta = pronta;
        if mudou {
            // as leituras e a busca em andamento, e a senha digitada, sao da empresa de antes
            self.versao += 1;
            self.versao_do_detalhe += 1;
            self.danfse = detalhe::EstadoDoDanfse::Parado;
            self.trocas += 1;
            self.carga = Carga::Nova;
            let busca = self.busca.read(cx).value().to_string();
            self.lista = ListaNfseRecebidas::default();
            self.lista.definir_busca(&busca);
            // a espera e a numeracao sao da empresa de antes
            self.fila = FilaNfse::default();
            self.aviso = None;
            self.numeracao_nao_lida = false;
            self.escolhida = None;
            self.detalhe = detalhe::Conteudo::Vazio;
            self.ultima_resposta = None;
        }
        if pronta && self.carga == Carga::Nova {
            self.recarregar(cx);
        }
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
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move { servicos.carregar_nfse_recebidas(&config) })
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
                    Ok(dados) => {
                        // o foco e' da nota, nao da posicao: as que chegam empurram as outras
                        let focada = (this.em_foco)
                            .and_then(|i| this.lista.linha(i).map(|l| l.chave.clone()));
                        this.lista = this.lista.recarregada(&dados.registros);
                        this.em_foco = focada.and_then(|c| {
                            (0..this.lista.quantas())
                                .find(|i| this.lista.linha(*i).is_some_and(|l| l.chave == c))
                        });
                        this.fila = dados.fila;
                        this.aviso = dados.numeracao.as_ref().map(AvisoDeNumeracao::de);
                        this.numeracao_nao_lida = dados.numeracao_nao_lida;
                        this.carga = Carga::Pronta;
                        this.marcar_o_fim_da_espera(cx);
                        this.reler_o_detalhe(cx);
                    }
                    Err(e) => this.carga = Carga::Falha(e.texto()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Quando a espera acaba, a tela se redesenha sozinha (o botao volta a funcionar na hora, sem a pessoa fazer nada).
    fn marcar_o_fim_da_espera(&mut self, cx: &mut Context<Self>) {
        let agora = self.servicos.agora();
        let Some(ate) = self.fila.esperando(agora) else {
            return;
        };
        let falta =
            (ate - agora).to_std().unwrap_or_default() + std::time::Duration::from_millis(250);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(falta).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    // ---------------------------------------------------------------- lista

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

    fn escolher_filtro(&mut self, filtro: FiltroNfseRecebidas, cx: &mut Context<Self>) {
        self.lista.definir_filtro(filtro);
        self.em_foco = None;
        cx.notify();
    }

    fn limpar_a_busca(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busca.update(cx, |e, cx| e.set_value("", window, cx));
        self.lista.definir_busca("");
        self.lista.definir_filtro(FiltroNfseRecebidas::Todas);
        cx.notify();
    }

    // ---------------------------------------------------------------- desenho

    fn linha(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(l) = self.lista.linha(i).cloned() else {
            return div().into_any_element();
        };
        let tema = cx.theme();
        let (borda, muted, selecionada, hover) = (
            tema.border,
            tema.muted_foreground,
            tema.accent,
            tema.accent.opacity(0.5),
        );
        let escolhida = self.escolhida.as_deref() == Some(l.chave.as_str());
        let em_foco = self.em_foco == Some(i);
        let nome = if l.outra_parte.is_empty() {
            "(nome não informado)".to_string()
        } else {
            l.outra_parte.clone()
        };
        let situacao = selo_de(
            situacao_na_lista(l.situacao),
            cor_da(situacao_gravidade(l.situacao), cx),
        );
        let papel = selo_de(
            papel_na_lista(l.papel),
            cor_da(papel_gravidade(l.papel), cx),
        );
        let documento = if l.documento.is_empty() {
            l.quem_e.to_string()
        } else {
            format!("{} {}", l.quem_e, l.documento)
        };
        // `div()` do kit (e nao `h_flex()`): so' ele deixa a linha ser achada pelos testes da janela
        div()
            .flex()
            .flex_row()
            .items_center()
            .id(SharedString::from(format!("nfse-recebida-{i}")))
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
                v_flex()
                    .w(px(LARGURA_DA_DATA))
                    .flex_shrink_0()
                    .child(div().text_sm().child(l.data.clone()))
                    .child(
                        div()
                            .text_xs()
                            .whitespace_nowrap()
                            .text_color(muted)
                            .child(format!("comp. {}", l.competencia)),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().truncate().child(nome))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .truncate()
                            .child(documento),
                    ),
            )
            .child(
                div()
                    .w(px(104.))
                    .flex_shrink_0()
                    .text_sm()
                    .text_right()
                    .child(format!("R$ {}", l.valor)),
            )
            .child(
                h_flex()
                    .w(px(LARGURA_DO_SELO_DO_PAPEL))
                    .flex_shrink_0()
                    .justify_end()
                    .child(papel),
            )
            .child(
                h_flex()
                    .w(px(LARGURA_DO_SELO_DA_SITUACAO))
                    .flex_shrink_0()
                    .justify_end()
                    .child(situacao),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.abrir(i, window, cx)))
            .into_any_element()
    }

    fn cabecalho_da_lista(&self, cx: &mut Context<Self>) -> AnyElement {
        cabecalho_de_colunas(
            "nfse-recebidas-cabecalho-da-lista",
            &[
                ("Data", Some(LARGURA_DA_DATA), false),
                ("Prestador ou cliente", None, false),
                ("Valor", Some(104.), true),
                ("Seu papel", Some(LARGURA_DO_SELO_DO_PAPEL), true),
                ("A nota", Some(LARGURA_DO_SELO_DA_SITUACAO), true),
            ],
            cx,
        )
    }

    fn barra(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let atual = self.lista.filtro();
        let filtro = ToggleGroup::new("nfse-recebidas-filtro")
            .segmented()
            .single()
            .children(FiltroNfseRecebidas::TODOS.iter().enumerate().map(|(i, f)| {
                Toggle::new(SharedString::from(format!("nfse-recebidas-filtro-{i}")))
                    .label(f.rotulo())
                    .checked(atual == *f)
            }))
            .on_click(cx.listener(|this, estados: &Vec<bool>, _, cx| {
                if let Some(f) = estados
                    .iter()
                    .position(|e| *e)
                    .and_then(|i| FiltroNfseRecebidas::TODOS.get(i))
                {
                    this.escolher_filtro(*f, cx);
                }
            }));
        let contagem = if self.lista.vazia() {
            String::new()
        } else {
            self.lista.contagem()
        };
        let esperando = self.fila.esperando(self.servicos.agora()).is_some();
        let buscando = self.buscando.is_some();
        h_flex()
            .gap_3()
            .items_center()
            .flex_wrap()
            .child(
                div().flex_1().min_w(px(200.)).max_w(px(340.)).child(
                    Input::new(&self.busca)
                        .id("nfse-recebidas-busca")
                        .prefix(Icon::new(IconName::Search).small()),
                ),
            )
            .child(filtro)
            .child(
                div()
                    .id("nfse-recebidas-contagem")
                    .text_sm()
                    .text_color(muted)
                    .child(contagem),
            )
            .child(div().flex_1())
            .child(
                Button::new("nfse-recebidas-buscar")
                    .label("Buscar notas novas")
                    .icon(IconName::RefreshCw)
                    .primary()
                    .small()
                    .loading(buscando)
                    .disabled(!self.pronta || esperando || buscando)
                    .on_click(cx.listener(|this, _, window, cx| this.buscar(window, cx))),
            )
            .child(
                Button::new("nfse-recebidas-atualizar")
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

    /// O aviso da numeracao: ANTES de qualquer outra coisa da tela, em destaque, com o que fazer e o botao que ajusta.
    fn aviso_da_numeracao(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = self.aviso.clone()?;
        let botao = Button::new("nfse-recebidas-ajustar-numeracao")
            .label(a.botao())
            .icon(IconName::Check)
            .primary()
            .small()
            .loading(self.ajustando)
            .disabled(self.ajustando)
            .on_click(cx.listener(|this, _, window, cx| this.pedir_a_numeracao(window, cx)));
        Some(aviso_com_botao(
            "nfse-recebidas-aviso-numeracao",
            Gravidade::Aviso,
            &a.titulo(),
            &a.texto(),
            Some(botao),
            cx,
        ))
    }

    /// O que a busca esta fazendo ou respondeu.
    fn avisos(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut v = Vec::new();
        if let Some(etapa) = self.buscando {
            v.push(
                h_flex()
                    .id("nfse-recebidas-buscando")
                    .gap_2()
                    .items_center()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(Icon::new(IconName::LoaderCircle))
                    .child(etapa.texto())
                    .into_any_element(),
            );
        }
        if let Some(d) = self.ultima_resposta.clone() {
            v.push(
                faixa(d.gravidade(), format!("{}. {}", d.titulo(), d.texto()), cx)
                    .id("nfse-recebidas-resultado-da-busca")
                    .into_any_element(),
            );
        }
        v
    }

    fn corpo_da_lista(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match self.carga.clone() {
            Carga::Nova | Carga::Carregando => lendo_a_pasta("nfse-recebidas-carregando", cx),
            Carga::Falha(texto) => v_flex()
                .id("nfse-recebidas-com-erro")
                .gap_3()
                .p_4()
                .child(faixa(Gravidade::Erro, texto, cx))
                .child(
                    h_flex().child(
                        Button::new("nfse-recebidas-tentar-de-novo-a-pasta")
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
                "Nenhuma nota de serviço recebida ainda",
                "Aqui aparecem as notas de serviço em que a sua empresa figura no Ambiente Nacional: os serviços que você contratou, as notas emitidas em seu nome por outro sistema e as de que você é intermediário. Use Buscar notas novas para pedi-las.",
                Vec::new(),
                cx,
            )
            .id("nfse-recebidas-vazia")
            .into_any_element(),
            Carga::Pronta if self.lista.sem_resultado() => estado_vazio(
                IconName::Search,
                "Nenhuma nota encontrada",
                "Nenhuma nota recebida bate com a busca e o filtro. Confira o texto ou limpe a busca.",
                vec![Button::new("nfse-recebidas-limpar-busca")
                    .label("Limpar a busca")
                    .outline()
                    .on_click(cx.listener(|this, _, window, cx| this.limpar_a_busca(window, cx)))
                    .into_any_element()],
                cx,
            )
            .id("nfse-recebidas-sem-resultado")
            .into_any_element(),
            Carga::Pronta => {
                let total = self.lista.quantas();
                v_flex()
                    .size_full()
                    .child(self.cabecalho_da_lista(cx))
                    .child(
                        div().flex_1().min_h_0().child(
                            uniform_list(
                                "nfse-recebidas-lista",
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
        let numeracao = self.aviso_da_numeracao(cx);
        let avisos = self.avisos(cx);
        let fila = linha_da_fila(
            "nfse-recebidas-ultima-busca",
            "nfse-recebidas-espera",
            self.fila.texto_da_ultima_busca(),
            self.fila.texto_da_espera(self.servicos.agora()),
            cx,
        );
        v_flex()
            .id("nfse-recebidas-coluna")
            .size_full()
            .overflow_y_scroll()
            .gap_3()
            .px_6()
            .py_4()
            .child(cabecalho(
                "Serviços (recebidas)",
                "As notas de serviço que o Ambiente Nacional guarda em nome da sua empresa. Só leitura: nada é enviado daqui.",
                cx,
            ))
            .children(numeracao)
            .children(self.numeracao_nao_lida.then(|| {
                faixa(
                    Gravidade::Aviso,
                    "Não foi possível ler na pasta de notas se outro sistema já usou a numeração desta empresa. Clique em Atualizar antes de emitir.",
                    cx,
                )
                .id("nfse-recebidas-numeracao-nao-lida")
            }))
            .child(self.barra(cx))
            .child(fila)
            .children(avisos)
            .child(div().flex_1().flex_shrink_0().min_h(px(360.)).child(corpo))
            .into_any_element()
    }

    fn painel_do_detalhe(&mut self, ao_lado: bool, cx: &mut Context<Self>) -> AnyElement {
        let corpo = self.corpo_do_detalhe(cx);
        let voltar = Button::new("nfse-recebidas-voltar-a-lista")
            .label("Voltar à lista")
            .icon(IconName::ChevronLeft)
            .outline()
            .small()
            .on_click(cx.listener(|this, _, _, cx| {
                this.detalhe_aberto = false;
                cx.notify();
            }));
        painel_do_detalhe(
            "nfse-recebidas-painel-do-detalhe",
            ao_lado,
            corpo,
            voltar,
            cx,
        )
    }

    /// O que falta configurar, com o botao que leva as Configuracoes.
    fn falta_configurar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        estado_vazio(
            IconName::Settings,
            "Falta configurar",
            "Para ver as notas de serviço recebidas, informe nas Configurações os dados do emitente, o certificado digital e a pasta das notas.",
            vec![Button::new("nfse-recebidas-ir-para-configuracoes")
                .label("Abrir as configurações")
                .icon(IconName::Settings)
                .primary()
                .on_click(
                    cx.listener(|_, _, _, cx| cx.emit(EventoNfseRecebidas::IrParaConfiguracoes)),
                )
                .into_any_element()],
            cx,
        )
        .id("nfse-recebidas-falta-configurar")
        .into_any_element()
    }
}

impl Render for TelaNfseRecebidas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let largura = window.viewport_size().width - px(LARGURA_DA_LATERAL);
        let ao_lado = largura >= px(LARGURA_PARA_DETALHE_AO_LADO);
        let base = div()
            .id("tela-nfse-recebidas")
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
