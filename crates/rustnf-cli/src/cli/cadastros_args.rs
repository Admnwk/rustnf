// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As definicoes do `clap` de `rustnf clientes`, `rustnf servicos` e `rustnf produtos`: os cadastros que deixam pedir a
//! nota so' pelo apelido do cliente, pelo codigo do servico e pelo codigo do produto. A execucao esta em `cadastros`.

use clap::{Args, Subcommand};

/// `rustnf clientes ...`: o cadastro de quem recebe a nota. Com o cliente cadastrado, o pedido de emissao diz so'
/// `"cliente": "padaria"` e o programa completa o resto (o tomador da NFS-e, o destinatario da NF-e, o consumidor da
/// NFC-e). O cadastro fica na pasta de notas (`[notas].pasta`), em `cadastros/clientes.json`. Se a referencia casar com
/// mais de um cliente, o pedido e' recusado com a lista: o programa nunca escolhe um deles. Saida 0 ok; 2 uso ou
/// entrada recusada (inclusive cliente que nao existe); 1 o resto.
#[derive(Debug, Subcommand)]
pub enum AcaoClientes {
    /// Lista os clientes cadastrados, em ordem de apelido. O CPF e o CNPJ saem mascarados.
    Listar(ArgListarCadastro),
    /// Mostra um cliente inteiro. A referencia pode ser o apelido, o CPF/CNPJ ou parte do nome; se casar com mais de um,
    /// o comando lista os candidatos e sai com 2.
    Mostrar(ArgMostrarCadastro),
    /// Cadastra um cliente a partir de um arquivo JSON (`-` le do stdin): apelido, documento, nome e, se quiser,
    /// inscricao municipal, inscricao estadual, endereco, e-mail e telefone. O apelido ja usado e' recusado, a menos que
    /// seja `--trocar`, que troca o cadastro inteiro.
    Gravar(ArgGravarCadastro),
    /// Apaga o cliente de apelido exato (sem diferenca de maiusculas e de acentos). Nunca apaga por aproximacao.
    Apagar(ArgApagarCliente),
    /// Importa uma lista de clientes de uma planilha CSV (cabecalho com os nomes dos campos, separador `;` ou `,`,
    /// UTF-8) ou de um JSON. Tudo ou nada: se uma linha for recusada, nada e' gravado e o comando diz cada linha e o
    /// motivo.
    Importar(ArgImportarCadastro),
    /// Exporta os clientes em JSON ou, com `--csv`, em planilha (separador `;`). O que se exporta se importa de volta.
    Exportar(ArgExportarCadastro),
}

/// `rustnf servicos ...`: o cadastro do que a empresa presta. Com o servico cadastrado, o pedido de emissao da NFS-e diz
/// so' `"servico": "consulta"` e o programa completa a descricao, o codigo de tributacao, o NBS, a aliquota, o IBS/CBS e
/// o valor padrao. O cadastro fica na pasta de notas (`[notas].pasta`), em `cadastros/servicos.json`. So' a NFS-e (a
/// mercadoria da NF-e e da NFC-e nao entra). Saida 0 ok; 2 uso ou entrada recusada (inclusive servico que nao existe); 1 o
/// resto.
#[derive(Debug, Subcommand)]
pub enum AcaoServicos {
    /// Lista os servicos cadastrados, em ordem de codigo.
    Listar(ArgListarCadastro),
    /// Mostra um servico inteiro. A referencia pode ser o codigo ou parte da descricao; se casar com mais de um, o comando
    /// lista os candidatos e sai com 2.
    Mostrar(ArgMostrarCadastro),
    /// Cadastra um servico a partir de um arquivo JSON (`-` le do stdin): codigo, descricao, ctribnac e, se quiser, cnbs,
    /// ctribmun, aliquota, ibscbs (cind_op, cst, cclass_trib) e valor. O codigo ja usado e' recusado, a menos que seja
    /// `--trocar`, que troca o cadastro inteiro.
    Gravar(ArgGravarCadastro),
    /// Apaga o servico de codigo exato (sem diferenca de maiusculas e de acentos). Nunca apaga por aproximacao.
    Apagar(ArgApagarServico),
    /// Importa uma lista de servicos de uma planilha CSV (cabecalho com os nomes dos campos, separador `;` ou `,`,
    /// UTF-8) ou de um JSON. Tudo ou nada: se uma linha for recusada, nada e' gravado e o comando diz cada linha e o
    /// motivo.
    Importar(ArgImportarCadastro),
    /// Exporta os servicos em JSON ou, com `--csv`, em planilha (separador `;`). O que se exporta se importa de volta.
    Exportar(ArgExportarCadastro),
}

/// `rustnf produtos ...`: o cadastro da mercadoria da NF-e e da NFC-e. Com o produto cadastrado, cada item do pedido diz
/// so' `{"produto": "cafe", "quantidade": "2"}` e o programa completa o codigo, a descricao, o NCM, o CFOP, a unidade, o
/// valor unitario e os grupos de ICMS, PIS e COFINS. Nenhum valor de imposto e' calculado: a base e o valor do ICMS e do
/// PIS/COFINS que o CST pede vao no item, como sempre. O cadastro fica na pasta de notas (`[notas].pasta`), em
/// `cadastros/produtos.json`. Saida 0 ok; 2 uso ou entrada recusada (inclusive produto que nao existe); 1 o resto.
#[derive(Debug, Subcommand)]
pub enum AcaoProdutos {
    /// Lista os produtos cadastrados, em ordem de codigo.
    Listar(ArgListarCadastro),
    /// Mostra um produto inteiro. A referencia pode ser o codigo ou parte da descricao; se casar com mais de um, o comando
    /// lista os candidatos e sai com 2.
    Mostrar(ArgMostrarCadastro),
    /// Cadastra um produto a partir de um arquivo JSON (`-` le do stdin): codigo, descricao, ncm, unidade e, se quiser,
    /// cfop, valor_unitario, gtin, cest, cbenef, extipi, icms (codigo, orig, p_icms), pis e cofins (cst, aliquota), ibscbs
    /// (cst, cclass_trib), seletivo (cclass_trib_is, p_alcool, p_is, litros_alcool, cclass_trib_is_reg) e
    /// producao_propria (so' a janela usa). O codigo ja usado e' recusado, a menos que seja `--trocar`, que troca o cadastro inteiro.
    Gravar(ArgGravarCadastro),
    /// Apaga o produto de codigo exato (sem diferenca de maiusculas e de acentos). Nunca apaga por aproximacao.
    Apagar(ArgApagarProduto),
    /// Importa uma lista de produtos de uma planilha CSV (cabecalho com os nomes dos campos, como `icms.codigo` e
    /// `pis.cst`; separador `;` ou `,`; UTF-8) ou de um JSON. Tudo ou nada: se uma linha for recusada, nada e' gravado e
    /// o comando diz cada linha e o motivo.
    Importar(ArgImportarCadastro),
    /// Exporta os produtos em JSON ou, com `--csv`, em planilha (separador `;`). O que se exporta se importa de volta.
    Exportar(ArgExportarCadastro),
}

/// `listar`.
#[derive(Debug, Args)]
pub struct ArgListarCadastro {
    /// So' os que casam com o texto: apelido (ou codigo), nome (ou descricao), documento ou e-mail, sem diferenca de
    /// maiusculas e de acentos.
    #[arg(long, value_name = "TEXTO")]
    pub busca: Option<String>,
    /// Saida em JSON.
    #[arg(long)]
    pub json: bool,
}

/// `mostrar`.
#[derive(Debug, Args)]
pub struct ArgMostrarCadastro {
    /// O apelido (ou codigo), o CPF/CNPJ (so' no cliente) ou parte do nome (ou da descricao).
    #[arg(value_name = "REFERENCIA")]
    pub referencia: String,
}

/// `gravar`.
#[derive(Debug, Args)]
pub struct ArgGravarCadastro {
    /// Arquivo JSON com o cadastro. `-` le do stdin.
    #[arg(long, value_name = "ARQUIVO")]
    pub arquivo: String,
    /// Troca o cadastro inteiro de um apelido (ou codigo) que ja existe, em vez de recusar.
    #[arg(long)]
    pub trocar: bool,
}

/// `rustnf clientes apagar`.
#[derive(Debug, Args)]
pub struct ArgApagarCliente {
    /// O apelido do cliente, exato.
    #[arg(value_name = "APELIDO")]
    pub apelido: String,
}

/// `rustnf servicos apagar`.
#[derive(Debug, Args)]
pub struct ArgApagarServico {
    /// O codigo do servico, exato.
    #[arg(value_name = "CODIGO")]
    pub codigo: String,
}

/// `rustnf produtos apagar`.
#[derive(Debug, Args)]
pub struct ArgApagarProduto {
    /// O codigo do produto, exato.
    #[arg(value_name = "CODIGO")]
    pub codigo: String,
}

/// `importar`.
#[derive(Debug, Args)]
pub struct ArgImportarCadastro {
    /// Arquivo CSV ou JSON. O formato vem da extensao (`.csv`, `.json`) ou, na falta dela, do conteudo. `-` le do stdin.
    #[arg(value_name = "ARQUIVO")]
    pub arquivo: String,
    /// O apelido (ou codigo) que ja existe e' trocado, em vez de recusar a importacao: no JSON, o cadastro inteiro; no CSV, so' as
    /// colunas que a planilha tem (celula vazia apaga o campo).
    #[arg(long)]
    pub substituir: bool,
}

/// `exportar`.
#[derive(Debug, Args)]
pub struct ArgExportarCadastro {
    /// Em planilha CSV (separador `;`, UTF-8), em vez de JSON.
    #[arg(long)]
    pub csv: bool,
    /// Grava no arquivo em vez de escrever no stdout.
    #[arg(long, value_name = "ARQUIVO")]
    pub saida: Option<String>,
}
