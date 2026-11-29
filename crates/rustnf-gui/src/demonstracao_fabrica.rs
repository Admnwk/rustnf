// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A fabrica do emissor de demonstracao e os nomes dos roteiros que o exemplo `demonstracao` aceita. Vivem fora de
//! `demonstracao.rs` para ele nao crescer: o que a janela usa continua em `demonstracao::` (a re-exportacao la).

use std::sync::Arc;

use rustnf_app::emissao::Emissor;

use crate::demonstracao::{Cancelamento, Desfecho, EmissorDemonstracao};
use crate::servicos::{ErroTela, FabricaDeEmissor, Preparo};

/// A fabrica da demonstracao: entrega sempre o mesmo emissor, e diz que nada e' enviado de verdade.
pub struct FabricaDemonstracao {
    emissor: Arc<EmissorDemonstracao>,
}

impl FabricaDemonstracao {
    /// A fabrica que entrega `emissor`.
    #[must_use]
    pub fn nova(emissor: Arc<EmissorDemonstracao>) -> Arc<Self> {
        Arc::new(Self { emissor })
    }
}

impl FabricaDeEmissor for FabricaDemonstracao {
    fn criar(&self, _preparo: Preparo) -> Result<Arc<dyn Emissor>, ErroTela> {
        Ok(self.emissor.clone())
    }

    fn demonstracao(&self) -> bool {
        true
    }
}

/// O roteiro de um dos nomes aceitos por `--resultado`: `autorizada`, `rejeitada` ou `sem-resposta` (a primeira
/// tentativa fica sem resposta e a segunda recupera a nota).
#[must_use]
pub fn roteiro_do_nome(nome: &str) -> Option<Vec<Desfecho>> {
    match nome {
        "autorizada" => Some(vec![Desfecho::Autorizada]),
        "rejeitada" => Some(vec![Desfecho::Rejeitada]),
        "sem-resposta" => Some(vec![Desfecho::SemResposta, Desfecho::Recuperada]),
        _ => None,
    }
}

/// O roteiro de um dos nomes aceitos por `--cancelamento`: `registrado`, `rejeitado` ou `sem-resposta` (o primeiro
/// pedido fica sem resposta, e nao foi registrado; o segundo, "Tentar de novo", registra).
#[must_use]
pub fn cancelamento_do_nome(nome: &str) -> Option<Vec<Cancelamento>> {
    match nome {
        "registrado" => Some(vec![Cancelamento::Registrado]),
        "rejeitado" => Some(vec![Cancelamento::Rejeitado]),
        "sem-resposta" => Some(vec![Cancelamento::SemResposta, Cancelamento::Registrado]),
        _ => None,
    }
}
