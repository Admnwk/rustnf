// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A correcao da NFC-e off-line que a SEFAZ recusou. O consumidor ja levou o cupom com a chave dela, entao nao ha outra
//! nota a emitir: o Ajuste SINIEF 19/16, clausula decima primeira, paragrafo 1, inciso III, alinea "a", manda gerar de novo o
//! arquivo com a MESMA numeracao e serie, sanando a irregularidade, sem alterar o que determina o valor do imposto, o
//! destinatario nem a data de emissao; e a alinea "c", imprimir de novo o DANFE NFC-e da nota autorizada.
//!
//! Quem pede a correcao e' o pedido que traz o `numero` (e a `serie`) da nota recusada. A chave, a data e a entrada em
//! contingencia saem da nota guardada, nunca do pedido.

use serde_json::{json, Map, Value};

use crate::config::ausente;
use crate::erro::Erro;
use crate::nfe::{
    ambiente_do_pedido, nome_do_ambiente, numero_do_pedido, serie_do_pedido, Contexto,
};
use crate::notas::nfe::{ambiente_de, Ocupante, Registro, Situacao, VezDaOffline};
use rustnf::nfe::sefaz::Transporte;

/// A nota off-line que esta sendo corrigida: a linha e o XML de antes (voltam para a pasta se a correcao nao se completa).
#[derive(Debug)]
pub(crate) struct Corrigida {
    /// A linha do indice, com a recusa.
    pub(crate) registro: Registro,
    /// A NFC-e assinada que o consumidor levou.
    pub(crate) assinada: String,
    /// Segura ate' o fim do envio: outra correcao, ou a retomada, mandaria a SEFAZ outro XML com a mesma chave.
    _vez: VezDaOffline,
}

impl Corrigida {
    /// A nota nova e' a mesma venda: a mesma chave, o mesmo valor e o mesmo consumidor.
    ///
    /// # Errors
    ///
    /// [`Erro::Recusa`] com o que mudou.
    pub(crate) fn conferir(&self, nova: &Registro) -> Result<(), Erro> {
        let antes = &self.registro;
        let nota = format!(
            "a NFC-e {} (serie {}) ja foi entregue ao consumidor",
            antes.numero, antes.serie
        );
        if nova.valor != antes.valor {
            return Err(Erro::recusa(
                "itens",
                format!(
                    "{nota} com o valor de R$ {}, e o pedido corrigido soma R$ {}: a correcao nao muda o valor da venda \
                     (Ajuste SINIEF 19/16, clausula 11, par. 1, III, a)",
                    antes.valor.replace('.', ","),
                    nova.valor.replace('.', ",")
                ),
            ));
        }
        if nova.destinatario_documento != antes.destinatario_documento {
            return Err(Erro::recusa(
                "dest.documento",
                format!(
                    "{nota}: a correcao nao muda o consumidor identificado nela (Ajuste SINIEF 19/16, clausula 11, par. 1, \
                     III, a)"
                ),
            ));
        }
        if nova.chave != antes.chave {
            return Err(Erro::recusa(
                "chNFe",
                format!(
                    "{nota} com a chave {}, e o emitente ou a UF de agora dariam outra: a correcao sai com a MESMA chave",
                    antes.chave
                ),
            ));
        }
        Ok(())
    }
}

/// O pedido e' a correcao de uma off-line recusada? Entao poe nele o que a nota de antes fixou (codigo, data, contingencia)
/// e a devolve. `None` = emissao comum: sem `numero`, ou com o numero que nao e' de uma off-line recusada.
pub(super) fn preparar<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: &mut Map<String, Value>,
) -> Result<Option<Corrigida>, Erro> {
    let (Some(notas), numero) = (ctx.notas, numero_do_pedido(pedido)) else {
        return Ok(None);
    };
    if numero == 0 {
        return Ok(None);
    }
    let serie = if ausente(pedido, "serie") {
        ctx.config.nfe.serie.clone()
    } else {
        serie_do_pedido(pedido.get("serie"))
    };
    let ambiente = ambiente_do_pedido(pedido.get("tp_amb"), ctx.config);
    let Some(Ocupante::Nota(chave, Situacao::Pendente)) =
        notas.ocupante(ambiente, &serie, numero)?
    else {
        return Ok(None);
    };
    if !notas.registro(&chave)?.corrigivel() {
        return Ok(None);
    }
    let vez = notas.vez_da_offline()?;
    // lida de novo com a vez na mao: quem a segurava antes pode ter corrigido ou transmitido a nota
    let registro = notas.registro(&chave)?;
    if !registro.corrigivel() {
        return Ok(None);
    }
    let sem_xml = || {
        Erro::Conflito(format!(
            "a NFC-e {numero} da serie {serie} foi recusada, mas o XML dela nao esta na pasta de notas: sem ele nao ha como \
             corrigi-la com a mesma chave"
        ))
    };
    let assinada = notas.ler_assinada(&chave)?.ok_or_else(sem_xml)?;
    let lida = rustnf::nfe::ler(assinada.as_bytes()).map_err(|_| sem_xml())?;
    let (Some(emissao), Some(entrada)) = (&lida.ide.emissao, &lida.ide.contingencia_em) else {
        return Err(sem_xml());
    };
    // CALADO-OK: o cNF que nao le vira a recusa que diz que o XML guardado nao serve
    let codigo: i64 = lida.ide.cnf.parse().map_err(|_| sem_xml())?;
    let emissao = json!(emissao.0.to_rfc3339());
    if !ausente(pedido, "emissao") && !mesma_data(pedido.get("emissao"), &emissao) {
        return Err(Erro::recusa(
            "dhEmi",
            "a correcao da NFC-e recusada nao muda a data de emissao: tire o campo emissao do pedido (Ajuste SINIEF 19/16, \
             clausula 11, par. 1, III, a)",
        ));
    }
    pedido.insert("serie".into(), json!(registro.serie));
    pedido.insert("codigo".into(), json!(codigo));
    pedido.insert("emissao".into(), emissao);
    pedido.insert("tp_emis".into(), json!(9));
    pedido.insert("dh_cont".into(), json!(entrada.0.to_rfc3339()));
    pedido.insert("x_just".into(), json!(lida.ide.contingencia_justificativa));
    Ok(Some(Corrigida {
        registro,
        assinada,
        _vez: vez,
    }))
}

/// Por que a nota `chave`, que a tela quer corrigir, nao se corrige agora.
pub(super) fn por_que_nao<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: &Map<String, Value>,
    chave: &str,
) -> Result<Erro, Erro> {
    let r = ctx.pasta()?.registro(chave)?;
    let nota = format!("a NFC-e {} (serie {})", r.numero, r.serie);
    let (dela, agora) = (
        ambiente_de(&r.ambiente),
        ambiente_do_pedido(pedido.get("tp_amb"), ctx.config),
    );
    Ok(Erro::recusa(
        "chNFe",
        if dela != agora {
            format!(
                "{nota} e' de {}, e a configuracao esta em {}: volte ao ambiente dela para corrigi-la",
                nome_do_ambiente(dela),
                nome_do_ambiente(agora)
            )
        } else if r.corrigivel() {
            format!("o pedido nao e' o da correcao: {nota} tem de ir com o numero e a serie dela")
        } else {
            format!(
                "{nota} nao espera mais correcao (situacao {}): nada foi enviado",
                r.situacao.texto()
            )
        },
    ))
}

fn mesma_data(a: Option<&Value>, b: &Value) -> bool {
    let instante = |v: &Value| {
        v.as_str()
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t.trim()).ok())
    };
    a.and_then(instante).is_some_and(|x| instante(b) == Some(x))
}
