// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os cadastros de clientes, de servicos e de produtos: quem pede a nota (uma pessoa ou um agente de IA) diz so' o
//! apelido do cliente, o codigo do servico ou o do produto, e o programa completa o resto pelo cadastro.
//!
//! ```text
//! <pasta>/cadastros/clientes.json   {"versao": 1, "clientes": [ {apelido, documento, nome, ...}, ... ]}
//! <pasta>/cadastros/servicos.json   {"versao": 1, "servicos": [ {codigo, descricao, ctribnac, ...}, ... ]}
//! <pasta>/cadastros/produtos.json   {"versao": 1, "produtos": [ {codigo, descricao, ncm, unidade, ...}, ... ]}
//! <pasta>/cadastros/mensais.json    {"versao": 1, "mensais": [ {apelido, tomador_documento, ctribnac, dia, ...}, ... ]}
//! ```
//!
//! `<pasta>` e' a pasta de notas: sem ela os cadastros nao existem e o pedido por referencia volta recusado, em
//! palavras. Toda gravacao e' atomica ([`crate::atomico`]) e protegida pela trava da pasta de notas. O arquivo que
//! nao e' o JSON esperado e' erro e nunca e' reescrito por cima.
//!
//! # A regra de ouro
//!
//! O programa nunca adivinha. Uma referencia (`"cliente": "padaria"`) se resolve, nesta ordem, pelo apelido (ou
//! codigo) exato sem diferenca de maiusculas e de acentos, pelo documento (so' digitos) e pelo nome que contem o
//! texto. O primeiro passo que acha UM cadastro o usa; nenhum, recusa; mais de um, recusa listando os candidatos e
//! pedindo o apelido ([`resolver_em`]).
//!
//! # O pedido por referencia
//!
//! [`referencias`] completa o pedido da NFS-e (`cliente` vira o `tomador`; `servico` completa o servico, o valor, a
//! aliquota e o IBS/CBS) e o da NF-e e da NFC-e (`cliente` vira o `dest`; o `produto` de cada item completa o item). O
//! que o pedido traz vale sobre o cadastro.

mod cliente;
mod conjunto;
mod csv;
mod item;
mod mensal;
mod produto;
pub mod referencias;
mod resolver;
mod servico;
#[cfg(test)]
mod testes;
#[cfg(test)]
mod testes_pedido;
#[cfg(test)]
mod testes_produtos;
mod texto;

use std::path::Path;

pub use cliente::{Cliente, Endereco};
pub use conjunto::{item_do_json, Conjunto, Formato, Importacao, Modo, Previsao};
pub use item::Item;
pub use mensal::{mes_valido, Mensal};
pub use produto::{IbsCbsDoProduto, IcmsDoProduto, PisCofinsDoProduto, Produto, SeletivoDoProduto};
pub use resolver::resolver_em;
pub use servico::{IbsCbsDoServico, Servico};
pub use texto::mascarar;

use crate::erro::Erro;

/// A pasta dos cadastros, dentro da pasta de notas.
const PASTA: &str = "cadastros";

/// Os cadastros de uma pasta de notas.
#[derive(Debug, Clone)]
pub struct Cadastros {
    raiz: std::path::PathBuf,
}

impl Cadastros {
    /// Os cadastros da pasta de notas `pasta`. Nada e' criado ate a primeira gravacao.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se nao ha pasta de notas (caminho vazio).
    pub fn abrir(pasta: impl AsRef<Path>) -> Result<Self, Erro> {
        let pasta = pasta.as_ref();
        if pasta.as_os_str().is_empty() {
            return Err(sem_pasta());
        }
        Ok(Self {
            raiz: pasta.to_path_buf(),
        })
    }

    /// Os clientes.
    #[must_use]
    pub fn clientes(&self) -> Conjunto<Cliente> {
        self.conjunto()
    }

    /// Os servicos.
    #[must_use]
    pub fn servicos(&self) -> Conjunto<Servico> {
        self.conjunto()
    }

    /// Os produtos (a mercadoria da NF-e e da NFC-e).
    #[must_use]
    pub fn produtos(&self) -> Conjunto<Produto> {
        self.conjunto()
    }

    /// As notas mensais (o servico de todo mes a um cliente, com o dia do lembrete).
    #[must_use]
    pub fn mensais(&self) -> Conjunto<Mensal> {
        self.conjunto()
    }

    /// O arquivo de um tipo de cadastro: o que `clientes` e `servicos` devolvem, para quem trata os dois do mesmo jeito.
    #[must_use]
    pub fn conjunto<T: Item>(&self) -> Conjunto<T> {
        Conjunto::novo(&self.raiz)
    }
}

/// A recusa de quem pede cadastro sem ter pasta de notas.
#[must_use]
pub fn sem_pasta() -> Erro {
    Erro::Entrada(
        "configure a pasta de notas para usar cadastros ([notas].pasta no arquivo de configuracao ou RUSTNF_NOTAS_PASTA): os cadastros de clientes, de servicos e de produtos ficam dentro dela".into(),
    )
}
