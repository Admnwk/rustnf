// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A tela Nova nota: so' desenho e ligacao de eventos. O estado do formulario, a conferencia, a previa, a sugestao, o
//! rascunho e o desfecho da emissao moram em `modelo`; o que mexe em disco, no certificado e na rede mora em
//! `servicos`. Tudo que pode demorar roda fora da linha da tela.

mod cadastro;
mod dialogos;
mod emissao;
mod formulario;
mod painel;
mod resultado;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, ScrollHandle, Subscription, Window,
};
use rustnf_app::config::Config;

use crate::modelo::conferencia::{self, Conferencia, Pendencia};
use crate::modelo::emissao::MensagemSefin;
use crate::modelo::nota::{CampoNota, DadosNota, SecaoNota};
use crate::modelo::pedido::{Contexto, PedidoCongelado};
use crate::modelo::preenchido::Preenchido;
use crate::modelo::previa::{self, PreviaIbsCbs};
use crate::modelo::rascunho::{codificar, ARQUIVO};
use crate::modelo::sugestao::{self, Servico, Sugestao};
use crate::modelo::tomador;
use crate::servicos::Servicos;
use crate::telas::escolher_cadastro::{EscolherCadastro, PedidoDeCadastro};
use crate::telas::rascunho::{self, Alvo, Dela, Fez, Ultimo};
use crate::telas::senha::DialogoSenha;
use crate::telas::troca_presa::NADA_SAI;

/// O que a tela pede a janela.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum EventoNota {
    /// Ir as Configuracoes, na aba das aliquotas.
    IrParaAliquotas,
    /// A Sefin autorizou uma nota (ou a achou ja emitida): a lista de notas deve ser lida de novo.
    NotaAutorizada,
    /// Os cadastros: abrir a tela, ou abrir o formulario com o que esta na nota.
    Cadastro(PedidoDeCadastro),
}

/// O que acontece quando outra tela pede para usar uma nota como modelo.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Modelo {
    /// Os dados da nota viraram o formulario.
    Aplicado,
    /// O formulario tem dados digitados: a tela dona pergunta antes de substituir.
    PedirConfirmacao(Box<DadosNota>),
    /// Nao da para substituir agora: a frase diz por que.
    Recusado(String),
}

/// Poe a nota no rascunho da pasta, sem passar por cima do de outra que o `alvo` protege. `true` = a pasta tem o que esta' na tela.
fn gravar_na_pasta(servicos: &Servicos, config: &Config, dados: &DadosNota, alvo: &Alvo) -> Fez {
    alvo.gravar(
        config,
        ARQUIVO,
        codificar(dados),
        || na_pasta(servicos, config),
        || servicos.gravar_rascunho(config, dados).is_ok(),
    )
}

/// O rascunho que a pasta tem. `None` = nao se le.
fn na_pasta(servicos: &Servicos, config: &Config) -> Option<Dela> {
    servicos.ler_rascunho(config).map(|r| dela(&r))
}

fn dela(r: &DadosNota) -> Dela {
    Dela {
        bytes: codificar(r),
        identidade: r.identidade.clone(),
    }
}

/// Tira o rascunho do `alvo` da pasta.
fn tirar_da_pasta(servicos: &Servicos, config: &Config, alvo: &Alvo) -> Fez {
    alvo.tirar(
        config,
        ARQUIVO,
        || na_pasta(servicos, config),
        || servicos.apagar_rascunho(config).is_ok(),
    )
}

/// Quanto tempo depois da ultima mudanca o rascunho e' gravado.
const ESPERA_DO_RASCUNHO: Duration = Duration::from_millis(700);

/// A etapa do envio que esta acontecendo de verdade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Etapa {
    /// Abrindo o certificado (disco e senha).
    AbrindoCertificado,
    /// Enviando para a Sefin Nacional.
    Enviando,
}

/// O resultado de uma emissao autorizada, para a tela de resultado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Concluida {
    pub(super) numero: String,
    pub(super) chave: String,
    pub(super) guardada: bool,
    pub(super) aviso: Option<String>,
    pub(super) recuperada: bool,
    /// Nota recuperada que nao e' a do formulario: em que difere.
    pub(super) diferencas: Vec<String>,
    pub(super) alertas: Vec<MensagemSefin>,
}

/// Onde a emissao esta.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Fase {
    /// Editando o formulario.
    Editando,
    /// Enviando o pedido congelado.
    Enviando {
        etapa: Etapa,
        /// Ainda nao ha pedido congelado enquanto se abre o certificado pela primeira vez.
        tentativa: Option<PedidoCongelado>,
    },
    /// Sem resposta: o pedido continua congelado e o formulario, travado.
    Pendente {
        tentativa: PedidoCongelado,
        texto: String,
    },
    /// Autorizada.
    Concluida(Concluida),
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

/// A tela.
pub(super) struct NovaNota {
    pub(super) servicos: Arc<Servicos>,
    pub(super) config: Config,
    pub(super) ctx: Contexto,
    /// A configuracao ja chegou e esta completa.
    pub(super) pronta: bool,
    pub(super) dados: DadosNota,
    pub(super) entradas: BTreeMap<CampoNota, Entity<InputState>>,
    pub(super) descricao: Entity<TextareaState>,
    pub(super) busca: Entity<InputState>,
    pub(super) resultados: Vec<Servico>,
    pub(super) conferencia: Conferencia,
    pub(super) previa_ibs: PreviaIbsCbs,
    pub(super) sugestao: Sugestao,
    /// Campos em que a pessoa ja passou (so' esses mostram erro antes de tentar emitir).
    pub(super) tocados: BTreeSet<CampoNota>,
    /// A pessoa tentou emitir ou clicou numa pendencia: todos os erros aparecem.
    pub(super) mostrar_tudo: bool,
    pub(super) federais_abertas: bool,
    pub(super) numero_provisorio: u64,
    pub(super) fase: Fase,
    /// Campos que a Sefin ou a biblioteca apontaram, com a frase, ate a pessoa mexer neles.
    pub(super) marcas: BTreeMap<CampoNota, String>,
    pub(super) rejeicao: Option<Vec<MensagemSefin>>,
    pub(super) recusa: Option<Pendencia>,
    pub(super) desistencia: Option<String>,
    /// A resposta que esta' no topo e' da nota da empresa de antes (trocaram de empresa com o envio no ar).
    pub(super) resposta_da_outra: bool,
    pub(super) rascunho: EstadoDoRascunho,
    pub(super) recuperado: bool,
    /// O rascunho gravado antes tem de sair da pasta (o formulario ficou vazio, ou a nota saiu), e ainda nao saiu.
    por_apagar: Option<Alvo>,
    /// A pessoa ainda nao viu o rascunho que a pasta pode ter: gravar por cima dele, so' se ela mandar.
    so_se_faltar: bool,
    /// O rascunho que esta tela gravou, ou leu, por ultimo.
    ultimo: Ultimo,
    /// A tela foi esvaziada a' mao, e a pasta pode ter outro rascunho: e' a vez dele.
    pub(super) abrir_o_outro: bool,
    /// "Abrir o da pasta" ja' esta' lendo, desde esta versao da tela: o segundo clique nao le de novo.
    pub(super) abrindo: Option<u64>,
    /// A identidade da nota que acabou de sair da tela: o rascunho dela que ainda estiver na pasta nova nao volta.
    saiu: String,
    /// A ultima nota emitida.
    pub(super) vendida: String,
    /// A ultima gravacao achou na pasta o que a pessoa ainda nao viu.
    ocupada: bool,
    /// A pasta nao deixou apagar o rascunho de antes, e a pessoa ainda nao foi avisada.
    pub(super) nao_saiu_da_pasta: bool,
    /// A versao do rascunho gravada (ou apagada) por ultimo: a tarefa atrasada nao passa por cima.
    pub(super) rascunho_gravado: Arc<std::sync::Mutex<u64>>,
    versao: u64,
    pub(super) valor_fiscal_entendido: bool,
    /// Ja' ha uma nota igual a esta na pasta: a confirmacao avisa. `None` = ainda se procura.
    pub(super) nota_igual: Option<Option<String>>,
    /// A configuracao de outra empresa, pasta ou ambiente que chegou com uma tentativa em aberto: vale quando ela terminar.
    pub(super) config_que_espera: Option<(Config, bool)>,
    /// A troca de empresa espera porque o rascunho nao gravou: nada se emite ate' guardar ou descartar.
    pub(super) troca_presa: bool,
    /// A busca de nota igual de agora: a resposta de uma anterior nao vale.
    pub(super) busca_da_igual: u64,
    /// O dialogo da senha em uso e a tentativa que espera por ela.
    pub(super) senha_pedida: Option<(Entity<DialogoSenha>, PedidoCongelado)>,
    pub(super) sub_senha: Option<Subscription>,
    pub(super) rolagem: ScrollHandle,
    pub(super) copiada: bool,
    /// O PDF da nota autorizada: `Some(Ok(()))` = sendo gerado, `Some(Err(..))` = por que nao saiu.
    pub(super) pdf: Option<Result<(), String>>,
    /// Buscando o endereco pelo CEP.
    pub(super) buscando_cep: bool,
    /// O que a busca do CEP disse (CEP invalido, nao encontrado, servico fora).
    pub(super) aviso_cep: Option<String>,
    /// O ultimo documento de tomador procurado na pasta de notas (para nao procurar de novo a cada tecla).
    tomador_buscado: Option<String>,
    /// Os dados do tomador vieram de uma nota anterior: a frase diz de qual.
    pub(super) tomador_preenchido: Option<String>,
    /// O que a tela pos nos campos do tomador, e de quem: sai quando o CPF/CNPJ passa a ser outro.
    pub(super) do_tomador: Option<Preenchido<CampoNota>>,
    /// O dialogo "Escolher cliente" e "Escolher servico".
    pub(super) escolher: Entity<EscolherCadastro>,
    /// "Do cadastro: padaria": o tomador foi escolhido do cadastro (some quando o documento muda).
    pub(super) origem_do_tomador: Option<String>,
    /// "Do cadastro: consulta".
    pub(super) origem_do_servico: Option<String>,
    /// O que o cadastro nao pode dar a nota (cliente do exterior), em palavras.
    pub(super) aviso_do_tomador: Option<String>,
    /// O que do servico do cadastro nao coube na nota.
    pub(super) aviso_do_servico: Option<String>,
    carregada: bool,
    subs: Vec<Subscription>,
}

impl EventEmitter<EventoNota> for NovaNota {}

/// O campo e' um campo de uma linha (nao e' a descricao nem uma escolha).
pub(super) fn eh_entrada(campo: CampoNota) -> bool {
    !matches!(
        campo,
        CampoNota::Descricao | CampoNota::Tributacao | CampoNota::Retencao | CampoNota::IndFinal
    )
}

fn dica(campo: CampoNota) -> &'static str {
    match campo {
        CampoNota::TomadorDocumento => "CNPJ ou CPF",
        CampoNota::TomadorNome => "Nome ou razão social",
        CampoNota::TomadorIm => "Opcional",
        CampoNota::TomadorEmail => "nome@exemplo.com.br",
        CampoNota::TomadorFone => "(11) 98888-7777",
        CampoNota::EnderecoCep => "00000-000",
        CampoNota::EnderecoLogradouro => "Rua, avenida...",
        CampoNota::EnderecoNumero => "S/N se não houver",
        CampoNota::EnderecoComplemento => "Opcional",
        CampoNota::EnderecoBairro => "Bairro",
        CampoNota::EnderecoMunicipio => "Ex.: 3550308",
        CampoNota::Ctribnac => "00.00.00",
        CampoNota::MunicipioPrestacao => "Vazio: o do emitente",
        CampoNota::Nbs => "0.0000.00.00",
        CampoNota::CtribMun => "Opcional",
        CampoNota::CodInterno => "Opcional",
        CampoNota::ValorServico
        | CampoNota::DescontoIncondicionado
        | CampoNota::DescontoCondicionado
        | CampoNota::Irrf
        | CampoNota::Csll
        | CampoNota::Previdencia
        | CampoNota::PisBase => "0,00",
        CampoNota::Competencia => "DD/MM/AAAA",
        CampoNota::AliquotaIss => "Ex.: 2,5",
        CampoNota::PercentualSn
        | CampoNota::PercentualFederal
        | CampoNota::PercentualEstadual
        | CampoNota::PercentualMunicipal
        | CampoNota::PisAliquotaPis
        | CampoNota::PisAliquotaCofins => "0,00",
        CampoNota::PisCst => "Ex.: 01",
        CampoNota::PisTipoRetencao => "0 a 9",
        CampoNota::CindOp => "6 dígitos",
        CampoNota::ClassTrib => "6 dígitos",
        CampoNota::Descricao
        | CampoNota::Tributacao
        | CampoNota::Retencao
        | CampoNota::IndFinal => "",
    }
}

const FALTA_CONFIGURAR: &str =
    "Complete a configuração (emitente, certificado e pasta das notas) para emitir uma nota.";

impl NovaNota {
    /// Cria a tela (ainda sem configuracao: `definir_config` a poe para funcionar).
    pub(super) fn new(
        servicos: Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let config = Config::default();
        let ctx = servicos.contexto_da_nota(&config);
        let mut entradas = BTreeMap::new();
        for campo in CampoNota::TODOS {
            if eh_entrada(campo) {
                let e = cx.new(|cx| InputState::new(window, cx).placeholder(dica(campo)));
                entradas.insert(campo, e);
            }
        }
        let descricao = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("O que foi feito, para quem e em que condições")
                .auto_grow(3, 8)
        });
        let busca = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Buscar o serviço por palavra ou código")
        });
        let dados = ctx.nota_nova();
        let escolher = {
            let s = Arc::clone(&servicos);
            cx.new(|cx| EscolherCadastro::new(s, window, cx))
        };
        let mut nova = Self {
            servicos,
            config,
            ctx,
            pronta: false,
            dados,
            entradas,
            descricao,
            busca,
            resultados: Vec::new(),
            conferencia: Conferencia::default(),
            previa_ibs: PreviaIbsCbs::Desligada,
            sugestao: Sugestao::default(),
            tocados: BTreeSet::new(),
            mostrar_tudo: false,
            federais_abertas: false,
            numero_provisorio: 1,
            fase: Fase::Editando,
            marcas: BTreeMap::new(),
            rejeicao: None,
            recusa: None,
            desistencia: None,
            resposta_da_outra: false,
            rascunho: EstadoDoRascunho::Nenhum,
            recuperado: false,
            por_apagar: None,
            so_se_faltar: true,
            ultimo: Ultimo::default(),
            abrir_o_outro: false,
            abrindo: None,
            saiu: String::new(),
            vendida: String::new(),
            ocupada: false,
            nao_saiu_da_pasta: false,
            rascunho_gravado: Arc::default(),
            versao: 0,
            valor_fiscal_entendido: false,
            nota_igual: None,
            config_que_espera: None,
            troca_presa: false,
            busca_da_igual: 0,
            senha_pedida: None,
            sub_senha: None,
            rolagem: ScrollHandle::new(),
            copiada: false,
            pdf: None,
            buscando_cep: false,
            aviso_cep: None,
            tomador_buscado: None,
            tomador_preenchido: None,
            do_tomador: None,
            escolher,
            origem_do_tomador: None,
            origem_do_servico: None,
            aviso_do_tomador: None,
            aviso_do_servico: None,
            carregada: false,
            subs: Vec::new(),
        };
        nova.ligar(window, cx);
        nova.recalcular();
        nova
    }

    fn ligar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pares: Vec<(CampoNota, Entity<InputState>)> =
            self.entradas.iter().map(|(c, e)| (*c, e.clone())).collect();
        for (campo, e) in pares {
            let s = cx.subscribe_in(
                &e,
                window,
                move |this, entrada, evento: &InputEvent, window, cx| match evento {
                    InputEvent::Change => {
                        let texto = entrada.read(cx).value().to_string();
                        this.ao_digitar(campo, &texto, window, cx);
                    }
                    InputEvent::Focus if DadosNota::e_dinheiro(campo) => {
                        crate::telas::digitacao::entrar_no_dinheiro(entrada, window, cx);
                    }
                    InputEvent::Blur => {
                        if DadosNota::e_dinheiro(campo) && !this.travado() {
                            let texto =
                                crate::telas::digitacao::sair_do_dinheiro(entrada, window, cx);
                            this.dados.definir(campo, &texto);
                        }
                        this.ao_sair(campo, cx);
                    }
                    _ => {}
                },
            );
            self.subs.push(s);
        }
        let descricao = self.descricao.clone();
        let s = cx.subscribe_in(
            &descricao,
            window,
            |this, entrada, evento: &InputEvent, window, cx| match evento {
                InputEvent::Change => {
                    let texto = entrada.read(cx).value().to_string();
                    this.ao_digitar(CampoNota::Descricao, &texto, window, cx);
                }
                InputEvent::Blur => this.ao_sair(CampoNota::Descricao, cx),
                _ => {}
            },
        );
        self.subs.push(s);
        let busca = self.busca.clone();
        let s = cx.subscribe_in(
            &busca,
            window,
            |this, entrada, evento: &InputEvent, _, cx| {
                if matches!(evento, InputEvent::Change) {
                    let termo = entrada.read(cx).value().to_string();
                    this.resultados = sugestao::buscar_servico(&termo);
                    cx.notify();
                }
            },
        );
        self.subs.push(s);
        self.ligar_cadastro(window, cx);
    }

    /// Outra tela pede para usar uma nota como modelo. Tentativa de emissao pendente ou em curso: nao substitui. Com
    /// algo digitado: pede confirmacao. Formulario vazio (ou tela de resultado): aplica na hora.
    pub(super) fn receber_modelo(
        &mut self,
        dados: DadosNota,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Modelo {
        if !self.pronta {
            return Modelo::Recusado(FALTA_CONFIGURAR.into());
        }
        match &self.fase {
            Fase::Enviando { .. } => {
                return Modelo::Recusado(
                    "Há uma nota sendo enviada agora. Espere o resultado antes de usar outra como modelo.".into(),
                );
            }
            Fase::Pendente { .. } => {
                return Modelo::Recusado(
                    "A Nova nota tem uma tentativa sem resposta da Sefin. Tente de novo ou desista dela antes de usar outra nota como modelo.".into(),
                );
            }
            Fase::Concluida(c) => {
                // a nota que acabou de sair e' a do formulario: nada a perder. Uma recuperada de outra tentativa deixa o
                // formulario como a pessoa o tinha
                if c.diferencas.is_empty() {
                    self.dados = self.nota_nova_de_hoje();
                }
                self.fase = Fase::Editando;
            }
            Fase::Editando => {}
        }
        // o modelo e' da empresa escolhida agora: aplicada depois dele, a troca o levava para o rascunho da de antes
        if let Some((config, completa)) = self.config_que_espera.take() {
            self.definir_config(config, completa, window, cx);
            if self.troca_presa {
                return Modelo::Recusado(NADA_SAI.into());
            }
            if !self.pronta {
                return Modelo::Recusado(FALTA_CONFIGURAR.into());
            }
            // o rascunho da empresa nova ainda esta' sendo lido: sem ele aqui, o modelo entrava sem perguntar e o apagava
            if self.dados.vazio(&self.ctx.hoje()) {
                if let Some(r) = self.servicos.ler_rascunho(&self.config) {
                    self.por_o_rascunho(r, window, cx);
                } else if crate::servicos::ha_arquivo(
                    &self.config,
                    crate::modelo::rascunho::ARQUIVO,
                ) {
                    // ha' um rascunho que nao se leu agora: so' a pessoa pode mandar passar por cima
                    return Modelo::PedirConfirmacao(Box::new(dados));
                }
            }
        }
        if self.dados.vazio(&self.ctx.hoje()) {
            self.usar_modelo(dados, false, window, cx);
            Modelo::Aplicado
        } else {
            Modelo::PedirConfirmacao(Box::new(dados))
        }
    }

    /// Poe os dados da nota escolhida no formulario, no lugar do que havia. `confirmou`: a pessoa mandou apagar tambem o rascunho salvo.
    pub(super) fn usar_modelo(
        &mut self,
        dados: DadosNota,
        confirmou: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.fase, Fase::Editando) {
            return;
        }
        let dados = DadosNota {
            do_modelo: true,
            ..dados
        };
        self.aplicar_dados(dados, window, cx);
        self.tocados.clear();
        self.marcas.clear();
        self.mostrar_tudo = false;
        self.so_se_faltar &= !confirmou;
        self.mudou(cx);
        self.atualizar_numero(cx);
    }

    /// A janela entrega a configuracao (a efetiva: arquivo mais variaveis de ambiente) quando ela chega ou muda.
    pub(super) fn definir_config(
        &mut self,
        config: Config,
        completa: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // a tentativa em aberto e' da empresa, da pasta e do ambiente em que ela nasceu: "Tentar de novo" vai para la'
        // com a senha pedida, o envio ja' comecou: digitada, ela enviaria pela empresa nova
        if (self.travado() || self.senha_pedida.is_some())
            && crate::servicos::outro_emissor(&self.config, &config)
        {
            self.config_que_espera = Some((config, completa));
            cx.notify();
            return;
        }
        self.config_que_espera = None;
        let trocou_de_pasta = self.carregada && crate::servicos::outra_pasta(&self.config, &config);
        // o que estava digitado e' da empresa de antes: fica no rascunho dela. Se a pasta dela nao grava, a troca espera a pessoa
        // decidir: com a empresa nova por baixo, a nota de uma sairia pela outra
        let digitado = !self.travado() && !self.dados.vazio(&self.ctx.hoje());
        let troca = trocou_de_pasta && crate::servicos::outra_empresa(&self.config, &config);
        // o rascunho que faltava apagar e' da pasta de antes: o da nova nao se toca
        let limpa = trocou_de_pasta && self.por_apagar.is_some();
        let guardou = !(troca || limpa) || self.guardar_o_rascunho_agora();
        self.troca_presa = troca && digitado && !guardou;
        if self.troca_presa {
            self.rascunho = EstadoDoRascunho::Falhou;
            self.config_que_espera = Some((config, completa));
            cx.notify();
            return;
        }
        if !guardou {
            crate::telas::troca_presa::avisar_que_ficou(window, cx);
        }
        if trocou_de_pasta {
            self.por_apagar = None;
        }
        // a mesma empresa em outra pasta: o que esta' na tela vai para a pasta nova, que e' a unica que se le depois
        let so_a_pasta = trocou_de_pasta && !troca;
        let primeira = !self.carregada && completa;
        self.ctx = self.servicos.contexto_da_nota(&config);
        // a aliquota padrao do emitente aparece como dica no campo (vale quando ele fica vazio)
        let padrao = self.ctx.emitente.aliquota_iss.trim().replace('.', ",");
        let dica_iss = if padrao.is_empty() {
            dica(CampoNota::AliquotaIss).to_string()
        } else {
            format!("Padrão: {padrao}")
        };
        if let Some(e) = self.entradas.get(&CampoNota::AliquotaIss).cloned() {
            e.update(cx, |s, cx| s.set_placeholder(dica_iss, window, cx));
        } // formulario ainda sem nada digitado: a chave do grupo IBS/CBS acompanha o regime da configuracao que chegou
        if matches!(self.fase, Fase::Editando) && self.dados.vazio(&self.ctx.hoje()) {
            self.dados.ibscbs_ativo = self.ctx.regime().informa_ibscbs_por_padrao();
        }
        self.config = config;
        self.pronta = completa;
        if troca {
            self.esvaziar(window, cx);
        }
        if trocou_de_pasta {
            // vale tambem com a nota a caminho, ou ja' concluida: o rascunho que a pasta nova tem e' de outra
            self.so_se_faltar = true;
            if so_a_pasta && digitado {
                self.agendar_rascunho(cx);
            }
        }
        if primeira || trocou_de_pasta {
            self.carregada = true;
            self.carregar_rascunho(false, window, cx);
            self.atualizar_numero(cx);
        }
        self.recalcular();
        cx.notify();
    }

    /// A troca que esperava o envio terminar. A resposta dele (recusa, desistencia) fica na tela: a pessoa ainda nao a viu.
    pub(super) fn aplicar_a_config_que_espera(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((config, completa)) = self.config_que_espera.take() else {
            return;
        };
        let outra = crate::servicos::outra_empresa(&self.config, &config);
        let resposta = (
            self.rejeicao.take(),
            self.recusa.take(),
            self.desistencia.take(),
        );
        self.definir_config(config, completa, window, cx);
        self.resposta_da_outra = outra
            && !self.troca_presa
            && (resposta.0.is_some() || resposta.1.is_some() || resposta.2.is_some());
        (self.rejeicao, self.recusa, self.desistencia) = resposta;
    }

    /// "Tentar guardar de novo": guardou, troca.
    pub(super) fn guardar_e_trocar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dados.vazio(&self.ctx.hoje()) {
            // esvaziada a' mao, nao ha' o que guardar: o rascunho gravado antes tambem sai
            return self.descartar_e_trocar(window, cx);
        }
        // foi a pessoa que mandou: passa por cima do que houver na pasta
        self.so_se_faltar = false;
        self.aplicar_a_config_que_espera(window, cx);
    }

    /// "Descartar e trocar de empresa": o que nao se guardou sai da tela.
    pub(super) fn descartar_e_trocar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.troca_presa || self.travado() {
            return;
        }
        self.ultimo.descartou(codificar(&self.dados));
        let da_tela = self.alvo();
        self.esvaziar(window, cx);
        // a troca apaga o rascunho gravado antes, e avisa se a pasta nao deixar
        self.por_apagar = Some(da_tela);
        self.aplicar_a_config_que_espera(window, cx);
    }

    /// O rascunho lido da pasta vai para os campos.
    fn por_o_rascunho(&mut self, dados: DadosNota, window: &mut Window, cx: &mut Context<Self>) {
        self.ultimo.guardou(codificar(&dados));
        self.aplicar_dados(dados, window, cx);
        self.recuperado = true;
        self.por_apagar = None;
        self.so_se_faltar = false;
        self.rascunho = EstadoDoRascunho::Salvo;
        cx.notify();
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
            self.carregar_rascunho(true, window, cx);
        }
    }

    /// Le o rascunho fora da tela e o poe nos campos; sem rascunho, formulario novo. `no_lugar`: a pessoa mandou trocar o que esta' na
    /// tela por ele.
    pub(super) fn carregar_rascunho(
        &mut self,
        no_lugar: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        let versao = self.versao;
        cx.spawn_in(window, async move |this, cx| {
            let (lido, config) = cx
                .background_spawn(async move { (servicos.ler_rascunho(&config), config) })
                .await;
            this.update_in(cx, |this, window, cx| {
                // clicou, mexeu e clicou de novo: quem responde e' a leitura do ultimo clique
                let do_ultimo = this.abrindo == Some(versao);
                if no_lugar && do_ultimo {
                    this.abrindo = None;
                }
                // a empresa mudou de novo enquanto se lia: este rascunho e' de outra
                if crate::servicos::outra_pasta(&this.config, &config) {
                    return;
                }
                if no_lugar && this.versao != versao {
                    if do_ultimo {
                        rascunho::avisar_que_a_tela_mudou(window, cx);
                    }
                    return;
                }
                if no_lugar {
                    match lido.filter(|_| matches!(this.fase, Fase::Editando)) {
                        Some(dados) => {
                            this.esvaziar(window, cx);
                            this.por_o_rascunho(dados, window, cx);
                        }
                        None => rascunho::avisar_que_nao_abriu(window, cx),
                    }
                    return;
                }
                // a nota que acabou de sair pode ainda estar na pasta nova: nao volta
                let volta = |d: &DadosNota| this.alvo().volta(&dela(d));
                if let Some(dados) = lido.filter(volta) {
                    if matches!(this.fase, Fase::Editando) && this.dados.vazio(&this.ctx.hoje()) {
                        this.por_o_rascunho(dados, window, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Descobre o proximo numero de DPS na pasta de notas (para a linha "DPS no N" e para a conferencia).
    pub(super) fn atualizar_numero(&mut self, cx: &mut Context<Self>) {
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        cx.spawn(async move |this, cx| {
            let numero = cx
                .background_spawn(async move { servicos.proximo_numero(&config) })
                .await;
            this.update(cx, |this, cx| {
                if let Ok(n) = numero {
                    this.numero_provisorio = n;
                    this.recalcular();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Refaz a conferencia, a previa e a sugestao com o que esta preenchido.
    pub(super) fn recalcular(&mut self) {
        self.conferencia = conferencia::conferir(&self.dados, &self.ctx, self.numero_provisorio);
        self.previa_ibs = previa::ibscbs(&self.dados, &self.ctx);
        self.sugestao = if self.dados.ibscbs_ativo {
            sugestao::sugerir(&self.dados.ctribnac_digitos(), &self.dados.nbs_digitos())
        } else {
            Sugestao::default()
        };
    }

    /// O formulario esta travado para edicao (enviando, sem resposta ou concluido).
    pub(super) fn travado(&self) -> bool {
        !matches!(self.fase, Fase::Editando)
    }

    // ---------------------------------------------------------------- digitacao

    fn ao_digitar(
        &mut self,
        campo: CampoNota,
        texto: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.travado() {
            return;
        }
        let normal = self.dados.definir(campo, texto);
        if normal != texto {
            self.por_no_campo(campo, &normal, window, cx);
        }
        self.marcas.remove(&campo);
        self.mudou(cx);
        if campo == CampoNota::TomadorDocumento {
            // outro documento: o tomador ja nao e' o do cadastro
            self.origem_do_tomador = None;
            self.largar_o_tomador_de_antes(window, cx);
            self.procurar_tomador(window, cx);
        }
    }

    /// Anota que os campos do tomador, como estao, sao de quem tem o documento que esta na tela.
    pub(super) fn anotar_o_tomador(&mut self) {
        self.do_tomador = Preenchido::novo(
            tomador::documento_completo(&self.dados),
            tomador::CAMPOS_DO_TOMADOR
                .into_iter()
                .map(|c| (c, self.dados.texto(c)))
                .collect(),
        );
    }

    /// O documento completo passou a ser de outra pessoa: o nome, o contato e o endereco que a tela tinha posto saem.
    fn largar_o_tomador_de_antes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(documento) = tomador::documento_completo(&self.dados) else {
            return;
        };
        let sair = match &self.do_tomador {
            Some(p) => p.a_largar(&documento, |c| self.dados.texto(c)),
            None => return,
        };
        if sair.is_empty() {
            return;
        }
        for campo in sair {
            self.dados.definir(campo, "");
            self.por_no_campo(campo, "", window, cx);
        }
        self.do_tomador = None;
        self.mudou(cx);
    }

    /// Com o CPF/CNPJ completo e valido, procura na pasta de notas (fora da tela) a nota mais recente desse tomador e
    /// completa os campos vazios do tomador e do endereco. O que a pessoa digitou fica.
    fn procurar_tomador(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(documento) = tomador::documento_completo(&self.dados) else {
            self.tomador_buscado = None;
            self.tomador_preenchido = None;
            return;
        };
        if self.tomador_buscado.as_deref() == Some(documento.as_str()) {
            return;
        }
        self.tomador_buscado = Some(documento.clone());
        self.tomador_preenchido = None;
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        let doc = documento.clone();
        cx.spawn_in(window, async move |this, cx| {
            let achado = cx
                .background_spawn(async move { servicos.tomador_conhecido(&config, &doc) })
                .await;
            this.update_in(cx, |this, window, cx| {
                let Some(conhecido) = achado else {
                    return;
                };
                // a pessoa mudou o documento (ou o formulario travou) enquanto a pasta era lida
                if this.travado()
                    || tomador::documento_completo(&this.dados).as_deref()
                        != Some(documento.as_str())
                {
                    return;
                }
                let feitos = conhecido.completar(&mut this.dados);
                if feitos.is_empty() {
                    return;
                }
                // so' o que a pasta trouxe: o que a pessoa digitou nao sai com a troca do documento
                let postos = feitos.iter().map(|c| (*c, this.dados.texto(*c))).collect();
                this.do_tomador =
                    Preenchido::com_mais(this.do_tomador.take(), documento.clone(), postos);
                for campo in feitos {
                    let texto = this.dados.texto(campo);
                    this.por_no_campo(campo, &texto, window, cx);
                    this.marcas.remove(&campo);
                }
                this.mudou(cx);
                this.tomador_preenchido = Some(conhecido.aviso());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn ao_sair(&mut self, campo: CampoNota, cx: &mut Context<Self>) {
        if self.tocados.insert(campo) {
            cx.notify();
        }
    }

    /// "Buscar endereco pelo CEP": so' no clique (o CEP sai da maquina). Preenche logradouro, bairro e municipio que
    /// vierem; o que nao vier fica como estava.
    pub(super) fn buscar_cep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.buscando_cep {
            return;
        }
        let cep = match rustnf_app::cep::cep_limpo(&self.dados.end_cep) {
            Ok(c) => c,
            Err(_) => {
                self.aviso_cep = Some("Digite o CEP com 8 dígitos para buscar o endereço.".into());
                cx.notify();
                return;
            }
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
                if this.travado()
                    || rustnf_app::cep::cep_limpo(&this.dados.end_cep).ok() != Some(cep)
                {
                    cx.notify();
                    return;
                }
                match r {
                    Ok(e) => {
                        for (campo, valor) in [
                            (CampoNota::EnderecoLogradouro, e.logradouro.as_str()),
                            (CampoNota::EnderecoBairro, e.bairro.as_str()),
                            (CampoNota::EnderecoMunicipio, e.municipio.as_str()),
                        ] {
                            if !valor.is_empty() {
                                let normal = this.dados.definir(campo, valor);
                                this.por_no_campo(campo, &normal, window, cx);
                            }
                        }
                        this.mudou(cx);
                    }
                    Err(rustnf_app::cep::ErroCep::NaoEncontrado) => {
                        this.aviso_cep = Some(
                            "CEP não encontrado. Confira os dígitos ou preencha o endereço à mão."
                                .into(),
                        );
                    }
                    Err(_) => {
                        this.aviso_cep = Some(
                            "A busca do CEP não respondeu agora. Preencha o endereço à mão.".into(),
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Poe o texto no campo da tela (sem disparar `Change`).
    pub(super) fn por_no_campo(
        &mut self,
        campo: CampoNota,
        texto: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if campo == CampoNota::Descricao {
            let texto = texto.to_string();
            self.descricao
                .update(cx, |e, cx| e.set_value(texto, window, cx));
        } else if let Some(e) = self.entradas.get(&campo) {
            crate::telas::digitacao::reescrever(e, texto, window, cx);
        }
    }

    /// O formulario mudou: reconfere, agenda o rascunho e redesenha.
    pub(super) fn mudou(&mut self, cx: &mut Context<Self>) {
        self.recalcular();
        self.rejeicao = None;
        self.recusa = None;
        self.desistencia = None;
        self.resposta_da_outra = false;
        self.recuperado = false;
        if self.dados.vazio(&self.ctx.hoje()) && !self.dados.identidade.is_empty() {
            // esvaziado, o formulario ja' e' outra nota
            self.saiu = std::mem::take(&mut self.dados.identidade);
        }
        self.agendar_rascunho(cx);
        cx.notify();
    }

    /// Poe todos os dados nos campos da tela.
    pub(super) fn aplicar_dados(
        &mut self,
        dados: DadosNota,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dados = dados;
        self.tomador_buscado = None;
        self.tomador_preenchido = None;
        self.esquecer_o_cadastro();
        self.sincronizar(window, cx);
        self.federais_abertas = !(self.dados.irrf.is_empty()
            && self.dados.csll.is_empty()
            && self.dados.previdencia.is_empty()
            && self.dados.pis_cst.is_empty()
            && self.dados.pis_base.is_empty());
        self.anotar_o_tomador();
        self.recalcular();
    }

    /// Poe nos campos da tela o texto de `self.dados` (sem disparar `Change`).
    pub(super) fn sincronizar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for campo in CampoNota::TODOS {
            if eh_entrada(campo) || campo == CampoNota::Descricao {
                let texto = self.dados.texto(campo);
                self.por_no_campo(campo, &texto, window, cx);
            }
        }
        self.busca.update(cx, |e, cx| e.set_value("", window, cx));
        self.resultados.clear();
    }

    // ---------------------------------------------------------------- escolhas

    pub(super) fn escolher_sem_tomador(&mut self, valor: bool, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        self.dados.sem_tomador = valor;
        self.mudou(cx);
    }

    pub(super) fn escolher_tributacao(&mut self, valor: u8, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        self.dados.tributacao = valor;
        self.marcas.remove(&CampoNota::Tributacao);
        self.mudou(cx);
    }

    pub(super) fn escolher_retencao(&mut self, valor: u8, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        self.dados.retencao = valor;
        self.marcas.remove(&CampoNota::Retencao);
        self.mudou(cx);
    }

    pub(super) fn escolher_ibscbs(&mut self, valor: bool, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        self.dados.ibscbs_ativo = valor;
        self.mudou(cx);
    }

    pub(super) fn escolher_consumidor_final(&mut self, valor: Option<u8>, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        self.dados.ind_final = valor;
        self.mudou(cx);
    }

    /// Escolhe um servico da lista de resultados: preenche o codigo (a descricao do servico e' da pessoa).
    pub(super) fn escolher_servico(
        &mut self,
        codigo: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.travado() {
            return;
        }
        let normal = self.dados.definir(CampoNota::Ctribnac, codigo);
        self.por_no_campo(CampoNota::Ctribnac, &normal, window, cx);
        self.busca.update(cx, |e, cx| e.set_value("", window, cx));
        self.resultados.clear();
        self.tocados.insert(CampoNota::Ctribnac);
        self.marcas.remove(&CampoNota::Ctribnac);
        self.mudou(cx);
    }

    /// Escolhe um dos NBS que o anexo traz para o servico.
    pub(super) fn escolher_nbs(&mut self, nbs: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        let normal = self.dados.definir(CampoNota::Nbs, nbs);
        self.por_no_campo(CampoNota::Nbs, &normal, window, cx);
        self.tocados.insert(CampoNota::Nbs);
        self.mudou(cx);
    }

    /// Aceita a proposta da correlacao: preenche so' os campos vazios.
    pub(super) fn aceitar_sugestao(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        let Some(proposta) = self.sugestao.proposta.clone() else {
            return;
        };
        for campo in proposta.aceitar(&mut self.dados) {
            let texto = self.dados.texto(campo);
            self.por_no_campo(campo, &texto, window, cx);
            self.marcas.remove(&campo);
        }
        self.mudou(cx);
    }

    pub(super) fn alternar_federais(&mut self, cx: &mut Context<Self>) {
        self.federais_abertas = !self.federais_abertas;
        cx.notify();
    }

    // ---------------------------------------------------------------- erros visiveis

    /// A mensagem de erro do campo, se ja pode aparecer: depois de a pessoa passar por ele, ou depois de tentar emitir.
    pub(super) fn erro_do(&self, campo: CampoNota) -> Option<String> {
        if let Some(m) = self.marcas.get(&campo) {
            return Some(m.clone());
        }
        if !(self.mostrar_tudo || self.tocados.contains(&campo)) {
            return None;
        }
        self.conferencia.do_campo(campo).map(|p| p.mensagem.clone())
    }

    // ---------------------------------------------------------------- rascunho

    /// O rascunho da nota da tela; vazia, o da que acabou de sair dela.
    pub(super) fn alvo(&self) -> Alvo {
        let minha = if self.dados.identidade.is_empty() {
            &self.saiu
        } else {
            &self.dados.identidade
        };
        Alvo {
            minha: minha.clone(),
            vendida: !minha.is_empty() && *minha == self.vendida,
            so_se_faltar: self.so_se_faltar,
            ultimo: self.ultimo.clone(),
        }
    }

    /// Grava (ou apaga, se e' o que falta) agora, sem esperar a pausa da digitacao: a janela vai fechar, ou a pasta mudou.
    /// `false` = o que esta' digitado nao foi gravado em lugar nenhum, ou o rascunho de antes continua na pasta.
    pub(super) fn guardar_o_rascunho_agora(&mut self) -> bool {
        let apaga = self.por_apagar.clone();
        let vazio = self.dados.vazio(&self.ctx.hoje());
        if apaga.is_none() && (vazio || !matches!(self.fase, Fase::Editando)) {
            return vazio;
        }
        // com a configuracao pela metade (falta o certificado, por exemplo) a pasta ainda e' a da empresa
        if !crate::servicos::tem_empresa(&self.config) {
            return apaga.is_some();
        }
        self.versao += 1;
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        if apaga.is_none() {
            self.dados.identificar();
        }
        let (dados, alvo, sai) = (self.dados.clone(), self.alvo(), apaga.clone());
        let fez = rascunho::agora(
            &self.rascunho_gravado,
            self.versao,
            rascunho::PRAZO,
            move || match sai {
                Some(de) => tirar_da_pasta(&servicos, &config, &de),
                None => gravar_na_pasta(&servicos, &config, &dados, &alvo),
            },
        );
        self.ocupada = fez == Fez::Ocupada;
        let fez = fez == Fez::Sim;
        if apaga.is_some() {
            self.por_apagar = apaga.filter(|_| !fez);
        } else if fez {
            self.so_se_faltar = false;
            self.rascunho = EstadoDoRascunho::Salvo;
        } else {
            self.rascunho = EstadoDoRascunho::Falhou;
        }
        fez
    }

    /// O rascunho da pasta ainda nao tem o que esta' na tela, ou ja' nao devia estar la'.
    pub(super) fn rascunho_por_gravar(&self) -> bool {
        self.por_apagar.is_some()
            || (matches!(self.fase, Fase::Editando)
                && matches!(
                    self.rascunho,
                    EstadoDoRascunho::Alterado | EstadoDoRascunho::Falhou
                ))
    }

    /// O que a pasta tem e' outro rascunho (ou nao se sabe), e o da tela nao passou por cima dele.
    pub(super) fn pasta_ocupada(&self) -> bool {
        self.ocupada
    }

    /// O que falta na pasta e' so' tirar o rascunho de antes: nada do que esta' na tela se perde.
    pub(super) fn so_falta_apagar(&self) -> bool {
        self.por_apagar.is_some()
    }

    fn agendar_rascunho(&mut self, cx: &mut Context<Self>) {
        self.versao += 1;
        let vazio = self.dados.vazio(&self.ctx.hoje());
        self.por_apagar = vazio.then(|| self.alvo());
        self.rascunho = if vazio {
            EstadoDoRascunho::Nenhum
        } else {
            EstadoDoRascunho::Alterado
        };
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

    /// Grava (ou apaga, se o formulario voltou a ficar vazio) o rascunho, fora da tela.
    fn gravar_rascunho(&mut self, cx: &mut Context<Self>) {
        if !self.pronta || !matches!(self.fase, Fase::Editando) {
            return;
        }
        let vazio = self.dados.vazio(&self.ctx.hoje());
        if !vazio {
            self.dados.identificar();
        }
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        let (dados, alvo) = (self.dados.clone(), self.alvo());
        let versao = self.versao;
        let gravado = Arc::clone(&self.rascunho_gravado);
        cx.spawn(async move |this, cx| {
            let fez = cx
                .background_spawn(async move {
                    // uma gravacao por vez, e so' se esta for a mais nova: a atrasada (pasta de rede) trazia de volta o rascunho
                    // de uma nota que ja' saiu
                    rascunho::na_vez(&gravado, versao, || {
                        if vazio {
                            tirar_da_pasta(&servicos, &config, &alvo)
                        } else {
                            gravar_na_pasta(&servicos, &config, &dados, &alvo)
                        }
                    })
                })
                .await;
            let ok = matches!(fez, None | Some(Fez::Sim));
            this.update(cx, |this, cx| {
                if this.versao == versao {
                    this.ocupada = fez == Some(Fez::Ocupada);
                    this.nao_saiu_da_pasta = vazio && !ok;
                    this.por_apagar = (vazio && !ok).then(|| this.alvo());
                    if !vazio {
                        this.so_se_faltar &= !ok;
                    } else if this.so_se_faltar {
                        // esvaziado a' mao: o de outra nota, que a pasta tem, continua la', e a tela o mostra
                        this.abrir_o_outro = true;
                    }
                    this.rascunho = match (vazio, ok) {
                        (true, _) => EstadoDoRascunho::Nenhum,
                        (false, true) => EstadoDoRascunho::Salvo,
                        (false, false) => EstadoDoRascunho::Falhou,
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Uma nota nova com a competencia de HOJE: o contexto e' refeito pelo relogio agora (a janela aberta de um dia para o
    /// outro guardava o "hoje" de quando abriu e a nota nova saia com a competencia de ontem).
    fn nota_nova_de_hoje(&mut self) -> DadosNota {
        self.ctx = self.servicos.contexto_da_nota(&self.config);
        self.ctx.nota_nova()
    }

    /// Esvazia o formulario, sem tocar no rascunho da pasta.
    fn esvaziar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dados = self.nota_nova_de_hoje();
        self.do_tomador = None;
        self.tomador_buscado = None;
        self.tomador_preenchido = None;
        self.esquecer_o_cadastro();
        self.sincronizar(window, cx);
        self.tocados.clear();
        self.marcas.clear();
        self.mostrar_tudo = false;
        self.federais_abertas = false;
        self.mudou(cx);
        // o rascunho que `mudou` agendou nao grava
        self.versao += 1;
        self.por_apagar = None;
        self.rascunho = EstadoDoRascunho::Nenhum;
    }

    /// Tira o rascunho da pasta, fora da tela: a nota saiu, ou o formulario foi limpo. Ate' sair, fechar a janela tenta de novo.
    pub(super) fn apagar_o_rascunho(&mut self, de: Alvo, cx: &mut Context<Self>) {
        self.versao += 1;
        self.rascunho = EstadoDoRascunho::Nenhum;
        self.por_apagar = Some(de.clone());
        let (versao, gravado) = (self.versao, Arc::clone(&self.rascunho_gravado));
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        let alvo = de.clone();
        // na mesma trava da gravacao: uma que ainda estava em andamento traria o rascunho de volta
        let tarefa = cx.background_executor().spawn(async move {
            rascunho::na_vez(&gravado, versao, || {
                tirar_da_pasta(&servicos, &config, &alvo)
            })
        });
        cx.spawn(async move |this, cx| {
            let fez = matches!(tarefa.await, None | Some(Fez::Sim));
            this.update(cx, |this, cx| {
                if this.versao == versao {
                    this.por_apagar = (!fez).then_some(de);
                    this.nao_saiu_da_pasta = !fez;
                    cx.notify();
                }
            })
            // CALADO-OK: a janela fechou; quem a fechou ja' tentou de novo
            .ok();
        })
        .detach();
    }

    /// Esvazia o formulario (e apaga o rascunho).
    pub(super) fn limpar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.travado() {
            return;
        }
        self.ultimo.descartou(codificar(&self.dados));
        let da_tela = self.alvo();
        self.esvaziar(window, cx);
        if da_tela.so_se_faltar {
            // a pasta mudou com a nota na tela, e pode ja' ter outro rascunho: sai so' o desta, e e' a vez do outro
            self.saiu.clone_from(&da_tela.minha);
            self.apagar_o_rascunho(da_tela, cx);
            self.carregar_rascunho(false, window, cx);
        } else {
            self.apagar_o_rascunho(Alvo::default(), cx);
        }
    }

    // ---------------------------------------------------------------- navegacao

    /// Leva a pessoa ao campo: abre a secao recolhida, rola ate ela e poe o foco no campo.
    pub(super) fn ir_ao_campo(
        &mut self,
        campo: CampoNota,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mostrar_tudo = true;
        if campo.secao() == SecaoNota::Federais {
            self.federais_abertas = true;
        }
        let indice = SecaoNota::TODAS
            .iter()
            .position(|s| *s == campo.secao())
            .map_or(0, |i| i + 1);
        self.rolagem.scroll_to_top_of_item(indice);
        if campo == CampoNota::Descricao {
            let d = self.descricao.clone();
            d.update(cx, |e, cx| e.focus(window, cx));
        } else if let Some(e) = self.entradas.get(&campo).cloned() {
            e.update(cx, |e, cx| e.focus(window, cx));
        }
        cx.notify();
    }

    pub(super) fn pedir_aliquotas(&mut self, cx: &mut Context<Self>) {
        cx.emit(EventoNota::IrParaAliquotas);
    }
}
