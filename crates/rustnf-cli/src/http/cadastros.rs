// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os cadastros de clientes e de servicos dentro do servidor: o que as rotas `/clientes` e `/servicos` e as ferramentas do
//! MCP compartilham. Cada metodo chama a MESMA operacao de `rustnf_app::cadastros` que a linha de comando chama.
//!
//! Todas exigem a emissao ligada e o Bearer (o cadastro tem CPF e endereco de pessoas, entao a leitura tambem pede o
//! token) e a pasta de notas: sem ela, a resposta diz para configura-la.

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use rustnf_app::cadastros::{item_do_json, sem_pasta, Cadastros, Conjunto, Formato, Item, Modo};
use serde_json::{json, Map, Value};

use super::rotas::{exigir_token, ler_corpo};
use super::{resposta_json, Estado};
use crate::erro::{Erro, ErroHttp};

type Resposta = Result<Response, ErroHttp>;

impl Estado {
    fn cadastro<T: Item>(&self) -> Result<Conjunto<T>, Erro> {
        let pasta = self.pasta_dos_cadastros().ok_or_else(sem_pasta)?;
        Ok(Cadastros::abrir(pasta)?.conjunto())
    }

    /// A lista (so' o suficiente para escolher: o documento vai mascarado), em ordem de apelido ou de codigo.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] sem pasta de notas ou com o arquivo ilegivel.
    pub(crate) fn listar_cadastro<T: Item>(&self, busca: &str) -> Result<Value, Erro> {
        let linhas: Vec<Value> = self
            .cadastro::<T>()?
            .listar(busca)?
            .iter()
            .map(Item::resumo)
            .collect();
        let mut saida = Map::new();
        saida.insert(T::LISTA.into(), Value::Array(linhas));
        Ok(Value::Object(saida))
    }

    /// Um cadastro inteiro, pela referencia (apelido, documento ou nome).
    ///
    /// # Errors
    ///
    /// [`Erro::NaoEncontrada`] se nada casa; [`Erro::Entrada`] se mais de um casa (a mensagem lista os candidatos).
    pub(crate) fn mostrar_cadastro<T: Item>(&self, referencia: &str) -> Result<Value, Erro> {
        Ok(serde_json::to_value(
            self.cadastro::<T>()?.resolver(referencia)?,
        )?)
    }

    /// Cria (ou, com `trocar`, troca inteiro) um cadastro. `chave_da_rota` e' o apelido da URL, quando ha.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] para o campo que nao confere, o apelido que ja existe (ou que nao existe, com `trocar`) e o
    /// corpo que nao e' um cadastro.
    pub(crate) fn gravar_cadastro<T: Item>(
        &self,
        corpo: Value,
        chave_da_rota: Option<&str>,
        trocar: bool,
    ) -> Result<Value, Erro> {
        let item: T = item_do_json(corpo, chave_da_rota)?;
        let modo = if trocar { Modo::Trocar } else { Modo::Criar };
        let gravado = self.cadastro::<T>()?.gravar(item, modo)?;
        Ok(json!({"ok": true, T::ROTULO: serde_json::to_value(&gravado)?}))
    }

    /// Apaga o cadastro de apelido (ou codigo) exato.
    ///
    /// # Errors
    ///
    /// [`Erro::NaoEncontrada`] se nao ha esse apelido.
    pub(crate) fn apagar_cadastro<T: Item>(&self, chave: &str) -> Result<Value, Erro> {
        let apagado = self.cadastro::<T>()?.apagar(chave)?;
        Ok(json!({"ok": true, "apagado": apagado.resumo()}))
    }

    /// Importa uma lista (CSV ou JSON), tudo ou nada.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] com as linhas recusadas, e nada gravado.
    pub(crate) fn importar_cadastro<T: Item>(
        &self,
        dados: &str,
        formato: Option<Formato>,
        substituir: bool,
    ) -> Result<Value, Erro> {
        let formato = formato.unwrap_or_else(|| Formato::detectar(dados));
        Ok(self
            .cadastro::<T>()?
            .importar(dados, formato, substituir)?
            .para_json())
    }
}

/// Os parametros da query (`?busca=padaria%20centro&trocar=true`), com o `%XX` e o `+` desfeitos. O que nao e' UTF-8 valido
/// vira o caractere de substituicao.
fn parametros(uri: &Uri) -> HashMap<String, String> {
    uri.query()
        .unwrap_or_default()
        .split('&')
        .filter(|par| !par.is_empty())
        .map(|par| {
            let (nome, valor) = par.split_once('=').unwrap_or((par, ""));
            (desfazer(nome), desfazer(valor))
        })
        .collect()
}

/// `a%20b+c` vira `a b c`.
fn desfazer(texto: &str) -> String {
    let bytes = texto.as_bytes();
    let mut saida = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |j: usize| bytes.get(j).and_then(|b| char::from(*b).to_digit(16));
        match bytes[i] {
            b'+' => saida.push(b' '),
            b'%' => match (hex(i + 1), hex(i + 2)) {
                (Some(alto), Some(baixo)) => {
                    saida.push(u8::try_from(alto * 16 + baixo).unwrap_or(b'?'));
                    i += 2;
                }
                _ => saida.push(b'%'),
            },
            outro => saida.push(outro),
        }
        i += 1;
    }
    String::from_utf8_lossy(&saida).into_owned()
}

/// `?nome=true|false`; ausente = `false`.
fn ligado(q: &HashMap<String, String>, nome: &str) -> Result<bool, Erro> {
    match q.get(nome).map(String::as_str) {
        None | Some("false") => Ok(false),
        Some("true") => Ok(true),
        Some(_) => Err(Erro::Entrada(format!("{nome}: use true ou false"))),
    }
}

fn ok(v: &Value) -> Response {
    resposta_json(StatusCode::OK, v)
}

/// `GET /clientes?busca=texto` e `GET /servicos?busca=texto`.
pub(super) async fn listar<T: Item + 'static>(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    uri: Uri,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let q = parametros(&uri);
    let busca = q.get("busca").map_or("", String::as_str);
    Ok(ok(&estado.listar_cadastro::<T>(busca)?))
}

/// `GET /clientes/{apelido}`: o apelido, o documento ou parte do nome.
pub(super) async fn mostrar<T: Item + 'static>(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    Path(referencia): Path<String>,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    Ok(ok(&estado.mostrar_cadastro::<T>(&referencia)?))
}

/// `PUT /clientes/{apelido}` (`?trocar=true` troca o cadastro inteiro de um apelido que ja existe).
pub(super) async fn gravar<T: Item + 'static>(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    Path(chave): Path<String>,
    uri: Uri,
    corpo: Body,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let q = parametros(&uri);
    let trocar = ligado(&q, "trocar")?;
    let bytes = ler_corpo(&cabecalhos, corpo, estado.config.limite_corpo).await?;
    let corpo: Value = serde_json::from_slice(&bytes).map_err(Erro::from)?;
    Ok(ok(&estado.gravar_cadastro::<T>(
        corpo,
        Some(&chave),
        trocar,
    )?))
}

/// `DELETE /clientes/{apelido}`: o apelido exato.
pub(super) async fn apagar<T: Item + 'static>(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    Path(chave): Path<String>,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    Ok(ok(&estado.apagar_cadastro::<T>(&chave)?))
}

/// `POST /clientes/importar?formato=csv|json&substituir=true`: o corpo e' o arquivo.
pub(super) async fn importar<T: Item + 'static>(
    State(estado): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    uri: Uri,
    corpo: Body,
) -> Resposta {
    exigir_token(&estado, &cabecalhos)?;
    let q = parametros(&uri);
    let formato = q.get("formato").map(|f| Formato::ler(f)).transpose()?;
    let substituir = ligado(&q, "substituir")?;
    let bytes = ler_corpo(&cabecalhos, corpo, estado.config.limite_corpo).await?;
    let dados = String::from_utf8(bytes)
        .map_err(|_| Erro::Entrada("o corpo deve ser o arquivo de importacao em UTF-8".into()))?;
    Ok(ok(
        &estado.importar_cadastro::<T>(&dados, formato, substituir)?
    ))
}

/// O caminho e' o de um cadastro (`/clientes/{apelido}`)? O apelido e' dado de pessoa e nao vai para o registro do
/// servidor.
pub(super) fn e_cadastro_nominal(caminho: &str) -> bool {
    ["/clientes/", "/servicos/", "/produtos/"]
        .iter()
        .any(|raiz| {
            caminho
                .strip_prefix(raiz)
                .is_some_and(|resto| !resto.is_empty() && resto != "importar")
        })
}
