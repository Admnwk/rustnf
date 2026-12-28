// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As ferramentas dos cadastros de clientes, de servicos e de produtos do MCP. Cada uma chama o mesmo metodo de [`Estado`]
//! que a rota `/clientes`, `/servicos` ou `/produtos` correspondente chama. Nenhuma emite nota: elas so' mexem nos cadastros, que ficam na pasta
//! de notas do servidor. Todas pedem a emissao ligada e o Bearer (o cadastro tem CPF e endereco de pessoas).

use rustnf_app::cadastros::{Cliente, Formato, Produto, Servico};
use serde::Deserialize;
use serde_json::Value;

use super::ferramentas::{argumentos, resultado_estruturado, Ferramenta, Uso};
use super::schemas_cadastros as schemas;
use crate::acesso::Classe;
use crate::erro::Erro;
use crate::http::Estado;

pub(super) const FERRAMENTAS: [Ferramenta; 15] = [
    Ferramenta {
        nome: "listar_clientes",
        titulo: "Listar os clientes cadastrados",
        descricao: "Lista os clientes cadastrados (apelido, nome e CPF/CNPJ mascarado), em ordem de apelido, com busca opcional. Use ANTES de pedir uma nota: confira se o cliente existe e qual e' o apelido exato. So le a pasta de notas.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas_lista_clientes,
    },
    Ferramenta {
        nome: "mostrar_cliente",
        titulo: "Mostrar um cliente cadastrado",
        descricao: "Mostra o cadastro inteiro de um cliente pelo apelido, pelo CPF/CNPJ ou por parte do nome. Se a referencia casar com mais de um cliente, volta o erro com a lista dos candidatos (nunca escolhe um). So le a pasta de notas.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas_mostrar_cliente,
    },
    Ferramenta {
        nome: "gravar_cliente",
        titulo: "Cadastrar um cliente",
        descricao: "Cadastra um cliente (apelido, CPF/CNPJ conferido pelo digito verificador, nome e, se tiver, endereco, inscricoes, e-mail e telefone) na pasta de notas, para depois pedir a nota so' pelo apelido. Apelido que ja existe e' recusado, a menos que trocar seja true (troca o cadastro inteiro). Nao emite nada.",
        classe: Classe::Cadastro,
        uso: Uso::Cadastro,
        schema: schemas::cliente,
    },
    Ferramenta {
        nome: "apagar_cliente",
        titulo: "Apagar um cliente cadastrado",
        descricao: "Apaga o cliente de apelido exato. Nunca apaga por aproximacao. Nao mexe nas notas ja emitidas.",
        classe: Classe::Cadastro,
        uso: Uso::Cadastro,
        schema: schemas::apagar_cliente,
    },
    Ferramenta {
        nome: "importar_clientes",
        titulo: "Importar clientes de uma planilha",
        descricao: "Importa uma lista de clientes (CSV com cabecalho ou JSON), tudo ou nada: se uma linha for recusada, nada e' gravado e o erro lista cada linha e o motivo. Apelido que ja existe recusa a importacao, a menos que substituir seja true.",
        classe: Classe::Cadastro,
        uso: Uso::Cadastro,
        schema: schemas_importar_clientes,
    },
    Ferramenta {
        nome: "listar_servicos",
        titulo: "Listar os servicos cadastrados",
        descricao: "Lista os servicos cadastrados (codigo, descricao, codigo de tributacao e valor padrao), em ordem de codigo, com busca opcional. Use ANTES de pedir uma nota: confira se o servico existe e qual e' o codigo exato. So le a pasta de notas.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas_lista_servicos,
    },
    Ferramenta {
        nome: "mostrar_servico",
        titulo: "Mostrar um servico cadastrado",
        descricao: "Mostra o cadastro inteiro de um servico pelo codigo ou por parte da descricao. Se a referencia casar com mais de um servico, volta o erro com a lista dos candidatos (nunca escolhe um). So le a pasta de notas.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas_mostrar_servico,
    },
    Ferramenta {
        nome: "gravar_servico",
        titulo: "Cadastrar um servico",
        descricao: "Cadastra um servico (codigo, descricao, codigo de tributacao nacional e, se tiver, NBS, aliquota, IBS/CBS e valor padrao) na pasta de notas, para depois pedir a NFS-e so' pelo codigo. Codigo que ja existe e' recusado, a menos que trocar seja true (troca o cadastro inteiro). Nao emite nada.",
        classe: Classe::Cadastro,
        uso: Uso::Cadastro,
        schema: schemas::servico,
    },
    Ferramenta {
        nome: "apagar_servico",
        titulo: "Apagar um servico cadastrado",
        descricao: "Apaga o servico de codigo exato. Nunca apaga por aproximacao. Nao mexe nas notas ja emitidas.",
        classe: Classe::Cadastro,
        uso: Uso::Cadastro,
        schema: schemas::apagar_servico,
    },
    Ferramenta {
        nome: "importar_servicos",
        titulo: "Importar servicos de uma planilha",
        descricao: "Importa uma lista de servicos (CSV com cabecalho ou JSON), tudo ou nada: se uma linha for recusada, nada e' gravado e o erro lista cada linha e o motivo. Codigo que ja existe recusa a importacao, a menos que substituir seja true.",
        classe: Classe::Cadastro,
        uso: Uso::Cadastro,
        schema: schemas_importar_servicos,
    },
    Ferramenta {
        nome: "listar_produtos",
        titulo: "Listar os produtos cadastrados",
        descricao: "Lista os produtos cadastrados (codigo, descricao, NCM, unidade e valor unitario padrao), em ordem de codigo, com busca opcional (codigo, descricao, NCM ou GTIN). Use ANTES de pedir uma NF-e ou NFC-e: confira se o produto existe e qual e' o codigo exato. So le a pasta de notas.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas_lista_produtos,
    },
    Ferramenta {
        nome: "mostrar_produto",
        titulo: "Mostrar um produto cadastrado",
        descricao: "Mostra o cadastro inteiro de um produto pelo codigo ou por parte da descricao. Se a referencia casar com mais de um produto, volta o erro com a lista dos candidatos (nunca escolhe um). So le a pasta de notas.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas_mostrar_produto,
    },
    Ferramenta {
        nome: "gravar_produto",
        titulo: "Cadastrar um produto",
        descricao: "Cadastra um produto da NF-e e da NFC-e (codigo, descricao, NCM, unidade e, se tiver, CFOP, valor unitario, GTIN conferido pelo digito verificador, CEST, codigos do ICMS, do PIS e da COFINS e a classificacao do IBS/CBS) na pasta de notas, para depois pedir cada item so' pelo codigo. Nenhum valor de imposto e' guardado: a base e o valor vao no item. Codigo que ja existe e' recusado, a menos que trocar seja true (troca o cadastro inteiro). Nao emite nada.",
        classe: Classe::Cadastro,
        uso: Uso::Cadastro,
        schema: schemas::produto,
    },
    Ferramenta {
        nome: "apagar_produto",
        titulo: "Apagar um produto cadastrado",
        descricao: "Apaga o produto de codigo exato. Nunca apaga por aproximacao. Nao mexe nas notas ja emitidas.",
        classe: Classe::Cadastro,
        uso: Uso::Cadastro,
        schema: schemas::apagar_produto,
    },
    Ferramenta {
        nome: "importar_produtos",
        titulo: "Importar produtos de uma planilha",
        descricao: "Importa uma lista de produtos (CSV com cabecalho, com colunas como icms.codigo e pis.cst, ou JSON), tudo ou nada: se uma linha for recusada, nada e' gravado e o erro lista cada linha e o motivo. Codigo que ja existe recusa a importacao, a menos que substituir seja true.",
        classe: Classe::Cadastro,
        uso: Uso::Cadastro,
        schema: schemas_importar_produtos,
    },
];

fn schemas_lista_clientes() -> Value {
    schemas::lista("clientes")
}

fn schemas_lista_servicos() -> Value {
    schemas::lista("servicos")
}

fn schemas_lista_produtos() -> Value {
    schemas::lista("produtos")
}

fn schemas_mostrar_produto() -> Value {
    schemas::mostrar("produto")
}

fn schemas_importar_produtos() -> Value {
    schemas::importacao("produtos")
}

fn schemas_mostrar_cliente() -> Value {
    schemas::mostrar("cliente")
}

fn schemas_mostrar_servico() -> Value {
    schemas::mostrar("servico")
}

fn schemas_importar_clientes() -> Value {
    schemas::importacao("clientes")
}

fn schemas_importar_servicos() -> Value {
    schemas::importacao("servicos")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoLista {
    #[serde(default)]
    busca: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoReferencia {
    referencia: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoApagarCliente {
    apelido: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoApagarServico {
    codigo: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoApagarProduto {
    codigo: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoImportacao {
    dados: String,
    #[serde(default)]
    formato: Option<String>,
    #[serde(default)]
    substituir: bool,
}

/// Tira `trocar` dos argumentos de `gravar_*`: o resto e' o cadastro.
fn separar_trocar(mut args: Value) -> Result<(Value, bool), Erro> {
    let trocar = match args.as_object_mut().and_then(|o| o.remove("trocar")) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => b,
        Some(_) => return Err(Erro::Entrada("trocar: use true ou false".into())),
    };
    Ok((args, trocar))
}

fn importacao(p: &PedidoImportacao) -> Result<(&str, Option<Formato>, bool), Erro> {
    let formato = p.formato.as_deref().map(Formato::ler).transpose()?;
    Ok((p.dados.as_str(), formato, p.substituir))
}

/// Executa a ferramenta de cadastro `nome`. O pedido com campo desconhecido e' recusado.
pub(super) async fn rodar(nome: &str, estado: &Estado, args: Value) -> Result<Value, Erro> {
    let v = match nome {
        "listar_clientes" => {
            let p: PedidoLista = argumentos(args)?;
            estado.listar_cadastro::<Cliente>(&p.busca)?
        }
        "listar_servicos" => {
            let p: PedidoLista = argumentos(args)?;
            estado.listar_cadastro::<Servico>(&p.busca)?
        }
        "mostrar_cliente" => {
            let p: PedidoReferencia = argumentos(args)?;
            estado.mostrar_cadastro::<Cliente>(&p.referencia)?
        }
        "mostrar_servico" => {
            let p: PedidoReferencia = argumentos(args)?;
            estado.mostrar_cadastro::<Servico>(&p.referencia)?
        }
        "gravar_cliente" => {
            let (corpo, trocar) = separar_trocar(args)?;
            estado.gravar_cadastro::<Cliente>(corpo, None, trocar)?
        }
        "gravar_servico" => {
            let (corpo, trocar) = separar_trocar(args)?;
            estado.gravar_cadastro::<Servico>(corpo, None, trocar)?
        }
        "apagar_cliente" => {
            let p: PedidoApagarCliente = argumentos(args)?;
            estado.apagar_cadastro::<Cliente>(&p.apelido)?
        }
        "apagar_servico" => {
            let p: PedidoApagarServico = argumentos(args)?;
            estado.apagar_cadastro::<Servico>(&p.codigo)?
        }
        "importar_clientes" => {
            let p: PedidoImportacao = argumentos(args)?;
            let (dados, formato, substituir) = importacao(&p)?;
            estado.importar_cadastro::<Cliente>(dados, formato, substituir)?
        }
        "importar_servicos" => {
            let p: PedidoImportacao = argumentos(args)?;
            let (dados, formato, substituir) = importacao(&p)?;
            estado.importar_cadastro::<Servico>(dados, formato, substituir)?
        }
        "listar_produtos" => {
            let p: PedidoLista = argumentos(args)?;
            estado.listar_cadastro::<Produto>(&p.busca)?
        }
        "mostrar_produto" => {
            let p: PedidoReferencia = argumentos(args)?;
            estado.mostrar_cadastro::<Produto>(&p.referencia)?
        }
        "gravar_produto" => {
            let (corpo, trocar) = separar_trocar(args)?;
            estado.gravar_cadastro::<Produto>(corpo, None, trocar)?
        }
        "apagar_produto" => {
            let p: PedidoApagarProduto = argumentos(args)?;
            estado.apagar_cadastro::<Produto>(&p.codigo)?
        }
        "importar_produtos" => {
            let p: PedidoImportacao = argumentos(args)?;
            let (dados, formato, substituir) = importacao(&p)?;
            estado.importar_cadastro::<Produto>(dados, formato, substituir)?
        }
        _ => return Err(Erro::Interno),
    };
    Ok(resultado_estruturado(v, false))
}
