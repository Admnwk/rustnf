// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O evento que a SEFAZ registrou e a pasta nao tem: a resposta do envio se perdeu, ou ele saiu de outro programa. A pasta
//! numera a carta e o comprovante; sem saber dele, o seguinte repete a sequencia e cai na rejeicao 573 para sempre.

use rustnf::nfe::sefaz::evento::CARTA_CORRECAO;
use rustnf::nfe::sefaz::resposta::ler_consulta;
use rustnf::nfe::sefaz::resposta_evento::{eventos_da_consulta, ProcEvento};
use rustnf::nfe::sefaz::{DesfechoEvento, ResultadoEvento, Transporte};

use super::eventos::local;
use super::Contexto;
use crate::notas::nfe::{EventoGuardado, NotasNfe};
use crate::notas::ErroNotas;

/// Os eventos que a pasta acompanha: cancelamento, carta de correcao, e o comprovante e o insucesso de entrega com os
/// cancelamentos deles. O EPEC tem caminho proprio (a retomada).
const DA_PASTA: [&str; 6] = [
    "110111",
    CARTA_CORRECAO,
    "110130",
    "110131",
    "110192",
    "110193",
];

/// O evento anterior, do mesmo tipo e da mesma sequencia, que a SEFAZ ja tinha quando este pedido chegou.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Anterior {
    /// A consulta o mostrou. O pedido de agora NAO foi registrado.
    Mostrado {
        /// A sequencia dele.
        sequencia: u32,
        /// O texto, se e' carta de correcao e deu para ler.
        texto: Option<String>,
        /// Ele foi guardado na pasta de notas.
        guardado: bool,
    },
    /// A SEFAZ diz que ele existe e a consulta nao o mostra. A carta de agora saiu com a sequencia seguinte e o substitui.
    Escondido {
        /// A sequencia dele.
        sequencia: u32,
    },
}

impl Anterior {
    /// O aviso do pedido que foi registrado assim mesmo; `None` quando a frase do resultado ja diz tudo.
    #[must_use]
    pub fn aviso(&self) -> Option<String> {
        match self {
            Self::Mostrado { .. } => None,
            Self::Escondido { sequencia } => Some(format!(
                "a SEFAZ ja tinha a carta de sequencia {sequencia} desta nota, que a consulta nao mostra: vale a de agora, que a \
                 substitui; confira se o texto leva todas as correcoes"
            )),
        }
    }
}

/// O registro que vale para a nota: 135 em todos, 155 (fora do prazo) so' no cancelamento.
fn vale(e: &ProcEvento, chave: &str) -> bool {
    e.chave == chave
        && DA_PASTA.contains(&e.tp_evento.as_str())
        && (e.registro.cstat == "135" || (e.registro.cstat == "155" && e.tp_evento == "110111"))
}

fn eventos(ret_consulta: &str) -> Vec<ProcEvento> {
    // CALADO-OK: sem resposta da consulta nao ha evento a ler, e a tela ja diz que ela nao respondeu
    eventos_da_consulta(ret_consulta).unwrap_or_default()
}

/// Guarda na pasta os eventos registrados que a consulta mostra e a pasta nao tem. O que ja esta la' nao se troca.
pub(super) fn guardar_os_da_consulta(
    notas: &NotasNfe,
    chave: &str,
    ret_consulta: &str,
) -> Result<Vec<EventoGuardado>, ErroNotas> {
    let achados = eventos(ret_consulta);
    if achados.is_empty() {
        return Ok(Vec::new());
    }
    let ja_tem = notas.registro(chave)?.eventos;
    let mut novos = Vec::new();
    for e in achados.iter().filter(|e| vale(e, chave)) {
        let Some(sequencia) = e.seq else { continue };
        if ja_tem
            .iter()
            .any(|g| g.tipo == e.tp_evento && g.sequencia == sequencia)
        {
            continue;
        }
        let evento = EventoGuardado {
            tipo: e.tp_evento.clone(),
            sequencia,
            protocolo: e.registro.protocolo.clone(),
        };
        let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>{}", e.cru);
        notas.guardar_evento(chave, &evento, &xml, "")?;
        novos.push(evento);
    }
    Ok(novos)
}

/// A SEFAZ disse que a sequencia deste pedido esta usada, e a consulta da nota respondeu sem mostrar por quem.
pub(super) fn escondido(r: &ResultadoEvento) -> bool {
    r.ja_registrado
        && r.desfecho == DesfechoEvento::SemResposta
        && ler_consulta(&r.xml_retorno).is_ok_and(|c| matches!(c.cab.cstat.as_str(), "100" | "150"))
        && !eventos(&r.xml_retorno).iter().any(|e| do_pedido(e, r))
}

fn do_pedido(e: &ProcEvento, r: &ResultadoEvento) -> bool {
    vale(e, &r.chave) && e.tp_evento == r.tp_evento && e.seq == Some(r.seq)
}

/// Se quem ocupa a sequencia deste pedido e' um evento que a pasta nao conhecia, guarda-o e troca a frase do resultado: o que
/// a SEFAZ ja tinha, e o que fazer. A nota de fora da pasta fica com a frase da biblioteca (a sequencia e' de quem pede).
pub(super) fn resolver<T: Transporte>(
    ctx: &Contexto<'_, T>,
    r: &mut ResultadoEvento,
) -> Option<Anterior> {
    let ocupada = match &r.desfecho {
        DesfechoEvento::Rejeitado { cstat, .. } => cstat == "573",
        DesfechoEvento::SemResposta => true,
        _ => false,
    };
    if !ocupada {
        return None;
    }
    let notas = ctx.notas.filter(|_| local(ctx, &r.chave).is_some())?;
    let anterior = eventos(&r.xml_retorno)
        .into_iter()
        .find(|e| do_pedido(e, r))?;
    let guardado = guardar_os_da_consulta(notas, &r.chave, &r.xml_retorno).is_ok();
    let texto = anterior.correcao();
    let na_pasta = if guardado {
        "Ela agora esta na pasta de notas"
    } else {
        "A pasta de notas nao pode ser atualizada: libere a gravacao nela e consulte a nota antes de pedir de novo"
    };
    let (motivo, frase) = if r.tp_evento == CARTA_CORRECAO {
        let qual = texto
            .as_ref()
            .map_or_else(String::new, |t| format!(": \"{t}\""));
        let motivo = format!(
            "a SEFAZ ja tinha a carta de sequencia {} desta nota, de um envio sem resposta{qual}",
            r.seq
        );
        let frase = format!(
            "A carta de agora NAO foi registrada: {motivo}. {na_pasta}. A carta nova substitui a anterior: junte no texto todas as \
             correcoes que ainda valem e peca de novo."
        );
        (motivo, frase)
    } else {
        let motivo = format!(
            "a SEFAZ ja tinha este registro (sequencia {}), de um envio sem resposta",
            r.seq
        );
        let o_que_fazer = if matches!(r.tp_evento.as_str(), "110131" | "110193") {
            "O cancelamento anterior vale: nao ha o que pedir de novo."
        } else {
            "O anterior vale; para registrar outro, cancele-o antes."
        };
        let frase = format!(
            "O pedido de agora NAO foi registrado: {motivo}. {}. {o_que_fazer}",
            na_pasta.replacen("Ela agora", "Ele agora", 1)
        );
        (motivo, frase)
    };
    r.desfecho = DesfechoEvento::Rejeitado {
        cstat: "573".into(),
        motivo,
    };
    r.frase = frase;
    Some(Anterior::Mostrado {
        sequencia: r.seq,
        texto,
        guardado,
    })
}
