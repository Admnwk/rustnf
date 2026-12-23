// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O DANFE ou o cupom gravado na pasta e o aviso que a tela mostra junto.

use std::path::PathBuf;

/// O cupom saiu com os precos sem os tributos.
pub(super) const CUPOM_SEM_TRIBUTOS: &str = "O cupom saiu com os preços sem o IBS, a CBS e o IS: os valores desta nota não deixam calcular o preço com os tributos. O valor a pagar está certo, mas a soma dos itens não chega nele. A regra do cupom exige os preços com os tributos: fale com o seu contador antes de entregá-lo.";

/// O DANFE da nota emitida saiu com os precos sem os tributos.
pub(super) const DANFE_SEM_TRIBUTOS: &str = "O DANFE saiu com os preços sem o IBS, a CBS e o IS: os valores desta nota não deixam calcular o preço com os tributos. O valor total está certo, mas a soma dos itens não chega nele. A regra do DANFE exige os preços com os tributos: fale com o seu contador antes de entregá-lo.";

/// O DANFE da nota recebida saiu com os precos sem os tributos.
pub(super) const RECEBIDA_SEM_TRIBUTOS: &str = "Este DANFE saiu com os preços sem o IBS, a CBS e o IS: os valores da nota não deixam calcular o preço com os tributos. O valor total está certo, mas a soma dos itens não chega nele. Para conferir a compra, use o valor total.";

/// O arquivo gerado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gerado {
    /// Onde ficou.
    pub caminho: PathBuf,
    /// O que a pessoa precisa saber antes de entregar o papel.
    pub aviso: Option<&'static str>,
}
