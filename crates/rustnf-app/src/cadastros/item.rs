// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que o cliente e o servico tem em comum: o cadastro, o arquivo, a importacao e a busca tratam os dois do mesmo
//! jeito.

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

/// Um cadastro que mora em `<pasta de notas>/cadastros/<ARQUIVO>`.
pub trait Item: Clone + std::fmt::Debug + Serialize + DeserializeOwned {
    /// O arquivo, dentro de `cadastros/`.
    const ARQUIVO: &'static str;
    /// O nome da lista dentro do arquivo (`{"versao": 1, "<LISTA>": [...]}`).
    const LISTA: &'static str;
    /// Como o cadastro se chama nas mensagens (`cliente`).
    const ROTULO: &'static str;
    /// Como a chave se chama nas mensagens (`apelido`).
    const ROTULO_DA_CHAVE: &'static str;
    /// As colunas do CSV, na ordem: o nome do campo, com `.` para o que mora dentro de um grupo
    /// (`endereco.cmun`). A primeira e' a chave.
    const COLUNAS: &'static [&'static str];
    /// As colunas do CSV que sao numero (o resto e' texto).
    const NUMERICAS: &'static [&'static str] = &[];

    /// A chave: o apelido do cliente, o codigo do servico.
    fn chave(&self) -> &str;

    /// Confere e limpa o cadastro, como entra no arquivo.
    ///
    /// # Errors
    ///
    /// O motivo, comecando pelo nome do campo.
    fn normalizar(&mut self) -> Result<(), String>;

    /// Acerta o que ficou de `antes` e nao combina com o que a planilha (que so' tem `colunas`) trouxe.
    fn depois_da_planilha(&mut self, _antes: &Self, _colunas: &[&str])
    where
        Self: Sized,
    {
    }

    /// O CPF/CNPJ, quando o cadastro tem (a resolucao tenta por ele).
    fn documento(&self) -> Option<&str> {
        None
    }

    /// O nome ou a descricao (a resolucao tenta pelo texto que o contem).
    fn nome(&self) -> &str;

    /// O texto, sem acento e em minusculas, no qual a busca da lista procura.
    fn texto_de_busca(&self) -> String;

    /// A linha da lista: o suficiente para escolher, sem o dado pessoal inteiro.
    fn resumo(&self) -> Value;

    /// As colunas de uma linha da lista em texto (a CLI as separa por tabulacao).
    fn linha(&self) -> Vec<String>;

    /// Uma linha de texto para listar os candidatos de uma referencia ambigua.
    fn descricao_curta(&self) -> String;

    /// O que o resultado de uma emissao devolve sobre o cadastro que foi usado.
    fn mostrar_usado(&self) -> Value;
}
