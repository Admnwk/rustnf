// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `rustnf mcp`: monta o estado como o `serve` monta e conversa por stdin e stdout (veja [`crate::mcp::servir_stdio`]).
//!
//! No stdio nao ha token: quem abre o processo e' o aplicativo da pessoa, e o que se limita e' o AGENTE que ele
//! hospeda. Sem `--permitir-emissao` so' as ferramentas livres aparecem; com ela, o perfil e' o de `--perfil`
//! (padrao `preparar`: o agente prepara, a pessoa confirma por `rustnf aguardando confirmar`).

use std::path::Path;

use rustnf_app::cofre::Cofre;
use rustnf_app::config::Efetiva;

use super::servir::{
    estado_com_emissao, estado_sem_emissao, exigir_pasta_para_preparar, Certificado,
};
use super::{configuracao, ArgMcp, PerfilMcp};
use crate::acesso::Perfil;
use crate::erro::Erro;
use crate::http::{Config, Estado};

impl From<PerfilMcp> for Perfil {
    fn from(p: PerfilMcp) -> Self {
        match p {
            PerfilMcp::Leitura => Self::Leitura,
            PerfilMcp::Preparar => Self::Preparar,
            PerfilMcp::Emitir => Self::Emitir,
        }
    }
}

const SEM_TOKEN: &str = "rustnf mcp nao usa token: quem abre o processo e' o aplicativo da pessoa. Escolha o que o agente pode com --perfil leitura, preparar (padrao) ou emitir";

/// O estado e o perfil do processo.
///
/// # Errors
///
/// [`Erro::Uso`] se as opcoes se contradizem ou faltar o que o perfil exige (pasta de notas para `preparar`).
fn estado_do_stdio(
    args: &ArgMcp,
    e: &Efetiva,
    cofre: &dyn Cofre,
) -> Result<(Estado, Option<Perfil>), Erro> {
    if args.token_env.is_some()
        || args.token_preparar_env.is_some()
        || args.token_leitura_env.is_some()
    {
        return Err(Erro::Uso(SEM_TOKEN.into()));
    }
    let emissao = &args.emissao;
    let config = Config {
        folga_relogio: emissao
            .folga_relogio
            .unwrap_or(e.config.sefin.folga_relogio_s),
        ..Config::default()
    };
    if !emissao.permitir_emissao {
        if args.perfil.is_some() || emissao.pfx.is_some() {
            return Err(Erro::Uso(
                "--perfil e --pfx so' valem com --permitir-emissao; sem ela so' as ferramentas livres aparecem"
                    .into(),
            ));
        }
        return Ok((estado_sem_emissao(config, e)?, None));
    }
    let perfil: Perfil = args.perfil.map_or(Perfil::Preparar, Into::into);
    if perfil == Perfil::Preparar {
        exigir_pasta_para_preparar(e)?;
    }
    let estado = estado_com_emissao(
        e,
        cofre,
        config,
        &Certificado {
            pfx: emissao.pfx.as_deref(),
            senha: &emissao.senha,
            ambiente: emissao.ambiente,
            assinatura: emissao.assinatura,
            stdin_ocupado: true,
        },
        None,
    )?;
    Ok((estado, Some(perfil)))
}

/// Serve o MCP por stdin e stdout ate o fim do stdin.
///
/// # Errors
///
/// [`Erro::Uso`] se as opcoes forem invalidas, e os de abrir o certificado.
pub async fn mcp_stdio(args: ArgMcp, config: Option<&Path>, cofre: &dyn Cofre) -> Result<(), Erro> {
    let efetiva = configuracao::carregar(config)?;
    let (estado, perfil) = estado_do_stdio(&args, &efetiva, cofre)?;
    eprintln!(
        "rustnf: MCP por stdio (perfil {})",
        perfil.map_or("so' ferramentas livres", Perfil::texto)
    );
    // numa tarefa do executor e nao na `main`: a thread principal tem pilha de 1 MiB no Windows, e a emissao
    // (futuros fundos) estoura nela; as tarefas rodam nas threads do executor, como as requisicoes do `serve`
    let estado = std::sync::Arc::new(estado);
    tokio::spawn(async move {
        crate::mcp::servir_stdio(&estado, perfil, tokio::io::stdin(), tokio::io::stdout()).await
    })
    .await
    .map_err(|_| Erro::Interno)?
}
