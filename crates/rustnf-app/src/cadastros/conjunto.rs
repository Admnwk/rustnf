// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Um arquivo de cadastros (`clientes.json` ou `servicos.json`): ler, gravar, apagar, buscar, resolver uma referencia,
//! importar e exportar. Toda gravacao e' atomica e protegida pela trava da pasta de notas; o arquivo que nao e' o
//! JSON esperado e' erro, nunca "comeca vazio" por cima.

use std::io::Read;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::item::Item;
use super::resolver::resolver_em;
use super::texto::{chave_normal, digitos};
use super::{csv, PASTA};
use crate::atomico;
use crate::erro::Erro;
use crate::notas::trava::Trava;
use crate::notas::LIMITE_LEITURA;

/// A versao do formato dos arquivos.
const VERSAO: u64 = 1;
/// Teto de uma lista de cadastros numa importacao.
const MAXIMO_IMPORTADO: usize = 50_000;
/// Quantos problemas de uma importacao a mensagem conta antes de dizer "e mais N".
const PROBLEMAS_NA_MENSAGEM: usize = 30;

/// Como o arquivo de uma importacao ou de uma exportacao esta escrito.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Formato {
    /// Uma lista JSON (ou o proprio arquivo do cadastro).
    Json,
    /// CSV com titulos, separador `;` ou `,`.
    Csv,
}

impl Formato {
    /// Le `json` ou `csv`.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] para qualquer outro texto.
    pub fn ler(texto: &str) -> Result<Self, Erro> {
        match texto.trim().to_ascii_lowercase().as_str() {
            "json" => Ok(Self::Json),
            "csv" => Ok(Self::Csv),
            _ => Err(Erro::Entrada("formato: use json ou csv".into())),
        }
    }

    /// O formato do texto: JSON se comeca por `[` ou `{`, CSV nos outros casos.
    #[must_use]
    pub fn detectar(texto: &str) -> Self {
        let inicio = texto.trim_start_matches('\u{feff}').trim_start();
        if inicio.starts_with(['[', '{']) {
            Self::Json
        } else {
            Self::Csv
        }
    }
}

/// Como `gravar` trata um apelido (ou codigo) que ja existe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modo {
    /// So' cria: o apelido que ja existe e' recusado.
    Criar,
    /// So' troca o cadastro inteiro: o apelido que nao existe e' recusado.
    Trocar,
}

/// O que uma importacao fez.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Importacao {
    /// Cadastros novos.
    pub criados: usize,
    /// Cadastros trocados (so' com `substituir`).
    pub substituidos: usize,
}

impl Importacao {
    /// O resultado em JSON.
    #[must_use]
    pub fn para_json(&self) -> Value {
        json!({"ok": true, "criados": self.criados, "substituidos": self.substituidos})
    }
}

/// O que uma importacao faria, sem ter gravado nada ([`Conjunto::prever_importacao`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Previsao {
    /// Quantos cadastros entrariam (criados) e quantos trocariam (so' com `substituir`).
    pub importacao: Importacao,
    /// As linhas recusadas, cada uma com o motivo, na ordem do arquivo. Com uma que seja, `importar` nao grava nada.
    pub recusadas: Vec<String>,
}

/// O arquivo de cadastros de um tipo, dentro da pasta de notas.
#[derive(Debug, Clone)]
pub struct Conjunto<T: Item> {
    raiz: PathBuf,
    tipo: PhantomData<fn() -> T>,
}

fn corrompido<T: Item>() -> Erro {
    Erro::Entrada(format!(
        "cadastros: o arquivo {} esta ilegivel e nada foi alterado; confira o arquivo na pasta cadastros da pasta de notas ou restaure uma copia",
        T::ARQUIVO
    ))
}

fn falha_de_gravacao() -> Erro {
    Erro::Entrada("cadastros: nao foi possivel gravar na pasta de notas".into())
}

/// Poe `item` na lista: novo (`substitui` vazio) ou no lugar do cadastro de chave `substitui`. O apelido do item nao
/// pode ser o de outro cadastro.
fn colocar<T: Item>(itens: &mut Vec<T>, item: T, substitui: Option<&str>) -> Result<(), Erro> {
    let chave = chave_normal(item.chave());
    let posicao = match substitui {
        None => None,
        Some(antiga) => {
            let alvo = chave_normal(antiga);
            Some(
                itens
                    .iter()
                    .position(|i| chave_normal(i.chave()) == alvo)
                    .ok_or_else(|| {
                        Erro::Entrada(format!(
                            "nao ha {} com o {} '{}' para trocar; cadastre-o primeiro",
                            T::ROTULO,
                            T::ROTULO_DA_CHAVE,
                            antiga.trim()
                        ))
                    })?,
            )
        }
    };
    let de_outro = itens
        .iter()
        .enumerate()
        .any(|(j, i)| Some(j) != posicao && chave_normal(i.chave()) == chave);
    if de_outro {
        return Err(Erro::Entrada(format!(
            "ja existe um {} com o {} '{}' (o {} nao distingue maiusculas nem acentos); para trocar os dados dele, use trocar",
            T::ROTULO, T::ROTULO_DA_CHAVE, item.chave(), T::ROTULO_DA_CHAVE
        )));
    }
    match posicao {
        Some(i) => itens[i] = item,
        None => itens.push(item),
    }
    Ok(())
}

impl<T: Item> Conjunto<T> {
    pub(super) fn novo(raiz: &Path) -> Self {
        Self {
            raiz: raiz.to_path_buf(),
            tipo: PhantomData,
        }
    }

    fn arquivo(&self) -> PathBuf {
        self.raiz.join(PASTA).join(T::ARQUIVO)
    }

    /// Le o arquivo. Nao existir e' lista vazia; existir e nao ser o JSON esperado e' erro.
    fn ler(&self) -> Result<Vec<T>, Erro> {
        let aberto = crate::disco::abrir_se_ha(&self.arquivo()).map_err(|_| {
            Erro::Entrada("cadastros: nao foi possivel ler a pasta de notas".into())
        })?;
        let Some(f) = aberto else {
            return Ok(Vec::new());
        };
        let mut bytes = Vec::new();
        f.take(LIMITE_LEITURA + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| corrompido::<T>())?;
        if bytes.len() as u64 > LIMITE_LEITURA {
            return Err(corrompido::<T>());
        }
        let v: Value = serde_json::from_slice(&bytes).map_err(|_| corrompido::<T>())?;
        if v.get("versao")
            .and_then(Value::as_u64)
            .is_none_or(|n| n > VERSAO)
        {
            return Err(corrompido::<T>());
        }
        let lista = v
            .get(T::LISTA)
            .and_then(Value::as_array)
            .ok_or_else(corrompido::<T>)?;
        lista
            .iter()
            .map(|i| serde_json::from_value(i.clone()).map_err(|_| corrompido::<T>()))
            .collect()
    }

    fn gravar_arquivo(&self, itens: &mut [T]) -> Result<(), Erro> {
        itens.sort_by_cached_key(|i| chave_normal(i.chave()));
        let mut raiz = serde_json::Map::new();
        raiz.insert("versao".into(), json!(VERSAO));
        raiz.insert(
            T::LISTA.into(),
            serde_json::to_value(&*itens).map_err(|_| Erro::Interno)?,
        );
        let texto = serde_json::to_string_pretty(&raiz).map_err(|_| Erro::Interno)?;
        atomico::gravar(&self.arquivo(), format!("{texto}\n").as_bytes())
            .map_err(|_| falha_de_gravacao())
    }

    /// Le, muda e grava de volta, tudo dentro da trava da pasta de notas. Se a mudanca falhar, nada e' gravado.
    fn alterar<R>(&self, f: impl FnOnce(&mut Vec<T>) -> Result<R, Erro>) -> Result<R, Erro> {
        std::fs::create_dir_all(&self.raiz).map_err(|_| falha_de_gravacao())?;
        let _trava = Trava::obter(&self.raiz)?;
        let mut itens = self.ler()?;
        let r = f(&mut itens)?;
        self.gravar_arquivo(&mut itens)?;
        Ok(r)
    }

    /// Os cadastros, em ordem de apelido (ou de codigo). `busca` filtra: o texto sem acento e sem diferenca de
    /// maiusculas no apelido, no nome ou na descricao, no documento (so' os digitos) ou no e-mail.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se o arquivo estiver ilegivel.
    pub fn listar(&self, busca: &str) -> Result<Vec<T>, Erro> {
        let mut itens = self.ler()?;
        let (texto, numeros) = (chave_normal(busca), digitos(busca));
        if !texto.is_empty() {
            itens.retain(|i| {
                i.texto_de_busca().contains(&texto)
                    || (!numeros.is_empty() && i.documento().is_some_and(|d| d.contains(&numeros)))
            });
        }
        itens.sort_by_cached_key(|i| chave_normal(i.chave()));
        Ok(itens)
    }

    /// O cadastro que a referencia aponta, ou o erro que diz o que fazer (nenhum, ou mais de um).
    ///
    /// # Errors
    ///
    /// [`Erro::NaoEncontrada`] se nenhum cadastro casa; [`Erro::Entrada`] se mais de um casa ou o arquivo esta
    /// ilegivel.
    pub fn resolver(&self, referencia: &str) -> Result<T, Erro> {
        resolver_em(&self.ler()?, referencia).cloned()
    }

    /// O cadastro de apelido (ou codigo) exato, sem diferenca de maiusculas e acentos; `None` se nao ha. Nunca acha
    /// por aproximacao (para isso, [`Self::resolver`]).
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se o arquivo estiver ilegivel.
    pub fn obter(&self, chave: &str) -> Result<Option<T>, Erro> {
        Ok(Self::achar(&self.ler()?, chave).cloned())
    }

    /// O cadastro de apelido (ou codigo) exato numa lista ja lida, com a regra de [`Self::obter`]: sem diferenca de
    /// maiusculas e acentos, nunca por aproximacao. Serve ao `decidir` de [`Self::gravar_pela_lista`].
    #[must_use]
    pub fn achar<'a>(itens: &'a [T], chave: &str) -> Option<&'a T> {
        let alvo = chave_normal(chave);
        itens.iter().find(|i| chave_normal(i.chave()) == alvo)
    }

    /// Cria ou troca um cadastro inteiro. Devolve o que ficou gravado (limpo).
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] para o campo que nao confere, o apelido que ja existe (`Criar`) ou que nao existe
    /// (`Trocar`), ou o arquivo ilegivel.
    pub fn gravar(&self, mut item: T, modo: Modo) -> Result<T, Erro> {
        item.normalizar()
            .map_err(|m| Erro::Entrada(format!("{} nao gravado, {m}", T::ROTULO)))?;
        let substitui = match modo {
            Modo::Criar => None,
            Modo::Trocar => Some(item.chave().to_owned()),
        };
        self.alterar(|itens| colocar(itens, item.clone(), substitui.as_deref()))?;
        Ok(item)
    }

    /// Le a lista, decide o cadastro a partir dela e grava, tudo dentro da trava da pasta de notas: nenhuma outra
    /// gravacao, deste processo ou de outro, entra entre a leitura e a gravacao (quem le com [`Self::obter`] e grava
    /// depois perde o que outro gravou no meio). `decidir` recebe a lista como esta no arquivo e devolve o cadastro e
    /// qual ele substitui: `None` cria; `Some(chave)` troca o cadastro dessa chave, inclusive por outro apelido
    /// (renomear), que nao pode ser o de outro cadastro. Se `decidir` falhar, nada e' gravado. Devolve o que ficou
    /// gravado (limpo).
    ///
    /// # Errors
    ///
    /// O erro de `decidir`; [`Erro::Entrada`] para o campo que nao confere, o apelido que ja e' de outro cadastro, a
    /// chave a trocar que nao existe ou o arquivo ilegivel.
    pub fn gravar_pela_lista(
        &self,
        decidir: impl FnOnce(&[T]) -> Result<(T, Option<String>), Erro>,
    ) -> Result<T, Erro> {
        self.alterar(|itens| {
            let (mut item, substitui) = decidir(itens)?;
            item.normalizar()
                .map_err(|m| Erro::Entrada(format!("{} nao gravado, {m}", T::ROTULO)))?;
            colocar(itens, item.clone(), substitui.as_deref())?;
            Ok(item)
        })
    }

    /// Apaga o cadastro de apelido (ou codigo) exato, sem diferenca de maiusculas e acentos. Nunca apaga por
    /// aproximacao.
    ///
    /// # Errors
    ///
    /// [`Erro::NaoEncontrada`] se nao ha esse apelido; [`Erro::Entrada`] se o arquivo esta ilegivel.
    pub fn apagar(&self, chave: &str) -> Result<T, Erro> {
        let alvo = chave_normal(chave);
        self.alterar(|itens| {
            let i = itens
                .iter()
                .position(|i| chave_normal(i.chave()) == alvo)
                .ok_or_else(|| {
                    Erro::NaoEncontrada(format!(
                        "nao ha {} com o {} '{}'",
                        T::ROTULO,
                        T::ROTULO_DA_CHAVE,
                        chave.trim()
                    ))
                })?;
            Ok(itens.remove(i))
        })
    }

    /// Exporta todos os cadastros, em ordem de apelido: JSON (uma lista) ou CSV (`;`, com titulos). O que se exporta
    /// se importa de volta igual.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se o arquivo estiver ilegivel.
    pub fn exportar(&self, formato: Formato) -> Result<String, Erro> {
        let itens = self.listar("")?;
        match formato {
            Formato::Json => serde_json::to_string_pretty(&itens)
                .map(|t| format!("{t}\n"))
                .map_err(|_| Erro::Interno),
            Formato::Csv => csv::escrever(&itens).map_err(|_| Erro::Interno),
        }
    }

    /// Le e confere o texto de uma importacao: cada cadastro limpo (com o rotulo da linha) e os problemas que ja se ve sem
    /// olhar o arquivo de cadastros (formato, campo recusado, apelido repetido no proprio texto).
    #[allow(clippy::type_complexity)]
    fn conferir_importacao(
        texto: &str,
        formato: Formato,
    ) -> Result<(Vec<(String, T)>, Vec<String>), Erro> {
        let (lidos, mut problemas) = match formato {
            Formato::Json => ler_json::<T>(texto),
            Formato::Csv => ler_csv::<T>(texto),
        }
        .map_err(|m| Erro::Entrada(format!("importacao recusada, nada foi gravado: {m}")))?;
        if lidos.len() + problemas.len() > MAXIMO_IMPORTADO {
            return Err(Erro::Entrada(format!(
                "importacao recusada, nada foi gravado: passa de {MAXIMO_IMPORTADO} cadastros"
            )));
        }
        let mut vistos: Vec<(String, String)> = Vec::new();
        let mut novos = Vec::new();
        for (rotulo, mut item) in lidos {
            if let Err(m) = item.normalizar() {
                problemas.push(format!("{rotulo}: {m}"));
                continue;
            }
            let chave = chave_normal(item.chave());
            if let Some((_, antes)) = vistos.iter().find(|(c, _)| *c == chave) {
                problemas.push(format!(
                    "{rotulo}: {} '{}' repetido (ja esta em {antes})",
                    T::ROTULO_DA_CHAVE,
                    item.chave()
                ));
                continue;
            }
            vistos.push((chave, rotulo.clone()));
            novos.push((rotulo, item));
        }
        Ok((novos, problemas))
    }

    /// Importa uma lista de cadastros, TUDO OU NADA: se uma linha for recusada, nada e' gravado e o erro lista cada
    /// linha recusada com o motivo. Apelido que ja existe e' recusado, a menos que `substituir` (ai troca o cadastro
    /// inteiro; no CSV, o campo sem coluna na planilha fica como estava).
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] com as linhas recusadas, o formato que nao serve ou o arquivo ilegivel.
    pub fn importar(
        &self,
        texto: &str,
        formato: Formato,
        substituir: bool,
    ) -> Result<Importacao, Erro> {
        let (novos, problemas) = Self::conferir_importacao(texto, formato)?;
        let colunas = colunas::<T>(texto, formato)?;
        self.alterar(|itens| {
            let (feito, problemas) =
                aplicar_importacao(itens, novos, substituir, colunas.as_deref(), problemas);
            // com um problema que seja, o `alterar` nao grava nada
            if problemas.is_empty() {
                Ok(feito)
            } else {
                Err(recusa_da_importacao(&problemas))
            }
        })
    }

    /// O que `importar` faria com o mesmo texto, SEM gravar nada: quantos cadastros entrariam e as linhas que seriam
    /// recusadas (com o motivo). Serve para dizer a quem importa o que vai acontecer antes de gravar; so' o formato que
    /// nao serve ou o arquivo ilegivel voltam como erro.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] com o formato que nao serve ou o arquivo de cadastros ilegivel.
    pub fn prever_importacao(
        &self,
        texto: &str,
        formato: Formato,
        substituir: bool,
    ) -> Result<Previsao, Erro> {
        let (novos, problemas) = Self::conferir_importacao(texto, formato)?;
        let colunas = colunas::<T>(texto, formato)?;
        let (importacao, recusadas) = aplicar_importacao(
            &mut self.ler()?,
            novos,
            substituir,
            colunas.as_deref(),
            problemas,
        );
        Ok(Previsao {
            importacao,
            recusadas,
        })
    }
}

/// As colunas que a planilha tem. No JSON (`None`) o cadastro vem inteiro.
fn colunas<T: Item>(texto: &str, formato: Formato) -> Result<Option<Vec<&'static str>>, Erro> {
    match formato {
        Formato::Csv => csv::colunas_da_planilha::<T>(texto)
            .map(Some)
            .map_err(|m| Erro::Entrada(format!("importacao recusada, nada foi gravado: {m}"))),
        Formato::Json => Ok(None),
    }
}

/// O cadastro de antes com o que a planilha traz, coluna por coluna: trocar o nome por uma planilha de tres colunas apagava o
/// endereco, e trocar o CEP apagava a rua. O resultado e' conferido de novo, porque a mistura dos dois pode nao servir.
fn com_as_colunas<T: Item>(antes: &T, novo: &T, colunas: &[&str]) -> Result<T, String> {
    let ilegivel = |_| "nao consegui juntar a planilha com o cadastro que ja existe".to_string();
    let Value::Object(mut junto) = serde_json::to_value(antes).map_err(ilegivel)? else {
        return Err("nao consegui juntar a planilha com o cadastro que ja existe".into());
    };
    csv::passar_as_colunas(
        &mut junto,
        &serde_json::to_value(novo).map_err(ilegivel)?,
        colunas,
    );
    let mut junto: T = serde_json::from_value(Value::Object(junto)).map_err(ilegivel)?;
    junto.depois_da_planilha(antes, colunas);
    junto
        .normalizar()
        .map_err(|m| format!("{m} (com o que o cadastro ja tinha)"))?;
    Ok(junto)
}

/// Poe os cadastros conferidos na lista: troca (com `substituir`) ou cria. Devolve o que fez e os problemas (os de antes
/// e os de apelido que ja existe sem `substituir`).
fn aplicar_importacao<T: Item>(
    itens: &mut Vec<T>,
    novos: Vec<(String, T)>,
    substituir: bool,
    colunas: Option<&[&str]>,
    mut problemas: Vec<String>,
) -> (Importacao, Vec<String>) {
    let mut feito = Importacao::default();
    for (rotulo, item) in novos {
        let chave = chave_normal(item.chave());
        match itens.iter().position(|i| chave_normal(i.chave()) == chave) {
            Some(i) if substituir => {
                let trocado = match colunas {
                    Some(c) => com_as_colunas(&itens[i], &item, c),
                    None => Ok(item),
                };
                match trocado {
                    Ok(t) => {
                        itens[i] = t;
                        feito.substituidos += 1;
                    }
                    Err(m) => problemas.push(format!("{rotulo}: {m}")),
                }
            }
            Some(_) => problemas.push(format!(
                "{rotulo}: ja existe um {} com o {} '{}' (use substituir para trocar)",
                T::ROTULO,
                T::ROTULO_DA_CHAVE,
                item.chave()
            )),
            None => {
                itens.push(item);
                feito.criados += 1;
            }
        }
    }
    (feito, problemas)
}

/// O que se leu do arquivo: cada cadastro com o rotulo da sua linha (`linha 3`, `item 2`), e os problemas de leitura.
type Lidos<T> = (Vec<(String, T)>, Vec<String>);

fn ler_json<T: Item>(texto: &str) -> Result<Lidos<T>, String> {
    let v: Value = serde_json::from_str(texto.trim_start_matches('\u{feff}')).map_err(|e| {
        format!(
            "JSON invalido: {}",
            crate::erro::sem_o_valor(&e.to_string())
        )
    })?;
    let lista = match &v {
        Value::Array(a) => a,
        Value::Object(o) => o.get(T::LISTA).and_then(Value::as_array).ok_or_else(|| {
            format!(
                "esperada uma lista JSON (ou um objeto com \"{}\")",
                T::LISTA
            )
        })?,
        _ => return Err("esperada uma lista JSON".into()),
    };
    let (mut lidos, mut problemas) = (Vec::new(), Vec::new());
    for (i, valor) in lista.iter().enumerate() {
        match serde_json::from_value::<T>(valor.clone()) {
            Ok(item) => lidos.push((format!("item {}", i + 1), item)),
            Err(e) => problemas.push(format!("item {}: {e}", i + 1)),
        }
    }
    Ok((lidos, problemas))
}

fn ler_csv<T: Item>(texto: &str) -> Result<Lidos<T>, String> {
    let (mut lidos, mut problemas) = (Vec::new(), Vec::new());
    for linha in csv::ler::<T>(texto)? {
        match linha {
            Err(m) => problemas.push(m),
            Ok((numero, v)) => match serde_json::from_value::<T>(v) {
                Ok(item) => lidos.push((format!("linha {numero}"), item)),
                Err(e) => problemas.push(format!("linha {numero}: {e}")),
            },
        }
    }
    Ok((lidos, problemas))
}

fn recusa_da_importacao(problemas: &[String]) -> Erro {
    let mostrados = problemas
        .iter()
        .take(PROBLEMAS_NA_MENSAGEM)
        .cloned()
        .collect::<Vec<_>>()
        .join("; ");
    let resto = problemas.len().saturating_sub(PROBLEMAS_NA_MENSAGEM);
    let mais = if resto > 0 {
        format!("; e mais {resto}")
    } else {
        String::new()
    };
    Erro::Entrada(format!(
        "importacao recusada, nada foi gravado ({}): {mostrados}{mais}",
        rustnf::texto::quantas(problemas.len(), "problema", "problemas")
    ))
}

/// O cadastro que um corpo JSON descreve (o corpo do `PUT /clientes/{apelido}`, os argumentos de `gravar_cliente`).
/// Com `chave_da_rota`, o apelido (ou codigo) do corpo, se vier, tem de ser o mesmo da rota (sem diferenca de
/// maiusculas e de acentos); se faltar, vale o da rota.
///
/// # Errors
///
/// [`Erro::Entrada`] se o corpo nao e' um objeto, se a chave difere da rota ou se ha campo que o cadastro nao conhece.
pub fn item_do_json<T: Item>(corpo: Value, chave_da_rota: Option<&str>) -> Result<T, Erro> {
    let Value::Object(mut campos) = corpo else {
        return Err(Erro::Entrada(format!(
            "{}: o corpo deve ser um objeto JSON com os dados do cadastro",
            T::ROTULO
        )));
    };
    if let Some(da_rota) = chave_da_rota {
        match campos.get(T::COLUNAS[0]).and_then(Value::as_str) {
            Some(do_corpo) if chave_normal(do_corpo) != chave_normal(da_rota) => {
                return Err(Erro::Entrada(format!(
                    "o {} do corpo ('{}') difere do da rota ('{}')",
                    T::ROTULO_DA_CHAVE,
                    do_corpo.trim(),
                    da_rota.trim()
                )));
            }
            Some(_) => {}
            None => {
                campos.insert(T::COLUNAS[0].into(), json!(da_rota.trim()));
            }
        }
    }
    serde_json::from_value(Value::Object(campos))
        .map_err(|e| Erro::Entrada(format!("{} invalido: {e}", T::ROTULO)))
}
