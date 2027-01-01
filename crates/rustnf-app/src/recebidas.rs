// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As NFS-e RECEBIDAS: a distribuicao de DF-e do ADN (as notas e os eventos em que o titular do certificado e'
//! prestador, tomador ou intermediario). A biblioteca (`rustnf::nfse::adn`) decide o proximo NSU e quando esperar; esta
//! camada grava as notas e o cursor na pasta `recebidas` da pasta de notas ([`PastaRecebidas`]) e diz o resultado em
//! palavras.
//!
//! O que sai da maquina: so' [`sincronizar`], e so' LE (`GET`): nenhum evento e' registrado no ADN. [`listar`],
//! [`mostrar`], [`cursor`] e [`danfse`] so' leem a pasta.
//!
//! # Numeracao da DPS
//!
//! A nota que o titular emitiu por OUTRO meio (papel emitente, chave fora da pasta de emitidas) usou um numero de DPS que
//! esta pasta nao conhece. Se a serie e' a do `[emitente]` e o numero alcanca o proximo da pasta, [`sincronizar`] avisa em
//! palavras que a proxima emissao pode ser recusada por numero ja usado (E0014, `nfse::sefin::JA_EXISTE`) e NAO mexe na
//! numeracao: quem decide e' a pessoa (`rustnf notas numero --proximo`). A serie e o numero vem da DPS dentro da nota
//! (`infDPS/serie` e `infDPS/nDPS`, `nfse::leitura::ler_nfse`).

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use rustnf::nfse::adn::{ConteudoAdn, DesfechoAdn, DocAdn, FaixaNsuAdn};
use serde_json::{json, Value};

use crate::config::Emitente;
use crate::emissao::Emissor;
use crate::erro::Erro;
use crate::notas::recebidas::{Papel, PastaRecebidas, Recebida, SituacaoRecebida};
use crate::notas::{sem_acento, ErroNotas, Notas};
use crate::nucleo::{self, SituacaoNota};

/// Quantos lotes uma sincronizacao le por chamada, se a pessoa nao disser.
pub const LOTES_PADRAO: usize = 20;
/// O maximo de lotes que uma chamada aceita.
pub const LOTES_MAXIMO: usize = 200;

/// A chave de acesso como a pessoa a cola: so' letras e digitos, em maiusculas.
fn chave_limpa(chave: &str) -> String {
    chave
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// A hora de Brasilia: o ADN conta em horas, e quem usa trabalha no horario do pais.
fn em_brasilia(t: DateTime<Utc>) -> DateTime<FixedOffset> {
    t.with_timezone(&rustnf::nfse::base::brasilia())
}

/// Quantos documentos de cada tipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Contagem {
    /// NFS-e.
    pub notas: usize,
    /// Eventos das notas.
    pub eventos: usize,
    /// Outro tipo (DPS, pedido de registro de evento, tipo novo).
    pub outros: usize,
    /// Os que nao abriram ou nao foram lidos: ficam guardados como vieram.
    pub crus: usize,
}

/// Em quantas das notas o titular figura como cada papel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Papeis {
    /// Como emitente.
    pub emitente: usize,
    /// Como tomador.
    pub tomador: usize,
    /// Como intermediario.
    pub intermediario: usize,
    /// Em nenhum dos tres.
    pub outro: usize,
}

impl Contagem {
    fn de(docs: &[DocAdn]) -> (Self, Papeis) {
        let (mut c, mut p) = (Self::default(), Papeis::default());
        for d in docs {
            match &d.conteudo {
                ConteudoAdn::Nfse { papel, .. } => {
                    c.notas += 1;
                    match Papel::from(*papel) {
                        Papel::Emitente => p.emitente += 1,
                        Papel::Tomador => p.tomador += 1,
                        Papel::Intermediario => p.intermediario += 1,
                        Papel::Outro => p.outro += 1,
                    }
                }
                ConteudoAdn::Evento(_) => c.eventos += 1,
                ConteudoAdn::Cru { .. } => c.crus += 1,
                _ => c.outros += 1,
            }
        }
        (c, p)
    }

    /// O total.
    #[must_use]
    pub fn total(&self) -> usize {
        self.notas + self.eventos + self.outros + self.crus
    }
}

fn nome_do_desfecho(d: &DesfechoAdn, ha_mais: bool) -> &'static str {
    match d {
        DesfechoAdn::Localizados if ha_mais => "parcial",
        DesfechoAdn::Localizados => "localizados",
        DesfechoAdn::NenhumDocumento { .. } => "em_dia",
        DesfechoAdn::Aguarde { .. } => "aguarde",
        DesfechoAdn::Rejeitada { .. } => "rejeitada",
        DesfechoAdn::Certificado { .. } => "certificado",
        DesfechoAdn::Indisponivel => "indisponivel",
        // desfecho novo da biblioteca: a frase dela diz o que houve
        _ => "outro",
    }
}

/// O resultado de [`sincronizar`] e o que ficou na pasta.
#[derive(Debug, Clone)]
pub struct Sincronizada {
    /// O desfecho da ultima chamada ao ADN (ou "ainda nao e' hora", sem chamada).
    pub desfecho: DesfechoAdn,
    /// A frase para a tela: sem URL e sem corpo de resposta, com o que fazer.
    pub frase: String,
    /// Quantos lotes foram lidos.
    pub lotes: usize,
    /// Quantos documentos novos de cada tipo vieram.
    pub tipos: Contagem,
    /// Em quantas das notas novas o titular figura como cada papel.
    pub papeis: Papeis,
    /// Avisos em palavras (a numeracao da DPS), para mostrar antes de qualquer outra coisa.
    pub avisos: Vec<String>,
    /// A leitura parou em `lotes` com a fila ainda andando: chame de novo.
    pub ha_mais: bool,
    /// Ate quando o ADN manda esperar, em hora de Brasilia (so' se a fila esta em dia ou ainda nao e' hora).
    pub espera_ate: Option<DateTime<FixedOffset>>,
    /// O ultimo NSU que o cursor cobre.
    pub ult_nsu: u64,
    /// Faixas de NSU grandes demais para o cursor: confira com quem usa o mesmo certificado.
    pub fora_do_alcance: Vec<FaixaNsuAdn>,
    /// Os NSU dos documentos que nao abriram: ficam em `recebidas/outros`.
    pub crus: Vec<u64>,
    /// Com `desde` ([`sincronizar_desde`]): onde a distribuicao comecou, em palavras.
    pub comeco: Option<String>,
}

impl Sincronizada {
    /// O JSON: `status`, `frase`, `lotes`, `documentos`, `tipos`, `papeis`, `avisos`, `ha_mais`, `espera_ate` e o cursor.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let mut v = json!({
            "status": nome_do_desfecho(&self.desfecho, self.ha_mais),
            "frase": self.frase,
            "lotes": self.lotes,
            "documentos": self.tipos.total(),
            "tipos": {
                "notas": self.tipos.notas,
                "eventos": self.tipos.eventos,
                "outros": self.tipos.outros,
                "crus": self.tipos.crus,
            },
            "papeis": {
                "emitente": self.papeis.emitente,
                "tomador": self.papeis.tomador,
                "intermediario": self.papeis.intermediario,
                "outro": self.papeis.outro,
            },
            "avisos": self.avisos,
            "ha_mais": self.ha_mais,
            "espera_ate": self.espera_ate.map(|t| t.to_rfc3339()),
            "ult_nsu": self.ult_nsu.to_string(),
        });
        if let Some(c) = &self.comeco {
            v["comeco"] = json!(c);
        }
        if !self.crus.is_empty() {
            v["crus"] = json!(self
                .crus
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>());
        }
        if !self.fora_do_alcance.is_empty() {
            v["fora_do_alcance"] = json!(self
                .fora_do_alcance
                .iter()
                .map(|f| json!([f.inicio.to_string(), f.fim.to_string()]))
                .collect::<Vec<_>>());
        }
        v
    }

    /// O erro do resultado: `None` se deu certo, inclusive "ainda nao e' hora" (que nao e' falha). A recusa da consulta e a
    /// do certificado sao saida 3; sem resposta do ADN, saida 4.
    #[must_use]
    pub fn erro(&self) -> Option<Erro> {
        match &self.desfecho {
            DesfechoAdn::Rejeitada { .. } | DesfechoAdn::Certificado { .. } => {
                Some(Erro::recusa("", self.frase.clone()))
            }
            DesfechoAdn::Localizados
            | DesfechoAdn::NenhumDocumento { .. }
            | DesfechoAdn::Aguarde { .. } => None,
            _ => Some(Erro::Rede(self.frase.clone())),
        }
    }
}

/// O documento do titular como pedaco de nome de arquivo.
fn titular_de(emissor: &dyn Emissor) -> Result<String, Erro> {
    let t = chave_limpa(&emissor.titular());
    if t.is_empty() {
        return Err(Erro::Uso(
            "o certificado nao traz CNPJ nem CPF: nao ha de quem baixar as notas recebidas".into(),
        ));
    }
    Ok(t)
}

fn ambiente_de(emissor: &dyn Emissor) -> Result<&'static str, Erro> {
    match emissor.ambiente() {
        1 => Ok("producao"),
        2 => Ok("restrita"),
        _ => Err(Erro::Uso("ambiente da Sefin Nacional invalido".into())),
    }
}

/// A serie sem zeros a esquerda; `None` se nao e' um numero.
fn serie_normal(serie: &str) -> Option<u32> {
    serie.trim().parse().ok()
}

/// A numeracao de DPS usada FORA do programa: as notas do titular como emitente, que a pasta de emitidas nao tem, de DPS
/// da serie do `[emitente]` e de numero que alcanca o proximo da pasta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumeracaoFora {
    /// A serie da DPS (sem zeros a esquerda).
    pub serie: u32,
    /// O maior numero de DPS usado fora do programa.
    pub maior: u64,
    /// Quantas notas assim ha.
    pub quantas: usize,
}

impl NumeracaoFora {
    /// O numero que a proxima DPS da serie deve ter para nao repetir um usado fora: o seguinte ao maior.
    #[must_use]
    pub fn proximo(&self) -> u64 {
        // o nDPS vem de XML recebido: no maximo do u64 fica no maximo (antes, panico)
        self.maior.saturating_add(1)
    }

    /// O aviso em palavras, com o comando que ajusta a numeracao.
    #[must_use]
    pub fn aviso(&self) -> String {
        let mais = if self.quantas > 1 {
            format!(
                " (ha {} notas assim; esta e' a de maior numero)",
                self.quantas
            )
        } else {
            String::new()
        };
        format!(
            "a DPS serie {} numero {} foi usada fora do rustnf{mais}: a proxima emissao pode ser recusada por numero ja usado (E0014); ajuste a numeracao com `rustnf notas numero --serie {} --proximo {}`",
            self.serie,
            self.maior,
            self.serie,
            self.proximo()
        )
    }
}

/// A numeracao usada fora do programa, ou `None` se nao ha nota assim. Vem do indice inteiro (nao so' do ultimo lote): vale
/// ate a pessoa ajustar a numeracao, mesmo que a nota tenha chegado numa sincronizacao anterior. So' le a pasta.
///
/// # Errors
///
/// [`Erro::Entrada`] se o indice esta ilegivel.
///
/// `ambiente`: `producao` ou `restrita`; so' as notas dele contam.
pub fn numeracao_fora(
    notas: &Notas,
    emitente: &Emitente,
    ambiente: &str,
) -> Result<Option<NumeracaoFora>, Erro> {
    numeracao_da_pasta(&PastaRecebidas::abrir(notas)?, notas, emitente, ambiente)
}

/// A nota recebida diz, no XML guardado, que e' do outro ambiente: a nota de teste nao gasta a numeracao da producao.
fn e_do_outro_ambiente(pasta: &PastaRecebidas, chave: &str, ambiente: &str) -> bool {
    let outro = if ambiente == "producao" { "2" } else { "1" };
    // CALADO-OK: sem XML legivel ela conta como valida, e o aviso da numeracao aparece (a pessoa confere antes de aceitar)
    pasta
        .caminho_do_xml(chave)
        .ok()
        .and_then(|c| std::fs::read_to_string(c).ok())
        .and_then(|x| rustnf::nfse::leitura::ler_nfse(&x).ok())
        .is_some_and(|n| n.ambiente.trim() == outro)
}

fn numeracao_da_pasta(
    pasta: &PastaRecebidas,
    notas: &Notas,
    emitente: &Emitente,
    ambiente: &str,
) -> Result<Option<NumeracaoFora>, Erro> {
    let serie = Some(emitente.serie.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("1");
    let Some(normal) = serie_normal(serie) else {
        return Ok(None);
    };
    // o indice ilegivel e' erro, como nos outros caminhos (antes a conferencia sumia calada e a numeracao usada fora
    // do programa deixava de ser avisada)
    let proximo = notas.proximo_numero(serie)?;
    // o indice das emitidas se le' uma vez, e nao uma por nota recebida
    let emitidas: std::collections::HashSet<String> =
        notas.listar()?.into_iter().map(|r| r.chave).collect();
    let (mut maior, mut quantas) = (0_u64, 0_usize);
    for r in pasta.listar()? {
        if r.papel != Papel::Emitente || serie_normal(&r.serie_dps) != Some(normal) {
            continue;
        }
        let Ok(numero) = r.numero_dps.trim().parse::<u64>() else {
            continue;
        };
        // a nota que o programa emitiu esta na pasta de emitidas e ja conta na numeracao
        if emitidas.contains(&r.chave) {
            continue;
        }
        if numero >= proximo && !e_do_outro_ambiente(pasta, &r.chave, ambiente) {
            quantas += 1;
            maior = maior.max(numero);
        }
    }
    Ok((quantas > 0).then_some(NumeracaoFora {
        serie: normal,
        maior,
        quantas,
    }))
}

/// Baixa o que ha de novo: do ultimo NSU ate o fim da fila (ou `lotes` lotes), respeitando a espera de uma hora. SO' LE: nenhum
/// evento e' registrado no ADN. Cada lote e' gravado na pasta ANTES de o cursor andar (veja [`PastaRecebidas`]); uma queda
/// no meio refaz o mesmo lote, nunca pula um NSU. Antes da hora (o ADN mandou esperar) nao chama a rede.
///
/// `lotes`: no maximo quantos lotes ler nesta chamada (1 a [`LOTES_MAXIMO`]; sem valor, [`LOTES_PADRAO`]). `emitente` e' o
/// `[emitente]` da configuracao: so' a serie dele entra (o aviso da numeracao).
///
/// # Errors
///
/// [`Erro::Uso`] com `lotes` fora da faixa ou certificado sem CNPJ/CPF; [`Erro::Entrada`] se a pasta nao grava ou o cursor
/// esta ilegivel. O que o ADN responde (espera, recusa, sem resposta) volta em [`Sincronizada`].
pub async fn sincronizar(
    emissor: &dyn Emissor,
    notas: &Notas,
    emitente: &Emitente,
    lotes: Option<usize>,
) -> Result<Sincronizada, Erro> {
    let lotes = lotes.unwrap_or(LOTES_PADRAO);
    if !(1..=LOTES_MAXIMO).contains(&lotes) {
        return Err(Erro::Uso(format!(
            "lotes: use de 1 a {LOTES_MAXIMO} (cada lote traz ate 50 documentos)"
        )));
    }
    let titular = titular_de(emissor)?;
    let ambiente = ambiente_de(emissor)?;
    let pasta = PastaRecebidas::abrir(notas)?;
    let _so_esta = pasta.busca_exclusiva(ambiente, &titular)?;
    let mut cursor = pasta.cursor(ambiente, &titular)?;
    let r = emissor
        .sincronizar_recebidas(&mut cursor, lotes, &mut |docs, novo| {
            pasta.gravar_lote(ambiente, &titular, docs, novo)
        })
        .await?;
    let (tipos, papeis) = Contagem::de(&r.documentos);
    let espera_ate = match &r.desfecho {
        DesfechoAdn::Aguarde { ate } => Some(*ate),
        DesfechoAdn::NenhumDocumento { .. } => cursor.espera_ate,
        _ => None,
    }
    .map(em_brasilia);
    Ok(Sincronizada {
        avisos: numeracao_da_pasta(&pasta, notas, emitente, ambiente)?
            .map(|n| n.aviso())
            .into_iter()
            .collect(),
        crus: r.crus(),
        desfecho: r.desfecho,
        frase: r.frase,
        lotes: r.lotes,
        tipos,
        papeis,
        ha_mais: r.ha_mais,
        espera_ate,
        ult_nsu: cursor.ult_nsu,
        fora_do_alcance: r.irrecuperaveis,
        comeco: None,
    })
}

/// [`sincronizar`], e antes, com `desde` (`AAAA-MM-DD`), [`comecar_em`] nessa data (hoje = a data de Brasilia). O que
/// as tres faces (`rustnf recebidas sincronizar --desde`, `POST /recebidas/sincronizar` e `sincronizar_nfse_recebidas`)
/// chamam.
///
/// # Errors
///
/// [`Erro::Uso`] com a data que nao e' `AAAA-MM-DD`; os de [`comecar_em`] e de [`sincronizar`].
pub async fn sincronizar_desde(
    emissor: &dyn Emissor,
    notas: &Notas,
    emitente: &Emitente,
    lotes: Option<usize>,
    desde: Option<&str>,
) -> Result<Sincronizada, Erro> {
    let comeco = match desde.map(str::trim).filter(|d| !d.is_empty()) {
        None => None,
        Some(texto) => {
            let data = NaiveDate::parse_from_str(texto, "%Y-%m-%d")
                .ok()
                .filter(|_| texto.len() == 10)
                .ok_or_else(|| Erro::Uso("desde: use a data no formato AAAA-MM-DD".into()))?;
            let hoje = em_brasilia(Utc::now()).date_naive();
            Some(comecar_em(emissor, notas, data, hoje).await?)
        }
    };
    let mut s = sincronizar(emissor, notas, emitente, lotes).await?;
    s.comeco = comeco;
    Ok(s)
}

/// Comeca a distribuicao das NFS-e recebidas numa data, sem baixar o historico de antes: pergunta ao ADN o primeiro NSU
/// gerado para o titular nesse dia (`GET /DFe/PrimeiroNSU/{data}`) e poe o cursor logo antes dele. So' com o cursor que
/// ainda nao recebeu nada: o cursor nunca volta. A data e' a de GERACAO do NSU (quando o documento chegou ao ADN), quase
/// sempre a da emissao. Devolve a frase do que foi feito; a sincronizacao vem depois, como sempre.
///
/// # Errors
///
/// [`Erro::Uso`] se o cursor ja andou, a data e' futura ou o certificado nao traz CNPJ/CPF; [`Erro::NaoEncontrada`] se nao
/// ha documento gerado nesse dia; [`Erro::Rede`] com a recusa ou a falta de resposta do ADN; [`Erro::Entrada`] se a pasta
/// nao grava ou o cursor esta ilegivel.
pub async fn comecar_em(
    emissor: &dyn Emissor,
    notas: &Notas,
    data: NaiveDate,
    hoje: NaiveDate,
) -> Result<String, Erro> {
    if data > hoje {
        return Err(Erro::Uso(
            "desde: a data e' futura; use um dia ate hoje (AAAA-MM-DD)".into(),
        ));
    }
    let titular = titular_de(emissor)?;
    let ambiente = ambiente_de(emissor)?;
    let pasta = PastaRecebidas::abrir(notas)?;
    let antes = pasta.cursor(ambiente, &titular)?;
    if antes.ult_nsu != 0 || !antes.lacunas.is_empty() {
        return Err(Erro::Uso(format!(
            "desde: o cursor das recebidas ja esta no NSU {} e nunca volta; a data so' vale antes da primeira              sincronizacao (veja rustnf recebidas cursor)",
            antes.ult_nsu
        )));
    }
    let p = emissor.primeiro_nsu_recebidas(data).await;
    let r = p.resultado;
    let Some(nsu) = p.nsu else {
        return Err(match r.desfecho {
            DesfechoAdn::NenhumDocumento { .. } => Erro::NaoEncontrada(r.frase),
            _ => Erro::Rede(r.frase),
        });
    };
    if !pasta.comecar_em(ambiente, &titular, nsu)? {
        return Err(Erro::Uso(
            "desde: outra sincronizacao andou o cursor agora mesmo; ele nunca volta".into(),
        ));
    }
    Ok(format!(
        "{} A distribuicao comeca nele (os documentos de antes ficam fora).",
        r.frase
    ))
}

/// O filtro de [`listar`]. Sem nada preenchido, todas as notas.
#[derive(Debug, Clone, Default)]
pub struct FiltroRecebidas {
    /// So' as notas em que o titular tem este papel.
    pub papel: Option<Papel>,
    /// So' as notas nesta situacao.
    pub situacao: Option<SituacaoRecebida>,
    /// So' as notas de competencia a partir deste mes, `AAAA-MM` (inclusive).
    pub de: Option<String>,
    /// So' as notas de competencia ate este mes, `AAAA-MM` (inclusive).
    pub ate: Option<String>,
    /// So' as que casam com o texto: nome do emitente ou do tomador (sem acento), CPF/CNPJ ou chave.
    pub busca: String,
}

/// `AAAA-MM`, com mes de 1 a 12.
fn mes_valido(texto: &str) -> bool {
    let (ano, mes) = (texto.get(0..4), texto.get(5..7));
    texto.len() == 7
        && texto.get(4..5) == Some("-")
        && ano.is_some_and(|a| a.bytes().all(|b| b.is_ascii_digit()) && a >= "2000")
        && mes
            .and_then(|m| m.parse::<u32>().ok())
            .is_some_and(|m| (1..=12).contains(&m))
}

impl FiltroRecebidas {
    fn conferir(&self) -> Result<(), Erro> {
        for (nome, mes) in [("de", &self.de), ("ate", &self.ate)] {
            if mes.as_deref().is_some_and(|m| !mes_valido(m)) {
                return Err(Erro::Entrada(format!(
                    "{nome}: use o mes no formato AAAA-MM"
                )));
            }
        }
        Ok(())
    }

    fn aceita(&self, r: &Recebida, busca: &Busca) -> bool {
        let mes = r.mes();
        self.papel.is_none_or(|p| r.papel == p)
            && self.situacao.is_none_or(|s| r.situacao == s)
            && self.de.as_deref().is_none_or(|de| mes.as_str() >= de)
            && self.ate.as_deref().is_none_or(|ate| mes.as_str() <= ate)
            && busca.casa(r)
    }
}

/// A busca por texto, preparada uma vez.
struct Busca {
    nome: String,
    alnum: String,
}

impl Busca {
    fn nova(texto: &str) -> Self {
        let alnum: String = texto
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect();
        Self {
            nome: sem_acento(texto.trim()),
            // letras sozinhas sao nome, nao documento nem chave
            alnum: if alnum.bytes().any(|b| b.is_ascii_digit()) {
                alnum
            } else {
                String::new()
            },
        }
    }

    fn casa(&self, r: &Recebida) -> bool {
        if self.nome.is_empty() {
            return true;
        }
        sem_acento(&r.emitente_nome).contains(&self.nome)
            || sem_acento(&r.tomador_nome).contains(&self.nome)
            || (!self.alnum.is_empty()
                && [&r.emitente, &r.tomador, &r.intermediario, &r.chave]
                    .iter()
                    .any(|c| c.contains(&self.alnum)))
    }
}

/// As NFS-e recebidas da pasta, da mais recente para a mais antiga. So' le a pasta: nao usa a rede.
///
/// # Errors
///
/// [`Erro::Entrada`] com `de` ou `ate` fora do formato `AAAA-MM` ou com o indice ilegivel.
pub fn listar(notas: &Notas, filtro: &FiltroRecebidas) -> Result<Vec<Recebida>, Erro> {
    filtro.conferir()?;
    let busca = Busca::nova(&filtro.busca);
    Ok(PastaRecebidas::abrir(notas)?
        .listar()?
        .into_iter()
        .filter(|r| filtro.aceita(r, &busca))
        .collect())
}

/// Uma NFS-e recebida com o que ha na pasta dela.
#[derive(Debug, Clone)]
pub struct Detalhe {
    /// A linha do indice (com os eventos que a distribuicao entregou).
    pub recebida: Recebida,
    /// Onde esta o XML da nota.
    pub arquivo: std::path::PathBuf,
    /// A nota e' da pasta de emitidas (o proprio programa a emitiu).
    pub emitida_pelo_programa: bool,
}

impl Detalhe {
    /// O JSON: a nota, os eventos com o nome de cada um, o caminho do XML e se ela e' da pasta de emitidas.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let eventos: Vec<Value> = self
            .recebida
            .eventos
            .iter()
            .map(|e| {
                json!({
                    "codigo": e.codigo,
                    "descricao": e.descricao(),
                    "sequencia": e.sequencia,
                    "nsu": e.nsu.to_string(),
                })
            })
            .collect();
        json!({
            "nota": self.recebida,
            "situacao_em_palavras": self.recebida.situacao.em_palavras(),
            "papel_em_palavras": self.recebida.papel.em_palavras(),
            "eventos": eventos,
            "arquivo": self.arquivo.to_string_lossy(),
            "emitida_pelo_programa": self.emitida_pelo_programa,
        })
    }
}

/// A NFS-e recebida de uma chave: a linha do indice, o caminho do XML e os eventos. So' le a pasta.
///
/// # Errors
///
/// [`Erro::Entrada`] se a chave nao e' uma chave de NFS-e valida; [`Erro::NaoEncontrada`] se a nota nao esta na pasta.
pub fn mostrar(notas: &Notas, chave: &str) -> Result<Detalhe, Erro> {
    let pasta = PastaRecebidas::abrir(notas)?;
    let chave = chave_limpa(chave);
    let recebida = pasta.registro(&chave)?;
    let emitida = match notas.registro(&chave) {
        Ok(_) => true,
        Err(ErroNotas::NaoEncontrada) => false,
        Err(e) => return Err(e.into()),
    };
    Ok(Detalhe {
        arquivo: pasta.caminho_do_xml(&chave)?,
        recebida,
        emitida_pelo_programa: emitida,
    })
}

/// O cursor de cada titular e ambiente que ha na pasta, e quantos eventos esperam a nota deles. So' le a pasta.
///
/// # Errors
///
/// [`Erro::Entrada`] se algum cursor esta ilegivel.
pub fn cursor(notas: &Notas) -> Result<Value, Erro> {
    let pasta = PastaRecebidas::abrir(notas)?;
    let agora = Utc::now();
    let cursores: Vec<Value> = pasta
        .cursores()?
        .iter()
        .map(|c| {
            json!({
                "ambiente": c.ambiente,
                "documento": c.documento,
                "ult_nsu": c.cursor.ult_nsu.to_string(),
                "espera_ate": c.cursor.espera_a_mostrar(agora).map(|t| em_brasilia(t).to_rfc3339()),
                "lacunas": c.cursor.lacunas.iter()
                    .map(|f| json!([f.inicio.to_string(), f.fim.to_string()]))
                    .collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({
        "cursores": cursores,
        "eventos_sem_nota": pasta.eventos_soltos()?,
    }))
}

/// O DANFSe em PDF de uma NFS-e recebida, do XML guardado na pasta (com a marca de cancelada ou de substituida quando a
/// nota esta assim). So' le a pasta.
///
/// # Errors
///
/// [`Erro::Entrada`] se a chave nao e' valida; [`Erro::NaoEncontrada`] se a nota nao esta na pasta; os de
/// [`nucleo::gerar_danfse`].
pub fn danfse(notas: &Notas, chave: &str, canhoto: bool) -> Result<Vec<u8>, Erro> {
    let pasta = PastaRecebidas::abrir(notas)?;
    let chave = chave_limpa(chave);
    let situacao = match pasta.registro(&chave)?.situacao {
        SituacaoRecebida::Autorizada => SituacaoNota::Valida,
        SituacaoRecebida::Cancelada => SituacaoNota::Cancelada,
        SituacaoRecebida::Substituida => SituacaoNota::Substituida,
    };
    nucleo::gerar_danfse(&pasta.ler_xml(&chave)?, situacao, canhoto)
}

/// Guarda o PDF do DANFSe ao lado do XML da nota recebida e devolve o caminho.
///
/// # Errors
///
/// Como [`danfse`], mais [`Erro::Entrada`] se nao der para gravar.
pub fn guardar_danfse(notas: &Notas, chave: &str, pdf: &[u8]) -> Result<std::path::PathBuf, Erro> {
    Ok(PastaRecebidas::abrir(notas)?.guardar_danfse(&chave_limpa(chave), pdf)?)
}

#[cfg(test)]
#[path = "recebidas_testes.rs"]
mod testes;
