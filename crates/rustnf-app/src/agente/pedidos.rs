// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os argumentos de cada acao do agente, como o pedido os escreve (HTTP, MCP e o que fica guardado no pedido
//! aguardando). Sao so' formato: quem executa e' o [`Motor`](super::Motor).

use rustnf::nfe::sefaz::evento::TipoManifestacao;
use serde::Deserialize;
use serde_json::Value;

use crate::erro::Erro;
use crate::nfce::Modo;

/// `cancelar_nfe` / `cancelar_nfce`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoCancelar {
    /// Chave de acesso (44 posicoes).
    pub chave: String,
    /// Justificativa (15 a 255 caracteres).
    pub justificativa: String,
    /// Protocolo de autorizacao, se a nota nao esta na pasta.
    #[serde(default)]
    pub protocolo: Option<String>,
}

/// `corrigir_nfe`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoCorrigir {
    /// Chave de acesso.
    pub chave: String,
    /// O texto da correcao (15 a 1000 caracteres).
    pub texto: String,
    /// Sequencia do evento; sem ela a pasta numera.
    #[serde(default)]
    pub sequencia: Option<u32>,
}

/// `inutilizar_nfe`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoInutilizar {
    /// Serie; sem ela vale `[nfe].serie`.
    #[serde(default)]
    pub serie: Option<String>,
    /// Primeiro numero da faixa.
    pub inicio: u64,
    /// Ultimo numero da faixa.
    pub fim: u64,
    /// Justificativa (15 a 255 caracteres).
    pub justificativa: String,
}

/// `baixar_recebida` com `ciencia`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoBaixar {
    /// Chave de acesso (44 posicoes).
    pub chave: String,
    /// Registra a ciencia da operacao (evento fiscal 210210) antes, se a nota ainda nao tem manifestacao.
    #[serde(default)]
    pub ciencia: bool,
}

/// O tipo da manifestacao, como o pedido o escreve.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoPedido {
    /// 210210.
    Ciencia,
    /// 210200.
    Confirmacao,
    /// 210220.
    Desconhecimento,
    /// 210240.
    NaoRealizada,
}

impl From<TipoPedido> for TipoManifestacao {
    fn from(t: TipoPedido) -> Self {
        match t {
            TipoPedido::Ciencia => Self::Ciencia,
            TipoPedido::Confirmacao => Self::Confirmacao,
            TipoPedido::Desconhecimento => Self::Desconhecimento,
            TipoPedido::NaoRealizada => Self::NaoRealizada,
        }
    }
}

/// `manifestar_recebida`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoManifestar {
    /// Chave de acesso (44 posicoes).
    pub chave: String,
    /// Qual manifestacao.
    pub tipo: TipoPedido,
    /// De 15 a 255 caracteres: obrigatoria na operacao nao realizada, opcional no desconhecimento, proibida nas outras.
    #[serde(default)]
    pub justificativa: Option<String>,
}

/// Tira do pedido `offline` e `offline_se_necessario` (que nao sao campos da nota) e diz o modo de emitir.
///
/// # Errors
///
/// [`Erro::Entrada`] se o pedido nao e' um objeto ou o campo nao e' booleano; [`Erro::Uso`] se os dois vem ligados.
pub fn separar_modo(mut pedido: Value) -> Result<(Value, Modo), Erro> {
    let Some(raiz) = pedido.as_object_mut() else {
        return Err(Erro::Entrada(
            "o pedido da NFC-e tem de ser um objeto JSON".into(),
        ));
    };
    let mut ligado = |nome: &str| -> Result<bool, Erro> {
        match raiz.remove(nome) {
            None => Ok(false),
            Some(Value::Bool(b)) => Ok(b),
            Some(_) => Err(Erro::Entrada(format!("{nome}: use true ou false"))),
        }
    };
    let (offline, se_necessario) = (ligado("offline")?, ligado("offline_se_necessario")?);
    let modo = match (offline, se_necessario) {
        (true, true) => {
            return Err(Erro::Uso(
                "offline e offline_se_necessario nao andam juntos: escolha um".into(),
            ))
        }
        (true, false) => Modo::Offline,
        (false, true) => Modo::OfflineSeNecessario,
        (false, false) => Modo::Normal,
    };
    Ok((pedido, modo))
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn modo_sai_do_pedido_e_os_dois_juntos_nao_valem() {
        let (p, m) = separar_modo(json!({"a": 1, "offline": true})).unwrap();
        assert_eq!((m, p), (Modo::Offline, json!({"a": 1})));
        let (_, m) = separar_modo(json!({"offline_se_necessario": true})).unwrap();
        assert_eq!(m, Modo::OfflineSeNecessario);
        let (_, m) = separar_modo(json!({"offline": false})).unwrap();
        assert_eq!(m, Modo::Normal);
        assert!(separar_modo(json!({"offline": true, "offline_se_necessario": true})).is_err());
        assert!(separar_modo(json!({"offline": "sim"})).is_err());
        assert!(separar_modo(json!([1])).is_err());
    }
}
