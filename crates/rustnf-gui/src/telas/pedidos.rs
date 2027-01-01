// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os pedidos que o assistente (um agente de IA) preparou: a lista (lida fora da linha da tela e desenhada so' no que cabe na
//! janela), a busca, o detalhe com a previa que a aplicacao montou, Confirmar e Recusar, e o Registro de quem pediu o que. A
//! janela le a MESMA pasta de notas que o servidor e o `rustnf mcp`: o que o assistente pede aparece aqui, e o que a pessoa
//! decide aqui o assistente ve. Confirmar executa pelo mesmo caminho da linha de comando (`rustnf_app::agente`). O que decide
//! mora em `modelo::agente_*`; ler, recusar e confirmar moram em `servicos::agente`.

use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use chrono::FixedOffset;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, ScrollStrategy,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _,
    UniformListScrollHandle, Window,
};
use rustnf_app::aguardando::Aguardando;
use rustnf_app::config::Config;
use rustnf_app::segredo::Segredo;

use super::notas::{Carga, LARGURA_PARA_DETALHE_AO_LADO};
use super::pecas::{cabecalho, estado_vazio, faixa};
use super::senha::DialogoSenha;
use crate::modelo::agente_desfecho::DesfechoDoPedido;
use crate::modelo::agente_detalhe::DetalheDoPedido;
use crate::modelo::agente_pedidos::{fuso_local, ListaDePedidos};
use crate::modelo::certificado::Gravidade;
use crate::servicos::Servicos;
use crate::telas::LARGURA_DA_LATERAL;

mod abas;
mod confirmar;
mod detalhe;
mod lista;
mod registro;
mod vendas;

use registro::EstadoDoRegistro;
use vendas::EstadoDasVendas;

/// De quanto em quanto tempo a tela le a pasta de novo (so' le o disco: nao fala com a rede).
const INTERVALO_DA_LEITURA: Duration = Duration::from_secs(30);

/// O que a tela pede a janela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EventoPedidos {
    /// Abrir as Configuracoes (o que falta configurar).
    IrParaConfiguracoes,
    /// Quantos pedidos esperam a confirmacao (o selo do menu e a linha do Inicio).
    Aguardando(usize),
    /// A confirmacao autorizou uma nota ou registrou um evento: as telas de notas leem a pasta de novo.
    NotaMudou,
    /// Abrir as Notas.
    IrParaNotas,
}

/// A aba aberta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Aba {
    /// A lista dos pedidos e o detalhe.
    Pedidos,
    /// O registro de quem pediu o que.
    Registro,
    /// As vendas do Stripe que nao viraram nota sozinhas.
    Vendas,
}

/// O que esta acontecendo de verdade na confirmacao.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Etapa {
    /// Abrindo o certificado.
    Certificado,
    /// Enviando e esperando a resposta.
    Enviando,
}

/// A confirmacao do pedido `id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Fase {
    /// Nada em andamento.
    Parada,
    /// Confirmando.
    Trabalhando {
        /// O pedido.
        id: String,
        /// Em que ponto.
        etapa: Etapa,
    },
    /// Terminou.
    Desfecho {
        /// O pedido.
        id: String,
        /// Como terminou.
        desfecho: DesfechoDoPedido,
    },
}

/// A tela dos pedidos do assistente.
pub(super) struct TelaPedidos {
    servicos: Arc<Servicos>,
    config: Config,
    /// A configuracao de outra empresa ou ambiente que chegou com uma confirmacao em andamento: vale quando ela terminar.
    pub(super) config_que_espera: Option<(Config, bool)>,
    /// A configuracao tem pasta de notas: sem isso a tela explica o que falta.
    pronta: bool,
    pub(super) carga: Carga,
    atualizando: bool,
    reler: bool,
    versao: u64,
    relogio_ligado: bool,
    fuso: FixedOffset,
    /// Os pedidos como foram lidos (o detalhe sai deles).
    pub(super) pedidos: Vec<Aguardando>,
    pub(super) lista: ListaDePedidos,
    busca: Entity<InputState>,
    /// O id do pedido escolhido.
    pub(super) escolhido: Option<String>,
    pub(super) detalhe: Option<DetalheDoPedido>,
    em_foco: Option<usize>,
    detalhe_aberto: bool,
    rolagem: UniformListScrollHandle,
    foco: FocusHandle,
    pub(super) aba: Aba,
    pub(super) registro: EstadoDoRegistro,
    pub(super) vendas: EstadoDasVendas,
    pub(super) fase: Fase,
    /// A recusa esta sendo escrita (o campo do motivo aparece no detalhe).
    pub(super) recusando: bool,
    pub(super) motivo: Entity<InputState>,
    pub(super) texto_do_motivo: String,
    recusando_agora: bool,
    limpando: bool,
    /// O que o ultimo "Limpar" ou "Recusar" respondeu.
    pub(super) aviso: Option<(Gravidade, String)>,
    senha_da_sessao: Option<Segredo>,
    senha_pedida: Option<(Entity<DialogoSenha>, String, bool)>,
    /// O limite que barra o pedido escolhido (id e texto), conferido ao abrir: Confirmar fica desligado.
    pub(super) limite_do_pedido: Option<(String, String)>,
    sub_senha: Option<Subscription>,
    _subs: Vec<Subscription>,
}

impl gpui_kit::EventEmitter<EventoPedidos> for TelaPedidos {}

impl TelaPedidos {
    pub(super) fn new(
        servicos: Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let busca = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Cliente, valor, quem pediu ou número do pedido")
        });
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
        let motivo =
            cx.new(|cx| InputState::new(window, cx).placeholder("Escreva o motivo da recusa"));
        let s2 = cx.subscribe_in(
            &motivo,
            window,
            |this, entrada, evento: &InputEvent, _, cx| {
                if matches!(evento, InputEvent::Change) {
                    this.texto_do_motivo = entrada.read(cx).value().to_string();
                    cx.notify();
                }
            },
        );
        Self {
            servicos,
            config: Config::default(),
            config_que_espera: None,
            pronta: false,
            carga: Carga::Nova,
            atualizando: false,
            reler: false,
            versao: 0,
            relogio_ligado: false,
            fuso: fuso_local(),
            pedidos: Vec::new(),
            lista: ListaDePedidos::default(),
            busca,
            escolhido: None,
            detalhe: None,
            em_foco: None,
            detalhe_aberto: false,
            rolagem: UniformListScrollHandle::new(),
            foco: cx.focus_handle(),
            aba: Aba::Pedidos,
            registro: EstadoDoRegistro::default(),
            vendas: EstadoDasVendas::default(),
            fase: Fase::Parada,
            recusando: false,
            motivo,
            texto_do_motivo: String::new(),
            recusando_agora: false,
            limpando: false,
            aviso: None,
            senha_da_sessao: None,
            senha_pedida: None,
            sub_senha: None,
            limite_do_pedido: None,
            _subs: vec![s1, s2],
        }
    }

    /// A janela entrega a configuracao (a efetiva) quando ela chega ou muda. `pronta`: ha pasta de notas.
    pub(super) fn definir_config(&mut self, config: Config, pronta: bool, cx: &mut Context<Self>) {
        let outro_emissor = crate::servicos::outro_emissor(&self.config, &config);
        // com a senha pedida, a confirmacao ja' comecou: digitada, ela sairia pela empresa nova
        if outro_emissor
            && (matches!(self.fase, Fase::Trabalhando { .. }) || self.senha_pedida.is_some())
        {
            self.config_que_espera = Some((config, pronta));
            return;
        }
        self.config_que_espera = None;
        if outro_emissor {
            self.senha_da_sessao = None;
        }
        let mudou = self.config.notas.pasta != config.notas.pasta;
        self.config = config;
        self.pronta = pronta;
        if pronta && (self.carga == Carga::Nova || mudou) {
            self.lista = ListaDePedidos::default();
            self.pedidos.clear();
            self.escolhido = None;
            self.detalhe = None;
            self.fase = Fase::Parada;
            self.registro = EstadoDoRegistro::default();
            self.vendas = EstadoDasVendas::default();
            self.recarregar(cx);
            self.ligar_o_relogio(cx);
        }
        cx.notify();
    }

    /// A troca que esperava a confirmacao terminar. Como ela terminou fica na tela: a pessoa ainda nao viu.
    fn trocar_se_terminou(&mut self, cx: &mut Context<Self>) {
        if matches!(self.fase, Fase::Trabalhando { .. }) || self.senha_pedida.is_some() {
            return;
        }
        let Some((config, pronta)) = self.config_que_espera.take() else {
            return;
        };
        let (a, b) = (&self.config.emitente, &config.emitente);
        let de = if (&a.cnpj, &a.cpf) == (&b.cnpj, &b.cpf) {
            "Pedido de antes da troca de ambiente"
        } else {
            "Pedido da empresa de antes"
        };
        let resposta = match &self.fase {
            Fase::Desfecho { desfecho, .. } => Some((
                desfecho.gravidade(),
                format!("{de}: {}. {}", desfecho.titulo(), desfecho.texto()),
            )),
            _ => None,
        };
        self.definir_config(config, pronta, cx);
        if resposta.is_some() {
            self.aviso = resposta;
        }
    }

    /// Le a pasta de novo a cada [`INTERVALO_DA_LEITURA`], enquanto a janela existir: o pedido que o assistente fizer
    /// aparece sozinho e o selo do menu se atualiza. So' le a pasta.
    fn ligar_o_relogio(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.relogio_ligado, true) {
            return;
        }
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(INTERVALO_DA_LEITURA).await;
            if this.update(cx, |t, cx| t.recarregar(cx)).is_err() {
                break;
            }
        })
        .detach();
    }

    /// Le a pasta de notas de novo, fora da tela. A lista, a busca e o pedido escolhido continuam como estavam.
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
                .background_spawn(async move { servicos.listar_pedidos(&config) })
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
                    Ok(pedidos) => {
                        this.fuso = fuso_local();
                        // o foco e' do pedido, nao da posicao: um pedido novo empurra os outros
                        let focado =
                            (this.em_foco).and_then(|i| this.lista.linha(i).map(|l| l.id.clone()));
                        this.lista = this.lista.recarregada(&pedidos, this.fuso);
                        this.em_foco = focado.and_then(|id| {
                            (0..this.lista.quantas())
                                .find(|i| this.lista.linha(*i).is_some_and(|l| l.id == id))
                        });
                        this.pedidos = pedidos;
                        this.carga = Carga::Pronta;
                        this.refazer_o_detalhe();
                        cx.emit(EventoPedidos::Aguardando(this.lista.aguardando()));
                        // a cada leitura da pasta, as vendas do Stripe tambem: o numero na aba fica em dia
                        this.carregar_vendas(cx);
                    }
                    Err(e) => this.carga = Carga::Falha(e.texto()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// O detalhe do pedido escolhido, a partir do que a ultima leitura trouxe. Pedido que sumiu (alguem limpou a pasta)
    /// fecha o detalhe.
    fn refazer_o_detalhe(&mut self) {
        let Some(id) = self.escolhido.clone() else {
            return;
        };
        match self.pedidos.iter().find(|a| a.id == id) {
            Some(a) => self.detalhe = Some(DetalheDoPedido::de(a, self.fuso)),
            None => {
                self.escolhido = None;
                self.detalhe = None;
                self.detalhe_aberto = false;
                self.recusando = false;
            }
        }
    }

    /// Confere, fora da tela, se o limite barra o pedido: o que a previa guardada nao diz (o dia anda).
    fn conferir_o_limite(&mut self, id: String, cx: &mut Context<Self>) {
        self.limite_do_pedido = None;
        let Some(a) = self.pedidos.iter().find(|a| a.id == id).cloned() else {
            return;
        };
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move { servicos.limite_que_barra(&config, &a) })
                .await;
            this.update(cx, |this, cx| {
                if this.escolhido.as_deref() == Some(id.as_str()) {
                    this.limite_do_pedido = r.map(|t| (id, t));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// O texto do limite que barra o pedido escolhido, se barra: o que a conferencia ao abrir achou ou o que a ultima
    /// confirmacao recusou.
    pub(super) fn texto_do_limite(&self) -> Option<String> {
        let id = self.escolhido.as_deref()?;
        if let Fase::Desfecho {
            id: de,
            desfecho: DesfechoDoPedido::AcimaDoLimite { texto },
        } = &self.fase
        {
            if de == id {
                return Some(texto.clone());
            }
        }
        self.limite_do_pedido
            .as_ref()
            .filter(|(i, _)| i == id)
            .map(|(_, t)| t.clone())
    }

    /// O pedido escolhido, como esta guardado.
    pub(super) fn pedido_escolhido(&self) -> Option<&Aguardando> {
        let id = self.escolhido.as_deref()?;
        self.pedidos.iter().find(|a| a.id == id)
    }

    // ---------------------------------------------------------------- lista

    /// Abre o detalhe do pedido na posicao `i` entre os visiveis.
    pub(super) fn abrir(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.lista.linha(i).map(|l| l.id.clone()) else {
            return;
        };
        self.em_foco = Some(i);
        if self.escolhido.as_deref() != Some(id.as_str()) {
            self.recusando = false;
            self.texto_do_motivo.clear();
            self.motivo.update(cx, |m, cx| m.set_value("", window, cx));
            self.aviso = None;
            if matches!(&self.fase, Fase::Desfecho { id: de, .. } if *de != id) {
                self.fase = Fase::Parada;
            }
        }
        self.escolhido = Some(id.clone());
        self.detalhe_aberto = true;
        self.refazer_o_detalhe();
        self.conferir_o_limite(id, cx);
        self.foco.focus(window, cx);
        cx.notify();
    }

    /// Poe de lado os pedidos que nao se leem e le a pasta de novo: um arquivo estragado escondia todos os outros.
    pub(super) fn tirar_os_estragados(&mut self, cx: &mut Context<Self>) {
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move { servicos.tirar_os_estragados(&config) })
                .await;
            this.update(cx, |this, cx| {
                match r {
                    Ok(_) => {
                        this.carga = Carga::Nova;
                        this.recarregar(cx);
                    }
                    Err(e) => this.carga = Carga::Falha(e.texto()),
                }
                cx.notify();
            })
            // CALADO-OK: a janela fechou no meio; nao ha tela para atualizar
            .ok();
        })
        .detach();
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
        if self.aba != Aba::Pedidos || self.recusando {
            return;
        }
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

    fn limpar_a_busca(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busca.update(cx, |e, cx| e.set_value("", window, cx));
        self.lista.definir_busca("");
        cx.notify();
    }

    // ---------------------------------------------------------------- recusar e limpar

    /// Abre o campo do motivo da recusa.
    pub(super) fn comecar_a_recusar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recusando = true;
        self.aviso = None;
        self.motivo.update(cx, |m, cx| {
            m.set_value("", window, cx);
        });
        self.texto_do_motivo.clear();
        cx.notify();
    }

    /// Fecha o campo do motivo sem recusar.
    pub(super) fn desistir_de_recusar(&mut self, cx: &mut Context<Self>) {
        self.recusando = false;
        self.texto_do_motivo.clear();
        cx.notify();
    }

    /// O motivo digitado serve (nao e' so' espaco)?
    pub(super) fn pode_recusar(&self) -> bool {
        !self.texto_do_motivo.trim().is_empty() && !self.recusando_agora
    }

    /// Recusa o pedido escolhido, com o motivo. Sem motivo nao faz nada.
    pub(super) fn recusar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.escolhido.clone() else {
            return;
        };
        if !self.pode_recusar() {
            return;
        }
        self.recusando_agora = true;
        window.refresh();
        cx.notify();
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        let motivo = self.texto_do_motivo.clone();
        cx.spawn_in(window, async move |this, cx| {
            let r = cx
                .background_spawn(async move { servicos.recusar_pedido(&config, &id, &motivo) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.recusando_agora = false;
                match r {
                    Ok(_) => {
                        this.recusando = false;
                        this.texto_do_motivo.clear();
                        this.motivo.update(cx, |m, cx| m.set_value("", window, cx));
                        this.aviso = Some((
                            Gravidade::Ok,
                            "Pedido recusado. O assistente vê o motivo.".into(),
                        ));
                    }
                    Err(e) => this.aviso = Some((Gravidade::Erro, e.texto())),
                }
                this.recarregar(cx);
                this.registro_mudou(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Apaga os pedidos decididos com mais de [`crate::servicos::DIAS_DOS_DECIDIDOS`] dias.
    pub(super) fn limpar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.limpando {
            return;
        }
        self.limpando = true;
        cx.notify();
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        cx.spawn_in(window, async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    servicos.limpar_pedidos(&config, crate::servicos::DIAS_DOS_DECIDIDOS)
                })
                .await;
            this.update_in(cx, |this, _, cx| {
                this.limpando = false;
                this.aviso = Some(match r {
                    Ok(0) => (
                        Gravidade::Neutro,
                        "Não havia pedido antigo para apagar.".into(),
                    ),
                    Ok(n) => (
                        Gravidade::Ok,
                        format!(
                            "{} apagado{}.",
                            crate::modelo::nfe_resultados::contagem(n, "pedido", "pedidos"),
                            if n == 1 { "" } else { "s" }
                        ),
                    ),
                    Err(e) => (Gravidade::Erro, e.texto()),
                });
                this.recarregar(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---------------------------------------------------------------- desenho

    fn barra(&mut self, cx: &mut Context<Self>) -> AnyElement {
        lista::barra(self, cx)
    }

    fn corpo_da_lista(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match self.carga.clone() {
            Carga::Nova | Carga::Carregando => {
                super::lista_recebidas::lendo_a_pasta("pedidos-carregando", cx)
            }
            Carga::Falha(texto) => {
                let estragado = texto == crate::servicos::PEDIDO_ESTRAGADO;
                v_flex()
                .id("pedidos-com-erro")
                .gap_3()
                .p_4()
                .child(faixa(Gravidade::Erro, texto, cx))
                .child(
                    h_flex().child(
                        gpui_kit::component::button::Button::new("pedidos-tentar-de-novo")
                            .label("Tentar de novo")
                            .icon(IconName::RefreshCw)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.carga = Carga::Nova;
                                this.recarregar(cx);
                            })),
                    ),
                )
                .when(estragado, |d| {
                    d.child(
                        h_flex().child(
                            gpui_kit::component::button::Button::new("pedidos-tirar-estragados")
                                .label("Pôr de lado o pedido estragado")
                                .outline()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.tirar_os_estragados(cx);
                                })),
                        ),
                    )
                })
                .into_any_element()
            }
            Carga::Pronta if self.lista.vazia() => estado_vazio(
                IconName::Bot,
                "Nenhum pedido do assistente",
                "Quando o seu assistente de IA preparar uma nota ou um cancelamento, o pedido aparece aqui para você conferir e confirmar. Nada é emitido sem a sua confirmação.",
                Vec::new(),
                cx,
            )
            .id("pedidos-vazia")
            .into_any_element(),
            Carga::Pronta if self.lista.sem_resultado() => estado_vazio(
                IconName::Search,
                "Nenhum pedido encontrado",
                "Nenhum pedido bate com a busca. Confira o texto ou limpe a busca.",
                vec![gpui_kit::component::button::Button::new("pedidos-limpar-busca")
                    .label("Limpar a busca")
                    .outline()
                    .on_click(cx.listener(|this, _, window, cx| this.limpar_a_busca(window, cx)))
                    .into_any_element()],
                cx,
            )
            .id("pedidos-sem-resultado")
            .into_any_element(),
            Carga::Pronta => {
                let total = self.lista.quantas();
                v_flex()
                    .size_full()
                    .child(lista::cabecalho_da_lista(cx))
                    .child(
                        div().flex_1().min_h_0().child(
                            gpui_kit::uniform_list(
                                "pedidos-lista",
                                total,
                                cx.processor(|this, intervalo: Range<usize>, _, cx| {
                                    intervalo
                                        .map(|i| lista::linha(this, i, cx))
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
        let abas = abas::abas(self, cx);
        let corpo = match self.aba {
            Aba::Pedidos => {
                let barra = self.barra(cx);
                let aviso = self.aviso.clone().map(|(g, t)| {
                    faixa(g, t, cx)
                        .id("pedidos-aviso")
                        .test_support()
                        .into_any_element()
                });
                let resumo = self.lista.aguardando();
                let lista = self.corpo_da_lista(cx);
                v_flex()
                    .size_full()
                    .gap_3()
                    .child(barra)
                    .when(resumo > 0, |d| {
                        d.child(
                            faixa(Gravidade::Aviso, format!("{}.", self.lista.resumo()), cx)
                                .id("pedidos-resumo"),
                        )
                    })
                    .children(aviso)
                    .child(div().flex_1().flex_shrink_0().min_h(px(360.)).child(lista))
                    .into_any_element()
            }
            Aba::Registro => registro::corpo(self, cx),
            Aba::Vendas => vendas::corpo(self, cx),
        };
        v_flex()
            .id("pedidos-coluna")
            .size_full()
            .overflow_y_scroll()
            .gap_3()
            .px_6()
            .py_4()
            .child(cabecalho(
                "Pedidos do assistente",
                "O que o seu assistente de IA preparou. Nada é emitido, cancelado ou enviado até você confirmar aqui.",
                cx,
            ))
            .child(abas)
            .child(corpo)
            .into_any_element()
    }

    /// O que falta configurar, com o botao que leva as Configuracoes.
    fn falta_configurar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        estado_vazio(
            IconName::Settings,
            "Falta a pasta de notas",
            "Os pedidos do assistente moram na pasta de notas, a mesma que o servidor e o rustnf mcp usam. Escolha a pasta nas Configurações para ver e confirmar os pedidos.",
            vec![gpui_kit::component::button::Button::new("pedidos-ir-para-configuracoes")
                .label("Abrir as configurações")
                .icon(IconName::Settings)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(EventoPedidos::IrParaConfiguracoes)))
                .into_any_element()],
            cx,
        )
        .id("pedidos-falta-configurar")
        .into_any_element()
    }
}

impl Render for TelaPedidos {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let largura = window.viewport_size().width - px(LARGURA_DA_LATERAL);
        let ao_lado = largura >= px(LARGURA_PARA_DETALHE_AO_LADO);
        let base = div()
            .id("tela-pedidos")
            .key_context("TelaNotas")
            .track_focus(&self.foco)
            .size_full()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                this.ao_apertar(ev.keystroke.key.as_str(), window, cx);
            }));
        if !self.pronta {
            return base.child(self.falta_configurar(cx));
        }
        if matches!(self.aba, Aba::Registro | Aba::Vendas) {
            return base.child(self.coluna_da_lista(cx));
        }
        if ao_lado {
            let lista = self.coluna_da_lista(cx);
            let detalhe = detalhe::painel(self, true, cx);
            base.child(
                h_flex()
                    .size_full()
                    .child(div().flex_1().min_w_0().h_full().child(lista))
                    .child(detalhe),
            )
        } else if self.detalhe_aberto && self.detalhe.is_some() {
            base.child(detalhe::painel(self, false, cx))
        } else {
            base.child(self.coluna_da_lista(cx))
        }
    }
}

/// O texto "carregando" que o Icon mostra enquanto roda: um icone girando nao e' animado no kit, so' o simbolo.
pub(super) fn trabalhando(
    texto: impl Into<gpui_kit::SharedString>,
    cx: &gpui_kit::App,
) -> gpui_kit::Div {
    h_flex()
        .gap_2()
        .items_center()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(Icon::new(IconName::LoaderCircle))
        .child(texto.into())
}
