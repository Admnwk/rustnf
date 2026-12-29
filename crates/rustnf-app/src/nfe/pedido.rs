// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O pedido da NF-e em JSON, completado com a configuracao: o que o pedido nao traz (emitente, UF, ambiente, serie,
//! numero, `cNF`, data de emissao, contingencia) vem do `[emitente]`, do `[nfe]` e da pasta de notas; o que o pedido
//! traz nunca e' sobrescrito.

use chrono::{DateTime, Duration, FixedOffset, SecondsFormat, Utc};
use rustnf::chave_dfe;
use rustnf::nfe::montagem::{self, Aviso, Nota};
use rustnf::nfe::sefaz::svc;
use rustnf::nfe::vigencias::Ambiente;
use serde_json::{json, Map, Value};

use crate::config::{ausente, completar, texto, Config};
use crate::erro::Erro;
use crate::notas::nfe::{ambiente_de, NotasNfe};

/// O pedido ja completado, lido e conferido, pronto para montar.
#[derive(Debug, Clone)]
pub struct Preparada {
    /// O pedido como a montagem o le (depois de completado).
    pub pedido: Value,
    /// A nota lida.
    pub nota: Nota,
    /// Serie da nota.
    pub serie: String,
    /// Numero da nota.
    pub numero: u64,
    /// Os campos do pedido que o leiaute nao conhece (ignorados, se a chamada os admitiu).
    pub desconhecidos: Vec<String>,
}

/// Horario de Brasilia (UTC-3, sem horario de verao desde 2019): o fuso em que se escreve o `dhEmi` que o pedido nao traz.
fn brasilia() -> FixedOffset {
    rustnf::nfse::base::brasilia()
}

/// O instante em ISO 8601 com fuso, na precisao de segundos.
fn iso(t: DateTime<Utc>) -> String {
    t.with_timezone(&brasilia())
        .to_rfc3339_opts(SecondsFormat::Secs, false)
}

fn pedir(config: &str, campo: &str, o_que: &str) -> Erro {
    Erro::Uso(format!(
        "informe {o_que} no pedido ou em {config} do arquivo de configuracao (campo {campo})"
    ))
}

/// Completa o pedido. `numero` e' o proximo da serie (da pasta de notas), usado so' se o pedido nao traz o seu.
///
/// # Errors
///
/// [`Erro::Entrada`] se o pedido nao e' um objeto e [`Erro::Uso`] se falta um dado que nem o pedido nem a
/// configuracao tem (documento do emitente, UF, CRT, numero).
pub fn completar_pedido(
    pedido: &mut Value,
    config: &Config,
    numero: Option<u64>,
    agora: DateTime<Utc>,
    epec: bool,
) -> Result<(), Erro> {
    let Some(raiz) = pedido.as_object_mut() else {
        return Err(Erro::Entrada(
            "o pedido da NF-e tem de ser um objeto JSON".into(),
        ));
    };
    let nfe = &config.nfe;
    let folga = Duration::seconds(i64::from(config.sefin.folga_relogio_s));
    let emissao = iso(agora - folga);
    completar(raiz, "modelo", json!(55));
    completar(raiz, "tp_amb", json!(nfe.tp_amb()));
    completar(raiz, "emissao", json!(emissao));
    if let Some(v) = texto(&nfe.serie) {
        completar(raiz, "serie", v);
    }
    let municipio =
        texto(&nfe.endereco.cod_municipio).or_else(|| texto(&config.emitente.municipio));
    if let Some(v) = municipio {
        completar(raiz, "cmun_fg", v);
    }
    if !nfe.regime_pis_cofins.is_empty() {
        completar(raiz, "regime_pis_cofins", json!(nfe.regime_pis_cofins));
    }
    completar_emitente(raiz, config)?;
    no_regime_regular(raiz, config);
    if ausente(raiz, "numero") {
        let n = numero.ok_or_else(|| {
            Erro::Uso("informe o numero no pedido ou configure [notas].pasta para numerar".into())
        })?;
        raiz.insert("numero".into(), json!(n));
    }
    let n = numero_do_pedido(raiz);
    // a fatura sem numero leva o da nota (nFat = nNF): quem monta o pedido antes de a pasta numerar (a janela) so'
    // adivinhava o proximo, e com outra emissao na mesma pasta a fatura saia com o numero de outra nota
    if let Some(fat) = raiz
        .get_mut("cobr")
        .and_then(|c| c.get_mut("fat"))
        .and_then(Value::as_object_mut)
    {
        if n > 0 && ausente(fat, "n_fat") {
            fat.insert("n_fat".into(), json!(n.to_string()));
        }
    }
    if ausente(raiz, "codigo") {
        raiz.insert("codigo".into(), json!(chave_dfe::gerar_codigo(n)));
    }
    contingencia(raiz, config, epec)
}

pub(crate) fn numero_do_pedido(raiz: &Map<String, Value>) -> u64 {
    match raiz.get("numero") {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// A SVC (`tpEmis` 6 ou 7, conforme a UF) pela configuracao, com a data de entrada e o motivo que o MOC manda.
fn contingencia(raiz: &mut Map<String, Value>, config: &Config, epec: bool) -> Result<(), Erro> {
    if !(epec || config.nfe.em_contingencia()) || !ausente(raiz, "tp_emis") {
        return Ok(());
    }
    let uf = raiz
        .get("emit")
        .and_then(|e| e.pointer("/endereco/uf"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    // o EPEC e' o tpEmis 4; a SVC, o 6 ou o 7 conforme a UF
    let tp = if epec {
        4
    } else {
        svc::svc_da_uf(&uf)?.tp_emis()
    };
    raiz.insert("tp_emis".into(), json!(tp));
    if let Some(e) = raiz.get("emissao").cloned() {
        completar(raiz, "dh_cont", e);
    }
    if ausente(raiz, "x_just") && config.nfe.motivo_contingencia.trim().is_empty() {
        return Err(Erro::Uso(
            "informe o motivo da contingencia: x_just no pedido ou [nfe].motivo_contingencia (15 a 255 caracteres)"
                .into(),
        ));
    }
    completar(raiz, "x_just", json!(config.nfe.motivo_contingencia.trim()));
    Ok(())
}

/// Entrega ao `f` o objeto `chave` do pedido (criando-o se nao veio) e o poe de volta. O que veio e nao e' objeto e' recusado: a
/// configuracao o cobriria, e a nota sairia sem dizer que o do pedido nao valeu.
fn com_objeto<R>(
    pai: &mut Map<String, Value>,
    chave: &str,
    f: impl FnOnce(&mut Map<String, Value>) -> R,
) -> Result<R, Erro> {
    let mut obj = match pai.remove(chave) {
        Some(Value::Object(o)) => o,
        None | Some(Value::Null) => Map::new(),
        Some(Value::String(s)) if s.trim().is_empty() => Map::new(),
        Some(_) => {
            return Err(Erro::Entrada(format!(
                "{chave}: esperado um objeto com os campos do emitente"
            )))
        }
    };
    let r = f(&mut obj);
    pai.insert(chave.into(), Value::Object(obj));
    Ok(r)
}

/// O `emit` do pedido: documento e nome do `[emitente]`, CRT, IE, fantasia e endereco do `[nfe]`.
fn completar_emitente(raiz: &mut Map<String, Value>, config: &Config) -> Result<(), Erro> {
    let (e, n) = (&config.emitente, &config.nfe);
    com_objeto(raiz, "emit", |emit| {
        let documento = if e.cnpj.is_empty() { &e.cpf } else { &e.cnpj };
        let simples = [
            ("documento", documento),
            ("nome", &e.nome),
            ("ie", &n.ie),
            ("fantasia", &n.fantasia),
        ];
        for (chave, valor) in simples {
            if let Some(v) = texto(valor) {
                completar(emit, chave, v);
            }
        }
        if n.crt != 0 {
            completar(emit, "crt", json!(n.crt));
        }
        let uf_ausente = com_objeto(emit, "endereco", |ender| {
            completar_endereco(ender, config);
            ausente(ender, "uf")
        })?;
        for (campo, onde, o_que) in [
            ("documento", "[emitente].cnpj", "o CNPJ ou CPF do emitente"),
            ("crt", "[nfe].crt", "o CRT do emitente"),
        ] {
            if ausente(emit, campo) {
                return Err(pedir(onde, &format!("emit.{campo}"), o_que));
            }
        }
        if uf_ausente {
            return Err(pedir("[nfe].uf", "emit.endereco.uf", "a UF do emitente"));
        }
        Ok(())
    })?
}

/// O Simples que recolhe o IBS e a CBS pelo regime regular (`[nfe].ibscbs_regular_desde`) leva o `tpRegimeIBSCBS` 1 na nota emitida
/// da data em diante, no fuso da UF (o do `dhEmi`). So' completa: o pedido que traz o campo, ou outro `crt`, manda.
fn no_regime_regular(raiz: &mut Map<String, Value>, config: &Config) {
    let fuso = rustnf::nfse::base::fuso_da_sigla(&config.nfe.uf);
    // sem fuso ou fora do formato nao ha' dia: a montagem recusa a emissao dizendo o que falta
    let dia = (raiz.get("emissao").and_then(Value::as_str))
        .and_then(|e| DateTime::parse_from_rfc3339(e.trim()).ok())
        .map(|d| d.with_timezone(&fuso).format("%Y-%m-%d").to_string());
    if !dia.is_some_and(|dia| config.nfe.simples_no_regular(&dia)) {
        return;
    }
    if let Some(emit) = raiz.get_mut("emit").and_then(Value::as_object_mut) {
        let crt = match emit.get("crt") {
            Some(Value::String(s)) => s.trim().parse().ok(),
            outro => outro.and_then(Value::as_u64),
        };
        if crt == Some(u64::from(config.nfe.crt)) {
            completar(emit, "tp_regime_ibscbs", json!(1));
        }
    }
}

fn completar_endereco(ender: &mut Map<String, Value>, config: &Config) {
    let (e, n) = (&config.emitente, &config.nfe);
    let a = &n.endereco;
    let cod = if a.cod_municipio.is_empty() {
        &e.municipio
    } else {
        &a.cod_municipio
    };
    for (chave, valor) in [
        ("logradouro", &a.logradouro),
        ("numero", &a.numero),
        ("complemento", &a.complemento),
        ("bairro", &a.bairro),
        ("cod_municipio", cod),
        ("municipio", &a.municipio),
        ("uf", &n.uf),
        ("cep", &a.cep),
        ("fone", &a.fone),
    ] {
        if let Some(v) = texto(valor) {
            completar(ender, chave, v);
        }
    }
}

/// Os numeros que o pedido da NF-e traz como texto ou inteiro: a serie que vai valer.
pub(crate) fn serie_do_pedido(serie: Option<&Value>) -> String {
    match serie {
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        _ => "1".to_string(),
    }
}

/// O ambiente em que a nota numera: o `tp_amb` do pedido, se ele o traz, senao o da configuracao.
pub(crate) fn ambiente_do_pedido(tp_amb: Option<&Value>, config: &Config) -> Ambiente {
    match tp_amb {
        Some(v) if *v == json!(1) || *v == json!("1") => Ambiente::Producao,
        Some(v) if *v == json!(2) || *v == json!("2") => Ambiente::Homologacao,
        _ => ambiente_de(&config.nfe.ambiente),
    }
}

/// Completa o pedido, le a NF-e e a confere (as regras do MOC e das NT, sem rede e sem gastar numero). `estrito`
/// recusa o pedido com campo que o leiaute nao conhece; sem ele, o campo e' ignorado e volta em
/// [`Preparada::desconhecidos`].
///
/// # Errors
///
/// [`Erro::Entrada`] e [`Erro::Uso`] como em [`completar_pedido`]; [`Erro::Recusa`] com o campo e o codigo da rejeicao
/// que a SEFAZ devolveria.
pub fn preparar(
    config: &Config,
    notas: Option<&NotasNfe>,
    pedido: Value,
    agora: DateTime<Utc>,
    estrito: bool,
    epec: bool,
) -> Result<Preparada, Erro> {
    let p = completar_e_ler(config, notas, pedido, agora, estrito, epec)?;
    let rejeicoes = montagem::conferir(&p.nota);
    if !rejeicoes.is_empty() {
        return Err(Erro::recusa("", rejeicoes.join("; ")));
    }
    Ok(p)
}

/// O [`preparar`] sem a conferencia das regras: o pedido completado e lido, mesmo que a SEFAZ o fosse recusar (a
/// previsao do que muda nos proximos dias vale tambem para a nota que hoje e' recusada).
pub(crate) fn completar_e_ler(
    config: &Config,
    notas: Option<&NotasNfe>,
    mut pedido: Value,
    agora: DateTime<Utc>,
    estrito: bool,
    epec: bool,
) -> Result<Preparada, Erro> {
    // a serie do pedido (ou a da configuracao) e' a que numera
    let serie = if ausente_no(&pedido, "serie") {
        config.nfe.serie.clone()
    } else {
        serie_do_pedido(pedido.get("serie"))
    };
    let ambiente = ambiente_do_pedido(pedido.get("tp_amb"), config);
    let proximo = notas
        .map(|n| n.proximo_numero(ambiente, &serie))
        .transpose()?;
    completar_pedido(&mut pedido, config, proximo, agora, epec)?;
    let desconhecidos = montagem::campos_desconhecidos(&pedido);
    if estrito {
        if let Some(primeiro) = desconhecidos.first() {
            return Err(Erro::recusa(
                primeiro.clone(),
                format!(
                    "campo desconhecido no pedido: {} (confira o nome em docs/NFE_PEDIDO.md)",
                    desconhecidos.join(", ")
                ),
            ));
        }
    }
    let nota = montagem::nota_de_json(&pedido)?;
    Ok(Preparada {
        serie: nota.serie.to_string(),
        numero: nota.numero.max(0) as u64,
        pedido,
        nota,
        desconhecidos,
    })
}

/// O pedido nao traz o campo (nao existe, `null` ou texto vazio)?
pub(crate) fn ausente_no(pedido: &Value, chave: &str) -> bool {
    pedido.as_object().is_none_or(|o| ausente(o, chave))
}

/// A NF-e montada a partir do pedido, SEM assinar, sem rede e sem gravar nada.
#[derive(Debug, Clone)]
pub struct Montado {
    /// O XML da `NFe` (sem `Signature`).
    pub xml: String,
    /// A chave de acesso.
    pub chave: String,
    /// Serie.
    pub serie: String,
    /// Numero.
    pub numero: u64,
    /// Os totais do `ICMSTot`, em texto.
    pub totais: std::collections::BTreeMap<String, String>,
    /// Os avisos da montagem.
    pub avisos: Vec<Aviso>,
    /// Campos do pedido que o leiaute nao conhece (ignorados).
    pub desconhecidos: Vec<String>,
}

/// Completa o pedido, confere e monta o XML da NF-e, com o relogio do sistema. Nao assina, nao envia e NAO reserva o
/// numero: o que a pasta diz e' so' o proximo livre, e o `cNF` sorteado muda a cada chamada.
///
/// # Errors
///
/// Os de [`preparar`].
pub fn montar_pedido(
    config: &Config,
    notas: Option<&NotasNfe>,
    mut pedido: Value,
    estrito: bool,
) -> Result<Montado, Erro> {
    // a conferencia da nota em EPEC que se corrige e' a dela, com a chave que ja existe
    let corrige = match (notas, pedido.as_object_mut()) {
        (Some(notas), Some(raiz)) => super::correcao::para_conferir(config, notas, raiz)?,
        _ => None,
    };
    let p = preparar(config, notas, pedido, Utc::now(), estrito, false)?;
    let m = montagem::montar(&p.nota)?;
    if let Some((r, antes)) = &corrige {
        super::correcao::como_o_epec_registrou(r, antes, &m.xml)?;
    }
    Ok(Montado {
        xml: m.xml,
        chave: m.chave,
        serie: p.serie,
        numero: p.numero,
        totais: m.totais,
        avisos: m.avisos,
        desconhecidos: p.desconhecidos,
    })
}

/// Os avisos da montagem em JSON: codigo, item e texto.
#[must_use]
pub fn avisos_json(avisos: &[Aviso]) -> Value {
    Value::Array(
        avisos
            .iter()
            .map(|a| json!({"codigo": a.tipo.codigo(), "item": a.item, "mensagem": a.mensagem}))
            .collect(),
    )
}

/// O resultado da conferencia em JSON: `ok`, `chave`, `serie`, `numero`, `totais`, `avisos` (e `campos_desconhecidos`)
/// se o pedido monta; a recusa (`codigo`, `mensagem`, `campo`) com `ok: false` se nao.
#[must_use]
pub fn conferencia_json(r: &Result<Montado, Erro>) -> Value {
    match r {
        Ok(m) => {
            let mut v = json!({
                "ok": true,
                "chave": m.chave,
                "serie": m.serie,
                "numero": m.numero,
                "totais": m.totais,
                "avisos": avisos_json(&m.avisos),
            });
            if !m.desconhecidos.is_empty() {
                v["campos_desconhecidos"] = json!(m.desconhecidos);
            }
            v
        }
        Err(e) => {
            let mut v = e.envelope()["erro"].clone();
            v["ok"] = json!(false);
            v
        }
    }
}

/// O `dhEmi` que a emissao usa quando o pedido nao traz o seu (agora, menos a folga do relogio), em Brasilia.
pub(crate) fn emissao_agora(config: &Config, agora: DateTime<Utc>) -> String {
    iso(agora - Duration::seconds(i64::from(config.sefin.folga_relogio_s)))
}
