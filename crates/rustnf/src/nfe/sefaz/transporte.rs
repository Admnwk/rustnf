// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Transporte do SOAP: o trait que o teste troca por um sem rede e o `reqwest` com mTLS do real.
//!
//! Os servidores das SEFAZ usam certificado de cadeia ICP-Brasil, que o `webpki-roots` nao tem (a Sefin Nacional usa
//! raiz publica; por isso o cliente dela nao precisa disto). As raizes vigentes da AC Raiz, do repositorio do ITI,
//! vao no binario (`dados/icp_brasil_raizes.crt`) e SO' este cliente as soma as do `webpki-roots`.

use std::time::Duration;

use async_trait::async_trait;

use crate::assinatura::cert_a1::Certificado;
pub use crate::https::FalhaRede;

/// Raizes vigentes da AC Raiz da ICP-Brasil (ITI); origem, validade e SHA-256 de cada uma no proprio arquivo e em
/// `docs/FONTES.md`.
const ICP_BRASIL: &str = include_str!("../../../dados/icp_brasil_raizes.crt");

/// Porta de transporte: um POST com o envelope SOAP 1.2 -> (status HTTP, corpo).
#[async_trait]
pub trait Transporte: Send + Sync {
    /// Envia o POST. `Err` so' quando nao houve resposta HTTP (tempo, TLS, rede); HTTP 500 com Fault e' resposta.
    async fn enviar(
        &self,
        url: &str,
        corpo: Vec<u8>,
        content_type: &str,
    ) -> Result<(u16, Vec<u8>), FalhaRede>;
}

/// HTTPS com mTLS pelo A1 em memoria (OpenSSL embutido: renegocia o TLS 1.2 quando a SEFAZ pede o certificado depois
/// do pedido), sem redirecionamento, proxy do ambiente (`HTTPS_PROXY`). Confianca no servidor: as raizes da Mozilla
/// mais as da ICP-Brasil embutidas e, se vier, a CA extra (servidor de teste local).
pub struct TransporteHttps {
    cliente: crate::https::ClienteMtls,
}

/// Nome antigo de [`TransporteHttps`] (o transporte nao usa mais o `reqwest`).
#[deprecated(since = "0.9.0", note = "use TransporteHttps")]
pub type TransporteReqwest = TransporteHttps;

impl TransporteHttps {
    /// `ca_extra_pem` = raiz EXTRA de confianca (por exemplo, a de um servidor de teste local).
    ///
    /// # Errors
    ///
    /// Texto para a tela: o certificado nao serve para TLS, a CA extra nao le ou o cliente nao monta.
    pub fn novo(
        cert: &Certificado,
        ca_extra_pem: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<Self, String> {
        let raizes = crate::https::raizes_pem(ICP_BRASIL.as_bytes())
            .map_err(|_| "raizes ICP-Brasil ilegiveis".to_string())?;
        let cliente = crate::https::ClienteMtls::novo(
            cert,
            ca_extra_pem,
            &raizes,
            timeout,
            concat!("rustnf/", env!("CARGO_PKG_VERSION")),
        )?;
        Ok(TransporteHttps { cliente })
    }
}

#[async_trait]
impl Transporte for TransporteHttps {
    async fn enviar(
        &self,
        url: &str,
        corpo: Vec<u8>,
        content_type: &str,
    ) -> Result<(u16, Vec<u8>), FalhaRede> {
        let cab = [
            ("Content-Type", content_type),
            ("Accept", "application/soap+xml, text/xml"),
        ];
        self.cliente.enviar("POST", url, &cab, Some(corpo)).await
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn as_raizes_embutidas_leem_e_sao_sete() {
        let v = crate::https::raizes_pem(ICP_BRASIL.as_bytes()).map(|v| v.len());
        assert_eq!(v.ok(), Some(7));
    }
}
