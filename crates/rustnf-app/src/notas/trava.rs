// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Trava da pasta de notas: o arquivo `.trava` travado pelo sistema operacional, para dois processos nao reescreverem
//! o indice ao mesmo tempo.
//!
//! A trava e' do sistema (`File::try_lock`), nao a existencia do arquivo: o processo que morre solta a trava junto, e
//! ninguem precisa adivinhar pela idade do arquivo se quem a segura ainda vive. Por isso nao ha "trava abandonada" a tomar a
//! forca (o que deixava dois esperadores apagarem um a trava do outro) nem prazo que vence no meio de uma gravacao
//! longa. O arquivo fica na pasta depois de solto: apaga-lo abriria a corrida de quem o abriu antes de sumir.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::Duration;

use super::ErroNotas;

const ESPERA: Duration = Duration::from_millis(50);
const TENTATIVAS: u32 = 100;

/// A trava da pasta, segura ate' sair do escopo.
#[derive(Debug)]
pub(crate) struct Trava(#[allow(dead_code)] File);

impl Trava {
    /// Espera a trava da pasta (ate' uns 5 s) e a segura.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Bloqueada`] se outro processo nao a soltou a tempo; [`ErroNotas::Gravacao`] se o arquivo nao abre.
    pub(crate) fn obter(pasta: &Path) -> Result<Self, ErroNotas> {
        let arquivo = abrir(&pasta.join(".trava"))?;
        for _ in 0..TENTATIVAS {
            match arquivo.try_lock() {
                Ok(()) => return Ok(Self(arquivo)),
                Err(TryLockError::WouldBlock) => std::thread::sleep(ESPERA),
                Err(TryLockError::Error(_)) => return Err(ErroNotas::Gravacao),
            }
        }
        Err(ErroNotas::Bloqueada)
    }

    /// A trava da pasta se esta livre AGORA, sem esperar (para quem nao pode parar, como um `Drop` dentro de tarefa
    /// assincrona). `None` se outro a segura ou o arquivo nao abre.
    pub(crate) fn se_livre(pasta: &Path) -> Option<Self> {
        let arquivo = abrir(&pasta.join(".trava")).ok()?;
        arquivo.try_lock().ok().map(|()| Self(arquivo))
    }
}

/// Uma busca dos recebidos (distribuicao de DF-e ou do ADN) por vez, para o mesmo interessado no mesmo ambiente: duas
/// janelas ou processos que leem o mesmo cursor e pedem a mesma faixa ao mesmo tempo gastam a consulta (o Ambiente
/// Nacional bloqueia com 656) e o que termina por ultimo regravava o cursor de antes. Sem espera: quem chega com outra busca
/// no ar recebe [`ErroNotas::BuscaEmAndamento`] na hora.
#[derive(Debug)]
pub struct BuscaExclusiva(#[allow(dead_code)] File);

impl BuscaExclusiva {
    /// Segura a trava `caminho` (o arquivo do cursor com `.busca` no fim) enquanto a busca durar.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::BuscaEmAndamento`] se outra busca a segura; [`ErroNotas::Gravacao`] se o arquivo nao abre.
    pub(crate) fn obter(caminho: &Path) -> Result<Self, ErroNotas> {
        let arquivo = abrir(caminho)?;
        match arquivo.try_lock() {
            Ok(()) => Ok(Self(arquivo)),
            Err(TryLockError::WouldBlock) => Err(ErroNotas::BuscaEmAndamento),
            Err(TryLockError::Error(_)) => Err(ErroNotas::Gravacao),
        }
    }
}

/// Abre (criando se faltar) um arquivo de trava, sem apagar o que houver nele.
pub(crate) fn abrir(caminho: &Path) -> Result<File, ErroNotas> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(caminho)
        .map_err(|_| ErroNotas::Gravacao)
}

/// Para os testes: segura a trava da pasta como outro processo seguraria, ate' o arquivo devolvido sair do escopo.
#[cfg(test)]
pub(crate) fn segurar(pasta: &Path) -> File {
    let f = abrir(&pasta.join(".trava")).expect("abrir .trava");
    f.try_lock().expect("travar .trava");
    f
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes_comuns::PastaTemporaria;

    /// Antes, uma trava com mais de 60 s era tida como abandonada e apagada: dois esperadores apagavam um a trava do
    /// outro e o antigo titular, ao sair, apagava a do novo. Agora quem segura a trava continua com ela enquanto vive.
    #[test]
    fn trava_velha_de_dono_vivo_nao_e_tomada() {
        let p = PastaTemporaria::nova("trava-velha");
        let titular = Trava::obter(p.caminho()).unwrap();
        let arquivo = p.caminho().join(".trava");
        let ha_dois_minutos = std::time::SystemTime::now() - Duration::from_secs(120);
        File::options()
            .write(true)
            .open(&arquivo)
            .unwrap()
            .set_modified(ha_dois_minutos)
            .unwrap();
        assert!(matches!(
            Trava::obter(p.caminho()),
            Err(ErroNotas::Bloqueada)
        ));
        drop(titular);
        assert!(Trava::obter(p.caminho()).is_ok());
    }

    /// 8 fios disputando a trava: nunca dois dentro ao mesmo tempo.
    #[test]
    fn um_dono_por_vez() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let p = PastaTemporaria::nova("trava-corrida");
        let dentro = AtomicU32::new(0);
        let maximo = AtomicU32::new(0);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..10 {
                        let _t = Trava::obter(p.caminho()).unwrap();
                        let agora = dentro.fetch_add(1, Ordering::SeqCst) + 1;
                        maximo.fetch_max(agora, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(2));
                        dentro.fetch_sub(1, Ordering::SeqCst);
                    }
                });
            }
        });
        assert_eq!(maximo.load(Ordering::SeqCst), 1);
    }
}
