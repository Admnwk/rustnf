// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A Nova NF-e: o assistente de quem vende, em cinco passos (para quem, o que vendeu, como recebeu, como entrega, conferir
//! e enviar). So' desenho e ligacao de eventos: as respostas simples viram o termo fiscal em `modelo::nfe_fiscal`, o
//! pedido sai de `modelo::nfe_nova`, a conferencia e o envio passam pela camada de aplicacao (`servicos::nfe_emissao`) e
//! tudo que pode demorar roda fora da linha da tela. O fluxo e' o da Nova nota da NFS-e (confirmacao explicita em
//! producao, sem clique duplo, senha so' se nao esta no cofre, rascunho que sobrevive ao fechar a janela), com a
//! diferenca que o que a NF-e manda e' o `Retomar` (a mesma chave, nunca outra nota) e nao o "tentar de novo".

mod cadastro;
mod envio;
mod itens;
mod linhas;
mod passos;
mod resultado;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, ScrollHandle, Subscription, Window,
};
use rustnf_app::config::Config;

use crate::modelo::cadastro_escolha::CAMPOS_DO_CLIENTE_NFE;
use crate::modelo::nfe_campos::{CampoItem, CampoNova};
use crate::modelo::nfe_config::ResultadoSefaz;
use crate::modelo::nfe_emissao::{AvisoNfe, ConferenciaNfe, DesfechoNfeEmissao};
use crate::modelo::nfe_ibscbs::sem_o_cadastro;
use crate::modelo::nfe_modelo::{ClienteConhecido, ModeloNfe, RespostasDoCliente};
use crate::modelo::nfe_nova::{pendencias, ContextoNfe, DadosNfe, PassoNfe, PendenciaNfe};
use crate::modelo::nfe_produtos::Cadastro;
use crate::modelo::nfe_rascunho::{codificar, Rascunho};
use crate::modelo::nfe_resultados::{LinhaDaRetomada, ResumoDaRetomada};
use crate::modelo::preenchido::Preenchido;
use crate::servicos::Servicos;
use crate::telas::buscar_codigo::{BuscarCodigo, Catalogo, EventoBusca};
use crate::telas::escolher_cadastro::{EscolherCadastro, PedidoDeCadastro};
use crate::telas::rascunho::{Alvo, Ultimo};
use crate::telas::senha::DialogoSenha;
use crate::telas::troca_presa::NADA_SAI;

/// O que a tela pede a janela.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum EventoNovaNfe {
    /// A SEFAZ autorizou uma nota (ou ela entrou em contingencia): a lista de notas deve ser lida de novo.
    NotaMudou,
    /// Abrir as Configuracoes, na secao da NF-e.
    IrParaConfiguracoes,
    /// Abrir a lista de NF-e (para ver ou retomar a nota).
    IrParaNotas,
    /// Os cadastros: abrir a tela, ou abrir o formulario com o que esta na tela.
    Cadastro(PedidoDeCadastro),
}

/// O que acontece quando outra tela pede para usar uma NF-e como modelo.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum ModeloRecebido {
    /// Os dados da nota viraram o assistente.
    Aplicado,
    /// O assistente tem dados digitados: a tela dona pergunta antes de substituir.
    PedirConfirmacao(Box<ModeloNfe>),
    /// Nao da para substituir agora: a frase diz por que.
    Recusado(String),
}

/// Quanto tempo depois da ultima mudanca o rascunho e' gravado.
pub(super) const ESPERA_DO_RASCUNHO: Duration = Duration::from_millis(700);

/// A etapa do envio que esta acontecendo de verdade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Etapa {
    /// Abrindo o certificado (disco e senha).
    Certificado,
    /// Falando com a SEFAZ.
    Enviando,
    /// Registrando o EPEC.
    Epec,
    /// Retomando a nota sem resposta.
    Retomando,
}

/// Onde o assistente esta.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Fase {
    /// Preenchendo.
    Editando,
    /// Enviando.
    Enviando(Etapa),
    /// A SEFAZ respondeu (ou nao): o que aconteceu e o que fazer.
    Desfecho(Box<DesfechoNfeEmissao>),
}

/// O que a senha pedida vai destravar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Acao {
    /// Enviar a nota.
    Enviar,
    /// Emitir em contingencia.
    Epec,
    /// Retomar a nota sem resposta.
    Retomar,
    /// Verificar se a SEFAZ esta no ar.
    Verificar,
}

/// O estado do rascunho, para o indicador discreto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EstadoDoRascunho {
    /// Nada a guardar.
    Nenhum,
    /// Mudou, ainda nao foi gravado.
    Alterado,
    /// A pasta nao gravou: fechar agora perde o que foi digitado.
    Falhou,
    /// Gravado.
    Salvo,
}

/// Uma linha de produto na tela: os campos de texto e se os detalhes fiscais estao abertos.
pub(super) struct LinhaItem {
    pub(super) id: u64,
    pub(super) entradas: BTreeMap<CampoItem, Entity<InputState>>,
    pub(super) detalhes: bool,
    _subs: Vec<Subscription>,
}

/// A tela.
pub(super) struct NovaNfe {
    pub(super) servicos: Arc<Servicos>,
    pub(super) config: Config,
    pub(super) ctx: ContextoNfe,
    /// A configuracao ja chegou e a NF-e pode ser usada (configuracao comum completa mais a UF).
    pub(super) pronta: bool,
    pub(super) dados: DadosNfe,
    pub(super) passo: PassoNfe,
    pub(super) entradas: BTreeMap<CampoNova, Entity<InputState>>,
    pub(super) linhas: Vec<LinhaItem>,
    proximo_id: u64,
    pub(super) busca: Entity<InputState>,
    pub(super) cadastro: Cadastro,
    pub(super) aviso_cadastro: Option<String>,
    /// O `aviso_cadastro` e' de uma leitura que falhou.
    pub(super) leitura_ruim: bool,
    pub(super) conferencia: ConferenciaNfe,
    /// A conferencia esta rodando (ou ainda nao rodou para os dados de agora).
    pub(super) conferindo: bool,
    pub(super) versao_da_conferencia: u64,
    /// A pessoa tentou continuar neste passo: os erros dele aparecem.
    pub(super) tentou: bool,
    pub(super) fase: Fase,
    /// Em producao: marcou "Entendo que a nota tem efeito fiscal".
    pub(super) entendo: bool,
    /// O que a SEFAZ recusou na ultima tentativa (some quando a pessoa mexe).
    pub(super) rejeicao: Option<DesfechoNfeEmissao>,
    /// A `rejeicao` e' da nota da empresa de antes (trocaram de empresa com o envio no ar).
    pub(super) resposta_da_outra: bool,
    /// A venda veio do rascunho de uma janela que a enviou, e a pessoa ainda nao disse que conferiu.
    pub(super) ja_enviada: bool,
    /// A configuracao de outra empresa, pasta ou ambiente que chegou com um envio (ou o desfecho dele) na tela.
    pub(super) config_que_espera: Option<(Config, bool)>,
    /// A troca de empresa espera porque o rascunho nao gravou: nada se envia ate' guardar ou descartar.
    pub(super) troca_presa: bool,
    cliente_buscado: Option<String>,
    pub(super) cliente_preenchido: Option<String>,
    /// O que a tela pos nos campos do cliente, e de quem: sai quando o CPF/CNPJ passa a ser outro.
    do_cliente: Option<Preenchido<CampoNova>>,
    /// As respostas sobre o cliente que vieram com ele: saem do mesmo jeito.
    respostas_do_cliente: Option<RespostasDoCliente>,
    /// O dialogo "Escolher cliente".
    pub(super) escolher: Entity<EscolherCadastro>,
    /// O dialogo "Buscar NCM" e o produto (id da linha) para quem ele foi aberto.
    pub(super) buscar_ncm: Entity<BuscarCodigo>,
    ncm_da_linha: Option<u64>,
    /// O dialogo "Buscar classificacao" (a `cClassTrib` do emitente sem IE) e o produto para quem ele foi aberto.
    pub(super) buscar_class_trib: Entity<BuscarCodigo>,
    class_trib_da_linha: Option<u64>,
    /// "Do cadastro: padaria": o cliente foi escolhido do cadastro (some quando o documento muda).
    pub(super) origem_do_cliente: Option<String>,
    /// O que o cadastro nao pode dar a nota (cliente do exterior), em palavras.
    pub(super) aviso_do_cliente: Option<String>,
    pub(super) buscando_cep: bool,
    pub(super) aviso_cep: Option<String>,
    pub(super) rascunho: EstadoDoRascunho,
    /// A `versao` da ultima gravacao do rascunho: a mais velha que termina depois nao a sobrescreve.
    pub(super) rascunho_gravado: Arc<std::sync::Mutex<u64>>,
    pub(super) recuperado: bool,
    versao: u64,
    /// O rascunho gravado antes tem de sair da pasta (o assistente ficou vazio, ou a nota saiu), e ainda nao saiu.
    por_apagar: Option<Alvo>,
    /// A venda cuja contingencia a pessoa ja' foi avisada de que passa por cima do rascunho de outra: so' o segundo clique nela vale.
    avisada: Option<String>,
    /// A identidade da venda que acabou de sair da tela: o rascunho dela que ainda estiver na pasta nova nao volta.
    pub(super) saiu: String,
    /// A ultima venda que virou nota.
    pub(super) vendida: String,
    /// A ultima gravacao achou na pasta o que a pessoa ainda nao viu.
    pub(super) ocupada: bool,
    /// A pessoa ainda nao viu o rascunho que a pasta pode ter: gravar por cima dele, so' se ela mandar.
    so_se_faltar: bool,
    /// O rascunho que esta tela gravou, ou leu, por ultimo.
    ultimo: Ultimo,
    /// A tela foi esvaziada a' mao, e a pasta pode ter outro rascunho: e' a vez dele.
    pub(super) abrir_o_outro: bool,
    /// "Abrir o da pasta" ja' esta' lendo, desde esta versao da tela: o segundo clique nao le de novo.
    pub(super) abrindo: Option<u64>,
    /// A pasta nao deixou apagar o rascunho de antes, e a pessoa ainda nao foi avisada.
    pub(super) nao_saiu_da_pasta: bool,
    /// O que a verificacao da SEFAZ disse (para oferecer a contingencia).
    pub(super) status: Option<ResultadoSefaz>,
    pub(super) verificando: bool,
    /// O motivo da contingencia.
    pub(super) motivo: Entity<InputState>,
    pub(super) epec_aberto: bool,
    /// O desfecho da nota sem resposta que o EPEC desta venda substituiu: se o EPEC nao vingar, a tela volta a ele.
    pub(super) original: Option<Box<DesfechoNfeEmissao>>,
    /// Por que o que se pediu na tela do desfecho nao saiu (a nota de antes segue pendente).
    pub(super) nao_saiu: Option<String>,
    /// Quantas notas estao sem resposta na pasta.
    pub(super) pendentes: usize,
    pub(super) retomada: Option<ResumoDaRetomada>,
    /// O que a mesma retomada pediu das notas que nao sao a desta tela (a trocada pelo EPEC, por exemplo).
    pub(super) outras: Vec<LinhaDaRetomada>,
    pub(super) produtos_guardados: Option<usize>,
    /// Os produtos da nota que nao entraram todos, ou que ficaram no cadastro da pasta de antes.
    pub(super) aviso_dos_produtos: Option<String>,
    pub(super) senha_pedida: Option<(Entity<DialogoSenha>, Acao)>,
    pub(super) sub_senha: Option<Subscription>,
    pub(super) rolagem: ScrollHandle,
    pub(super) copiada: bool,
    carregada: bool,
    /// O cadastro foi relido: o proximo desenho poe na nota aberta o que ele ganhou.
    pub(super) cadastro_relido: bool,
    subs: Vec<Subscription>,
}

impl EventEmitter<EventoNovaNfe> for NovaNfe {}

/// Hoje, em Brasilia, a partir do instante.
pub(super) fn hoje_em_brasilia(agora: chrono::DateTime<chrono::Utc>) -> chrono::NaiveDate {
    let brasilia = rustnf::nfse::base::brasilia();
    agora.with_timezone(&brasilia).date_naive()
}

/// O CPF ou o CNPJ esta' completo e o digito confere.
fn documento_confere(documento: &str) -> bool {
    match documento.len() {
        11 => rustnf::chave_dfe::cpf_valido(documento),
        14 => rustnf::chave_dfe::cnpj_valido(documento),
        _ => false,
    }
}

const FALTA_CONFIGURAR: &str =
    "Complete a configuração da NF-e (emitente, certificado, pasta das notas e a UF) para emitir.";

impl NovaNfe {
    /// Cria a tela (ainda sem configuracao: `definir_config` a poe para funcionar).
    pub(super) fn new(
        servicos: Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let config = Config::default();
        let ctx = ContextoNfe::de_config(&config, hoje_em_brasilia(servicos.agora()), 1);
        let mut entradas = BTreeMap::new();
        for campo in CampoNova::TODOS {
            let e = cx.new(|cx| InputState::new(window, cx).placeholder(campo.dica()));
            entradas.insert(campo, e);
        }
        let busca = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Buscar no cadastro por nome, código ou NCM")
        });
        let motivo = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Por que está emitindo em contingência (15 a 255 letras)")
        });
        let escolher = {
            let s = Arc::clone(&servicos);
            cx.new(|cx| EscolherCadastro::new(s, window, cx))
        };
        let buscar_ncm = cx.new(|cx| BuscarCodigo::new(Catalogo::Ncm, window, cx));
        let buscar_class_trib = cx.new(|cx| BuscarCodigo::new(Catalogo::ClassTrib, window, cx));
        let mut nova = Self {
            servicos,
            config,
            ctx,
            pronta: false,
            dados: DadosNfe::default(),
            passo: PassoNfe::ParaQuem,
            entradas,
            linhas: Vec::new(),
            proximo_id: 0,
            busca,
            cadastro: Cadastro::default(),
            aviso_cadastro: None,
            leitura_ruim: false,
            conferencia: ConferenciaNfe::default(),
            conferindo: false,
            versao_da_conferencia: 0,
            tentou: false,
            fase: Fase::Editando,
            entendo: false,
            rejeicao: None,
            resposta_da_outra: false,
            ja_enviada: false,
            config_que_espera: None,
            troca_presa: false,
            cliente_buscado: None,
            cliente_preenchido: None,
            do_cliente: None,
            respostas_do_cliente: None,
            escolher,
            buscar_ncm,
            ncm_da_linha: None,
            buscar_class_trib,
            class_trib_da_linha: None,
            origem_do_cliente: None,
            aviso_do_cliente: None,
            buscando_cep: false,
            aviso_cep: None,
            rascunho: EstadoDoRascunho::Nenhum,
            rascunho_gravado: Arc::default(),
            recuperado: false,
            versao: 0,
            por_apagar: None,
            avisada: None,
            saiu: String::new(),
            vendida: String::new(),
            ocupada: false,
            so_se_faltar: true,
            ultimo: Ultimo::default(),
            abrir_o_outro: false,
            abrindo: None,
            nao_saiu_da_pasta: false,
            status: None,
            verificando: false,
            motivo,
            epec_aberto: false,
            original: None,
            nao_saiu: None,
            pendentes: 0,
            retomada: None,
            outras: Vec::new(),
            produtos_guardados: None,
            aviso_dos_produtos: None,
            senha_pedida: None,
            sub_senha: None,
            rolagem: ScrollHandle::new(),
            copiada: false,
            carregada: false,
            cadastro_relido: false,
            subs: Vec::new(),
        };
        nova.ligar(window, cx);
        nova
    }

    fn ligar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pares: Vec<(CampoNova, Entity<InputState>)> =
            self.entradas.iter().map(|(c, e)| (*c, e.clone())).collect();
        for (campo, e) in pares {
            let s = cx.subscribe_in(
                &e,
                window,
                move |this, entrada, evento: &InputEvent, window, cx| {
                    if matches!(evento, InputEvent::Change) {
                        let texto = entrada.read(cx).value().to_string();
                        this.ao_digitar(campo, &texto, window, cx);
                    }
                },
            );
            self.subs.push(s);
        }
        let busca = self.busca.clone();
        let s = cx.subscribe_in(&busca, window, |_, _, evento: &InputEvent, _, cx| {
            if matches!(evento, InputEvent::Change) {
                cx.notify();
            }
        });
        self.subs.push(s);
        for (dialogo, campo) in [
            (self.buscar_ncm.clone(), CampoItem::Ncm),
            (self.buscar_class_trib.clone(), CampoItem::ClassTrib),
        ] {
            let s = cx.subscribe_in(
                &dialogo,
                window,
                move |this, _, evento: &EventoBusca, window, cx| match evento {
                    EventoBusca::Escolheu(codigo) => {
                        this.escolheu_codigo(campo, codigo, window, cx)
                    }
                },
            );
            self.subs.push(s);
        }
        self.ligar_cadastro(window, cx);
    }

    /// A janela entrega a configuracao (a efetiva) quando ela chega ou muda. `pronta`: a NF-e pode ser usada.
    pub(super) fn definir_config(
        &mut self,
        config: Config,
        pronta: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // o envio (ou o desfecho dele, com os botoes de conferir e abrir) e' da empresa e da pasta em que nasceu
        // com a senha pedida, o envio ja' comecou: digitada, ela enviaria pela empresa nova
        if (!matches!(self.fase, Fase::Editando) || self.senha_pedida.is_some())
            && crate::servicos::outro_emissor(&self.config, &config)
        {
            self.config_que_espera = Some((config, pronta));
            cx.notify();
            return;
        }
        self.config_que_espera = None;
        // o que estava digitado e' da empresa de antes: fica no rascunho dela. Se a pasta dela nao grava, a troca espera a pessoa
        // decidir: com a empresa nova por baixo, a venda de uma sairia pela outra
        let outra_empresa = crate::servicos::outra_empresa(&self.config, &config);
        let tinha_empresa = crate::servicos::tem_empresa(&self.config);
        let editando = matches!(self.fase, Fase::Editando);
        let troca = outra_empresa && tinha_empresa && editando;
        // o rascunho que faltava apagar e' da pasta de antes: o da nova nao se toca
        let limpa =
            self.por_apagar.is_some() && crate::servicos::outra_pasta(&self.config, &config);
        let guardou = !(troca || limpa) || self.guardar_o_rascunho_agora();
        self.troca_presa = troca && !guardou && !self.dados.vazio();
        if self.troca_presa {
            self.rascunho = EstadoDoRascunho::Falhou;
            self.config_que_espera = Some((config, pronta));
            cx.notify();
            return;
        }
        if !guardou {
            crate::telas::troca_presa::avisar_que_ficou(window, cx);
        }
        if limpa {
            self.por_apagar = None;
        }
        if crate::servicos::outro_emissor(&self.config, &config) {
            self.entendo = false;
        }
        let primeira = !self.carregada && pronta;
        let pasta_mudou = crate::servicos::outra_pasta(&self.config, &config);
        let trocou = self.carregada && pasta_mudou;
        // a mesma empresa em outra pasta: o que esta' na tela vai para a pasta nova, que e' a unica que se le depois
        let so_a_pasta = pasta_mudou && !outra_empresa;
        let esvazia = outra_empresa
            && tinha_empresa
            && (trocou || !self.dados.vazio())
            && matches!(self.fase, Fase::Editando);
        self.ctx = ContextoNfe::de_config(
            &config,
            self.servicos.hoje_na_uf(&config),
            self.ctx.numero_provisorio,
        );
        self.config = config;
        self.pronta = pronta;
        if esvazia {
            self.esvaziar(window, cx);
        }
        if pasta_mudou {
            // vale tambem com a nota a caminho, ou ja' concluida: o rascunho que a pasta nova tem e' de outra
            self.so_se_faltar = true;
            self.avisada = None;
            if so_a_pasta && editando && !self.dados.vazio() {
                self.agendar_rascunho(cx);
            }
        }
        if primeira || (pronta && pasta_mudou) {
            self.carregada = true;
            self.carregar(false, window, cx);
        } else if trocou {
            // a configuracao da pasta nova ainda nao esta' pronta: le quando ficar
            self.carregada = false;
        }
        self.atualizar_o_contexto(cx);
        cx.notify();
    }

    /// O modelo e' da empresa escolhida agora: aplicada depois dele, a troca o levava para o rascunho da de antes.
    fn aplicar_a_config_que_espera(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((config, pronta)) = self.config_que_espera.take() {
            self.definir_config(config, pronta, window, cx);
        }
    }

    /// A troca que esperava o envio terminar. A recusa dele fica na tela: a pessoa ainda nao a viu. O aviso da venda ja' enviada
    /// nao passa: ele vale para o que estava digitado.
    pub(super) fn trocar_com_a_resposta_na_tela(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let outra = (self.config_que_espera.as_ref())
            .is_some_and(|(c, _)| crate::servicos::outra_empresa(&self.config, c));
        let resposta = (self.rejeicao.clone())
            .filter(|r| outra && !matches!(r, DesfechoNfeEmissao::ConfiraNaLista { .. }));
        self.aplicar_a_config_que_espera(window, cx);
        if self.troca_presa {
            return;
        }
        if resposta.is_some() {
            self.rejeicao = resposta;
            self.resposta_da_outra = true;
        }
    }

    /// "Tentar guardar de novo": guardou, troca.
    pub(super) fn guardar_e_trocar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dados.vazio() {
            // esvaziada a' mao, nao ha' o que guardar: o rascunho gravado antes tambem sai
            return self.descartar_e_trocar(window, cx);
        }
        // foi a pessoa que mandou: passa por cima do que houver na pasta
        self.so_se_faltar = false;
        self.trocar_com_a_resposta_na_tela(window, cx);
    }

    /// "Descartar e trocar de empresa": o que nao se guardou sai da tela.
    pub(super) fn descartar_e_trocar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.troca_presa || self.travado() {
            return;
        }
        self.ultimo.descartou(codificar(&Rascunho {
            dados: self.dados.clone(),
            passo: self.passo,
            enviada: self.ja_enviada,
        }));
        let da_tela = self.alvo();
        self.esvaziar(window, cx);
        // a troca apaga o rascunho gravado antes, e avisa se a pasta nao deixar
        self.por_apagar = Some(da_tela);
        self.aplicar_a_config_que_espera(window, cx);
    }

    /// O rascunho lido da pasta vai para os campos.
    fn por_o_rascunho(&mut self, r: Rascunho, window: &mut Window, cx: &mut Context<Self>) {
        self.ultimo.guardou(codificar(&r));
        self.passo = r.passo;
        self.aplicar_dados(r.dados, window, cx);
        self.ja_enviada = r.enviada;
        if r.enviada || !self.resposta_da_outra {
            self.rejeicao = self.aviso_de_enviada();
            self.resposta_da_outra = false;
        }
        self.recuperado = true;
        self.por_apagar = None;
        self.so_se_faltar = false;
        self.rascunho = EstadoDoRascunho::Salvo;
        if self.passo == PassoNfe::Conferir {
            self.conferir(window, cx);
        }
    }

    /// "Ficar com o da tela": a pessoa mandou, e ele passa por cima do que a pasta tem.
    pub(super) fn ficar_com_o_da_tela(&mut self, cx: &mut Context<Self>) {
        self.so_se_faltar = false;
        self.agendar_rascunho(cx);
        self.gravar_rascunho(cx);
        cx.notify();
    }

    /// "Abrir o da pasta": ele toma o lugar do que esta' na tela, se der para ler.
    pub(super) fn abrir_o_da_pasta(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.travado() && self.abrindo != Some(self.versao) {
            self.abrindo = Some(self.versao);
            self.carregar(true, window, cx);
        }
    }

    /// Le fora da tela o que mora na pasta: o rascunho, o cadastro de produtos e o contexto. `no_lugar`: a pessoa mandou trocar o que
    /// esta' na tela pelo rascunho da pasta.
    pub(super) fn carregar(&mut self, no_lugar: bool, window: &mut Window, cx: &mut Context<Self>) {
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        let versao = self.versao;
        cx.spawn_in(window, async move |this, cx| {
            let (s2, c2) = (Arc::clone(&servicos), config.clone());
            let (lido, rasc) = cx
                .background_spawn(async move { (s2.ler_produtos(&c2), s2.ler_rascunho_nfe(&c2)) })
                .await;
            this.update_in(cx, |this, window, cx| {
                // clicou, mexeu e clicou de novo: quem responde e' a leitura do ultimo clique
                let do_ultimo = this.abrindo == Some(versao);
                if no_lugar && do_ultimo {
                    this.abrindo = None;
                }
                // a empresa mudou de novo enquanto se lia: o rascunho e o cadastro sao de outra
                if crate::servicos::outra_pasta(&this.config, &config) {
                    return;
                }
                this.cadastro = lido.cadastro;
                this.aviso_cadastro = lido.aviso;
                this.leitura_ruim = !lido.lida;
                if no_lugar && this.versao != versao {
                    cx.notify();
                    if do_ultimo {
                        crate::telas::rascunho::avisar_que_a_tela_mudou(window, cx);
                    }
                    return;
                }
                if no_lugar {
                    match rasc.filter(|_| matches!(this.fase, Fase::Editando)) {
                        Some(r) => {
                            this.esvaziar(window, cx);
                            this.por_o_rascunho(r, window, cx);
                        }
                        None => crate::telas::rascunho::avisar_que_nao_abriu(window, cx),
                    }
                    cx.notify();
                    return;
                }
                // a venda que acabou de sair pode ainda estar na pasta nova: nao volta
                let volta = |r: &Rascunho| this.alvo().volta(&linhas::dela(r));
                if let Some(r) = rasc.filter(volta) {
                    if matches!(this.fase, Fase::Editando) && this.dados.vazio() {
                        this.por_o_rascunho(r, window, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Le o cadastro de produtos de novo, fora da tela: ele muda em Produtos, no Caixa e na linha de comando.
    pub(super) fn reler_o_cadastro(&mut self, cx: &mut Context<Self>) {
        if !self.pronta {
            return;
        }
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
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
                this.cadastro_relido = true;
                cx.notify();
            })
            // CALADO-OK: a tela fechou antes da leitura terminar, e ninguem ve o cadastro
            .ok();
        })
        .detach();
    }

    /// O dia de hoje AGORA, posto no contexto: a janela aberta de um dia para o outro guardava o "hoje" de quando abriu (a
    /// 1a parcela vencida passava, o vencimento padrao e o ano do DIFAL saiam do dia velho).
    pub(super) fn hoje(&mut self) -> chrono::NaiveDate {
        self.ctx.hoje = self.servicos.hoje_na_uf(&self.config);
        self.ctx.hoje
    }

    /// Le de novo, fora da tela, o proximo numero e quantas notas estao sem resposta.
    pub(super) fn atualizar_o_contexto(&mut self, cx: &mut Context<Self>) {
        if !self.pronta {
            return;
        }
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        cx.spawn(async move |this, cx| {
            let (ctx, pendentes, config) = cx
                .background_spawn(async move {
                    (
                        servicos.contexto_da_nfe(&config),
                        servicos.pendentes_nfe(&config),
                        config,
                    )
                })
                .await;
            this.update(cx, |this, cx| {
                // a configuracao mudou enquanto se lia, e a leitura dela vem ai': o regime de uma empresa nao vale para outra
                if this.config != config {
                    return;
                }
                this.ctx = ctx;
                this.pendentes = pendentes;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Outra tela pede para usar uma NF-e como modelo. Envio em curso ou nota sem resposta: nao substitui. Com algo
    /// digitado: pede confirmacao. Assistente vazio (ou tela de resultado): aplica na hora.
    pub(super) fn receber_modelo(
        &mut self,
        modelo: ModeloNfe,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ModeloRecebido {
        if !self.pronta {
            return ModeloRecebido::Recusado(FALTA_CONFIGURAR.into());
        }
        match &self.fase {
            Fase::Enviando(_) => {
                return ModeloRecebido::Recusado(
                    "Há uma nota sendo enviada agora. Espere o resultado antes de usar outra como modelo.".into(),
                );
            }
            Fase::Desfecho(d) if d.deixa_pendente() => {
                return ModeloRecebido::Recusado(
                    "A nota em andamento ficou sem resposta da SEFAZ. Use Retomar antes de usar outra nota como modelo.".into(),
                );
            }
            Fase::Desfecho(d) => {
                if d.a_venda_tem_nota() {
                    self.dados = DadosNfe::default();
                } else if self.config_que_espera.is_some() {
                    // substituir aqui levaria o modelo para a empresa nova, por cima do rascunho dela
                    return ModeloRecebido::Recusado(
                        "As Configurações mudaram com uma venda na tela. Volte a ela antes de usar outra nota como modelo.".into(),
                    );
                } else if !matches!(**d, DesfechoNfeEmissao::Denegada { .. }) {
                    // sem saber se a venda ja saiu, o que foi digitado nao se perde calado nem volta com o Enviar solto
                    return ModeloRecebido::PedirConfirmacao(Box::new(modelo));
                }
                self.fase = Fase::Editando;
            }
            Fase::Editando => {}
        }
        let trocou = self.config_que_espera.is_some();
        self.aplicar_a_config_que_espera(window, cx);
        if self.troca_presa {
            return ModeloRecebido::Recusado(NADA_SAI.into());
        }
        if !self.pronta {
            return ModeloRecebido::Recusado(FALTA_CONFIGURAR.into());
        }
        // o rascunho da empresa nova ainda esta' sendo lido: sem ele aqui, o modelo entrava sem perguntar e o apagava
        if trocou && self.dados.vazio() {
            if let Some(r) = self.servicos.ler_rascunho_nfe(&self.config) {
                self.por_o_rascunho(r, window, cx);
            } else if crate::servicos::ha_arquivo(
                &self.config,
                crate::modelo::nfe_rascunho::ARQUIVO,
            ) {
                // ha' um rascunho que nao se leu agora: so' a pessoa pode mandar passar por cima
                return ModeloRecebido::PedirConfirmacao(Box::new(modelo));
            }
        }
        if self.dados.vazio() {
            self.usar_modelo(modelo, false, window, cx);
            ModeloRecebido::Aplicado
        } else {
            ModeloRecebido::PedirConfirmacao(Box::new(modelo))
        }
    }

    /// Poe a nota escolhida no assistente, no lugar do que havia. `confirmou`: a pessoa mandou apagar tambem o rascunho salvo.
    pub(super) fn usar_modelo(
        &mut self,
        modelo: ModeloNfe,
        confirmou: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &self.fase {
            Fase::Editando => {}
            Fase::Desfecho(d) if !d.deixa_pendente() => self.fase = Fase::Editando,
            Fase::Desfecho(_) | Fase::Enviando(_) => return,
        }
        self.aplicar_a_config_que_espera(window, cx);
        if self.troca_presa {
            return;
        }
        self.ja_enviada = false;
        self.passo = PassoNfe::ParaQuem;
        self.tentou = false;
        // o "Entendo" foi dito para a nota anterior
        self.entendo = false;
        let dados = DadosNfe {
            avisos_do_modelo: modelo.avisos,
            ..modelo.dados
        };
        self.aplicar_dados(dados, window, cx);
        self.so_se_faltar &= !confirmou;
        self.mudou(cx);
    }

    /// Poe todos os dados nos campos da tela.
    pub(super) fn aplicar_dados(
        &mut self,
        dados: DadosNfe,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dados = dados;
        self.cliente_buscado = None;
        self.cliente_preenchido = None;
        self.esquecer_o_cadastro();
        for campo in CampoNova::TODOS {
            let texto = campo.texto(&self.dados);
            self.por_no_campo(campo, &texto, window, cx);
        }
        self.anotar_o_cliente();
        self.reconstruir_linhas(window, cx);
        self.busca.update(cx, |e, cx| e.set_value("", window, cx));
    }

    /// Poe o texto no campo da tela (sem disparar `Change`).
    pub(super) fn por_no_campo(
        &mut self,
        campo: CampoNova,
        texto: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(e) = self.entradas.get(&campo) {
            crate::telas::digitacao::reescrever(e, texto, window, cx);
        }
    }

    /// O aviso da venda que outra janela ja enviou, enquanto a pessoa nao diz que conferiu.
    pub(super) fn aviso_de_enviada(&self) -> Option<DesfechoNfeEmissao> {
        self.ja_enviada.then(|| DesfechoNfeEmissao::ConfiraNaLista {
            texto: envio::VENDA_JA_ENVIADA.into(),
            em_outra: false,
        })
    }

    /// O assistente esta travado para edicao (enviando ou com desfecho na tela).
    pub(super) fn travado(&self) -> bool {
        !matches!(self.fase, Fase::Editando)
    }

    /// Os dados mudaram: a conferencia e o aviso da SEFAZ ficam velhos, o rascunho e' agendado.
    pub(super) fn mudou(&mut self, cx: &mut Context<Self>) {
        // esvaziado, o formulario ja e' outra venda: na gravacao adiada, o que se digitasse antes dela herdaria a identidade
        if self.dados.vazio() && !self.dados.venda.is_empty() {
            self.saiu = std::mem::take(&mut self.dados.venda);
        }
        self.conferencia = ConferenciaNfe::default();
        self.conferindo = false;
        self.versao_da_conferencia += 1;
        self.rejeicao = self.aviso_de_enviada();
        self.resposta_da_outra = false;
        self.recuperado = false;
        self.status = None;
        self.epec_aberto = false;
        self.agendar_rascunho(cx);
        cx.notify();
    }

    fn ao_digitar(
        &mut self,
        campo: CampoNova,
        texto: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.travado() {
            return;
        }
        let normal = campo.definir(&mut self.dados, texto);
        if normal != texto {
            self.por_no_campo(campo, &normal, window, cx);
        }
        self.mudou(cx);
        if campo == CampoNova::Documento {
            // outro documento: o cliente ja nao e' o do cadastro
            self.origem_do_cliente = None;
            self.procurar_cliente(window, cx);
        }
    }

    /// O documento esta completo e confere: procura na pasta (fora da tela) a NF-e mais recente desse cliente e completa
    /// os campos vazios. O que a pessoa digitou fica.
    fn procurar_cliente(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let doc = self.dados.documento_limpo();
        if !documento_confere(&doc) {
            self.cliente_buscado = None;
            self.cliente_preenchido = None;
            return;
        }
        if self.cliente_buscado.as_deref() == Some(doc.as_str()) {
            return;
        }
        self.largar_o_cliente_de_antes(&doc, window, cx);
        self.cliente_buscado = Some(doc.clone());
        self.cliente_preenchido = None;
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        let procurado = doc.clone();
        cx.spawn_in(window, async move |this, cx| {
            let achado: Option<ClienteConhecido> = cx
                .background_spawn(
                    async move { servicos.cliente_conhecido_nfe(&config, &procurado) },
                )
                .await;
            this.update_in(cx, |this, window, cx| {
                let Some(c) = achado else {
                    return;
                };
                if this.travado() || this.dados.documento_limpo() != doc {
                    return;
                }
                let campos = CAMPOS_DO_CLIENTE_NFE
                    .into_iter()
                    .filter(|c| *c != CampoNova::Documento);
                let antes: Vec<_> = campos.map(|c| (c, c.texto(&this.dados))).collect();
                let sem = this.dados.clone();
                let feitos = c.completar(&mut this.dados);
                if feitos.is_empty() {
                    return;
                }
                // so' o que a pasta trouxe: o que a pessoa digitou nao sai com a troca do documento
                let postos = antes
                    .into_iter()
                    .map(|(c, t)| (c, t, c.texto(&this.dados)))
                    .filter(|(_, antes, agora)| antes != agora)
                    .map(|(c, _, agora)| (c, agora))
                    .collect();
                this.do_cliente = Preenchido::com_mais(this.do_cliente.take(), doc.clone(), postos);
                this.respostas_do_cliente = RespostasDoCliente::com_mais(
                    this.respostas_do_cliente.take(),
                    doc.clone(),
                    &sem,
                    &this.dados,
                );
                for campo in CampoNova::TODOS {
                    let texto = campo.texto(&this.dados);
                    this.por_no_campo(campo, &texto, window, cx);
                }
                this.mudou(cx);
                this.cliente_preenchido = Some(c.aviso(&feitos));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Anota que os campos do cliente, como estao, sao de quem tem o documento que esta na tela.
    pub(super) fn anotar_o_cliente(&mut self) {
        // o documento pela metade (o rascunho voltou no meio da digitacao) nao e' de ninguem: completa-lo nao troca o cliente
        let titular = Some(self.dados.documento_limpo()).filter(|d| documento_confere(d));
        self.respostas_do_cliente = RespostasDoCliente::de(titular.clone(), &self.dados);
        self.do_cliente = Preenchido::novo(
            titular,
            CAMPOS_DO_CLIENTE_NFE
                .into_iter()
                .filter(|c| *c != CampoNova::Documento)
                .map(|c| (c, c.texto(&self.dados)))
                .collect(),
        );
    }

    /// O documento passou a ser de outro cliente: o nome, a IE, o endereco e as respostas sobre ele que a tela tinha posto saem.
    fn largar_o_cliente_de_antes(
        &mut self,
        documento: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sair = (self.do_cliente.as_ref())
            .map(|p| p.a_largar(documento, |c| c.texto(&self.dados)))
            // CALADO-OK: nada veio preenchido de outro cliente, e a tela fica como a pessoa deixou
            .unwrap_or_default();
        // as respostas saem mesmo que o nome e o endereco tenham sido digitados: elas vieram com o outro documento
        let respostas = (self.respostas_do_cliente.as_ref())
            .is_some_and(|r| r.largar(documento, &mut self.dados));
        if respostas {
            self.respostas_do_cliente = None;
        }
        if sair.is_empty() && !respostas {
            return;
        }
        if !sair.is_empty() {
            for campo in sair {
                campo.definir(&mut self.dados, "");
                self.por_no_campo(campo, "", window, cx);
            }
            (self.dados.consumo, self.dados.contribuinte) = (None, None);
            self.do_cliente = None;
        }
        self.mudou(cx);
    }

    /// "Buscar endereco pelo CEP": so' no clique (o CEP sai da maquina). Preenche logradouro, bairro e municipio que
    /// vierem; o que nao vier fica como estava.
    pub(super) fn buscar_cep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.buscando_cep || self.travado() {
            return;
        }
        let Ok(cep) = rustnf_app::cep::cep_limpo(&self.dados.cep) else {
            self.aviso_cep = Some("Digite o CEP com 8 dígitos para buscar o endereço.".into());
            cx.notify();
            return;
        };
        let busca = self.servicos.busca_cep();
        self.buscando_cep = true;
        self.aviso_cep = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let r = match crate::fora::rede(busca.buscar(cep.clone())) {
                Some(tarefa) => tarefa
                    .await
                    .unwrap_or(Err(rustnf_app::cep::ErroCep::Indisponivel)),
                None => Err(rustnf_app::cep::ErroCep::Indisponivel),
            };
            this.update_in(cx, |this, window, cx| {
                this.buscando_cep = false;
                // a pessoa trocou o CEP (outro cliente, nota nova) enquanto a busca voltava: a resposta nao e' mais desta tela
                if this.travado() || rustnf_app::cep::cep_limpo(&this.dados.cep).ok() != Some(cep) {
                    cx.notify();
                    return;
                }
                match r {
                    Ok(e) => {
                        for (campo, valor) in [
                            (CampoNova::Logradouro, e.logradouro.as_str()),
                            (CampoNova::Bairro, e.bairro.as_str()),
                            (CampoNova::CodMunicipio, e.municipio.as_str()),
                        ] {
                            if !valor.is_empty() {
                                let normal = campo.definir(&mut this.dados, valor);
                                this.por_no_campo(campo, &normal, window, cx);
                            }
                        }
                        this.mudou(cx);
                    }
                    Err(rustnf_app::cep::ErroCep::NaoEncontrado) => {
                        this.aviso_cep = Some(
                            "CEP não encontrado. Confira os dígitos ou preencha o endereço a mão."
                                .into(),
                        );
                    }
                    Err(_) => {
                        this.aviso_cep = Some(
                            "A busca do CEP não respondeu agora. Preencha o endereço a mão.".into(),
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---------------------------------------------------------------- escolhas

    /// Aplica uma escolha simples aos dados (se o assistente nao esta travado) e refaz o que depende dela.
    pub(super) fn escolher(&mut self, f: impl FnOnce(&mut DadosNfe), cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        f(&mut self.dados);
        self.mudou(cx);
    }

    // ---------------------------------------------------------------- navegacao

    /// O que falta neste passo (so' o que impede de seguir).
    pub(super) fn pendencias_do_passo(&self, passo: PassoNfe) -> Vec<PendenciaNfe> {
        self.todas_as_pendencias()
            .into_iter()
            .filter(|p| p.passo == passo)
            .collect()
    }

    /// Todas as pendencias locais.
    pub(super) fn todas_as_pendencias(&self) -> Vec<PendenciaNfe> {
        let mut p = pendencias(&self.dados, &self.ctx);
        if self.leitura_ruim {
            if let Some((n, m, como)) = sem_o_cadastro(&self.dados.itens, &self.ctx) {
                let como = format!("{como} Ou digite a classificação nos detalhes do produto (000001 é a integral).");
                p.push(PendenciaNfe::nova(PassoNfe::OQueVendeu, m, como).do_item(n));
            }
        }
        p
    }

    /// "Continuar": confere o passo e segue; com pendencia, ela aparece e o passo nao muda.
    pub(super) fn continuar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.travado() || !self.pronta {
            return;
        }
        if !self.pendencias_do_passo(self.passo).is_empty() {
            self.tentou = true;
            cx.notify();
            return;
        }
        if let Some(proximo) = self.passo.proximo() {
            self.ir_para_o_passo(proximo, window, cx);
        }
    }

    /// "Voltar".
    pub(super) fn voltar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        if let Some(anterior) = self.passo.anterior() {
            self.ir_para_o_passo(anterior, window, cx);
        }
    }

    /// Vai ao passo (o que a lista de passos e os botoes que levam ao problema usam).
    pub(super) fn ir_para_o_passo(
        &mut self,
        passo: PassoNfe,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.travado() {
            return;
        }
        self.completar_a_classificacao(window, cx);
        self.passo = passo;
        self.tentou = false;
        self.rolagem.set_offset(gpui_kit::Point::default());
        if passo == PassoNfe::Conferir {
            self.conferir(window, cx);
        }
        self.agendar_rascunho(cx);
        cx.notify();
    }

    /// O produto sem a classificacao do IBS/CBS fica com a do cadastro, e o campo a mostra. Diz se algum mudou.
    pub(super) fn completar_a_classificacao(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mudaram = self.cadastro.completar(&mut self.dados.itens, &self.ctx);
        for n in &mudaram {
            let class = self.dados.itens[*n].class_trib.clone();
            let campo = (self.linhas.get(*n)).and_then(|l| l.entradas.get(&CampoItem::ClassTrib));
            if let Some(e) = campo {
                e.update(cx, |e, cx| e.set_value(class, window, cx));
            }
        }
        !mudaram.is_empty()
    }

    /// Depois de reler o cadastro: a nota aberta ganha a classificacao que faltava, e a conferencia se refaz.
    pub(super) fn aplicar_o_cadastro(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        if self.completar_a_classificacao(window, cx) {
            self.mudou(cx);
        }
        // sempre: a leitura que falhou, ou a que voltou a funcionar, muda o que a conferencia diz
        if self.passo == PassoNfe::Conferir {
            self.conferir(window, cx);
        }
    }

    /// Confere o pedido pela camada de aplicacao (as regras do leiaute e da SEFAZ), fora da tela e sem rede.
    pub(super) fn conferir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.completar_a_classificacao(window, cx);
        let locais = self.todas_as_pendencias();
        self.versao_da_conferencia += 1;
        if !locais.is_empty() {
            self.conferencia = ConferenciaNfe {
                erros: locais,
                ..ConferenciaNfe::default()
            };
            self.conferindo = false;
            return;
        }
        let Ok(pedido) = crate::modelo::nfe_nova::pedido(&self.dados, &self.ctx) else {
            return;
        };
        self.conferindo = true;
        let diferentes = (self.cadastro).classificacoes_diferentes(&self.dados.itens, &self.ctx);
        let versao = self.versao_da_conferencia;
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        cx.spawn_in(window, async move |this, cx| {
            let c = cx
                .background_spawn(async move { servicos.conferir_pedido_nfe(&config, pedido) })
                .await;
            this.update(cx, |this, cx| {
                if this.versao_da_conferencia == versao {
                    this.conferencia = c;
                    let avisos = diferentes.into_iter().map(|(n, texto)| AvisoNfe {
                        item: Some(n),
                        passo: PassoNfe::OQueVendeu,
                        texto,
                    });
                    this.conferencia.avisos.extend(avisos);
                    this.conferindo = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Esvazia o assistente (e apaga o rascunho): a próxima nota.
    ///
    /// Com o pedido no ar, nada: a resposta e' desta venda, e cairia sobre a nota seguinte.
    pub(super) fn limpar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.fase, Fase::Enviando(_)) {
            return;
        }
        self.ultimo.descartou(codificar(&Rascunho {
            dados: self.dados.clone(),
            passo: self.passo,
            enviada: self.ja_enviada,
        }));
        let da_tela = self.alvo();
        self.esvaziar(window, cx);
        if da_tela.so_se_faltar {
            // a pasta mudou com a venda na tela, e pode ja' ter outro rascunho: sai so' o desta, e e' a vez do outro
            self.saiu.clone_from(&da_tela.minha);
            self.apagar_o_rascunho(da_tela, cx);
            self.carregar(false, window, cx);
        } else {
            self.apagar_o_rascunho(Alvo::default(), cx);
        }
        self.atualizar_o_contexto(cx);
    }

    /// Volta ao assistente vazio, sem tocar no rascunho da pasta.
    fn esvaziar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fase = Fase::Editando;
        self.ja_enviada = false;
        self.original = None;
        self.nao_saiu = None;
        self.passo = PassoNfe::ParaQuem;
        self.tentou = false;
        self.entendo = false;
        self.retomada = None;
        self.outras.clear();
        self.produtos_guardados = None;
        self.aviso_dos_produtos = None;
        self.copiada = false;
        self.aplicar_dados(DadosNfe::default(), window, cx);
        self.mudou(cx);
        // o rascunho que `mudou` agendou nao grava
        self.versao += 1;
        self.por_apagar = None;
    }
}
