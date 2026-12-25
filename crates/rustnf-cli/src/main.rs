// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ponto de entrada do binario `rustnf`.

use std::process::ExitCode;

use clap::Parser;
use rustnf_cli::cli::{executar, Cli};

/// A pilha de quem atende o comando. A do fio principal no Windows tem 1 MiB, e a emissao compilada sem otimizacao nao cabe
/// nela: o processo morria no meio do comando.
const PILHA: usize = 8 * 1024 * 1024;

fn main() -> ExitCode {
    // erro de uso do clap sai com 2; --help e --version, com 0
    let cli = Cli::parse();
    let fio = std::thread::Builder::new()
        .stack_size(PILHA)
        .spawn(move || atender(cli));
    match fio.map(std::thread::JoinHandle::join) {
        Ok(Ok(codigo)) => codigo,
        // o panico ja foi escrito no stderr pelo fio
        Ok(Err(panico)) => std::panic::resume_unwind(panico),
        Err(_) => {
            eprintln!("erro: nao foi possivel iniciar o programa (sem memoria para mais um fio)");
            ExitCode::from(1)
        }
    }
}

fn atender(cli: Cli) -> ExitCode {
    let Ok(runtime) = tokio::runtime::Builder::new_multi_thread()
        .thread_stack_size(PILHA)
        .enable_all()
        .build()
    else {
        eprintln!("erro: nao foi possivel iniciar o executor assincrono");
        return ExitCode::from(1);
    };
    match runtime.block_on(executar(cli)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("erro: {e}");
            ExitCode::from(e.codigo_saida())
        }
    }
}
