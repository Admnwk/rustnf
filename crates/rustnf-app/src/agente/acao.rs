// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O catalogo das coisas com efeito fiscal que o programa faz por pedido de agente, e o formato dos argumentos de cada
//! uma.

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::pedidos::{
    PedidoBaixar, PedidoCancelar, PedidoCorrigir, PedidoInutilizar, PedidoManifestar,
};
use crate::erro::Erro;
use crate::nucleo::{PedidoCancelamento, PedidoEvento};

/// Cada coisa com efeito fiscal que o programa faz. O nome e' o da ferramenta MCP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acao {
    /// `emitir_nfse`.
    EmitirNfse,
    /// `cancelar_nfse`.
    CancelarNfse,
    /// `registrar_evento`.
    RegistrarEvento,
    /// `emitir_nfe`.
    EmitirNfe,
    /// `registrar_epec`.
    EpecNfe,
    /// `cancelar_nfe`.
    CancelarNfe,
    /// `corrigir_nfe`.
    CorrigirNfe,
    /// `inutilizar_nfe`.
    InutilizarNfe,
    /// `retomar_pendentes_nfe`.
    RetomarNfe,
    /// `manifestar_recebida`.
    ManifestarRecebida,
    /// `emitir_nfce`.
    EmitirNfce,
    /// `cancelar_nfce`.
    CancelarNfce,
    /// `retomar_pendentes_nfce`.
    RetomarNfce,
    /// `baixar_recebida` com `ciencia: true`: registra a ciencia da operacao (evento fiscal 210210) e baixa. Sem a
    /// ciencia o baixar e' so' leitura e nao passa por aqui; por isso esta acao nao e' uma ferramenta propria.
    BaixarComCiencia,
}

impl Acao {
    /// Todas.
    pub const TODAS: [Self; 14] = [
        Self::EmitirNfse,
        Self::CancelarNfse,
        Self::RegistrarEvento,
        Self::EmitirNfe,
        Self::EpecNfe,
        Self::CancelarNfe,
        Self::CorrigirNfe,
        Self::InutilizarNfe,
        Self::RetomarNfe,
        Self::ManifestarRecebida,
        Self::EmitirNfce,
        Self::CancelarNfce,
        Self::RetomarNfce,
        Self::BaixarComCiencia,
    ];

    /// O nome (o da ferramenta MCP).
    #[must_use]
    pub fn nome(self) -> &'static str {
        match self {
            Self::EmitirNfse => "emitir_nfse",
            Self::CancelarNfse => "cancelar_nfse",
            Self::RegistrarEvento => "registrar_evento",
            Self::EmitirNfe => "emitir_nfe",
            Self::EpecNfe => "registrar_epec",
            Self::CancelarNfe => "cancelar_nfe",
            Self::CorrigirNfe => "corrigir_nfe",
            Self::InutilizarNfe => "inutilizar_nfe",
            Self::RetomarNfe => "retomar_pendentes_nfe",
            Self::ManifestarRecebida => "manifestar_recebida",
            Self::EmitirNfce => "emitir_nfce",
            Self::CancelarNfce => "cancelar_nfce",
            Self::RetomarNfce => "retomar_pendentes_nfce",
            Self::BaixarComCiencia => "baixar_recebida_com_ciencia",
        }
    }

    /// A acao de nome `nome`.
    #[must_use]
    pub fn de_nome(nome: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|a| a.nome() == nome)
    }

    /// Cria um documento (conta nos limites)?
    #[must_use]
    pub fn emite_documento(self) -> bool {
        matches!(
            self,
            Self::EmitirNfse | Self::EmitirNfe | Self::EpecNfe | Self::EmitirNfce
        )
    }

    /// Os argumentos trazem um `pedido` (e `estrito`) de NF-e ou NFC-e?
    #[must_use]
    pub fn com_pedido(self) -> bool {
        matches!(self, Self::EmitirNfe | Self::EpecNfe | Self::EmitirNfce)
    }

    /// Confere o formato dos argumentos (o que o executor leria), sem executar.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] com o motivo.
    pub fn validar(self, args: &Value) -> Result<(), Erro> {
        fn tipado<T: DeserializeOwned>(args: &Value) -> Result<(), Erro> {
            serde_json::from_value::<T>(args.clone())
                .map(|_| ())
                .map_err(Erro::from)
        }
        match self {
            Self::EmitirNfse => {
                if args.is_object() {
                    Ok(())
                } else {
                    Err(Erro::Entrada("o pedido tem de ser um objeto JSON".into()))
                }
            }
            Self::CancelarNfse => tipado::<PedidoCancelamento>(args),
            Self::RegistrarEvento => tipado::<PedidoEvento>(args),
            Self::CancelarNfe | Self::CancelarNfce => tipado::<PedidoCancelar>(args),
            Self::CorrigirNfe => tipado::<PedidoCorrigir>(args),
            Self::InutilizarNfe => tipado::<PedidoInutilizar>(args),
            Self::ManifestarRecebida => tipado::<PedidoManifestar>(args),
            Self::BaixarComCiencia => tipado::<PedidoBaixar>(args),
            Self::EmitirNfe | Self::EpecNfe | Self::EmitirNfce => {
                if args.get("pedido").is_some_and(Value::is_object) {
                    Ok(())
                } else {
                    Err(Erro::Entrada("o pedido tem de ser um objeto JSON".into()))
                }
            }
            Self::RetomarNfe | Self::RetomarNfce => Ok(()),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn nomes_sao_unicos_e_voltam_pelo_nome() {
        let mut vistos = std::collections::BTreeSet::new();
        for a in Acao::TODAS {
            assert!(vistos.insert(a.nome()), "{}", a.nome());
            assert_eq!(Acao::de_nome(a.nome()), Some(a));
        }
    }

    #[test]
    fn so_a_emissao_conta_nos_limites() {
        let contam: Vec<_> = Acao::TODAS
            .into_iter()
            .filter(|a| a.emite_documento())
            .map(Acao::nome)
            .collect();
        assert_eq!(
            contam,
            ["emitir_nfse", "emitir_nfe", "registrar_epec", "emitir_nfce"]
        );
    }

    #[test]
    fn argumento_que_nao_serve_e_recusado_antes_de_tudo() {
        assert!(Acao::CancelarNfse.validar(&json!({"chave": "x"})).is_err());
        assert!(Acao::EmitirNfe.validar(&json!({"pedido": 3})).is_err());
        assert!(Acao::EmitirNfse.validar(&json!([1])).is_err());
        assert!(Acao::RetomarNfe.validar(&json!({})).is_ok());
    }
}
