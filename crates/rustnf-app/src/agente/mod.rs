// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O agente de IA com confirmacao humana, sem transporte: o catalogo de acoes, a previa de cada pedido, os limites, a
//! confirmacao e a recusa de um pedido aguardando e o registro de cada passo. E' o que a linha de comando, o servidor
//! HTTP e MCP e a janela compartilham; so' o que depende de HTTP (perfil do token, rotas, envelope) fica na linha de
//! comando.
//!
//! * [`Acao`] -- cada coisa com efeito fiscal, com o nome da ferramenta MCP;
//! * [`Motor`] -- quem executa: a pasta de notas, os limites e o servico de cada documento; [`executar`] escolhe o
//!   servico da acao;
//! * [`previa_do_pedido`] e [`previa`] -- a previa do pedido e o valor que os limites conferem;
//! * [`confirmar`], [`recusar`], [`listar`], [`mostrar`] e [`guardar`] -- o ciclo de vida do pedido aguardando
//!   ([`crate::aguardando`]), cada passo no registro ([`crate::trilha`]); [`Quem`] diz por onde a pessoa chegou.

mod acao;
mod decisao;
pub mod documentos;
mod motor;
mod pedidos;
pub mod previa;
#[cfg(test)]
mod testes;

pub use acao::Acao;
pub use decisao::{
    anotar_limites, aviso_do_pedido_preso, codigo_do_erro, conferir_limites, confirmar,
    corpo_do_pedido, guardar, listar, mostrar, previa_do_pedido, recusar, registrar,
    registrar_desfecho, reservar_limite, Quem, AVISO_DESFECHO,
};
pub use motor::{executar, Motor, Saida};
pub use pedidos::{
    data_hora_do_pedido, imagem_do_pedido, posicao_do_pedido, separar_modo, MotivoPedido,
    PedidoBaixar, PedidoCancelar, PedidoCancelarEntrega, PedidoComprovarEntrega, PedidoCorrigir,
    PedidoEntrega, PedidoInsucessoEntrega, PedidoInutilizar, PedidoManifestar, TipoEntregaPedido,
    TipoPedido,
};
pub use previa::{Documento, Fontes, Previa};
