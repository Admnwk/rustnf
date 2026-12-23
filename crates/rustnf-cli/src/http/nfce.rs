// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A NFC-e (modelo 65) dentro do servidor: o estado que as rotas de `/nfce/` e as ferramentas `*_nfce` do MCP compartilham.
//! Cada metodo chama a MESMA funcao de `rustnf_app::nfce` (e de `rustnf_app::nfe`, no que a NFC-e compartilha) que a linha
//! de comando `rustnf nfce` chama; nenhuma regra fiscal mora aqui.
//!
//! O CSC (Codigo de Seguranca do Contribuinte) NAO passa por aqui: o servidor o le do cofre UMA vez, ao subir, para o QR Code
//! versao 2, e nenhuma rota nem ferramenta o grava, le ou apaga. Pedido com campo de CSC e' recusado antes de qualquer envio.

use rustnf::assinatura::cert_a1::Certificado;
use rustnf::nfe::montagem::OpcoesQr;
use rustnf::nfe::sefaz::ClienteSefaz;
use rustnf_app::agente::previa::{self, Documento};
use rustnf_app::agente::{self, documentos};
use rustnf_app::config::Config;
use rustnf_app::impresso::Impresso;
use rustnf_app::nfce::{danfce, Modo};
use rustnf_app::nfe::{self, Contexto};
use rustnf_app::notas::nfe::NotasNfe;
use serde_json::Value;

use super::nfe::{cliente_real, PedidoCancelar, Saida, TransporteDin};
use crate::erro::Erro;

struct Motor {
    cliente: ClienteSefaz<TransporteDin>,
    certificado: Certificado,
    qr: OpcoesQr,
}

/// A NFC-e do servidor: a configuracao vista pela NFC-e (`[nfce]` sobre o `[emitente]` e o `[nfe]`), a pasta `nfce/` e, quando ha
/// emissao, o cliente da SEFAZ, o certificado A1 e o QR Code.
pub struct ServidorNfce {
    pub(super) config: Config,
    pub(super) notas: Option<NotasNfe>,
    motor: Result<Motor, String>,
    /// Quem numera entra um de cada vez: duas emissoes simultaneas nao gastam o mesmo numero. A fila e' PROPRIA da NFC-e: a
    /// numeracao do 65 e' outra que a do 55, e uma nao espera a outra.
    pub(super) fila: tokio::sync::Mutex<()>,
}

/// O que falta para a NFC-e falar com a SEFAZ quando `[nfe].uf` esta vazia.
const SEM_UF: &str =
    "informe a UF do emitente em [nfe].uf do arquivo de configuracao (a NFC-e usa o mesmo emitente, certificado e UF da NF-e; [notas].pasta guarda e numera as notas)";

pub use rustnf_app::agente::documentos::recusar_csc;

impl ServidorNfce {
    /// Sem emissao: so' o DANFC-e; as acoes que usam a SEFAZ respondem `motivo`.
    #[must_use]
    pub fn sem_emissao(
        config: &Config,
        notas: Option<NotasNfe>,
        motivo: impl Into<String>,
    ) -> Self {
        Self {
            config: config.como_nfce(),
            notas,
            motor: Err(motivo.into()),
            fila: tokio::sync::Mutex::new(()),
        }
    }

    /// Com o cliente da SEFAZ, o certificado que assina e as opcoes do QR Code (com o CSC, se a versao e' a 2).
    #[must_use]
    pub fn com_cliente(
        config: &Config,
        notas: Option<NotasNfe>,
        cliente: ClienteSefaz<TransporteDin>,
        certificado: Certificado,
        qr: OpcoesQr,
    ) -> Self {
        Self {
            config: config.como_nfce(),
            notas,
            motor: Ok(Motor {
                cliente,
                certificado,
                qr,
            }),
            fila: tokio::sync::Mutex::new(()),
        }
    }

    /// O cliente real, como o da NF-e. Sem `[nfe].uf` a NFC-e fica sem emissao e diz o que configurar.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se `[nfe].ca_pem` nao le; [`Erro::Recusa`] se o certificado nao serve para TLS; os da configuracao do
    /// cliente.
    pub fn real(
        config: &Config,
        notas: Option<NotasNfe>,
        certificado: Certificado,
        qr: OpcoesQr,
    ) -> Result<Self, Erro> {
        let cfg = config.como_nfce();
        if cfg.nfe.uf.is_empty() {
            return Ok(Self::sem_emissao(config, notas, SEM_UF));
        }
        let cliente = cliente_real(&cfg, &certificado)?;
        Ok(Self::com_cliente(config, notas, cliente, certificado, qr))
    }

    /// A NFC-e pode falar com a SEFAZ neste servidor?
    #[must_use]
    pub fn pronta(&self) -> bool {
        self.motor.is_ok()
    }

    /// O QR Code versao 2 esta configurado E o CSC foi lido do cofre ao subir? So' um booleano: o valor nunca sai daqui.
    #[must_use]
    pub fn csc_guardado(&self) -> bool {
        self.motor.as_ref().is_ok_and(|m| m.qr.csc.is_some())
    }

    fn motor(&self) -> Result<&Motor, Erro> {
        self.motor.as_ref().map_err(|motivo| {
            Erro::Uso(format!("a NFC-e nao esta pronta neste servidor: {motivo}"))
        })
    }

    fn contexto(&self) -> Result<Contexto<'_, TransporteDin>, Erro> {
        let m = self.motor()?;
        Ok(Contexto::novo(
            &m.cliente,
            &m.certificado,
            &self.config,
            self.notas.as_ref(),
        )
        .com_qr(m.qr.clone()))
    }

    /// O DANFC-e do `nfeProc` (ou da NFe de contingencia off-line) em PDF de bobina ou, com `escpos`, em bytes ESC/POS. O que
    /// o pedido nao traz vem de `[nfce]`.
    ///
    /// # Errors
    ///
    /// Os de [`danfce::opcoes`], [`danfce::pdf`] e [`danfce::escpos`].
    pub async fn danfce(
        &self,
        xml: String,
        pedido: danfce::Pedido,
        cancelada: bool,
        escpos: bool,
    ) -> Result<Impresso, Erro> {
        let opcoes = danfce::opcoes(&self.config, pedido, cancelada)?;
        tokio::task::spawn_blocking(move || {
            if escpos {
                danfce::escpos(&xml, &opcoes)
            } else {
                danfce::pdf(&xml, &opcoes)
            }
        })
        .await
        .map_err(|_| Erro::Interno)?
    }

    /// Confere o pedido da NFC-e (sem rede e sem gastar numero), como `ServidorNfe::conferir` faz com a NF-e.
    #[must_use]
    pub fn conferir(&self, pedido: Value, estrito: bool) -> Saida {
        previa::conferir_documento(
            Documento {
                config: &self.config,
                notas: self.notas.as_ref(),
            },
            pedido,
            estrito,
        )
    }

    /// Emite a NFC-e (normal ou em contingencia off-line). O pedido com campo de CSC e' recusado ANTES de tudo.
    ///
    /// # Errors
    ///
    /// [`Erro::Recusa`] com CSC no pedido; os de `rustnf_app::nfce::emitir`.
    pub async fn emitir(&self, pedido: Value, estrito: bool, modo: Modo) -> Result<Saida, Erro> {
        recusar_csc(&pedido)?;
        let ctx = self.contexto()?;
        let _vez = super::vez(&self.fila).await?;
        documentos::emitir_nfce(&ctx, pedido, estrito, modo).await
    }

    /// Consulta a NFC-e pela chave e atualiza a pasta.
    ///
    /// # Errors
    ///
    /// Os de [`nfe::consultar`].
    pub async fn consultar(&self, chave: &str) -> Result<Saida, Erro> {
        let c = nfe::consultar(&self.contexto()?, chave).await?;
        Ok(Saida {
            corpo: c.para_json(),
            erro: c.erro(),
        })
    }

    /// Cancela a NFC-e (evento 110111). Se o prazo nacional de 24 horas ja acabou, o aviso vai em `aviso_prazo` no JSON de
    /// resposta; ele nunca bloqueia o envio (a SEFAZ decide).
    ///
    /// # Errors
    ///
    /// Os de [`nfe::cancelar`].
    pub async fn cancelar(&self, p: &PedidoCancelar) -> Result<Saida, Erro> {
        documentos::cancelar_nfce(&self.contexto()?, p).await
    }

    /// O estado do servico de autorizacao da NFC-e da UF (a NFC-e nao tem SVC).
    ///
    /// # Errors
    ///
    /// Os de `status_nfce`.
    pub async fn status(&self) -> Result<Saida, Erro> {
        let m = self.motor()?;
        let s = m.cliente.status_nfce().await?;
        Ok(Saida {
            corpo: nfe::estado_do_servico(&m.cliente, &s),
            erro: (!s.em_operacao()).then(|| Erro::Rede(s.frase.clone())),
        })
    }

    /// As NFC-e que ainda dependem da SEFAZ, sem rede: a lista com o prazo, `pode_fechar_caixa` e o aviso.
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] sem pasta de notas.
    pub fn pendentes(&self) -> Result<Value, Erro> {
        agente::previa::pendentes_nfce(self.notas.as_ref())
    }

    /// Retoma as pendentes (consulta a SEFAZ pela MESMA chave; transmite as off-line) e diz o que sobrou.
    ///
    /// # Errors
    ///
    /// Os de [`nfe::retomar`].
    pub async fn retomar(&self) -> Result<Saida, Erro> {
        let ctx = self.contexto()?;
        let _vez = super::vez(&self.fila).await?;
        documentos::retomar_nfce(&ctx).await
    }
}
