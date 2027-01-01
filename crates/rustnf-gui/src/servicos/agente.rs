// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os pedidos que o assistente (um agente de IA) preparou, fora da tela: ler a pasta, recusar, limpar os antigos, ler o
//! registro e CONFIRMAR. A confirmacao e' a mesma da linha de comando e do servidor (`rustnf_app::agente`): a janela so'
//! monta o [`MotorDaJanela`] com o que a pessoa configurou (o emissor da Sefin, o cliente da SEFAZ, o certificado e a pasta)
//! e chama `confirmar`. Tudo bloqueia (disco) ou fala com a rede: quem chama roda fora da linha da tela. A janela le a
//! MESMA pasta de notas que o servidor e o `rustnf mcp`. Nenhum teste toca a rede, o cofre nem a pasta do usuario.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustnf_app::agente::{
    self, documentos, Acao, Documento as DocumentoDaPrevia, Fontes, Motor, PedidoBaixar,
    PedidoCancelar, PedidoCorrigir, PedidoInutilizar, PedidoManifestar, Quem, Saida,
};
use rustnf_app::aguardando::{Aguardando, Armazem};
use rustnf_app::config::Config;
use rustnf_app::emissao::Emissor;
use rustnf_app::erro::Erro;
use rustnf_app::limites::Limites;
use rustnf_app::nfce::Modo;
use rustnf_app::notas::nfe::NotasNfe;
use rustnf_app::notas::Notas;
use rustnf_app::nucleo::{PedidoCancelamento, PedidoEvento};
use rustnf_app::pedido;
use rustnf_app::trilha::{Solicitante, Trilha};
use serde_json::Value;

use super::nfe::{montar_doc, Sessao};
use super::{Documento, ErroTela, Preparo, Servicos};
use crate::modelo::ambiente::Ambiente;
use crate::modelo::mascara::frase;

/// Por quantos dias a janela guarda os pedidos ja decididos ao "Limpar os antigos".
pub const DIAS_DOS_DECIDIDOS: u32 = 30;

/// Um arquivo de pedido que nao se le: a lista nao abre ate' ele sair, e a tela oferece por de lado.
pub const PEDIDO_ESTRAGADO: &str = "Um dos pedidos guardados está estragado (ou foi gravado por uma versão mais nova do programa), e a lista não abre com ele. \"Pôr de lado\" guarda esse arquivo na pasta aguardando/ilegiveis, sem apagar, e mostra os outros.";

/// O que a janela usa para ler, recusar e confirmar os pedidos: a pasta de notas, os limites e, so' para confirmar, o
/// que fala com a Sefin ou com a SEFAZ (montado ANTES de a pessoa confirmar: se o certificado nao abre, o pedido continua
/// aguardando).
pub struct MotorDaJanela {
    config: Config,
    config_nfce: Config,
    raiz: PathBuf,
    limites: Limites,
    ambiente_nfse: u8,
    notas: Option<Notas>,
    notas_nfe: Option<NotasNfe>,
    notas_nfce: Option<NotasNfe>,
    emissor: Option<Arc<dyn Emissor>>,
    nfe: Option<Sessao>,
    nfce: Option<Sessao>,
}

impl MotorDaJanela {
    /// So' a pasta e os limites: serve para ler, recusar e limpar, nao para confirmar.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] sem pasta de notas ou com uma que nao serve; [`ErroTela::Valor`] com limite que nao e' dinheiro.
    pub fn so_a_pasta(config: Config) -> Result<Self, ErroTela> {
        let pasta = config.notas.pasta.trim().to_string();
        if pasta.is_empty() {
            return Err(ErroTela::Pasta);
        }
        let limites = Limites::da_config(&config.limites)
            .map_err(|e| ErroTela::Valor(frase(&e.mensagem())))?;
        let notas = Notas::abrir(&pasta).map_err(|_| ErroTela::Pasta)?;
        Ok(Self {
            ambiente_nfse: Ambiente::de_config(&config.sefin.ambiente).codigo(),
            config_nfce: config.como_nfce(),
            notas_nfe: NotasNfe::abrir(&pasta).ok(),
            notas_nfce: NotasNfe::abrir_nfce(&pasta).ok(),
            notas: Some(notas),
            raiz: PathBuf::from(pasta),
            limites,
            config,
            emissor: None,
            nfe: None,
            nfce: None,
        })
    }

    /// Com o que a `acao` precisa para falar com a Sefin ou com a SEFAZ. Falhar aqui nao gasta o pedido.
    ///
    /// # Errors
    ///
    /// Os de [`MotorDaJanela::so_a_pasta`]; [`ErroTela::Rede`] se o certificado nao serve para a conexao;
    /// [`ErroTela::Valor`] se a NFC-e precisa de um CSC que nao esta guardado.
    pub fn para(
        servicos: &Servicos,
        config: Config,
        acao: Acao,
        preparo: Preparo,
    ) -> Result<Self, ErroTela> {
        let mut m = Self::so_a_pasta(config.clone())?;
        match acao {
            Acao::EmitirNfse | Acao::CancelarNfse | Acao::RegistrarEvento => {
                m.emissor = Some(servicos.fabrica().criar(preparo)?);
            }
            Acao::EmitirNfce | Acao::CancelarNfce | Acao::RetomarNfce => {
                let qr = if acao == Acao::EmitirNfce {
                    Some(servicos.opcoes_qr_nfce(&config)?)
                } else {
                    None
                };
                m.nfce = Some(montar_doc(
                    Documento::Nfce,
                    &servicos.fabrica_nfe(),
                    preparo,
                    config,
                    qr,
                )?);
            }
            Acao::EmitirNfe
            | Acao::EpecNfe
            | Acao::CancelarNfe
            | Acao::CorrigirNfe
            | Acao::InutilizarNfe
            | Acao::RetomarNfe
            | Acao::ManifestarRecebida
            | Acao::BaixarComCiencia
            | Acao::ComprovarEntregaNfe
            | Acao::InsucessoEntregaNfe
            | Acao::CancelarEntregaNfe => {
                m.nfe = Some(montar_doc(
                    Documento::Nfe,
                    &servicos.fabrica_nfe(),
                    preparo,
                    config,
                    None,
                )?);
            }
        }
        Ok(m)
    }

    fn emissor(&self) -> Result<&dyn Emissor, Erro> {
        self.emissor.as_deref().ok_or(Erro::Interno)
    }

    fn nfe(&self) -> Result<&Sessao, Erro> {
        self.nfe.as_ref().ok_or(Erro::Interno)
    }

    fn nfce(&self) -> Result<&Sessao, Erro> {
        self.nfce.as_ref().ok_or(Erro::Interno)
    }
}

impl Motor for MotorDaJanela {
    fn raiz(&self) -> Option<&Path> {
        Some(&self.raiz)
    }

    fn limites(&self) -> &Limites {
        &self.limites
    }

    fn validade_horas(&self) -> u32 {
        self.config.agente.validade_horas
    }

    fn pronto(&self) -> Result<(), Erro> {
        if self.emissor.is_some() || self.nfe.is_some() || self.nfce.is_some() {
            Ok(())
        } else {
            Err(Erro::Interno)
        }
    }

    fn fontes(&self) -> Result<Fontes<'_>, Erro> {
        Ok(Fontes {
            emitente: &self.config.emitente,
            notas: self.notas.as_ref(),
            folga_relogio: self.config.sefin.folga_relogio_s,
            ambiente_nfse: self.ambiente_nfse,
            nfe: DocumentoDaPrevia {
                config: &self.config,
                notas: self.notas_nfe.as_ref(),
            },
            nfce: DocumentoDaPrevia {
                config: &self.config_nfce,
                notas: self.notas_nfce.as_ref(),
            },
        })
    }

    async fn emitir_nfse(&self, pedido: Value) -> Result<Value, Erro> {
        pedido::emitir_pedido(
            self.emissor()?,
            pedido,
            &self.config.emitente,
            self.config.sefin.folga_relogio_s,
            self.notas.as_ref(),
        )
        .await
    }

    async fn cancelar_nfse(&self, p: &PedidoCancelamento) -> Result<Value, Erro> {
        pedido::cancelar_pedido(
            self.emissor()?,
            &p.chave,
            &p.motivo,
            &p.justificativa,
            self.notas.as_ref(),
        )
        .await
    }

    async fn evento_nfse(&self, p: &PedidoEvento) -> Result<Value, Erro> {
        rustnf_app::eventos::registrar_evento_pedido(
            self.emissor()?,
            &p.tipo,
            &p.chave,
            &p.motivo,
            &p.justificativa,
            self.notas.as_ref(),
        )
        .await
    }

    async fn emitir_nfe(&self, pedido: Value, estrito: bool, epec: bool) -> Result<Saida, Erro> {
        documentos::emitir_nfe(&self.nfe()?.contexto(), pedido, estrito, epec).await
    }

    async fn cancelar_nfe(&self, p: &PedidoCancelar) -> Result<Saida, Erro> {
        documentos::cancelar_nfe(&self.nfe()?.contexto(), p).await
    }

    async fn corrigir_nfe(&self, p: &PedidoCorrigir) -> Result<Saida, Erro> {
        documentos::corrigir_nfe(&self.nfe()?.contexto(), p).await
    }

    async fn inutilizar_nfe(&self, p: &PedidoInutilizar) -> Result<Saida, Erro> {
        documentos::inutilizar_nfe(&self.nfe()?.contexto(), p).await
    }

    async fn retomar_nfe(&self) -> Result<Saida, Erro> {
        documentos::retomar_nfe(&self.nfe()?.contexto()).await
    }

    async fn manifestar_recebida(&self, p: &PedidoManifestar) -> Result<Saida, Erro> {
        documentos::manifestar_recebida(&self.nfe()?.contexto(), p).await
    }

    async fn baixar_recebida(&self, p: &PedidoBaixar) -> Result<Saida, Erro> {
        documentos::baixar_recebida(&self.nfe()?.contexto(), p).await
    }

    async fn entrega_nfe(&self, p: &agente::PedidoEntrega) -> Result<Saida, Erro> {
        documentos::entrega_nfe(&self.nfe()?.contexto(), p).await
    }

    async fn emitir_nfce(&self, pedido: Value, estrito: bool, modo: Modo) -> Result<Saida, Erro> {
        documentos::emitir_nfce(&self.nfce()?.contexto(), pedido, estrito, modo).await
    }

    async fn cancelar_nfce(&self, p: &PedidoCancelar) -> Result<Saida, Erro> {
        documentos::cancelar_nfce(&self.nfce()?.contexto(), p).await
    }

    async fn retomar_nfce(&self) -> Result<Saida, Erro> {
        documentos::retomar_nfce(&self.nfce()?.contexto()).await
    }
}

fn do_erro(e: &Erro) -> ErroTela {
    ErroTela::Valor(frase(&e.mensagem()))
}

impl Servicos {
    /// Quem decide pela janela: a pessoa diante dela, com o nome do usuario do sistema como solicitante DECLARADO.
    #[must_use]
    pub fn quem_da_janela(&self) -> Quem {
        let nome = ["USERNAME", "USER"]
            .iter()
            .find_map(|v| (self.env)(v))
            .map(|v| v.to_string_lossy().into_owned())
            .unwrap_or_default();
        Quem::janela(Solicitante::declarado(&nome))
    }

    /// Os pedidos da pasta, do mais novo para o mais antigo; o que passou da validade vira expirado e vai ao registro.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] ou [`ErroTela::LeituraDaPasta`].
    pub fn listar_pedidos(&self, config: &Config) -> Result<Vec<Aguardando>, ErroTela> {
        let m = MotorDaJanela::so_a_pasta(config.clone())?;
        agente::listar(&m, &self.quem_da_janela()).map_err(|e| {
            if e.mensagem().contains("ilegivel(is)") {
                ErroTela::Valor(PEDIDO_ESTRAGADO.into())
            } else {
                ErroTela::LeituraDaPasta
            }
        })
    }

    /// O limite configurado barra este pedido de emissao hoje? Diz qual (em frase), sem enviar nada. So' confere o valor
    /// que a previa guardou: nada e' recalculado.
    #[must_use]
    pub fn limite_que_barra(&self, config: &Config, a: &Aguardando) -> Option<String> {
        if a.estado != rustnf_app::aguardando::Estado::Aguardando
            || !crate::modelo::agente_pedidos::emite_documento(&a.acao)
        {
            return None;
        }
        let valor = rustnf_app::limites::centavos_do_texto(a.previa["valor_total"].as_str()?)?;
        let m = MotorDaJanela::so_a_pasta(config.clone()).ok()?;
        agente::conferir_limites(&m, Some(valor))
            .err()
            .map(|e| frase(&e.mensagem()))
    }

    /// Recusa o pedido, com o motivo (obrigatorio). Vai para o registro.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Valor`] sem motivo ou com o pedido ja decidido; [`ErroTela::Pasta`].
    pub fn recusar_pedido(
        &self,
        config: &Config,
        id: &str,
        motivo: &str,
    ) -> Result<Aguardando, ErroTela> {
        let motivo = motivo.trim();
        if motivo.is_empty() {
            return Err(ErroTela::Valor("Diga o motivo da recusa.".into()));
        }
        let m = MotorDaJanela::so_a_pasta(config.clone())?;
        agente::recusar(&m, &self.quem_da_janela(), id, motivo).map_err(|e| do_erro(&e))
    }

    /// Poe de lado os pedidos que nao se leem (guardados em `aguardando/ilegiveis`): um so' escondia todos os outros.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] ou [`ErroTela::LeituraDaPasta`].
    pub fn tirar_os_estragados(&self, config: &Config) -> Result<usize, ErroTela> {
        // com o prazo no maximo, os decididos ficam: so' os ilegiveis saem (guardados em `aguardando/ilegiveis`)
        self.limpar_pedidos(config, 365_000)
    }

    /// Apaga os pedidos ja decididos (confirmados, recusados, expirados e que falharam) criados ha mais de `dias`. Nunca
    /// apaga o que espera nem o que esta em andamento.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] ou [`ErroTela::LeituraDaPasta`].
    pub fn limpar_pedidos(&self, config: &Config, dias: u32) -> Result<usize, ErroTela> {
        let pasta = config.notas.pasta.trim();
        if pasta.is_empty() {
            return Err(ErroTela::Pasta);
        }
        Armazem::abrir(pasta)
            .limpar(dias, self.agora())
            .map_err(|_| ErroTela::LeituraDaPasta)
    }

    /// As linhas do registro do mes `AAAA-MM` (sem ele, o mes de agora), da mais antiga para a mais nova.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] ou [`ErroTela::LeituraDaPasta`].
    pub fn ler_registro(&self, config: &Config, mes: Option<&str>) -> Result<Vec<Value>, ErroTela> {
        let pasta = config.notas.pasta.trim();
        if pasta.is_empty() {
            return Err(ErroTela::Pasta);
        }
        Trilha::abrir(pasta)
            .ler(mes, self.agora())
            .map_err(|_| ErroTela::LeituraDaPasta)
    }

    /// Os meses que o registro tem (`AAAA-MM`), do mais novo para o mais antigo, sempre com o mes de agora.
    #[must_use]
    pub fn meses_do_registro(&self, config: &Config) -> Vec<String> {
        let mut meses: Vec<String> =
            std::fs::read_dir(Path::new(config.notas.pasta.trim()).join("trilha"))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let nome = e.file_name().to_string_lossy().into_owned();
                    let mes = nome.strip_suffix(".jsonl")?.to_string();
                    let b = mes.as_bytes();
                    (b.len() == 7 && b[4] == b'-').then_some(mes)
                })
                .collect();
        // o mes dos arquivos e' o do `quando` das linhas, em UTC (o mesmo do `ler` sem mes): com a hora local, perto da
        // virada do mes a lista oferecia um mes e a leitura abria outro
        meses.push(self.agora().format("%Y-%m").to_string());
        meses.sort();
        meses.dedup();
        meses.reverse();
        meses
    }

    /// Abre o certificado e reune o que a confirmacao precisa (o mesmo da emissao).
    ///
    /// # Errors
    ///
    /// Os de [`Servicos::preparar_emissao`].
    pub fn preparar_confirmacao(
        &self,
        config: &Config,
        digitada: Option<&rustnf_app::segredo::Segredo>,
    ) -> Result<Preparo, ErroTela> {
        self.preparar_emissao(config, digitada)
    }
}

/// Confirma o pedido `id`: confere os limites de novo, reserva o pedido ANTES da rede e executa uma vez. Roda fora da
/// linha da tela. `acima_do_limite`: a pessoa ja confirmou DUAS vezes que quer passar por cima do limite.
pub async fn confirmar_pedido(
    motor: MotorDaJanela,
    mut quem: Quem,
    id: String,
    acima_do_limite: bool,
) -> Result<(Aguardando, Saida), Erro> {
    quem.acima_do_limite = acima_do_limite;
    agente::confirmar(&motor, &quem, &id).await
}
