// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que executa de verdade: o [`Motor`] diz de onde vem a pasta, os limites e os servicos de cada documento, e
//! [`executar`] escolhe o servico de cada [`Acao`]. A linha de comando e o servidor montam o `Motor` com o cliente da
//! Sefin e da SEFAZ que subiram; a janela, com o que a pessoa configurou. Nao ha segundo caminho de emissao.

use std::future::Future;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::pedidos::{
    separar_modo, PedidoBaixar, PedidoCancelar, PedidoCorrigir, PedidoEntrega, PedidoInutilizar,
    PedidoManifestar,
};
use super::previa::Fontes;
use super::Acao;
use crate::erro::Erro;
use crate::limites::Limites;
use crate::nfce::Modo;
use crate::nucleo::{PedidoCancelamento, PedidoEvento};

/// O que uma acao devolveu: o JSON completo e, se o documento nao ficou como o pedido queria, o erro (recusa de regra
/// ou falha de rede) com a frase da Sefin ou da SEFAZ.
#[derive(Debug)]
pub struct Saida {
    /// O resultado em JSON (chave, cStat, protocolo, situacao na pasta...).
    pub corpo: Value,
    /// O erro do resultado; `None` = deu certo.
    pub erro: Option<Erro>,
}

impl Saida {
    /// O corpo para a resposta: o resultado e, se houver erro, o envelope `erro` junto, para a pessoa ver a chave e o
    /// cStat mesmo quando a nota nao foi autorizada.
    #[must_use]
    pub fn corpo_com_erro(&self) -> Value {
        let mut v = self.corpo.clone();
        if let Some(e) = &self.erro {
            v["erro"] = e.envelope()["erro"].clone();
        }
        v
    }
}

/// Quem executa. Cada metodo `async` faz UMA coisa fiscal pelo mesmo servico de emissao que a linha de comando e o
/// servidor ja usam; o `Motor` guarda as filas (uma emissao por vez) e o cliente da Sefin e da SEFAZ.
pub trait Motor: Sync {
    /// A pasta de notas: onde moram os pedidos aguardando e o registro. `None` = nao ha.
    fn raiz(&self) -> Option<&Path>;
    /// Os `[limites]`.
    fn limites(&self) -> &Limites;
    /// Por quantas horas um pedido aguardando vale.
    fn validade_horas(&self) -> u32;
    /// Ha com o que executar (emissor e cliente montados)?
    ///
    /// # Errors
    ///
    /// [`Erro::Interno`] quando nao ha.
    fn pronto(&self) -> Result<(), Erro>;
    /// De onde a previa tira o que precisa.
    ///
    /// # Errors
    ///
    /// [`Erro::Interno`] quando nao ha com o que montar.
    fn fontes(&self) -> Result<Fontes<'_>, Erro>;

    /// Emite a NFS-e do pedido (JSON da DPS, com o cadastro ja aplicado).
    fn emitir_nfse(&self, pedido: Value) -> impl Future<Output = Result<Value, Erro>> + Send;
    /// Cancela a NFS-e.
    fn cancelar_nfse(
        &self,
        p: &PedidoCancelamento,
    ) -> impl Future<Output = Result<Value, Erro>> + Send;
    /// Registra um evento do contribuinte na NFS-e.
    fn evento_nfse(&self, p: &PedidoEvento) -> impl Future<Output = Result<Value, Erro>> + Send;

    /// Emite a NF-e (ou, com `epec`, a registra em contingencia EPEC).
    fn emitir_nfe(
        &self,
        pedido: Value,
        estrito: bool,
        epec: bool,
    ) -> impl Future<Output = Result<Saida, Erro>> + Send;
    /// Cancela a NF-e.
    fn cancelar_nfe(&self, p: &PedidoCancelar) -> impl Future<Output = Result<Saida, Erro>> + Send;
    /// Carta de correcao da NF-e.
    fn corrigir_nfe(&self, p: &PedidoCorrigir) -> impl Future<Output = Result<Saida, Erro>> + Send;
    /// Inutiliza uma faixa de numeros da NF-e.
    fn inutilizar_nfe(
        &self,
        p: &PedidoInutilizar,
    ) -> impl Future<Output = Result<Saida, Erro>> + Send;
    /// Retoma as NF-e pendentes.
    fn retomar_nfe(&self) -> impl Future<Output = Result<Saida, Erro>> + Send;
    /// Manifestacao do destinatario.
    fn manifestar_recebida(
        &self,
        p: &PedidoManifestar,
    ) -> impl Future<Output = Result<Saida, Erro>> + Send;
    /// Ciencia da operacao e baixa da NF-e recebida.
    fn baixar_recebida(&self, p: &PedidoBaixar)
        -> impl Future<Output = Result<Saida, Erro>> + Send;
    /// Um evento de entrega da NF-e (comprovante, insucesso ou o cancelamento de um deles).
    fn entrega_nfe(&self, p: &PedidoEntrega) -> impl Future<Output = Result<Saida, Erro>> + Send;

    /// Emite a NFC-e.
    fn emitir_nfce(
        &self,
        pedido: Value,
        estrito: bool,
        modo: Modo,
    ) -> impl Future<Output = Result<Saida, Erro>> + Send;
    /// Cancela a NFC-e.
    fn cancelar_nfce(&self, p: &PedidoCancelar)
        -> impl Future<Output = Result<Saida, Erro>> + Send;
    /// Retoma as NFC-e pendentes.
    fn retomar_nfce(&self) -> impl Future<Output = Result<Saida, Erro>> + Send;
}

fn tipado<T: DeserializeOwned>(a: Value) -> Result<T, Erro> {
    Ok(serde_json::from_value(a)?)
}

/// Executa a acao. E' o UNICO caminho: a emissao direta (perfil `emitir`) e a confirmacao de um pedido aguardando
/// chamam este.
///
/// # Errors
///
/// Os da acao.
pub async fn executar<M: Motor>(m: &M, acao: Acao, args: Value) -> Result<Saida, Erro> {
    m.pronto()?;
    let sem_erro = |corpo: Value| Saida { corpo, erro: None };
    let (pedido, estrito) = if acao.com_pedido() {
        (
            args["pedido"].clone(),
            args["estrito"].as_bool().unwrap_or(true),
        )
    } else {
        (Value::Null, true)
    };
    match acao {
        Acao::EmitirNfse => {
            let corpo = m.emitir_nfse(args).await?;
            let erro = crate::pedido::nao_e_a_do_pedido(&corpo);
            Ok(Saida { corpo, erro })
        }
        Acao::CancelarNfse => {
            let p: PedidoCancelamento = tipado(args)?;
            Ok(sem_erro(m.cancelar_nfse(&p).await?))
        }
        Acao::RegistrarEvento => {
            let p: PedidoEvento = tipado(args)?;
            Ok(sem_erro(m.evento_nfse(&p).await?))
        }
        Acao::EmitirNfe => m.emitir_nfe(pedido, estrito, false).await,
        Acao::EpecNfe => m.emitir_nfe(pedido, estrito, true).await,
        Acao::CancelarNfe => m.cancelar_nfe(&tipado::<PedidoCancelar>(args)?).await,
        Acao::CorrigirNfe => m.corrigir_nfe(&tipado::<PedidoCorrigir>(args)?).await,
        Acao::InutilizarNfe => m.inutilizar_nfe(&tipado::<PedidoInutilizar>(args)?).await,
        Acao::RetomarNfe => m.retomar_nfe().await,
        Acao::ManifestarRecebida => {
            m.manifestar_recebida(&tipado::<PedidoManifestar>(args)?)
                .await
        }
        Acao::EmitirNfce => {
            let (pedido, modo) = separar_modo(pedido)?;
            m.emitir_nfce(pedido, estrito, modo).await
        }
        Acao::BaixarComCiencia => m.baixar_recebida(&tipado::<PedidoBaixar>(args)?).await,
        Acao::CancelarNfce => m.cancelar_nfce(&tipado::<PedidoCancelar>(args)?).await,
        Acao::RetomarNfce => m.retomar_nfce().await,
        Acao::ComprovarEntregaNfe | Acao::InsucessoEntregaNfe | Acao::CancelarEntregaNfe => {
            m.entrega_nfe(&PedidoEntrega::de(acao, args)?).await
        }
    }
}
