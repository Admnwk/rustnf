// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A execucao de `rustnf clientes ...`, `rustnf servicos ...` e `rustnf produtos ...`: ler a entrada, chamar
//! `rustnf_app::cadastros`, escrever a saida. Nenhuma regra mora aqui; os tres cadastros passam pelo mesmo caminho.

use std::path::Path;

use rustnf_app::cadastros::referencias::pasta_de;
use rustnf_app::cadastros::{
    item_do_json, sem_pasta, Cadastros, Cliente, Conjunto, Formato, Item, Modo, Produto, Servico,
};
use serde_json::Value;

use super::comandos::{escrever_json, escrever_stdout};
use super::{
    configuracao, AcaoClientes, AcaoProdutos, AcaoServicos, ArgExportarCadastro, ArgGravarCadastro,
    ArgImportarCadastro, ArgListarCadastro, ArgMostrarCadastro,
};
use crate::entrada;
use crate::erro::Erro;

/// O cadastro `nao encontrado` e' recusa de entrada (saida 2), como o resto de `clientes`, `servicos` e `produtos`.
fn como_entrada(e: Erro) -> Erro {
    match e {
        Erro::NaoEncontrada(m) => Erro::Entrada(m),
        outro => outro,
    }
}

fn conjunto<T: Item>(config: Option<&Path>) -> Result<Conjunto<T>, Erro> {
    let efetiva = configuracao::carregar(config)?;
    let pasta = pasta_de(&efetiva.config).ok_or_else(sem_pasta)?;
    Ok(Cadastros::abrir(pasta)?.conjunto())
}

/// Executa `rustnf clientes <acao>`.
///
/// # Errors
///
/// Qualquer [`Erro`]; o codigo de saida sai de [`Erro::codigo_saida`].
pub(super) fn clientes(acao: AcaoClientes, config: Option<&Path>) -> Result<(), Erro> {
    let c = conjunto::<Cliente>(config)?;
    match acao {
        AcaoClientes::Listar(a) => listar(&c, &a),
        AcaoClientes::Mostrar(a) => mostrar(&c, &a),
        AcaoClientes::Gravar(a) => gravar(&c, &a),
        AcaoClientes::Apagar(a) => apagar(&c, &a.apelido),
        AcaoClientes::Importar(a) => importar(&c, &a),
        AcaoClientes::Exportar(a) => exportar(&c, &a),
    }
}

/// Executa `rustnf servicos <acao>`.
///
/// # Errors
///
/// Qualquer [`Erro`]; o codigo de saida sai de [`Erro::codigo_saida`].
pub(super) fn servicos(acao: AcaoServicos, config: Option<&Path>) -> Result<(), Erro> {
    let c = conjunto::<Servico>(config)?;
    match acao {
        AcaoServicos::Listar(a) => listar(&c, &a),
        AcaoServicos::Mostrar(a) => mostrar(&c, &a),
        AcaoServicos::Gravar(a) => gravar(&c, &a),
        AcaoServicos::Apagar(a) => apagar(&c, &a.codigo),
        AcaoServicos::Importar(a) => importar(&c, &a),
        AcaoServicos::Exportar(a) => exportar(&c, &a),
    }
}

/// Executa `rustnf produtos <acao>`.
///
/// # Errors
///
/// Qualquer [`Erro`]; o codigo de saida sai de [`Erro::codigo_saida`].
pub(super) fn produtos(acao: AcaoProdutos, config: Option<&Path>) -> Result<(), Erro> {
    let c = conjunto::<Produto>(config)?;
    match acao {
        AcaoProdutos::Listar(a) => listar(&c, &a),
        AcaoProdutos::Mostrar(a) => mostrar(&c, &a),
        AcaoProdutos::Gravar(a) => gravar(&c, &a),
        AcaoProdutos::Apagar(a) => apagar(&c, &a.codigo),
        AcaoProdutos::Importar(a) => importar(&c, &a),
        AcaoProdutos::Exportar(a) => exportar(&c, &a),
    }
}

fn listar<T: Item>(c: &Conjunto<T>, a: &ArgListarCadastro) -> Result<(), Erro> {
    let itens = c.listar(a.busca.as_deref().unwrap_or_default())?;
    if a.json {
        let linhas: Vec<Value> = itens.iter().map(Item::resumo).collect();
        let mut saida = serde_json::Map::new();
        saida.insert(T::LISTA.into(), Value::Array(linhas));
        return escrever_json(&Value::Object(saida));
    }
    if itens.is_empty() {
        eprintln!("nenhum {} cadastrado", T::ROTULO);
        return Ok(());
    }
    let texto: String = itens
        .iter()
        .map(|i| format!("{}\n", i.linha().join("\t")))
        .collect();
    escrever_stdout(texto.as_bytes())
}

fn mostrar<T: Item>(c: &Conjunto<T>, a: &ArgMostrarCadastro) -> Result<(), Erro> {
    let item = c.resolver(&a.referencia).map_err(como_entrada)?;
    escrever_json(&serde_json::to_value(&item)?)
}

fn gravar<T: Item>(c: &Conjunto<T>, a: &ArgGravarCadastro) -> Result<(), Erro> {
    let corpo: Value = serde_json::from_str(&entrada::ler_texto(&a.arquivo, "o cadastro")?)?;
    let item: T = item_do_json(corpo, None)?;
    let modo = if a.trocar { Modo::Trocar } else { Modo::Criar };
    let gravado = c.gravar(item, modo)?;
    escrever_stdout(format!("{} gravado: {}\n", T::ROTULO, gravado.chave()).as_bytes())
}

fn apagar<T: Item>(c: &Conjunto<T>, chave: &str) -> Result<(), Erro> {
    let apagado = c.apagar(chave).map_err(como_entrada)?;
    escrever_stdout(format!("{} apagado: {}\n", T::ROTULO, apagado.chave()).as_bytes())
}

/// O formato do arquivo: pela extensao e, sem ela, pelo conteudo.
fn formato_do_arquivo(arquivo: &str, texto: &str) -> Formato {
    let extensao = Path::new(arquivo)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match extensao.as_deref() {
        Some("csv") => Formato::Csv,
        Some("json") => Formato::Json,
        _ => Formato::detectar(texto),
    }
}

fn importar<T: Item>(c: &Conjunto<T>, a: &ArgImportarCadastro) -> Result<(), Erro> {
    let texto = entrada::ler_texto(&a.arquivo, "o arquivo de importacao")?;
    let formato = formato_do_arquivo(&a.arquivo, &texto);
    let r = c.importar(&texto, formato, a.substituir)?;
    escrever_stdout(
        format!(
            "{} {}, {}\n",
            r.criados,
            rustnf::texto::plural(
                r.criados,
                &format!("{} novo", T::ROTULO),
                &format!("{}s novos", T::ROTULO)
            ),
            rustnf::texto::quantas(r.substituidos, "substituido", "substituidos")
        )
        .as_bytes(),
    )
}

fn exportar<T: Item>(c: &Conjunto<T>, a: &ArgExportarCadastro) -> Result<(), Erro> {
    let texto = c.exportar(if a.csv { Formato::Csv } else { Formato::Json })?;
    match &a.saida {
        None => escrever_stdout(texto.as_bytes()),
        Some(arquivo) => {
            rustnf_app::atomico::gravar(std::path::Path::new(arquivo), texto.as_bytes())
                .map_err(|_| Erro::Entrada("nao foi possivel gravar o arquivo de saida".into()))?;
            eprintln!("{}s exportados para o arquivo de saida", T::ROTULO);
            Ok(())
        }
    }
}
