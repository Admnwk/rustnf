// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os argumentos de cada acao do agente, como o pedido os escreve (HTTP, MCP e o que fica guardado no pedido
//! aguardando). Sao so' formato: quem executa e' o [`Motor`](super::Motor).

use chrono::{DateTime, FixedOffset};
use rustnf::nfe::sefaz::evento::{MotivoInsucesso, Posicao, TipoEntrega, TipoManifestacao};
use serde::Deserialize;
use serde_json::Value;

use super::Acao;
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

/// O motivo do insucesso na entrega, como o pedido o escreve.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotivoPedido {
    /// 1.
    RecebedorNaoEncontrado,
    /// 2.
    Recusa,
    /// 3.
    EnderecoInexistente,
    /// 4 (exige a justificativa).
    Outro,
}

impl From<MotivoPedido> for MotivoInsucesso {
    fn from(m: MotivoPedido) -> Self {
        match m {
            MotivoPedido::RecebedorNaoEncontrado => Self::RecebedorNaoEncontrado,
            MotivoPedido::Recusa => Self::RecusaDoRecebedor,
            MotivoPedido::EnderecoInexistente => Self::EnderecoInexistente,
            MotivoPedido::Outro => Self::Outro,
        }
    }
}

/// Qual evento de entrega se cancela, como o pedido o escreve.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoEntregaPedido {
    /// O comprovante (cancelamento 110131).
    Comprovante,
    /// O insucesso (cancelamento 110193).
    Insucesso,
}

impl From<TipoEntregaPedido> for TipoEntrega {
    fn from(t: TipoEntregaPedido) -> Self {
        match t {
            TipoEntregaPedido::Comprovante => Self::Comprovante,
            TipoEntregaPedido::Insucesso => Self::Insucesso,
        }
    }
}

/// `comprovar_entrega_nfe`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoComprovarEntrega {
    /// Chave de acesso (44 posicoes).
    pub chave: String,
    /// A imagem capturada na entrega (assinatura, foto), em base64: so' o hash dela vai a SEFAZ.
    pub imagem_base64: String,
    /// Documento de identificacao de quem recebeu (2 a 20 caracteres).
    pub documento: String,
    /// Nome de quem recebeu (2 a 60 caracteres).
    pub nome: String,
    /// Quando a entrega terminou (`AAAA-MM-DDThh:mm:ss-03:00`). Obrigatoria: o pedido pode esperar a confirmacao de
    /// uma pessoa, e "agora" seria a hora da confirmacao, nao a da entrega.
    pub entregue_em: String,
    /// Latitude do ponto (com a longitude).
    #[serde(default)]
    pub latitude: Option<f64>,
    /// Longitude do ponto (com a latitude).
    #[serde(default)]
    pub longitude: Option<f64>,
    /// Sequencia: so' para a nota que nao esta na pasta.
    #[serde(default)]
    pub sequencia: Option<u32>,
}

/// `registrar_insucesso_nfe`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoInsucessoEntrega {
    /// Chave de acesso (44 posicoes).
    pub chave: String,
    /// A imagem capturada na tentativa (foto da fachada, por exemplo), em base64: so' o hash dela vai a SEFAZ.
    pub imagem_base64: String,
    /// Por que a entrega nao aconteceu.
    pub motivo: MotivoPedido,
    /// Justificativa (25 a 250 caracteres): so' e sempre no motivo `outro`.
    #[serde(default)]
    pub justificativa: Option<String>,
    /// Numero da tentativa (1 a 999).
    #[serde(default)]
    pub tentativa: Option<u32>,
    /// Quando a tentativa terminou (`AAAA-MM-DDThh:mm:ss-03:00`). Obrigatoria, pelo mesmo motivo da `entregue_em`.
    pub tentativa_em: String,
    /// Latitude do ponto (com a longitude).
    #[serde(default)]
    pub latitude: Option<f64>,
    /// Longitude do ponto (com a latitude).
    #[serde(default)]
    pub longitude: Option<f64>,
    /// Sequencia: so' para a nota que nao esta na pasta.
    #[serde(default)]
    pub sequencia: Option<u32>,
}

/// `cancelar_entrega_nfe`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoCancelarEntrega {
    /// Chave de acesso (44 posicoes).
    pub chave: String,
    /// Qual evento se cancela.
    pub tipo: TipoEntregaPedido,
    /// Protocolo do REGISTRO do evento: so' para a nota que nao esta na pasta.
    #[serde(default)]
    pub protocolo: Option<String>,
    /// Sequencia do evento: so' para a nota que nao esta na pasta.
    #[serde(default)]
    pub sequencia: Option<u32>,
}

/// Um dos eventos de entrega da NF-e.
#[derive(Debug)]
pub enum PedidoEntrega {
    /// Comprovante de Entrega (110130).
    Comprovar(PedidoComprovarEntrega),
    /// Insucesso na Entrega (110192).
    Insucesso(PedidoInsucessoEntrega),
    /// Cancelamento do comprovante (110131) ou do insucesso (110193).
    Cancelar(PedidoCancelarEntrega),
}

/// A imagem do pedido, decodificada. Vazia ou fora do base64: recusa (o hash de nada nao prova entrega).
///
/// # Errors
///
/// [`Erro::Entrada`] com o motivo.
pub fn imagem_do_pedido(base64: &str) -> Result<Vec<u8>, Erro> {
    use base64::Engine;
    let b = base64::engine::general_purpose::STANDARD
        .decode(base64.trim())
        .map_err(|_| Erro::Entrada("imagem_base64: nao e' base64 valido".into()))?;
    if b.is_empty() {
        return Err(Erro::Entrada("imagem_base64: a imagem esta vazia".into()));
    }
    Ok(b)
}

/// A data e hora do pedido.
///
/// # Errors
///
/// [`Erro::Entrada`] se nao e' `AAAA-MM-DDThh:mm:ss` com o fuso.
pub fn data_hora_do_pedido(v: &str, campo: &str) -> Result<DateTime<FixedOffset>, Erro> {
    DateTime::parse_from_rfc3339(v.trim()).map_err(|_| {
        Erro::Entrada(format!(
            "{campo}: '{v}' nao e' data e hora AAAA-MM-DDThh:mm:ss com o fuso (-03:00)"
        ))
    })
}

/// O ponto do pedido: as duas coordenadas juntas, ou nenhuma.
///
/// # Errors
///
/// [`Erro::Entrada`] se veio so' uma, ou fora da faixa (latitude de -90 a 90, longitude de -180 a 180).
pub fn posicao_do_pedido(
    latitude: Option<f64>,
    longitude: Option<f64>,
) -> Result<Option<Posicao>, Erro> {
    let fora = |v: f64, limite: f64, campo: &str| {
        (!(-limite..=limite).contains(&v)).then(|| {
            Erro::Entrada(format!(
                "{campo}: {v} fora da faixa de -{limite} a {limite} graus"
            ))
        })
    };
    match (latitude, longitude) {
        (Some(latitude), Some(longitude)) => {
            if let Some(e) =
                fora(latitude, 90.0, "latitude").or_else(|| fora(longitude, 180.0, "longitude"))
            {
                return Err(e);
            }
            Ok(Some(Posicao {
                latitude,
                longitude,
            }))
        }
        (None, None) => Ok(None),
        _ => Err(Erro::Entrada(
            "latitude e longitude vao juntas: informe as duas ou nenhuma".into(),
        )),
    }
}

impl PedidoEntrega {
    /// O pedido da acao `acao` (uma das tres de entrega).
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se os argumentos nao servem: campo que falta ou sobra, imagem que nao decodifica, data fora do
    /// formato ou so' uma coordenada. Nada disso precisa de rede: o pedido aguardando so' guarda o que vai executar.
    pub fn de(acao: Acao, args: Value) -> Result<Self, Erro> {
        let p = match acao {
            Acao::ComprovarEntregaNfe => {
                let p: PedidoComprovarEntrega = serde_json::from_value(args)?;
                imagem_do_pedido(&p.imagem_base64)?;
                data_hora_do_pedido(&p.entregue_em, "entregue_em")?;
                posicao_do_pedido(p.latitude, p.longitude)?;
                Self::Comprovar(p)
            }
            Acao::InsucessoEntregaNfe => {
                let p: PedidoInsucessoEntrega = serde_json::from_value(args)?;
                imagem_do_pedido(&p.imagem_base64)?;
                data_hora_do_pedido(&p.tentativa_em, "tentativa_em")?;
                posicao_do_pedido(p.latitude, p.longitude)?;
                Self::Insucesso(p)
            }
            Acao::CancelarEntregaNfe => Self::Cancelar(serde_json::from_value(args)?),
            _ => return Err(Erro::Interno),
        };
        Ok(p)
    }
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
