// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Servidor MCP em `POST /mcp`, transporte Streamable HTTP, so' com resposta JSON (sem SSE) e sem estado.
//!
//! Especificacao implementada: **2026-07-28** (revisao vigente na data da leitura, 2026-11-20), pagina do
//! transporte <https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http>:
//! cada requisicao e' independente e leva a versao, o cliente e as capacidades em `_meta`; cabecalhos
//! `MCP-Protocol-Version`, `Mcp-Method` e `Mcp-Name` conferidos contra o corpo (`-32020` com HTTP 400);
//! versao desconhecida devolve `-32022` listando as aceitas; metodo desconhecido, HTTP 404 e `-32601`;
//! `server/discover`, `tools/list` e `tools/call`; `resultType: "complete"`; `ttlMs` e `cacheScope` nos resultados
//! de lista e de descoberta; `Origin` invalido, HTTP 403 (conferido antes, em [`crate::http`]).
//!
//! Compatibilidade com a revisao anterior, **2025-11-25**
//! (<https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle>): `initialize` responde com a versao
//! `2025-11-25` e as capacidades (sem `MCP-Session-Id`, que a especificacao deixa opcional), a notificacao
//! `notifications/initialized` recebe `202 Accepted`, e os pedidos seguintes levam `MCP-Protocol-Version: 2025-11-25`.
//!
//! Fora do que foi implementado: SSE (respostas em fluxo e `subscriptions/listen`), `GET` e `DELETE` no endpoint
//! (405), recursos, modelos de mensagem, logging, completions, tarefas, ciclos de entrada adicional (MRTR), paginacao
//! (`nextCursor`), versoes anteriores a 2025-11-25 e autorizacao OAuth (as ferramentas de emissao usam um Bearer
//! fixo do operador).

mod ferramentas;
mod ferramentas_aguardando;
mod ferramentas_cadastros;
mod ferramentas_emitidas;
mod ferramentas_nfce;
mod ferramentas_nfe;
mod ferramentas_recebidas;
mod nucleo;
mod schemas;
pub mod schemas_cadastros;
pub mod schemas_emitidas;
pub mod schemas_nfce;
pub mod schemas_nfe;
pub mod schemas_recebidas;
mod transporte_http;
mod transporte_stdio;

use crate::acesso::Perfil;

pub use ferramentas::{buscar, listar, todas, Ferramenta, Uso};
pub use schemas::{
    atualizacao, cancelamento, consulta, consulta_dps, consulta_evento, danfse, dps,
    dps_de_emissao, operacao, registro_de_evento,
};
pub use transporte_http::tratar;
pub use transporte_stdio::{servir_stdio, LIMITE_LINHA};

/// Revisao da especificacao implementada por inteiro.
pub const VERSAO_MODERNA: &str = "2026-07-28";
/// Revisao anterior, atendida com `initialize`.
pub const VERSAO_LEGADA: &str = "2025-11-25";
/// Pagina do transporte na revisao implementada.
pub const ESPECIFICACAO: &str =
    "https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http";

const META_VERSAO: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPACIDADES: &str = "io.modelcontextprotocol/clientCapabilities";
const META_SERVIDOR: &str = "io.modelcontextprotocol/serverInfo";

const PARSE: i64 = -32700;
const REQUISICAO: i64 = -32600;
const METODO: i64 = -32601;
const PARAMETROS: i64 = -32602;
const CABECALHO: i64 = -32020;
const VERSAO_NAO_SUPORTADA: i64 = -32022;

const INSTR_BASE: &str = "Emissor de NFS-e nacional, de NF-e (modelo 55) e de NFC-e (modelo 65). Ferramentas livres (calcular, conferir, montar, gerar o DANFE) sempre; as demais so' com o servidor iniciado com emissao e o Bearer do operador, e cada token tem um perfil (leitura, preparar ou emitir) que decide o que ele alcanca.";

/// O que o agente precisa saber, conforme o perfil do token que ele usa.
fn instrucoes(perfil: Option<Perfil>) -> String {
    let fluxo = "Para pedir uma nota so' pelo nome do cliente, do servico e do produto: procure o cliente (listar_clientes), cadastre-o se faltar (gravar_cliente), o mesmo para o servico (listar_servicos, gravar_servico) e para o produto da NF-e e da NFC-e (listar_produtos, gravar_produto; no item, \"produto\": \"cafe\"), confira o pedido (conferir_dps com cliente e servico, ou conferir_nfe com cliente e produto) e so' entao chame a ferramenta de emissao (emitir_nfse, emitir_nfe, emitir_nfce): o programa completa o tomador, o servico, o item e os valores pelo cadastro, e NUNCA escolhe entre dois cadastros parecidos (volta a lista de candidatos: repita com o apelido exato). As ferramentas de cadastro nao emitem nada. Sobre o que ja saiu: totais_do_mes diz quanto a empresa faturou, listar_notas procura as notas emitidas, pacote_do_mes junta tudo para o contador, numeros_das_notas mostra os numeros pulados e mostrar_certificado, a validade do certificado. Produto sem NCM: procure com buscar_ncm pela descricao e mostre as opcoes a pessoa, que escolhe (o programa nunca escolhe). Recusa ou retorno da SEFAZ que a pessoa nao entendeu: explicar_retorno_nfe com o cStat e o xMotivo diz o que houve e o que fazer.";
    let fim = match perfil {
        None => " Sem token so' as ferramentas livres aparecem; mande o Bearer para ver as outras.",
        Some(Perfil::Leitura) => " Este token so' le: consulta, confere, lista e acompanha (listar_aguardando, mostrar_aguardando); nao grava cadastro nem emite. Para isso peca a quem administra o token de preparar.",
        Some(Perfil::Preparar) => " Este token PREPARA: a ferramenta de emissao (e a de cancelamento, evento, correcao, inutilizacao e retomada) NAO executa. Ela confere o pedido e devolve a PREVIA com o id e a frase \"aguardando a confirmacao de uma pessoa\". Mostre a previa a pessoa, diga que ela confirma pelo programa (linha de comando `rustnf aguardando confirmar <id>` ou a API HTTP) e acompanhe por mostrar_aguardando. NUNCA tente confirmar: nao existe ferramenta que confirme, e o pedido vence se ninguem decidir. Limites de valor configurados no servidor recusam o pedido na hora, com o numero que estourou.",
        Some(Perfil::Emitir) => " Este token emite direto: a ferramenta de emissao executa na hora (dentro dos limites de valor configurados, se houver). Confira sempre antes.",
    };
    format!("{INSTR_BASE} {fluxo}{fim}")
}
