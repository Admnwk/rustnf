// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O transporte stdio (`rustnf mcp`): o cliente de desktop abre o processo e conversa por `stdin` e `stdout`.
//!
//! Regras da especificacao, cada uma conferida na pagina (lida em 2026-12-01) e onde este arquivo as segue:
//!
//! * **Uma mensagem por linha, UTF-8, sem quebra de linha dentro**
//!   (<https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio>, "the server reads
//!   JSON-RPC messages from stdin ... delimited by newlines, and MUST NOT contain embedded newlines"; igual na
//!   2025-11-25, <https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#stdio>): [`ler_linha`]
//!   corta em `\n` e [`escrever`] grava o JSON compacto (o `serde_json` escapa o `\n` de dentro dos textos) mais um `\n`.
//! * **`stdout` so' com mensagem MCP, log em `stderr`** ("The server MUST NOT write anything to its stdout that is not
//!   a valid MCP message"): este modulo so' escreve no `stdout` por [`escrever`]; todo diagnostico do caminho vai por
//!   `eprintln!`, e o teste `tests/mcp_stdio.rs` confere que cada linha do `stdout` e' JSON-RPC.
//! * **Encerramento**: "Servers SHOULD exit promptly when their standard input is closed": [`servir_stdio`] termina
//!   com sucesso quando o `stdin` chega ao fim, e tambem quando o `stdout` se fecha (o cliente foi embora).
//! * **Sem cabecalhos**: "There is no header layer" na revisao 2026-07-28; `MCP-Protocol-Version`, `Mcp-Method` e
//!   `Mcp-Name` sao so' do HTTP, e o corpo e' a fonte da verdade (o `_meta` de cada mensagem leva versao e
//!   capacidades): [`Conversa`] nao confere espelho nenhum.
//! * **Lote**: a revisao 2025-06-18 retirou o lote JSON-RPC
//!   (<https://modelcontextprotocol.io/specification/2025-06-18/changelog>, "Remove support for JSON-RPC batching"),
//!   e a 2026-07-28 diz "each message is a single JSON-RPC request, notification, or response": uma linha com
//!   array recebe o mesmo erro `-32600` do HTTP.
//! * **Notificacao e resposta do cliente**: nao tem resposta ("notificacao"; a resposta do cliente a um pedido do
//!   servidor nao existe, o servidor nunca pede).
//! * **Duas eras no mesmo processo** (<https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning>,
//!   "Backward Compatibility with Initialization-Based Versions"): mensagem com `_meta` de versao (ou
//!   `server/discover`) e' servida sem estado pela 2026-07-28; `initialize` seleciona a 2025-11-25 para o resto do
//!   processo e guarda o `clientInfo`. Pedido da revisao anterior ANTES do `initialize` (fora `ping`) recebe erro
//!   explicando as duas saidas, como a especificacao quer ("fail deterministically").
//!
//! O que nao existe: `notifications/cancelled` (as mensagens sao tratadas em ordem; nenhuma ferramenta e' longa o
//! bastante para o cliente precisar abandonar), SSE, `subscriptions/listen`, MRTR.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use rustnf_app::trilha::Solicitante;
use serde_json::{json, Value};
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt,
};

use super::nucleo::{completar, erro_rpc, processar, sucesso, Envelope, Era, Saida, Situacao};
use super::{PARAMETROS, REQUISICAO};
use crate::acesso::Perfil;
use crate::erro::Erro;
use crate::http::Estado;

/// O maior tamanho de uma linha de entrada, em bytes (o mesmo teto padrao do corpo HTTP).
pub const LIMITE_LINHA: usize = 1024 * 1024;

/// O que a conversa de um processo guarda: se o `initialize` ja veio e quem o cliente disse ser.
struct Conversa {
    iniciada: AtomicBool,
    cliente: Mutex<Solicitante>,
}

impl Conversa {
    fn nova() -> Self {
        Self {
            iniciada: AtomicBool::new(false),
            cliente: Mutex::new(Solicitante::declarado("")),
        }
    }
}

impl Envelope for Conversa {
    fn transporte(&self) -> &'static str {
        "stdio"
    }

    fn declara_moderna(&self) -> bool {
        false
    }

    fn conferir_versao(&self, _versao: &str, _id: &Value) -> Result<(), Saida> {
        Ok(())
    }

    fn conferir_metodo(
        &self,
        _metodo: &str,
        _params: Option<&Value>,
        _id: &Value,
    ) -> Result<(), Saida> {
        Ok(())
    }

    fn conferir_legada(&self, metodo: &str, id: &Value) -> Result<(), Saida> {
        if metodo == "ping" || self.iniciada.load(Ordering::Acquire) {
            return Ok(());
        }
        Err(erro_rpc(
            Situacao::Invalida,
            id,
            PARAMETROS,
            "pedido sem _meta antes do initialize: envie initialize (revisao 2025-11-25) ou leve em _meta \
             io.modelcontextprotocol/protocolVersion e io.modelcontextprotocol/clientCapabilities (revisao 2026-07-28)",
            None,
        ))
    }

    fn solicitante_do_envelope(&self) -> Solicitante {
        Solicitante::declarado("")
    }

    fn solicitante_da_sessao(&self) -> Solicitante {
        self.cliente
            .lock()
            .map(|c| c.clone())
            .unwrap_or_else(|_| Solicitante::declarado(""))
    }

    fn iniciou(&self, cliente: Solicitante) {
        if let Ok(mut c) = self.cliente.lock() {
            *c = cliente;
        }
        self.iniciada.store(true, Ordering::Release);
    }

    fn recusa(&self, era: Era, id: &Value, erro: Erro) -> Saida {
        // sem HTTP, a recusa do perfil e' o resultado da ferramenta com `isError`, que o agente le
        sucesso(
            id,
            completar(
                era,
                super::ferramentas::resultado_texto(erro.to_string(), true),
            ),
        )
    }
}

/// Uma linha lida.
enum Lida {
    /// Fim da entrada.
    Fim,
    /// A linha, sem o terminador.
    Texto(Vec<u8>),
    /// A linha passou do limite e foi descartada ate o fim dela.
    Grande,
}

/// Le uma linha de ate [`LIMITE_LINHA`] bytes; o excedente e' descartado ate o `\n`.
async fn ler_linha<L: AsyncBufRead + Unpin>(entrada: &mut L) -> std::io::Result<Lida> {
    let mut bytes = Vec::new();
    let mut parte = (&mut *entrada).take(LIMITE_LINHA as u64 + 1);
    let lidos = parte.read_until(b'\n', &mut bytes).await?;
    if lidos == 0 {
        return Ok(Lida::Fim);
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        return Ok(Lida::Texto(bytes));
    }
    if bytes.len() <= LIMITE_LINHA {
        // fim da entrada sem `\n`: a ultima linha vale
        return Ok(Lida::Texto(bytes));
    }
    // passou do limite: joga fora o resto da linha sem guardar
    loop {
        let mut resto = Vec::new();
        let mut parte = (&mut *entrada).take(LIMITE_LINHA as u64);
        let n = parte.read_until(b'\n', &mut resto).await?;
        if n == 0 || resto.last() == Some(&b'\n') {
            return Ok(Lida::Grande);
        }
    }
}

/// Grava UMA mensagem: o JSON compacto e um `\n`. O `serde_json` escapa quebra de linha dentro dos textos.
async fn escrever<S: AsyncWrite + Unpin>(saida: &mut S, mensagem: &Value) -> std::io::Result<()> {
    let mut texto = mensagem.to_string();
    texto.push('\n');
    saida.write_all(texto.as_bytes()).await?;
    saida.flush().await
}

/// A mensagem de saida que corresponde ao resultado do nucleo; `None` para notificacao.
fn resposta(saida: Saida) -> Option<Value> {
    match saida {
        Saida::Aceito => None,
        Saida::Rpc(_, corpo) => Some(corpo),
        // o nucleo converte a recusa pelo envelope; so' o HTTP a produz
        Saida::Recusa(e) => Some(json!({
            "jsonrpc": "2.0", "id": null,
            "error": {"code": REQUISICAO, "message": e.to_string()}
        })),
    }
}

/// Le o `stdin` ate o fim e responde no `stdout`, uma mensagem por linha. `perfil` e' o do processo inteiro (`None`:
/// so' as ferramentas livres).
///
/// # Errors
///
/// So' [`Erro::Interno`] se a leitura da entrada falhar; `stdout` fechado encerra sem erro (o cliente se foi).
pub async fn servir_stdio<L, S>(
    estado: &Estado,
    perfil: Option<Perfil>,
    entrada: L,
    mut saida: S,
) -> Result<(), Erro>
where
    L: AsyncRead + Unpin,
    S: AsyncWrite + Unpin,
{
    let mut entrada = tokio::io::BufReader::new(entrada);
    let conversa = Conversa::nova();
    loop {
        let resposta = match ler_linha(&mut entrada).await.map_err(|_| Erro::Interno)? {
            Lida::Fim => return Ok(()),
            Lida::Texto(bytes) if bytes.iter().all(u8::is_ascii_whitespace) => continue,
            Lida::Texto(bytes) => resposta(processar(estado, &conversa, &bytes, perfil).await),
            Lida::Grande => Some(
                json!({"jsonrpc": "2.0", "id": null, "error": {"code": REQUISICAO,
                    "message": format!("linha maior que {LIMITE_LINHA} bytes")}}),
            ),
        };
        if let Some(r) = resposta {
            if escrever(&mut saida, &r).await.is_err() {
                return Ok(());
            }
        }
    }
}
