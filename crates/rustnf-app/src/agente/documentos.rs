// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que cada acao da NF-e e da NFC-e faz com o contexto da SEFAZ: uma chamada a [`crate::nfe`] ou [`crate::nfce`]
//! e o resultado como [`Saida`]. O servidor e a janela montam o contexto (cliente, certificado, pasta) cada um a seu
//! modo e chamam estas funcoes; nenhum dos dois repete o corpo delas.

use rustnf::nfe::sefaz::Transporte;
use serde_json::{json, Value};

use super::pedidos::{
    data_hora_do_pedido, imagem_do_pedido, posicao_do_pedido, PedidoBaixar, PedidoCancelar,
    PedidoCorrigir, PedidoEntrega, PedidoInutilizar, PedidoManifestar,
};
use super::Saida;
use crate::erro::Erro;
use crate::nfce::{self, Modo};
use crate::nfe::{self, Contexto};

/// Pedido que traz o CSC por HTTP ou MCP: nunca.
const CSC_SO_PELA_CLI: &str =
    "o CSC nao se informa por HTTP nem MCP: guarde-o na maquina do servidor com `rustnf nfce csc guardar`";

/// Recusa o pedido que tem, em qualquer nivel, um campo cujo nome diz CSC (`csc`, `id_csc`, `idCSC`...). Vale mesmo com
/// `estrito=false`: o CSC nunca entra por aqui, e a mensagem nao repete o valor.
///
/// # Errors
///
/// [`Erro::Recusa`] com o nome do campo.
pub fn recusar_csc(pedido: &Value) -> Result<(), Erro> {
    match pedido {
        Value::Object(m) => {
            for (nome, v) in m {
                if nome.to_ascii_lowercase().contains("csc") {
                    return Err(Erro::recusa(nome.as_str(), CSC_SO_PELA_CLI));
                }
                recusar_csc(v)?;
            }
            Ok(())
        }
        Value::Array(a) => a.iter().try_for_each(recusar_csc),
        _ => Ok(()),
    }
}

/// Emite a NF-e (ou, com `epec`, a registra em contingencia EPEC). No EPEC o pedido pode trazer `substitui`, a chave da
/// NF-e pendente cuja venda ele registra.
///
/// # Errors
///
/// Os de [`nfe::emitir`] e [`nfe::epec_substituindo`].
pub async fn emitir_nfe<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: Value,
    estrito: bool,
    epec: bool,
) -> Result<Saida, Erro> {
    if epec {
        let mut pedido = pedido;
        let substitui = nfe::separar_substitui(&mut pedido)?;
        let r = nfe::epec_substituindo(ctx, pedido, estrito, substitui.as_deref()).await?;
        return Ok(Saida {
            corpo: r.para_json(),
            erro: r.erro(),
        });
    }
    let e = nfe::emitir(ctx, pedido, estrito).await?;
    Ok(Saida {
        corpo: e.para_json(),
        erro: e.erro(),
    })
}

/// Cancela a NF-e (evento 110111).
///
/// # Errors
///
/// Os de [`nfe::cancelar`].
pub async fn cancelar_nfe<T: Transporte>(
    ctx: &Contexto<'_, T>,
    p: &PedidoCancelar,
) -> Result<Saida, Erro> {
    let r = nfe::cancelar(ctx, &p.chave, &p.justificativa, p.protocolo.as_deref()).await?;
    Ok(Saida {
        corpo: r.para_json(),
        erro: r.erro(),
    })
}

/// Registra a carta de correcao (evento 110110).
///
/// # Errors
///
/// Os de [`nfe::corrigir`].
pub async fn corrigir_nfe<T: Transporte>(
    ctx: &Contexto<'_, T>,
    p: &PedidoCorrigir,
) -> Result<Saida, Erro> {
    let r = nfe::corrigir(ctx, &p.chave, &p.texto, p.sequencia).await?;
    Ok(Saida {
        corpo: r.para_json(),
        erro: r.erro(),
    })
}

/// Um evento de entrega (110130, 110192, ou o cancelamento de um deles): a imagem vira o hash que vai a SEFAZ e
/// nao fica guardada aqui; a sequencia e o protocolo saem da pasta.
///
/// # Errors
///
/// Os de [`nfe::comprovar_entrega`], [`nfe::registrar_insucesso`] e [`nfe::cancelar_entrega`]; [`Erro::Entrada`] se a
/// imagem, a data ou o ponto nao servem.
pub async fn entrega_nfe<T: Transporte>(
    ctx: &Contexto<'_, T>,
    p: &PedidoEntrega,
) -> Result<Saida, Erro> {
    let agora = ctx.agora.fixed_offset();
    let r = match p {
        PedidoEntrega::Comprovar(p) => {
            let imagem = imagem_do_pedido(&p.imagem_base64)?;
            let d = nfe::DadosComprovante {
                entregue_em: data_hora_do_pedido(p.entregue_em.as_deref(), "entregue_em", agora)?,
                documento_recebedor: &p.documento,
                nome_recebedor: &p.nome,
                imagem: &imagem,
                posicao: posicao_do_pedido(p.latitude, p.longitude)?,
            };
            nfe::comprovar_entrega(ctx, &p.chave, &d, p.sequencia).await?
        }
        PedidoEntrega::Insucesso(p) => {
            let imagem = imagem_do_pedido(&p.imagem_base64)?;
            let d = nfe::DadosInsucesso {
                tentativa_em: data_hora_do_pedido(
                    p.tentativa_em.as_deref(),
                    "tentativa_em",
                    agora,
                )?,
                tentativa: p.tentativa,
                motivo: p.motivo.into(),
                justificativa: p.justificativa.as_deref(),
                imagem: &imagem,
                posicao: posicao_do_pedido(p.latitude, p.longitude)?,
            };
            nfe::registrar_insucesso(ctx, &p.chave, &d, p.sequencia).await?
        }
        PedidoEntrega::Cancelar(p) => {
            nfe::cancelar_entrega(
                ctx,
                &p.chave,
                p.tipo.into(),
                p.protocolo.as_deref(),
                p.sequencia,
            )
            .await?
        }
    };
    Ok(Saida {
        corpo: r.para_json(),
        erro: r.erro(),
    })
}

/// Inutiliza uma faixa de numeros.
///
/// # Errors
///
/// Os de [`nfe::inutilizar`].
pub async fn inutilizar_nfe<T: Transporte>(
    ctx: &Contexto<'_, T>,
    p: &PedidoInutilizar,
) -> Result<Saida, Erro> {
    let r = nfe::inutilizar(ctx, p.serie.as_deref(), p.inicio, p.fim, &p.justificativa).await?;
    Ok(Saida {
        corpo: r.para_json(),
        erro: r.erro(),
    })
}

/// Retoma as notas pendentes: consulta a SEFAZ pela MESMA chave, nunca gera outra nota.
///
/// # Errors
///
/// Os de [`nfe::retomar`].
pub async fn retomar_nfe<T: Transporte>(ctx: &Contexto<'_, T>) -> Result<Saida, Erro> {
    let feitos = nfe::retomar(ctx).await?;
    Ok(Saida {
        corpo: json!({"notas": feitos.iter().map(nfe::Retomada::para_json).collect::<Vec<_>>()}),
        erro: nfe::erro_da_retomada(&feitos),
    })
}

/// Registra a manifestacao do destinatario (evento fiscal).
///
/// # Errors
///
/// Os de [`nfe::manifestar`].
pub async fn manifestar_recebida<T: Transporte>(
    ctx: &Contexto<'_, T>,
    p: &PedidoManifestar,
) -> Result<Saida, Erro> {
    let m = nfe::manifestar(ctx, &p.chave, p.tipo.into(), p.justificativa.as_deref()).await?;
    Ok(Saida {
        corpo: m.para_json(),
        erro: m.erro(),
    })
}

/// Baixa a NF-e recebida, com a ciencia da operacao quando o pedido a traz.
///
/// # Errors
///
/// Os de [`nfe::baixar`].
pub async fn baixar_recebida<T: Transporte>(
    ctx: &Contexto<'_, T>,
    p: &PedidoBaixar,
) -> Result<Saida, Erro> {
    let b = nfe::baixar(ctx, &p.chave, p.ciencia).await?;
    Ok(Saida {
        corpo: b.para_json(),
        erro: b.erro(),
    })
}

/// Emite a NFC-e (normal ou em contingencia off-line). O pedido com campo de CSC e' recusado ANTES de tudo.
///
/// # Errors
///
/// [`Erro::Recusa`] com CSC no pedido; os de [`nfce::emitir`].
pub async fn emitir_nfce<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: Value,
    estrito: bool,
    modo: Modo,
) -> Result<Saida, Erro> {
    recusar_csc(&pedido)?;
    let e = nfce::emitir(ctx, pedido, estrito, modo).await?;
    Ok(Saida {
        corpo: e.para_json(),
        erro: e.erro(),
    })
}

/// Cancela a NFC-e (evento 110111). Se o prazo nacional de 24 horas ja acabou, o aviso vai em `aviso_prazo` no JSON de
/// resposta; ele nunca bloqueia o envio (a SEFAZ decide).
///
/// # Errors
///
/// Os de [`nfe::cancelar`].
pub async fn cancelar_nfce<T: Transporte>(
    ctx: &Contexto<'_, T>,
    p: &PedidoCancelar,
) -> Result<Saida, Erro> {
    let aviso = ctx
        .notas
        .and_then(|n| nfce::aviso_de_prazo(n, &p.chave, ctx.agora));
    let r = nfe::cancelar(ctx, &p.chave, &p.justificativa, p.protocolo.as_deref()).await?;
    let mut corpo = r.para_json();
    if let Some(a) = aviso {
        corpo["aviso_prazo"] = json!(a);
    }
    Ok(Saida {
        corpo,
        erro: r.erro(),
    })
}

/// Retoma as NFC-e pendentes (consulta a SEFAZ pela MESMA chave; transmite as off-line) e diz o que sobrou.
///
/// # Errors
///
/// Os de [`nfe::retomar`].
pub async fn retomar_nfce<T: Transporte>(ctx: &Contexto<'_, T>) -> Result<Saida, Erro> {
    let feitos = nfe::retomar(ctx).await?;
    let mut corpo = match ctx.notas {
        Some(notas) => {
            super::previa::resumo_das_pendentes_nfce(&nfce::listar_pendentes(notas, ctx.agora)?)
        }
        None => json!({"notas": [], "pode_fechar_caixa": true, "aviso": null}),
    };
    corpo["retomadas"] = json!(feitos
        .iter()
        .map(nfe::Retomada::para_json)
        .collect::<Vec<_>>());
    Ok(Saida {
        corpo,
        erro: nfe::erro_da_retomada(&feitos),
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn campo_de_csc_em_qualquer_nivel_e_recusado_sem_repetir_o_valor() {
        assert!(recusar_csc(&json!({"itens": [], "nat_op": "VENDA"})).is_ok());
        for ruim in [
            json!({"csc": "ZZVALORSECRETO"}),
            json!({"id_csc": "1"}),
            json!({"emit": {"idCSC": "1"}}),
            json!({"itens": [{"CSC_valor": "ZZVALORSECRETO"}]}),
        ] {
            let e = recusar_csc(&ruim).unwrap_err().to_string();
            assert!(!e.contains("ZZVALORSECRETO"), "{e}");
            assert!(e.contains("nfce csc guardar"), "{e}");
        }
    }
}
