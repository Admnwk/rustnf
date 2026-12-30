// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Camada de aplicacao do `rustnf`: o que a linha de comando, a API HTTP e uma interface de desktop compartilham.
//!
//! Sem tela, sem servidor HTTP e sem analise de argumentos. Nenhuma regra fiscal mora aqui: cada operacao le a
//! entrada ja em memoria, chama a biblioteca `rustnf` e devolve o resultado.
//!
//! * [`nucleo`] e [`emissao`] -- calculo, montagem da DPS, DANFSe, emissao, consulta e cancelamento;
//! * [`erro`] -- o erro unico, com codigo de saida e envelope JSON;
//! * [`segredo`] -- senha em memoria, com `Debug` redigido;
//! * [`config`] -- o arquivo de configuracao (TOML), comum a todas as interfaces;
//! * [`cofre`] -- onde a senha do certificado fica guardada;
//! * [`certificado`] -- abrir o certificado A1 e montar o cliente da Sefin Nacional;
//! * [`por_ambiente`] -- a nota da pasta que e' do outro ambiente (teste ou producao) e' recusada antes de ir a Sefin;
//! * [`por_leiaute`] -- em producao, a consulta e os eventos de cada nota pelo leiaute em que ela foi emitida;
//! * [`eventos`] -- o Id da DPS pelo `[emitente]` e o registro de eventos do contribuinte;
//! * [`notas`] -- a pasta de notas autorizadas e a numeracao da DPS (e, em `notas::nfe`, a da NF-e);
//! * [`nfe`] -- a NF-e (modelo 55): emissao com recuperacao, eventos, inutilizacao, retomada, consulta e DANFE;
//! * [`emitidas`] -- as notas emitidas da pasta para a API e o MCP: lista em paginas, totais do mes, pacote e numeracao;
//! * [`recebidas`] -- as NFS-e RECEBIDAS (distribuicao de DF-e do ADN, so' leitura): sincronizar, listar, mostrar e o cursor,
//!   na pasta `recebidas` da pasta de notas ([`notas::recebidas`]);
//! * [`cadastros`] -- os cadastros de clientes e de servicos (`<pasta>/cadastros/`), para pedir a nota por apelido e codigo;
//! * [`atualizacao`] -- a situacao das notas da pasta conferida contra a Sefin, em lote;
//! * [`agente`] -- o agente de IA com confirmacao humana: acoes, previa, limites, confirmar e recusar (o que a linha de comando, o servidor e a janela compartilham);
//! * [`aguardando`] -- os pedidos de agente que esperam a confirmacao de uma pessoa (`<pasta>/aguardando/`);
//! * [`idempotencia`] -- a chave de idempotencia da emissao (o pedido repetido nunca vira segunda nota);
//! * [`impresso`] -- o DANFE ou o DANFC-e pronto, com o aviso que a face tem de mostrar;
//! * [`limites`] -- os tetos de valor e de quantidade do `[limites]`;
//! * [`trilha`] -- o registro de quem pediu o que (`<pasta>/trilha/AAAA-MM.jsonl`);
//! * [`atomico`] -- gravacao atomica de arquivo, para quem guarda algo na pasta de notas;
//! * [`ncm`] -- a tabela da NCM atualizada pelo Portal Unico, por cima da embutida (`<pasta>/tabelas/ncm.json`);
//! * [`stripe`] -- a ponte do Stripe: a assinatura do webhook, o evento e a sessao paga do Checkout que vira o pedido da NFS-e.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod agente;
pub mod aguardando;
pub mod atomico;
pub mod atualizacao;
pub mod cadastros;
pub mod cep;
pub mod certificado;
pub mod cofre;
pub mod config;
mod disco;
pub mod emissao;
pub mod emitidas;
pub mod erro;
pub mod eventos;
pub mod idempotencia;
pub mod impresso;
pub mod limites;
pub mod mei;
pub mod mensal;
pub mod ncm;
pub mod nfce;
pub mod nfe;
pub mod notas;
pub mod nucleo;
pub mod pedido;
pub mod por_ambiente;
pub mod por_leiaute;
pub mod recebidas;
pub mod segredo;
pub mod stripe;
pub mod trilha;

#[cfg(test)]
mod testes_adn;
#[cfg(test)]
mod testes_comuns;
#[cfg(test)]
mod testes_eventos;
#[cfg(test)]
mod testes_sefin;
