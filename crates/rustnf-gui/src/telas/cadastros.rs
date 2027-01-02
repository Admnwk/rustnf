// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A tela "Clientes e serviços": a pessoa guarda o cliente que volta sempre e o serviço que presta, e escolhe um deles na
//! Nova nota e na Nova NF-e em vez de digitar de novo. Sao os MESMOS cadastros que a linha de comando, o servidor e o
//! assistente (`rustnf mcp`) usam: a janela nao tem regra de cadastro propria, tudo passa por `rustnf_app::cadastros`, e o
//! erro que a aplicacao devolve aparece ao lado do campo que ele nomeia. A lista le a pasta de novo ao abrir a tela, ao
//! voltar do formulario e em "Atualizar" (outro processo pode ter gravado). O documento aparece mascarado na lista; inteiro
//! so' dentro do formulario de edicao.

mod arquivos;
mod formulario;
mod lista;
mod servico;

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::{h_flex, v_flex, IconName, WindowExt as _};
use gpui_kit::{
    div, px, AnyElement, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window,
};
use rustnf_app::cadastros::{Cliente, Servico};
use rustnf_app::config::Config;

use super::pecas::{cabecalho, estado_vazio, LARGURA_FORM};
use crate::modelo::cadastro_form::{CampoCliente, CampoServico, FormCliente, FormServico};
use crate::modelo::cadastro_sugestao::SugestaoDoServico;
use crate::modelo::certificado::Gravidade;
use crate::modelo::sugestao::Servico as ServicoDaLista;
use crate::servicos::Servicos;

#[cfg(test)]
pub(super) use arquivos::Conferido;
use arquivos::EstadoDeArquivos;

/// O que a tela pede a janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EventoCadastros {
    /// Abrir as Configuracoes (falta a pasta de notas).
    IrParaConfiguracoes,
}

/// A aba aberta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Aba {
    /// Os clientes.
    Clientes,
    /// Os servicos.
    Servicos,
}

/// O que se esta editando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Edicao {
    /// Nada: so' a lista.
    Nenhuma,
    /// Um cliente novo.
    NovoCliente,
    /// O cliente de apelido (o que estava gravado quando a edicao abriu).
    EditarCliente(String),
    /// Um servico novo.
    NovoServico,
    /// O servico de codigo.
    EditarServico(String),
}

impl Edicao {
    fn e_de_cliente(&self) -> bool {
        matches!(self, Self::NovoCliente | Self::EditarCliente(_))
    }

    fn e_de_servico(&self) -> bool {
        matches!(self, Self::NovoServico | Self::EditarServico(_))
    }

    fn e_novo(&self) -> bool {
        matches!(self, Self::NovoCliente | Self::NovoServico)
    }
}

/// A leitura da pasta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Leitura {
    /// Ainda nao leu.
    Lendo,
    /// Leu.
    Pronta,
    /// O arquivo nao pode ser lido: a frase diz por que.
    Falha(String),
}

/// A tela.
pub(super) struct TelaCadastros {
    servicos: Arc<Servicos>,
    config: Config,
    /// A configuracao tem pasta de notas: sem isso a tela explica o que falta.
    pronta: bool,
    carregado: bool,
    pub(super) aba: Aba,
    busca: Entity<InputState>,
    pub(super) leitura: Leitura,
    /// Os clientes que a busca achou (a busca e' a da aplicacao: a janela nao filtra de novo).
    pub(super) clientes: Vec<Cliente>,
    /// Os servicos que a busca achou.
    pub(super) servicos_achados: Vec<Servico>,
    /// Quantos cadastros cada aba tem, sem busca.
    pub(super) total_de_clientes: usize,
    pub(super) total_de_servicos: usize,
    versao_da_leitura: u64,
    pub(super) edicao: Edicao,
    /// O cliente (ou o servico) como estava no arquivo quando a edicao abriu: guardar confere que ele ainda e' esse.
    cliente_aberto: Option<Cliente>,
    servico_aberto: Option<Servico>,
    pub(super) form_cliente: FormCliente,
    entradas_cliente: BTreeMap<CampoCliente, Entity<InputState>>,
    pub(super) erros_cliente: BTreeMap<CampoCliente, String>,
    pub(super) form_servico: FormServico,
    entradas_servico: BTreeMap<CampoServico, Entity<InputState>>,
    descricao_do_servico: Entity<TextareaState>,
    pub(super) erros_servico: BTreeMap<CampoServico, String>,
    /// A busca do codigo na Lista Nacional (como na Nova nota) e o que ela achou.
    busca_da_lista: Entity<InputState>,
    resultados_da_lista: Vec<ServicoDaLista>,
    pub(super) sugestao: SugestaoDoServico,
    /// O erro que nao e' de um campo (o cadastro que sumiu, a pasta que nao grava).
    pub(super) erro_geral: Option<String>,
    /// A pessoa mexeu no apelido: o nome deixa de sugeri-lo.
    apelido_manual: bool,
    /// Quantos formularios ja' se abriram: diz se o de agora ainda e' o que um Guardar em andamento enviou.
    abertura: u64,
    pub(super) salvando: bool,
    /// Os formularios como estavam no Guardar que ainda grava: iguais a eles, nada se perde quando a empresa muda.
    no_ar: Option<(FormCliente, FormServico)>,
    buscando_cep: bool,
    aviso_cep: Option<String>,
    pub(super) aviso: Option<(Gravidade, String)>,
    pub(super) arquivos: EstadoDeArquivos,
    _subs: Vec<Subscription>,
}

impl EventEmitter<EventoCadastros> for TelaCadastros {}

impl TelaCadastros {
    pub(super) fn new(
        servicos: Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let busca = cx.new(|cx| InputState::new(window, cx).placeholder("Buscar"));
        let mut subs = vec![
            cx.subscribe_in(&busca, window, |this, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.recarregar(cx);
                }
            }),
        ];
        let mut entradas_cliente = BTreeMap::new();
        for campo in CampoCliente::TODOS {
            let e = cx.new(|cx| InputState::new(window, cx).placeholder(campo.dica()));
            subs.push(cx.subscribe_in(
                &e,
                window,
                move |this, entrada, ev: &InputEvent, window, cx| match ev {
                    InputEvent::Change => {
                        let texto = entrada.read(cx).value().to_string();
                        this.ao_digitar_cliente(campo, &texto, window, cx);
                    }
                    InputEvent::Blur => this.ao_sair_do_cliente(campo, cx),
                    _ => {}
                },
            ));
            entradas_cliente.insert(campo, e);
        }
        let mut entradas_servico = BTreeMap::new();
        for campo in CampoServico::TODOS {
            if campo == CampoServico::Descricao {
                continue;
            }
            let e = cx.new(|cx| InputState::new(window, cx).placeholder(campo.dica()));
            subs.push(cx.subscribe_in(
                &e,
                window,
                move |this, entrada, ev: &InputEvent, window, cx| match ev {
                    InputEvent::Change => {
                        let texto = entrada.read(cx).value().to_string();
                        this.ao_digitar_servico(campo, &texto, window, cx);
                    }
                    InputEvent::Focus if campo == CampoServico::Valor => {
                        super::digitacao::entrar_no_dinheiro(entrada, window, cx);
                    }
                    InputEvent::Blur => {
                        if campo == CampoServico::Valor {
                            let texto = super::digitacao::sair_do_dinheiro(entrada, window, cx);
                            this.form_servico.definir(campo, &texto);
                        }
                        this.ao_sair_do_servico(campo, cx);
                    }
                    _ => {}
                },
            ));
            entradas_servico.insert(campo, e);
        }
        let descricao_do_servico = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("O que foi feito, para quem e em que condições")
                .auto_grow(3, 8)
        });
        subs.push(cx.subscribe_in(
            &descricao_do_servico,
            window,
            |this, entrada, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    let texto = entrada.read(cx).value().to_string();
                    this.ao_digitar_servico(CampoServico::Descricao, &texto, window, cx);
                }
                InputEvent::Blur => this.ao_sair_do_servico(CampoServico::Descricao, cx),
                _ => {}
            },
        ));
        let busca_da_lista = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Buscar o serviço por palavra ou código")
        });
        subs.push(cx.subscribe_in(
            &busca_da_lista,
            window,
            |this, entrada, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    let termo = entrada.read(cx).value().to_string();
                    this.resultados_da_lista = crate::modelo::sugestao::buscar_servico(&termo);
                    cx.notify();
                }
            },
        ));
        let arquivos = EstadoDeArquivos::new(window, cx, &mut subs);
        Self {
            servicos,
            config: Config::default(),
            pronta: false,
            carregado: false,
            aba: Aba::Clientes,
            busca,
            leitura: Leitura::Lendo,
            clientes: Vec::new(),
            servicos_achados: Vec::new(),
            total_de_clientes: 0,
            total_de_servicos: 0,
            versao_da_leitura: 0,
            edicao: Edicao::Nenhuma,
            cliente_aberto: None,
            servico_aberto: None,
            form_cliente: FormCliente::novo(),
            entradas_cliente,
            erros_cliente: BTreeMap::new(),
            form_servico: FormServico::novo(),
            entradas_servico,
            descricao_do_servico,
            erros_servico: BTreeMap::new(),
            busca_da_lista,
            resultados_da_lista: Vec::new(),
            sugestao: SugestaoDoServico::default(),
            erro_geral: None,
            apelido_manual: false,
            abertura: 0,
            salvando: false,
            no_ar: None,
            buscando_cep: false,
            aviso_cep: None,
            aviso: None,
            arquivos,
            _subs: subs,
        }
    }

    /// A janela entrega a configuracao (a efetiva).
    pub(super) fn definir_config(&mut self, config: Config, pronta: bool, cx: &mut Context<Self>) {
        let mudou = crate::servicos::outra_pasta(&self.config, &config);
        // o formulario aberto e' do cadastro da outra empresa: guardado agora, trocaria o de mesmo apelido desta
        if crate::servicos::outra_empresa(&self.config, &config)
            && self.carregado
            && self.edicao != Edicao::Nenhuma
        {
            self.edicao = Edicao::Nenhuma;
            self.erros_cliente.clear();
            self.erros_servico.clear();
            self.erro_geral = None;
            // o que ja' estava gravando termina no cadastro dele, e o fim da gravacao diz como
            if (self.no_ar.as_ref())
                .is_none_or(|(c, s)| *c != self.form_cliente || *s != self.form_servico)
            {
                self.aviso = Some((Gravidade::Aviso, "A pasta de notas mudou: o que estava aberto era do cadastro da outra pasta e não foi guardado.".into()));
            }
        }
        self.config = config;
        self.pronta = pronta;
        self.carregado &= !mudou;
        if mudou {
            // a previa dizia o que entraria no cadastro da outra pasta
            self.arquivos.esquecer_a_conferencia();
            self.arquivos.resultado = None;
        }
        if pronta && !self.carregado {
            self.recarregar(cx);
        }
        cx.notify();
    }

    /// A gravacao terminou com a tela ja' noutra pasta: a lista daqui nao mostra o que houve, e a notificacao sumiria sozinha.
    fn avisar_da_outra_pasta(&mut self, o_que: &str, erro: Option<String>) {
        let texto = match erro {
            None => format!("{o_que} foi guardado no cadastro da pasta de notas de antes, como estava ao clicar em Guardar."),
            Some(e) => format!("{o_que} não foi guardado no cadastro da pasta de notas de antes. {e}"),
        };
        self.avisar(texto);
    }

    /// Poe `texto` no aviso da tela, depois do que ela ja' dizia.
    fn avisar(&mut self, texto: String) {
        let texto = match self.aviso.take() {
            Some((_, antes)) => format!("{antes} {texto}"),
            None => texto,
        };
        self.aviso = Some((Gravidade::Aviso, texto));
    }

    /// Le a pasta de novo, fora da tela: a lista da aba aberta (pela busca) e quantos cadastros cada aba tem.
    pub(super) fn recarregar(&mut self, cx: &mut Context<Self>) {
        if !self.pronta {
            return;
        }
        self.carregado = true;
        self.versao_da_leitura += 1;
        let versao = self.versao_da_leitura;
        let termo = self.busca.read(cx).value().to_string();
        let aba = self.aba;
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        cx.spawn(async move |this, cx| {
            let lido = cx
                .background_spawn(async move {
                    let clientes = servicos.listar_cadastro::<Cliente>(&config, "")?;
                    let servs = servicos.listar_cadastro::<Servico>(&config, "")?;
                    let (achados_c, achados_s) = match aba {
                        Aba::Clientes => (
                            servicos.listar_cadastro::<Cliente>(&config, &termo)?,
                            Vec::new(),
                        ),
                        Aba::Servicos => (
                            Vec::new(),
                            servicos.listar_cadastro::<Servico>(&config, &termo)?,
                        ),
                    };
                    Ok::<_, crate::servicos::ErroDoCadastro>((
                        clientes.len(),
                        servs.len(),
                        achados_c,
                        achados_s,
                    ))
                })
                .await;
            this.update(cx, |this, cx| {
                // uma leitura mais nova ja saiu: esta ficou para tras
                if this.versao_da_leitura != versao {
                    return;
                }
                match lido {
                    Ok((nc, ns, c, s)) => {
                        this.total_de_clientes = nc;
                        this.total_de_servicos = ns;
                        this.clientes = c;
                        this.servicos_achados = s;
                        this.leitura = Leitura::Pronta;
                    }
                    Err(e) => this.leitura = Leitura::Falha(e.texto()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Troca de aba: a busca volta a ficar vazia (cada aba procura no que e' dela).
    /// Ha' um formulario aberto com o que a pessoa digitou e ainda nao guardou.
    pub(super) fn tem_o_que_perder(&self) -> bool {
        match &self.edicao {
            Edicao::Nenhuma => false,
            Edicao::NovoCliente => self.form_cliente != FormCliente::novo(),
            Edicao::EditarCliente(_) => (self.cliente_aberto.as_ref())
                .is_none_or(|c| self.form_cliente != FormCliente::do_cliente(c)),
            Edicao::NovoServico => self.form_servico != FormServico::novo(),
            Edicao::EditarServico(_) => (self.servico_aberto.as_ref())
                .is_none_or(|s| self.form_servico != FormServico::do_servico(s)),
        }
    }

    /// Pergunta antes de largar o formulario aberto; com o sim, fecha-o e segue com `depois`.
    fn perguntar_antes_de_sair(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        depois: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let tela = cx.entity();
        let depois = std::rc::Rc::new(depois);
        window.open_alert_dialog(cx, move |alerta, _, _| {
            let (tela, depois) = (tela.clone(), std::rc::Rc::clone(&depois));
            alerta
                .title("Sair sem guardar?")
                .description(
                    "O que você digitou neste cadastro ainda não foi guardado e será perdido.",
                )
                .confirm()
                .ok_text("Sair sem guardar")
                .cancel_text("Voltar ao cadastro")
                .on_ok(move |_, window, cx| {
                    tela.update(cx, |t, cx| {
                        t.edicao = Edicao::Nenhuma;
                        depois(t, window, cx);
                    });
                    true
                })
        });
    }

    pub(super) fn escolher_aba(&mut self, aba: Aba, window: &mut Window, cx: &mut Context<Self>) {
        if self.aba == aba {
            return;
        }
        if self.tem_o_que_perder() {
            self.perguntar_antes_de_sair(window, cx, move |t, window, cx| {
                t.escolher_aba(aba, window, cx);
            });
            return;
        }
        self.aba = aba;
        self.edicao = Edicao::Nenhuma;
        self.arquivos.fechar();
        self.aviso = None;
        let dica = match aba {
            Aba::Clientes => "Buscar por apelido, nome, documento ou e-mail",
            Aba::Servicos => "Buscar por código, descrição ou código de tributação",
        };
        self.busca.update(cx, |e, cx| {
            e.set_value("", window, cx);
            e.set_placeholder(dica, window, cx);
        });
        self.recarregar(cx);
        cx.notify();
    }

    /// A nota mostrada na tela quando a pasta de notas falta, ou a lista.
    fn corpo_sem_pasta(&self, cx: &mut Context<Self>) -> AnyElement {
        use gpui_kit::component::button::{Button, ButtonVariants as _};
        estado_vazio(
            IconName::Settings,
            "Falta a pasta de notas",
            "Os cadastros de clientes e de serviços ficam dentro da pasta de notas, e ela ainda não foi configurada. Escolha a pasta em Configurações, em Notas e DANFSe.",
            vec![Button::new("cadastros-ir-configuracoes")
                .label("Abrir as Configurações")
                .icon(IconName::Settings)
                .primary()
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.emit(EventoCadastros::IrParaConfiguracoes);
                }))
                .into_any_element()],
            cx,
        )
        .into_any_element()
    }
}

impl Render for TelaCadastros {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.pronta {
            return self.corpo_sem_pasta(cx);
        }
        let mut coluna = v_flex().gap_4().child(cabecalho(
            "Clientes e serviços",
            "Quem recebe as suas notas e o que você presta, guardados uma vez. Na Nova nota e na Nova NF-e você escolhe daqui em vez de digitar de novo, e o assistente de IA usa esta mesma lista.",
            cx,
        ));
        coluna = coluna.child(self.abas(cx));
        coluna = coluna.child(self.barra(cx));
        if let Some((g, t)) = self.aviso.clone() {
            coluna = coluna.child(super::pecas::faixa(g, t, cx).id("cadastros-aviso"));
        }
        if self.arquivos.aberto() {
            coluna = coluna.child(self.cartao_de_arquivos(cx));
        }
        if self.edicao != Edicao::Nenhuma {
            coluna = coluna.child(self.formulario(window, cx));
        }
        coluna = coluna.child(self.lista(cx));
        div()
            .id("tela-cadastros")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .max_w(px(LARGURA_FORM))
                    .mx_auto()
                    .px_6()
                    .py_6()
                    .child(h_flex().child(div().flex_1().min_w_0().child(coluna))),
            )
            .into_any_element()
    }
}
