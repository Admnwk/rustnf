// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A distribuicao de DF-e da NFS-e pelo Ambiente de Dados Nacional (ADN), rota dos contribuintes: baixar as NFS-e e os
//! eventos em que o titular do certificado figura como emitente, tomador ou intermediario, na sequencia de NSU.
//!
//! * [`CursorAdn`]: o estado que a aplicacao PERSISTE (ultimo NSU, espera, lacunas);
//! * [`DocAdn`], [`ConteudoAdn`]: cada documento do lote, aberto (GZip e Base64) e lido (`ler_nfse`, `ler_evento`); o que
//!   nao abre ou nao le volta cru, nunca descartado;
//! * [`ResultadoAdn`], [`DesfechoAdn`]: o desfecho em palavras;
//! * `ClienteNfse::distribuir`, `sincronizar`, `sincronizar_gravando` e `primeiro_nsu` ([`PrimeiroNsuAdn`]): a
//!   chamada, sobre o mesmo [`Transporte`](super::sefin::Transporte) (mTLS com o A1) da Sefin Nacional.
//!
//! So' o titular do certificado e' consultado: a biblioteca informa `cnpjConsulta` (ou `cpfConsulta`) com o documento do
//! PROPRIO certificado. O Manual dos Contribuintes (secao 1.1.1) diz que sem o parametro vem o titular, mas o ADN da
//! producao restrita recusa a consulta sem ele (`REJEICAO`, HTTP 400, sem codigo de erro) e a aceita com ele
//! (`TipoConsulta` `CnpjBase`). Nada de procuracao nem de outra raiz de CNPJ.
//!
//! # A regra do cursor
//!
//! O pedido vai com o `ult_nsu` do cursor, e o cliente DESCARTA o que voltar com NSU menor ou igual a ele: assim vale
//! tanto se a API entrega a partir do NSU pedido quanto se entrega a partir do seguinte. O cursor so' anda para o maior
//! NSU recebido, nunca volta e nunca entrega o mesmo NSU duas vezes. Buraco no meio do lote vira lacuna, buscada depois
//! um a um (`lote=false`); "nenhum documento com o NSU informado" (E2230) tira a lacuna da lista. Depois do "nenhum
//! documento" o cliente nao chama a rede por uma hora. Rejeicao e falha de rede nao mexem no cursor. A biblioteca decide
//! o proximo NSU e quando esperar; a aplicacao grava, a cada lote, os documentos e o cursor novo na mesma transacao
//! (`sincronizar_gravando`).
//!
//! # O que a norma nao diz (e o que o cliente faz)
//!
//! * Se `GET /DFe/{NSU}` comeca no proprio NSU ou no seguinte: o descarte por `ult_nsu` cobre os dois.
//! * O tamanho do lote do contribuinte: o cliente nao supoe um; segue pedindo ate o "nenhum documento". O Manual dos
//!   Municipios (secao 1.4.2) fala em lote de ate 50 DF-e.
//! * Se o NSU do contribuinte e' continuo: o cliente trata buraco como lacuna e a fecha pelo NSU exato; salto maior que
//!   [`LACUNA_MAXIMA`] nao entra no cursor e volta em `irrecuperaveis` (prudencia, nao vem da norma).
//! * Base64 duplo no `ArquivoXml`: aceita as duas formas (a da Sefin tem; a do ADN nao esta documentada).
//! * Limite de requisicoes (429) e tempo de retencao: nao documentados; 429 cai como servico indisponivel e o cursor nao
//!   mexe.
//! * A espera de uma hora depois do "nenhum documento" vem do Manual dos Municipios (secao 1.4.2, alinea b) e da FAQ da
//!   NFS-e v1.3; o Manual dos Contribuintes nao a repete. E' aplicada ao contribuinte por prudencia.
//! * O endereco de producao do ADN nao consta do manual (so' o da producao restrita); `ADN_PRODUCAO` segue o mesmo
//!   caminho no dominio de producao do portal.
//!
//! # Fontes
//!
//! Manual dos Contribuintes, APIs do ADN, v1.1 (03/11/2026); Anexo IV do ADN v1.00; Manual dos Municipios, APIs do ADN,
//! v2.0. Enderecos em `docs/FONTES.md`.

mod cliente;
mod cursor;
mod documento;
mod resposta;
mod resultado;

pub use cliente::{LACUNAS_POR_RODADA, LACUNA_MAXIMA};
pub use cursor::{CursorAdn, FaixaNsuAdn, ESPERA};
pub use documento::{ConteudoAdn, DocAdn, PapelTitular, TipoDocumentoAdn, TipoEventoAdn};
pub use resultado::{DesfechoAdn, PrimeiroNsuAdn, ResultadoAdn};

/// A base do ADN (rota dos contribuintes) em producao.
pub const ADN_PRODUCAO: &str = "https://adn.nfse.gov.br/contribuintes";
/// A base do ADN (rota dos contribuintes) em producao restrita.
pub const ADN_RESTRITA: &str = "https://adn.producaorestrita.nfse.gov.br/contribuintes";

/// "Nenhum documento localizado a partir do NSU": E2220 no Manual dos Contribuintes (secao 1.1.2), E2215 no Anexo IV;
/// E2230 e' o mesmo caso para a consulta de um NSU so'.
pub(crate) const CODIGOS_NENHUM_DOCUMENTO: [&str; 3] = ["E2220", "E2215", "E2230"];
/// Certificado de transmissao recusado (Manual dos Contribuintes, secao 1.1.2): invalido, revogado, cadeia, expirado, LCR.
pub(crate) const CODIGOS_CERTIFICADO: [&str; 5] = ["E2210", "E2211", "E2212", "E2213", "E2214"];

/// O teto do XML aberto (bomba de descompressao): 20 MiB, como o da NF-e.
pub(crate) const LIMITE_XML: usize = 20 * 1024 * 1024;
