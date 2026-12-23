// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O documento auxiliar pronto (DANFE ou DANFC-e) e o que quem o imprime precisa saber dele.

/// O DANFC-e saiu com os precos sem os tributos (`Danfce::precos_sem_tributos`). So' ASCII: vai tambem num cabecalho HTTP.
pub const DANFCE_SEM_TRIBUTOS: &str = "o cupom saiu com os itens, os acrescimos e o desconto sem o IBS, a CBS e o IS que \
o valor a pagar soma: os valores do XML nao deixam calcular o preco com os tributos. O Manual do DANFE NFC-e 6.1 (3.1.2 \
e 3.1.3) exige o preco com eles; na biblioteca, informe Opcoes::precos_anunciados";

/// O DANFE saiu com os precos sem os tributos (`rtc.precos_sem_tributos`). So' ASCII, como o do cupom.
pub const DANFE_SEM_TRIBUTOS: &str = "o DANFE saiu com os itens e os totais dos produtos sem o IBS, a CBS e o IS que o \
valor total da nota soma: os valores do XML nao deixam calcular o preco com os tributos. A NT 2026.010 (itens 4.8 a \
4.13) exige o preco com eles";

/// O arquivo pronto e o aviso que a face tem de mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Impresso {
    /// O PDF ou os bytes ESC/POS.
    pub bytes: Vec<u8>,
    /// [`DANFCE_SEM_TRIBUTOS`] ou [`DANFE_SEM_TRIBUTOS`]; `None` = nada a avisar.
    pub aviso: Option<&'static str>,
}
