// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A execucao de `rustnf nfe entrega ...`: ler a imagem e as datas, chamar `rustnf_app::nfe`, escrever a saida e devolver
//! o codigo de saida. Nenhuma regra fiscal mora aqui.

use chrono::{DateTime, FixedOffset};
use rustnf::nfe::sefaz::evento::{MotivoInsucesso, Posicao, TipoEntrega};
use rustnf::nfe::sefaz::Transporte;
use rustnf_app::nfe::{self, Contexto, DadosComprovante, DadosInsucesso};

use super::nfe::concluir;
use super::{AcaoEntrega, ArgPosicao, MotivoInsucessoArg, TipoEntregaArg};
use crate::erro::Erro;

impl From<MotivoInsucessoArg> for MotivoInsucesso {
    fn from(m: MotivoInsucessoArg) -> Self {
        match m {
            MotivoInsucessoArg::RecebedorNaoEncontrado => Self::RecebedorNaoEncontrado,
            MotivoInsucessoArg::Recusa => Self::RecusaDoRecebedor,
            MotivoInsucessoArg::EnderecoInexistente => Self::EnderecoInexistente,
            MotivoInsucessoArg::Outro => Self::Outro,
        }
    }
}

impl From<TipoEntregaArg> for TipoEntrega {
    fn from(t: TipoEntregaArg) -> Self {
        match t {
            TipoEntregaArg::Comprovante => Self::Comprovante,
            TipoEntregaArg::Insucesso => Self::Insucesso,
        }
    }
}

fn ler_imagem(arquivo: &str) -> Result<Vec<u8>, Erro> {
    std::fs::read(arquivo)
        .map_err(|_| Erro::Entrada(format!("nao foi possivel ler a imagem '{arquivo}'")))
}

/// A data e hora informada, ou agora (no relogio do contexto).
fn data_hora<T: Transporte>(
    ctx: &Contexto<'_, T>,
    v: Option<&str>,
    opcao: &str,
) -> Result<DateTime<FixedOffset>, Erro> {
    match v {
        None => Ok(ctx.agora.fixed_offset()),
        Some(s) => DateTime::parse_from_rfc3339(s.trim()).map_err(|_| {
            Erro::Uso(format!(
                "{opcao}: '{s}' nao e' data e hora AAAA-MM-DDThh:mm:ss com o fuso (-03:00)"
            ))
        }),
    }
}

fn posicao(p: &ArgPosicao) -> Option<Posicao> {
    match (p.latitude, p.longitude) {
        (Some(latitude), Some(longitude)) => Some(Posicao {
            latitude,
            longitude,
        }),
        _ => None,
    }
}

/// As acoes de `rustnf nfe entrega`.
///
/// # Errors
///
/// Os de `rustnf_app::nfe`; o resultado da SEFAZ que nao e' registro vira o erro com o codigo de saida certo, depois
/// de impresso.
pub(super) async fn com<T: Transporte>(
    ctx: &Contexto<'_, T>,
    acao: AcaoEntrega,
) -> Result<(), Erro> {
    let (r, json) = match acao {
        AcaoEntrega::Comprovar(a) => {
            let imagem = ler_imagem(&a.imagem)?;
            let d = DadosComprovante {
                entregue_em: data_hora(ctx, a.entregue_em.as_deref(), "--entregue-em")?,
                documento_recebedor: &a.documento,
                nome_recebedor: &a.nome,
                imagem: &imagem,
                posicao: posicao(&a.posicao),
            };
            (
                nfe::comprovar_entrega(ctx, &a.chave, &d, a.sequencia).await?,
                a.json,
            )
        }
        AcaoEntrega::Insucesso(a) => {
            let imagem = ler_imagem(&a.imagem)?;
            let d = DadosInsucesso {
                tentativa_em: data_hora(ctx, a.tentativa_em.as_deref(), "--tentativa-em")?,
                tentativa: a.tentativa,
                motivo: a.motivo.into(),
                justificativa: a.justificativa.as_deref(),
                imagem: &imagem,
                posicao: posicao(&a.posicao),
            };
            (
                nfe::registrar_insucesso(ctx, &a.chave, &d, a.sequencia).await?,
                a.json,
            )
        }
        AcaoEntrega::Cancelar(a) => (
            nfe::cancelar_entrega(
                ctx,
                &a.chave,
                a.tipo.into(),
                a.protocolo.as_deref(),
                a.sequencia,
            )
            .await?,
            a.json,
        ),
    };
    concluir(&r.para_json(), json, r.erro())
}
