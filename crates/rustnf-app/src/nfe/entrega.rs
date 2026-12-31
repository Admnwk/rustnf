// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os eventos de entrega da NF-e: Comprovante de Entrega (110130), Insucesso na Entrega (110192) e o cancelamento de
//! cada um (110131 e 110193). Facultativos; quem registra e' o emitente da nota.
//!
//! A pasta de notas faz as contas que a pessoa nao precisa fazer: a sequencia do proximo evento, qual evento esta ativo
//! e o protocolo que o cancelamento pede. A imagem (assinatura do recebedor, foto da fachada) vira o hash que vai a
//! SEFAZ; a imagem em si NAO vai: quem a guarda e' quem emitiu.

use chrono::{DateTime, FixedOffset};
use rustnf::nfe::sefaz::evento::{
    hash_entrega, CancelamentoEntrega, ComprovanteEntrega, InsucessoEntrega, MotivoInsucesso,
    Posicao, TipoEntrega, MAX_SEQ_ENTREGA,
};
use rustnf::nfe::sefaz::Transporte;

use super::eventos::{guardar, local_sem_prender, Registrado};
use super::perdidos::{
    cancela_outro, cancelamento_ja_feito, cancelamento_no_limite, guardar_os_da_consulta,
    ja_cancelado, resolver, SEQUENCIAS_TENTADAS,
};
use super::{chave_limpa, Contexto};
use crate::erro::Erro;
use crate::notas::nfe::{Registro, Situacao};

const VER_APLIC: &str = concat!("rustnf ", env!("CARGO_PKG_VERSION"));

/// O que a pessoa informa no comprovante de entrega.
#[derive(Debug, Clone)]
pub struct DadosComprovante<'a> {
    /// Quando a entrega terminou.
    pub entregue_em: DateTime<FixedOffset>,
    /// Documento de identificacao de quem recebeu (2 a 20 caracteres).
    pub documento_recebedor: &'a str,
    /// Nome de quem recebeu (2 a 60 caracteres).
    pub nome_recebedor: &'a str,
    /// A imagem capturada na entrega (assinatura, foto): so' o hash dela vai a SEFAZ.
    pub imagem: &'a [u8],
    /// Onde a entrega foi feita, se o aparelho registrou.
    pub posicao: Option<Posicao>,
}

/// O que a pessoa informa no insucesso na entrega.
#[derive(Debug, Clone)]
pub struct DadosInsucesso<'a> {
    /// Quando a tentativa terminou.
    pub tentativa_em: DateTime<FixedOffset>,
    /// Numero da tentativa (1 a 999), se quiser informar.
    pub tentativa: Option<u32>,
    /// Por que a entrega nao aconteceu.
    pub motivo: MotivoInsucesso,
    /// Justificativa (25 a 250 caracteres): so' e sempre no motivo 4 (outros).
    pub justificativa: Option<&'a str>,
    /// A imagem capturada na tentativa (foto da fachada, por exemplo): so' o hash dela vai a SEFAZ.
    pub imagem: &'a [u8],
    /// Onde a tentativa foi feita, se o aparelho registrou.
    pub posicao: Option<Posicao>,
}

/// O evento de entrega que esta valendo na pasta: o de maior sequencia do tipo que ainda nao tem o cancelamento da
/// mesma sequencia. Devolve a sequencia e o protocolo dele.
fn ativo(r: &Registro, tipo: TipoEntrega) -> Option<(u32, String)> {
    let cancelado = |seq: u32| {
        r.eventos
            .iter()
            .any(|e| e.tipo == tipo.codigo_cancelamento() && e.sequencia == seq)
    };
    r.eventos
        .iter()
        .filter(|e| e.tipo == tipo.codigo() && !cancelado(e.sequencia))
        .max_by_key(|e| e.sequencia)
        .map(|e| (e.sequencia, e.protocolo.clone()))
}

/// Os eventos de entrega que estao valendo na nota (registrados e nao cancelados), na ordem comprovante, insucesso: o
/// que a tela oferece cancelar.
#[must_use]
pub fn entregas_valendo(r: &Registro) -> Vec<TipoEntrega> {
    [TipoEntrega::Comprovante, TipoEntrega::Insucesso]
        .into_iter()
        .filter(|t| ativo(r, *t).is_some())
        .collect()
}

/// Os eventos de entrega da nota que nao foram cancelados (impedem o cancelamento da NF-e, rejeicao 826).
pub(crate) fn entregas_ativas(r: &Registro) -> Vec<&'static str> {
    [TipoEntrega::Comprovante, TipoEntrega::Insucesso]
        .into_iter()
        .filter(|t| ativo(r, *t).is_some())
        .map(nome)
        .collect()
}

fn nome(tipo: TipoEntrega) -> &'static str {
    match tipo {
        TipoEntrega::Comprovante => "comprovante de entrega",
        TipoEntrega::Insucesso | _ => "insucesso na entrega",
    }
}

/// A sequencia do novo comprovante (ou insucesso): da pasta, ou a informada para a nota que nao esta nela. Recusa a
/// nota nao autorizada e a que ja tem um evento do mesmo tipo valendo (825).
fn sequencia_nova<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
    tipo: TipoEntrega,
    sequencia: Option<u32>,
) -> Result<u32, Erro> {
    let na_pasta = local_sem_prender(ctx, chave, sequencia.is_some())?;
    if let Some(r) = &na_pasta {
        ctx.no_ambiente_da_nota(r, "registrar a entrega")?;
    }
    let seq = match na_pasta {
        Some(r) if r.situacao != Situacao::Autorizada => {
            return Err(Erro::recusa(
                "chNFe",
                format!(
                    "o {} so' se registra em nota autorizada, e esta esta {}",
                    nome(tipo),
                    r.situacao.texto()
                ),
            ))
        }
        Some(r) => {
            if let Some((s, _)) = ativo(&r, tipo) {
                return Err(Erro::recusa(
                    "tpEvento",
                    format!(
                        "a nota ja tem um {} registrado (sequencia {s}): cancele-o antes de registrar outro (rejeicao 825)",
                        nome(tipo)
                    ),
                ));
            }
            let maior = r
                .eventos
                .iter()
                .filter(|e| e.tipo == tipo.codigo())
                .map(|e| e.sequencia)
                .max()
                // CALADO-OK: sem evento deste tipo na pasta, o primeiro sai com a sequencia 1
                .unwrap_or(0);
            sequencia.unwrap_or(maior + 1)
        }
        None => sequencia.ok_or_else(|| {
            Erro::Uso(format!(
                "a nota nao esta na pasta de notas: informe a sequencia do {} (1 para o primeiro)",
                nome(tipo)
            ))
        })?,
    };
    if !(1..=MAX_SEQ_ENTREGA).contains(&seq) {
        return Err(Erro::recusa(
            "nSeqEvento",
            format!(
                "a sequencia do {} vai de 1 a {MAX_SEQ_ENTREGA} (seria {seq})",
                nome(tipo)
            ),
        ));
    }
    Ok(seq)
}

/// A vez dos eventos de entrega da pasta, ate o evento ficar guardado (sem pasta, nada a travar).
pub(super) fn vez<T: Transporte>(
    ctx: &Contexto<'_, T>,
) -> Result<Option<crate::notas::trava::BuscaExclusiva>, Erro> {
    Ok(ctx
        .notas
        .map(crate::notas::nfe::NotasNfe::vez_da_entrega)
        .transpose()?)
}

/// A imagem vazia daria um hash so' da chave, que nao prova imagem nenhuma.
fn imagem_com_conteudo(imagem: &[u8]) -> Result<(), Erro> {
    if imagem.is_empty() {
        return Err(Erro::recusa(
            "imagem",
            "a imagem da entrega esta vazia: o hash que vai a SEFAZ tem de vir da imagem capturada",
        ));
    }
    Ok(())
}

fn registrado<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: String,
    mut r: rustnf::nfe::sefaz::ResultadoEvento,
    seq_na_pasta: u32,
) -> Registrado {
    let anterior = resolver(ctx, &mut r, seq_na_pasta);
    // o cancelamento pode sair com outra sequencia; a pasta o anota pela do evento cancelado
    let mut como_fica = r.clone();
    como_fica.seq = seq_na_pasta;
    let (guardado, situacao, aviso) = guardar(ctx, &chave, &como_fica);
    Registrado {
        chave,
        resultado: r,
        guardado,
        situacao,
        avisos: Vec::new(),
        aviso,
        duas_notas: None,
        anterior,
    }
}

/// Registra o Comprovante de Entrega (110130) no Ambiente Nacional. A sequencia sai da pasta; `sequencia` so' e'
/// preciso para a nota que nao esta nela.
///
/// # Errors
///
/// [`Erro::Uso`] se a nota nao esta na pasta e nao veio a sequencia; [`Erro::Recusa`] se a nota nao esta autorizada,
/// ja tem um comprovante valendo ou o pedido nao monta. O que a SEFAZ responde volta em [`Registrado`].
pub async fn comprovar_entrega<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
    d: &DadosComprovante<'_>,
    sequencia: Option<u32>,
) -> Result<Registrado, Erro> {
    let chave = chave_limpa(chave);
    imagem_com_conteudo(d.imagem)?;
    let _vez = vez(ctx)?;
    let seq = sequencia_nova(ctx, &chave, TipoEntrega::Comprovante, sequencia)?;
    let hash = hash_entrega(&chave, d.imagem);
    let pedido = ComprovanteEntrega {
        chave: &chave,
        seq,
        entregue_em: d.entregue_em,
        documento_recebedor: d.documento_recebedor,
        nome_recebedor: d.nome_recebedor,
        posicao: d.posicao,
        hash: &hash,
        hash_em: None,
        ver_aplic: VER_APLIC,
        ambiente: ctx.cliente.ambiente(),
        quando: ctx.agora.fixed_offset(),
    };
    let r = ctx
        .cliente
        .comprovar_entrega(ctx.certificado, &pedido)
        .await?;
    Ok(registrado(ctx, chave, r, seq))
}

/// Registra o Insucesso na Entrega (110192) na SVRS. A sequencia sai da pasta; `sequencia` so' e' preciso para a nota
/// que nao esta nela.
///
/// # Errors
///
/// Os de [`comprovar_entrega`].
pub async fn registrar_insucesso<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
    d: &DadosInsucesso<'_>,
    sequencia: Option<u32>,
) -> Result<Registrado, Erro> {
    let chave = chave_limpa(chave);
    imagem_com_conteudo(d.imagem)?;
    let _vez = vez(ctx)?;
    let seq = sequencia_nova(ctx, &chave, TipoEntrega::Insucesso, sequencia)?;
    let hash = hash_entrega(&chave, d.imagem);
    let pedido = InsucessoEntrega {
        chave: &chave,
        seq,
        tentativa_em: d.tentativa_em,
        tentativa: d.tentativa,
        motivo: d.motivo,
        justificativa: d.justificativa,
        posicao: d.posicao,
        hash: &hash,
        hash_em: None,
        ver_aplic: VER_APLIC,
        ambiente: ctx.cliente.ambiente(),
        quando: ctx.agora.fixed_offset(),
    };
    let r = ctx
        .cliente
        .registrar_insucesso_entrega(ctx.certificado, &pedido)
        .await?;
    Ok(registrado(ctx, chave, r, seq))
}

/// Cancela o comprovante (110131) ou o insucesso (110193) que esta valendo. A sequencia e o protocolo do evento saem da
/// pasta; para a nota que nao esta nela, `protocolo` (o do REGISTRO do evento) e `sequencia` sao obrigatorios.
///
/// # Errors
///
/// [`Erro::Uso`] se a nota nao esta na pasta e faltou o protocolo ou a sequencia; [`Erro::Recusa`] se a pasta nao tem
/// o evento valendo ou o pedido nao monta.
pub async fn cancelar_entrega<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
    tipo: TipoEntrega,
    protocolo: Option<&str>,
    sequencia: Option<u32>,
) -> Result<Registrado, Erro> {
    let chave = chave_limpa(chave);
    let _vez = vez(ctx)?;
    let informado = sequencia.is_some() && protocolo.is_some();
    let na_pasta = local_sem_prender(ctx, &chave, informado)?;
    if let Some(r) = &na_pasta {
        ctx.no_ambiente_da_nota(r, "cancelar a entrega")?;
    }
    let (mut seq, nprot, cancelado) = match na_pasta {
        Some(r) => {
            let (s, p) = ativo(&r, tipo).ok_or_else(|| {
                Erro::recusa(
                    "tpEvento",
                    format!("a nota nao tem {} registrado para cancelar", nome(tipo)),
                )
            })?;
            (
                sequencia.unwrap_or(s),
                protocolo.map_or(p, str::to_string),
                s,
            )
        }
        None => {
            let falta = || {
                Erro::Uso(format!(
                    "a nota nao esta na pasta de notas: informe o protocolo do {} e a sequencia dele",
                    nome(tipo)
                ))
            };
            let s = sequencia.ok_or_else(falta)?;
            (s, protocolo.ok_or_else(falta)?.to_string(), s)
        }
    };
    let ultima = MAX_SEQ_ENTREGA.min(seq.saturating_add(SEQUENCIAS_TENTADAS - 1));
    let r = loop {
        let pedido = CancelamentoEntrega {
            chave: &chave,
            tipo,
            protocolo_evento: &nprot,
            seq,
            ver_aplic: VER_APLIC,
            ambiente: ctx.cliente.ambiente(),
            quando: ctx.agora.fixed_offset(),
        };
        let mut r = ctx
            .cliente
            .cancelar_entrega(ctx.certificado, &pedido)
            .await?;
        if let Some(feito) = ja_cancelado(&r, &nprot) {
            // este evento ja foi cancelado, com outra sequencia: a frase diz isso, e nada mais se envia
            cancelamento_ja_feito(&mut r, feito);
            break r;
        }
        // outro programa numerou assim o cancelamento de outro evento; a sequencia que a pessoa escolheu nao se troca
        if sequencia.is_some() || !cancela_outro(&r, &nprot) {
            break r;
        }
        if seq >= ultima {
            cancelamento_no_limite(&mut r);
            break r;
        }
        if let Some(notas) = ctx.notas {
            // CALADO-OK: o que a pasta nao guardar aqui volta como aviso na proxima consulta da nota
            guardar_os_da_consulta(notas, &chave, &r.xml_retorno);
        }
        seq += 1;
    };
    Ok(registrado(ctx, chave, r, cancelado))
}
