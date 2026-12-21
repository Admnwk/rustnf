// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A assinatura do webhook do Stripe (cabecalho `Stripe-Signature`).
//!
//! O cabecalho e' `t=<segundos>,v1=<hex>[,v1=<hex>...]`; a assinatura e' o HMAC-SHA256 de `"<t>." + corpo cru` com o
//! segredo do endpoint (`whsec_...`). Vale se QUALQUER `v1` confere (na troca de segredo o Stripe manda as duas por ate'
//! 7 dias); `v0` e outros esquemas sao ignorados; com `t` repetido vale o primeiro; a comparacao e' em tempo constante. O aviso mais velho que
//! [`TOLERANCIA_S`] e' recusado, como nas bibliotecas do Stripe (so' o velho: o relogio atrasado da maquina nao recusa).
//! Fonte: <https://docs.stripe.com/webhooks>, secao "Verify webhook signatures".

use std::fmt;

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::segredo::Segredo;

/// A idade maxima do aviso, em segundos: os 5 minutos das bibliotecas do Stripe.
pub const TOLERANCIA_S: i64 = 300;

/// Por que a assinatura nao vale. Nenhuma variante leva o segredo, o corpo ou a assinatura recebida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroAssinatura {
    /// O cabecalho nao tem o horario (`t`) ou nenhum `v1`.
    Formato,
    /// O aviso e' mais velho que [`TOLERANCIA_S`] (repeticao de um aviso antigo).
    ForaDoPrazo,
    /// Nenhum `v1` confere com o corpo e o segredo.
    NaoConfere,
}

impl fmt::Display for ErroAssinatura {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Formato => "cabecalho Stripe-Signature sem o horario (t) ou sem a assinatura v1",
            Self::ForaDoPrazo => "aviso do Stripe com mais de 5 minutos: recusado como repeticao",
            Self::NaoConfere => {
                "a assinatura do Stripe nao confere: o segredo do webhook esta certo?"
            }
        })
    }
}

impl std::error::Error for ErroAssinatura {}

/// Confere a assinatura do corpo CRU (os bytes como chegaram, antes de qualquer leitura de JSON) contra o
/// cabecalho `Stripe-Signature`, o segredo do endpoint e o horario de agora (segundos desde 1970).
///
/// # Errors
///
/// [`ErroAssinatura`]: cabecalho sem `t` ou sem `v1`, aviso velho ou assinatura que nao confere.
pub fn conferir(
    corpo: &[u8],
    cabecalho: &str,
    segredo: &Segredo,
    agora: i64,
) -> Result<(), ErroAssinatura> {
    let mut horario: Option<&str> = None;
    let mut assinaturas: Vec<&str> = Vec::new();
    for parte in cabecalho.split(',') {
        let Some((chave, valor)) = parte.trim().split_once('=') else {
            continue;
        };
        match chave {
            "t" if horario.is_none() => horario = Some(valor),
            "v1" if !valor.is_empty() => assinaturas.push(valor),
            _ => {}
        }
    }
    let horario = horario.ok_or(ErroAssinatura::Formato)?;
    let t: i64 = horario.parse().map_err(|_| ErroAssinatura::Formato)?;
    if assinaturas.is_empty() {
        return Err(ErroAssinatura::Formato);
    }
    if agora.saturating_sub(t) > TOLERANCIA_S {
        return Err(ErroAssinatura::ForaDoPrazo);
    }
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(segredo.expor().as_bytes())
        .map_err(|_| ErroAssinatura::NaoConfere)?;
    // o texto do `t` como chegou: e' ele que o Stripe assinou
    mac.update(horario.as_bytes());
    mac.update(b".");
    mac.update(corpo);
    let confere = assinaturas
        .iter()
        .filter_map(|a| hex(a))
        .any(|a| mac.clone().verify_slice(&a).is_ok());
    if confere {
        Ok(())
    } else {
        Err(ErroAssinatura::NaoConfere)
    }
}

/// O cabecalho `Stripe-Signature` que o Stripe mandaria com este corpo, segredo e horario: para simular um aviso (os
/// testes e a conferencia da ponte sem o Stripe).
#[must_use]
pub fn assinar(corpo: &[u8], segredo: &Segredo, t: i64) -> String {
    let horario = t.to_string();
    let Ok(mut mac) = <Hmac<Sha256> as KeyInit>::new_from_slice(segredo.expor().as_bytes()) else {
        // CALADO-OK: o HMAC aceita chave de qualquer tamanho; sem assinatura, o aviso simulado e' recusado na conferencia
        return format!("t={horario}");
    };
    mac.update(horario.as_bytes());
    mac.update(b".");
    mac.update(corpo);
    let v1: String = mac
        .finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("t={horario},v1={v1}")
}

/// Os bytes de um texto hexadecimal; `None` se nao e' hexadecimal de tamanho par.
fn hex(texto: &str) -> Option<Vec<u8>> {
    if !texto.len().is_multiple_of(2) {
        return None;
    }
    texto
        .as_bytes()
        .chunks(2)
        .map(|par| {
            let alto = char::from(par[0]).to_digit(16)?;
            let baixo = char::from(par[1]).to_digit(16)?;
            u8::try_from(alto * 16 + baixo).ok()
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::hex;

    #[test]
    fn hex_le_maiuscula_e_minuscula_e_recusa_o_resto() {
        assert_eq!(hex("00ff7A"), Some(vec![0, 255, 122]));
        assert_eq!(hex(""), Some(vec![]));
        assert_eq!(hex("abc"), None);
        assert_eq!(hex("zz"), None);
        assert_eq!(hex("+1"), None);
    }
}
