// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Operacoes sem I/O que a linha de comando, a API HTTP e o MCP compartilham: cada uma le a entrada ja em memoria,
//! chama a biblioteca e devolve o resultado. Nenhuma regra fiscal mora aqui.

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveTime, Utc};
use rustnf::danfse::{self, Opcoes, Situacao};
use rustnf::nfse::{self, base, Dps};
use rustnf::reforma::aliquotas::Publicadas;
use rustnf::reforma::calendario::{
    ano_da_reforma, com_inicio_fixo, inicio_cobranca, INICIO_COBRANCA_LEI,
};
use rustnf::reforma::previa::{self, EntradaBase, EntradaTributos};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::erro::Erro;

/// Pedido de `calcular`: a base de calculo e/ou os tributos do IBS/CBS.
///
/// `tributos` fica como JSON porque, quando `base` tambem vem, o campo `tributos.base` pode faltar e entao vale a
/// base do regime regular calculada.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operacao {
    /// Entrada de `reforma::previa::bases`.
    #[serde(default)]
    pub base: Option<EntradaBase>,
    /// Entrada de `reforma::previa::tributos`.
    #[serde(default)]
    pub tributos: Option<Value>,
}

/// Pedido de cancelamento (evento 101101).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoCancelamento {
    /// Chave de acesso da NFS-e (50 posicoes).
    pub chave: String,
    /// Codigo do motivo: 1, 2 ou 9.
    pub motivo: String,
    /// Justificativa.
    pub justificativa: String,
}

/// Pedido de registro de evento (os que o contribuinte pede, fora o cancelamento).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoEvento {
    /// Chave de acesso da NFS-e (50 posicoes).
    pub chave: String,
    /// Tipo do evento (`tpEvento`, 6 digitos).
    pub tipo: String,
    /// Codigo do motivo, nos eventos que o tem.
    #[serde(default)]
    pub motivo: String,
    /// Justificativa, nos eventos que a tem.
    #[serde(default)]
    pub justificativa: String,
}

/// Le o JSON de uma DPS.
///
/// # Errors
///
/// [`Erro::Entrada`] se o JSON nao servir.
pub fn ler_dps(texto: &str) -> Result<Dps, Erro> {
    Ok(serde_json::from_str(texto)?)
}

fn comparar(dado: &Value, modelo: &Value, caminho: &str, saida: &mut Vec<String>) {
    match (dado, modelo) {
        (Value::Object(d), Value::Object(m)) => {
            for (nome, valor) in d {
                let aqui = if caminho.is_empty() {
                    nome.clone()
                } else {
                    format!("{caminho}.{nome}")
                };
                match m.get(nome) {
                    Some(conhecido) => comparar(valor, conhecido, &aqui, saida),
                    None => saida.push(aqui),
                }
            }
        }
        (Value::Array(d), Value::Array(m)) => {
            for (i, (valor, conhecido)) in d.iter().zip(m).enumerate() {
                comparar(valor, conhecido, &format!("{caminho}[{i}]"), saida);
            }
        }
        _ => {}
    }
}

/// Os campos do JSON do `pedido` que a DPS nao le, em ordem alfabetica: nome que nao existe naquele lugar (erro de
/// digitacao, campo de outro grupo). A leitura da DPS os ignora em silencio; aqui eles sao apontados pelo caminho
/// (`tomador.endereco.cepp`, `valores.deducao.documentos[1].valor`). Pedido que nem chega a ser lido como DPS
/// devolve a lista vazia: quem diz esse erro e' a leitura.
#[must_use]
pub fn campos_desconhecidos(pedido: &Value) -> Vec<String> {
    // a DPS lida e escrita de volta traz todos os campos que ela conhece: o que sobra no pedido e' desconhecido
    let Ok(conhecido) =
        serde_json::from_value::<Dps>(pedido.clone()).and_then(|dps| serde_json::to_value(&dps))
    else {
        return Vec::new();
    };
    let mut saida = Vec::new();
    comparar(pedido, &conhecido, "", &mut saida);
    saida.sort();
    saida
}

/// Recusa o pedido que tem campo desconhecido, com o primeiro no `campo` e os demais na mensagem.
///
/// # Errors
///
/// [`Erro::Recusa`] quando [`campos_desconhecidos`] acha algum.
pub fn recusar_desconhecidos(pedido: &Value) -> Result<(), Erro> {
    let achados = campos_desconhecidos(pedido);
    let Some(primeiro) = achados.first() else {
        return Ok(());
    };
    let mensagem = if achados.len() == 1 {
        "campo desconhecido no pedido: confira o nome".to_string()
    } else {
        format!(
            "campo desconhecido no pedido: confira o nome (tambem: {})",
            achados[1..].join(", ")
        )
    };
    Err(Erro::recusa(primeiro.as_str(), mensagem))
}

/// Le o JSON de `calcular`.
///
/// # Errors
///
/// [`Erro::Entrada`] se o JSON nao servir.
pub fn ler_operacao(texto: &str) -> Result<Operacao, Erro> {
    Ok(serde_json::from_str(texto)?)
}

/// XML da DPS, nao assinado. As regras do Anexo I rodam na montagem.
///
/// # Errors
///
/// [`Erro::Recusa`] com o campo e o motivo.
pub fn montar_dps(dps: &Dps) -> Result<String, Erro> {
    Ok(nfse::montar(dps)?)
}

/// So' confere: monta e descarta o XML.
///
/// # Errors
///
/// [`Erro::Recusa`] com o campo e o motivo.
pub fn conferir_dps(dps: &Dps) -> Result<(), Erro> {
    montar_dps(dps).map(|_| ())
}

fn completar_base(tributos: &mut Value, bases: Option<&previa::Bases>) -> Result<(), Erro> {
    let Some(objeto) = tributos.as_object_mut() else {
        return Err(Erro::Entrada("\"tributos\" deve ser um objeto".into()));
    };
    if objeto.contains_key("base") {
        return Ok(());
    }
    let regular = bases.and_then(|b| b.regime_regular).ok_or_else(|| {
        Erro::recusa(
            "tributos.base",
            "ausente, e nao ha base do regime regular calculada para usar no lugar",
        )
    })?;
    objeto.insert("base".into(), serde_json::to_value(regular)?);
    Ok(())
}

/// Previa do IBS/CBS. A resposta traz `bases` e/ou `tributos` e o campo `recusado`: `true` quando a base calculada
/// registrou recusas de regra (`bases.erros`); a conta sai mesmo assim, para mostrar de onde vem o problema.
///
/// # Errors
///
/// [`Erro::Entrada`] se nao vier nem `base` nem `tributos`; [`Erro::Recusa`] se a biblioteca nao puder calcular.
pub fn calcular(op: &Operacao) -> Result<Value, Erro> {
    calcular_com(op, &Publicadas::new())
}

/// Como [`calcular`], com `padrao` como as aliquotas publicadas de `tributos` quando o pedido nao traz as suas
/// (`publicadas`). O que o pedido traz vale sobre o `padrao`.
///
/// # Errors
///
/// Os mesmos de [`calcular`].
pub fn calcular_com(op: &Operacao, padrao: &Publicadas) -> Result<Value, Erro> {
    // o inicio da cobranca fica o mesmo no calculo inteiro, mesmo que outra thread o troque agora
    com_inicio_fixo(|| calcular_fixo(op, padrao))
}

/// A base no ano de regime da data dos `tributos`: em janeiro e fevereiro de 2027 o PIS e a COFINS ainda se cobram e saem
/// da base, como em 2026. Sem a data, vale o ano que veio; o ano que nao e' o dela se recusa, porque a base e as aliquotas
/// sairiam de epocas diferentes.
fn no_ano_de_regime(base: &EntradaBase, tributos: Option<&Value>) -> Result<EntradaBase, Erro> {
    let mut base = base.clone();
    let data = tributos.and_then(|t| t["data"].as_str());
    // a data que nao serve e' recusada logo adiante, na conta dos tributos
    if let Some((data, Ok(regime))) = data.map(|d| (d.trim(), ano_da_reforma(d))) {
        if base.ano != regime && !data.starts_with(&base.ano.to_string()) {
            return Err(Erro::recusa(
                "base.ano",
                format!("{} nao e' o ano de tributos.data ({data})", base.ano),
            ));
        }
        base.ano = regime;
    }
    Ok(base)
}

/// So' o ano 2027, sem a data, nao diz se o mes e' de antes da cobranca, quando o PIS e a COFINS ainda saem da base: se a base
/// muda por isso, a resposta avisa.
fn aviso_do_ano_sem_a_data(
    e: &EntradaBase,
    tributos: Option<&Value>,
    feita: &previa::Bases,
) -> Result<Option<String>, Erro> {
    let inicio = inicio_cobranca();
    let tem_data = tributos.is_some_and(|t| t["data"].is_string());
    if tem_data || e.ano != INICIO_COBRANCA_LEI.year() || inicio == INICIO_COBRANCA_LEI {
        return Ok(None);
    }
    let antes = previa::bases(&EntradaBase {
        ano: e.ano - 1,
        ..e.clone()
    })?;
    Ok((antes.regime_regular != feita.regime_regular).then(|| {
        format!(
            "o PIS e a COFINS nao sairam da base: antes de {} eles ainda saem. Para uma data anterior, informe \
             tributos.data, ou o ano {}",
            inicio.format("%d/%m/%Y"),
            e.ano - 1
        )
    }))
}

fn calcular_fixo(op: &Operacao, padrao: &Publicadas) -> Result<Value, Erro> {
    if op.base.is_none() && op.tributos.is_none() {
        return Err(Erro::Entrada(
            "informe \"base\" e/ou \"tributos\" no JSON".into(),
        ));
    }
    let mut saida = Map::new();
    let base = op
        .base
        .as_ref()
        .map(|b| no_ano_de_regime(b, op.tributos.as_ref()))
        .transpose()?;
    let mut bases = base.as_ref().map(previa::bases).transpose()?;
    if let (Some(e), Some(b)) = (&base, &mut bases) {
        b.avisos
            .extend(aviso_do_ano_sem_a_data(e, op.tributos.as_ref(), b)?);
    }
    let mut recusado = false;
    if let Some(b) = &bases {
        recusado = !b.erros.is_empty();
        saida.insert("bases".into(), serde_json::to_value(b)?);
    }
    if let Some(t) = &op.tributos {
        let mut t = t.clone();
        completar_base(&mut t, bases.as_ref())?;
        let mut entrada: EntradaTributos = serde_json::from_value(t)?;
        if entrada.publicadas.is_none() && !padrao.is_empty() {
            entrada.publicadas = Some(padrao.clone());
        }
        saida.insert(
            "tributos".into(),
            serde_json::to_value(previa::tributos(&entrada)?)?,
        );
    }
    saida.insert("recusado".into(), Value::Bool(recusado));
    Ok(Value::Object(saida))
}

/// Situacao da NFS-e para o DANFSe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SituacaoNota {
    /// Nota valida.
    #[default]
    Valida,
    /// Marca d'agua de cancelada.
    Cancelada,
    /// Marca d'agua de substituida.
    Substituida,
}

impl SituacaoNota {
    /// Le `valida`, `cancelada` ou `substituida`.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] para qualquer outro texto.
    pub fn ler(texto: &str) -> Result<Self, Erro> {
        match texto {
            "valida" => Ok(Self::Valida),
            "cancelada" => Ok(Self::Cancelada),
            "substituida" => Ok(Self::Substituida),
            _ => Err(Erro::Entrada(
                "situacao: use valida, cancelada ou substituida".into(),
            )),
        }
    }
}

/// DANFSe em PDF a partir do XML da NFS-e autorizada. Pesado em CPU: dentro de servidor assincrono, rode em
/// `spawn_blocking`.
///
/// # Errors
///
/// [`Erro::Entrada`] se o XML nao for uma NFS-e legivel; [`Erro::Interno`] se o PDF nao sair.
pub fn gerar_danfse(xml: &str, situacao: SituacaoNota, canhoto: bool) -> Result<Vec<u8>, Erro> {
    let situacao = match situacao {
        SituacaoNota::Valida => Situacao::Valida,
        SituacaoNota::Cancelada => Situacao::Cancelada,
        SituacaoNota::Substituida => Situacao::Substituida,
    };
    let opcoes = Opcoes {
        situacao,
        canhoto,
        ..Opcoes::default()
    };
    Ok(danfse::pdf(xml, &opcoes)?)
}

/// Prepara a DPS para emitir: ambiente do servico e `dhEmi` com a folga do relogio quando o pedido nao traz, no fuso
/// do municipio emissor (o dia do `dhEmi` e da competencia padrao e' o do emitente).
pub fn preparar_emissao(dps: &mut Dps, ambiente: u8, folga_segundos: u32) {
    preparar_emissao_em(dps, ambiente, folga_segundos, Utc::now());
}

/// [`preparar_emissao`] com o relogio em `agora`.
fn preparar_emissao_em(dps: &mut Dps, ambiente: u8, folga_segundos: u32, agora: DateTime<Utc>) {
    dps.ambiente = ambiente;
    if dps.emissao.as_deref().is_some_and(|e| !e.trim().is_empty()) {
        return;
    }
    dps.emissao = Some(dh_emi(
        agora,
        folga_segundos,
        base::fuso_do_municipio(&dps.cmun_emissor.0),
        dps.competencia.as_deref(),
    ));
}

/// O `dhEmi` da nota emitida em `agora`, com a folga do relogio, no `fuso` em que o chamador conta o dia da competencia. Logo depois da
/// meia-noite a folga cai em ontem, e a `competencia` (`AAAA-MM-DD`) de hoje ficaria depois da emissao (E0015): ai' ele para na
/// meia-noite de hoje.
#[must_use]
pub fn dh_emi(
    agora: DateTime<Utc>,
    folga_segundos: u32,
    fuso: FixedOffset,
    competencia: Option<&str>,
) -> String {
    let agora = agora.with_timezone(&fuso);
    let hoje = agora.date_naive();
    let mut emissao = agora - Duration::seconds(i64::from(folga_segundos));
    let de_hoje = competencia.and_then(|c| c.trim().get(..10)) == Some(hoje.to_string().as_str());
    if emissao.date_naive() < hoje && de_hoje {
        let meia_noite = hoje.and_time(NaiveTime::MIN);
        if let Some(m) = meia_noite.and_local_timezone(agora.timezone()).single() {
            emissao = m;
        }
    }
    // CALADO-OK: os fusos do Brasil sao todos de hora cheia, e so' o de hora quebrada da' erro; vazio, a montagem poe a hora dela
    base::de_datahora(&emissao, "infDPS/dhEmi").unwrap_or_default()
}

/// Resumo curto, para a tela, do resultado de uma emissao/consulta/cancelamento (`Value` de `emissao`).
#[must_use]
pub fn resumo_texto(v: &Value) -> String {
    let campo = |nome: &str| v.get(nome).and_then(Value::as_str).unwrap_or("");
    let mut linhas = vec![campo("status").to_string()];
    let mut item = |rotulo: &str, valor: &str| {
        if !valor.is_empty() {
            linhas.push(format!("{rotulo}: {valor}"));
        }
    };
    // o cadastro que o pedido usou (cliente e servico por referencia)
    let usado = |objeto: &str, chave: &str, nome: &str| -> Option<String> {
        let o = v.get(objeto).filter(|o| o.is_object())?;
        let texto = |c: &str| o.get(c).and_then(Value::as_str).unwrap_or("");
        Some(format!("{} ({})", texto(chave), texto(nome)))
    };
    if let Some(t) = usado("cliente", "apelido", "nome") {
        item("cliente", &t);
    }
    if let Some(t) = usado("servico", "codigo", "descricao") {
        item("servico", &t);
    }
    item("chave", campo("chave"));
    item("dps", campo("id_dps"));
    if let Some(numero) = v.pointer("/nfse/numero").and_then(Value::as_str) {
        item("numero", numero);
    }
    if let Some(e) = v.get("evento").filter(|e| e.is_object()) {
        let dele = |nome: &str| e.get(nome).and_then(Value::as_str).unwrap_or("");
        item("evento", &format!("{} {}", dele("tipo"), dele("descricao")));
        item("sequencia", dele("sequencia"));
        item("processado em", dele("processado_em"));
        item("motivo", dele("motivo"));
    }
    match v.get("marcada").and_then(Value::as_bool) {
        Some(true) => item("pasta de notas", "nota marcada em analise fiscal"),
        Some(false) => item(
            "pasta de notas",
            "a nota nao foi marcada (nao esta na pasta como autorizada)",
        ),
        None => {}
    }
    item("mensagem", campo("frase"));
    if v.get("recuperada").and_then(Value::as_bool) == Some(true) {
        linhas.push("recuperada: a nota ja existia na Sefin".into());
    }
    if let Some(l) = v.get("recuperada_difere").and_then(Value::as_array) {
        let campos: Vec<&str> = l.iter().filter_map(Value::as_str).collect();
        linhas.push(format!(
            "ATENCAO: a nota que existe na Sefin com esta serie e este numero NAO e' a do pedido (difere em {}). O pedido nao foi \
             emitido: confira a nota e emita com outro numero",
            campos.join(", ")
        ));
    }
    for aviso in ["pedido_nao_fechado", "aviso_registro"] {
        if let Some(a) = v.get(aviso).and_then(Value::as_str) {
            linhas.push(format!("ATENCAO: {a}"));
        }
    }
    linhas.join("\n")
}

/// A resposta `{"ok": true}`.
#[must_use]
pub fn ok_simples() -> Value {
    json!({"ok": true})
}

#[cfg(test)]
mod testes {
    use super::*;

    /// `dhEmi` e competencia do pedido com a competencia dada, preparado no instante `agora` (UTC), com a folga em segundos.
    fn preparada(cmun: &str, competencia: Option<&str>, agora: &str, folga: u32) -> String {
        let mut dps: Dps = serde_json::from_value(json!({
            "cmun_emissor": cmun, "competencia": competencia
        }))
        .unwrap();
        let agora = DateTime::parse_from_rfc3339(agora).unwrap();
        preparar_emissao_em(&mut dps, 2, folga, agora.with_timezone(&Utc));
        dps.emissao.unwrap()
    }

    #[test]
    fn no_primeiro_minuto_do_dia_a_folga_do_relogio_nao_poe_a_emissao_antes_da_competencia() {
        // 00:00:30 de 02/01 em Sao Paulo
        let agora = "2027-01-02T03:00:30Z";
        let em = |competencia| preparada("3550308", competencia, agora, 60);
        assert_eq!(em(Some("2027-01-02")), "2027-01-02T00:00:00-03:00");
        // a competencia de antes aceita a emissao de ontem, e sem competencia ela e' o dia do dhEmi
        assert_eq!(em(Some("2027-01-01")), "2027-01-01T23:59:30-03:00");
        assert_eq!(em(None), "2027-01-01T23:59:30-03:00");
        // passada a folga, tudo como sempre
        let depois = preparada("3550308", Some("2027-01-02"), "2027-01-02T03:02:00Z", 60);
        assert_eq!(depois, "2027-01-02T00:01:00-03:00");
        // a folga de 1 hora abre a mesma janela por 1 hora
        let meia_hora = preparada("3550308", Some("2027-01-02"), "2027-01-02T03:30:00Z", 3600);
        assert_eq!(meia_hora, "2027-01-02T00:00:00-03:00");
    }

    #[test]
    fn a_meia_noite_e_a_do_municipio_de_quem_emite() {
        // 00:00:30 de 02/01 em Rio Branco (UTC-5); em Brasilia ja' sao 02:00:30
        let agora = "2027-01-02T05:00:30Z";
        assert_eq!(
            preparada("1200401", Some("2027-01-02"), agora, 60),
            "2027-01-02T00:00:00-05:00"
        );
    }

    #[test]
    fn a_emissao_que_o_pedido_traz_nao_muda() {
        let mut dps: Dps = serde_json::from_value(json!({
            "cmun_emissor": "3550308", "competencia": "2027-01-02", "emissao": "2027-01-02T08:00:00-03:00"
        }))
        .unwrap();
        preparar_emissao(&mut dps, 1, 60);
        assert_eq!(dps.emissao.as_deref(), Some("2027-01-02T08:00:00-03:00"));
        assert_eq!(dps.ambiente, 1);
    }
}
