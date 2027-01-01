// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que os rascunhos da Nova nota, da Nova NF-e e do Caixa tem em comum: uma gravacao por vez, so' a mais nova vale, e a tela nunca
//! espera a pasta (que pode ser da rede, e estar pendurada) sem prazo.

use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::time::Duration;

use rustnf_app::config::Config;

use crate::servicos::ja_tem_rascunho;

/// Quanto a tela espera a pasta ao fechar a janela ou trocar de empresa.
pub(super) const PRAZO: Duration = Duration::from_secs(3);

/// Quanto a venda espera o cupom ir a' pasta antes do envio: sem ele gravado nada se envia, e a pasta lenta nao pode parar o caixa.
pub(super) const PRAZO_DA_VENDA: Duration = Duration::from_secs(20);

/// A empresa mudou so' a pasta, e a nova ja' tem outro rascunho (ou nao grava): o da tela nao passa por cima dele sem a pessoa mandar.
pub(super) const PASTA_OCUPADA: &str = "O rascunho NÃO está sendo guardado: a pasta de notas nova já tem outro rascunho, ou não grava. Para ficar com o que está na tela, mude qualquer campo.";

/// De quem e' o rascunho que a tela grava ou tira da pasta.
#[derive(Debug, Clone, Default)]
pub(super) struct Alvo {
    /// A identidade da venda (ou da nota) da tela.
    pub(super) minha: String,
    /// A pasta mudou com a tela aberta: o rascunho de outra venda que ela ja' tinha nao se toca.
    pub(super) so_se_faltar: bool,
}

/// O que ha' em `arquivo`, visto da venda da tela.
enum NaPasta {
    /// Nada, ou o rascunho desta venda.
    Livre,
    /// O de outra venda.
    DeOutra,
    /// Ha' alguma coisa, e nao se le agora.
    NaoSeLe,
}

impl Alvo {
    fn na_pasta(
        &self,
        config: &Config,
        arquivo: &str,
        dela: impl FnOnce() -> Option<String>,
    ) -> NaPasta {
        if !self.so_se_faltar || !ja_tem_rascunho(config, arquivo) {
            return NaPasta::Livre;
        }
        match dela() {
            None => NaPasta::NaoSeLe,
            // a pasta que so' mudou de lugar traz a mesma venda, talvez de um instante antes
            Some(d) if !d.is_empty() && d == self.minha => NaPasta::Livre,
            Some(_) => NaPasta::DeOutra,
        }
    }

    /// Grava, se nao for por cima do rascunho de outra venda. `dela` = a identidade do que a pasta tem (`None` = nao se le).
    pub(super) fn gravar(
        &self,
        config: &Config,
        arquivo: &str,
        dela: impl FnOnce() -> Option<String>,
        grava: impl FnOnce() -> bool,
    ) -> bool {
        matches!(self.na_pasta(config, arquivo, dela), NaPasta::Livre) && grava()
    }

    /// Tira da pasta o rascunho desta venda; o de outra fica. `false` = ele pode continuar la'.
    pub(super) fn tirar(
        &self,
        config: &Config,
        arquivo: &str,
        dela: impl FnOnce() -> Option<String>,
        apaga: impl FnOnce() -> bool,
    ) -> bool {
        match self.na_pasta(config, arquivo, dela) {
            NaPasta::Livre => apaga(),
            NaPasta::DeOutra => true,
            NaPasta::NaoSeLe => false,
        }
    }
}

/// Faz `f` (gravar ou apagar o rascunho) se `versao` ainda for a mais nova. `None` = ja' houve uma mais nova, e nada se fez.
pub(super) fn na_vez(gravado: &Mutex<u64>, versao: u64, f: impl FnOnce() -> bool) -> Option<bool> {
    let mut ultima = gravado.lock().unwrap_or_else(PoisonError::into_inner);
    if versao < *ultima {
        return None;
    }
    *ultima = versao;
    Some(f())
}

/// Como [`na_vez`], esperando o resultado por ate' `prazo`. `false` = nao fez, ou nao se sabe: a pasta nao respondeu a tempo. A
/// gravacao que passou do prazo segue sozinha, e a mais nova que vier depois ganha dela.
pub(super) fn agora(
    gravado: &Arc<Mutex<u64>>,
    versao: u64,
    prazo: Duration,
    f: impl FnOnce() -> bool + Send + 'static,
) -> bool {
    let gravado = Arc::clone(gravado);
    let (diz, ouve) = mpsc::channel();
    let tarefa = std::thread::Builder::new()
        .name("rascunho".into())
        .spawn(move || {
            // CALADO-OK: quem esperava desistiu no prazo e ja' avisou a pessoa
            let _ = diz.send(na_vez(&gravado, versao, f) == Some(true));
        });
    // CALADO-OK: sem resposta no prazo conta como nao gravado, e a tela avisa que o rascunho NAO esta' guardado
    tarefa.is_ok() && ouve.recv_timeout(prazo).unwrap_or(false)
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::time::Instant;

    #[test]
    fn so_a_mais_nova_vale() {
        let gravado = Arc::new(Mutex::new(5));
        assert_eq!(na_vez(&gravado, 4, || panic!("passou a atrasada")), None);
        assert_eq!(na_vez(&gravado, 5, || true), Some(true));
        assert!(agora(&gravado, 6, PRAZO, || true));
        assert!(!agora(&gravado, 7, PRAZO, || false));
        assert!(!agora(&gravado, 6, PRAZO, || true), "a atrasada");
        assert_eq!(*gravado.lock().unwrap(), 7);
    }

    /// A pasta pendurada: a tela volta no prazo, e a gravacao atrasada nao passa por cima da que veio depois.
    #[test]
    fn a_pasta_pendurada_nao_prende_a_tela() {
        let gravado = Arc::new(Mutex::new(0));
        let presa = gravado.lock().unwrap();
        let antes = Instant::now();
        let fez = Arc::new(Mutex::new(Vec::new()));
        for versao in [1, 2] {
            let fez = Arc::clone(&fez);
            let curto = Duration::from_millis(50);
            assert!(!agora(&gravado, versao, curto, move || {
                fez.lock().unwrap().push(versao);
                true
            }));
        }
        assert!(antes.elapsed() < Duration::from_secs(10));
        drop(presa);
        while fez.lock().unwrap().last() != Some(&2) {
            assert!(antes.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(fez.lock().unwrap().last(), Some(&2));
    }
}
