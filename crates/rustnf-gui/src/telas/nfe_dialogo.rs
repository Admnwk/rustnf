// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O dialogo da NF-e: cancelar, carta de correcao, inutilizar numeros, retomar as notas sem resposta e conferir uma
//! nota na SEFAZ. E' o mesmo desenho do cancelamento da NFS-e (ambiente em destaque, justificativa com contador,
//! marcacao explicita em producao, desfecho com o que fazer, sem clique duplo, senha pedida so' se nao esta no cofre),
//! generalizado para os pedidos da NF-e. Nada sai da maquina sem o botao; em producao, nem com ele sem a marcacao.

use std::collections::HashMap;
use std::io::Read as _;
use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, App, AppContext as _, Context, Entity, EventEmitter,
    InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window,
};
use rustnf::nfe::sefaz::evento::MotivoInsucesso;
use rustnf_app::config::Config;
use rustnf_app::notas::nfe::ambiente_de;
use rustnf_app::segredo::Segredo;

use super::pecas::botao_de_perigo;
use super::senha::{classificar, Credencial, DialogoSenha, EventoSenha};
use crate::fora;
use crate::modelo::ambiente::Ambiente;
use crate::modelo::certificado::Gravidade;
use crate::modelo::nfe_config::ambiente_da_nfe;
use crate::modelo::nfe_entrega::{FormularioDeEntrega, ImagemDaEntrega, IMAGEM_MAXIMA};
use crate::modelo::nfe_eventos::{
    uf_sem_inutilizacao, DesfechoNfe, FormularioDeCancelamentoNfe, FormularioDeCorrecao,
    FormularioDeInutilizacao, PedidoNfe, PedidosEmAberto,
};
use crate::modelo::nfe_lista::ARetomar;
use crate::modelo::nfe_resultados::{ConsultaNfe, ResumoDaRetomada};
use crate::servicos::{
    cancelar_doc, conferir_cancelamento_doc, consultar_doc, corrigir_nfe, entrega_nfe,
    inutilizar_nfe, retomar_doc, Documento, Servicos,
};

/// A nota de que o dialogo trata, com o que ele mostra dela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AlvoNfe {
    /// A chave de acesso.
    pub(super) chave: String,
    /// O numero.
    pub(super) numero: String,
    /// A serie.
    pub(super) serie: String,
    /// O destinatario.
    pub(super) destinatario: String,
    /// O valor, em dinheiro brasileiro.
    pub(super) valor: String,
    /// Ate' que carta de correcao a nota ja tem.
    pub(super) cartas: u32,
}

/// O que o dialogo faz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Operacao {
    /// Cancelar a nota.
    Cancelar,
    /// Carta de correcao.
    Corrigir,
    /// Inutilizar numeros.
    Inutilizar,
    /// Retomar as notas sem resposta.
    Retomar,
    /// Conferir uma nota na SEFAZ.
    Conferir,
    /// Comprovante de Entrega.
    ComprovarEntrega,
    /// Entrega nao realizada (Insucesso na Entrega).
    InsucessoEntrega,
    /// Cancelar o comprovante que esta valendo.
    CancelarComprovante,
    /// Cancelar o insucesso que esta valendo.
    CancelarInsucesso,
}

impl Operacao {
    fn titulo(self, numero: &str, doc: Documento) -> String {
        let nome = doc.nome();
        match self {
            Self::Cancelar => format!("Cancelar a {nome} nº {numero}"),
            Self::Corrigir => format!("Carta de correção da {nome} nº {numero}"),
            Self::Inutilizar => PedidoNfe::Inutilizar.titulo().into(),
            Self::Retomar if doc == Documento::Nfce => "Transmitir as NFC-e pendentes".into(),
            Self::Retomar => "Retomar as notas sem resposta".into(),
            Self::Conferir => format!("Conferir a {nome} nº {numero} na SEFAZ"),
            op => format!(
                "{} da {nome} nº {numero}",
                op.pedido().map_or("", PedidoNfe::titulo)
            ),
        }
    }

    fn pedido(self) -> Option<PedidoNfe> {
        match self {
            Self::Cancelar => Some(PedidoNfe::Cancelar),
            Self::Corrigir => Some(PedidoNfe::Corrigir),
            Self::Inutilizar => Some(PedidoNfe::Inutilizar),
            Self::ComprovarEntrega => Some(PedidoNfe::ComprovarEntrega),
            Self::InsucessoEntrega => Some(PedidoNfe::InsucessoEntrega),
            Self::CancelarComprovante => Some(PedidoNfe::CancelarComprovante),
            Self::CancelarInsucesso => Some(PedidoNfe::CancelarInsucesso),
            Self::Retomar | Self::Conferir => None,
        }
    }
}

/// O que dizer enquanto roda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Etapa {
    /// Abrindo o certificado.
    Certificado,
    /// Falando com a SEFAZ.
    Enviando,
}

/// O que o dialogo mostra depois.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Resposta {
    /// O pedido de evento ou de inutilizacao.
    Pedido(DesfechoNfe),
    /// A consulta.
    Consulta(ConsultaNfe),
    /// A retomada.
    Retomada(ResumoDaRetomada),
}

/// Onde o dialogo esta.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Fase {
    /// Preenchendo.
    Preenchendo,
    /// Rodando fora da tela.
    Trabalhando(Etapa),
    /// Terminou (ou ficou em aberto).
    Desfecho(Resposta),
}

/// O que o dialogo avisa as telas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EventoDialogoNfe {
    /// A pasta de notas pode ter mudado: a lista e o detalhe leem de novo.
    MudouAPasta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Passo {
    Enviar,
    ConferirCancelamento,
}

/// O dialogo da NF-e.
pub(super) struct DialogoNfe {
    servicos: Arc<Servicos>,
    /// A NF-e ou a NFC-e: a NFC-e usa a pasta `nfce/` e a configuracao de `[nfce]`.
    pub(super) documento: Documento,
    pub(super) config: Config,
    /// A da janela: o dialogo fica com a da empresa (e do ambiente) em que abriu ate' fechar, com a senha pedida inclusive, e a
    /// proxima abertura usa esta.
    config_da_janela: Config,
    /// Os pedidos deste dialogo que ficaram sem resposta.
    pub(super) em_aberto: PedidosEmAberto,
    /// O aviso do prazo nacional de cancelamento da NFC-e (so' a NFC-e cancelada fora das 24 horas): nunca bloqueia.
    pub(super) aviso_de_prazo: Option<String>,
    /// A nota; `None` em inutilizar e retomar.
    pub(super) alvo: Option<AlvoNfe>,
    pub(super) operacao: Operacao,
    pub(super) cancelar: FormularioDeCancelamentoNfe,
    pub(super) corrigir: FormularioDeCorrecao,
    pub(super) inutilizar: FormularioDeInutilizacao,
    /// Os eventos de entrega.
    pub(super) entrega: FormularioDeEntrega,
    /// Em producao: marcou "Entendo..." na retomada.
    pub(super) retomar_entendido: bool,
    /// Quantas notas a retomada vai tratar.
    a_retomar: ARetomar,
    texto_oficial_aberto: bool,
    tocada: bool,
    pub(super) fase: Fase,
    pub(super) texto: Entity<TextareaState>,
    serie: Entity<InputState>,
    inicio: Entity<InputState>,
    fim: Entity<InputState>,
    documento_recebedor: Entity<InputState>,
    nome_recebedor: Entity<InputState>,
    quando: Entity<InputState>,
    tentativa: Entity<InputState>,
    senha_da_sessao: Option<Segredo>,
    /// Por chave, ate' que carta a SEFAZ mostrou que a nota tem: a pasta pode nao a ter guardado, e o dialogo que abre de novo
    /// tem de saber.
    cartas_na_sefaz: HashMap<String, u32>,
    senha_pedida: Option<(Entity<DialogoSenha>, Passo)>,
    sub_senha: Option<Subscription>,
    _subs: Vec<Subscription>,
}

mod desenho;

pub(super) use desenho::selo_do_dialogo;

impl EventEmitter<EventoDialogoNfe> for DialogoNfe {}

impl DialogoNfe {
    pub(super) fn new(
        servicos: Arc<Servicos>,
        documento: Documento,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let texto = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Escreva aqui (fica registrado no documento fiscal)")
                .auto_grow(3, 8)
        });
        let entrada = |window: &mut Window, cx: &mut Context<Self>, dica: &'static str| {
            cx.new(|cx| InputState::new(window, cx).placeholder(dica))
        };
        let serie = entrada(window, cx, "Da configuração");
        let inicio = entrada(window, cx, "Ex.: 12");
        let fim = entrada(window, cx, "Vazio: só o primeiro");
        let mut subs =
            vec![
                cx.subscribe_in(&texto, window, |this, e, ev: &InputEvent, window, cx| {
                    if matches!(ev, InputEvent::Change) {
                        let t = e.read(cx).value().to_string();
                        match this.operacao {
                            Operacao::Cancelar => this.cancelar.justificativa = t,
                            Operacao::Corrigir => this.corrigir.texto = t,
                            Operacao::Inutilizar => this.inutilizar.justificativa = t,
                            Operacao::InsucessoEntrega => this.entrega.justificativa = t,
                            _ => {}
                        }
                        this.tocada = true;
                        window.refresh();
                        cx.notify();
                    }
                }),
            ];
        for (i, e) in [&serie, &inicio, &fim].into_iter().enumerate() {
            subs.push(
                cx.subscribe_in(e, window, move |this, e, ev: &InputEvent, window, cx| {
                    if matches!(ev, InputEvent::Change) {
                        let t = e.read(cx).value().to_string();
                        let f = &mut this.inutilizar;
                        // o "Entendo" foi dito para a faixa que estava na tela
                        f.efeito_fiscal_entendido = false;
                        match i {
                            0 => f.serie = t,
                            1 => f.inicio = t,
                            _ => f.fim = t,
                        }
                        window.refresh();
                        cx.notify();
                    }
                }),
            );
        }
        let documento_recebedor = entrada(window, cx, "RG ou CPF");
        let nome_recebedor = entrada(window, cx, "Nome de quem recebeu");
        let quando = entrada(window, cx, "dd/mm/aaaa hh:mm");
        let tentativa = entrada(window, cx, "Opcional");
        for (i, e) in [&documento_recebedor, &nome_recebedor, &quando, &tentativa]
            .into_iter()
            .enumerate()
        {
            subs.push(
                cx.subscribe_in(e, window, move |this, e, ev: &InputEvent, window, cx| {
                    if matches!(ev, InputEvent::Change) {
                        let t = e.read(cx).value().to_string();
                        let f = &mut this.entrega;
                        match i {
                            0 => f.documento = t,
                            1 => f.nome = t,
                            2 => f.quando = t,
                            _ => f.tentativa = t,
                        }
                        window.refresh();
                        cx.notify();
                    }
                }),
            );
        }
        Self {
            servicos,
            documento,
            aviso_de_prazo: None,
            config: Config::default(),
            config_da_janela: Config::default(),
            alvo: None,
            operacao: Operacao::Cancelar,
            cancelar: FormularioDeCancelamentoNfe::default(),
            corrigir: FormularioDeCorrecao::default(),
            inutilizar: FormularioDeInutilizacao::default(),
            entrega: FormularioDeEntrega::default(),
            retomar_entendido: false,
            a_retomar: ARetomar::default(),
            texto_oficial_aberto: false,
            tocada: false,
            fase: Fase::Preenchendo,
            em_aberto: PedidosEmAberto::default(),
            texto,
            serie,
            inicio,
            fim,
            documento_recebedor,
            nome_recebedor,
            quando,
            tentativa,
            senha_da_sessao: None,
            cartas_na_sefaz: HashMap::new(),
            senha_pedida: None,
            sub_senha: None,
            _subs: subs,
        }
    }

    /// A configuracao que vale (a efetiva) chegou ou mudou.
    pub(super) fn definir_config(&mut self, config: Config, cx: &mut Context<Self>) {
        // a NFC-e enxerga o ambiente e a serie dela como se fossem os da NF-e: o resto do dialogo nao precisa saber
        let config = match self.documento {
            Documento::Nfe => config,
            Documento::Nfce => config.como_nfce(),
        };
        if !crate::servicos::outro_emissor(&self.config, &config) {
            self.config = config.clone();
        }
        self.config_da_janela = config;
        cx.notify();
    }

    fn producao(&self) -> bool {
        ambiente_da_nfe(&self.config.nfe) == Ambiente::Producao
    }

    fn zerar(&mut self, op: Operacao, alvo: Option<AlvoNfe>, window: &mut Window, cx: &mut App) {
        self.config = self.config_da_janela.clone();
        self.operacao = op;
        self.cancelar = FormularioDeCancelamentoNfe::default();
        self.corrigir = FormularioDeCorrecao::da_nota(alvo.as_ref().map_or(0, |a| a.cartas));
        if let Some(n) = alvo
            .as_ref()
            .and_then(|a| self.cartas_na_sefaz.get(&a.chave))
        {
            self.corrigir.soube_de(*n);
        }
        self.inutilizar = FormularioDeInutilizacao::default();
        // a data comeca em agora, no relogio da maquina (o fuso que a pessoa ve)
        self.entrega = FormularioDeEntrega::novo(chrono::Local::now().fixed_offset());
        self.retomar_entendido = false;
        self.texto_oficial_aberto = false;
        self.aviso_de_prazo = match (&alvo, op, self.documento) {
            (Some(a), Operacao::Cancelar, Documento::Nfce) => {
                self.servicos.aviso_do_prazo_nfce(&self.config, &a.chave)
            }
            _ => None,
        };
        self.alvo = alvo;
        self.tocada = false;
        self.fase = Fase::Preenchendo;
        let nota = self.alvo.as_ref().map_or("", |a| a.chave.as_str());
        // a inutilizacao e a retomada nao tem nota: sem a empresa, a faixa em aberto de uma apareceria na outra
        let e = &self.config.emitente;
        self.em_aberto.abrir(format!(
            "{op:?} {} {}{} {nota}",
            self.config.nfe.ambiente, e.cnpj, e.cpf
        ));
        self.senha_da_sessao = None;
        self.texto.update(cx, |e, cx| e.set_value("", window, cx));
        for e in [
            &self.serie,
            &self.inicio,
            &self.fim,
            &self.documento_recebedor,
            &self.nome_recebedor,
            &self.tentativa,
        ] {
            e.update(cx, |e, cx| e.set_value("", window, cx));
        }
        let agora = self.entrega.quando.clone();
        self.quando
            .update(cx, |e, cx| e.set_value(agora, window, cx));
    }

    fn ocupado(&self) -> bool {
        matches!(self.fase, Fase::Trabalhando(_))
    }

    /// Abre o dialogo de `op` para a nota.
    pub(super) fn iniciar(
        &mut self,
        op: Operacao,
        alvo: Option<AlvoNfe>,
        a_retomar: ARetomar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ocupado() {
            return;
        }
        self.a_retomar = a_retomar;
        self.zerar(op, alvo, window, cx);
        self.abrir_dialogo(window, cx);
        if op == Operacao::Conferir {
            self.executar(Passo::Enviar, None, window, cx);
        }
    }

    /// O pedido pode ser enviado agora.
    pub(super) fn pode_enviar(&self) -> bool {
        matches!(self.fase, Fase::Preenchendo) && self.motivo_de_nao_enviar().is_none()
    }

    /// Por que a UF do emitente nao inutiliza mais numeros (AC, BA e SP).
    pub(super) fn sem_inutilizacao(&self) -> Option<String> {
        let uf = &self.config.nfe.uf;
        let hoje = chrono::Utc::now()
            .with_timezone(&rustnf::nfse::base::fuso_da_sigla(uf))
            .date_naive();
        uf_sem_inutilizacao(uf, ambiente_de(&self.config.nfe.ambiente), hoje)
    }

    fn motivo_de_nao_enviar(&self) -> Option<String> {
        let producao = self.producao();
        match self.operacao {
            Operacao::Cancelar => self.cancelar.motivo_de_nao_enviar(producao),
            Operacao::Corrigir => self.corrigir.motivo_de_nao_enviar(producao),
            Operacao::Inutilizar => self
                .sem_inutilizacao()
                .or_else(|| self.inutilizar.motivo_de_nao_enviar(producao)),
            Operacao::Retomar => (producao && !self.retomar_entendido).then(|| {
                "Em produção, marque que você entende que as notas pendentes podem ser autorizadas."
                    .to_string()
            }),
            Operacao::Conferir => Some("A conferência roda sozinha.".into()),
            op => op
                .pedido()
                .and_then(|p| self.entrega.motivo_de_nao_enviar(p, producao)),
        }
    }

    /// Envia o pedido (o botao do dialogo).
    pub(super) fn enviar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pode_enviar() {
            self.executar(Passo::Enviar, None, window, cx);
        }
    }

    fn tentar_de_novo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(&self.fase, Fase::Desfecho(Resposta::Pedido(d)) if d.deixa_em_aberto()) {
            self.executar(Passo::Enviar, None, window, cx);
        }
    }

    fn conferir_pedido(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(&self.fase, Fase::Desfecho(Resposta::Pedido(d)) if d.deixa_em_aberto() || d.talvez_registrado())
        {
            self.executar(Passo::ConferirCancelamento, None, window, cx);
        }
    }

    /// A SEFAZ mostrou que a nota do dialogo tem cartas ate' a `n`. A conta so' sobe, no formulario aberto e no que abrir depois.
    fn a_sefaz_tem_ate_a_carta(&mut self, n: u32) {
        self.corrigir.soube_de(n);
        if let Some(a) = &self.alvo {
            let sabida = self.cartas_na_sefaz.entry(a.chave.clone()).or_default();
            *sabida = n.max(*sabida);
        }
    }

    /// A tela leu de novo a nota: o formulario aberto conta as cartas que foram para a pasta depois que ele abriu.
    pub(super) fn a_nota_foi_relida(&mut self, nota: &AlvoNfe, cx: &mut Context<Self>) {
        if self.alvo.as_ref().is_some_and(|a| a.chave == nota.chave) {
            self.corrigir.soube_de(nota.cartas);
            cx.notify();
        }
    }

    fn voltar(&mut self, cx: &mut Context<Self>) {
        self.fase = Fase::Preenchendo;
        cx.notify();
    }

    /// O que distingue um pedido do outro no mesmo dialogo: a faixa a inutilizar. Os da nota tem sempre o mesmo evento e a
    /// mesma sequencia.
    fn pedido_de_agora(&self) -> String {
        match self.operacao {
            Operacao::Inutilizar => self.inutilizar.faixa().map_or_else(
                |_| String::new(),
                |f| f.identidade(&self.config.nfe.serie.to_string()),
            ),
            _ => String::new(),
        }
    }

    fn executar(
        &mut self,
        passo: Passo,
        digitada: Option<Segredo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ocupado() {
            return;
        }
        let anterior = self.fase.clone();
        let pedido = self.pedido_de_agora();
        self.fase = Fase::Trabalhando(Etapa::Certificado);
        window.refresh();
        cx.notify();
        let servicos = Arc::clone(&self.servicos);
        let fabrica = servicos.fabrica_nfe();
        let config = self.config.clone();
        let doc = self.documento;
        let op = self.operacao;
        let alvo = self.alvo.clone();
        let (cancelar, corrigir, inutilizar) = (
            self.cancelar.para_enviar(),
            self.corrigir.para_enviar(),
            self.inutilizar.clone(),
        );
        let entrega = op
            .pedido()
            .filter(|p| p.de_entrega())
            .map(|p| (p, self.entrega.para_enviar(p)));
        let usada = digitada.or_else(|| {
            self.senha_da_sessao
                .as_ref()
                .map(|s| Segredo::novo(s.expor().to_string()))
        });
        let digitou = usada.is_some();
        let para_guardar = usada.as_ref().map(|s| Segredo::novo(s.expor().to_string()));
        cx.spawn_in(window, async move |this, cx| {
            let (s2, c2) = (Arc::clone(&servicos), config.clone());
            let preparo = cx
                .background_spawn(async move { s2.preparar_nfe(&c2, usada.as_ref()) })
                .await;
            let preparo = match classificar(preparo, digitou) {
                Credencial::Pronta(p) => *p,
                Credencial::PedirSenha(erro) => {
                    this.update_in(cx, |this, window, cx| {
                        this.fase = anterior;
                        this.pedir_senha(passo, erro, window, cx);
                    })
                    .ok();
                    return;
                }
                Credencial::Falhou(texto) => {
                    this.update_in(cx, |this, window, cx| {
                        let d = DesfechoNfe::Recusado { texto };
                        let d = this.em_aberto.depois_de(&pedido, true, d);
                        this.aplicar(Resposta::Pedido(d), window, cx);
                    })
                    .ok();
                    return;
                }
            };
            this.update_in(cx, |this, window, cx| {
                if para_guardar.is_some() {
                    this.senha_da_sessao = para_guardar;
                }
                this.fase = Fase::Trabalhando(Etapa::Enviando);
                window.refresh();
                cx.notify();
            })
            .ok();
            let chave = alvo.as_ref().map(|a| a.chave.clone()).unwrap_or_default();
            let trabalho = async move {
                let mut carta = 0;
                let resposta = match (op, passo) {
                    (Operacao::Cancelar, Passo::Enviar) => Resposta::Pedido(
                        cancelar_doc(doc, fabrica, preparo, config, chave, cancelar).await,
                    ),
                    (Operacao::Corrigir, Passo::Enviar) => {
                        let (d, vista) =
                            corrigir_nfe(fabrica, preparo, config, chave, corrigir).await;
                        carta = vista;
                        Resposta::Pedido(d)
                    }
                    (Operacao::Inutilizar, Passo::Enviar) => match inutilizar.faixa() {
                        Ok(faixa) => Resposta::Pedido(
                            inutilizar_nfe(
                                fabrica,
                                preparo,
                                config,
                                faixa,
                                inutilizar.para_enviar(),
                            )
                            .await,
                        ),
                        Err(texto) => Resposta::Pedido(DesfechoNfe::Recusado { texto }),
                    },
                    (
                        Operacao::ComprovarEntrega
                        | Operacao::InsucessoEntrega
                        | Operacao::CancelarComprovante
                        | Operacao::CancelarInsucesso,
                        Passo::Enviar,
                    ) => Resposta::Pedido(match entrega {
                        Some((pedido, Ok(envio))) => {
                            entrega_nfe(fabrica, preparo, config, chave, pedido, envio).await
                        }
                        Some((_, Err(texto))) => DesfechoNfe::Recusado { texto },
                        // o `op` destes quatro sempre tem pedido de entrega: so' por completude
                        None => DesfechoNfe::Recusado {
                            texto: "O pedido de entrega não foi montado.".into(),
                        },
                    }),
                    (Operacao::Retomar, _) => {
                        Resposta::Retomada(retomar_doc(doc, fabrica, preparo, config).await)
                    }
                    (Operacao::Conferir, _) => Resposta::Consulta(
                        consultar_doc(doc, fabrica, preparo, config, chave).await,
                    ),
                    // so' o cancelamento tem resposta definitiva na consulta; a carta nao aparece nela
                    (
                        Operacao::Corrigir
                        | Operacao::Inutilizar
                        | Operacao::ComprovarEntrega
                        | Operacao::InsucessoEntrega
                        | Operacao::CancelarComprovante
                        | Operacao::CancelarInsucesso,
                        Passo::ConferirCancelamento,
                    ) => Resposta::Consulta(
                        consultar_doc(doc, fabrica, preparo, config, chave).await,
                    ),
                    (Operacao::Cancelar, Passo::ConferirCancelamento) => {
                        let (d, vista) =
                            conferir_cancelamento_doc(doc, fabrica, preparo, config, chave).await;
                        carta = vista;
                        Resposta::Pedido(d)
                    }
                };
                if let Resposta::Consulta(c) = &resposta {
                    carta = c.ultima_carta;
                }
                (resposta, carta)
            };
            let (resposta, carta) = match fora::rede(trabalho) {
                Some(tarefa) => tarefa.await.unwrap_or_else(|_| {
                    let d = DesfechoNfe::SemResposta {
                        texto: "A chamada à SEFAZ foi interrompida.".into(),
                    };
                    (Resposta::Pedido(d), 0)
                }),
                None => {
                    let d = DesfechoNfe::Recusado {
                        texto: "Não foi possível preparar a chamada de rede.".into(),
                    };
                    (Resposta::Pedido(d), 0)
                }
            };
            this.update_in(cx, |this, window, cx| {
                // a conferencia que a SEFAZ respondeu decide; o novo pedido que ela nao viu, nao
                let resposta = match resposta {
                    Resposta::Pedido(d) => Resposta::Pedido(this.em_aberto.depois_de(
                        &pedido,
                        passo == Passo::Enviar,
                        d,
                    )),
                    Resposta::Consulta(c) if this.em_aberto.algum() => {
                        // a consulta da nota nao mostra a carta nem a entrega: mesmo respondida, o pedido segue anotado
                        c.pedido_em_aberto()
                            .map_or(Resposta::Consulta(c), Resposta::Pedido)
                    }
                    r => r,
                };
                this.a_sefaz_tem_ate_a_carta(carta);
                this.aplicar(resposta, window, cx);
            })
            // CALADO-OK: o programa fechou durante o envio, e nao ha tela onde mostrar; o evento registrado ja foi para a pasta
            .ok();
        })
        .detach();
    }

    /// O dialogo de arquivo do sistema: a pessoa escolhe a imagem da entrega, lida fora da tela.
    fn escolher_imagem(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let recebe = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Escolher a imagem".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(caminhos))) = recebe.await else {
                return;
            };
            let Some(caminho) = caminhos.into_iter().next() else {
                return;
            };
            let lida = cx
                .background_spawn(async move {
                    let nome = caminho
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    // so' le ate' um byte a mais que o teto: o arquivo enorme nao vai inteiro para a memoria
                    let mut bytes = Vec::new();
                    std::fs::File::open(&caminho)
                        .and_then(|f| f.take(IMAGEM_MAXIMA as u64 + 1).read_to_end(&mut bytes))
                        .map_err(|_| "Não foi possível ler o arquivo escolhido.".to_string())
                        .and_then(|_| ImagemDaEntrega::nova(nome, bytes))
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                match lida {
                    Ok(i) => {
                        this.entrega.imagem = Some(i);
                        this.entrega.erro_da_imagem = None;
                    }
                    Err(e) => {
                        this.entrega.imagem = None;
                        this.entrega.erro_da_imagem = Some(e);
                    }
                }
                window.refresh();
                cx.notify();
            })
            // CALADO-OK: o dialogo fechou enquanto o arquivo era lido; nao ha formulario onde mostrar a imagem
            .ok();
        })
        .detach();
    }

    fn escolher_motivo(&mut self, motivo: MotivoInsucesso, cx: &mut Context<Self>) {
        self.entrega.motivo = Some(motivo);
        cx.notify();
    }

    fn aplicar(&mut self, resposta: Resposta, window: &mut Window, cx: &mut Context<Self>) {
        let mexeu = match &resposta {
            // tambem o pedido recusado e a conferencia podem ter trazido um evento que a pasta nao tinha
            Resposta::Pedido(_) => true,
            Resposta::Consulta(c) => c.mexeu_na_pasta,
            Resposta::Retomada(r) => !r.linhas.is_empty(),
        };
        if matches!(&resposta, Resposta::Pedido(d) if d.registrado()) {
            self.senha_da_sessao = None;
        }
        self.fase = Fase::Desfecho(resposta);
        if mexeu {
            cx.emit(EventoDialogoNfe::MudouAPasta);
        }
        window.refresh();
        cx.notify();
    }

    // ---------------------------------------------------------------- senha

    fn pedir_senha(
        &mut self,
        passo: Passo,
        erro: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.close_dialog(cx);
        let desligado = self.servicos.cofre_desligado();
        let dialogo = cx.new(|cx| DialogoSenha::new(desligado, erro, window, cx));
        self.sub_senha = Some(cx.subscribe_in(
            &dialogo,
            window,
            |this, dialogo, evento: &EventoSenha, window, cx| {
                this.sub_senha = None;
                let pedida = this.senha_pedida.take();
                match (evento, pedida) {
                    (EventoSenha::Usada, Some((_, passo))) => {
                        let senha = dialogo.update(cx, |d, _| d.tomar());
                        this.abrir_dialogo(window, cx);
                        this.executar(passo, senha, window, cx);
                    }
                    _ => this.abrir_dialogo(window, cx),
                }
            },
        ));
        self.senha_pedida = Some((dialogo.clone(), passo));
        DialogoSenha::abrir(&dialogo, window, cx);
    }

    /// Abre o dialogo. O conteudo e' refeito a cada desenho a partir do estado.
    pub(super) fn abrir_dialogo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ent = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let c = ent.read(cx);
            let trabalhando = c.ocupado();
            let preenchendo = matches!(c.fase, Fase::Preenchendo);
            let producao = c.producao();
            let titulo = c.operacao.titulo(
                c.alvo.as_ref().map_or("", |a| a.numero.as_str()),
                c.documento,
            );
            let operacao = c.operacao;
            let pode = c.pode_enviar();
            // onde nao se inutiliza mais, o corpo so' explica: nao ha' o que enviar
            let envia = operacao != Operacao::Conferir
                && !(operacao == Operacao::Inutilizar && c.sem_inutilizacao().is_some());
            let motivo = if preenchendo && envia {
                c.motivo_de_nao_enviar()
            } else {
                None
            };
            let corpo: AnyElement = match c.fase.clone() {
                Fase::Preenchendo => c.formulario(&ent, cx),
                Fase::Trabalhando(etapa) => h_flex()
                    .id("nfe-trabalhando")
                    .gap_2()
                    .items_center()
                    .p_4()
                    .child(Icon::new(IconName::LoaderCircle))
                    .child(div().text_sm().child(c.trabalhando_texto(etapa)))
                    .into_any_element(),
                Fase::Desfecho(r) => c.desfecho(&ent, &r, cx),
            };
            let rotulo = operacao
                .pedido()
                .map_or("Retomar as notas", |p| p.enviar(producao));
            let (e_enviar, e_fechou) = (ent.clone(), ent.clone());
            let (muted, aviso) = (
                cx.theme().muted_foreground,
                crate::telas::pecas::cor_da(Gravidade::Aviso, cx),
            );
            let rodape = DialogFooter::new()
                .child(
                    Button::new("nfe-dialogo-fechar")
                        .label(if preenchendo && envia {
                            "Voltar"
                        } else {
                            "Fechar"
                        })
                        .outline()
                        .disabled(trabalhando)
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .when(preenchendo && envia, |f| {
                    f.child(
                        Button::new("nfe-dialogo-enviar")
                            .label(rotulo)
                            .when(producao, |b| botao_de_perigo(b, cx))
                            .when(!producao, |b| b.primary())
                            .disabled(!pode)
                            .on_click(move |_, window, cx| {
                                e_enviar.update(cx, |c, cx| c.enviar(window, cx));
                            }),
                    )
                });
            dialog
                .title(titulo)
                .w(px(600.))
                .keyboard(!trabalhando)
                .overlay_closable(false)
                .close_button(!trabalhando)
                .on_close(move |_, _, cx| {
                    e_fechou.update(cx, |c, cx| {
                        c.senha_da_sessao = None;
                        cx.notify();
                    });
                })
                .child(
                    v_flex()
                        .id("nfe-corpo-do-dialogo")
                        .gap_3()
                        .max_h(px(540.))
                        .overflow_y_scroll()
                        .child(corpo)
                        .children(motivo.map(|m| {
                            div()
                                .id("nfe-motivo-do-botao")
                                .text_xs()
                                .text_color(if pode { muted } else { aviso })
                                .child(m)
                        })),
                )
                .footer(rodape)
        });
    }
}
