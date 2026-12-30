// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O pedido em JSON vira a [`Nota`]. Valor monetario e percentual vao em texto (`"10.50"`) ou inteiro; numero
//! com ponto flutuante e' recusado. O formato esta em `docs/NFE_PEDIDO.md`.

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate};
use serde_json::Value;

use crate::reforma::calculo::{ibscbs_do_item, EntradaItem, ItemIbsCbs};
use crate::reforma::ErroReforma;

use super::difal;
use super::formato::*;
use super::json_grupos::{
    cobr_de, combustivel_de, compra_de, exporta_de, inf_intermed_de, medicamento_de, rastros_de,
    regime_pis_cofins_de, transp_de,
};
use super::modelo::*;
use super::partes::{simples_sem_regular, tabela_sn_vigente};
use super::VER_PROC;

/// Ano civil da emissao (AAMM das posicoes 3-6) da chave de uma NF-e ou NFC-e (modelo 55 ou 65 nas posicoes 21-22);
/// outra chave, mes fora de 01 a 12 ou texto que nao e' chave, `None`. E' o ano que a NT 2025.002 v1.62 compara nas
/// excecoes da UB95a-20 e da UB100-10 ("data de emissao anterior a 2027"): a nota de janeiro de 2027 conta como 2027.
pub(crate) fn ano_nfe_da_chave(chave: &str) -> Option<i32> {
    let c = crate::chave_dfe::limpar(chave);
    if c.len() != 44 || !matches!(c.get(20..22), Some("55" | "65")) {
        return None;
    }
    let aa = c.get(2..4)?.parse::<i32>().ok()?;
    let mm = c.get(4..6)?.parse::<u32>().ok()?;
    (1..=12).contains(&mm).then_some(2000 + aa)
}

/// Texto de um campo (numero vira texto); ausente ou de outro tipo, `None`.
pub(crate) fn s_(v: &Value, k: &str) -> Option<String> {
    match v.get(k)? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub(crate) fn s_num(v: &Value, k: &str, campo: &str) -> Res<Option<String>> {
    match v.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(Value::Number(n)) if n.is_i64() || n.is_u64() => Ok(Some(n.to_string())),
        Some(Value::Number(n)) => Err(erro(
            format!("{campo}: use Decimal ou texto, nao float ({n})"),
            campo,
        )),
        _ => Err(erro(format!("{campo}: esperado numero em texto"), campo)),
    }
}

/// Inteiro do pedido: numero inteiro JSON ou texto com o inteiro. Ausente ou `null` = `None` (vale o padrao do campo);
/// presente com outro tipo (`2.0`, `"A"`, `true`) e' recusado com o nome do campo, em vez de virar o padrao calado
/// (`"serie": 2.0` saia na serie 0; `"orig": 1.0`, na origem nacional).
pub(crate) fn i_(v: &Value, k: &str) -> Res<Option<i64>> {
    let ruim = || Err(erro(format!("{k}: esperado numero inteiro"), k));
    match v.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n.as_i64().map_or_else(ruim, |i| Ok(Some(i))),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => s.trim().parse().map_or_else(|_| ruim(), |i| Ok(Some(i))),
        Some(_) => ruim(),
    }
}

/// Sim/nao do pedido: `true`/`false` JSON ou o texto `"true"`/`"false"`. Ausente, `null` ou texto vazio = `None` (vale
/// o padrao do campo); presente com outro valor (`0`, `"nao"`) e' recusado com o nome do campo, em vez de virar o padrao
/// calado (`"aviso_valor_comercial": "false"` ligava o aviso).
pub(crate) fn b_(v: &Value, k: &str) -> Res<Option<bool>> {
    match v.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(Value::String(s)) => match s.trim() {
            "" => Ok(None),
            "true" => Ok(Some(true)),
            "false" => Ok(Some(false)),
            _ => Err(erro(format!("{k}: esperado true ou false"), k)),
        },
        Some(_) => Err(erro(format!("{k}: esperado true ou false"), k)),
    }
}

/// Lista de chaves de acesso em texto (`pag_antecipado` da nota e do item). Ausente ou `null` = vazia; outro tipo, ou
/// item que nao e' texto, e' recusado com o nome do campo (antes o item de outro tipo sumia calado da lista).
pub(crate) fn chaves(v: &Value, k: &str) -> Res<Vec<String>> {
    let ruim = || {
        erro(
            format!("{k}: esperada lista de chaves de acesso em texto"),
            k,
        )
    };
    match v.get(k) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(Vec::new()),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| x.as_str().map(String::from).ok_or_else(ruim))
            .collect(),
        Some(_) => Err(ruim()),
    }
}

/// Uma referencia do item, `[chave, nItem, indRefPerda]`: os dois ultimos podem faltar ou vir `null`. O que nao se le e'
/// recusado: o numero do item em texto sumia calado.
fn referencia(r: &Value, k: &str, onde: &str) -> Res<DfeRef> {
    let ruim = || {
        erro(
            format!("{onde}{k}: esperado [chave em texto, numero do item (1 a 990), indRefPerda]"),
            k,
        )
    };
    let r = r.as_array().filter(|a| a.len() <= 3).ok_or_else(ruim)?;
    let texto = |x: Option<&Value>| match x {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim().to_string())),
        Some(Value::Number(n)) if n.is_i64() => Ok(Some(n.to_string())),
        Some(_) => Err(ruim()),
    };
    Ok(DfeRef {
        chave: (r.first().and_then(Value::as_str))
            .ok_or_else(ruim)?
            .to_string(),
        n_item: texto(r.get(1))?
            .map(|s| match s.parse() {
                Ok(i) if (1..=990).contains(&i) => Ok(i),
                _ => Err(ruim()),
            })
            .transpose()?,
        ind_ref_perda: texto(r.get(2))?,
    })
}

/// `dfe_ref` (uma referencia, `[chave, nItem]`) e `dfe_refs` (lista delas) do item.
#[allow(clippy::type_complexity)]
fn referencias_de(it: &Value, k: &str) -> Res<(Option<(String, Option<i64>)>, Vec<DfeRef>)> {
    let onde = format!("{k}: ");
    let veio = |c: &str| {
        opt_obj(it, c).filter(|x| {
            x.as_str().is_none_or(|s| !s.trim().is_empty())
                && x.as_array().is_none_or(|a| !a.is_empty())
        })
    };
    let uma = match veio("dfe_ref") {
        None => None,
        Some(r) if r.as_array().is_some_and(|a| a.len() > 2) => {
            return Err(erro(
                format!(
                    "{onde}dfe_ref: so' [chave, numero do item]; o indRefPerda vai em dfe_refs"
                ),
                "dfe_ref",
            ))
        }
        Some(r) => referencia(r, "dfe_ref", &onde).map(|d| Some((d.chave, d.n_item)))?,
    };
    let varias = match veio("dfe_refs") {
        None => Vec::new(),
        Some(l) => l
            .as_array()
            .ok_or_else(|| erro(format!("{onde}dfe_refs: esperada uma lista"), "dfe_refs"))?
            .iter()
            .map(|r| referencia(r, "dfe_refs", &onde))
            .collect::<Res<_>>()?,
    };
    Ok((uma, varias))
}

/// Como [`i_`], sem recusa: so' para olhar o pedido antes da leitura de verdade (que recusa o tipo errado).
fn i_solto(v: &Value, k: &str) -> Option<i64> {
    i_(v, k).ok().flatten()
}

pub(crate) fn endereco_de(v: &Value) -> Endereco {
    Endereco {
        logradouro: s_(v, "logradouro").unwrap_or_default(),
        numero: s_(v, "numero").unwrap_or_default(),
        bairro: s_(v, "bairro").unwrap_or_default(),
        cod_municipio: s_(v, "cod_municipio").unwrap_or_default(),
        municipio: s_(v, "municipio").unwrap_or_default(),
        uf: s_(v, "uf").unwrap_or_default(),
        cep: s_(v, "cep"),
        complemento: s_(v, "complemento"),
        cod_pais: s_(v, "cod_pais"),
        pais: s_(v, "pais"),
        fone: s_(v, "fone"),
    }
}

pub(crate) fn opt_obj<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    v.get(k).filter(|x| !x.is_null())
}

/// O campo nao veio: ausente, `null` ou texto vazio.
fn vazio(v: &Value, k: &str) -> bool {
    match v.get(k) {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        Some(_) => false,
    }
}

/// Campo do `ibscbs` do item que e' da nota (`fin_nfe`, `tp_nf_debito`, `tp_nf_credito`, `tp_amb`): vazio no item vale o
/// da nota (ou o `padrao` dela); presente, so' repete. Contradizer e' recusado: o item seria conferido por outra nota.
fn da_nota(
    item: &Value,
    nota: &Value,
    k: &str,
    padrao: Option<&str>,
) -> Result<Option<String>, ErroReforma> {
    let da_nota = s_(nota, k)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| padrao.map(String::from));
    if vazio(item, k) {
        return Ok(da_nota);
    }
    let do_item = s_(item, k).map(|s| s.trim().to_string());
    // `7` e `"07"` sao o mesmo codigo
    let codigo = |s: &Option<String>| {
        s.as_deref()
            .map(|t| t.parse::<i64>().map_err(|_| t.to_string()))
    };
    if do_item.is_some() && codigo(&do_item) == codigo(&da_nota) {
        return Ok(da_nota);
    }
    Err(ErroReforma::novo(
        format!(
            "{k} {} no item, mas a nota diz {}: tire o campo do item",
            item[k],
            da_nota.as_deref().unwrap_or("nada")
        ),
        k,
    ))
}

/// Ano do documento referenciado: o do item so' repete o que as chaves da nota dizem.
fn ano_da_nota(
    item: &Value,
    k: &str,
    do_item: Option<i32>,
    das_chaves: Option<i32>,
) -> Result<Option<i32>, ErroReforma> {
    if vazio(item, k) || do_item == das_chaves {
        return Ok(das_chaves);
    }
    let chaves = das_chaves.map_or_else(|| "nenhum ano".into(), |a| a.to_string());
    Err(ErroReforma::novo(
        format!(
            "{k} {} no item, mas as chaves referenciadas na nota dizem {chaves}: tire o campo do item",
            item[k]
        ),
        k,
    ))
}

/// `fornecimento` do item: `{crt, tp_regime_ibscbs, emissao}` da nota que ele devolve. A `emissao` vale como data ou como
/// o `dhEmi` copiado do XML.
fn fornecimento_de(it: &Value, k: &str) -> Res<Option<Fornecimento>> {
    let Some(o) = opt_obj(it, "fornecimento") else {
        return Ok(None);
    };
    let recusa = |m: String| erro(format!("{k}: fornecimento: {m}"), "fornecimento");
    if !o.is_object() {
        return Err(recusa(
            "esperado um objeto {crt, tp_regime_ibscbs, emissao}".into(),
        ));
    }
    let inteiro = |c: &str| i_(o, c).map_err(|e| recusa(e.to_string()));
    let crt = inteiro("crt")?
        .ok_or_else(|| recusa("informe o crt de quem emitiu a nota de fornecimento".into()))?;
    let texto = s_(o, "emissao").unwrap_or_default();
    let texto = texto.trim();
    let ruim = || {
        recusa(format!(
            "emissao \"{texto}\": informe a data da nota de fornecimento (AAAA-MM-DD) ou o dhEmi dela, com o fuso que esta' no XML"
        ))
    };
    let emissao = match NaiveDate::parse_from_str(texto, "%Y-%m-%d") {
        Ok(d) => d,
        Err(_) => {
            let d = data_hora(texto, "emissao", "emissao").map_err(|_| ruim())?;
            // o dhEmi traz o fuso do fornecedor, e o dia e' o dele; em UTC, que nenhum estado usa, ele poderia ser outro
            if d.offset().local_minus_utc() == 0 {
                return Err(ruim());
            }
            d.date_naive()
        }
    };
    // o ano com dois digitos seria lido como do seculo I; a NF-e comecou em 2006
    if emissao.year() < 2006 {
        return Err(ruim());
    }
    Ok(Some(Fornecimento {
        crt,
        tp_regime_ibscbs: inteiro("tp_regime_ibscbs")?,
        emissao,
    }))
}

/// O IBS/CBS do objeto `o` (o `ibscbs` do item `it`), com o que a nota `v` diz por ele: o Simples com e sem o regime regular
/// (`crt2_sem_regime`, `sem_g_ibscbs`), a finalidade, o ambiente e os documentos referenciados.
fn ibscbs_com_a_nota(
    o: &Value,
    it: &Value,
    v: &Value,
    crt2_sem_regime: bool,
    sem_g_ibscbs: bool,
) -> Result<ItemIbsCbs, ErroReforma> {
    let mut e = EntradaItem::de_json(o)?;
    // campo vazio no item: vale o que a nota diz
    e.fin_nfe = da_nota(o, v, "fin_nfe", Some("1"))?;
    e.tp_nf_credito = da_nota(o, v, "tp_nf_credito", None)?;
    e.tp_nf_debito = da_nota(o, v, "tp_nf_debito", None)?;
    // ambiente e documentos referenciados: excecoes da NT 2025.002 v1.60 (UB18-10, UB37-10,
    // UB56-10, UB95a-20, UB100-10)
    e.homologacao = da_nota(o, v, "tp_amb", Some("2"))?.is_some_and(|a| a.parse::<i64>() == Ok(2));
    let cabecalho = v
        .get("refs_nfe")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().and_then(ano_nfe_da_chave))
        .min();
    e.ano_ref_cabecalho = ano_da_nota(o, "ano_ref_cabecalho", e.ano_ref_cabecalho, cabecalho)?;
    // o mais antigo das chaves do item (`dfe_ref` ou cada uma de `dfe_refs`)
    let referencia = opt_obj(it, "dfe_ref")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .into_iter()
        .chain(
            opt_obj(it, "dfe_refs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|r| r.get(0)),
        )
        .filter_map(|x| x.as_str().and_then(ano_nfe_da_chave))
        .min();
    e.ano_ref_item = ano_da_nota(o, "ano_ref_item", e.ano_ref_item, referencia)?;
    // bem movel usado no item: excecao 1 da UB120-20 (NT 2025.002 v1.61)
    if opt_obj(o, "bem_movel_usado").is_none() {
        e.bem_movel_usado = s_(it, "ind_bem_movel_usado").is_some_and(|s| s.trim() == "1");
    }
    // inscricao na Suframa do emitente: excecao 2 da UB120-20 (NT 2025.002 v1.61)
    if opt_obj(o, "isuf_emit").is_none() {
        e.isuf_emit = opt_obj(v, "emit")
            .and_then(|x| s_(x, "isuf"))
            .is_some_and(|s| !s.trim().is_empty());
    }
    // CRT 2 sem tpRegimeIBSCBS: excecao 4 da UB56-10/UB56-20 (NT 2025.002 v1.60). Na nota quem
    // decide e' o emitente; o item so' pode repetir o que ele diz
    match opt_obj(o, "crt2_sem_regime") {
        None => e.crt2_sem_regime = crt2_sem_regime,
        Some(x) if x.as_bool() == Some(crt2_sem_regime) => {}
        Some(x) => {
            return Err(ErroReforma::novo(
                format!(
                    "crt2_sem_regime {x} no item, mas o emitente diz {crt2_sem_regime} (CRT 2 sem \
                     tpRegimeIBSCBS, com a tabela da NT 2026.005 vigente no dhEmi; com o fornecimento, \
                     os da nota dele): tire o campo do item"
                ),
                "crt2_sem_regime",
            ))
        }
    }
    // o tpEnteGov da nota decide o art. 473 do item (2027-2028, NT 2025.002 v1.60)
    if let (Some(Value::Object(cg)), Some(ente)) = (
        e.compra_gov.as_mut(),
        opt_obj(v, "compra_gov")
            .and_then(|c| c.get("tp_ente"))
            .filter(|x| !x.is_null()),
    ) {
        cg.entry("tp_ente").or_insert_with(|| ente.clone());
    }
    // Simples sem regime regular: a tabela da NT 2026.005 (secao 2.3) manda nao informar o gIBSCBS
    e.sem_g_ibscbs = sem_g_ibscbs;
    ibscbs_do_item(&e)
}

/// Le o pedido em JSON. Campo que o leiaute nao conhece e' IGNORADO aqui: [`super::campos_desconhecidos`] os lista
/// (aviso) e [`super::nota_de_json_estrito`] os recusa.
///
/// # Errors
///
/// [`ErroMontagem`] quando falta um bloco obrigatorio (`emit`, `emissao`), um numero vem como ponto flutuante, a data
/// vem sem fuso ou o IBS/CBS ou o DIFAL do item nao calculam.
pub fn nota_de_json(v: &Value) -> Res<Nota> {
    // o inicio da cobranca fica o mesmo na nota inteira, mesmo que outra thread o troque agora
    let n = crate::reforma::calendario::com_inicio_fixo(|| nota_de_json_fixo(v))?;
    // depois da leitura, que diz melhor o que cada campo espera: aqui so' chega o que ela deixou passar calado
    super::esquema::conferir_forma(v)?;
    Ok(n)
}

fn nota_de_json_fixo(v: &Value) -> Res<Nota> {
    let troco_auto = s_(v, "troco").is_some_and(|t| t.trim().eq_ignore_ascii_case("auto"));
    let sem_g_ibscbs = {
        let e = v.get("emit").unwrap_or(&Value::Null);
        // a tabela da NT 2026.005 so' vale a partir do PL_010h no ambiente; sem data legivel, a montagem recusa adiante
        let uf = e
            .get("endereco")
            .and_then(|x| s_(x, "uf"))
            .unwrap_or_default()
            .trim()
            .to_uppercase();
        let vigente = s_(v, "emissao")
            .and_then(|s| data_hora(&s, "emissao", "dhEmi").ok())
            .is_some_and(|d| tabela_sn_vigente(&d, &uf, i_solto(v, "tp_amb").unwrap_or(2)));
        vigente && i_solto(e, "crt") == Some(1) && i_solto(e, "tp_regime_ibscbs").is_none()
    };
    // CRT 2 sem tpRegimeIBSCBS com a tabela da NT 2026.005 vigente no dhEmi: o gCBS vai zerado (secao 2.3) e a UB56-10/
    // UB56-20 nao se aplica (exc. 4, NT 2025.002 v1.60). Pela data da nota, a mesma que liga a conferencia do zero
    let crt2_sem_regime = {
        let e = v.get("emit").unwrap_or(&Value::Null);
        let uf = e
            .get("endereco")
            .and_then(|x| s_(x, "uf"))
            .unwrap_or_default()
            .trim()
            .to_uppercase();
        let vigente = s_(v, "emissao")
            .and_then(|s| data_hora(&s, "emissao", "dhEmi").ok())
            .is_some_and(|d| tabela_sn_vigente(&d, &uf, i_solto(v, "tp_amb").unwrap_or(2)));
        vigente && i_solto(e, "crt") == Some(2) && i_solto(e, "tp_regime_ibscbs").is_none()
    };
    let local_de = |k: &str| -> Res<Option<Local>> {
        let Some(l) = opt_obj(v, k) else {
            return Ok(None);
        };
        Ok(Some(Local {
            documento: s_(l, "documento").unwrap_or_default(),
            endereco: endereco_de(l.get("endereco").unwrap_or(&Value::Null)),
            nome: s_(l, "nome"),
            email: s_(l, "email"),
            ie: s_(l, "ie"),
        }))
    };
    let (retirada, entrega) = (local_de("retirada")?, local_de("entrega")?);
    let e = v
        .get("emit")
        .ok_or_else(|| erro("emit: obrigatorio", "emit"))?;
    let emit = Emitente {
        documento: s_(e, "documento").unwrap_or_default(),
        nome: s_(e, "nome").unwrap_or_default(),
        endereco: endereco_de(e.get("endereco").unwrap_or(&Value::Null)),
        crt: i_(e, "crt")?.unwrap_or(0),
        ie: s_(e, "ie"),
        fantasia: s_(e, "fantasia"),
        iest: s_(e, "iest"),
        im: s_(e, "im"),
        cnae: s_(e, "cnae"),
        tp_regime_ibscbs: i_(e, "tp_regime_ibscbs")?,
        isuf: s_(e, "isuf"),
        // CALADO-OK: ausente, vale a regra geral, e a conferencia diz qual item precisa do Imposto Seletivo
        produtor_rural: b_(e, "produtor_rural")?.unwrap_or(false),
    };
    let dest = opt_obj(v, "dest")
        .map(|d| -> Res<Destinatario> {
            Ok(Destinatario {
                documento: s_(d, "documento"),
                id_estrangeiro: s_(d, "id_estrangeiro"),
                nome: s_(d, "nome"),
                endereco: opt_obj(d, "endereco").map(endereco_de),
                ind_ie_dest: i_(d, "ind_ie_dest")?.unwrap_or(9),
                ie: s_(d, "ie"),
                isuf: s_(d, "isuf"),
                im: s_(d, "im"),
                email: s_(d, "email"),
            })
        })
        .transpose()?;
    let mut itens = Vec::new();
    for (i, it) in v
        .get("itens")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let k = format!("item {}", i + 1);
        // na devolucao e no retorno por recusa, quem decide os grupos e' o regime da nota de fornecimento
        let fornecimento = fornecimento_de(it, &k)?;
        let (crt2_sem_regime, sem_g_ibscbs) = match &fornecimento {
            Some(f) => {
                let simples = simples_sem_regular(f, i_solto(v, "tp_amb").unwrap_or(2));
                (simples == Some(2), simples == Some(1))
            }
            None => (crt2_sem_regime, sem_g_ibscbs),
        };
        let desfeito = super::etiqueta::desfazer(it, &k, &|o| {
            ibscbs_com_a_nota(o, it, v, crt2_sem_regime, sem_g_ibscbs)
        })?;
        let it = desfeito.as_ref().unwrap_or(it);
        let veic = match opt_obj(it, "veiculo") {
            None => None,
            Some(vo) => {
                let g = |c: &str| s_(vo, c).unwrap_or_default();
                Some(Veiculo {
                    tp_op: g("tp_op"),
                    chassi: g("chassi"),
                    c_cor: g("c_cor"),
                    x_cor: g("x_cor"),
                    pot: g("pot"),
                    cilin: g("cilin"),
                    peso_l: g("peso_l"),
                    peso_b: g("peso_b"),
                    n_serie: g("n_serie"),
                    tp_comb: g("tp_comb"),
                    n_motor: g("n_motor"),
                    cmt: g("cmt"),
                    dist: g("dist"),
                    ano_mod: g("ano_mod"),
                    ano_fab: g("ano_fab"),
                    tp_pint: g("tp_pint"),
                    tp_veic: g("tp_veic"),
                    esp_veic: g("esp_veic"),
                    vin: g("vin"),
                    cond_veic: g("cond_veic"),
                    c_mod: g("c_mod"),
                    c_cor_denatran: g("c_cor_denatran"),
                    lota: g("lota"),
                    tp_rest: g("tp_rest"),
                })
            }
        };
        let n2 = |o: &Value, c: &str| s_num(o, c, c);
        let icms = match opt_obj(it, "icms") {
            None => None,
            Some(ic) => {
                // motivo: texto ou inteiro; outro tipo segue como texto e o `conferir_deson` recusa (nunca some calado)
                let mot = |c: &str| match ic.get(c) {
                    None | Some(Value::Null) => None,
                    Some(Value::String(s)) => Some(s.clone()),
                    Some(x) => Some(x.to_string()),
                };
                let ind = match ic.get("ind_deduz_deson") {
                    None | Some(Value::Null) => None,
                    Some(Value::Number(n)) if n.is_i64() => n.as_i64(),
                    Some(x) => {
                        return Err(erro(
                            format!("{k}: indDeduzDeson 0 ou 1 (N28b): {x}"),
                            "indDeduzDeson",
                        ))
                    }
                };
                Some(Icms {
                    codigo: s_(ic, "codigo").unwrap_or_default(),
                    orig: i_(ic, "orig")?.unwrap_or(0),
                    mod_bc: i_(ic, "mod_bc")?.unwrap_or(3),
                    vbc: n2(ic, "vbc")?,
                    p_red_bc: n2(ic, "p_red_bc")?,
                    p_icms: n2(ic, "p_icms")?,
                    v_icms: n2(ic, "v_icms")?,
                    vbc_fcp: n2(ic, "vbc_fcp")?,
                    p_fcp: n2(ic, "p_fcp")?,
                    v_fcp: n2(ic, "v_fcp")?,
                    vbc_st_ret: n2(ic, "vbc_st_ret")?,
                    p_st: n2(ic, "p_st")?,
                    v_icms_substituto: n2(ic, "v_icms_substituto")?,
                    v_icms_st_ret: n2(ic, "v_icms_st_ret")?,
                    p_cred_sn: n2(ic, "p_cred_sn")?,
                    v_cred_icms_sn: n2(ic, "v_cred_icms_sn")?,
                    mod_bc_st: i_(ic, "mod_bc_st")?,
                    p_mva_st: n2(ic, "p_mva_st")?,
                    p_red_bc_st: n2(ic, "p_red_bc_st")?,
                    vbc_st: n2(ic, "vbc_st")?,
                    p_icms_st: n2(ic, "p_icms_st")?,
                    v_icms_st: n2(ic, "v_icms_st")?,
                    vbc_fcp_st: n2(ic, "vbc_fcp_st")?,
                    p_fcp_st: n2(ic, "p_fcp_st")?,
                    v_fcp_st: n2(ic, "v_fcp_st")?,
                    v_icms_op: n2(ic, "v_icms_op")?,
                    p_dif: n2(ic, "p_dif")?,
                    v_icms_dif: n2(ic, "v_icms_dif")?,
                    p_fcp_dif: n2(ic, "p_fcp_dif")?,
                    v_fcp_dif: n2(ic, "v_fcp_dif")?,
                    v_fcp_efet: n2(ic, "v_fcp_efet")?,
                    v_icms_deson: n2(ic, "v_icms_deson")?,
                    mot_des_icms: mot("mot_des_icms"),
                    ind_deduz_deson: ind,
                    v_icms_st_deson: n2(ic, "v_icms_st_deson")?,
                    mot_des_icms_st: mot("mot_des_icms_st"),
                    partilha: b_(ic, "partilha")?.unwrap_or(false),
                    p_bc_op: n2(ic, "p_bc_op")?,
                    uf_st: s_(ic, "uf_st"),
                    repasse: b_(ic, "repasse")?.unwrap_or(false),
                    vbc_st_dest: n2(ic, "vbc_st_dest")?,
                    v_icms_st_dest: n2(ic, "v_icms_st_dest")?,
                    vbc_fcp_st_ret: n2(ic, "vbc_fcp_st_ret")?,
                    p_fcp_st_ret: n2(ic, "p_fcp_st_ret")?,
                    v_fcp_st_ret: n2(ic, "v_fcp_st_ret")?,
                    p_red_bc_efet: n2(ic, "p_red_bc_efet")?,
                    vbc_efet: n2(ic, "vbc_efet")?,
                    p_icms_efet: n2(ic, "p_icms_efet")?,
                    v_icms_efet: n2(ic, "v_icms_efet")?,
                    c_benef_rbc: s_(ic, "c_benef_rbc"),
                    q_bc_mono: n2(ic, "q_bc_mono")?,
                    ad_rem_icms: n2(ic, "ad_rem_icms")?,
                    v_icms_mono: n2(ic, "v_icms_mono")?,
                    q_bc_mono_reten: n2(ic, "q_bc_mono_reten")?,
                    ad_rem_icms_reten: n2(ic, "ad_rem_icms_reten")?,
                    v_icms_mono_reten: n2(ic, "v_icms_mono_reten")?,
                    p_red_ad_rem: n2(ic, "p_red_ad_rem")?,
                    mot_red_ad_rem: mot("mot_red_ad_rem"),
                    v_icms_mono_op: n2(ic, "v_icms_mono_op")?,
                    v_icms_mono_dif: n2(ic, "v_icms_mono_dif")?,
                    q_bc_mono_ret: n2(ic, "q_bc_mono_ret")?,
                    ad_rem_icms_ret: n2(ic, "ad_rem_icms_ret")?,
                    v_icms_mono_ret: n2(ic, "v_icms_mono_ret")?,
                })
            }
        };
        let pc = |nome: &str| -> Res<Option<PisCofins>> {
            let Some(o) = opt_obj(it, nome) else {
                return Ok(None);
            };
            Ok(Some(PisCofins {
                cst: s_(o, "cst").unwrap_or_default(),
                vbc: n2(o, "vbc")?,
                aliquota: n2(o, "aliquota")?,
                valor: n2(o, "valor")?,
            }))
        };
        let ipi = match opt_obj(it, "ipi") {
            None => None,
            Some(o) => Some(Ipi {
                cst: s_(o, "cst").unwrap_or_default(),
                c_enq: s_(o, "c_enq").unwrap_or_else(|| "999".into()),
                vbc: n2(o, "vbc")?,
                aliquota: n2(o, "aliquota")?,
                valor: n2(o, "valor")?,
            }),
        };
        let ibscbs = opt_obj(it, "ibscbs")
            .map(|o| ibscbs_com_a_nota(o, it, v, crt2_sem_regime, sem_g_ibscbs))
            .transpose()
            .map_err(|e| erro(e.to_string(), "IBSCBS"))?;
        let (dfe_ref, dfe_refs) = referencias_de(it, &k)?;
        itens.push(Item {
            codigo: s_(it, "codigo").unwrap_or_default(),
            descricao: s_(it, "descricao").unwrap_or_default(),
            ncm: s_(it, "ncm").unwrap_or_default(),
            cfop: s_(it, "cfop").unwrap_or_default(),
            unidade: s_(it, "unidade").unwrap_or_default(),
            // ausente e' recusado (zero explicito passa para as regras do item): vazio nao vira 0 calado
            quantidade: n2(it, "quantidade")?
                .filter(|x| !x.trim().is_empty())
                .ok_or_else(|| erro("quantidade do item: obrigatoria", "qCom"))?,
            valor_unitario: n2(it, "valor_unitario")?
                .filter(|x| !x.trim().is_empty())
                .ok_or_else(|| erro("valor_unitario do item: obrigatorio", "vUnCom"))?,
            icms,
            pis: pc("pis")?,
            cofins: pc("cofins")?,
            valor_produto: n2(it, "valor_produto")?,
            gtin: s_(it, "gtin"),
            gtin_trib: s_(it, "gtin_trib"),
            unidade_trib: s_(it, "unidade_trib"),
            quantidade_trib: n2(it, "quantidade_trib")?,
            valor_unitario_trib: n2(it, "valor_unitario_trib")?,
            cest: s_(it, "cest"),
            cbenef: s_(it, "cbenef"),
            extipi: s_(it, "extipi"),
            // no fim: a data, o documento e a nota referenciada vem da nota pronta
            seletivo: None,
            frete: n2(it, "frete")?,
            seguro: n2(it, "seguro")?,
            desconto: n2(it, "desconto")?,
            outros: n2(it, "outros")?,
            ind_tot: i_(it, "ind_tot")?.unwrap_or(1),
            ipi,
            ibscbs,
            v_tot_trib: n2(it, "v_tot_trib")?,
            inf_ad_prod: s_(it, "inf_ad_prod"),
            x_ped: s_(it, "x_ped"),
            n_item_ped: s_(it, "n_item_ped"),
            dfe_ref,
            dfe_refs,
            fornecimento,
            pag_antecipado: chaves(it, "pag_antecipado")?,
            valor_unitario_liquido: n2(it, "valor_unitario_liquido")?,
            valor_produto_liquido: n2(it, "valor_produto_liquido")?,
            ind_bem_movel_usado: s_(it, "ind_bem_movel_usado"),
            c_ativ_sn: s_(it, "c_ativ_sn"),
            v_icms_previsto: n2(it, "v_icms_previsto")?,
            icms_uf_dest: match opt_obj(it, "icms_uf_dest") {
                None => None,
                Some(o) => Some(difal_de_json(o).map_err(|e| erro(e, "ICMSUFDest"))?),
            },
            difal_dispensado: s_(it, "difal_dispensado"),
            veiculo: veic,
            combustivel: combustivel_de(it)?,
            med: medicamento_de(it)?,
            rastro: rastros_de(it)?,
        });
    }
    let mut pagamentos = Vec::new();
    for p in v
        .get("pagamentos")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let cartao = opt_obj(&p, "cartao")
            .map(|c| -> Res<Cartao> {
                Ok(Cartao {
                    tp_integra: i_(c, "tp_integra")?.unwrap_or(0),
                    cnpj: s_(c, "cnpj"),
                    t_band: s_(c, "t_band"),
                    c_aut: s_(c, "c_aut"),
                })
            })
            .transpose()?;
        pagamentos.push(Pagamento {
            t_pag: s_(&p, "t_pag").unwrap_or_default(),
            valor: s_num(&p, "valor", "vPag")?
                .filter(|x| !x.trim().is_empty())
                .ok_or_else(|| {
                    erro(
                        "valor do pagamento: obrigatorio (use 0.00 para sem pagamento)",
                        "vPag",
                    )
                })?,
            ind_pag: i_(&p, "ind_pag")?,
            x_pag: s_(&p, "x_pag"),
            cartao,
        });
    }
    let resp_tec = opt_obj(v, "resp_tec")
        .map(|r| -> Res<RespTec> {
            Ok(RespTec {
                cnpj: s_(r, "cnpj").unwrap_or_default(),
                contato: s_(r, "contato").unwrap_or_default(),
                email: s_(r, "email").unwrap_or_default(),
                fone: s_(r, "fone").unwrap_or_default(),
                id_csrt: i_(r, "id_csrt")?,
                csrt: s_(r, "csrt"),
            })
        })
        .transpose()?;
    let dt = |k: &str| -> Res<Option<DateTime<FixedOffset>>> {
        match s_(v, k) {
            None => Ok(None),
            Some(s) => {
                let fuso = match k {
                    "emissao" => "dhEmi",
                    "saida" => "dhSaiEnt",
                    _ => "dhCont",
                };
                data_hora(&s, k, fuso).map(Some)
            }
        }
    };
    let mut n = Nota {
        // `nota_de_json` ja' fixou o inicio: e' o que leu as chaves referenciadas acima
        inicio_cobranca: crate::reforma::calendario::inicio_cobranca(),
        modelo: i_(v, "modelo")?.unwrap_or(0),
        serie: i_(v, "serie")?.unwrap_or(0),
        numero: i_(v, "numero")?.unwrap_or(0),
        emissao: dt("emissao")?.ok_or_else(|| erro("emissao: obrigatoria", "emissao"))?,
        nat_op: s_(v, "nat_op").unwrap_or_default(),
        cmun_fg: s_(v, "cmun_fg").unwrap_or_default(),
        emit,
        itens,
        pagamentos,
        dest,
        tp_amb: i_(v, "tp_amb")?.unwrap_or(2),
        tp_emis: i_(v, "tp_emis")?.unwrap_or(1),
        tp_nf: i_(v, "tp_nf")?.unwrap_or(1),
        id_dest: i_(v, "id_dest")?.unwrap_or(1),
        fin_nfe: i_(v, "fin_nfe")?.unwrap_or(1),
        ind_final: i_(v, "ind_final")?,
        ind_pres: i_(v, "ind_pres")?,
        ind_intermed: i_(v, "ind_intermed")?,
        tp_imp: i_(v, "tp_imp")?,
        proc_emi: i_(v, "proc_emi")?.unwrap_or(0),
        ver_proc: s_(v, "ver_proc").unwrap_or_else(|| VER_PROC.into()),
        codigo: i_(v, "codigo")?,
        saida: dt("saida")?,
        previsao_entrega: s_(v, "previsao_entrega")
            .map(|s| data_xml(&s, "dPrevEntrega"))
            .transpose()?,
        cmun_fg_ibs: s_(v, "cmun_fg_ibs"),
        dh_cont: dt("dh_cont")?,
        x_just: s_(v, "x_just"),
        refs_nfe: chaves(v, "refs_nfe")?,
        troco: if troco_auto {
            None
        } else {
            s_num(v, "troco", "vTroco")?
        },
        mod_frete: i_(v, "mod_frete")?.unwrap_or(9),
        inf_ad_fisco: s_(v, "inf_ad_fisco"),
        inf_cpl: s_(v, "inf_cpl"),
        resp_tec,
        remover_acento: b_(v, "remover_acento")?.unwrap_or(true),
        aviso_valor_comercial: b_(v, "aviso_valor_comercial")?.unwrap_or(true),
        tp_nf_debito: s_(v, "tp_nf_debito"),
        tp_nf_credito: s_(v, "tp_nf_credito"),
        pag_antecipado: chaves(v, "pag_antecipado")?,
        compra_gov: match opt_obj(v, "compra_gov") {
            None => None,
            Some(c) => Some(CompraGov {
                tp_ente: i_(c, "tp_ente")?.unwrap_or(0),
                p_redutor: s_num(c, "p_redutor", "pRedutor")?.unwrap_or_default(),
                tp_oper: i_(c, "tp_oper")?.unwrap_or(0),
                refs: chaves(c, "refs")?,
            }),
        },
        c_ind_op: s_(v, "c_ind_op"),
        retirada,
        entrega,
        transp: transp_de(v)?,
        cobr: cobr_de(v)?,
        exporta: exporta_de(v),
        compra: compra_de(v),
        inf_intermed: inf_intermed_de(v),
        regime_pis_cofins: regime_pis_cofins_de(v)?,
    };
    for i in 0..n.itens.len() {
        let Some(it) = v.get("itens").and_then(|a| a.get(i)) else {
            continue;
        };
        let pronto = super::seletivo::ler(&n, &n.itens[i], it, &format!("item {}: ", i + 1))?;
        n.itens[i].seletivo = pronto;
    }
    // depois de tudo: o total da nota conta com o Imposto Seletivo
    if troco_auto {
        n.troco = super::etiqueta::troco(&n)?;
    }
    Ok(n)
}

/// Os argumentos de [`difal::calcular`] em JSON: o que nao se le e' recusado (o `fcp` em numero virava 0, e a `vbc_uf_dest` em
/// texto era ignorada). As duas bases sao centavos, so' em numero: em texto, "100" seria lido como R$ 100,00 por quem escreve.
fn difal_de_json(o: &Value) -> Result<difal::Grupo, String> {
    let texto = |k: &str| s_num(o, k, k).map_err(|e| e.mensagem);
    let centavos = |k: &str| match o.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(x) => (x.as_i64().map(Some)).ok_or_else(|| {
            format!("{k} deve ser inteiro (centavos) >= 0, sem aspas: R$ 100,00 = 10000")
        }),
    };
    difal::calcular(&difal::Entrada {
        vbc: centavos("vbc")?.ok_or("vbc deve ser inteiro (centavos) >= 0")?,
        aliquota_interna: texto("aliquota_interna")?.ok_or("aliquota_interna: obrigatoria")?,
        aliquota_inter: texto("aliquota_inter")?.ok_or("aliquota_inter: obrigatoria")?,
        ano: i_(o, "ano")
            .map_err(|e| e.mensagem)?
            .map(|a| i32::try_from(a).map_err(|_| format!("ano: {a} fora da faixa")))
            .transpose()?
            .ok_or("ano: obrigatorio")?,
        fcp: texto("fcp")?
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "0".into()),
        vbc_uf_dest: centavos("vbc_uf_dest")?,
    })
}

#[cfg(test)]
mod testes {
    use super::ano_nfe_da_chave;

    fn chave(aamm: &str, modelo: &str) -> String {
        format!("35{aamm}11222333000181{modelo}0010000000011000000010")
    }

    #[test]
    fn ano_da_chave_pelo_mes_e_pelo_modelo() {
        assert_eq!(ano_nfe_da_chave(&chave("2612", "55")), Some(2026));
        assert_eq!(ano_nfe_da_chave(&chave("2703", "65")), Some(2027));
        // janeiro e fevereiro de 2027 sao do periodo de testes, mas a NT compara o ano da emissao
        assert_eq!(ano_nfe_da_chave(&chave("2702", "65")), Some(2027));
        // mes fora de 01 a 12 e modelo que nao e' NF-e/NFC-e: sem ano
        for c in [
            chave("2700", "55"),
            chave("2713", "55"),
            chave("2612", "57"),
        ] {
            assert_eq!(ano_nfe_da_chave(&c), None, "{c}");
        }
    }
}
