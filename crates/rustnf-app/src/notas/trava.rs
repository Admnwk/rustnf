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

use std::collections::VecDeque;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::ErroNotas;

/// Quanto se espera pela trava antes de [`ErroNotas::Bloqueada`].
const PRAZO: Duration = Duration::from_secs(5);
/// Intervalo entre as tentativas na trava do sistema, quando outro PROCESSO a segura.
const ESPERA: Duration = Duration::from_millis(50);

/// A trava da pasta, segura ate' sair do escopo. A ordem dos campos e' a da soltura: primeiro a trava do sistema, depois
/// a vez na fila, para o proximo da fila ja' achar a trava livre quando acordar.
#[derive(Debug)]
pub(crate) struct Trava {
    _arquivo: File,
    _senha: Senha,
}

impl Trava {
    /// Espera a trava da pasta (ate' uns 5 s) e a segura. Os fios deste processo sao atendidos por ordem de chegada
    /// ([`Senha`]); so' o primeiro da fila disputa a trava do sistema com os outros processos.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Bloqueada`] se a trava nao veio a tempo; [`ErroNotas::Gravacao`] se o arquivo nao abre.
    pub(crate) fn obter(pasta: &Path) -> Result<Self, ErroNotas> {
        let limite = Instant::now() + PRAZO;
        let caminho = pasta.join(".trava");
        let senha = Senha::no_fim(&caminho);
        if !senha.esperar_a_vez(limite) {
            return Err(ErroNotas::Bloqueada);
        }
        let arquivo = abrir(&caminho)?;
        loop {
            match arquivo.try_lock() {
                Ok(()) => {
                    return Ok(Self {
                        _arquivo: arquivo,
                        _senha: senha,
                    })
                }
                Err(TryLockError::WouldBlock) => {
                    let falta = limite.saturating_duration_since(Instant::now());
                    if falta.is_zero() {
                        return Err(ErroNotas::Bloqueada);
                    }
                    std::thread::sleep(ESPERA.min(falta));
                }
                Err(TryLockError::Error(_)) => return Err(ErroNotas::Gravacao),
            }
        }
    }

    /// A trava da pasta se esta livre AGORA, sem esperar (para quem nao pode parar, como um `Drop` dentro de tarefa
    /// assincrona). `None` se outro a segura ou o arquivo nao abre.
    /// Quem ja' espera na fila deste processo passa na frente: a trava so' e' "livre" se a fila esta vazia.
    pub(crate) fn se_livre(pasta: &Path) -> Option<Self> {
        let caminho = pasta.join(".trava");
        let senha = Senha::se_ninguem_espera(&caminho)?;
        let arquivo = abrir(&caminho).ok()?;
        arquivo.try_lock().ok().map(|()| Self {
            _arquivo: arquivo,
            _senha: senha,
        })
    }
}

/// A vez de cada fio deste processo na trava de cada pasta, por ordem de chegada. Sem ela os fios do mesmo processo
/// disputavam o `try_lock` a cada 50 ms: quem dormia perdia a vez para quem chegava acordado e, com a maquina ocupada,
/// esgotava os 5 s com a pasta livre a cada pouco (o servidor HTTP com varias emissoes ao mesmo tempo respondia
/// `Bloqueada`). Na fila, o fio espera parado e acorda quando o da frente solta; a trava do sistema segue valendo contra
/// os outros processos.
static FILAS: Mutex<Vec<Fila>> = Mutex::new(Vec::new());
static VEZ: Condvar = Condvar::new();

struct Fila {
    arquivo: PathBuf,
    senhas: VecDeque<u64>,
    proxima: u64,
}

fn filas() -> MutexGuard<'static, Vec<Fila>> {
    // a fila so' guarda numeros: um fio que entrou em panico com ela na mao nao a deixou pela metade
    FILAS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// O lugar de um fio na fila da trava de `arquivo`; sai da fila quando sai do escopo.
#[derive(Debug)]
struct Senha {
    arquivo: PathBuf,
    numero: u64,
}

impl Senha {
    /// Entra no fim da fila.
    fn no_fim(arquivo: &Path) -> Self {
        Self::entrar(&mut filas(), arquivo)
    }

    /// Entra so' se ninguem deste processo espera nem segura a trava.
    fn se_ninguem_espera(arquivo: &Path) -> Option<Self> {
        let mut filas = filas();
        let ocupada = filas
            .iter()
            .any(|f| f.arquivo == arquivo && !f.senhas.is_empty());
        (!ocupada).then(|| Self::entrar(&mut filas, arquivo))
    }

    fn entrar(filas: &mut Vec<Fila>, arquivo: &Path) -> Self {
        let i = match filas.iter().position(|f| f.arquivo == arquivo) {
            Some(i) => i,
            None => {
                filas.push(Fila {
                    arquivo: arquivo.to_path_buf(),
                    senhas: VecDeque::new(),
                    proxima: 0,
                });
                filas.len() - 1
            }
        };
        let fila = &mut filas[i];
        let numero = fila.proxima;
        fila.proxima = fila.proxima.wrapping_add(1);
        fila.senhas.push_back(numero);
        Self {
            arquivo: arquivo.to_path_buf(),
            numero,
        }
    }

    /// Espera ser a primeira da fila ate' `limite`. `false` = o prazo acabou antes.
    fn esperar_a_vez(&self, limite: Instant) -> bool {
        let mut filas = filas();
        loop {
            let primeira = filas
                .iter()
                .find(|f| f.arquivo == self.arquivo)
                .and_then(|f| f.senhas.front())
                == Some(&self.numero);
            if primeira {
                return true;
            }
            let falta = limite.saturating_duration_since(Instant::now());
            if falta.is_zero() {
                return false;
            }
            filas = VEZ
                .wait_timeout(filas, falta)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for Senha {
    /// Sai da fila (soltou a trava ou desistiu de esperar) e acorda quem espera.
    fn drop(&mut self) {
        let mut filas = filas();
        if let Some(i) = filas.iter().position(|f| f.arquivo == self.arquivo) {
            filas[i].senhas.retain(|n| *n != self.numero);
            if filas[i].senhas.is_empty() {
                filas.swap_remove(i);
            }
        }
        drop(filas);
        VEZ.notify_all();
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
    let mut opcoes = OpenOptions::new();
    opcoes.read(true).write(true).create(true).truncate(false);
    crate::disco::abrir_com(&opcoes, caminho).map_err(|_| ErroNotas::Gravacao)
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

    /// Os fios do processo pegam a trava por ordem de chegada. Antes cada um tentava a cada 50 ms e quem dormia perdia
    /// a vez para quem chegava acordado: no laco de reservar e confirmar com 8 fios, com a maquina ocupada, a pior espera
    /// chegava a 4,4 s e 2 fios caiam em `Bloqueada` (5 s) com a pasta livre a cada pouco; na fila, a pior ficou em 0,37 s.
    #[test]
    fn a_vez_e_por_ordem_de_chegada() {
        let p = PastaTemporaria::nova("trava-ordem");
        let caminho = p.caminho().join(".trava");
        let na_fila = |n: usize| {
            let inicio = std::time::Instant::now();
            while filas()
                .iter()
                .find(|f| f.arquivo == caminho)
                .map_or(0, |f| f.senhas.len())
                < n
            {
                assert!(inicio.elapsed() < PRAZO, "a fila nao chegou a {n}");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let ordem = Mutex::new(Vec::new());
        let titular = Trava::obter(p.caminho()).unwrap();
        // sem fila, so' o titular: quem nao espera tambem nao fura
        assert!(Trava::se_livre(p.caminho()).is_none());
        let (ordem_, pasta) = (&ordem, p.caminho());
        std::thread::scope(|s| {
            for quem in 1..=4 {
                s.spawn(move || {
                    let _t = Trava::obter(pasta).unwrap();
                    ordem_.lock().unwrap().push(quem);
                });
                na_fila(quem + 1);
                // chegadas espacadas: tentando a cada 50 ms, a fase de cada fio sairia fora da ordem de chegada
                std::thread::sleep(Duration::from_millis(30));
            }
            drop(titular);
        });
        assert_eq!(*ordem.lock().unwrap(), [1, 2, 3, 4]);
        // todos sairam da fila: a trava esta livre de novo para quem nao espera
        assert!(Trava::se_livre(p.caminho()).is_some());
    }
}
