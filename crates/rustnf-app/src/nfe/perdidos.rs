// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O evento que a SEFAZ registrou e a pasta nao tem: a resposta do envio se perdeu, ou ele saiu de outro programa. A pasta
//! numera a carta e o comprovante; sem saber dele, o seguinte repete a sequencia e cai na rejeicao 573 para sempre.

use rustnf::nfe::sefaz::evento::{CARTA_CORRECAO, MAX_SEQ_CARTA, MAX_SEQ_ENTREGA};
use rustnf::nfe::sefaz::resposta::ler_consulta;
use rustnf::nfe::sefaz::resposta_evento::{eventos_legiveis, ProcEvento};
use rustnf::nfe::sefaz::{DesfechoEvento, ResultadoEvento, Transporte};

use super::eventos::local;
use super::Contexto;
use crate::notas::nfe::{EventoGuardado, NotasNfe};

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

/// Quantas sequencias seguidas um pedido tenta quando a SEFAZ as diz usadas (573): cada uma sao duas chamadas, e o excesso
/// delas bloqueia o CNPJ (656).
pub(super) const SEQUENCIAS_TENTADAS: u32 = 5;

/// O evento anterior, do mesmo tipo e da mesma sequencia, que a SEFAZ ja tinha quando este pedido chegou.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Anterior {
    /// A consulta o mostrou, com outro conteudo. O pedido de agora NAO foi registrado.
    Mostrado {
        /// A sequencia dele.
        sequencia: u32,
        /// O texto, se e' carta de correcao.
        texto: Option<String>,
        /// Ele foi guardado na pasta de notas.
        guardado: bool,
        /// O comprovante (ou o insucesso) ja foi cancelado: nao vale mais.
        cancelado: bool,
    },
    /// A consulta o mostrou sem o conteudo: ele pode ser o pedido de agora.
    SemConteudo {
        /// A sequencia dele.
        sequencia: u32,
        /// Ele foi guardado na pasta de notas.
        guardado: bool,
    },
    /// A SEFAZ diz que ele existe e a consulta nao o mostra. A carta de agora saiu com a sequencia seguinte e o substitui.
    Escondido {
        /// A sequencia dele.
        sequencia: u32,
    },
    /// Ha' tantos assim que a carta parou de tentar: nada mais foi enviado.
    Limite {
        /// A ultima sequencia tentada.
        sequencia: u32,
    },
}

impl Anterior {
    /// O aviso do pedido que foi registrado assim mesmo; `None` quando a frase do resultado ja diz tudo.
    #[must_use]
    pub fn aviso(&self) -> Option<String> {
        match self {
            Self::Mostrado { .. } | Self::SemConteudo { .. } | Self::Limite { .. } => None,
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

/// Os eventos da nota que a pasta acompanha, e se algum evento da resposta nao se leu.
fn eventos(ret_consulta: &str, chave: &str) -> (Vec<ProcEvento>, bool) {
    // CALADO-OK: sem resposta da consulta nao ha evento a ler, e a tela ja diz que ela nao respondeu
    let (mut v, ilegiveis) = eventos_legiveis(ret_consulta).unwrap_or_default();
    v.retain(|e| vale(e, chave) && e.seq.is_some());
    (v, ilegiveis > 0)
}

/// O tipo do evento que este cancela, nos de entrega.
fn cancela(tipo: &str) -> Option<&'static str> {
    match tipo {
        "110131" => Some("110130"),
        "110193" => Some("110192"),
        _ => None,
    }
}

/// O evento da consulta como a pasta o anota. O cancelamento da entrega leva a sequencia do evento que cancela: e' por ela que
/// a pasta sabe qual deixou de valer, e outro programa pode te-lo numerado de outro jeito. Quem decide e' o `nProtEvento`;
/// `None` se ele nao e' de nenhum evento conhecido, porque a sequencia dele daria por cancelado o evento errado.
fn como_na_pasta(
    e: &ProcEvento,
    achados: &[ProcEvento],
    ja_tem: &[EventoGuardado],
) -> Option<EventoGuardado> {
    let sequencia = match cancela(&e.tp_evento) {
        None => e.seq?,
        Some(original) => {
            let p = e.protocolo_cancelado()?;
            let na_consulta = achados
                .iter()
                .find(|o| o.tp_evento == original && o.registro.protocolo == p)
                .and_then(|o| o.seq);
            let na_pasta = || {
                ja_tem
                    .iter()
                    .find(|o| o.tipo == original && o.protocolo == p)
                    .map(|o| o.sequencia)
            };
            na_consulta.or_else(na_pasta)?
        }
    };
    Some(EventoGuardado {
        tipo: e.tp_evento.clone(),
        sequencia,
        protocolo: e.registro.protocolo.clone(),
    })
}

/// O que a consulta trouxe para a pasta.
#[derive(Debug, Default)]
pub(super) struct Trazidos {
    /// Os eventos guardados agora.
    pub guardados: Vec<EventoGuardado>,
    /// Todos os que a SEFAZ mostrou, como a pasta os anota, gravados ou nao.
    vistos: Vec<EventoGuardado>,
    /// Algum ficou de fora: nao se leu, nao diz que evento cancela, ou a pasta nao gravou.
    pub faltou: bool,
}

impl Trazidos {
    /// A maior sequencia das cartas de correcao que a SEFAZ mostrou; zero se nenhuma.
    pub(super) fn ultima_carta(&self) -> u32 {
        self.vistos
            .iter()
            .filter(|e| e.tipo == CARTA_CORRECAO)
            .fold(0, |ultima, e| ultima.max(e.sequencia))
    }
}

/// Guarda na pasta os eventos registrados que a consulta mostra e a pasta nao tem. O que ja esta la' nao se troca. A falha
/// de gravacao nao vira erro: a resposta da SEFAZ vale assim mesmo, e quem chama diz que a pasta ficou sem o evento.
pub(super) fn guardar_os_da_consulta(
    notas: &NotasNfe,
    chave: &str,
    ret_consulta: &str,
) -> Trazidos {
    let mut t = Trazidos::default();
    let (achados, ilegivel) = eventos(ret_consulta, chave);
    t.faltou = ilegivel;
    if achados.is_empty() {
        return t;
    }
    let Ok(nota) = notas.registro(chave) else {
        t.faltou = true;
        return t;
    };
    for e in &achados {
        let Some(evento) = como_na_pasta(e, &achados, &nota.eventos) else {
            // o que a pasta ja guardou, com outra leitura do original, nao falta
            t.faltou |= !nota
                .eventos
                .iter()
                .any(|g| g.tipo == e.tp_evento && g.protocolo == e.registro.protocolo);
            continue;
        };
        t.vistos.push(evento.clone());
        if tem(&nota.eventos, &evento.tipo, evento.sequencia) {
            continue;
        }
        let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>{}", e.cru);
        match notas.guardar_evento(chave, &evento, &xml, "") {
            Ok(()) => t.guardados.push(evento),
            Err(_) => t.faltou = true,
        }
    }
    t
}

fn tem(eventos: &[EventoGuardado], tipo: &str, sequencia: u32) -> bool {
    eventos
        .iter()
        .any(|g| g.tipo == tipo && g.sequencia == sequencia)
}

fn do_pedido(r: &ResultadoEvento) -> Option<ProcEvento> {
    eventos(&r.xml_retorno, &r.chave)
        .0
        .into_iter()
        .find(|e| e.tp_evento == r.tp_evento && e.seq == Some(r.seq))
}

/// A SEFAZ disse que a sequencia deste pedido esta usada, e a consulta da nota respondeu sem mostrar por quem.
pub(super) fn escondido(r: &ResultadoEvento) -> bool {
    r.ja_registrado
        && r.desfecho == DesfechoEvento::SemResposta
        && ler_consulta(&r.xml_retorno).is_ok_and(|c| matches!(c.cab.cstat.as_str(), "100" | "150"))
        && do_pedido(r).is_none()
}

/// A sequencia do cancelamento, ja registrado, do evento de `protocolo`, quando a SEFAZ recusou (573) este pedido. Pode ser a
/// mesma sequencia do pedido: outro programa cancelou o mesmo evento, e so' o resto do conteudo difere.
pub(super) fn ja_cancelado(r: &ResultadoEvento, protocolo: &str) -> Option<u32> {
    if !matches!(&r.desfecho, DesfechoEvento::Rejeitado { cstat, .. } if cstat == "573") {
        return None;
    }
    eventos(&r.xml_retorno, &r.chave)
        .0
        .iter()
        .find(|e| {
            e.tp_evento == r.tp_evento && e.protocolo_cancelado().as_deref() == Some(protocolo)
        })
        .and_then(|e| e.seq)
}

/// A sequencia deste cancelamento de entrega e' do cancelamento de OUTRO evento (o `nProtEvento` nao e' `protocolo`): o deste
/// nao existe, e sai com a seguinte.
pub(super) fn cancela_outro(r: &ResultadoEvento, protocolo: &str) -> bool {
    matches!(&r.desfecho, DesfechoEvento::Rejeitado { cstat, .. } if cstat == "573")
        && do_pedido(r)
            .and_then(|e| e.protocolo_cancelado())
            .is_some_and(|p| p != protocolo)
}

/// A carta parou de tentar na sequencia `r.seq`, ainda usada por outra que a consulta nao mostra: a frase diz como seguir.
pub(super) fn no_limite(r: &mut ResultadoEvento) -> Anterior {
    r.frase = format!(
        "A SEFAZ diz que as sequencias ate a {} ja tem carta de correcao desta nota, e a consulta nao as mostra: a carta de agora \
         NAO foi registrada. {}",
        r.seq,
        como_seguir(r.seq, MAX_SEQ_CARTA)
    );
    Anterior::Limite { sequencia: r.seq }
}

/// O cancelamento deste evento ja estava registrado, com a sequencia `feito`. A frase vale tambem para a nota que nao esta na
/// pasta; para a que esta, `resolver` a troca pela que fala da pasta.
pub(super) fn cancelamento_ja_feito(r: &mut ResultadoEvento, feito: u32) {
    let motivo = format!(
        "o cancelamento deste evento ja estava registrado, com a sequencia {feito}, de um envio anterior. O cancelamento anterior \
         vale: nao ha o que pedir de novo."
    );
    r.seq = feito;
    r.frase = format!("O pedido de agora NAO foi registrado: {motivo}");
    r.desfecho = DesfechoEvento::Rejeitado {
        cstat: "573".into(),
        motivo,
    };
}

/// O cancelamento da entrega parou de tentar: as sequencias sao de cancelamentos de outros eventos.
pub(super) fn cancelamento_no_limite(r: &mut ResultadoEvento) {
    let motivo = format!(
        "as sequencias ate a {} sao de cancelamentos de outros eventos desta nota: o de agora NAO foi registrado. {}",
        r.seq,
        como_seguir(r.seq, MAX_SEQ_ENTREGA)
    );
    r.frase = format!("Cancelamento da entrega recusado (573): {motivo}");
    r.desfecho = DesfechoEvento::Rejeitado {
        cstat: "573".into(),
        motivo,
    };
}

fn como_seguir(ultima: u32, maior: u32) -> String {
    if ultima >= maior {
        format!("O tipo de evento admite {maior} por nota: nao ha outra sequencia.")
    } else {
        "Consulte a nota mais tarde ou peca de novo informando a sequencia.".into()
    }
}

/// Se quem ocupa a sequencia deste pedido e' um evento que a pasta nao conhecia, guarda-o e troca a frase do resultado: o que
/// a SEFAZ ja tinha, e o que fazer. A nota de fora da pasta e o evento que ela ja tinha ficam com a frase da biblioteca (a
/// sequencia foi escolhida por quem pediu). `seq_na_pasta` e' a sequencia com que a pasta anota este evento.
pub(super) fn resolver<T: Transporte>(
    ctx: &Contexto<'_, T>,
    r: &mut ResultadoEvento,
    seq_na_pasta: u32,
) -> Option<Anterior> {
    let outro_conteudo =
        matches!(&r.desfecho, DesfechoEvento::Rejeitado { cstat, .. } if cstat == "573");
    if !outro_conteudo && r.desfecho != DesfechoEvento::SemResposta {
        return None;
    }
    // CALADO-OK: sem ler a pasta nao ha com que comparar, e fica a frase da biblioteca, que diz o que a SEFAZ respondeu
    let antes = local(ctx, &r.chave).ok().flatten()?;
    let notas = ctx.notas?;
    let evento = do_pedido(r)?;
    if tem(&antes.eventos, &r.tp_evento, seq_na_pasta) {
        return None;
    }
    let trazidos = guardar_os_da_consulta(notas, &r.chave, &r.xml_retorno);
    let ha = |tipo: &str| {
        tem(&trazidos.vistos, tipo, seq_na_pasta) || tem(&antes.eventos, tipo, seq_na_pasta)
    };
    if !ha(&r.tp_evento) {
        // a sequencia e' do cancelamento de OUTRO evento de entrega: o deste nao existe, e vale a frase da biblioteca
        return None;
    }
    let guardado = !trazidos.faltou;
    let na_pasta = if guardado {
        "O que a SEFAZ tem agora esta na pasta de notas."
    } else {
        "A pasta de notas nao guardou tudo o que a SEFAZ tem, porque algum evento nao se leu ou porque ela nao aceita gravacao: consulte a nota antes de pedir de novo."
    };
    if !outro_conteudo {
        r.frase = format!(
            "Sem resposta da SEFAZ. A consulta mostra um registro igual a este (sequencia {}), sem o conteudo: ele PODE ser o \
             pedido de agora. {na_pasta} Confira na SEFAZ antes de pedir de novo.",
            r.seq
        );
        return Some(Anterior::SemConteudo {
            sequencia: r.seq,
            guardado,
        });
    }
    let texto = evento.correcao();
    let cancelado = [("110130", "110131"), ("110192", "110193")]
        .iter()
        .any(|(tipo, cancelamento)| *tipo == r.tp_evento && ha(cancelamento));
    let (motivo, o_que_fazer) = if r.tp_evento == CARTA_CORRECAO {
        let qual = texto
            .as_ref()
            .map_or_else(String::new, |t| format!(": \"{t}\""));
        (
            format!(
                "a SEFAZ ja tinha a carta de sequencia {} desta nota, de um envio anterior{qual}",
                r.seq
            ),
            "A carta nova substitui a anterior: junte no texto todas as correcoes que ainda valem e peca de novo.",
        )
    } else {
        (
            format!(
                "a SEFAZ ja tinha este registro (sequencia {}), de um envio anterior",
                r.seq
            ),
            if cancela(&r.tp_evento).is_some() {
                "O cancelamento anterior vale: nao ha o que pedir de novo."
            } else if cancelado {
                "O anterior ja foi cancelado: peca de novo."
            } else {
                "O anterior vale; para registrar outro, cancele-o antes."
            },
        )
    };
    r.frase = format!("O pedido de agora NAO foi registrado: {motivo}. {na_pasta} {o_que_fazer}");
    r.desfecho = DesfechoEvento::Rejeitado {
        cstat: "573".into(),
        motivo,
    };
    Some(Anterior::Mostrado {
        sequencia: r.seq,
        texto,
        guardado,
        cancelado,
    })
}
