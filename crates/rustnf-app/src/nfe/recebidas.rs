// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os documentos RECEBIDOS: a distribuicao de DF-e do Ambiente Nacional (as NF-e em que o CNPJ da empresa e' o
//! destinatario, e os eventos delas) e a manifestacao do destinatario. A biblioteca decide o proximo NSU e quando esperar;
//! esta camada grava os documentos e o cursor na pasta `nfe/recebidas` e diz o resultado em palavras.
//!
//! O que sai da maquina: [`sincronizar`], [`baixar`] e [`manifestar`] falam com o Ambiente Nacional; [`listar`] e
//! [`cursor`] so' leem a pasta.
//!
//! A regra do Ambiente Nacional (NT 2014.002 v1.02d, item 3, texto do servico e nota 1 da tabela de documentos): o destinatario so' recebe a NF-e COMPLETA depois de
//! manifestar (ciencia, confirmacao ou operacao nao realizada); antes disso recebe o resumo. O desconhecimento nao libera
//! a nota. Por isso [`baixar`] tem a opcao de dar a ciencia antes.

use chrono::{DateTime, Utc};
use rustnf::nfe::sefaz::dfe::SituacaoResumo;
use rustnf::nfe::sefaz::dfe::{
    Conteudo, Cursor, DesfechoDfe, Doc, ErroSincronizacao, Espera, FaixaNsu, ResultadoDfe,
};
use rustnf::nfe::sefaz::evento::{Manifestacao, TipoManifestacao};
use rustnf::nfe::sefaz::{ResultadoEvento, Transporte};
use rustnf::nfe::vigencias::Ambiente;
use rustnf::texto::quantas;
use serde_json::{json, Value};

use super::resposta::{erro_do_evento, json_do_evento};
use super::{chave_limpa, Contexto};
use crate::erro::Erro;
use crate::notas::nfe::{NotasNfe, NotasRecebidas, ParaReler, Recebida, SituacaoRecebida};
use crate::notas::{chave_dfe_da_busca, sem_acento, ErroNotas};

/// Quantos lotes (de ate 50 documentos) uma sincronizacao le por chamada, se a pessoa nao disser.
pub const LOTES_PADRAO: usize = 20;
/// O maximo de lotes que uma chamada aceita.
pub const LOTES_MAXIMO: usize = 200;
/// Quantos documentos ilegiveis (que nao abriram) cada sincronizacao tenta reler.
const RELEITURAS: usize = 10;

/// O CNPJ (ou CPF) da empresa, que e' o interessado da distribuicao e o autor da manifestacao.
fn interessado(config: &crate::config::Config) -> Result<String, Erro> {
    let e = &config.emitente;
    let doc: String = [&e.cnpj, &e.cpf]
        .into_iter()
        .find(|d| !d.trim().is_empty())
        // o CNPJ pode ter letras (IN RFB 2.229/2024)
        .map(|d| {
            d.chars()
                .filter(char::is_ascii_alphanumeric)
                .map(|c| c.to_ascii_uppercase())
                .collect()
        })
        .unwrap_or_default();
    if doc.is_empty() {
        return Err(Erro::Uso(
            "informe o CNPJ da empresa em [emitente].cnpj do arquivo de configuracao: e' ele quem recebe os documentos"
                .into(),
        ));
    }
    Ok(doc)
}

fn ambiente_do(config: &crate::config::Config) -> (&'static str, Ambiente) {
    if config.nfe.ambiente == "producao" {
        ("producao", Ambiente::Producao)
    } else {
        ("homologacao", Ambiente::Homologacao)
    }
}

fn pasta_de<'a, T: Transporte>(ctx: &Contexto<'a, T>) -> Result<NotasRecebidas, Erro> {
    Ok(ctx.pasta()?.recebidas()?)
}

/// Quantos documentos de cada tipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Contagem {
    /// `resNFe`.
    pub resumos: usize,
    /// `procNFe`.
    pub notas: usize,
    /// `resEvento` e `procEventoNFe`.
    pub eventos: usize,
    /// Outro esquema.
    pub outros: usize,
    /// Nao abriram: ficam para reler.
    pub ilegiveis: usize,
}

impl Contagem {
    fn de(docs: &[Doc]) -> Self {
        let mut c = Self::default();
        for d in docs {
            match d.conteudo {
                Conteudo::ResumoNfe(_) => c.resumos += 1,
                Conteudo::Nfe(_) => c.notas += 1,
                Conteudo::ResumoEvento(_) | Conteudo::Evento(_) => c.eventos += 1,
                Conteudo::Ilegivel { .. } => c.ilegiveis += 1,
                Conteudo::OutroEsquema | _ => c.outros += 1,
            }
        }
        c
    }

    /// O total.
    #[must_use]
    pub fn total(&self) -> usize {
        self.resumos + self.notas + self.eventos + self.outros + self.ilegiveis
    }

    fn em_palavras(&self) -> String {
        let partes: Vec<String> = [
            (self.resumos, "resumo de NF-e", "resumos de NF-e"),
            (self.notas, "NF-e completa", "NF-e completas"),
            (self.eventos, "evento", "eventos"),
            (self.outros, "de outro tipo", "de outro tipo"),
            (
                self.ilegiveis,
                "que nao abriu (sera relido)",
                "que nao abriram (serao relidos)",
            ),
        ]
        .into_iter()
        .filter(|(n, ..)| *n > 0)
        .map(|(n, um, varios)| quantas(n, um, varios))
        .collect();
        if partes.is_empty() {
            String::new()
        } else {
            format!(" ({})", partes.join(", "))
        }
    }

    fn para_json(&self) -> Value {
        json!({
            "resumos": self.resumos, "notas": self.notas, "eventos": self.eventos,
            "outros": self.outros, "ilegiveis": self.ilegiveis,
        })
    }
}

fn nome_do_desfecho(d: &DesfechoDfe) -> &'static str {
    match d {
        DesfechoDfe::Parcial => "parcial",
        DesfechoDfe::EmDia => "em_dia",
        DesfechoDfe::Localizado => "localizado",
        DesfechoDfe::NaoLocalizado => "nao_localizado",
        DesfechoDfe::Aguarde { .. } => "aguarde",
        DesfechoDfe::ConsumoIndevido { .. } => "consumo_indevido",
        DesfechoDfe::Rejeitada { .. } => "rejeitada",
        DesfechoDfe::Indisponivel => "indisponivel",
        // desfecho novo da biblioteca: a frase dela diz o que houve
        _ => "outro",
    }
}

/// A hora de Brasilia (`HH:MM`) de um instante: o Ambiente Nacional conta em horas, e a frase e' para quem trabalha no
/// horario do pais.
fn hora_de_brasilia(t: DateTime<Utc>) -> String {
    t.with_timezone(&rustnf::nfse::base::brasilia())
        .format("%H:%M")
        .to_string()
}

/// O erro da pasta que nao guardou a espera mandada pelo Ambiente Nacional: sem a hora na pasta, so' esta frase a sabe, e
/// quem busca antes dela bloqueia o CNPJ.
pub(super) fn sem_guardar_a_espera(e: ErroNotas, ate: Option<DateTime<Utc>>) -> Erro {
    let e = Erro::from(e);
    match ate {
        None => e,
        Some(ate) => Erro::Entrada(format!(
            "{}. O Ambiente Nacional mandou esperar, e a pasta nao guardou a hora: nao busque de novo antes das {} (horario de \
             Brasilia), ou ele bloqueia o CNPJ por uma hora.",
            e.mensagem().trim_end_matches('.'),
            // a frase nao tem segundos: o minuto seguinte, para nunca mandar antes da hora
            hora_de_brasilia(ate + chrono::Duration::seconds(59))
        )),
    }
}

/// O erro que veio depois de o cursor passar por faixas que o Ambiente Nacional ja nao guarda: so' ele ainda as conhece.
#[allow(clippy::wildcard_enum_match_arm)] // o `Erro` da aplicacao, nao uma resposta da SEFAZ
pub(super) fn com_as_faixas(e: &Erro, irrecuperaveis: &[FaixaNsu]) -> Erro {
    if irrecuperaveis.is_empty() {
        return e.clone();
    }
    let faixas: Vec<String> = (irrecuperaveis.iter())
        .map(|f| format!("{} a {}", f.inicio, f.fim))
        .collect();
    let frase = format!(
        "{}. Antes da falha, o Ambiente Nacional ja nao guardava os NSU {}: o que estava neles nao pode mais ser baixado.",
        e.mensagem().trim_end_matches('.'),
        faixas.join(", ")
    );
    match e {
        Erro::Rede(_) => Erro::Rede(frase),
        Erro::Recusa { campo, .. } => Erro::recusa(campo.clone(), frase),
        _ => Erro::Entrada(frase),
    }
}

/// O erro do resultado da distribuicao: `None` se deu certo (inclusive "ainda nao e' hora", que nao e' falha).
fn erro_da_distribuicao(r: &ResultadoDfe, frase: &str) -> Option<Erro> {
    match &r.desfecho {
        DesfechoDfe::Parcial
        | DesfechoDfe::EmDia
        | DesfechoDfe::Localizado
        | DesfechoDfe::NaoLocalizado
        | DesfechoDfe::Aguarde { .. } => None,
        DesfechoDfe::ConsumoIndevido { .. } | DesfechoDfe::Rejeitada { .. } => {
            Some(Erro::recusa("", frase))
        }
        DesfechoDfe::Indisponivel | _ => Some(Erro::Rede(frase.to_string())),
    }
}

fn json_do_cursor(c: &Cursor, fila: &ParaReler, agora: DateTime<Utc>) -> Value {
    json!({
        "ult_nsu": c.ult_nsu.to_string(),
        "max_nsu": c.max_nsu.map(|n| n.to_string()),
        "espera_ate": c.espera_a_mostrar(agora).map(|e| e.ate.to_rfc3339()),
        "lacunas": c.lacunas.iter().map(|f| json!([f.inicio.to_string(), f.fim.to_string()])).collect::<Vec<_>>(),
        "ilegiveis": fila.a_reler,
        "ilegiveis_sem_volta": fila.sem_volta,
    })
}

/// O resultado de [`sincronizar`] e o que ficou na pasta.
#[derive(Debug, Clone)]
pub struct Sincronizada {
    /// O resultado da biblioteca (com o cursor final).
    pub resultado: ResultadoDfe,
    /// Quantos documentos de cada tipo vieram (incluindo os relidos).
    pub contagem: Contagem,
    /// Quantos documentos que nao tinham aberto foram lidos agora.
    pub relidos: usize,
    /// A frase para a tela.
    pub frase: String,
    fila: ParaReler,
    agora: DateTime<Utc>,
}

impl Sincronizada {
    /// O JSON: `status`, `frase`, `cstat`, `lotes`, `documentos`, `tipos`, o cursor e as faixas fora do alcance.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let r = &self.resultado;
        let mut v = json!({
            "status": nome_do_desfecho(&r.desfecho),
            "frase": self.frase,
            "cstat": r.cstat,
            "motivo": r.motivo,
            "lotes": r.lotes,
            "documentos": self.contagem.total(),
            "tipos": self.contagem.para_json(),
            "relidos": self.relidos,
            "cursor": json_do_cursor(&r.cursor, &self.fila, self.agora),
        });
        if !r.irrecuperaveis.is_empty() {
            v["fora_do_alcance"] = json!(r
                .irrecuperaveis
                .iter()
                .map(|f| json!([f.inicio.to_string(), f.fim.to_string()]))
                .collect::<Vec<_>>());
        }
        v
    }

    /// O erro do resultado (`None` = deu certo, ou ainda nao e' hora de consultar).
    #[must_use]
    pub fn erro(&self) -> Option<Erro> {
        erro_da_distribuicao(&self.resultado, &self.frase)
    }
}

fn frase_da_sincronizacao(r: &ResultadoDfe, c: &Contagem) -> String {
    let total = c.total();
    let baixados = format!(
        "{} em {}{}",
        quantas(total, "documento baixado", "documentos baixados"),
        quantas(r.lotes, "lote", "lotes"),
        c.em_palavras()
    );
    let aviso_irrecuperavel = if r.irrecuperaveis.is_empty() {
        String::new()
    } else {
        " Houve NSU que o Ambiente Nacional ja nao guarda (so' guarda 90 dias): o que estava neles nao pode mais ser baixado."
            .to_string()
    };
    let corpo = match &r.desfecho {
        DesfechoDfe::Parcial => {
            format!("{baixados}; ainda ha mais na fila: rode de novo para continuar.")
        }
        DesfechoDfe::EmDia => {
            let quando = r
                .cursor
                .espera
                .map_or_else(String::new, |e| hora_de_brasilia(e.ate));
            format!(
                "{baixados}; a fila esta em dia. Consulte de novo so' depois das {quando} (horario de Brasilia): o Ambiente Nacional manda esperar uma hora."
            )
        }
        _ if total > 0 => format!("Antes de parar, {baixados}. {}", r.frase),
        DesfechoDfe::Localizado
        | DesfechoDfe::NaoLocalizado
        | DesfechoDfe::Aguarde { .. }
        | DesfechoDfe::ConsumoIndevido { .. }
        | DesfechoDfe::Rejeitada { .. }
        | DesfechoDfe::Indisponivel
        | _ => r.frase.clone(),
    };
    let falta = if !r.cursor.tem_lacunas() {
        String::new()
    } else if r.parou_no_que_falta.is_empty() {
        " Ainda falta documento no meio da fila, que esta busca nao trouxe: a proxima o pede de novo.".into()
    } else {
        format!(
            " Ainda falta documento no meio da fila, e a proxima busca o pede de novo. A de agora parou nele: {}.",
            r.parou_no_que_falta.trim_end_matches('.')
        )
    };
    format!("{corpo}{aviso_irrecuperavel}{falta}")
}

/// Baixa o que ha de novo: do ultimo NSU ate o fim da fila, respeitando a espera de uma hora e o bloqueio (656). Cada lote
/// e' gravado na pasta ANTES de o cursor andar; uma queda no meio refaz o mesmo lote, nunca pula um NSU. Os documentos que
/// nao abriram numa vez anterior sao relidos (`consNSU`).
///
/// `lotes`: no maximo quantos lotes ler nesta chamada (1 a [`LOTES_MAXIMO`]; sem valor, [`LOTES_PADRAO`]).
///
/// # Errors
///
/// [`Erro::Uso`] sem `[emitente].cnpj` ou sem pasta de notas; [`Erro::Recusa`] se o CNPJ nao e' valido; [`Erro::Entrada`] se a
/// pasta nao grava ou o cursor esta ilegivel. O que o Ambiente Nacional responde (espera, bloqueio, rejeicao) volta em
/// [`Sincronizada`].
pub async fn sincronizar<T: Transporte>(
    ctx: &Contexto<'_, T>,
    lotes: Option<usize>,
) -> Result<Sincronizada, Erro> {
    let lotes = lotes.unwrap_or(LOTES_PADRAO);
    if !(1..=LOTES_MAXIMO).contains(&lotes) {
        return Err(Erro::Uso(format!(
            "lotes: use de 1 a {LOTES_MAXIMO} (cada lote traz ate 50 documentos)"
        )));
    }
    let (documento, (ambiente, _)) = (interessado(ctx.config)?, ambiente_do(ctx.config));
    let pasta = pasta_de(ctx)?;
    let _so_esta = pasta.busca_exclusiva(ambiente, &documento)?;
    let cursor = pasta.cursor(ambiente, &documento)?;
    // a hora que a pasta ja tem nao se perde com a falha de depois
    let mut na_pasta = cursor.espera;
    let mut r = ctx
        .cliente
        .sincronizar(
            &documento,
            &cursor,
            |docs: &[Doc], novo: &Cursor| {
                pasta
                    .gravar_lote(ambiente, &documento, docs, novo)
                    .map_err(|e| {
                        let nova = novo.espera.filter(|x| na_pasta != Some(*x));
                        sem_guardar_a_espera(e, nova.map(|x| x.ate))
                    })?;
                na_pasta = novo.espera;
                Ok(())
            },
            lotes,
        )
        .await
        .map_err(|e| match e {
            ErroSincronizacao::Gravar(e) => e,
            ErroSincronizacao::GravarComFaixasPerdidas {
                erro,
                irrecuperaveis,
            } => com_as_faixas(&erro, &irrecuperaveis),
            ErroSincronizacao::Sefaz(e) => Erro::from(e),
            _ => Erro::Interno,
        })?;
    let mut contagem = Contagem::de(&r.documentos);
    let (relidos, bloqueio) = reler_ilegiveis(ctx, &pasta, &documento, ambiente, &r)
        .await
        .map_err(|e| com_as_faixas(&e, &r.irrecuperaveis))?;
    if let Some(b) = bloqueio {
        // o bloqueio vale para toda consulta: e' ele o fim desta chamada, com o que veio antes
        r = ResultadoDfe {
            lotes: r.lotes,
            documentos: r.documentos,
            repetidos: r.repetidos,
            irrecuperaveis: r.irrecuperaveis,
            parou_no_que_falta: r.parou_no_que_falta,
            ..b
        };
    }
    contagem.resumos += relidos.resumos;
    contagem.notas += relidos.notas;
    contagem.eventos += relidos.eventos;
    contagem.outros += relidos.outros;
    let frase = frase_da_sincronizacao(&r, &contagem);
    Ok(Sincronizada {
        fila: (pasta.para_reler()).map_err(|e| com_as_faixas(&e.into(), &r.irrecuperaveis))?,
        agora: ctx.agora,
        relidos: relidos.total(),
        resultado: r,
        contagem,
        frase,
    })
}

/// Tenta reler (`consNSU`) os documentos que nao abriram numa sincronizacao anterior. O `ultNSU` nao mexe; o bloqueio (656), se
/// vier, fica no cursor da pasta e volta com o que se leu antes dele.
async fn reler_ilegiveis<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pasta: &NotasRecebidas,
    documento: &str,
    ambiente: &str,
    feito: &ResultadoDfe,
) -> Result<(Contagem, Option<ResultadoDfe>), Erro> {
    let parado = matches!(
        feito.desfecho,
        DesfechoDfe::ConsumoIndevido { .. }
            | DesfechoDfe::Rejeitada { .. }
            | DesfechoDfe::Indisponivel
    );
    let mut lidos = Contagem::default();
    if parado {
        return Ok((lidos, None));
    }
    // os que chegaram NESTA sincronizacao ja foram tentados agora: ficam para a proxima
    let desta_vez: Vec<String> = feito
        .documentos
        .iter()
        .filter(|d| d.e_ilegivel())
        .map(|d| d.nsu.to_string())
        .collect();
    for texto in pasta
        .para_reler()?
        .a_reler
        .into_iter()
        .filter(|n| !desta_vez.contains(n))
        .take(RELEITURAS)
    {
        let Ok(nsu) = rustnf::nfe::sefaz::dfe::Nsu::ler(&texto) else {
            continue;
        };
        let r = ctx
            .cliente
            .distribuir_nsu(documento, &feito.cursor, nsu)
            .await?;
        if let DesfechoDfe::ConsumoIndevido { ate } = r.desfecho {
            pasta
                .gravar_lote(ambiente, documento, &[], &r.cursor)
                .map_err(|e| sem_guardar_a_espera(e, Some(ate)))?;
            return Ok((lidos, Some(r)));
        }
        if matches!(r.desfecho, DesfechoDfe::NaoLocalizado) {
            // saiu da distribuicao: vai para o fim da fila, e os outros tem a vez
            pasta.anotar_nao_localizado(&texto)?;
            continue;
        }
        if !matches!(r.desfecho, DesfechoDfe::Localizado) {
            // espera ou falha: o resto fica para a proxima vez. O recusado nao segura a fila
            if matches!(r.desfecho, DesfechoDfe::Rejeitada { .. }) {
                pasta.anotar_sem_abrir(&texto)?;
            }
            break;
        }
        let abertos: Vec<Doc> = r
            .documentos
            .into_iter()
            .filter(|d| !d.e_ilegivel())
            .collect();
        if abertos.is_empty() {
            pasta.anotar_sem_abrir(&texto)?;
            continue;
        }
        pasta.gravar_documentos(ambiente, &abertos)?;
        let c = Contagem::de(&abertos);
        lidos.resumos += c.resumos;
        lidos.notas += c.notas;
        lidos.eventos += c.eventos;
        lidos.outros += c.outros;
    }
    Ok((lidos, None))
}

/// O resultado de [`baixar`].
#[derive(Debug, Clone)]
pub struct Baixada {
    /// A chave pedida.
    pub chave: String,
    /// O resultado da biblioteca na ultima consulta.
    pub resultado: ResultadoDfe,
    /// A NF-e completa esta na pasta.
    pub completa: bool,
    /// A situacao da nota na pasta; `None` se ela nao esta.
    pub situacao: Option<SituacaoRecebida>,
    /// A ciencia da operacao registrada por este pedido (so' com `ciencia`).
    pub ciencia: Option<Manifestada>,
    /// A frase para a tela.
    pub frase: String,
    /// A ciencia foi registrada, e o que falhou depois dela: a pasta que nao a gravou ou a consulta da nota completa.
    pub aviso: Option<String>,
    /// O erro da consulta feita depois da ciencia registrada.
    pub falha: Option<Erro>,
    /// A pasta que nao se leu depois da ciencia: `completa` e `situacao` nao dizem nada, e a nota pode ter chegado.
    pub nao_leu: Option<Erro>,
}

impl Baixada {
    /// O JSON: `status`, `frase`, `chave`, `completa`, `situacao`, e a `ciencia` se foi dada. Com `pasta_nao_lida`, `completa` e
    /// `situacao` nao dizem nada: a nota pode ter chegado.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let mut v = json!({
            "status": nome_do_desfecho(&self.resultado.desfecho),
            "frase": self.frase,
            "chave": self.chave,
            "cstat": self.resultado.cstat,
            "completa": self.completa,
            "situacao": self.situacao.map(SituacaoRecebida::texto),
        });
        if let Some(c) = &self.ciencia {
            v["ciencia"] = c.para_json();
        }
        if let Some(aviso) = &self.aviso {
            v["aviso"] = json!(aviso);
        }
        if self.nao_leu.is_some() {
            v["pasta_nao_lida"] = json!(true);
        }
        v
    }

    /// O erro do resultado: nao localizada, sem a nota completa ou falha na consulta.
    #[must_use]
    pub fn erro(&self) -> Option<Erro> {
        if let Some(e) = self.ciencia.as_ref().and_then(Manifestada::erro) {
            return Some(e);
        }
        match &self.resultado.desfecho {
            DesfechoDfe::Localizado if self.completa => None,
            // a falha de depois da ciencia segue com o tipo dela (rede, pasta): nao e' recusa da nota
            DesfechoDfe::Localizado if self.falha.is_some() || self.nao_leu.is_some() => {
                let frase = self.frase.clone();
                self.falha.as_ref().or(self.nao_leu.as_ref()).map(|e| {
                    if matches!(e, Erro::Rede(_)) {
                        Erro::Rede(frase)
                    } else if matches!(e, Erro::Entrada(_)) {
                        Erro::Entrada(frase)
                    } else if matches!(e, Erro::Uso(_)) {
                        Erro::Uso(frase)
                    } else if matches!(e, Erro::NaoEncontrada(_)) {
                        Erro::NaoEncontrada(frase)
                    } else if let Erro::Recusa { campo, .. } = e {
                        Erro::recusa(campo.clone(), frase)
                    } else {
                        e.clone()
                    }
                })
            }
            DesfechoDfe::Localizado | DesfechoDfe::NaoLocalizado => {
                Some(Erro::recusa("chNFe", self.frase.clone()))
            }
            DesfechoDfe::Parcial
            | DesfechoDfe::EmDia
            | DesfechoDfe::Aguarde { .. }
            | DesfechoDfe::ConsumoIndevido { .. }
            | DesfechoDfe::Rejeitada { .. }
            | DesfechoDfe::Indisponivel
            | _ => erro_da_distribuicao(&self.resultado, &self.frase),
        }
    }
}

/// Uma consulta pela chave; grava o que veio e o cursor (que pode ter ganho a espera do 656).
async fn consultar_chave<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pasta: &NotasRecebidas,
    documento: &str,
    ambiente: &str,
    chave: &str,
) -> Result<ResultadoDfe, Erro> {
    let _so_esta = pasta.busca_exclusiva(ambiente, documento)?;
    let cursor = pasta.cursor(ambiente, documento)?;
    let r = ctx
        .cliente
        .distribuir_chave(documento, &cursor, chave)
        .await?;
    if matches!(
        r.desfecho,
        DesfechoDfe::Localizado | DesfechoDfe::ConsumoIndevido { .. }
    ) {
        // so' o 656 traz espera nova; a que ja estava na pasta segue nela
        let nova = (r.cursor.espera != cursor.espera)
            .then_some(r.cursor.espera)
            .flatten();
        pasta
            .gravar_lote(ambiente, documento, &r.documentos, &r.cursor)
            .map_err(|e| sem_guardar_a_espera(e, nova.map(|x| x.ate)))?;
    }
    Ok(r)
}

/// Baixa a NF-e de UMA chave (`consChNFe`). O Ambiente Nacional so' entrega a nota completa ao destinatario que ja
/// manifestou; antes disso vem so' o resumo. Com `ciencia`, e se a nota ainda nao tem manifestacao nesta pasta, registra a
/// ciencia da operacao (210210, um evento fiscal) e consulta de novo.
///
/// # Errors
///
/// [`Erro::Uso`] sem `[emitente].cnpj` ou sem pasta de notas; [`Erro::Recusa`] se a chave nao e' de NF-e; os da ciencia.
pub async fn baixar<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
    ciencia: bool,
) -> Result<Baixada, Erro> {
    let chave = chave_limpa(chave);
    let (documento, (ambiente, _)) = (interessado(ctx.config)?, ambiente_do(ctx.config));
    let pasta = pasta_de(ctx)?;
    let mut r = consultar_chave(ctx, &pasta, &documento, ambiente, &chave).await?;
    let mut dada = None;
    let mut falhou = None;
    // a que nao se le e' erro: sem saber o que ha na pasta, a ciencia pedida deixaria de sair calada
    let na_pasta = |p: &NotasRecebidas| match p.registro(&chave) {
        Ok(x) => Ok(Some(x)),
        Err(ErroNotas::NaoEncontrada | ErroNotas::ChaveInvalida) => Ok(None),
        Err(e) => Err(e),
    };
    if ciencia && matches!(r.desfecho, DesfechoDfe::Localizado) {
        if let Some(x) = na_pasta(&pasta)?.filter(|x| !x.completa && x.manifestacao.is_empty()) {
            let m = manifestar(ctx, &x.chave, TipoManifestacao::Ciencia, None).await?;
            let registrada = m.resultado.registrado();
            dada = Some(m);
            if registrada {
                // a ciencia ja esta registrada, e o erro da segunda consulta nao pode esconde-la: vai como aviso
                match consultar_chave(ctx, &pasta, &documento, ambiente, &chave).await {
                    Ok(nova) => r = nova,
                    Err(e) => falhou = Some(e),
                }
            }
        }
    }
    let (linha, nao_leu) = match na_pasta(&pasta) {
        Ok(x) => (x, None),
        Err(e) if dada.is_none() => return Err(e.into()),
        // a ciencia ja' foi pedida, e o erro da pasta nao pode esconde-la: vai como aviso
        Err(e) => (None, Some(e)),
    };
    let completa = linha.as_ref().is_some_and(|x| x.completa);
    let avisos: Vec<String> = (dada.as_ref().and_then(|m| m.aviso.as_ref()))
        .map(ToString::to_string)
        .into_iter()
        .chain(falhou.as_ref().map(|e| {
            format!(
                "a ciencia foi registrada, mas a busca da nota completa falhou: {}",
                e.mensagem()
            )
        }))
        .chain(nao_leu.as_ref().map(|e| {
            format!("a pasta de notas recebidas nao se leu agora ({e}): confira nela se a nota veio completa")
        }))
        .collect();
    let aviso = (!avisos.is_empty()).then(|| avisos.join(". "));
    let frase = frase_da_baixa(&r, completa, linha.as_ref(), dada.as_ref());
    let frase = match &aviso {
        // sem ler a pasta nao se sabe se veio o resumo ou a nota
        Some(a) if nao_leu.is_some() => {
            let ciencia = dada.as_ref().map_or_else(String::new, |m| {
                if m.resultado.registrado() {
                    "A ciencia foi registrada. ".into()
                } else {
                    format!(
                        "A ciencia da operacao NAO foi registrada: {} ",
                        m.resultado.frase
                    )
                }
            });
            format!("{ciencia}{} ATENCAO: {a}.", r.frase)
        }
        Some(a)
            if !completa && falhou.is_none() && matches!(r.desfecho, DesfechoDfe::Localizado) =>
        {
            format!("Veio so' o resumo: a nota completa chega na proxima sincronizacao (pode levar alguns minutos). ATENCAO: {a}.")
        }
        Some(a) if !completa && matches!(r.desfecho, DesfechoDfe::Localizado) => {
            format!("Veio so' o resumo. ATENCAO: {a}.")
        }
        // a nota veio, ou a consulta de depois diz outra coisa (a espera, a recusa): as duas aparecem
        Some(a) => format!("{frase} ATENCAO: {a}."),
        None => frase,
    };
    Ok(Baixada {
        chave,
        completa,
        situacao: linha.map(|x| x.situacao),
        ciencia: dada,
        resultado: r,
        frase,
        aviso,
        falha: falhou,
        nao_leu: nao_leu.map(Erro::from),
    })
}

fn frase_da_baixa(
    r: &ResultadoDfe,
    completa: bool,
    linha: Option<&Recebida>,
    ciencia: Option<&Manifestada>,
) -> String {
    match (&r.desfecho, completa, linha) {
        (DesfechoDfe::Localizado, true, _) => {
            "NF-e completa baixada e guardada na pasta de notas recebidas.".to_string()
        }
        (DesfechoDfe::Localizado, false, _) if ciencia.is_some_and(|c| !c.resultado.registrado()) => {
            format!(
                "Veio so' o resumo e a ciencia da operacao NAO foi registrada: {}",
                ciencia.map(|c| c.resultado.frase.as_str()).unwrap_or_default()
            )
        }
        (DesfechoDfe::Localizado, false, Some(x)) if x.manifestacao.is_empty() => {
            "Veio so' o resumo: o Ambiente Nacional so' entrega a NF-e completa a quem ja manifestou. Repita com --ciencia (registra a ciencia da operacao, um evento fiscal) ou manifeste antes."
                .to_string()
        }
        (DesfechoDfe::Localizado, false, Some(x)) if x.manifestacao == "210220" => {
            "Veio so' o resumo: o desconhecimento da operacao nao libera a NF-e completa (so' ciencia, confirmacao ou operacao nao realizada)."
                .to_string()
        }
        (DesfechoDfe::Localizado, false, _) => {
            "Veio so' o resumo mesmo depois da manifestacao: a nota completa chega na proxima sincronizacao (pode levar alguns minutos)."
                .to_string()
        }
        _ if ciencia.is_some_and(|c| c.resultado.registrado()) => {
            format!("A ciencia foi registrada. {}", r.frase)
        }
        _ => r.frase.clone(),
    }
}

/// O resultado de [`manifestar`] e o que ficou na pasta.
#[derive(Debug, Clone)]
pub struct Manifestada {
    /// A chave da NF-e.
    pub chave: String,
    /// O resultado da biblioteca (com o `procEventoNFe`, se registrada).
    pub resultado: ResultadoEvento,
    /// O `procEventoNFe` foi guardado na pasta dos recebidos.
    pub guardado: bool,
    /// A situacao da nota na pasta depois da manifestacao.
    pub situacao: Option<SituacaoRecebida>,
    /// O evento foi registrado e a pasta nao pode ser atualizada: o que dizer a pessoa.
    pub aviso: Option<super::AvisoDaPasta>,
}

/// O aviso da manifestacao registrada que a pasta nao guardou.
pub(crate) const AVISO_MANIFESTACAO_SEM_PASTA: &str =
    "a SEFAZ registrou a manifestacao, e ela vale, mas a pasta de notas nao pode ser atualizada e ainda mostra a situacao de \
     antes: quando a pasta voltar, peca a MESMA manifestacao de novo (a SEFAZ nao registra outra, e a pasta se acerta se ela \
     devolver a registrada)";

impl Manifestada {
    /// O JSON: o do evento mais `guardado`, `situacao` e, se houver, `aviso`.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let mut v = json_do_evento(&self.resultado);
        v["guardado"] = json!(self.guardado);
        v["situacao"] = json!(self.situacao.map(SituacaoRecebida::texto));
        if let Some(aviso) = &self.aviso {
            v["aviso"] = json!(aviso.to_string());
        }
        v
    }

    /// O erro do resultado (`None` = registrada).
    #[must_use]
    pub fn erro(&self) -> Option<Erro> {
        erro_do_evento(&self.resultado)
    }
}

/// Registra a manifestacao do destinatario (um EVENTO FISCAL no Ambiente Nacional): ciencia (210210), confirmacao
/// (210200), desconhecimento (210220) ou operacao nao realizada (210240, com justificativa de 15 a 255 caracteres). O
/// evento e' assinado com o certificado da empresa e vale a ultima manifestacao conclusiva (nao ha desfazer). O evento
/// registrado e' guardado ao lado da nota. A sequencia e' sempre 1 (MOC 7.00, 5.11); o que a pasta sabe da nota (cancelada,
/// denegada, a ultima manifestacao) confere o pedido antes da rede.
///
/// # Errors
///
/// [`Erro::Uso`] sem `[emitente].cnpj`, sem `[nfe].uf` ou sem pasta; [`Erro::Recusa`] se o pedido nao serve (justificativa,
/// combinacao que o Ambiente Nacional recusaria, certificado de outro CNPJ). O que o Ambiente Nacional responde volta em
/// [`Manifestada`].
pub async fn manifestar<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
    tipo: TipoManifestacao,
    justificativa: Option<&str>,
) -> Result<Manifestada, Erro> {
    let chave = chave_limpa(chave);
    let (documento, (ambiente, amb)) = (interessado(ctx.config)?, ambiente_do(ctx.config));
    let pasta = pasta_de(ctx)?;
    // a nota fora da pasta (ou a chave que a biblioteca vai recusar com a mensagem dela) segue sem as conferencias
    // locais; a pasta que nao abre NAO: antes ela virava "nota fora da pasta" e a manifestacao saia sem conferir a
    // situacao nem a manifestacao anterior
    let linha = match pasta.registro(&chave) {
        Ok(x) => Some(x),
        Err(crate::notas::ErroNotas::NaoEncontrada | crate::notas::ErroNotas::ChaveInvalida) => {
            None
        }
        Err(e) => return Err(e.into()),
    };
    let situacao_nfe = linha.as_ref().and_then(|x| match x.situacao {
        SituacaoRecebida::Cancelada => Some(SituacaoResumo::Cancelada),
        SituacaoRecebida::Denegada => Some(SituacaoResumo::Denegada),
        SituacaoRecebida::Resumo
        | SituacaoRecebida::Completa
        | SituacaoRecebida::Ciencia
        | SituacaoRecebida::Confirmada
        | SituacaoRecebida::Desconhecida
        | SituacaoRecebida::NaoRealizada => None,
    });
    let pedido = Manifestacao {
        documento: &documento,
        chave: &chave,
        tipo,
        justificativa,
        situacao_nfe,
        anterior: linha
            .as_ref()
            .and_then(|x| TipoManifestacao::de_codigo(&x.manifestacao)),
        uf_autor: &ctx.config.nfe.uf,
        ambiente: amb,
        quando: ctx.agora.fixed_offset(),
    };
    ctx.rota_de_terceiro(&chave);
    let r = ctx.cliente.manifestar(ctx.certificado, &pedido).await?;
    let antes = linha.map(|x| x.situacao);
    // o evento ja existe na SEFAZ: a pasta que nao grava vira aviso, e nao o erro de um pedido que nao saiu
    let (guardado, situacao, aviso) = match (&r.desfecho, r.proc_evento.as_deref()) {
        (rustnf::nfe::sefaz::DesfechoEvento::Registrado { protocolo, .. }, Some(proc)) => {
            match pasta
                .garantir_linha(&chave, ambiente)
                .and_then(|_| pasta.guardar_manifestacao(&chave, tipo.codigo(), protocolo, proc))
            {
                Ok(nova) => (true, Some(nova.situacao), None),
                Err(e) => (
                    false,
                    antes,
                    Some(super::AvisoDaPasta::novo(AVISO_MANIFESTACAO_SEM_PASTA, &e)),
                ),
            }
        }
        _ => (false, antes, None),
    };
    Ok(Manifestada {
        chave,
        resultado: r,
        guardado,
        situacao,
        aviso,
    })
}

/// O filtro de [`listar`].
#[derive(Debug, Clone, Default)]
pub struct FiltroRecebidas {
    /// So' as notas nesta situacao.
    pub situacao: Option<SituacaoRecebida>,
    /// So' as que casam com o texto: nome do emitente (sem acento), CNPJ/CPF dele ou chave.
    pub busca: String,
}

/// As NF-e recebidas da pasta, da mais recente para a mais antiga. So' le a pasta: nao usa a rede.
///
/// # Errors
///
/// [`Erro::Entrada`] se o indice esta ilegivel.
pub fn listar(notas: &NotasNfe, filtro: &FiltroRecebidas) -> Result<Vec<Recebida>, Erro> {
    let busca = sem_acento(filtro.busca.trim());
    let digitos: String = busca.chars().filter(char::is_ascii_digit).collect();
    // o CNPJ com letras, digitado com ou sem a pontuacao
    let documento: String = (busca.chars())
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let chave = chave_dfe_da_busca(&busca);
    let todas = notas.recebidas()?.listar()?;
    // com o CNPJ de letras achado, os digitos soltos dele trariam nota de outros; sem achar (`CNPJ 11.222...`, `NFe` + a chave), as
    // letras sao rotulo, e valem os digitos
    let com_letras = documento.len() >= 8
        && documento != digitos
        && !digitos.is_empty()
        && todas.iter().any(|r| r.emitente.contains(&documento));
    Ok(todas
        .into_iter()
        .filter(|r| filtro.situacao.is_none_or(|s| r.situacao == s))
        .filter(|r| {
            busca.is_empty()
                || sem_acento(&r.emitente_nome).contains(&busca)
                || chave.as_deref().is_some_and(|c| r.chave.contains(c))
                || (!digitos.is_empty()
                    && !com_letras
                    && (r.emitente.contains(&digitos) || r.chave.contains(&digitos)))
                || (com_letras && r.emitente.contains(&documento))
        })
        .collect())
}

/// O cursor da distribuicao e os documentos que nao abriram, como estao na pasta. So' le a pasta.
///
/// # Errors
///
/// [`Erro::Uso`] sem `[emitente].cnpj`; [`Erro::Entrada`] se o cursor esta ilegivel.
pub fn cursor(notas: &NotasNfe, config: &crate::config::Config) -> Result<Value, Erro> {
    let documento = interessado(config)?;
    let (ambiente, _) = ambiente_do(config);
    let pasta = notas.recebidas()?;
    let cursor = pasta.cursor(ambiente, &documento)?;
    let mut v = json_do_cursor(&cursor, &pasta.para_reler()?, Utc::now());
    v["ambiente"] = json!(ambiente);
    v["documento"] = json!(documento);
    Ok(v)
}

/// O que a pasta sabe da fila de distribuicao do interessado: quando se buscou pela ultima vez e se o Ambiente Nacional
/// mandou esperar. So' le a pasta; a biblioteca e' quem decide se uma busca pode sair ([`sincronizar`] nunca a contorna).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fila {
    /// A hora em que o cursor foi gravado pela ultima vez; `None` se este interessado nunca buscou.
    pub ultima_busca: Option<DateTime<Utc>>,
    /// A espera em vigor (so' se ainda nao passou).
    pub espera: Option<Espera>,
    /// Quantos documentos nao abriram, com os que o Ambiente Nacional nao tem mais.
    pub ilegiveis: usize,
}

/// A fila de distribuicao, como esta na pasta. So' le a pasta: nao usa a rede.
///
/// # Errors
///
/// [`Erro::Uso`] sem `[emitente].cnpj`; [`Erro::Entrada`] se o cursor esta ilegivel.
pub fn fila(
    notas: &NotasNfe,
    config: &crate::config::Config,
    agora: DateTime<Utc>,
) -> Result<Fila, Erro> {
    let documento = interessado(config)?;
    let (ambiente, _) = ambiente_do(config);
    let pasta = notas.recebidas()?;
    let cursor = pasta.cursor(ambiente, &documento)?;
    let ruins = pasta.para_reler()?;
    Ok(Fila {
        ultima_busca: pasta.cursor_gravado_em(ambiente, &documento)?,
        // a que passa de duas horas foi gravada com o relogio adiantado (a busca tambem a ignora)
        espera: cursor
            .espera
            .filter(|e| e.ate > agora && e.ate <= agora + chrono::Duration::hours(2)),
        ilegiveis: ruins.a_reler.len() + ruins.sem_volta.len(),
    })
}

/// O DANFE em PDF de uma NF-e recebida, a partir da nota COMPLETA guardada na pasta (com a marca de cancelada quando o
/// emitente a cancelou). O resumo nao e' uma nota: sem ela completa nao ha DANFE.
///
/// # Errors
///
/// [`Erro::NaoEncontrada`] se a nota nao esta na pasta; [`Erro::Recusa`] se so' ha o resumo; os de [`super::danfe_do_xml`].
pub fn danfe_da_recebida(
    notas: &NotasNfe,
    config: &crate::config::Config,
    chave: &str,
) -> Result<crate::impresso::Impresso, Erro> {
    let chave = chave_limpa(chave);
    let pasta = notas.recebidas()?;
    let r = pasta.registro(&chave)?;
    if !r.completa {
        return Err(Erro::recusa(
            "chNFe",
            "so' ha o resumo desta nota: baixe a nota completa para ter o DANFE",
        ));
    }
    super::danfe_do_xml(
        &pasta.ler_xml(&r.chave)?,
        config.nfe.canhoto,
        r.cancelada,
        None,
    )
}
