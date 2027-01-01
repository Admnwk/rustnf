// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As notas EMITIDAS da pasta de notas, para quem pergunta de fora (a API HTTP e o MCP): a lista, os totais do mes, o
//! pacote do contador e a numeracao. Nada aqui usa a rede. A conta e a escolha do mes sao as mesmas da linha de comando e
//! do programa para Windows ([`crate::notas`]).
//!
//! A lista sai em paginas e diz sempre quantas notas o filtro achou e quantas faltam: quem le uma pagina nao a toma pelo
//! todo. O CPF e o CNPJ do cliente saem mascarados, como na lista do cadastro.

use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::cadastros::mascarar;
use crate::config::{Config, Emitente};
use crate::erro::Erro;
use crate::limites;
use crate::nfe::pendentes_json;
use crate::notas::nfe::{self, ambiente_de, faixas, NotasNfe};
use crate::notas::{
    selecionar_mes_em, EmTeste, ErroNotas, Filtro, Notas, PacoteMontado, Por, SelecaoDoMes,
    Situacao,
};

/// Quantas notas uma pagina da lista traz, sem `limite`.
pub const LIMITE_PADRAO: usize = 100;
/// O maior `limite` de uma pagina.
pub const LIMITE_MAXIMO: usize = 1000;
/// A subpasta da pasta de notas onde fica o pacote que o agente pede.
pub const PASTA_DOS_PACOTES: &str = "pacotes";

/// O modelo da nota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modelo {
    /// Nota de servico nacional.
    Nfse,
    /// NF-e, modelo 55.
    Nfe,
    /// NFC-e, modelo 65.
    Nfce,
}

impl Modelo {
    fn ler(texto: &str) -> Result<Self, Erro> {
        match texto.trim() {
            "nfse" => Ok(Self::Nfse),
            "nfe" => Ok(Self::Nfe),
            "nfce" => Ok(Self::Nfce),
            _ => Err(Erro::Entrada("modelo: use nfse, nfe ou nfce".into())),
        }
    }

    /// O nome no JSON.
    #[must_use]
    pub fn texto(self) -> &'static str {
        match self {
            Self::Nfse => "nfse",
            Self::Nfe => "nfe",
            Self::Nfce => "nfce",
        }
    }
}

/// O pedido da lista (`GET /notas`, `listar_notas`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PedidoLista {
    /// `nfse`, `nfe` ou `nfce`. Obrigatorio: a lista de um modelo nunca passa pela de todos.
    pub modelo: Option<String>,
    /// Emitidas a partir deste dia, `AAAA-MM-DD`.
    pub de: Option<String>,
    /// Emitidas ate este dia, `AAAA-MM-DD`.
    pub ate: Option<String>,
    /// So' as notas nesta situacao.
    pub situacao: Option<String>,
    /// Texto no nome ou no documento do cliente, no numero ou na chave.
    pub busca: Option<String>,
    /// Quantas notas na pagina (1 a [`LIMITE_MAXIMO`]); sem ele, [`LIMITE_PADRAO`].
    pub limite: Option<usize>,
    /// Quantas notas pular do comeco (as mais recentes).
    pub pular: Option<usize>,
    /// Comeca depois da nota desta chave (a ultima da pagina anterior), no lugar de `pular`: a nota emitida entre duas paginas
    /// nao repete nenhuma. As faixas inutilizadas nao tem chave: nelas so' vale `pular`.
    pub depois_de: Option<String>,
}

/// O pedido dos totais e do pacote de um mes.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PedidoMes {
    /// `AAAA-MM`; sem ele, o mes de hoje em Brasilia.
    pub mes: Option<String>,
    /// `competencia` (o padrao) ou `emissao`: por qual data a nota de servico e' do mes.
    pub por: Option<String>,
}

/// O pedido da numeracao.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PedidoNumeros {
    /// So' este modelo; sem ele, os tres.
    pub modelo: Option<String>,
    /// A serie; sem ela, a da configuracao de cada modelo.
    pub serie: Option<String>,
}

fn preenchido(texto: Option<&str>) -> Option<&str> {
    texto.map(str::trim).filter(|t| !t.is_empty())
}

/// A situacao do filtro pelo nome que o indice usa; `aceitas` diz os nomes na recusa.
fn situacao<T: DeserializeOwned>(texto: Option<&str>, aceitas: &str) -> Result<Option<T>, Erro> {
    preenchido(texto)
        .map(|t| {
            serde_json::from_value(json!(t))
                .map_err(|_| Erro::Entrada(format!("situacao: use {aceitas}")))
        })
        .transpose()
}

fn mascarar_campo(nota: &mut Value, campo: &str) {
    if let Some(documento) = nota[campo].as_str().filter(|d| !d.is_empty()) {
        nota[campo] = json!(mascarar(documento));
    }
}

/// A pagina pedida de uma lista: onde comeca e quantas cabem.
struct Pagina {
    pular: usize,
    limite: usize,
    depois_de: Option<String>,
}

impl Pagina {
    fn de(p: &PedidoLista) -> Result<Self, Erro> {
        let limite = p.limite.unwrap_or(LIMITE_PADRAO);
        if !(1..=LIMITE_MAXIMO).contains(&limite) {
            return Err(Erro::Entrada(format!("limite: de 1 a {LIMITE_MAXIMO}")));
        }
        let depois_de = preenchido(p.depois_de.as_deref()).map(str::to_string);
        if depois_de.is_some() && p.pular.is_some() {
            return Err(Erro::Entrada("use pular ou depois_de, nao os dois".into()));
        }
        Ok(Self {
            // CALADO-OK: sem `pular` e' a primeira pagina, e o corpo devolve `pular` e `faltam`
            pular: p.pular.unwrap_or(0),
            limite,
            depois_de,
        })
    }

    /// O pedaco da lista e o corpo com a conta: `total` (o que o filtro achou), `pular` e `faltam` (depois desta pagina).
    fn cortar<T>(
        &self,
        modelo: Modelo,
        mut lista: Vec<T>,
        chave: impl Fn(&T) -> &str,
    ) -> Result<(Vec<T>, Value), Erro> {
        let total = lista.len();
        let pular = match &self.depois_de {
            Some(c) => {
                lista.iter().position(|n| chave(n) == c).ok_or_else(|| {
                    Erro::Entrada(
                    "depois_de: esta nota nao esta (mais) nesta lista; comece da primeira pagina"
                        .into(),
                )
                })? + 1
            }
            None => self.pular,
        };
        let desta: Vec<T> = lista.drain(pular.min(total)..).take(self.limite).collect();
        let faltam = total.saturating_sub(pular).saturating_sub(desta.len());
        let corpo = json!({
            "modelo": modelo.texto(),
            "total": total,
            "pular": pular,
            "faltam": faltam,
        });
        Ok((desta, corpo))
    }
}

/// As notas emitidas que passam no filtro, da mais recente para a mais antiga: `modelo`, `total`, `pular`, `faltam` e
/// `notas`. A NFS-e traz tambem `ambiente` (`producao`, `teste`, ou nulo se o XML nao esta na pasta) e `sem_resposta`, as DPS
/// enviadas que a Sefin ainda nao confirmou. Com `situacao` `inutilizada`, a NF-e e a NFC-e devolvem `faixas` no lugar de
/// `notas`.
///
/// # Errors
///
/// [`Erro::Entrada`] com modelo, situacao, data ou limite que nao serve; erro da pasta de notas.
pub fn listar(raiz: &Path, p: &PedidoLista) -> Result<Value, Erro> {
    // CALADO-OK: sem modelo, `ler` recusa dizendo os nomes aceitos
    let modelo = Modelo::ler(p.modelo.as_deref().unwrap_or(""))?;
    let pagina = Pagina::de(p)?;
    let (de, ate) = (preenchido(p.de.as_deref()), preenchido(p.ate.as_deref()));
    // CALADO-OK: sem busca, a lista e' a do filtro inteiro, com o `total`
    let busca = p.busca.as_deref().unwrap_or("");
    let datas = |e: ErroNotas| match e {
        ErroNotas::DataInvalida => Erro::Entrada("de e ate: use AAAA-MM-DD".into()),
        outro => outro.into(),
    };
    if modelo == Modelo::Nfse {
        let filtro = Filtro::novo(
            de,
            ate,
            situacao::<Situacao>(
                p.situacao.as_deref(),
                "autorizada, cancelada, substituida ou analise_fiscal",
            )?,
            busca,
        )
        .map_err(datas)?;
        let notas = Notas::abrir(raiz)?;
        let (desta, mut corpo) =
            pagina.cortar(modelo, filtro.aplicar(notas.listar()?), |r| &r.chave)?;
        let mut saida = Vec::with_capacity(desta.len());
        for r in &desta {
            let mut v = serde_json::to_value(r)?;
            mascarar_campo(&mut v, "tomador_documento");
            v["ambiente"] = json!(notas.ambiente_de_teste(r).map(|teste| if teste {
                "teste"
            } else {
                "producao"
            }));
            saida.push(v);
        }
        corpo["notas"] = json!(saida);
        corpo["sem_resposta"] = json!(notas
            .sem_resposta()?
            .iter()
            .map(|s| json!({
                "serie": s.serie,
                "numero": s.numero,
                "ambiente": s.ambiente_em_palavras(),
                "tomador_nome": s.tomador_nome,
                "valor_servico": s.valor_servico,
            }))
            .collect::<Vec<_>>());
        return Ok(corpo);
    }
    let notas = pasta_da(raiz, modelo)?;
    let situacao = situacao::<nfe::Situacao>(
        p.situacao.as_deref(),
        "autorizada, cancelada, denegada, pendente, epec ou inutilizada",
    )?;
    if situacao == Some(nfe::Situacao::Inutilizada) {
        // a faixa nao tem dia nem cliente: um filtro por eles seria ignorado calado
        if de.is_some() || ate.is_some() || !busca.trim().is_empty() {
            return Err(Erro::Entrada(
                "situacao inutilizada lista faixas de numeros, sem data nem cliente: tire de, ate e busca".into(),
            ));
        }
        if pagina.depois_de.is_some() {
            return Err(Erro::Entrada(
                "depois_de: a faixa inutilizada nao tem chave; para a pagina seguinte das faixas use pular".into(),
            ));
        }
        let (desta, mut corpo) = pagina.cortar(modelo, notas.inutilizacoes()?, |_| "")?;
        corpo["faixas"] = serde_json::to_value(desta)?;
        return Ok(corpo);
    }
    let filtro = nfe::Filtro::novo(de, ate, situacao, busca).map_err(datas)?;
    let (desta, mut corpo) =
        pagina.cortar(modelo, filtro.aplicar(notas.listar()?), |r| &r.chave)?;
    let mut lista = pendentes_json(&desta)?;
    for v in lista.as_array_mut().into_iter().flatten() {
        mascarar_campo(v, "destinatario_documento");
    }
    corpo["notas"] = lista;
    Ok(corpo)
}

fn pasta_da(raiz: &Path, modelo: Modelo) -> Result<NotasNfe, Erro> {
    Ok(if modelo == Modelo::Nfce {
        NotasNfe::abrir_nfce(raiz)?
    } else {
        NotasNfe::abrir(raiz)?
    })
}

fn selecao(raiz: &Path, p: &PedidoMes, em_teste: EmTeste) -> Result<SelecaoDoMes, Erro> {
    let hoje = limites::hoje();
    let mes = preenchido(p.mes.as_deref()).unwrap_or_else(|| hoje.get(..7).unwrap_or(&hoje));
    let por = match preenchido(p.por.as_deref()) {
        None | Some("competencia") => Por::Competencia,
        Some("emissao") => Por::Emissao,
        Some(_) => return Err(Erro::Entrada("por: use competencia ou emissao".into())),
    };
    selecionar_mes_em(raiz, mes, por, em_teste).map_err(|e| match e {
        ErroNotas::DataInvalida => Erro::Entrada("mes: use AAAA-MM".into()),
        outro => outro.into(),
    })
}

/// Os totais do mes, por modelo e juntos: o mesmo JSON de `rustnf notas totais --json`.
///
/// # Errors
///
/// [`Erro::Entrada`] com mes ou `por` que nao serve; erro da pasta de notas.
pub fn totais(raiz: &Path, p: &PedidoMes, em_teste: EmTeste) -> Result<Value, Erro> {
    Ok(selecao(raiz, p, em_teste)?.totais_para_json())
}

/// O pacote do mes na memoria e o nome do arquivo (`notas-AAAA-MM.zip`).
///
/// # Errors
///
/// [`Erro::NaoEncontrada`] se nao ha nota no mes; [`Erro::Entrada`] com mes ou `por` que nao serve; erro da pasta de notas.
pub fn pacote(
    raiz: &Path,
    p: &PedidoMes,
    em_teste: EmTeste,
) -> Result<(String, PacoteMontado), Erro> {
    let selecao = selecao(raiz, p, em_teste)?;
    montar(raiz, &selecao)
}

fn montar(raiz: &Path, selecao: &SelecaoDoMes) -> Result<(String, PacoteMontado), Erro> {
    let pacote = selecao.montar_zip(raiz)?.ok_or_else(|| {
        let mut frases = vec![match selecao.homologacao {
            0 => format!("nenhuma nota em {}: nao ha pacote", selecao.mes),
            n => format!(
                "nenhuma nota de producao em {} ({n} de homologacao fora): nao ha pacote",
                selecao.mes
            ),
        }];
        frases.extend(selecao.avisos_da_conta());
        Erro::NaoEncontrada(frases.join(". "))
    })?;
    Ok((format!("notas-{}.zip", selecao.mes), pacote))
}

/// Grava o pacote do mes em `<pasta de notas>/pacotes/` (o do mesmo mes e' trocado) e diz onde ficou, o que tem, os totais e
/// os avisos.
///
/// # Errors
///
/// Os de [`pacote`]; [`ErroNotas::Gravacao`] se o arquivo nao se grava.
pub fn guardar_pacote(raiz: &Path, p: &PedidoMes, em_teste: EmTeste) -> Result<Value, Erro> {
    let selecao = selecao(raiz, p, em_teste)?;
    let (nome, pacote) = montar(raiz, &selecao)?;
    let pasta: PathBuf = raiz.join(PASTA_DOS_PACOTES);
    std::fs::create_dir_all(&pasta).map_err(|_| ErroNotas::Gravacao)?;
    let caminho = pasta.join(nome);
    crate::atomico::gravar(&caminho, &pacote.bytes).map_err(|_| ErroNotas::Gravacao)?;
    Ok(json!({
        "ok": true,
        "caminho": caminho.to_string_lossy(),
        "bytes": pacote.bytes.len(),
        "arquivos": pacote.arquivos,
        "avisos": selecao.avisos(&pacote.sem_xml),
        "totais": selecao.totais_para_json(),
    }))
}

/// O proximo numero de cada modelo e, na NF-e e na NFC-e, os numeros PULADOS da serie (os que se inutilizam se nao vao mais
/// ser usados), em faixas. Nao reserva nem muda nada.
///
/// # Errors
///
/// [`Erro::Entrada`] com modelo que nao serve; [`ErroNotas::SerieInvalida`]; erro da pasta de notas.
pub fn numeros(
    raiz: &Path,
    p: &PedidoNumeros,
    emitente: &Emitente,
    nfe: &Config,
    nfce: &Config,
) -> Result<Value, Erro> {
    let so = preenchido(p.modelo.as_deref())
        .map(Modelo::ler)
        .transpose()?;
    let serie_ou = |padrao: &str| {
        preenchido(p.serie.as_deref())
            .or(preenchido(Some(padrao)))
            .unwrap_or("1")
            .to_string()
    };
    let mut saida = json!({});
    if so.is_none_or(|m| m == Modelo::Nfse) {
        let serie = serie_ou(&emitente.serie);
        saida["nfse"] = json!({
            "proximo": Notas::abrir(raiz)?.proximo_numero(&serie)?,
            "serie": serie,
        });
    }
    for (modelo, config) in [(Modelo::Nfe, nfe), (Modelo::Nfce, nfce)] {
        if so.is_some_and(|m| m != modelo) {
            continue;
        }
        let notas = pasta_da(raiz, modelo)?;
        let serie = serie_ou(&config.nfe.serie);
        let ambiente = ambiente_de(&config.nfe.ambiente);
        let pulados = notas.pulados(ambiente, &serie)?;
        saida[modelo.texto()] = json!({
            "proximo": notas.proximo_numero(ambiente, &serie)?,
            "ambiente": config.nfe.ambiente,
            "pulados": pulados.len(),
            "faixas_puladas": faixas(&pulados)
                .into_iter()
                .map(|(de, ate)| json!({"de": de, "ate": ate}))
                .collect::<Vec<_>>(),
            "serie": serie,
        });
    }
    Ok(saida)
}

#[cfg(test)]
#[path = "emitidas_testes.rs"]
mod testes;
