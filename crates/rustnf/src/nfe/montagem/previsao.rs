// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Previsao de vigencia: o que muda para ESTA nota nos proximos dias, pelo calendario das Notas Tecnicas
//! ([`vigencias`]), pela virada do ano (aliquotas e regras da Reforma Tributaria que mudam por ano) e pelo inicio da
//! cobranca do IBS/CBS ([`crate::reforma::calendario`]), o da nota.
//!
//! Para cada dia em que uma regra passa a valer no ambiente da nota (e em producao, quando a nota e' de homologacao), a
//! nota e' conferida como se fosse emitida na vespera e no proprio dia, com o mesmo pedido; a diferenca entre as duas
//! listas e' o que a mudanca daquele dia faz com ela. Comparar com a vespera (e nao com hoje) separa a mudanca do
//! calendario das regras que dependem da distancia entre datas (vencimento, saida, previsao de entrega).
//!
//! Limite: a conferencia para antes do fim quando a montagem recusa a nota (as regras do total, do grupo BB e do
//! pagamento vem depois dela) e quando a NFC-e de varejo ja' tem recusa (as do resto nao sao conferidas). O dia em que
//! a conferencia parou sai como [`Mudanca::parcial`] e nele nada e' dado como resolvido: a recusa da vespera pode so'
//! ter ficado sem conferir. Numa nota que ja' e' recusada hoje, corrija a nota primeiro.
//!
//! O IBS/CBS do item se calcula na leitura do pedido. [`previsao_do_pedido`] rele o pedido em cada data, com as aliquotas
//! dela; [`previsao`], que so' tem a [`Nota`] ja' lida, confere todas as datas com o IBS/CBS e o
//! Imposto Seletivo do dia em que ela foi lida.

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate};

use serde_json::{json, Value};

use super::formato::{na_uf, Res};
use super::json::nota_de_json;
use super::modelo::Nota;
use super::regras::conferir;
use super::uf_nota;
use super::vigencias::{self, Ambiente, Vigencia};
use crate::reforma::calendario::com_inicio_fixo_em;
use crate::reforma::data_iso;

/// Uma recusa da conferencia, separada em codigo e texto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recusa {
    /// `cStat` da rejeicao que a SEFAZ devolveria; vazio quando a conferencia nao da codigo.
    pub cstat: String,
    /// O texto da recusa.
    pub texto: String,
}

impl Recusa {
    /// `"<cStat>-Rejeicao: <texto>"` vira codigo e texto; o resto (`"entrada: ..."`) fica sem codigo.
    fn de_linha(linha: &str) -> Self {
        if let Some((cod, resto)) = linha.split_once("-Rejeicao: ") {
            if !cod.is_empty() && cod.bytes().all(|b| b.is_ascii_digit()) {
                return Self {
                    cstat: cod.to_string(),
                    texto: resto.trim().to_string(),
                };
            }
        }
        Self {
            cstat: String::new(),
            texto: linha
                .strip_prefix("entrada: ")
                .unwrap_or(linha)
                .trim()
                .to_string(),
        }
    }
}

/// O que acontece com a nota num dia de mudanca.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mudanca {
    /// O dia em que a mudanca vale.
    pub dia: NaiveDate,
    /// O ambiente em que ela vale nesse dia.
    pub ambiente: Ambiente,
    /// As linhas do calendario que comecam nesse dia, nesse ambiente.
    pub regras: Vec<&'static Vigencia>,
    /// O dia e' 1o de janeiro: aliquotas e regras da Reforma que mudam por ano.
    pub virada_do_ano: bool,
    /// O dia e' o do inicio da cobranca do IBS/CBS da nota ([`Nota::inicio_cobranca`]).
    pub inicio_da_cobranca: bool,
    /// Recusas que a nota passa a ter nesse dia (na vespera ela nao as tinha).
    pub novas: Vec<Recusa>,
    /// Recusas que a nota deixa de ter nesse dia. Vazia no dia em que a conferencia parou antes do fim.
    pub resolvidas: Vec<Recusa>,
    /// A conferencia da vespera ou a do dia parou antes do fim (recusa da montagem ou da NFC-e de varejo): as regras
    /// que viriam depois nao foram conferidas. Uma recusa "nova" pode ja' existir na vespera, so' que sem ter sido
    /// conferida, e nada sai como resolvido no dia que parou.
    pub parcial: bool,
}

impl Mudanca {
    /// A mudanca afeta a nota (ganha ou perde recusa).
    #[must_use]
    pub fn afeta(&self) -> bool {
        !self.novas.is_empty() || !self.resolvidas.is_empty()
    }
}

/// As recusas da nota, sem repetir, e se a conferencia parou antes do fim: a montagem para na primeira recusa
/// (`"entrada: ..."` na conferencia, que sai com o codigo dela) e o `conferir` nao passa das regras da NFC-e de varejo
/// quando alguma recusa; em ambos as regras que viriam depois nao foram conferidas.
fn recusas(n: &Nota) -> (Vec<Recusa>, bool) {
    let mut v: Vec<Recusa> = Vec::new();
    let mut parou = !super::nfce::regras(n).is_empty();
    let linhas = conferir(n);
    let da_montagem = || {
        super::montar_interno(n, false).err().map(|e| Recusa {
            cstat: e.regra,
            texto: e.mensagem,
        })
    };
    for l in &linhas {
        let r = match l.strip_prefix("entrada: ") {
            Some(_) => {
                parou = true;
                da_montagem().unwrap_or_else(|| Recusa::de_linha(l))
            }
            None => Recusa::de_linha(l),
        };
        if !v.contains(&r) {
            v.push(r);
        }
    }
    (v, parou)
}

/// A mesma recusa na vespera e no dia? O texto que cita o dia conferido muda de um para o outro sem que a recusa mude.
fn mesma(antes: &Recusa, depois: &Recusa, dia: NaiveDate) -> bool {
    let sem = |texto: &str, d: Option<NaiveDate>| {
        d.map_or_else(
            || texto.to_string(),
            |d| {
                texto
                    .replace(&d.to_string(), "o dia")
                    .replace(&d.format("%d/%m/%Y").to_string(), "o dia")
            },
        )
    };
    antes == depois
        || (antes.cstat == depois.cstat
            && sem(&antes.texto, dia.pred_opt()) == sem(&depois.texto, Some(dia)))
}

/// A mudanca de um dia, das recusas da vespera e do dia: nova e' a do dia que a vespera nao tinha; resolvida, a da
/// vespera que o dia nao tem, so' quando a conferencia do dia chegou ao fim.
fn mudanca(
    dia: NaiveDate,
    ambiente: Ambiente,
    regras: Vec<&'static Vigencia>,
    (antes, parou_antes): (Vec<Recusa>, bool),
    (depois, parou_depois): (Vec<Recusa>, bool),
) -> Mudanca {
    let resolvidas = if parou_depois {
        Vec::new()
    } else {
        antes
            .iter()
            .filter(|r| !depois.iter().any(|d| mesma(r, d, dia)))
            .cloned()
            .collect()
    };
    Mudanca {
        dia,
        ambiente,
        virada_do_ano: dia.month() == 1 && dia.day() == 1,
        inicio_da_cobranca: false,
        novas: depois
            .iter()
            .filter(|r| !antes.iter().any(|a| mesma(a, r, dia)))
            .cloned()
            .collect(),
        resolvidas,
        parcial: parou_antes || parou_depois,
        regras,
    }
}

/// A mesma nota com a emissao no `dia` (mesma hora, mesmo fuso da UF do emitente).
fn emitida_em(n: &Nota, dia: NaiveDate, uf: &str, tp_amb: i64) -> Nota {
    let local: DateTime<FixedOffset> = na_uf(&n.emissao, uf);
    let mut c = n.clone();
    c.emissao = local + Duration::days((dia - local.date_naive()).num_days());
    c.tp_amb = tp_amb;
    // o Imposto Seletivo do item acompanha a emissao: a conta fica a do dia em que a nota foi lida, como a do IBS/CBS
    let antes = local.date_naive().to_string();
    for s in c.itens.iter_mut().filter_map(|it| it.seletivo.as_mut()) {
        if s.data == antes {
            s.data = dia.to_string();
        }
    }
    c
}

/// Os dias de mudanca em `(hoje, ate]` no ambiente, com as linhas do calendario de cada um: os das Notas Tecnicas, os
/// 1o de janeiro e o `inicio` da cobranca do IBS/CBS.
fn dias_de_mudanca(
    ambiente: Ambiente,
    inicio: NaiveDate,
    hoje: NaiveDate,
    ate: NaiveDate,
) -> Vec<(NaiveDate, Vec<&'static Vigencia>)> {
    let mut dias: Vec<(NaiveDate, Vec<&'static Vigencia>)> = Vec::new();
    let mut por = |dia: NaiveDate, v: Option<&'static Vigencia>| {
        if dia <= hoje || dia > ate {
            return;
        }
        match dias.iter_mut().find(|(d, _)| *d == dia) {
            Some((_, l)) => l.extend(v),
            None => dias.push((dia, v.into_iter().collect())),
        }
    };
    for v in vigencias::listar() {
        por(v.inicio(ambiente), Some(v));
    }
    for ano in hoje.year() + 1..=ate.year() {
        if let Some(d) = NaiveDate::from_ymd_opt(ano, 1, 1) {
            por(d, None);
        }
    }
    por(inicio, None);
    dias.sort_by_key(|(d, _)| *d);
    dias
}

/// O que muda para a nota de `hoje` (exclusive) ate `hoje + dias` (inclusive): uma [`Mudanca`] por dia de mudanca e
/// por ambiente, na ordem das datas, inclusive as que nao afetam a nota (veja [`Mudanca::afeta`]). Nota de
/// homologacao (`tpAmb` 2) e' conferida tambem em producao, onde ela vai ser emitida de verdade. UF do emitente
/// invalida: lista vazia (a conferencia ja' acusa). O IBS/CBS dos itens fica o do dia em que a nota foi lida: com o
/// pedido na mao, use [`previsao_do_pedido`].
#[must_use]
pub fn previsao(n: &Nota, hoje: NaiveDate, dias: u32) -> Vec<Mudanca> {
    prever(n, hoje, dias, |dia, uf, tp_amb| {
        let (mut v, parou) = recusas(&emitida_em(n, dia, uf, tp_amb));
        // o item ficou com a aliquota do dia da leitura: a diferenca para a da data prevista e' desta previsao, nao da nota
        v.retain(|r| !super::regras::CSTAT_ALIQUOTA.contains(&r.cstat.as_str()));
        (v, parou)
    })
}

/// A [`previsao`] de um pedido: em cada data ele e' lido de novo, com a emissao e a data do item nesse dia, e o IBS/CBS
/// sai com as aliquotas dessa data. O pedido que nao se le nesse dia (as aliquotas informadas deixaram de ser as da lei,
/// por exemplo) entra como recusa. A `data` do item que nao e' a da emissao fica como veio.
///
/// # Errors
///
/// Os de [`nota_de_json`], na leitura do pedido como ele esta'.
pub fn previsao_do_pedido(pedido: &Value, hoje: NaiveDate, dias: u32) -> Res<Vec<Mudanca>> {
    let n = nota_de_json(pedido)?;
    Ok(com_inicio_fixo_em(n.inicio_cobranca, || {
        prever(&n, hoje, dias, |dia, uf, tp_amb| {
            match nota_de_json(&pedido_em(pedido, &n, dia, uf, tp_amb)) {
                Ok(lida) => recusas(&lida),
                Err(e) => (
                    vec![Recusa {
                        cstat: e.regra,
                        texto: e.mensagem,
                    }],
                    true,
                ),
            }
        })
    }))
}

/// A `data` do item e' o dia `iso` (`AAAA-MM-DD`), na precisao em que veio: a leitura aceita tambem so' o ano (`AAAA`) e
/// so' o mes (`AAAA-MM`).
fn mesma_data(data: &str, iso: &str) -> bool {
    let Ok(lida) = data_iso(data) else {
        return false; // a leitura do pedido recusa a data
    };
    let ate = match data.trim().matches('-').count() {
        0 => 4,
        1 => 7,
        _ => 10,
    };
    lida.get(..ate) == iso.get(..ate)
}

/// O pedido com a emissao no `dia` e no ambiente dado; a `data` do IBS/CBS do item acompanha quando era a da emissao
/// (ou o mes ou o ano dela); outra data, de outro fato gerador, fica como veio.
fn pedido_em(pedido: &Value, n: &Nota, dia: NaiveDate, uf: &str, tp_amb: i64) -> Value {
    let mut p = pedido.clone();
    let antes = [
        na_uf(&n.emissao, uf).date_naive().to_string(),
        n.emissao.date_naive().to_string(),
    ];
    p["emissao"] = json!(emitida_em(n, dia, uf, tp_amb).emissao.to_rfc3339());
    p["tp_amb"] = json!(tp_amb);
    let itens = p.get_mut("itens").and_then(Value::as_array_mut);
    for ib in itens
        .into_iter()
        .flatten()
        .filter_map(|it| it.get_mut("ibscbs")?.as_object_mut())
    {
        let acompanha = ib
            .get("data")
            .and_then(Value::as_str)
            .is_some_and(|d| antes.iter().any(|a| mesma_data(d, a)));
        if acompanha {
            ib.insert("data".into(), json!(dia.to_string()));
        }
        // o item so' repete o ambiente da nota
        if ib.contains_key("tp_amb") {
            ib.insert("tp_amb".into(), json!(tp_amb));
        }
    }
    p
}

/// As mudancas da nota, com as recusas de cada dia (dia, UF, `tpAmb`) dadas por `do_dia`.
fn prever(
    n: &Nota,
    hoje: NaiveDate,
    dias: u32,
    do_dia: impl Fn(NaiveDate, &str, i64) -> (Vec<Recusa>, bool),
) -> Vec<Mudanca> {
    let Ok(uf) = uf_nota(n) else {
        return Vec::new();
    };
    let ate = hoje + Duration::days(i64::from(dias));
    let mut ambientes = vec![(n.tp_amb, ambiente_de(n.tp_amb))];
    if n.tp_amb != 1 {
        ambientes.push((1, Ambiente::Producao));
    }
    let mut out = Vec::new();
    for (tp_amb, ambiente) in ambientes {
        for (dia, regras) in dias_de_mudanca(ambiente, n.inicio_cobranca, hoje, ate) {
            let Some(vespera) = dia.pred_opt() else {
                continue;
            };
            let mut m = mudanca(
                dia,
                ambiente,
                regras,
                do_dia(vespera, &uf, tp_amb),
                do_dia(dia, &uf, tp_amb),
            );
            m.inicio_da_cobranca = dia == n.inicio_cobranca;
            out.push(m);
        }
    }
    out.sort_by_key(|m| (m.dia, m.ambiente != Ambiente::Producao));
    out
}

fn ambiente_de(tp_amb: i64) -> Ambiente {
    if tp_amb == 1 {
        Ambiente::Producao
    } else {
        Ambiente::Homologacao
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn dia(a: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(a, m, d).expect("data de teste")
    }

    #[test]
    fn recusa_separa_codigo_e_texto() {
        let r = Recusa::de_linha("1289-Rejeicao: Tipo de nota de debito nao permitido");
        assert_eq!(
            (r.cstat.as_str(), r.texto.as_str()),
            ("1289", "Tipo de nota de debito nao permitido")
        );
        let r = Recusa::de_linha("entrada: cNF ausente");
        assert_eq!((r.cstat.as_str(), r.texto.as_str()), ("", "cNF ausente"));
        // so' algarismos antes do separador contam como codigo
        let r = Recusa::de_linha("x1-Rejeicao: y");
        assert_eq!(r.cstat, "");
    }

    fn r(c: &str) -> Recusa {
        Recusa {
            cstat: c.into(),
            texto: format!("texto {c}"),
        }
    }

    fn cods(v: &[Recusa]) -> Vec<&str> {
        v.iter().map(|x| x.cstat.as_str()).collect()
    }

    #[test]
    fn o_dia_que_parou_antes_do_fim_nao_resolve_nada() {
        let d = dia(2026, 12, 14);
        // a vespera chegou ao fim com a 866; o dia parou na montagem (1289): a 866 so' deixou de ser conferida
        let m = mudanca(
            d,
            Ambiente::Producao,
            Vec::new(),
            (vec![r("866")], false),
            (vec![r("1289")], true),
        );
        assert_eq!(cods(&m.novas), ["1289"]);
        assert!(m.resolvidas.is_empty() && m.parcial, "{m:?}");
        // as duas pontas chegaram ao fim: a que sumiu e' resolvida
        let m = mudanca(
            d,
            Ambiente::Producao,
            Vec::new(),
            (vec![r("866"), r("1038")], false),
            (vec![r("1038"), r("1289")], false),
        );
        assert_eq!(
            (cods(&m.novas), cods(&m.resolvidas)),
            (vec!["1289"], vec!["866"])
        );
        assert!(!m.parcial && !m.virada_do_ano);
        // so' a vespera parou: o que aparece no dia sai como novo, marcado parcial
        let m = mudanca(
            dia(2027, 1, 1),
            Ambiente::Producao,
            Vec::new(),
            (vec![r("1200")], true),
            (vec![r("866")], false),
        );
        assert_eq!(
            (cods(&m.novas), cods(&m.resolvidas)),
            (vec!["866"], vec!["1200"])
        );
        assert!(m.parcial && m.virada_do_ano);
    }

    #[test]
    fn os_dias_ficam_dentro_da_janela_e_juntam_a_virada_do_ano() {
        // 09/12 (a NT 2025.002 v1.61, de producao imediata) e' o proprio hoje: nao entra
        let hoje = dia(2026, 12, 9);
        let ate = dia(2027, 1, 31);
        let d = dias_de_mudanca(Ambiente::Producao, dia(2027, 3, 1), hoje, ate);
        let datas: Vec<String> = d.iter().map(|(x, _)| x.to_string()).collect();
        assert_eq!(
            datas,
            ["2026-12-14", "2026-12-24", "2027-01-01", "2027-01-18"],
            "{d:?}"
        );
        // 14/12 junta as tres linhas do calendario que comecam no dia
        let chaves: Vec<&str> = d[0].1.iter().map(|v| v.chave).collect();
        assert!(
            chaves.contains(&"pl_010i") && chaves.contains(&"nt2025_002.v1_60"),
            "{chaves:?}"
        );
        let chaves: Vec<&str> = d[1].1.iter().map(|v| v.chave).collect();
        assert_eq!(chaves, ["nt2025_002.v1_62"]);
        assert!(d[2].1.is_empty());
        // 18/01/2027: a NT 2026.007 v1.12 e o 1o lote da NT 2026.011 em producao
        let chaves: Vec<&str> = d[3].1.iter().map(|v| v.chave).collect();
        assert_eq!(chaves, ["nt2026_007.v1_12", "nt2026_011.lote1"]);
        // hoje nao entra; o ultimo dia entra
        let d = dias_de_mudanca(Ambiente::Producao, dia(2027, 3, 1), dia(2026, 12, 14), ate);
        assert_eq!(d.len(), 3);
        let d = dias_de_mudanca(Ambiente::Producao, dia(2027, 3, 1), hoje, dia(2026, 12, 14));
        assert_eq!(d.len(), 1);
    }
}
