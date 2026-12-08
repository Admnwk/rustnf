// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O guia da emissao sobre a biblioteca: a orientacao de um retorno da SEFAZ e a previsao do que muda para um
//! pedido nos proximos dias, em JSON para a CLI, o HTTP e o MCP. Nada aqui usa a rede nem grava.

use rustnf::nfe::montagem::{self, Mudanca, Recusa};
use rustnf::nfe::orientacao::Orientacao;
use rustnf::nfe::vigencias::Ambiente;
use serde_json::{json, Value};

use super::pedido::completar_e_ler;
use crate::config::Config;
use crate::erro::Erro;
use crate::notas::nfe::NotasNfe;

/// Janela padrao da previsao, em dias.
pub const DIAS_PADRAO: u32 = 60;
/// Janela maxima da previsao, em dias (o calendario das NT raramente vai alem de um ano).
pub const DIAS_MAXIMO: u32 = 400;

/// `producao` ou `homologacao`.
#[must_use]
pub fn nome_do_ambiente(a: Ambiente) -> &'static str {
    match a {
        Ambiente::Producao => "producao",
        Ambiente::Homologacao => "homologacao",
    }
}

/// A orientacao em JSON: `cstat`, `mensagem`, `o_que_houve`, `o_que_fazer`, `passo`, `campo`, `item`, `regra`,
/// `especifica`.
#[must_use]
pub fn orientacao_json(o: &Orientacao) -> Value {
    json!({
        "cstat": o.cstat,
        "mensagem": o.mensagem,
        "o_que_houve": o.o_que_houve,
        "o_que_fazer": o.o_que_fazer,
        "passo": o.passo.nome(),
        "campo": o.campo,
        "item": o.item,
        "regra": o.regra,
        "especifica": o.especifica,
    })
}

fn recusa_json(r: &Recusa) -> Value {
    json!({"cstat": r.cstat, "texto": r.texto})
}

/// A previsao em JSON: uma entrada por dia de mudanca e ambiente, com `dia`, `ambiente`, `regras` (chave, NT e o que
/// muda), `virada_do_ano`, `afeta`, `novas` e `resolvidas` (as recusas que a nota ganha e perde nesse dia) e `parcial`
/// (a conferencia da vespera ou a do dia parou antes do fim: nada sai como resolvido no dia que parou).
#[must_use]
pub fn previsao_json(mudancas: &[Mudanca]) -> Value {
    Value::Array(
        mudancas
            .iter()
            .map(|m| {
                json!({
                    "dia": m.dia.to_string(),
                    "ambiente": nome_do_ambiente(m.ambiente),
                    "regras": m.regras.iter().map(|v| json!({
                        "chave": v.chave,
                        "nt": v.nt,
                        "descricao": v.descricao,
                    })).collect::<Vec<_>>(),
                    "virada_do_ano": m.virada_do_ano,
                    "afeta": m.afeta(),
                    "novas": m.novas.iter().map(recusa_json).collect::<Vec<_>>(),
                    "resolvidas": m.resolvidas.iter().map(recusa_json).collect::<Vec<_>>(),
                    "parcial": m.parcial,
                })
            })
            .collect(),
    )
}

/// O que muda para o pedido de hoje (o dia da emissao da nota) ate `dias` depois. O pedido se completa com a
/// configuracao como na conferencia, mas a nota recusada hoje tambem tem previsao (a recusa de hoje aparece nas
/// duas pontas de cada data e nao conta como mudanca).
///
/// # Errors
///
/// [`Erro::Uso`] com `dias` acima de [`DIAS_MAXIMO`]; [`Erro::Entrada`] e [`Erro::Uso`] do pedido que nem se completa ou se le.
pub fn previsao_do_pedido(
    config: &Config,
    notas: Option<&NotasNfe>,
    pedido: Value,
    estrito: bool,
    dias: u32,
) -> Result<Vec<Mudanca>, Erro> {
    if dias > DIAS_MAXIMO {
        return Err(Erro::Uso(format!(
            "previsao de {dias} dias: o maximo e' {DIAS_MAXIMO}"
        )));
    }
    let p = completar_e_ler(config, notas, pedido, chrono::Utc::now(), estrito, false)?;
    let hoje = p.nota.emissao.date_naive();
    Ok(montagem::previsao(&p.nota, hoje, dias))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_json_da_previsao_diz_quando_a_conferencia_parou() {
        let m = |parcial| Mudanca {
            dia: chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap(),
            ambiente: Ambiente::Producao,
            regras: Vec::new(),
            virada_do_ano: false,
            novas: vec![Recusa {
                cstat: "1289".into(),
                texto: "x".into(),
            }],
            resolvidas: Vec::new(),
            parcial,
        };
        let v = previsao_json(&[m(true), m(false)]);
        assert_eq!(
            (&v[0]["parcial"], &v[1]["parcial"]),
            (&json!(true), &json!(false))
        );
    }
}
