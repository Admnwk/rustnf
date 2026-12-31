// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Gravacao atomica: o arquivo final ou tem o conteudo antigo inteiro ou o novo inteiro, nunca a metade.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static CONTADOR: AtomicU64 = AtomicU64::new(0);

/// Grava `bytes` em `destino`: cria a pasta se faltar, escreve um arquivo temporario na mesma pasta, forca a ida ao
/// disco e troca de nome por cima do destino. Se algo falhar, o temporario e' apagado e o destino fica como estava.
///
/// # Errors
///
/// O erro de E/S da criacao da pasta, da escrita ou da troca de nome.
pub fn gravar(destino: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let pasta = match destino.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    crate::disco::create_dir_all(pasta)?;
    let nome = destino
        .file_name()
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?
        .to_string_lossy();
    let temporario = pasta.join(format!(
        ".{nome}.{}.{}.tmp",
        std::process::id(),
        CONTADOR.fetch_add(1, Ordering::Relaxed)
    ));
    let resultado = escrever(&temporario, bytes)
        .and_then(|()| manter_permissao(destino, &temporario))
        .and_then(|()| trocar(&temporario, destino));
    if resultado.is_err() {
        let _ = crate::disco::remove_file(&temporario);
    }
    resultado
}

/// Quantas vezes a troca de nome e' tentada de novo, e a espera entre elas: ate' 1 segundo no total.
const TROCAS: u32 = 10;
const ENTRE_TROCAS: std::time::Duration = std::time::Duration::from_millis(100);

/// A troca de nome. No Windows, o antivirus, o backup ou o indexador que abriu o destino por um instante a recusa: tenta de
/// novo por ate' 1 segundo antes de desistir (a nota que a SEFAZ autorizou ficaria fora da pasta).
fn trocar(temporario: &Path, destino: &Path) -> std::io::Result<()> {
    let mut faltam = if cfg!(windows) { TROCAS } else { 0 };
    loop {
        match crate::disco::rename(temporario, destino) {
            // 32 e 33: o arquivo esta em uso, ou parte dele, por outro programa
            Err(e)
                if faltam > 0
                    && !destino.is_dir()
                    && (e.kind() == std::io::ErrorKind::PermissionDenied
                        || matches!(e.raw_os_error(), Some(32 | 33))) =>
            {
                faltam -= 1;
                std::thread::sleep(ENTRE_TROCAS);
            }
            r => return r,
        }
    }
}

/// Para criar arquivo com dado de cliente: em Unix, so' o usuario e o grupo dele o leem (o costume, `022`, deixaria todos). Em
/// Windows vale a permissao herdada da pasta.
#[must_use]
pub(crate) fn reservado() -> std::fs::OpenOptions {
    #[allow(unused_mut)]
    let mut o = std::fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o640);
    o
}

/// A troca de nome nao muda a permissao que o arquivo ja' tinha.
#[cfg(unix)]
fn manter_permissao(destino: &Path, temporario: &Path) -> std::io::Result<()> {
    match crate::disco::metadata(destino) {
        Ok(m) if m.is_file() => std::fs::set_permissions(temporario, m.permissions()),
        _ => Ok(()),
    }
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
fn manter_permissao(_destino: &Path, _temporario: &Path) -> std::io::Result<()> {
    Ok(())
}

fn escrever(temporario: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = crate::disco::abrir_com(reservado().write(true).create_new(true), temporario)?;
    crate::disco::escrever_em(&mut f, temporario, bytes)?;
    // nos testes unitarios a ida ao disco so' custa (uns 13 ms por arquivo): nenhum deles desliga a maquina
    if cfg!(test) {
        return Ok(());
    }
    f.sync_all()
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes_comuns::PastaTemporaria;

    #[test]
    fn grava_substitui_e_cria_a_pasta() {
        let p = PastaTemporaria::nova("atomico-grava");
        let destino = p.caminho().join("a").join("b").join("x.txt");
        gravar(&destino, b"um").unwrap();
        gravar(&destino, b"dois").unwrap();
        assert_eq!(std::fs::read(&destino).unwrap(), b"dois");
        assert_eq!(
            std::fs::read_dir(destino.parent().unwrap())
                .unwrap()
                .count(),
            1
        );
    }

    #[cfg(unix)]
    #[test]
    fn so_o_dono_e_o_grupo_leem_e_a_permissao_escolhida_fica() {
        use std::os::unix::fs::PermissionsExt;
        let p = PastaTemporaria::nova("atomico-permissao");
        let destino = p.caminho().join("x.txt");
        let modo = || std::fs::metadata(&destino).unwrap().permissions().mode() & 0o777;
        gravar(&destino, b"um").unwrap();
        assert_eq!(modo() & 0o007, 0, "{:o}", modo());
        std::fs::set_permissions(&destino, std::fs::Permissions::from_mode(0o600)).unwrap();
        gravar(&destino, b"dois").unwrap();
        assert_eq!(modo(), 0o600);
    }

    #[cfg(windows)]
    #[test]
    fn espera_o_programa_que_abriu_o_arquivo_por_um_instante() {
        let p = PastaTemporaria::nova("atomico-em-uso");
        let destino = p.caminho().join("x.txt");
        gravar(&destino, b"um").unwrap();
        let aberto = {
            use std::os::windows::fs::OpenOptionsExt;
            // so' leitura compartilhada, como um antivirus: a troca de nome e' recusada enquanto ele estiver aberto
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&destino)
                .unwrap()
        };
        let solta = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            drop(aberto);
        });
        gravar(&destino, b"dois").unwrap();
        solta.join().unwrap();
        assert_eq!(std::fs::read(&destino).unwrap(), b"dois");
    }

    #[test]
    fn falha_no_rename_nao_deixa_temporario_nem_mexe_no_destino() {
        let p = PastaTemporaria::nova("atomico-falha");
        // o destino e' uma pasta: o rename falha depois de o temporario ja estar escrito
        let destino = p.caminho().join("destino");
        std::fs::create_dir(&destino).unwrap();
        std::fs::write(destino.join("dentro.txt"), b"intacto").unwrap();
        assert!(gravar(&destino, b"novo").is_err());
        let nomes: Vec<_> = std::fs::read_dir(p.caminho())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(nomes, vec!["destino".to_string()]);
        assert_eq!(
            std::fs::read(destino.join("dentro.txt")).unwrap(),
            b"intacto"
        );
    }
}
