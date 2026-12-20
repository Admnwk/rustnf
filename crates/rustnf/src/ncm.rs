// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tabela da NCM (Nomenclatura Comum do Mercosul) do Portal Unico Siscomex: validar, descrever e buscar o NCM do
//! produto pela descricao.
//!
//! Dado: `dados/ncm.json`, o download oficial
//! (`https://portalunico.siscomex.gov.br/classif/api/publico/nomenclatura/download/json`) com codigo, descricao e
//! vigencia de cada linha como vieram, embutido com `include_str!`; o cabecalho traz a data ("Vigente em"), o ato e o
//! sha256 do download. A tabela tem a arvore inteira: capitulo (2 digitos), posicao (4), subposicoes (5 e 6), item (7)
//! e subitem (8). So' o de 8 digitos e' NCM de mercadoria.
//!
//! O que a NF-e aceita (`leiauteNFe_v4.00.xsd`, tipo do `NCM`: `[0-9]{2}|[0-9]{8}`; MOC 7.00, Anexo I, I05): 8 digitos;
//! o genero (2, o capitulo) quando a operacao nao for de comercio exterior e o produto nao for tributado pelo IPI; `00`
//! para servico ou item sem mercadoria. Por isso [`Tabela::validar`] aceita genero e servico com ressalva e recusa 4, 5,
//! 6 e 7 digitos, mesmo existindo na tabela.
//!
//! A Gecex muda a tabela algumas vezes por ano e a tabela embutida envelhece: um NCM novo fora dela nao e' recusado
//! pela montagem da NF-e, so' avisado (rejeicao 778, "NCM inexistente"). A descricao de muitos subitens e' so'
//! "Outros"; [`Tabela::descricao_completa`] monta a arvore ("Animais vivos. > Cavalos... > Outros"), e a busca procura
//! as palavras na arvore inteira.
//!
//! Para nao esperar uma versao nova do programa, quem usa a biblioteca baixa a tabela do portal, le com
//! [`Tabela::de_json`] e a poe no lugar da embutida com [`usar_mais_nova`] (so' se for mais nova); [`tabela`] devolve a
//! que esta em uso.

use std::collections::BTreeMap;
use std::sync::{OnceLock, RwLock};

use chrono::NaiveDate;
use serde_json::Value;

use crate::texto::sem_acento;

const DADOS: &str = include_str!("../dados/ncm.json");

/// Separador dos niveis em [`Tabela::descricao_completa`].
pub const SEPARADOR: &str = " > ";
/// Quantos NCM a busca devolve, no maximo, quando quem chama nao diz.
pub const LIMITE_BUSCA: usize = 50;

const TAMANHOS: [usize; 6] = [2, 4, 5, 6, 7, 8];

fn so_digitos(v: &str) -> String {
    v.chars().filter(char::is_ascii_digit).collect()
}

fn nivel(n: usize) -> &'static str {
    match n {
        2 => "capitulo",
        4 => "posicao",
        5 => "subposicao1",
        6 => "subposicao2",
        7 => "item",
        8 => "subitem",
        _ => "",
    }
}

/// `22030000` -> `2203.00.00`; `0101` -> `01.01`; `01012` -> `0101.2`. Aceita o codigo ja formatado.
#[must_use]
pub fn formatar(codigo: &str) -> String {
    let c = so_digitos(codigo);
    match c.len() {
        0..=2 => c,
        4 => format!("{}.{}", &c[..2], &c[2..]),
        n => {
            let mut partes = vec![&c[..4.min(n)]];
            if n > 4 {
                partes.push(&c[4..6.min(n)]);
            }
            if n > 6 {
                partes.push(&c[6..8.min(n)]);
            }
            partes.join(".")
        }
    }
}

/// O texto para comparar na busca: minusculas, sem acento, espacos colapsados.
#[must_use]
pub fn normalizar(t: &str) -> String {
    sem_acento(t)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn desentidade(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// A descricao sem HTML (`<i>`, `<sup>`, `<sub>`, que a tabela oficial traz em mais de mil linhas) e sem os tracos de
/// nivel (`-- Outros` -> `Outros`).
#[must_use]
pub fn limpar_descricao(d: &str) -> String {
    let mut sem_tag = String::with_capacity(d.len());
    let mut dentro = false;
    for ch in d.chars() {
        match ch {
            '<' => dentro = true,
            '>' if dentro => dentro = false,
            _ if !dentro => sem_tag.push(ch),
            _ => {}
        }
    }
    let t = desentidade(&sem_tag)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    t.trim_start_matches(|c: char| c == '-' || c == '.' || c == '"' || c.is_whitespace())
        .to_string()
}

/// A data `dd/mm/aaaa` dentro do texto do cabecalho (`Vigente em dd/mm/aaaa`); ano 9999 = sem fim (`None`). So' para
/// mostrar: a vigencia de cada linha passa por [`data_da_linha`], que nao aceita data invalida.
fn data_br(s: &str) -> Option<NaiveDate> {
    let b = s.as_bytes();
    (0..b.len().saturating_sub(9)).find_map(|i| {
        let w = s.get(i..i + 10)?;
        let ok = w.as_bytes().iter().enumerate().all(|(k, c)| {
            if k == 2 || k == 5 {
                *c == b'/'
            } else {
                c.is_ascii_digit()
            }
        });
        if !ok {
            return None;
        }
        let (d, m, a): (u32, u32, i32) = (
            w[..2].parse().ok()?,
            w[3..5].parse().ok()?,
            w[6..].parse().ok()?,
        );
        if a >= 9999 {
            return Some(None);
        }
        Some(NaiveDate::from_ymd_opt(a, m, d))
    })?
}

/// Uma linha da tabela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ncm {
    /// So' digitos (2, 4, 5, 6, 7 ou 8).
    pub codigo: String,
    /// A descricao do proprio nivel, limpa ([`limpar_descricao`]); a do subitem muitas vezes e' so' "Outros".
    pub descricao: String,
    /// Inicio da vigencia.
    pub inicio: Option<NaiveDate>,
    /// Fim da vigencia; `None` = sem fim.
    pub fim: Option<NaiveDate>,
}

impl Ncm {
    /// `capitulo`, `posicao`, `subposicao1`, `subposicao2`, `item` ou `subitem`.
    #[must_use]
    pub fn nivel(&self) -> &'static str {
        nivel(self.codigo.len())
    }

    /// O codigo com os pontos (`2203.00.00`).
    #[must_use]
    pub fn formatado(&self) -> String {
        formatar(&self.codigo)
    }

    /// Vale na data.
    #[must_use]
    pub fn vigente(&self, data: NaiveDate) -> bool {
        self.inicio.is_none_or(|i| i <= data) && self.fim.is_none_or(|f| data <= f)
    }
}

/// O que a validacao achou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Situacao {
    /// NCM de 8 digitos da tabela, vigente.
    Valido,
    /// Genero (capitulo, 2 digitos) da tabela: so' fora do comercio exterior e sem IPI.
    Genero,
    /// `00`: servico ou item sem mercadoria.
    Servico,
    /// Nada digitado.
    Vazio,
    /// Nem 8 digitos, nem 2, nem `00`.
    Formato,
    /// Nao esta na tabela.
    Inexistente,
    /// Esta na tabela, mas nao vale na data.
    ForaDeVigencia,
}

impl Situacao {
    /// Codigo estavel: `ok`, `genero`, `servico`, `vazio`, `formato`, `inexistente`, `fora_vigencia`.
    #[must_use]
    pub fn codigo(self) -> &'static str {
        match self {
            Self::Valido => "ok",
            Self::Genero => "genero",
            Self::Servico => "servico",
            Self::Vazio => "vazio",
            Self::Formato => "formato",
            Self::Inexistente => "inexistente",
            Self::ForaDeVigencia => "fora_vigencia",
        }
    }

    /// A NF-e aceita o codigo (genero e servico com ressalva).
    #[must_use]
    pub fn aceito(self) -> bool {
        matches!(self, Self::Valido | Self::Genero | Self::Servico)
    }

    /// A frase para quem emite.
    #[must_use]
    pub fn frase(self) -> &'static str {
        match self {
            Self::Valido => "NCM valido.",
            Self::Genero => "Genero (capitulo) do NCM: so' fora do comercio exterior e sem IPI.",
            Self::Servico => "00 = servico ou item sem mercadoria.",
            Self::Vazio => "Informe o NCM.",
            Self::Formato => "O NCM tem 8 digitos (ou 2 do genero, ou 00 para servico).",
            Self::Inexistente => "NCM nao existe na tabela oficial.",
            Self::ForaDeVigencia => "NCM fora da vigencia na data informada.",
        }
    }
}

/// O resultado de [`Tabela::validar`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resultado {
    /// O que achou.
    pub situacao: Situacao,
    /// O codigo so' em digitos (vazio quando nada foi digitado).
    pub ncm: String,
    /// A arvore ([`Tabela::descricao_completa`]) quando o codigo esta na tabela.
    pub descricao: String,
}

impl Resultado {
    fn novo(situacao: Situacao, ncm: &str, descricao: String) -> Self {
        Self {
            situacao,
            ncm: ncm.into(),
            descricao,
        }
    }

    /// A NF-e aceita o codigo.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.situacao.aceito()
    }

    /// Aceito COM ressalva (genero ou servico).
    #[must_use]
    pub fn ressalva(&self) -> bool {
        self.ok() && self.situacao != Situacao::Valido
    }
}

/// O arquivo nao e' a tabela da NCM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroNcm {
    /// `formato` (nao e' a tabela) ou `indisponivel` (a pagina de parada programada do portal, que responde HTTP 200).
    pub codigo: &'static str,
    /// O detalhe.
    pub detalhe: String,
}

impl ErroNcm {
    fn novo(codigo: &'static str, detalhe: impl Into<String>) -> Self {
        Self {
            codigo,
            detalhe: detalhe.into(),
        }
    }
}

impl std::fmt::Display for ErroNcm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.codigo, self.detalhe)
    }
}

impl std::error::Error for ErroNcm {}

/// O resultado de [`Tabela::buscar`]: os NCM mostrados e quantos casaram ao todo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Busca<'a> {
    /// Os NCM, em ordem de codigo, no maximo o limite pedido.
    pub ncm: Vec<&'a Ncm>,
    /// Quantos NCM casaram, contando os que passaram do limite.
    pub total: usize,
}

impl Busca<'_> {
    /// Casaram mais NCM do que os mostrados.
    #[must_use]
    pub fn cortada(&self) -> bool {
        self.total > self.ncm.len()
    }
}

/// A tabela, por codigo.
pub struct Tabela {
    d: BTreeMap<String, Ncm>,
    vigente_em: Option<NaiveDate>,
    ato: String,
    busca: OnceLock<Vec<(String, String)>>,
}

fn txt(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// A data que a tabela oficial usa para "sem fim de vigencia".
const SEM_FIM: &str = "31/12/9999";

/// A vigencia de uma linha: vazio ou [`SEM_FIM`] = sem limite (`None`); `dd/mm/aaaa` valido = a data; o resto
/// (`31/02/2026`, `99/99/9999`, texto que nao e' data) recusa a tabela: uma data ilegivel nao pode virar vigencia aberta.
fn data_da_linha(codigo: &str, campo: &str, s: &str) -> Result<Option<NaiveDate>, ErroNcm> {
    let t = s.trim();
    if t.is_empty() || t == SEM_FIM {
        return Ok(None);
    }
    let invalida = || {
        ErroNcm::novo(
            "formato",
            format!("{codigo}: {campo} {t:?} nao e' data dd/mm/aaaa"),
        )
    };
    let b = t.as_bytes();
    let forma = b.len() == 10
        && b.iter().enumerate().all(|(k, c)| {
            if k == 2 || k == 5 {
                *c == b'/'
            } else {
                c.is_ascii_digit()
            }
        });
    if !forma {
        return Err(invalida());
    }
    let (d, m, a): (u32, u32, i32) = (
        t[..2].parse().map_err(|_| invalida())?,
        t[3..5].parse().map_err(|_| invalida())?,
        t[6..].parse().map_err(|_| invalida())?,
    );
    NaiveDate::from_ymd_opt(a, m, d)
        .map(Some)
        .ok_or_else(invalida)
}

fn linha(codigo: &str, descricao: &str, inicio: &str, fim: &str) -> Result<Option<Ncm>, ErroNcm> {
    let c = so_digitos(codigo);
    if nivel(c.len()).is_empty() {
        return Ok(None);
    }
    Ok(Some(Ncm {
        inicio: data_da_linha(&c, "Data_Inicio", inicio)?,
        fim: data_da_linha(&c, "Data_Fim", fim)?,
        codigo: c,
        descricao: limpar_descricao(descricao),
    }))
}

impl Tabela {
    fn nova(itens: Vec<Ncm>, vigente_em: Option<NaiveDate>, ato: String) -> Result<Self, ErroNcm> {
        if !itens.iter().any(|n| n.codigo.len() == 8) {
            return Err(ErroNcm::novo("formato", "nenhum NCM de 8 digitos"));
        }
        Ok(Self {
            d: itens.into_iter().map(|n| (n.codigo.clone(), n)).collect(),
            vigente_em,
            ato,
            busca: OnceLock::new(),
        })
    }

    /// O JSON do download oficial (`{"Data_Ultima_Atualizacao_NCM", "Ato", "Nomenclaturas": [...]}`). A pagina de
    /// parada programada do portal (`{"code": "PUCX-ER0014", ...}`) e' `indisponivel`; o resto que nao e' a tabela,
    /// `formato`. Nunca devolve tabela vazia.
    ///
    /// # Errors
    /// [`ErroNcm`] quando os bytes nao sao a tabela.
    pub fn de_json(dados: &[u8]) -> Result<Self, ErroNcm> {
        let dados = dados.strip_prefix(b"\xef\xbb\xbf").unwrap_or(dados);
        let v: Value =
            serde_json::from_slice(dados).map_err(|_| ErroNcm::novo("formato", "json"))?;
        if v.get("Nomenclaturas").is_none() {
            if let Some(c) = v.get("code").filter(|c| !c.is_null()) {
                return Err(ErroNcm::novo(
                    "indisponivel",
                    c.as_str().map_or_else(|| c.to_string(), String::from),
                ));
            }
        }
        let lista = v
            .get("Nomenclaturas")
            .and_then(Value::as_array)
            .filter(|l| !l.is_empty())
            .ok_or_else(|| ErroNcm::novo("formato", "sem Nomenclaturas"))?;
        let itens = lista
            .iter()
            .map(|x| {
                linha(
                    &txt(x, "Codigo"),
                    &txt(x, "Descricao"),
                    &txt(x, "Data_Inicio"),
                    &txt(x, "Data_Fim"),
                )
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect();
        Self::nova(
            itens,
            data_br(&txt(&v, "Data_Ultima_Atualizacao_NCM")),
            txt(&v, "Ato"),
        )
    }

    /// O arquivo embutido (`dados/ncm.json`): cabecalho + `ncm` em linhas `[Codigo, Descricao, Data_Inicio, Data_Fim]`.
    fn de_embutida(texto: &str) -> Result<Self, ErroNcm> {
        let v: Value = serde_json::from_str(texto).map_err(|_| ErroNcm::novo("formato", "json"))?;
        let lista = v
            .get("ncm")
            .and_then(Value::as_array)
            .ok_or_else(|| ErroNcm::novo("formato", "sem ncm"))?;
        let mut itens = Vec::with_capacity(lista.len());
        for l in lista {
            let campos: Vec<&str> = l
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let [c, d, i, f] = campos[..] else {
                return Err(ErroNcm::novo("formato", format!("linha {l}")));
            };
            itens.extend(linha(c, d, i, f)?);
        }
        Self::nova(itens, data_br(&txt(&v, "vigente_em")), txt(&v, "ato"))
    }

    /// Quantas linhas (todos os niveis).
    #[must_use]
    pub fn len(&self) -> usize {
        self.d.len()
    }

    /// Sem linha nenhuma (nunca, para uma tabela lida).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.d.is_empty()
    }

    /// Quantos NCM de 8 digitos.
    #[must_use]
    pub fn folhas(&self) -> usize {
        self.d.keys().filter(|c| c.len() == 8).count()
    }

    /// A data da tabela ("Vigente em").
    #[must_use]
    pub fn vigente_em(&self) -> Option<NaiveDate> {
        self.vigente_em
    }

    /// Se esta tabela e' mais nova que uma de `vigente_em` ("Vigente em" maior; contra uma sem data, qualquer data
    /// ganha). Sem data, nunca e' mais nova.
    #[must_use]
    pub fn mais_nova_que(&self, vigente_em: Option<NaiveDate>) -> bool {
        match (self.vigente_em, vigente_em) {
            (Some(nova), Some(velha)) => nova > velha,
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    /// O ato que publicou a tabela (`Resolucao Gecex n ...`).
    #[must_use]
    pub fn ato(&self) -> &str {
        &self.ato
    }

    /// A linha do codigo (com ou sem pontos), de qualquer nivel.
    #[must_use]
    pub fn obter(&self, codigo: &str) -> Option<&Ncm> {
        self.d.get(&so_digitos(codigo))
    }

    /// Do capitulo ate o proprio codigo, so' os niveis que existem na tabela.
    #[must_use]
    pub fn arvore(&self, codigo: &str) -> Vec<&Ncm> {
        let c = so_digitos(codigo);
        TAMANHOS
            .iter()
            .filter(|n| **n <= c.len())
            .filter_map(|n| self.d.get(&c[..*n]))
            .collect()
    }

    /// As descricoes da arvore, unidas por `sep`; vazio quando o codigo nao esta na tabela.
    #[must_use]
    pub fn descricao_completa(&self, codigo: &str, sep: &str) -> String {
        if self.obter(codigo).is_none() {
            return String::new();
        }
        self.arvore(codigo)
            .iter()
            .map(|n| n.descricao.as_str())
            .collect::<Vec<_>>()
            .join(sep)
    }

    /// O formato da NF-e, a existencia na tabela e a vigencia em `data` (a da operacao).
    #[must_use]
    pub fn validar(&self, codigo: &str, data: NaiveDate) -> Resultado {
        let bruto = codigo.trim();
        let c = so_digitos(bruto);
        if c.is_empty() {
            return Resultado::novo(Situacao::Vazio, "", String::new());
        }
        if c == "00" {
            return Resultado::novo(Situacao::Servico, &c, String::new());
        }
        let limpo = bruto
            .chars()
            .filter(|ch| !ch.is_whitespace() && *ch != '.')
            .count();
        if !(c.len() == 2 || c.len() == 8) || limpo != c.len() {
            return Resultado::novo(Situacao::Formato, &c, String::new());
        }
        let Some(n) = self.d.get(&c) else {
            return Resultado::novo(Situacao::Inexistente, &c, String::new());
        };
        let desc = self.descricao_completa(&c, SEPARADOR);
        if !n.vigente(data) {
            return Resultado::novo(Situacao::ForaDeVigencia, &c, desc);
        }
        let s = if c.len() == 8 {
            Situacao::Valido
        } else {
            Situacao::Genero
        };
        Resultado::novo(s, &c, desc)
    }

    /// NCM de 8 digitos vigentes em `data` cuja ARVORE contem todas as palavras (sem acento e sem caixa), ou cujo
    /// codigo comeca pelos digitos digitados (`2203`, `0101.2`). Em ordem de codigo, no maximo `limite` (minimo 1);
    /// [`Busca::total`] diz quantos casaram.
    #[must_use]
    pub fn buscar(&self, texto: &str, limite: usize, data: NaiveDate) -> Busca<'_> {
        let t = normalizar(texto);
        if t.is_empty() {
            return Busca {
                ncm: vec![],
                total: 0,
            };
        }
        let dig = so_digitos(&t);
        let sem_pontuacao: String = t
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '.')
            .collect();
        let achados: Vec<&Ncm> = if !dig.is_empty() && dig == sem_pontuacao {
            self.d
                .iter()
                .filter(|(c, _)| c.len() == 8 && c.starts_with(&dig))
                .map(|(_, n)| n)
                .collect()
        } else {
            let indice = self.busca.get_or_init(|| {
                self.d
                    .keys()
                    .filter(|c| c.len() == 8)
                    .map(|c| (normalizar(&self.descricao_completa(c, " ")), c.clone()))
                    .collect()
            });
            let palavras: Vec<&str> = t.split(' ').collect();
            indice
                .iter()
                .filter(|(chave, _)| palavras.iter().all(|p| chave.contains(p)))
                .filter_map(|(_, c)| self.d.get(c))
                .collect()
        };
        let vigentes: Vec<&Ncm> = achados.into_iter().filter(|n| n.vigente(data)).collect();
        let total = vigentes.len();
        Busca {
            ncm: vigentes.into_iter().take(limite.max(1)).collect(),
            total,
        }
    }
}

/// A tabela posta por cima da embutida por [`usar_mais_nova`].
static POR_CIMA: RwLock<Option<&'static Tabela>> = RwLock::new(None);

/// A tabela embutida no programa (`dados/ncm.json`).
///
/// # Panics
/// Se o `dados/ncm.json` embutido nao for a tabela (o teste da biblioteca o le).
#[must_use]
pub fn embutida() -> &'static Tabela {
    static T: OnceLock<Tabela> = OnceLock::new();
    T.get_or_init(|| Tabela::de_embutida(DADOS).expect("ncm.json embutido invalido"))
}

/// A tabela em uso no processo: a posta por [`usar_mais_nova`] (a baixada do portal), ou a [`embutida`].
#[must_use]
pub fn tabela() -> &'static Tabela {
    let g = POR_CIMA
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    g.unwrap_or_else(embutida)
}

/// Se `t` e' mais nova que a tabela em uso ("Vigente em" maior), ela passa a valer no
/// processo inteiro (busca, validacao e o aviso da montagem); devolve se trocou. Mais velha, igual ou sem data: fica a
/// de agora (uma versao nova do programa com tabela embutida mais nova nunca volta para a baixada antes).
///
/// A tabela trocada continua na memoria ate' o fim do processo: quem pegou a referencia de [`tabela`] numa outra
/// thread segue com ela. A troca e' rara (uma por atualizacao da Gecex, algumas por ano).
pub fn usar_mais_nova(t: Tabela) -> bool {
    let mut g = POR_CIMA
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mais_nova = t.mais_nova_que(g.unwrap_or_else(embutida).vigente_em);
    if mais_nova {
        *g = Some(Box::leak(Box::new(t)));
    }
    mais_nova
}
