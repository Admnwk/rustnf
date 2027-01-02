// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O caixa: a NFC-e (modelo 65) como a venda rapida do balcao. Busca o produto pelo codigo ou pelo nome (o cadastro de
//! produtos da NF-e), lista o cupom com o total grande, aceita desconto, CPF opcional e uma ou mais formas de pagamento com
//! troco, e emite com o teclado (Enter na busca poe o produto; Enter no valor recebido lanca o dinheiro; Ctrl+Enter emite).
//! Depois da autorizacao o cupom sai como arquivo e a tela ja esta pronta para a proxima venda.
//!
//! Marcacao de producao: em producao, a PRIMEIRA emissao da sessao do caixa pede "Entendo que a nota tem efeito fiscal" e
//! a marcacao vale ate a janela fechar ou o ambiente mudar. Por cupom o caixa ficaria lento; o que protege a pessoa de vender
//! sem querer em producao e' o selo vermelho do ambiente sempre a vista e o botao que so' habilita depois da marcacao. Sem
//! ela, nenhuma chamada sai. Sem clique duplo: com o envio em curso o botao nao faz nada.
//!
//! O que decide mora em `modelo::nfce_caixa` e `modelo::nfce_desfecho`; o que fala com disco, cofre e SEFAZ, em
//! `servicos::nfce`. Aqui so' o estado da tela e a ligacao dos eventos.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, ScrollHandle, SharedString,
    Subscription, Window,
};
use rustnf_app::config::Config;
use rustnf_app::nfce::Pendente;

use super::digitacao::{entrar_no_dinheiro, reescrever, sair_do_dinheiro};
use super::nfe_dialogo::{DialogoNfe, EventoDialogoNfe, Operacao};
use super::nfe_nova::ESPERA_DO_RASCUNHO;
use super::rascunho::{self, Alvo, Dela, Fez, Ultimo};
use super::senha::DialogoSenha;
use crate::modelo::ambiente::Ambiente;
use crate::modelo::mascara::{
    centavos_para_dinheiro, dinheiro_para_centavos, filtrar_dinheiro, formatar_documento,
    so_digitos,
};
use crate::modelo::nfce_caixa::{item_do_produto, quantidade_digitada, Cupom};
use crate::modelo::nfce_config::{ambiente_da_nfce, por_que_o_csc_trava_o_caixa, EstadoCsc};
use crate::modelo::nfce_desfecho::DesfechoCaixa;
use crate::modelo::nfce_rascunho;
use crate::modelo::nfe_fiscal::Pagamento;
use crate::modelo::nfe_lista::ARetomar;
use crate::modelo::nfe_nova::{como_escrever_a_quantidade, ContextoNfe};
use crate::modelo::nfe_produtos::{Cadastro, Produto};
use crate::servicos::Servicos;

mod desenho;
mod envio;

/// Tira do campo de dinheiro o que nao e' numero e devolve o texto que ficou.
fn filtrar_o_dinheiro(
    entrada: &Entity<InputState>,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> String {
    let t = entrada.read(cx).value().to_string();
    let normal = filtrar_dinheiro(&t);
    if normal != t {
        reescrever(entrada, &normal, window, cx);
    }
    normal
}

/// O que a tela pede a janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EventoCaixa {
    /// Abrir as Configuracoes, na secao NFC-e.
    IrParaConfiguracoes,
    /// A pasta mudou (nota emitida ou transmitida): a lista de Notas le de novo.
    NotaMudou,
    /// Abrir a lista de Notas, na aba NFC-e.
    IrParaNotas,
}

/// A etapa do envio que esta acontecendo de verdade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Etapa {
    /// Abrindo o certificado.
    Certificado,
    /// Falando com a SEFAZ.
    Enviando,
}

/// Onde o caixa esta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fase {
    /// Vendendo.
    Vendendo,
    /// Enviando o cupom.
    Enviando(Etapa),
}

/// O que a tela mostra: a venda ou o fechamento do caixa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Vista {
    /// A venda.
    Venda,
    /// "Fechar o caixa": as notas por transmitir.
    Fechamento,
}

/// O cupom (PDF) da ultima venda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EstadoDoCupom {
    /// Nada pedido.
    Parado,
    /// Gerando o arquivo.
    Gerando,
}

/// Os campos de texto do caixa.
pub(super) struct Entradas {
    pub(super) busca: Entity<InputState>,
    pub(super) quantidade: Entity<InputState>,
    pub(super) desconto: Entity<InputState>,
    pub(super) cpf: Entity<InputState>,
    pub(super) recebido: Entity<InputState>,
    pub(super) np_descricao: Entity<InputState>,
    pub(super) np_valor: Entity<InputState>,
    pub(super) np_ncm: Entity<InputState>,
}

/// O cupom aberto so' existe na tela.
const RASCUNHO_NAO_GRAVOU: &str = "Não foi possível guardar o rascunho do cupom na pasta de notas: se a janela fechar agora, o cupom aberto se perde.";

/// O cupom da tela esta' vazio, e o de antes continua na pasta.
const RASCUNHO_NAO_SAIU: &str = "Não foi possível apagar o rascunho do cupom anterior na pasta de notas: ele aparece de novo quando o Caixa reabrir.";

/// Poe o cupom no rascunho da pasta; vazio, tira o de `alvo`. O de outra venda que o `alvo` protege fica. Diz se conseguiu.
fn gravar_na_pasta(servicos: &Servicos, config: &Config, cupom: &Cupom, alvo: &Alvo) -> Fez {
    let arquivo = nfce_rascunho::ARQUIVO;
    let dela = || {
        servicos.ler_rascunho_caixa(config).map(|r| Dela {
            bytes: nfce_rascunho::codificar(&r),
            identidade: r.venda,
        })
    };
    if cupom.vazio() {
        return alvo.tirar(config, arquivo, dela, || {
            servicos.apagar_rascunho_caixa(config).is_ok()
        });
    }
    let novo = nfce_rascunho::codificar(cupom);
    alvo.gravar(config, arquivo, novo, dela, || {
        servicos.gravar_rascunho_caixa(config, cupom).is_ok()
    })
}

/// A tela do caixa.
pub(super) struct TelaCaixa {
    pub(super) servicos: Arc<Servicos>,
    pub(super) config: Config,
    /// A NFC-e pode ser usada: a configuracao comum completa mais a UF.
    pub(super) pronta: bool,
    pub(super) csc: EstadoCsc,
    pub(super) cupom: Cupom,
    pub(super) cadastro: Cadastro,
    pub(super) aviso_cadastro: Option<String>,
    /// O `aviso_cadastro` e' de uma leitura que falhou.
    pub(super) leitura_ruim: bool,
    /// O rascunho do cupom nao foi guardado na ultima vez (a janela nao tem console para o aviso).
    pub(super) aviso_rascunho: Option<String>,
    pub(super) contexto: ContextoNfe,
    pub(super) e: Entradas,
    pub(super) novo_aberto: bool,
    /// O produto novo esta' sendo gravado: o segundo clique criaria outro, com o codigo seguinte.
    pub(super) gravando_o_novo: bool,
    /// Abriram outro produto novo enquanto este gravava: o fim da gravacao nao fecha o formulario dele.
    outro_formulario: bool,
    pub(super) erro_do_novo: Option<String>,
    pub(super) fase: Fase,
    pub(super) vista: Vista,
    pub(super) desfecho: Option<DesfechoCaixa>,
    /// A configuracao com que a venda do `desfecho` saiu: a nota dela esta' naquela pasta.
    pub(super) config_do_desfecho: Config,
    /// A configuracao de outra empresa, pasta ou ambiente que chegou com uma venda a caminho.
    pub(super) config_que_espera: Option<(Config, bool)>,
    /// A troca de empresa espera porque o rascunho do cupom nao gravou: nada se emite ate' guardar ou descartar.
    pub(super) troca_presa: bool,
    pub(super) cupom_do_desfecho: EstadoDoCupom,
    /// O que a pessoa precisa saber do cupom gerado, com a chave da nota dele: o de outra venda nao aparece nesta.
    pub(super) aviso_do_cupom: Option<(String, &'static str)>,
    pub(super) erro: Option<String>,
    pub(super) chave_copiada: bool,
    pub(super) entendo: bool,
    pub(super) pendentes: Vec<Pendente>,
    pub(super) pendentes_lidos: bool,
    pub(super) dialogo: Entity<DialogoNfe>,
    pub(super) rolagem: ScrollHandle,
    pub(super) foco: FocusHandle,
    versao: u64,
    /// A maior `versao` ja gravada no rascunho: a gravacao em segundo plano que chega atrasada (mais velha) nao passa
    /// por cima da nova, nem ressuscita o rascunho apagado.
    pub(super) rascunho_gravado: Arc<std::sync::Mutex<u64>>,
    /// A `versao` do cupom que a pasta ja' tem (ou ja' nao tem, se ele ficou vazio).
    na_pasta: u64,
    /// A pessoa ainda nao viu o rascunho que a pasta pode ter: gravar por cima dele, so' se ela mandar.
    so_se_faltar: bool,
    /// O rascunho que esta tela gravou, ou leu, por ultimo.
    ultimo: Ultimo,
    /// O cupom foi esvaziado a' mao, e a pasta pode ter outro: e' a vez dele.
    pub(super) abrir_o_outro: bool,
    /// "Abrir o da pasta" ja' esta' lendo, desde esta versao da tela: o segundo clique nao le de novo.
    pub(super) abrindo: Option<u64>,
    /// A venda que acabou de sair da tela: o rascunho dela que ainda estiver na pasta nova nao volta.
    saiu: String,
    /// A ultima venda que virou nota.
    vendida: String,
    carregado: bool,
    senha_pedida: Option<Entity<DialogoSenha>>,
    sub_senha: Option<Subscription>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<EventoCaixa> for TelaCaixa {}

fn entrada(
    window: &mut Window,
    cx: &mut Context<TelaCaixa>,
    dica: &'static str,
) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(dica))
}

impl TelaCaixa {
    pub(super) fn new(
        servicos: Arc<Servicos>,
        dialogo: Entity<DialogoNfe>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let e = Entradas {
            busca: entrada(window, cx, "Código ou nome do produto"),
            quantidade: entrada(window, cx, "Qtd"),
            desconto: entrada(window, cx, "0,00"),
            cpf: entrada(window, cx, "000.000.000-00"),
            recebido: entrada(window, cx, "Valor recebido"),
            np_descricao: entrada(window, cx, "Nome do produto"),
            np_valor: entrada(window, cx, "0,00"),
            np_ncm: entrada(window, cx, "8 dígitos"),
        };
        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(
            &e.busca,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.confirmar_a_busca(window, cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &e.desconto,
            window,
            |this, entrada, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    this.cupom.desconto = filtrar_o_dinheiro(entrada, window, cx);
                    this.mudou(cx);
                }
                InputEvent::Focus => entrar_no_dinheiro(entrada, window, cx),
                // no envio o cupom e' o que esta' indo para a SEFAZ: so' muda vendendo
                InputEvent::Blur if this.vendendo() => {
                    this.cupom.desconto = sair_do_dinheiro(entrada, window, cx);
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &e.cpf,
            window,
            |this, entrada, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) {
                    let t = entrada.read(cx).value().to_string();
                    let digitos = so_digitos(&t, 11);
                    let normal = formatar_documento(&digitos);
                    if normal != t {
                        reescrever(entrada, &normal, window, cx);
                    }
                    this.cupom.cpf = digitos;
                    this.mudou(cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &e.recebido,
            window,
            |this, entrada, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    filtrar_o_dinheiro(entrada, window, cx);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.enter_no_recebido(window, cx),
                InputEvent::Focus => entrar_no_dinheiro(entrada, window, cx),
                InputEvent::Blur => {
                    sair_do_dinheiro(entrada, window, cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &e.np_valor,
            window,
            |_, entrada, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    filtrar_o_dinheiro(entrada, window, cx);
                }
                InputEvent::Focus => entrar_no_dinheiro(entrada, window, cx),
                InputEvent::Blur => {
                    sair_do_dinheiro(entrada, window, cx);
                }
                InputEvent::PressEnter { .. } => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &e.np_ncm,
            window,
            |this, entrada, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    let t = entrada.read(cx).value().to_string();
                    let digitos = so_digitos(&t, 8);
                    if digitos != t {
                        reescrever(entrada, &digitos, window, cx);
                    }
                }
                InputEvent::PressEnter { .. } => this.guardar_o_produto_novo(window, cx),
                _ => {}
            },
        ));
        // o que a retomada fez muda a pasta: o fechamento e a lista leem de novo
        subs.push(
            cx.subscribe_in(&dialogo, window, |this, _, _: &EventoDialogoNfe, _, cx| {
                this.recarregar_pendentes(cx);
                this.reler_o_desfecho(cx);
                cx.emit(EventoCaixa::NotaMudou);
            }),
        );
        Self {
            servicos,
            config: Config::default(),
            pronta: false,
            csc: EstadoCsc::Verificando,
            cupom: Cupom::default(),
            cadastro: Cadastro::default(),
            aviso_cadastro: None,
            leitura_ruim: false,
            aviso_rascunho: None,
            contexto: ContextoNfe::de_config(&Config::default(), chrono::NaiveDate::default(), 1),
            e,
            novo_aberto: false,
            gravando_o_novo: false,
            outro_formulario: false,
            erro_do_novo: None,
            fase: Fase::Vendendo,
            vista: Vista::Venda,
            desfecho: None,
            config_do_desfecho: Config::default(),
            config_que_espera: None,
            troca_presa: false,
            cupom_do_desfecho: EstadoDoCupom::Parado,
            aviso_do_cupom: None,
            erro: None,
            chave_copiada: false,
            entendo: false,
            pendentes: Vec::new(),
            pendentes_lidos: false,
            dialogo,
            rolagem: ScrollHandle::new(),
            foco: cx.focus_handle(),
            versao: 0,
            rascunho_gravado: Arc::default(),
            na_pasta: 0,
            so_se_faltar: true,
            ultimo: Ultimo::default(),
            abrir_o_outro: false,
            abrindo: None,
            saiu: String::new(),
            vendida: String::new(),
            carregado: false,
            senha_pedida: None,
            sub_senha: None,
            _subs: subs,
        }
    }

    /// O ambiente da NFC-e em vigor.
    pub(super) fn ambiente(&self) -> Ambiente {
        ambiente_da_nfce(&self.config.nfce)
    }

    /// Em producao o envio pede a marcacao (uma vez por sessao do caixa).
    pub(super) fn exige_efeito_fiscal(&self) -> bool {
        self.ambiente() == Ambiente::Producao
    }

    /// A janela entrega a configuracao que vale (a efetiva) quando ela chega ou muda. A tela nasce ANTES dela: nada que dependa
    /// do emitente, da pasta ou do ambiente e' decidido no construtor.
    pub(super) fn definir_config(
        &mut self,
        config: Config,
        pronta: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mudou_o_ambiente = self.config.nfce.ambiente != config.nfce.ambiente;
        // a venda a caminho e' da empresa e da pasta em que nasceu: a configuracao nova vale quando ela terminar
        // com a senha pedida, o envio ja' comecou: digitada, ela enviaria pela empresa nova
        if (!self.vendendo() || self.senha_pedida.is_some())
            && crate::servicos::outro_emissor(&self.config, &config)
        {
            self.config_que_espera = Some((config, pronta));
            cx.notify();
            return;
        }
        self.config_que_espera = None;
        let mudou_a_pasta = crate::servicos::outra_pasta(&self.config, &config);
        // o cupom aberto e' da empresa de antes: fica no rascunho dela, e o caixa abre o da pasta nova. Se a pasta dela nao grava, a
        // troca espera a pessoa decidir: com a empresa nova por baixo, a venda de uma sairia pela outra
        let outra_empresa = crate::servicos::outra_empresa(&self.config, &config);
        let sai_de_uma = outra_empresa && crate::servicos::tem_empresa(&self.config);
        let com_cupom_dela = sai_de_uma && !self.cupom.vazio();
        if mudou_a_pasta
            && crate::servicos::tem_empresa(&self.config)
            && self.cupom.vazio()
            && self.rascunho_por_gravar()
            && !self.gravar_rascunho_agora(rascunho::PRAZO)
        {
            // vendido ou esvaziado um instante antes, e o rascunho continua na pasta de antes
            super::troca_presa::avisar_que_ficou(window, cx);
        }
        // a mesma empresa em outra pasta: o cupom aberto vai para a pasta nova, que e' a unica que se le depois
        let leva = mudou_a_pasta && !outra_empresa && !self.cupom.vazio();
        if com_cupom_dela {
            self.cupom.venda();
            if !self.gravar_rascunho_agora(rascunho::PRAZO) {
                self.troca_presa = true;
                self.config_que_espera = Some((config, pronta));
                cx.notify();
                return;
            }
        }
        self.troca_presa = false;
        if outra_empresa && self.novo_aberto {
            self.largar_o_produto_novo(window, cx);
        }
        if mudou_a_pasta && (self.carregado || com_cupom_dela) {
            // a mesma empresa que so' mudou a pasta segue com tudo o que estava aberto
            if outra_empresa {
                self.cupom = Cupom::default();
                self.aviso_do_cupom = None;
                self.aviso_rascunho = None;
                self.sincronizar_os_campos(window, cx);
                // o desfecho da ultima venda fica na tela: quem trocou de empresa com ela a caminho ainda nao o viu
                self.entendo = false;
            }
            self.pendentes.clear();
            self.pendentes_lidos = false;
        }
        if mudou_a_pasta && self.cupom.vazio() {
            // o que estava agendado era da pasta de antes: nao apaga o rascunho que a nova tem
            self.versao += 1;
            self.na_pasta = self.versao;
        }
        self.config = config;
        self.pronta = pronta;
        if mudou_a_pasta {
            self.so_se_faltar = true;
        }
        if leva {
            self.agendar_rascunho(cx);
        }
        // a pasta nova pode chegar antes de a configuracao dela ficar pronta: le quando ficar
        self.carregado &= !mudou_a_pasta;
        if mudou_o_ambiente {
            self.entendo = false;
        }
        if pronta && !self.carregado {
            self.carregar(false, window, cx);
        } else if pronta {
            self.atualizar_o_contexto(cx);
        }
        cx.notify();
    }

    /// A troca de empresa que esperava: o envio terminou, ou a pessoa mandou guardar de novo.
    pub(super) fn aplicar_a_config_que_espera(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((config, pronta)) = self.config_que_espera.take() {
            self.definir_config(config, pronta, window, cx);
        }
    }

    /// "Tentar guardar de novo": guardou, troca.
    pub(super) fn guardar_e_trocar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cupom.vazio() {
            // esvaziada a' mao, nao ha' o que guardar: o rascunho gravado antes tambem sai
            return self.descartar_e_trocar(window, cx);
        }
        // foi a pessoa que mandou: passa por cima do que houver na pasta
        self.so_se_faltar = false;
        self.aplicar_a_config_que_espera(window, cx);
    }

    /// "Descartar e trocar de empresa": o cupom que nao se guardou sai da tela.
    pub(super) fn descartar_e_trocar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.troca_presa || !self.vendendo() {
            return;
        }
        // a troca apaga o rascunho gravado antes, e avisa se a pasta nao deixar
        self.limpar(window, cx);
        self.aplicar_a_config_que_espera(window, cx);
    }

    /// Le fora da tela o que mora na pasta e no cofre: o cadastro de produtos, o rascunho (so' na primeira vez), o contexto, o
    /// CSC e as notas por transmitir. `no_lugar`: a pessoa mandou abrir o rascunho da pasta no lugar do cupom da tela.
    pub(super) fn carregar(&mut self, no_lugar: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.carregado = true;
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        let (versao, soltos) = (self.versao, self.soltos(cx));
        cx.spawn_in(window, async move |this, cx| {
            let (s, c) = (Arc::clone(&servicos), config.clone());
            let lido = cx
                .background_spawn(async move {
                    (
                        s.ler_produtos(&c),
                        s.ler_rascunho_caixa(&c),
                        s.contexto_do_caixa(&c),
                        s.estado_do_csc(&c),
                        s.pendentes_nfce(&c).ok(),
                    )
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                // clicou, mexeu e clicou de novo: quem responde e' a leitura do ultimo clique
                let do_ultimo = this.abrindo == Some(versao);
                if no_lugar && do_ultimo {
                    this.abrindo = None;
                }
                // a pasta mudou de novo enquanto se lia: o cupom e o cadastro sao de outra
                if crate::servicos::outra_pasta(&this.config, &config) {
                    return;
                }
                let (produtos, rascunho, contexto, csc, pendentes) = lido;
                this.cadastro = produtos.cadastro;
                this.aviso_cadastro = produtos.aviso;
                this.leitura_ruim = !produtos.lida;
                if this.config == config {
                    this.contexto = contexto;
                    this.csc = csc;
                }
                if let Some(p) = pendentes {
                    this.pendentes = p;
                    this.pendentes_lidos = true;
                }
                // a venda que acabou de sair pode ainda estar na pasta nova: nao volta
                let mudou = no_lugar && (this.versao != versao || this.soltos(cx) != soltos);
                let volta = |r: &Cupom| {
                    if no_lugar {
                        return this.vendendo() && !mudou;
                    }
                    let lido = Dela {
                        identidade: r.venda.clone(),
                        bytes: nfce_rascunho::codificar(r),
                    };
                    this.cupom.vazio() && this.alvo().volta(&lido)
                };
                let volta = rascunho.filter(volta);
                if mudou && do_ultimo {
                    rascunho::avisar_que_a_tela_mudou(window, cx);
                } else if !mudou && no_lugar && volta.is_none() {
                    rascunho::avisar_que_nao_abriu(window, cx);
                }
                if let Some(r) = volta {
                    this.ja_escolheu();
                    this.so_se_faltar = false;
                    this.aviso_rascunho = None;
                    // a gravacao que esperava era do cupom que saiu da tela
                    this.versao += 1;
                    this.ultimo.guardou(nfce_rascunho::codificar(&r));
                    this.cupom = r;
                    // o que veio da pasta ja' esta' nela: fechar a janela nao o grava por cima do de outra janela
                    this.na_pasta = this.versao;
                    this.sincronizar_os_campos(window, cx);
                }
                this.seguir_a_classificacao(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Poe nos campos de texto o que o cupom guarda (depois de restaurar o rascunho ou de limpar).
    pub(super) fn sincronizar_os_campos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let desconto = self.cupom.desconto.clone();
        let cpf = formatar_documento(&self.cupom.cpf);
        let cpf = if self.cupom.cpf.is_empty() {
            String::new()
        } else {
            cpf
        };
        self.e
            .desconto
            .update(cx, |s, cx| s.set_value(desconto, window, cx));
        self.e.cpf.update(cx, |s, cx| s.set_value(cpf, window, cx));
        for e in [&self.e.recebido, &self.e.busca, &self.e.quantidade] {
            e.update(cx, |s, cx| s.set_value("", window, cx));
        }
    }

    /// O que esta' digitado e ainda nao entrou no cupom.
    fn soltos(&self, cx: &App) -> [SharedString; 3] {
        [&self.e.recebido, &self.e.busca, &self.e.quantidade].map(|e| e.read(cx).value())
    }

    /// O contexto (regime, numero, hoje) e o CSC de novo, fora da tela.
    pub(super) fn atualizar_o_contexto(&mut self, cx: &mut Context<Self>) {
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    (
                        servicos.contexto_do_caixa(&config),
                        servicos.estado_do_csc(&config),
                        config,
                    )
                })
                .await;
            this.update(cx, |this, cx| {
                // a configuracao mudou enquanto se lia, e a leitura dela vem ai': o regime de uma empresa nao vale para outra
                if this.config != r.2 {
                    return;
                }
                this.contexto = r.0;
                this.csc = r.1;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Os itens do cupom ficam com a classificacao do IBS/CBS que o cadastro tem agora.
    pub(super) fn seguir_a_classificacao(&mut self, cx: &mut Context<Self>) {
        if self.vendendo() && self.cadastro.seguir(&mut self.cupom.itens, &self.contexto) {
            // nao foi a pessoa que mexeu
            self.agendar_rascunho(cx);
            cx.notify();
        }
    }

    /// Le o cadastro de produtos de novo, fora da tela: o preco mudado em Produtos vale na proxima venda.
    pub(super) fn reler_o_cadastro(&mut self, cx: &mut Context<Self>) {
        if !self.pronta {
            return;
        }
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.spawn(async move |this, cx| {
            let (lido, config) = cx
                .background_spawn(async move { (servicos.ler_produtos(&config), config) })
                .await;
            this.update(cx, |this, cx| {
                // a pasta mudou enquanto se lia: os produtos sao da outra, e a leitura desta vem ai'
                if crate::servicos::outra_pasta(&this.config, &config) {
                    return;
                }
                (this.cadastro).receber(lido, &mut this.aviso_cadastro, &mut this.leitura_ruim);
                this.seguir_a_classificacao(cx);
                cx.notify();
            })
            // CALADO-OK: a tela fechou antes da leitura terminar, e ninguem ve o cadastro
            .ok();
        })
        .detach();
    }

    /// Le de novo as notas por transmitir, fora da tela.
    pub(super) fn recarregar_pendentes(&mut self, cx: &mut Context<Self>) {
        if !self.pronta {
            return;
        }
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.spawn(async move |this, cx| {
            let (r, config) = cx
                .background_spawn(async move { (servicos.pendentes_nfce(&config), config) })
                .await;
            this.update(cx, |this, cx| {
                if crate::servicos::outra_pasta(&this.config, &config) {
                    return;
                }
                if let Ok(p) = r {
                    this.pendentes = p;
                    this.pendentes_lidos = true;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// O aviso da venda que esperava a SEFAZ, depois de a pessoa retomar: autorizada, ele diz isso (e nao mais "transmita ate'").
    fn reler_o_desfecho(&mut self, cx: &mut Context<Self>) {
        let Some(chave) = self
            .desfecho
            .as_ref()
            .filter(|d| d.deixa_pendente())
            .and_then(|d| d.chave().map(str::to_owned))
        else {
            return;
        };
        // depois de trocar de empresa ou de pasta, a nota pode nao estar na de agora, e isso nao quer dizer nada
        let servicos = Arc::clone(&self.servicos);
        let (agora, da_venda) = (self.config.clone(), self.config_do_desfecho.clone());
        cx.spawn(async move |this, cx| {
            let c = chave.clone();
            let novo = cx
                .background_spawn(async move {
                    let config = servicos.config_da_nota_nfce(agora, da_venda, &c)?;
                    servicos.desfecho_da_nfce(&config, &c)
                })
                .await;
            this.update(cx, |this, cx| {
                // outra venda pode ter tomado o aviso enquanto se lia
                let a_mesma = this.desfecho.as_ref().and_then(|d| d.chave()) == Some(&chave);
                if !a_mesma {
                    return;
                }
                match novo {
                    Ok(None) => return,
                    Ok(Some(d)) => this.desfecho = Some(d),
                    // o aviso de antes fica, mas ele pode ja' nao valer
                    Err(e) => {
                        this.erro = Some(format!(
                            "Não deu para ver como ficou a nota da última venda. {} Confira em Notas.",
                            e.texto()
                        ));
                    }
                }
                cx.notify();
            })
            // CALADO-OK: a janela fechou no meio; nao ha tela para atualizar
            .ok();
        })
        .detach();
    }

    // ---------------------------------------------------------------- o cupom

    /// O cupom mudou: o rascunho e' agendado.
    pub(super) fn mudou(&mut self, cx: &mut Context<Self>) {
        // esvaziado, o cupom ja e' outra venda: na gravacao adiada, o produto posto antes dela herdaria a identidade
        let vazio = self.cupom.vazio();
        if vazio {
            self.esquecer_a_venda();
        }
        self.agendar_rascunho(cx);
        cx.notify();
    }

    /// O cupom ficou vazio: a venda dele saiu da tela.
    fn esquecer_a_venda(&mut self) {
        if !self.cupom.venda.is_empty() {
            self.saiu = std::mem::take(&mut self.cupom.venda);
        }
    }

    /// O rascunho da venda da tela; vazia, o da que acabou de sair dela.
    fn alvo(&self) -> Alvo {
        let minha = if self.cupom.venda.is_empty() {
            &self.saiu
        } else {
            &self.cupom.venda
        };
        Alvo {
            minha: minha.clone(),
            vendida: !minha.is_empty() && *minha == self.vendida,
            so_se_faltar: self.so_se_faltar,
            ultimo: self.ultimo.clone(),
        }
    }

    /// "Ficar com o da tela": a pessoa mandou, e o cupom passa por cima do que a pasta tem.
    pub(super) fn ficar_com_o_da_tela(&mut self, cx: &mut Context<Self>) {
        self.ja_escolheu();
        self.so_se_faltar = false;
        self.aviso_rascunho = None;
        self.versao += 1;
        self.gravar_rascunho(cx);
        cx.notify();
    }

    /// "Abrir o da pasta": ele toma o lugar do cupom da tela, se der para ler.
    pub(super) fn abrir_o_da_pasta(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.vendendo() && self.abrindo != Some(self.versao) {
            self.abrindo = Some(self.versao);
            self.carregar(true, window, cx);
        }
    }

    fn agendar_rascunho(&mut self, cx: &mut Context<Self>) {
        self.versao += 1;
        let versao = self.versao;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ESPERA_DO_RASCUNHO).await;
            this.update(cx, |this, cx| {
                if this.versao == versao {
                    this.gravar_rascunho(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// O que dizer da gravacao do rascunho que falhou.
    fn aviso_da_falha(vazio: bool, fez: Fez) -> Option<String> {
        match fez {
            Fez::Sim => None,
            _ if vazio => Some(RASCUNHO_NAO_SAIU.into()),
            Fez::Ocupada => Some(rascunho::PASTA_OCUPADA.into()),
            Fez::Nao => Some(RASCUNHO_NAO_GRAVOU.into()),
        }
    }

    /// Grava (ou apaga, se o cupom esta' vazio) o rascunho AGORA, esperando ate' `prazo`, como a gravacao mais nova: sobe a `versao` (o
    /// agendamento pendente nao grava), e a tarefa de segundo plano que ainda leva o cupom antigo (sem a venda) e' descartada em vez
    /// de sobrescrever o arquivo. O cupom vai com a identidade da venda: reaberto, ele e' a mesma venda.
    pub(super) fn gravar_rascunho_agora(&mut self, prazo: Duration) -> bool {
        self.versao += 1;
        if !self.cupom.vazio() {
            self.cupom.venda();
        }
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        let (cupom, vazio) = (self.cupom.clone(), self.cupom.vazio());
        let alvo = self.alvo();
        let fez = rascunho::agora(&self.rascunho_gravado, self.versao, prazo, move || {
            gravar_na_pasta(&servicos, &config, &cupom, &alvo)
        });
        let gravou = fez == Fez::Sim;
        if gravou {
            self.na_pasta = self.versao;
            self.so_se_faltar &= vazio;
        }
        self.aviso_rascunho = Self::aviso_da_falha(vazio, fez);
        gravou
    }

    /// O cupom na pasta, com a identidade da venda, ANTES de qualquer envio. O que a pasta tem de outra venda fica: a pessoa escolhe
    /// primeiro. O erro e' a frase para a tela, e nada se envia.
    fn gravar_antes_do_envio(&mut self) -> Result<(), String> {
        if self.gravar_rascunho_agora(rascunho::PRAZO_DA_VENDA) {
            return Ok(());
        }
        Err(if self.pasta_ocupada() {
            rascunho::ESCOLHA_ANTES.into()
        } else {
            envio::SEM_RASCUNHO.into()
        })
    }

    /// A pessoa escolheu: o pedido de escolher sai da linha de erro.
    fn ja_escolheu(&mut self) {
        self.erro.take_if(|e| e == rascunho::ESCOLHA_ANTES);
    }

    /// O que a pasta tem e' outro rascunho (ou nao se sabe), e o cupom da tela nao passou por cima dele.
    pub(super) fn pasta_ocupada(&self) -> bool {
        self.aviso_rascunho.as_deref() == Some(rascunho::PASTA_OCUPADA)
    }

    /// A pasta ainda nao tem o cupom que esta' na tela; vazio, ela ainda tem o de antes.
    pub(super) fn rascunho_por_gravar(&self) -> bool {
        self.vendendo() && self.na_pasta < self.versao
    }

    /// Grava (ou apaga, se o cupom voltou a ficar vazio) o rascunho, fora da tela.
    fn gravar_rascunho(&mut self, cx: &mut Context<Self>) {
        if !self.pronta {
            return;
        }
        // a identidade vai ao disco com o primeiro rascunho: duas janelas com o mesmo rascunho sao a mesma venda
        if self.cupom.vazio() {
            self.esquecer_a_venda();
        } else {
            self.cupom.venda();
        }
        let (servicos, config, cupom, versao, gravado) = (
            Arc::clone(&self.servicos),
            self.config.clone(),
            self.cupom.clone(),
            self.versao,
            Arc::clone(&self.rascunho_gravado),
        );
        let (vazio, so_se_faltar, alvo) = (cupom.vazio(), self.so_se_faltar, self.alvo());
        cx.spawn(async move |this, cx| {
            let fez = cx
                .background_spawn(async move {
                    // uma gravacao por vez, e so' se esta for a mais nova (a ordem das tarefas nao e' garantida)
                    rascunho::na_vez(&gravado, versao, || {
                        gravar_na_pasta(&servicos, &config, &cupom, &alvo)
                    })
                })
                .await;
            let Some(fez) = fez else {
                // descartada: nao diz nada sobre o rascunho (o aviso e' da gravacao mais nova)
                return;
            };
            // o rascunho e' so' a rede de seguranca do cupom aberto: se nao grava, o cupom segue na tela com um aviso
            // (antes ia ao stderr, que a janela nao mostra)
            this.update(cx, |this, cx| {
                let gravou = fez == Fez::Sim;
                if gravou {
                    this.na_pasta = this.na_pasta.max(versao);
                }
                if this.versao != versao {
                    // o cupom ja' e' outro, e a gravacao dele vem ai'
                    return;
                }
                if vazio && so_se_faltar {
                    // esvaziado a' mao: o que a pasta tem de outra venda continua la', e a tela o mostra
                    this.abrir_o_outro = true;
                    cx.notify();
                } else {
                    this.so_se_faltar &= !gravou;
                }
                let aviso = Self::aviso_da_falha(vazio, fez);
                if this.aviso_rascunho != aviso {
                    this.aviso_rascunho = aviso;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Enter na busca: poe o primeiro produto; sem achar nada, oferece cadastrar o que foi digitado.
    fn confirmar_a_busca(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.fase, Fase::Vendendo) {
            return;
        }
        let texto = self.e.busca.read(cx).value().trim().to_string();
        if texto.is_empty() {
            return;
        }
        // o codigo exato ganha da busca por nome
        let exato = self
            .cadastro
            .produtos
            .iter()
            .position(|p| p.codigo.eq_ignore_ascii_case(&texto));
        let primeiro = exato.or_else(|| self.cadastro.indices(&texto, 1).first().copied());
        match primeiro {
            Some(i) => self.adicionar_do_cadastro(i, window, cx),
            None => self.abrir_o_cadastro_novo(texto, window, cx),
        }
    }

    /// Poe o produto `i` do cadastro no cupom, na quantidade do campo (vazio = 1).
    pub(super) fn adicionar_do_cadastro(
        &mut self,
        i: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.vendendo() {
            return;
        }
        let Some(p) = self.cadastro.produtos.get(i).cloned() else {
            return;
        };
        let q = self.e.quantidade.read(cx).value().to_string();
        let Some(q) = quantidade_digitada(&q) else {
            self.erro = Some(format!(
                "A quantidade não serve. {}",
                como_escrever_a_quantidade(&q)
            ));
            cx.notify();
            return;
        };
        self.erro = None;
        self.desfecho_some_se_nao_pendente();
        self.cupom.adicionar(item_do_produto(&p), q);
        for e in [&self.e.busca, &self.e.quantidade] {
            e.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.mudou(cx);
    }

    /// O cupom so' muda vendendo: durante o envio ele e' o que esta indo para a SEFAZ (antes um item posto ou tirado no
    /// meio sumia com a venda feita, ou entrava calado na nova tentativa).
    pub(super) fn vendendo(&self) -> bool {
        matches!(self.fase, Fase::Vendendo)
    }

    /// Uma venda nova apaga o aviso da anterior, menos o que ainda pede acao (nota sem resposta ou off-line).
    fn desfecho_some_se_nao_pendente(&mut self) {
        if self.desfecho.as_ref().is_some_and(|d| !d.deixa_pendente()) {
            self.desfecho = None;
        }
    }

    pub(super) fn mudar_quantidade(&mut self, i: usize, delta: i64, cx: &mut Context<Self>) {
        if !self.vendendo() {
            return;
        }
        self.cupom.mudar_quantidade(i, delta);
        self.mudou(cx);
    }

    pub(super) fn tirar_item(&mut self, i: usize, cx: &mut Context<Self>) {
        if !self.vendendo() {
            return;
        }
        self.cupom.tirar(i);
        self.mudou(cx);
    }

    /// Enter no valor recebido lanca o dinheiro; com o campo vazio, o que falta. Logo depois de um dinheiro ele nao lanca nada: o
    /// segundo Enter de quem digitou 20 num cupom de 50 punha 30 que o cliente nao deu, e a tela dizia "sem troco".
    fn enter_no_recebido(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let vazio = self.e.recebido.read(cx).value().trim().is_empty();
        let ultimo = self.cupom.pagamentos.last().map(|p| p.forma);
        if vazio && ultimo == Some(Pagamento::Dinheiro) {
            return;
        }
        self.pagar(Pagamento::Dinheiro, window, cx);
    }

    /// Lanca um pagamento: o valor do campo "recebido" ou, vazio, o que falta.
    pub(super) fn pagar(&mut self, forma: Pagamento, window: &mut Window, cx: &mut Context<Self>) {
        if !self.vendendo() {
            return;
        }
        let texto = self.e.recebido.read(cx).value().to_string();
        // vazio ou 0 = o que falta; texto que nao e' valor e' recusado (antes virava 0 e lancava o que falta, calado)
        let centavos = if texto.trim().is_empty() {
            0
        } else if let Some(c) = dinheiro_para_centavos(&texto).filter(|c| *c >= 0) {
            c
        } else {
            self.erro = Some("O valor recebido não é um valor em reais (ex.: 50 ou 50,00).".into());
            cx.notify();
            return;
        };
        self.erro = None;
        if self.cupom.pagar(forma, centavos) {
            self.e
                .recebido
                .update(cx, |s, cx| s.set_value("", window, cx));
            self.mudou(cx);
        }
    }

    pub(super) fn tirar_pagamento(&mut self, i: usize, cx: &mut Context<Self>) {
        if !self.vendendo() {
            return;
        }
        self.cupom.tirar_pagamento(i);
        self.mudou(cx);
    }

    /// "Corrigir esta venda": traz a NFC-e off-line recusada para o cupom, com o cadastro de produtos relido (e' nele que se
    /// corrige o dado fiscal). Um cupom aberto nao se perde: a correcao espera ele sair.
    pub(super) fn corrigir_a_recusada(
        &mut self,
        chave: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.vendendo() {
            return;
        }
        if !self.cupom.vazio() {
            self.erro =
                Some("Há um cupom aberto: emita-o, ou tire os itens, o desconto, o CPF e os pagamentos dele, antes de corrigir a nota.".into());
            self.vista = Vista::Venda;
            cx.notify();
            return;
        }
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.spawn_in(window, async move |this, cx| {
            let (lido, r, config) = cx
                .background_spawn(async move {
                    let lido = servicos.ler_produtos(&config);
                    let r = if lido.lida {
                        servicos.corrigir_nfce(&config, &chave, &lido.cadastro.produtos)
                    } else {
                        Err(crate::servicos::ErroTela::Valor(
                            "O cadastro de produtos não se lê agora, e é nele que se corrige o cupom: tente de novo.".into(),
                        ))
                    };
                    (lido, r, config)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                // o cupom da outra pasta sairia pela empresa de agora
                if crate::servicos::outra_pasta(&this.config, &config) {
                    this.erro = Some("A pasta de notas mudou enquanto a nota era lida: escolha de novo a nota a corrigir.".into());
                    cx.notify();
                    return;
                }
                (this.cadastro).receber(lido, &mut this.aviso_cadastro, &mut this.leitura_ruim);
                // o cupom comecado enquanto a nota era lida ganha: nada se sobrescreve
                if this.vendendo() && this.cupom.vazio() {
                    this.desfecho = None;
                    match r {
                        Ok((cupom, avisos)) => {
                            this.cupom = cupom;
                            this.erro = (!avisos.is_empty()).then(|| avisos.join(" "));
                            this.sincronizar_os_campos(window, cx);
                            this.mudou(cx);
                        }
                        Err(e) => this.erro = Some(e.texto()),
                    }
                    this.vista = Vista::Venda;
                }
                cx.notify();
            })
            // CALADO-OK: a janela fechou antes de a leitura acabar, nao ha tela para mostrar
            .ok();
        })
        .detach();
    }

    /// Esvazia o cupom (e apaga o rascunho): a proxima venda.
    pub(super) fn limpar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ultimo.descartou(nfce_rascunho::codificar(&self.cupom));
        self.esquecer_a_venda();
        self.cupom = Cupom::default();
        self.sincronizar_os_campos(window, cx);
        self.mudou(cx);
        if self.so_se_faltar {
            // a pasta mudou com o cupom aberto, e pode ja' ter o de outra venda: sai so' o desta, e e' a vez do outro
            self.carregar(false, window, cx);
        }
    }

    // ---------------------------------------------------------------- produto novo

    fn abrir_o_cadastro_novo(
        &mut self,
        texto: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.novo_aberto = true;
        self.outro_formulario = self.gravando_o_novo;
        self.erro_do_novo = None;
        self.e
            .np_descricao
            .update(cx, |s, cx| s.set_value(texto, window, cx));
        for e in [&self.e.np_valor, &self.e.np_ncm] {
            e.update(cx, |s, cx| s.set_value("", window, cx));
        }
        cx.notify();
    }

    pub(super) fn abrir_o_cadastro(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let texto = self.e.busca.read(cx).value().trim().to_string();
        self.abrir_o_cadastro_novo(texto, window, cx);
    }

    pub(super) fn fechar_o_cadastro(&mut self, cx: &mut Context<Self>) {
        // o fim da gravacao fecha o formulario (ou mostra o erro nele): tem de ser o mesmo que a comecou
        if self.gravando_o_novo {
            return;
        }
        self.novo_aberto = false;
        self.erro_do_novo = None;
        cx.notify();
    }

    /// A empresa mudou com o formulario do produto novo aberto: guardado agora, ele entraria no cadastro da outra. O que ja' esta'
    /// gravando termina no da empresa dele.
    fn largar_o_produto_novo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let digitou = [&self.e.np_descricao, &self.e.np_valor, &self.e.np_ncm]
            .into_iter()
            .any(|e| !e.read(cx).value().trim().is_empty());
        if digitou && (!self.gravando_o_novo || self.outro_formulario) {
            window.push_notification(
                Notification::warning(
                    "A empresa mudou: o produto novo que estava aberto no caixa era da outra e não foi guardado.",
                )
                .title("Produto não guardado")
                .autohide(false),
                cx,
            );
        }
        self.novo_aberto = false;
        self.outro_formulario = false;
        self.erro_do_novo = None;
    }

    /// Guarda o produto novo no cadastro (o mesmo arquivo da NF-e) e o poe no cupom. O NCM de 8 digitos e' obrigatorio.
    pub(super) fn guardar_o_produto_novo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.novo_aberto || self.gravando_o_novo {
            return;
        }
        let descricao = self.e.np_descricao.read(cx).value().trim().to_string();
        let valor = self.e.np_valor.read(cx).value().to_string();
        let ncm = so_digitos(&self.e.np_ncm.read(cx).value(), 8);
        let erro = if descricao.chars().count() < 2 {
            Some("Escreva o nome do produto.")
        } else if dinheiro_para_centavos(&valor).filter(|v| *v > 0).is_none() {
            Some("Informe o preço (maior que zero).")
        } else if ncm.len() != 8 {
            Some("O NCM de 8 dígitos é obrigatório na nota. Confira na tabela da Receita.")
        } else {
            None
        };
        if let Some(e) = erro {
            self.erro_do_novo = Some(e.into());
            cx.notify();
            return;
        }
        // o codigo quem da' e' o cadastro, ao gravar: o produto nao fica sem codigo (a busca e o cupom o usam)
        let novo = Produto {
            descricao,
            valor: centavos_para_dinheiro(dinheiro_para_centavos(&valor).unwrap_or(0)),
            ncm,
            ..Produto::default()
        };
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        self.gravando_o_novo = true;
        self.erro_do_novo = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let (s, c, nome) = (
                Arc::clone(&servicos),
                config.clone(),
                novo.descricao.clone(),
            );
            let r = cx
                .background_spawn(async move { s.criar_produto(&c, &novo) })
                .await;
            let (lido, config) = cx
                .background_spawn(async move { (servicos.ler_produtos(&config), config) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.gravando_o_novo = false;
                let outro = std::mem::take(&mut this.outro_formulario);
                if crate::servicos::outra_pasta(&this.config, &config) {
                    // a empresa ou a pasta mudou no meio: a lista e o cupom de agora nao sao os deste produto
                    this.novo_aberto &= outro;
                    let texto = match r {
                        Ok(_) => format!("\"{nome}\" foi guardado no cadastro da pasta de notas de antes, e não entrou neste cupom."),
                        Err(e) => format!("\"{nome}\" não foi guardado no cadastro da pasta de notas de antes. {}", e.texto()),
                    };
                    window.push_notification(
                        Notification::warning(texto)
                            .title("A pasta de notas mudou")
                            .autohide(false),
                        cx,
                    );
                    cx.notify();
                    return;
                }
                (this.cadastro).receber(lido, &mut this.aviso_cadastro, &mut this.leitura_ruim);
                match r {
                    Ok(codigo) => {
                        this.novo_aberto &= outro;
                        if let Some(i) = this
                            .cadastro
                            .produtos
                            .iter()
                            .position(|p| p.codigo == codigo)
                        {
                            this.adicionar_do_cadastro(i, window, cx);
                        }
                    }
                    // o erro e' do produto de antes, e nao do que esta' no formulario
                    Err(e) if outro => this.erro = Some(e.texto()),
                    // o formulario fica aberto, com o que foi digitado
                    Err(e) => this.erro_do_novo = Some(e.texto()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---------------------------------------------------------------- pode emitir?

    /// Por que a venda nao pode ser emitida agora, em uma frase; `None` = pode.
    pub(super) fn por_que_nao_emite(&self) -> Option<String> {
        if !self.pronta {
            return Some("Falta configurar a NFC-e.".into());
        }
        if !matches!(self.fase, Fase::Vendendo) {
            return Some("Enviando a venda...".into());
        }
        if self.gravando_o_novo {
            // o produto novo entra no cupom quando termina de gravar: emitido antes, a venda sairia sem ele
            return Some("Espere o produto novo terminar de gravar.".into());
        }
        if self.troca_presa {
            return Some(super::troca_presa::NADA_SAI.into());
        }
        if let Some(t) = por_que_o_csc_trava_o_caixa(self.config.nfce.qr_versao, self.csc) {
            return Some(t);
        }
        if let Some(p) = self.cupom.pendencias(&self.contexto).first() {
            return Some(format!("{} {}", p.mensagem, p.como_resolver));
        }
        if self.leitura_ruim {
            let falta =
                crate::modelo::nfe_ibscbs::sem_o_cadastro(&self.cupom.itens, &self.contexto);
            if let Some((_, m, como)) = falta {
                return Some(format!("{m} {como}"));
            }
        }
        if self.exige_efeito_fiscal() && !self.entendo {
            return Some(
                "Em produção, marque \"Entendo que a nota tem efeito fiscal\" para emitir.".into(),
            );
        }
        None
    }

    /// O cupom pode ser emitido agora.
    pub(super) fn pode_emitir(&self) -> bool {
        self.por_que_nao_emite().is_none()
    }

    // ---------------------------------------------------------------- fechamento

    pub(super) fn abrir_o_fechamento(&mut self, cx: &mut Context<Self>) {
        self.vista = Vista::Fechamento;
        self.recarregar_pendentes(cx);
        cx.notify();
    }

    pub(super) fn voltar_a_venda(&mut self, cx: &mut Context<Self>) {
        self.vista = Vista::Venda;
        cx.notify();
    }

    /// Com a troca de empresa presa, a lista da tela e' da empresa de antes e o dialogo ja' e' da nova: retomar enviaria as notas
    /// de uma como se fossem as da outra.
    fn retomada_presa(&mut self, cx: &mut Context<Self>) -> bool {
        if self.troca_presa {
            self.erro = Some(super::troca_presa::NADA_SAI.into());
            self.vista = Vista::Venda;
            cx.notify();
        }
        self.troca_presa
    }

    /// "Transmitir agora": retoma as NFC-e por transmitir pelo dialogo da lista (a mesma retomada: consulta a MESMA chave e so'
    /// reenvia a MESMA nota; nunca cria outra).
    pub(super) fn transmitir_agora(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.pendentes.len();
        if n == 0 || self.retomada_presa(cx) {
            return;
        }
        self.dialogo.update(cx, |d, cx| {
            d.iniciar(
                Operacao::Retomar,
                None,
                ARetomar {
                    total: n,
                    trocadas: 0,
                },
                window,
                cx,
            );
        });
    }

    /// As notas por transmitir, para quem usa o Retomar do desfecho.
    pub(super) fn retomar_do_desfecho(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.retomada_presa(cx) {
            return;
        }
        let da_venda = &self.config_do_desfecho;
        let chave = self.desfecho.as_ref().and_then(|d| d.chave());
        if chave.is_some() && crate::servicos::outra_pasta(&self.config, da_venda) {
            // a mesma empresa pode ter levado as notas para a pasta nova
            let mesma = !crate::servicos::outra_empresa(&self.config, da_venda);
            let veio = (self.pendentes.iter()).any(|p| Some(p.registro.chave.as_str()) == chave);
            let falta_ler = mesma && !self.pendentes_lidos;
            if falta_ler || !mesma || !veio {
                self.erro = Some(if falta_ler {
                    self.recarregar_pendentes(cx);
                    "As notas por transmitir da pasta de agora ainda não foram lidas: tente de novo em um instante.".into()
                } else {
                    "A nota da última venda está na pasta de notas de antes: volte para aquela empresa ou pasta para retomar.".into()
                });
                cx.notify();
                return;
            }
        }
        let n = self.pendentes.len().max(1);
        self.dialogo.update(cx, |d, cx| {
            d.iniciar(
                Operacao::Retomar,
                None,
                ARetomar {
                    total: n,
                    trocadas: 0,
                },
                window,
                cx,
            );
        });
    }

    // ---------------------------------------------------------------- o cupom como arquivo

    fn pedir_ao_sistema(
        &self,
        destino: crate::servicos::Destino,
        caminho: &std::path::Path,
        cx: &mut gpui_kit::App,
    ) {
        if self.servicos.abridor().pedir(destino, caminho) {
            match destino {
                crate::servicos::Destino::Abrir => cx.open_with_system(caminho),
                crate::servicos::Destino::Mostrar => cx.reveal_path(caminho),
            }
        }
    }

    /// "Abrir o cupom": gera o DANFC-e em PDF e pede ao sistema que o abra.
    pub(super) fn abrir_o_cupom(&mut self, cx: &mut Context<Self>) {
        let Some(chave) = self
            .desfecho
            .as_ref()
            .and_then(|d| d.chave())
            .map(str::to_string)
        else {
            return;
        };
        if self.cupom_do_desfecho == EstadoDoCupom::Gerando {
            return;
        }
        self.cupom_do_desfecho = EstadoDoCupom::Gerando;
        self.erro = None;
        cx.notify();
        let servicos = Arc::clone(&self.servicos);
        let (agora, da_venda) = (self.config.clone(), self.config_do_desfecho.clone());
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    let config = servicos.config_da_nota_nfce(agora, da_venda, &chave)?;
                    servicos
                        .danfce_da_pasta(&config, &chave)
                        .map(|g| (chave, g))
                })
                .await;
            this.update(cx, |this, cx| {
                this.cupom_do_desfecho = EstadoDoCupom::Parado;
                match r {
                    Ok((chave, g)) => {
                        this.aviso_do_cupom = g.aviso.map(|a| (chave, a));
                        this.pedir_ao_sistema(crate::servicos::Destino::Abrir, &g.caminho, cx);
                    }
                    Err(e) => this.erro = Some(e.texto()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// "Salvar para a impressora (ESC/POS)": grava os bytes do cupom e mostra a pasta. O programa nao fala com a impressora.
    pub(super) fn salvar_escpos(&mut self, cx: &mut Context<Self>) {
        let Some(chave) = self
            .desfecho
            .as_ref()
            .and_then(|d| d.chave())
            .map(str::to_string)
        else {
            return;
        };
        self.erro = None;
        let servicos = Arc::clone(&self.servicos);
        let (agora, da_venda) = (self.config.clone(), self.config_do_desfecho.clone());
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    let config = servicos.config_da_nota_nfce(agora, da_venda, &chave)?;
                    servicos
                        .escpos_da_pasta(&config, &chave)
                        .map(|g| (chave, g))
                })
                .await;
            this.update(cx, |this, cx| {
                match r {
                    Ok((chave, g)) => {
                        this.aviso_do_cupom = g.aviso.map(|a| (chave, a));
                        this.pedir_ao_sistema(crate::servicos::Destino::Mostrar, &g.caminho, cx);
                    }
                    Err(e) => this.erro = Some(e.texto()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn copiar_a_chave(&mut self, cx: &mut Context<Self>) {
        if let Some(chave) = self.desfecho.as_ref().and_then(|d| d.chave()) {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(chave.to_string()));
            self.chave_copiada = true;
            cx.notify();
        }
    }

    pub(super) fn fechar_o_aviso(&mut self, cx: &mut Context<Self>) {
        self.desfecho = None;
        self.erro = None;
        cx.notify();
    }

    pub(super) fn ver_nas_notas(&mut self, cx: &mut Context<Self>) {
        cx.emit(EventoCaixa::IrParaNotas);
    }
}
