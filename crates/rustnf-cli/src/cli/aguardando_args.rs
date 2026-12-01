// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As definicoes do `clap` de `rustnf aguardando` e `rustnf trilha`. A execucao esta em `aguardando`.

use clap::{Args, Subcommand};

use super::ArgSefin;

/// `rustnf aguardando ...`: os pedidos que um agente de IA fez com o token de preparar e que esperam a confirmacao de
/// uma pessoa. Quem decide e' voce, na maquina do servidor: o agente nao tem como confirmar. Os pedidos ficam em
/// `<pasta de notas>/aguardando/` e valem por `[agente].validade_horas` (padrao 24).
#[derive(Debug, Subcommand)]
pub enum AcaoAguardando {
    /// Lista os pedidos (do mais novo ao mais antigo) com o estado de cada um.
    Listar(ArgListarAguardando),
    /// Mostra a previa de um pedido: o que sera emitido ou feito, em palavras, antes de voce confirmar.
    Mostrar(ArgIdAguardando),
    /// Confirma o pedido: executa exatamente o que esta guardado, uma vez so', com o certificado e os limites do
    /// servidor. Precisa do certificado (como `emitir`).
    Confirmar(ArgConfirmar),
    /// Recusa o pedido, com o motivo. O agente ve a recusa em `mostrar_aguardando`.
    Recusar(ArgRecusar),
    /// Apaga os pedidos expirados, recusados, confirmados e que falharam, criados ha mais de N dias. Nunca apaga os
    /// que ainda aguardam ou estao em execucao.
    Limpar(ArgLimpar),
}

/// `rustnf aguardando listar`.
#[derive(Debug, Args)]
pub struct ArgListarAguardando {
    /// Saida em JSON.
    #[arg(long)]
    pub json: bool,
}

/// Um pedido pelo id.
#[derive(Debug, Args)]
pub struct ArgIdAguardando {
    /// O id do pedido (16 caracteres).
    pub id: String,
    /// Saida em JSON.
    #[arg(long)]
    pub json: bool,
}

/// `rustnf aguardando confirmar`.
#[derive(Debug, Args)]
pub struct ArgConfirmar {
    /// O id do pedido.
    pub id: String,
    /// Passa por cima dos `[limites]` do `rustnf.toml` (fica no registro).
    #[arg(long)]
    pub acima_do_limite: bool,
    /// Certificado, senha e ambiente.
    #[command(flatten)]
    pub sefin: ArgSefin,
    /// Saida em JSON.
    #[arg(long)]
    pub json: bool,
}

/// `rustnf aguardando recusar`.
#[derive(Debug, Args)]
pub struct ArgRecusar {
    /// O id do pedido.
    pub id: String,
    /// Por que recusou.
    #[arg(long)]
    pub motivo: String,
    /// Saida em JSON.
    #[arg(long)]
    pub json: bool,
}

/// `rustnf aguardando limpar`.
#[derive(Debug, Args)]
pub struct ArgLimpar {
    /// So' os criados ha mais de tantos dias.
    #[arg(long, value_name = "DIAS")]
    pub antes: u32,
}

/// `rustnf trilha`: o registro de quem pediu o que (`<pasta de notas>/trilha/AAAA-MM.jsonl`).
#[derive(Debug, Args)]
pub struct ArgTrilha {
    /// O mes, `AAAA-MM`. Sem a opcao, o mes corrente.
    #[arg(long, value_name = "AAAA-MM")]
    pub mes: Option<String>,
    /// Saida em JSON.
    #[arg(long)]
    pub json: bool,
}
