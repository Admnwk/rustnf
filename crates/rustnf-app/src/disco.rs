// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Por onde a pasta de notas toca o disco. No programa sao as funcoes de `std::fs`, sem nada no meio. Nos testes da
//! aplicacao cada chamada e' um ponto que pode falhar ([`falha`]): disco cheio, pasta somente leitura, pasta de rede ou
//! pendrive que some, arquivo preso por outro programa, programa que morre entre dois passos.

#[cfg(not(test))]
pub(crate) use real::*;
#[cfg(test)]
pub(crate) use simulado::*;

use std::fs::File;
use std::io::{Error, ErrorKind, Result};
use std::path::Path;

/// Le' o arquivo que pode nao existir (`None`). "Nao existe" e' tambem o que o sistema responde da pasta de rede ou do pendrive
/// que sumiu, por um instante que seja: so' vale com a pasta do arquivo respondendo, e na segunda vez. Tomado por pasta nova, o
/// indice que nao se leu seria gravado por cima, so' com a nota de agora.
pub(crate) fn se_ha<T>(caminho: &Path, ler: impl Fn(&Path) -> Result<T>) -> Result<Option<T>> {
    match ler(caminho) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        outro => return outro.map(Some),
    }
    a_pasta_responde(caminho)?;
    match ler(caminho) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        outro => outro.map(Some),
    }
}

/// A pasta de `caminho`, ou a primeira acima dela que existe, responde? A pasta dos cadastros e a das reservas so' nascem com o
/// primeiro arquivo.
fn a_pasta_responde(caminho: &Path) -> Result<()> {
    let mut acima = caminho.ancestors().skip(1);
    loop {
        // o caminho relativo acaba em vazio: e' a pasta de onde o programa roda
        let pasta = match acima.next() {
            Some(p) if p.as_os_str().is_empty() => Path::new("."),
            Some(p) => p,
            None => return Err(ErrorKind::NotFound.into()),
        };
        match metadata(pasta) {
            Ok(m) if m.is_dir() => return Ok(()),
            Ok(_) => return Err(Error::from(ErrorKind::NotADirectory)),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
}

/// [`File::open`] do arquivo que pode nao existir ([`se_ha`]).
pub(crate) fn abrir_se_ha(caminho: &Path) -> Result<Option<File>> {
    se_ha(caminho, abrir)
}

/// Como [`abrir_se_ha`], para o arquivo cuja pasta ja foi criada: sem ela, o que falta nao e' o arquivo.
pub(crate) fn abrir_na_pasta(caminho: &Path) -> Result<Option<File>> {
    na_pasta(caminho, abrir_se_ha(caminho)?)
}

/// Como [`texto_se_ha`], para o arquivo cuja pasta ja foi criada.
pub(crate) fn texto_na_pasta(caminho: &Path) -> Result<Option<String>> {
    na_pasta(caminho, texto_se_ha(caminho)?)
}

fn na_pasta<T>(caminho: &Path, lido: Option<T>) -> Result<Option<T>> {
    if let (None, Some(pasta)) = (&lido, caminho.parent()) {
        metadata(pasta)?;
    }
    Ok(lido)
}

/// [`std::fs::read`] do arquivo que pode nao existir ([`se_ha`]).
pub(crate) fn bytes_se_ha(caminho: &Path) -> Result<Option<Vec<u8>>> {
    se_ha(caminho, |c| read(c))
}

/// [`std::fs::read_to_string`] do arquivo que pode nao existir ([`se_ha`]).
pub(crate) fn texto_se_ha(caminho: &Path) -> Result<Option<String>> {
    se_ha(caminho, |c| read_to_string(c))
}

/// O arquivo ou a pasta existe ([`se_ha`])? A pasta que nao responde e' erro, e nao "nao existe".
pub(crate) fn ha(caminho: &Path) -> Result<bool> {
    Ok(se_ha(caminho, |c| metadata(c))?.is_some())
}

#[cfg(not(test))]
mod real {
    use std::fs::{File, OpenOptions};
    use std::io::{Result, Write};
    use std::path::Path;

    pub(crate) use std::fs::{
        create_dir_all, metadata, read, read_dir, read_to_string, remove_file, rename,
    };

    pub(crate) fn abrir(caminho: &Path) -> Result<File> {
        File::open(caminho)
    }

    pub(crate) fn abrir_com(opcoes: &OpenOptions, caminho: &Path) -> Result<File> {
        opcoes.open(caminho)
    }

    pub(crate) fn escrever_em(arquivo: &mut File, _caminho: &Path, bytes: &[u8]) -> Result<()> {
        arquivo.write_all(bytes)
    }
}

#[cfg(test)]
mod simulado {
    use std::fs::{File, Metadata, OpenOptions, ReadDir};
    use std::io::{Result, Write};
    use std::path::Path;

    use super::falha::{passar, Gesto};

    pub(crate) fn create_dir_all(caminho: impl AsRef<Path>) -> Result<()> {
        // a pasta que ja existe nao grava nada
        let gesto = if caminho.as_ref().is_dir() {
            Gesto::Ler
        } else {
            Gesto::Gravar
        };
        passar(gesto, "create_dir_all", caminho.as_ref())?;
        std::fs::create_dir_all(caminho)
    }

    pub(crate) fn metadata(caminho: impl AsRef<Path>) -> Result<Metadata> {
        passar(Gesto::Ler, "metadata", caminho.as_ref())?;
        std::fs::metadata(caminho)
    }

    pub(crate) fn read(caminho: impl AsRef<Path>) -> Result<Vec<u8>> {
        passar(Gesto::Ler, "read", caminho.as_ref())?;
        std::fs::read(caminho)
    }

    pub(crate) fn read_dir(caminho: impl AsRef<Path>) -> Result<ReadDir> {
        passar(Gesto::Ler, "read_dir", caminho.as_ref())?;
        std::fs::read_dir(caminho)
    }

    pub(crate) fn read_to_string(caminho: impl AsRef<Path>) -> Result<String> {
        passar(Gesto::Ler, "read_to_string", caminho.as_ref())?;
        std::fs::read_to_string(caminho)
    }

    pub(crate) fn remove_file(caminho: impl AsRef<Path>) -> Result<()> {
        passar(Gesto::Mexer, "remove_file", caminho.as_ref())?;
        std::fs::remove_file(caminho)
    }

    pub(crate) fn rename(de: impl AsRef<Path>, para: impl AsRef<Path>) -> Result<()> {
        passar(Gesto::Mexer, "rename", para.as_ref())?;
        std::fs::rename(de, para)
    }

    pub(crate) fn abrir(caminho: &Path) -> Result<File> {
        passar(Gesto::Ler, "abrir", caminho)?;
        File::open(caminho)
    }

    pub(crate) fn abrir_com(opcoes: &OpenOptions, caminho: &Path) -> Result<File> {
        passar(Gesto::Mexer, "abrir_com", caminho)?;
        opcoes.open(caminho)
    }

    /// A gravacao que falha deixa a metade do conteudo no arquivo.
    pub(crate) fn escrever_em(arquivo: &mut File, caminho: &Path, bytes: &[u8]) -> Result<()> {
        if let Err(e) = super::falha::conferir(Gesto::Gravar, "escrever", caminho) {
            arquivo.write_all(&bytes[..bytes.len() / 2])?;
            return Err(e.soltar());
        }
        arquivo.write_all(bytes)
    }
}

/// A falha do disco nos testes: vale para o fio que a ligou, da chamada `n` em diante.
#[cfg(test)]
pub(crate) mod falha {
    use std::cell::RefCell;
    use std::io::{Error, ErrorKind, Result};
    use std::path::Path;

    /// O que a chamada faz com o disco.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) enum Gesto {
        Ler,
        /// Precisa de espaco.
        Gravar,
        /// Muda a pasta sem precisar de espaco: apagar, trocar o nome, abrir a trava.
        Mexer,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Defeito {
        /// Le', apaga e troca nome; nao grava mais.
        Cheio,
        /// Le', e nao muda mais nada.
        SoLeitura,
        /// A pasta de rede ou o pendrive que some: o sistema responde que o caminho nao existe, para tudo.
        Sumiu,
        /// Some por uma chamada e volta na seguinte.
        Piscou,
        /// Uma chamada so' falha: o arquivo que outro programa prendeu.
        Preso,
        /// O programa morre na chamada: nada mais roda.
        Morreu,
    }

    impl Defeito {
        pub(crate) const TODOS: [Self; 6] = [
            Self::Cheio,
            Self::SoLeitura,
            Self::Sumiu,
            Self::Piscou,
            Self::Preso,
            Self::Morreu,
        ];
    }

    #[derive(Debug)]
    struct Plano {
        defeito: Defeito,
        /// A chamada em que ele comeca, a partir de 1.
        n: usize,
        feitas: usize,
        /// A primeira chamada que falhou.
        onde: Option<(usize, String)>,
        morto: bool,
    }

    thread_local! {
        static PLANO: RefCell<Option<Plano>> = const { RefCell::new(None) };
    }

    /// O que o programa que morreu deixa no caminho de quem o rodava ([`std::panic::catch_unwind`]).
    pub(crate) struct Fim;

    pub(super) enum Falhou {
        Erro(Error),
        Morte,
    }

    impl Falhou {
        pub(super) fn soltar(self) -> Error {
            match self {
                Self::Erro(e) => e,
                // sem o aviso de panico na saida do teste
                Self::Morte => std::panic::resume_unwind(Box::new(Fim)),
            }
        }
    }

    /// O disco passa a falhar com `defeito` na chamada `n` deste fio.
    pub(crate) fn ligar(defeito: Defeito, n: usize) {
        PLANO.with(|p| {
            *p.borrow_mut() = Some(Plano {
                defeito,
                n,
                feitas: 0,
                onde: None,
                morto: false,
            });
        });
    }

    /// O disco volta a ser o de sempre. Devolve a chamada que falhou primeiro, com o numero dela; `None` = nenhuma chegou a
    /// falhar.
    pub(crate) fn desligar() -> Option<(usize, String)> {
        PLANO.with(|p| p.borrow_mut().take()).and_then(|p| p.onde)
    }

    /// Tira o defeito por um instante, para o teste olhar a pasta sem contar chamada ([`continuar`]).
    pub(crate) fn pausar() -> Pausa {
        Pausa(PLANO.with(|p| p.borrow_mut().take()))
    }

    pub(crate) struct Pausa(Option<Plano>);

    pub(crate) fn continuar(pausa: Pausa) {
        PLANO.with(|p| *p.borrow_mut() = pausa.0);
    }

    pub(super) fn conferir(
        gesto: Gesto,
        nome: &str,
        caminho: &Path,
    ) -> std::result::Result<(), Falhou> {
        PLANO.with(|p| {
            let mut p = p.borrow_mut();
            let Some(p) = p.as_mut() else {
                return Ok(());
            };
            p.feitas += 1;
            let agora = match p.defeito {
                Defeito::Piscou | Defeito::Preso | Defeito::Morreu => p.feitas == p.n || p.morto,
                Defeito::Sumiu => p.feitas >= p.n,
                Defeito::Cheio => p.feitas >= p.n && gesto == Gesto::Gravar,
                Defeito::SoLeitura => p.feitas >= p.n && gesto != Gesto::Ler,
            };
            if !agora {
                return Ok(());
            }
            let feitas = p.feitas;
            p.onde.get_or_insert_with(|| {
                let arquivo = caminho.file_name().map(|a| a.to_string_lossy());
                (feitas, format!("{nome} {}", arquivo.unwrap_or_default()))
            });
            Err(Falhou::Erro(match p.defeito {
                Defeito::Cheio => ErrorKind::StorageFull.into(),
                Defeito::SoLeitura => ErrorKind::ReadOnlyFilesystem.into(),
                Defeito::Sumiu | Defeito::Piscou => ErrorKind::NotFound.into(),
                Defeito::Preso => Error::other("preso por outro programa"),
                // quem ja morreu so' desfaz a pilha: o que ela tentar no disco nao acontece
                Defeito::Morreu if p.morto => Error::other("o programa morreu"),
                Defeito::Morreu => {
                    p.morto = true;
                    return Err(Falhou::Morte);
                }
            }))
        })
    }

    pub(super) fn passar(gesto: Gesto, nome: &str, caminho: &Path) -> Result<()> {
        conferir(gesto, nome, caminho).map_err(Falhou::soltar)
    }
}

#[cfg(test)]
mod testes {
    use super::falha::{desligar, ligar, Defeito};
    use super::*;
    use crate::testes_comuns::PastaTemporaria;

    #[test]
    fn a_pasta_que_some_nao_e_arquivo_que_nao_existe() {
        let p = PastaTemporaria::nova("disco-ausente");
        let c = p.escrever("indice.json", "{}");
        // some por uma chamada e volta: le' o que esta la
        ligar(Defeito::Piscou, 1);
        let lido = texto_se_ha(&c);
        assert!(desligar().is_some());
        assert_eq!(lido.unwrap().as_deref(), Some("{}"));
        // some de vez: e' erro
        ligar(Defeito::Sumiu, 1);
        let lido = texto_se_ha(&c);
        assert!(desligar().is_some());
        assert!(lido.is_err());
    }

    #[test]
    fn o_arquivo_que_nao_existe_e_a_pasta_que_ainda_nao_nasceu_sao_nada() {
        let p = PastaTemporaria::nova("disco-novo");
        assert!(!ha(&p.caminho().join("x.json")).unwrap());
        let sem_pasta = p.caminho().join("cadastros").join("x.json");
        assert!(abrir_se_ha(&sem_pasta).unwrap().is_none());
        // a pasta do indice ja foi criada: sem ela, nao se le'
        assert!(abrir_na_pasta(&sem_pasta).is_err());
    }
}
