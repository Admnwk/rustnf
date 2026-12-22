// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O guia da emissao sobre a biblioteca: a orientacao de um retorno da SEFAZ e a previsao do que muda para um
//! pedido nos proximos dias, em JSON para a CLI, o HTTP e o MCP. Nada aqui usa a rede nem grava.

use chrono::NaiveDate;
use rustnf::ncm;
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
/// muda), `virada_do_ano`, `inicio_da_cobranca` (do IBS/CBS), `afeta`, `novas` e `resolvidas` (as recusas que a nota ganha e perde nesse dia) e `parcial`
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
                    "inicio_da_cobranca": m.inicio_da_cobranca,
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
    Ok(montagem::previsao_do_pedido(&p.pedido, hoje, dias)?)
}

/// A orientacao de um `cStat` (`539`, `0539`...) com o `xMotivo` que veio junto (dele sai o item); `None` se o
/// `cStat` nao tem algarismo.
#[must_use]
pub fn orientar_cstat(cstat: &str, motivo: &str) -> Option<Orientacao> {
    let cod = rustnf::nfe::cstat::normalizar(cstat);
    (!cod.is_empty()).then(|| rustnf::nfe::orientacao::orientar(&cod, motivo))
}

/// A orientacao de um `cStat` em JSON ([`orientacao_json`]), para a API HTTP e o MCP.
///
/// # Errors
///
/// [`Erro::Entrada`] se o `cStat` nao tem algarismo.
pub fn explicar_json(cstat: &str, motivo: &str) -> Result<Value, Erro> {
    orientar_cstat(cstat, motivo)
        .map(|o| orientacao_json(&o))
        .ok_or_else(|| Erro::Entrada(format!("cstat sem algarismos: {cstat:?}")))
}

/// No maximo quantos NCM a busca devolve pela API HTTP e pelo MCP (a linha de comando nao tem teto).
pub const NCM_LIMITE_MAXIMO: usize = 500;

/// Hoje no dia de Brasilia: o dia em que o NCM deve valer quando o pedido nao diz.
#[must_use]
pub fn hoje_em_brasilia() -> NaiveDate {
    chrono::Utc::now()
        .with_timezone(&rustnf::nfse::base::brasilia())
        .date_naive()
}

/// O texto e' um codigo de NCM (so' algarismos, pontos e espacos; 8 algarismos, ou 2 do capitulo)? Entao o `ncm`
/// confere o codigo; senao, procura pela descricao (`2203` procura os NCM que comecam assim).
#[must_use]
pub fn ncm_e_codigo(texto: &str) -> bool {
    let so_codigo = texto
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c.is_whitespace());
    let digitos = texto.chars().filter(char::is_ascii_digit).count();
    so_codigo && (digitos == 8 || digitos == 2)
}

/// O que a LC 214 diz do NCM de 8 digitos `ncm` na NF-e em `data`: cada item dos anexos que o cita (`anexo`, `item`,
/// `titulo` do anexo, `texto` do item como esta na lei) com as `cClassTrib` do anexo validas (`codigo`, `nome`). E'
/// SUGESTAO: o texto traz condicoes que o codigo nao decide, e a pessoa escolhe.
#[must_use]
pub fn lc214_json(ncm: &str, data: NaiveDate) -> Value {
    let dia = data.to_string();
    Value::Array(
        rustnf::reforma::anexos::sugestoes(ncm, "nfe", Some(&dia))
            .into_iter()
            .map(|s| {
                json!({
                    "anexo": s.anexo.romano,
                    "item": s.item.item,
                    "titulo": s.anexo.titulo,
                    "texto": s.item.texto,
                    "cclass_trib": s.classificacoes.iter().map(|c| json!({
                        "codigo": c.codigo,
                        "nome": c.nome,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

/// O NCM em JSON, o mesmo na linha de comando (`--json`), na API HTTP e no MCP. Codigo ([`ncm_e_codigo`]): `ncm`,
/// `situacao`, `aceito`, `frase`, `descricao`, `data`, `tabela` e `lc214` ([`lc214_json`], a classificacao sugerida pelos
/// anexos da LC 214; vazio quando a lei nao cita o NCM). Busca: `busca`, `data`, `tabela`, `total`, `cortada` e
/// `ncm` (cada um com `ncm`, `formatado` e `descricao` com a arvore). Nunca escolhe: mostra todos ate' o `limite`.
#[must_use]
pub fn ncm_json(texto: &str, data: NaiveDate, limite: usize) -> Value {
    let t = ncm::tabela();
    let tabela = json!({
        "vigente_em": t.vigente_em().map(|d| d.to_string()),
        "ato": t.ato(),
    });
    if ncm_e_codigo(texto) {
        let r = t.validar(texto, data);
        return json!({
            "ncm": r.ncm,
            "situacao": r.situacao.codigo(),
            "aceito": r.ok(),
            "frase": r.situacao.frase(),
            "descricao": r.descricao,
            "data": data.to_string(),
            "tabela": tabela,
            "lc214": lc214_json(&r.ncm, data),
        });
    }
    let busca = t.buscar(texto, limite, data);
    json!({
        "busca": texto,
        "data": data.to_string(),
        "tabela": tabela,
        "total": busca.total,
        "cortada": busca.cortada(),
        "ncm": busca.ncm.iter().map(|n| json!({
            "ncm": n.codigo,
            "formatado": n.formatado(),
            "descricao": t.descricao_completa(&n.codigo, ncm::SEPARADOR),
        })).collect::<Vec<_>>(),
    })
}

/// O pedido de NCM da API HTTP e do MCP: `texto` (palavras da descricao ou o codigo), `data` (`AAAA-MM-DD`; sem ela,
/// hoje em Brasilia) e `limite` (de 1 a [`NCM_LIMITE_MAXIMO`]; sem ele, [`ncm::LIMITE_BUSCA`]).
///
/// # Errors
///
/// [`Erro::Entrada`] com o campo: texto vazio, data ilegivel ou limite fora da faixa.
pub fn ncm_do_pedido(
    texto: &str,
    data: Option<&str>,
    limite: Option<usize>,
) -> Result<Value, Erro> {
    let texto = texto.trim();
    if texto.is_empty() {
        return Err(Erro::Entrada(
            "texto: informe palavras da descricao do produto ou o codigo do NCM".into(),
        ));
    }
    let data = match data {
        None => hoje_em_brasilia(),
        Some(d) => NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d")
            .map_err(|_| Erro::Entrada(format!("data: use AAAA-MM-DD ({d:?})")))?,
    };
    let limite = limite.unwrap_or(ncm::LIMITE_BUSCA);
    if limite == 0 || limite > NCM_LIMITE_MAXIMO {
        return Err(Erro::Entrada(format!(
            "limite: de 1 a {NCM_LIMITE_MAXIMO} ({limite})"
        )));
    }
    Ok(ncm_json(texto, data, limite))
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
            inicio_da_cobranca: false,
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
