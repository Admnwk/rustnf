// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A API HTTP descrita em OpenAPI 3.1 (`GET /openapi.json` e `rustnf openapi`), para quem integra gerar o cliente.
//!
//! O documento sai da tabela de rotas (`super::classes`) e dos esquemas que o MCP ja' usa: a rota que falta aqui, ou que sobra,
//! derruba um teste. O OpenAPI 3.1 usa o JSON Schema 2020-12, o mesmo do MCP, entao o esquema do pedido e' um so'.
//!
//! O corpo da resposta de sucesso vai como objeto livre: quem diz os campos e' o README. O erro tem forma unica.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{json, Map, Value};

use super::classes::ROTAS;
use super::{resposta_json, Estado};
use crate::acesso::Classe;
use crate::mcp::{
    self, schemas_cadastros, schemas_emitidas, schemas_nfce, schemas_nfe, schemas_recebidas,
};

/// O corpo que a rota le.
enum Corpo {
    Nada,
    /// JSON com este esquema.
    Json(fn() -> Value),
    /// JSON que pode faltar: sem ele vale o padrao.
    Opcional(fn() -> Value),
    /// O corpo e' um arquivo destes tipos.
    Arquivo(&'static [&'static str]),
}

/// Os parametros da query.
enum Query {
    Nada,
    /// Os campos deste esquema do MCP, com o mesmo nome.
    Do(fn() -> Value),
    /// `(nome, tipo, descricao)`.
    Lista(&'static [(&'static str, &'static str, &'static str)]),
}

/// O que a rota devolve quando da certo.
enum Resposta {
    Json,
    /// Um arquivo destes tipos.
    Arquivo(&'static [&'static str]),
}

struct Rota {
    metodo: &'static str,
    caminho: &'static str,
    /// `operationId`: o nome da ferramenta do MCP que faz o mesmo, quando ha uma.
    id: &'static str,
    resumo: &'static str,
    corpo: Corpo,
    query: Query,
    resposta: Resposta,
}

const fn rota(
    metodo: &'static str,
    caminho: &'static str,
    id: &'static str,
    resumo: &'static str,
    corpo: Corpo,
) -> Rota {
    Rota {
        metodo,
        caminho,
        id,
        resumo,
        corpo,
        query: Query::Nada,
        resposta: Resposta::Json,
    }
}

impl Rota {
    const fn com(mut self, query: Query) -> Self {
        self.query = query;
        self
    }

    const fn devolve(mut self, tipos: &'static [&'static str]) -> Self {
        self.resposta = Resposta::Arquivo(tipos);
        self
    }
}

const XML: &[&str] = &["application/xml"];
const PDF: &[&str] = &["application/pdf"];
const ESTRITO: (&str, &str, &str) = (
    "estrito",
    "boolean",
    "true recusa o pedido com campo desconhecido; false o ignora e o devolve em campos_desconhecidos.",
);
const BUSCA: Query = Query::Lista(&[(
    "busca",
    "string",
    "So' os que casam com o texto (sem acento).",
)]);
const TROCAR: Query = Query::Lista(&[(
    "trocar",
    "boolean",
    "true troca o cadastro inteiro que ja' existe com este nome.",
)]);
const IMPORTAR: Query = Query::Lista(&[
    (
        "formato",
        "string",
        "csv ou json; sem ele, o programa descobre.",
    ),
    ("substituir", "boolean", "true troca os que ja' existem."),
]);
const ARQUIVO_DE_CADASTRO: Corpo = Corpo::Arquivo(&["text/csv", "application/json"]);

use Corpo::{Arquivo, Json, Nada, Opcional};

/// As rotas, na ordem da tabela de classes. `/mcp` fica fora: e' JSON-RPC, com a especificacao dele.
const DESCRITAS: &[Rota] = &[
    rota(
        "GET",
        "/health",
        "health",
        "Diz se o servidor esta no ar, a versao e o que ele pode emitir.",
        Nada,
    ),
    rota("GET", "/openapi.json", "openapi", "Este documento.", Nada),
    rota(
        "POST",
        "/calcular",
        "calcular_cbs_ibs",
        "Previa do IBS e da CBS de um servico.",
        Json(mcp::operacao),
    ),
    rota(
        "POST",
        "/dps/conferir",
        "conferir_dps",
        "Confere a DPS sem enviar nada.",
        Json(schemas_cadastros::dps_por_referencia),
    )
    .com(Query::Lista(&[ESTRITO])),
    rota(
        "POST",
        "/dps/montar",
        "montar_dps",
        "O XML da DPS, sem assinatura.",
        Json(schemas_cadastros::dps_por_referencia),
    )
    .com(Query::Lista(&[ESTRITO])),
    rota(
        "POST",
        "/danfse",
        "gerar_danfse",
        "O DANFSe em PDF, do XML da NFS-e.",
        Arquivo(XML),
    )
    .com(Query::Lista(&[
        (
            "situacao",
            "string",
            "A marca do documento: valida, cancelada ou substituida.",
        ),
        ("canhoto", "boolean", "false tira o canhoto."),
    ]))
    .devolve(PDF),
    rota(
        "POST",
        "/nfe/conferir",
        "conferir_nfe",
        "Confere o pedido da NF-e sem rede e sem gastar numero.",
        Json(schemas_nfe::pedido),
    )
    .com(Query::Lista(&[ESTRITO])),
    rota(
        "POST",
        "/nfe/montar",
        "montar_nfe",
        "O XML da NF-e, sem assinatura.",
        Json(schemas_nfe::pedido),
    )
    .com(Query::Lista(&[ESTRITO])),
    rota(
        "POST",
        "/nfe/danfe",
        "gerar_danfe",
        "O DANFE em PDF, do nfeProc.",
        Arquivo(XML),
    )
    .com(Query::Lista(&[
        (
            "canhoto",
            "boolean",
            "Com ou sem o canhoto; sem o parametro, vale a configuracao.",
        ),
        ("cancelada", "boolean", "true imprime a marca de cancelada."),
    ]))
    .devolve(PDF),
    rota(
        "GET",
        "/nfe/ncm",
        "buscar_ncm",
        "Procura o NCM pela descricao ou confere um codigo.",
        Nada,
    )
    .com(Query::Do(schemas_nfe::ncm)),
    rota(
        "GET",
        "/nfe/explicar/{cstat}",
        "explicar_retorno_nfe",
        "O que quer dizer um codigo de retorno da SEFAZ e o que fazer.",
        Nada,
    )
    .com(Query::Lista(&[(
        "motivo",
        "string",
        "O xMotivo que a SEFAZ devolveu.",
    )])),
    rota(
        "POST",
        "/nfce/danfce",
        "gerar_danfce",
        "O cupom da NFC-e em PDF de bobina ou em bytes ESC/POS.",
        Arquivo(XML),
    )
    .com(Query::Lista(&[
        ("formato", "string", "pdf (o padrao) ou escpos."),
        ("largura", "integer", "Largura da bobina, em milimetros."),
        ("colunas", "integer", "Colunas da impressora, no ESC/POS."),
        ("resumido", "boolean", "true tira a lista de produtos."),
        (
            "via_estabelecimento",
            "boolean",
            "true imprime a via do estabelecimento (contingencia).",
        ),
        (
            "tributos_por_item",
            "boolean",
            "true mostra os tributos em cada item.",
        ),
        ("cancelada", "boolean", "true imprime a marca de cancelada."),
    ]))
    .devolve(&["application/pdf", "application/octet-stream"]),
    rota(
        "POST",
        "/nfe/emitir",
        "emitir_nfe",
        "Emite a NF-e.",
        Json(schemas_nfe::pedido),
    )
    .com(Query::Lista(&[ESTRITO])),
    rota(
        "POST",
        "/nfe/epec",
        "registrar_epec",
        "Emite a NF-e em contingencia EPEC.",
        Json(schemas_nfe::pedido_epec),
    )
    .com(Query::Lista(&[ESTRITO])),
    rota(
        "POST",
        "/nfe/cancelar",
        "cancelar_nfe",
        "Cancela a NF-e.",
        Json(schemas_nfe::cancelamento),
    ),
    rota(
        "POST",
        "/nfe/corrigir",
        "corrigir_nfe",
        "Registra a carta de correcao.",
        Json(schemas_nfe::correcao),
    ),
    rota(
        "POST",
        "/nfe/entrega/comprovar",
        "comprovar_entrega_nfe",
        "Registra o comprovante de entrega.",
        Json(schemas_nfe::comprovante_entrega),
    ),
    rota(
        "POST",
        "/nfe/entrega/insucesso",
        "registrar_insucesso_nfe",
        "Registra o insucesso na entrega.",
        Json(schemas_nfe::insucesso_entrega),
    ),
    rota(
        "POST",
        "/nfe/entrega/cancelar",
        "cancelar_entrega_nfe",
        "Cancela o evento de entrega.",
        Json(schemas_nfe::cancelamento_entrega),
    ),
    rota(
        "POST",
        "/nfe/inutilizar",
        "inutilizar_nfe",
        "Inutiliza uma faixa de numeros.",
        Json(schemas_nfe::inutilizacao),
    ),
    rota(
        "GET",
        "/nfe/status",
        "status_sefaz",
        "Pergunta se a SEFAZ esta no ar.",
        Nada,
    )
    .com(Query::Do(schemas_nfe::status)),
    rota(
        "GET",
        "/nfe/pendentes",
        "pendentes_nfe",
        "As NF-e sem resultado, sem rede.",
        Nada,
    ),
    rota(
        "POST",
        "/nfe/pendentes/retomar",
        "retomar_pendentes_nfe",
        "Consulta a mesma chave de cada NF-e sem resultado.",
        Nada,
    ),
    rota(
        "GET",
        "/nfe/recebidas",
        "listar_recebidas",
        "As NF-e recebidas da pasta, sem rede.",
        Nada,
    )
    .com(Query::Do(schemas_nfe::lista_recebidas)),
    rota(
        "GET",
        "/nfe/recebidas/cursor",
        "cursor_recebidas",
        "Onde parou a busca das NF-e recebidas.",
        Nada,
    ),
    rota(
        "POST",
        "/nfe/recebidas/sincronizar",
        "sincronizar_recebidas",
        "Baixa as NF-e recebidas que faltam.",
        Opcional(schemas_nfe::sincronizacao),
    ),
    rota(
        "POST",
        "/nfe/recebidas/baixar",
        "baixar_recebida",
        "Baixa uma NF-e recebida pela chave; com ciencia true registra o evento fiscal 210210.",
        Json(schemas_nfe::baixa),
    ),
    rota(
        "POST",
        "/nfe/recebidas/manifestar",
        "manifestar_recebida",
        "Registra a manifestacao do destinatario.",
        Json(schemas_nfe::manifestacao),
    ),
    rota(
        "GET",
        "/nfe/{chave}",
        "consultar_nfe",
        "Consulta a NF-e na SEFAZ e atualiza a pasta.",
        Nada,
    ),
    rota(
        "GET",
        "/recebidas",
        "listar_nfse_recebidas",
        "As NFS-e recebidas da pasta, sem rede.",
        Nada,
    )
    .com(Query::Do(schemas_recebidas::lista)),
    rota(
        "GET",
        "/recebidas/cursor",
        "cursor_nfse_recebidas",
        "Onde parou a busca das NFS-e recebidas.",
        Nada,
    ),
    rota(
        "POST",
        "/recebidas/sincronizar",
        "sincronizar_nfse_recebidas",
        "Baixa as NFS-e recebidas que faltam.",
        Opcional(schemas_recebidas::sincronizacao),
    ),
    rota(
        "GET",
        "/recebidas/{chave}",
        "mostrar_nfse_recebida",
        "Uma NFS-e recebida, sem rede.",
        Nada,
    ),
    rota(
        "POST",
        "/nfce/emitir",
        "emitir_nfce",
        "Emite a NFC-e.",
        Json(schemas_nfce::pedido),
    )
    .com(Query::Lista(&[ESTRITO])),
    rota(
        "POST",
        "/nfce/cancelar",
        "cancelar_nfce",
        "Cancela a NFC-e.",
        Json(schemas_nfce::cancelamento),
    ),
    rota(
        "GET",
        "/nfce/status",
        "status_sefaz_nfce",
        "Pergunta se a SEFAZ esta recebendo NFC-e.",
        Nada,
    ),
    rota(
        "GET",
        "/nfce/pendentes",
        "pendentes_nfce",
        "As NFC-e que ainda dependem da SEFAZ, sem rede.",
        Nada,
    ),
    rota(
        "POST",
        "/nfce/pendentes/retomar",
        "retomar_pendentes_nfce",
        "Consulta e transmite as NFC-e pendentes.",
        Nada,
    ),
    rota(
        "GET",
        "/nfce/{chave}",
        "consultar_nfce",
        "Consulta a NFC-e na SEFAZ e atualiza a pasta.",
        Nada,
    ),
    rota(
        "GET",
        "/clientes",
        "listar_clientes",
        "Os clientes cadastrados.",
        Nada,
    )
    .com(BUSCA),
    rota(
        "POST",
        "/clientes/importar",
        "importar_clientes",
        "Importa clientes de um arquivo: tudo ou nada.",
        ARQUIVO_DE_CADASTRO,
    )
    .com(IMPORTAR),
    rota(
        "GET",
        "/clientes/{apelido}",
        "mostrar_cliente",
        "Um cliente, pelo apelido, pelo documento ou por parte do nome.",
        Nada,
    ),
    rota(
        "PUT",
        "/clientes/{apelido}",
        "gravar_cliente",
        "Grava o cliente deste apelido.",
        Json(schemas_cadastros::cliente),
    )
    .com(TROCAR),
    rota(
        "DELETE",
        "/clientes/{apelido}",
        "apagar_cliente",
        "Apaga o cliente deste apelido exato.",
        Nada,
    ),
    rota(
        "GET",
        "/servicos",
        "listar_servicos",
        "Os servicos cadastrados.",
        Nada,
    )
    .com(BUSCA),
    rota(
        "POST",
        "/servicos/importar",
        "importar_servicos",
        "Importa servicos de um arquivo: tudo ou nada.",
        ARQUIVO_DE_CADASTRO,
    )
    .com(IMPORTAR),
    rota(
        "GET",
        "/servicos/{codigo}",
        "mostrar_servico",
        "Um servico, pelo codigo ou por parte da descricao.",
        Nada,
    ),
    rota(
        "PUT",
        "/servicos/{codigo}",
        "gravar_servico",
        "Grava o servico deste codigo.",
        Json(schemas_cadastros::servico),
    )
    .com(TROCAR),
    rota(
        "DELETE",
        "/servicos/{codigo}",
        "apagar_servico",
        "Apaga o servico deste codigo exato.",
        Nada,
    ),
    rota(
        "GET",
        "/produtos",
        "listar_produtos",
        "Os produtos cadastrados.",
        Nada,
    )
    .com(BUSCA),
    rota(
        "POST",
        "/produtos/importar",
        "importar_produtos",
        "Importa produtos de um arquivo: tudo ou nada.",
        ARQUIVO_DE_CADASTRO,
    )
    .com(IMPORTAR),
    rota(
        "GET",
        "/produtos/{codigo}",
        "mostrar_produto",
        "Um produto, pelo codigo ou por parte da descricao.",
        Nada,
    ),
    rota(
        "PUT",
        "/produtos/{codigo}",
        "gravar_produto",
        "Grava o produto deste codigo.",
        Json(schemas_cadastros::produto),
    )
    .com(TROCAR),
    rota(
        "DELETE",
        "/produtos/{codigo}",
        "apagar_produto",
        "Apaga o produto deste codigo exato.",
        Nada,
    ),
    rota(
        "POST",
        "/emitir",
        "emitir_nfse",
        "Emite a NFS-e.",
        Json(schemas_cadastros::dps_de_emissao_por_referencia),
    )
    .com(Query::Lista(&[ESTRITO])),
    rota(
        "POST",
        "/cancelar",
        "cancelar_nfse",
        "Cancela a NFS-e.",
        Json(mcp::cancelamento),
    ),
    rota(
        "GET",
        "/nfse/{chave}",
        "consultar_nfse",
        "Consulta a NFS-e na Sefin Nacional.",
        Nada,
    ),
    rota(
        "GET",
        "/dps/{id}",
        "consultar_dps",
        "A NFS-e que a DPS gerou.",
        Nada,
    )
    .com(Query::Lista(&[(
        "com_nota",
        "boolean",
        "true traz a nota inteira.",
    )])),
    rota(
        "GET",
        "/nfse/{chave}/eventos/{tipo}/{sequencia}",
        "consultar_evento",
        "Consulta um evento da NFS-e.",
        Nada,
    ),
    rota(
        "POST",
        "/eventos",
        "registrar_evento",
        "Registra um evento que o contribuinte pede.",
        Json(mcp::registro_de_evento),
    ),
    rota(
        "GET",
        "/notas",
        "listar_notas",
        "As notas emitidas da pasta, em paginas, sem rede.",
        Nada,
    )
    .com(Query::Do(schemas_emitidas::lista)),
    rota(
        "GET",
        "/notas/totais",
        "totais_do_mes",
        "Quanto a empresa faturou no mes, sem rede.",
        Nada,
    )
    .com(Query::Do(schemas_emitidas::mes)),
    rota(
        "GET",
        "/notas/pacote",
        "pacote_do_mes",
        "O .zip do mes para o contador.",
        Nada,
    )
    .com(Query::Do(schemas_emitidas::mes))
    .devolve(&["application/zip"]),
    rota(
        "GET",
        "/notas/numeros",
        "numeros_das_notas",
        "O proximo numero de cada modelo e os pulados.",
        Nada,
    )
    .com(Query::Do(schemas_emitidas::numeros)),
    rota(
        "POST",
        "/notas/atualizar",
        "atualizar_situacoes",
        "Confere na Sefin a situacao das NFS-e da pasta.",
        Opcional(mcp::atualizacao),
    ),
    rota(
        "GET",
        "/certificado",
        "mostrar_certificado",
        "De quem e' o certificado do servidor e ate quando vale.",
        Nada,
    ),
    rota(
        "GET",
        "/aguardando",
        "listar_aguardando",
        "Os pedidos que esperam a confirmacao de uma pessoa.",
        Nada,
    ),
    rota(
        "GET",
        "/aguardando/{id}",
        "mostrar_aguardando",
        "Um pedido, com a previa e o que aconteceu com ele.",
        Nada,
    ),
    rota(
        "POST",
        "/aguardando/{id}/confirmar",
        "confirmar_aguardando",
        "Executa o pedido, uma vez so'.",
        Nada,
    ),
    rota(
        "POST",
        "/aguardando/{id}/recusar",
        "recusar_aguardando",
        "Recusa o pedido.",
        Json(recusa),
    ),
    rota(
        "GET",
        "/trilha",
        "ler_trilha",
        "O registro de quem pediu o que.",
        Nada,
    )
    .com(Query::Lista(&[(
        "mes",
        "string",
        "AAAA-MM; sem ele, o mes de hoje.",
    )])),
    rota(
        "POST",
        "/webhooks/stripe",
        "aviso_do_stripe",
        "O aviso de pagamento do Stripe, provado pela assinatura do cabecalho Stripe-Signature.",
        Arquivo(&["application/json"]),
    ),
    rota(
        "GET",
        "/stripe/pendencias",
        "pendencias_do_stripe",
        "As vendas pagas que ficaram para a pessoa resolver.",
        Nada,
    ),
];

/// As emissoes que aceitam o cabecalho `Idempotency-Key`.
const COM_IDEMPOTENCIA: [&str; 4] = ["/emitir", "/nfe/emitir", "/nfe/epec", "/nfce/emitir"];

/// As rotas que so' existem com a ponte do Stripe ligada.
const DO_STRIPE: [&str; 2] = ["/webhooks/stripe", "/stripe/pendencias"];

/// Abertas, mas o pedido que aponta para um cadastro (`cliente`, `servico`, `produto`) mexe com dado de pessoa e pede o token.
const TOKEN_COM_REFERENCIA: [&str; 4] = [
    "/dps/conferir",
    "/dps/montar",
    "/nfe/conferir",
    "/nfe/montar",
];

/// So' le, menos com `ciencia: true`, que registra um evento fiscal.
const COM_CIENCIA: &str = "/nfe/recebidas/baixar";

fn recusa() -> Value {
    json!({
        "type": "object",
        "properties": {"motivo": {"type": "string", "description": "Por que a pessoa recusou."}},
        "required": ["motivo"],
        "additionalProperties": false
    })
}

/// O esquema do MCP como corpo da rota. O que no MCP vai junto do pedido, na API vai fora dele: a chave de idempotencia no
/// cabecalho, `trocar` na query e o apelido (ou o codigo) no caminho.
fn corpo_da_rota(r: &Rota, esquema: fn() -> Value) -> Value {
    let mut s = esquema();
    let mut fora = vec!["chave_idempotencia"];
    if r.metodo == "PUT" {
        fora.push("trocar");
    }
    // `get_mut`, e nao o indice: escrever por `s["required"]` cria um `null` onde nao havia nada
    if let Some(props) = s.get_mut("properties").and_then(Value::as_object_mut) {
        for nome in &fora {
            props.remove(*nome);
        }
    }
    if r.metodo == "PUT" {
        fora.extend(no_caminho(r.caminho));
    }
    if let Some(exigidos) = s.get_mut("required").and_then(Value::as_array_mut) {
        exigidos.retain(|e| !e.as_str().is_some_and(|e| fora.contains(&e)));
        if exigidos.is_empty() {
            if let Some(o) = s.as_object_mut() {
                o.remove("required");
            }
        }
    }
    s
}

/// Os nomes entre chaves do caminho.
fn no_caminho(caminho: &str) -> Vec<&str> {
    caminho
        .split('/')
        .filter_map(|p| p.strip_prefix('{')?.strip_suffix('}'))
        .collect()
}

fn parametro(nome: &str, onde: &str, exigido: bool, descricao: &Value, esquema: Value) -> Value {
    json!({
        "name": nome,
        "in": onde,
        "required": exigido,
        "description": descricao,
        "schema": esquema,
    })
}

fn parametros(r: &Rota, classe: Classe) -> Vec<Value> {
    let mut v: Vec<Value> = no_caminho(r.caminho)
        .into_iter()
        .map(|nome| {
            let descricao = match nome {
                "chave" => "Chave de acesso da nota.",
                "id" if r.caminho.starts_with("/dps") => "Id da DPS: 42 numeros, ou DPS e os 42.",
                "id" => "O id do pedido.",
                "tipo" => "tpEvento, por exemplo 101103.",
                "sequencia" => "Numero sequencial do evento, a partir de 1.",
                "cstat" => "O codigo de retorno da SEFAZ.",
                "apelido" => "O apelido do cliente.",
                _ => "O codigo do cadastro.",
            };
            parametro(
                nome,
                "path",
                true,
                &json!(descricao),
                json!({"type": "string"}),
            )
        })
        .collect();
    match &r.query {
        Query::Nada => {}
        Query::Lista(l) => v.extend(l.iter().map(|(nome, tipo, descricao)| {
            parametro(
                nome,
                "query",
                false,
                &json!(descricao),
                json!({"type": tipo}),
            )
        })),
        Query::Do(esquema) => {
            let s = esquema();
            let exigido = |nome: &str| {
                s["required"]
                    .as_array()
                    .is_some_and(|e| e.iter().any(|x| x == nome))
            };
            for (nome, campo) in s["properties"].as_object().into_iter().flatten() {
                let mut campo = campo.clone();
                let descricao = campo
                    .as_object_mut()
                    .and_then(|c| c.remove("description"))
                    // CALADO-OK: o campo sem descricao sai no documento sem ela
                    .unwrap_or_default();
                v.push(parametro(nome, "query", exigido(nome), &descricao, campo));
            }
        }
    }
    if COM_IDEMPOTENCIA.contains(&r.caminho) {
        v.push(json!({"$ref": "#/components/parameters/IdempotencyKey"}));
    }
    if matches!(classe, Classe::Efeito | Classe::Cadastro | Classe::Decisao)
        || r.caminho == COM_CIENCIA
    {
        v.push(json!({"$ref": "#/components/parameters/Solicitante"}));
    }
    v
}

/// `tipos` com o mesmo esquema.
fn conteudo(tipos: &[&str], esquema: &Value) -> Value {
    Value::Object(
        tipos
            .iter()
            .map(|t| ((*t).to_string(), json!({"schema": esquema})))
            .collect(),
    )
}

fn respostas(r: &Rota, classe: Classe) -> Value {
    let certo = match r.resposta {
        Resposta::Json => conteudo(&["application/json"], &json!({"type": "object"})),
        Resposta::Arquivo(tipos) => conteudo(tipos, &json!({})),
    };
    let mut v = json!({
        "200": {"description": "Deu certo.", "content": certo},
        "default": {"$ref": "#/components/responses/Erro"},
    });
    if classe == Classe::Efeito || r.caminho == COM_CIENCIA {
        v["202"] = json!({
            "description": "Com o token de preparar: nada foi executado; o pedido espera a confirmacao de uma pessoa.",
            "content": conteudo(&["application/json"], &json!({"type": "object"})),
        });
    }
    if TOKEN_COM_REFERENCIA.contains(&r.caminho) {
        v["401"] = json!({"$ref": "#/components/responses/Erro"});
    }
    if classe != Classe::Livre {
        v["401"] = json!({"$ref": "#/components/responses/Erro"});
        v["403"] = json!({"$ref": "#/components/responses/Erro"});
    }
    v
}

/// O que dizer da rota alem do resumo: quem alcanca e quando ela existe.
fn descricao(r: &Rota, classe: Classe) -> String {
    let quem = match classe {
        Classe::Livre => "Sem token.",
        Classe::Leitura => "Token de qualquer perfil. So' existe com o servidor em --permitir-emissao.",
        Classe::Cadastro => {
            "Token de preparar ou de emitir. So' existe com o servidor em --permitir-emissao."
        }
        Classe::Efeito => {
            "TEM EFEITO FISCAL. Token de emitir (executa) ou de preparar (cria um pedido aguardando, 202). So' existe com o servidor em --permitir-emissao."
        }
        Classe::Decisao => {
            "So' o token de emitir. So' existe com o servidor em --permitir-emissao."
        }
    };
    match r.caminho {
        "/webhooks/stripe" => {
            "Sem token: quem prova o aviso e' a assinatura. So' existe com o servidor em --permitir-emissao e com [stripe] ligado.".into()
        }
        c if DO_STRIPE.contains(&c) => format!("{quem} So' existe com [stripe] ligado."),
        c if TOKEN_COM_REFERENCIA.contains(&c) => format!(
            "{quem} O pedido que usa um cadastro por referencia (cliente, servico ou produto) pede o token, de qualquer perfil, e o servidor em --permitir-emissao."
        ),
        COM_CIENCIA => format!(
            "{quem} Com ciencia true TEM EFEITO FISCAL: o token de emitir executa, o de preparar cria um pedido aguardando (202) e o de leitura recebe 403."
        ),
        _ => quem.to_string(),
    }
}

fn operacao(r: &Rota, classe: Classe) -> Value {
    let mut op = json!({
        "operationId": r.id,
        "summary": r.resumo,
        "description": descricao(r, classe),
        "responses": respostas(r, classe),
    });
    let p = parametros(r, classe);
    if !p.is_empty() {
        op["parameters"] = json!(p);
    }
    let corpo = match &r.corpo {
        Corpo::Nada => None,
        Corpo::Json(s) => Some((true, conteudo(&["application/json"], &corpo_da_rota(r, *s)))),
        Corpo::Opcional(s) => Some((
            false,
            conteudo(&["application/json"], &corpo_da_rota(r, *s)),
        )),
        Corpo::Arquivo(tipos) => Some((true, conteudo(tipos, &json!({})))),
    };
    if let Some((exigido, c)) = corpo {
        op["requestBody"] = json!({"required": exigido, "content": c});
    }
    if classe != Classe::Livre {
        op["security"] = json!([{"bearer": []}]);
    } else if TOKEN_COM_REFERENCIA.contains(&r.caminho) {
        // `{}` = o pedido sem referencia passa sem token
        op["security"] = json!([{}, {"bearer": []}]);
    }
    op
}

/// O documento OpenAPI 3.1 da API inteira, inclusive o que so' existe com a emissao ligada.
#[must_use]
pub fn documento() -> Value {
    let mut caminhos = Map::new();
    for r in DESCRITAS {
        // rota sem linha na tabela derruba um teste daqui; no portao ela seria `Efeito`, e o documento diz o mesmo
        let classe = ROTAS
            .iter()
            .find(|(m, p, _)| *m == r.metodo && *p == r.caminho)
            .map_or(Classe::Efeito, |(_, _, c)| *c);
        let caminho = caminhos
            .entry(r.caminho.to_string())
            .or_insert_with(|| json!({}));
        caminho[r.metodo.to_lowercase()] = operacao(r, classe);
    }
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "rustnf: emissor de NFS-e nacional, NF-e e NFC-e",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "A API HTTP do `rustnf serve`. O README do projeto explica cada rota, os perfis de token e os campos das respostas. O pedido da NF-e esta em docs/NFE_PEDIDO.md.",
            "license": {"name": "MPL-2.0", "identifier": "MPL-2.0"},
        },
        "servers": [{"url": "http://127.0.0.1:8080", "description": "O padrao do rustnf serve."}],
        "paths": caminhos,
        "components": {
            "securitySchemes": {
                "bearer": {
                    "type": "http",
                    "scheme": "bearer",
                    "description": "O token do operador: emitir, preparar ou leitura.",
                }
            },
            "parameters": {
                "IdempotencyKey": parametro(
                    "Idempotency-Key", "header", false,
                    &json!("O mesmo pedido repetido com a mesma chave nunca vira segunda nota."),
                    json!({"type": "string", "minLength": 1, "maxLength": 255}),
                ),
                "Solicitante": parametro(
                    "X-Rustnf-Solicitante", "header", false,
                    &json!("Quem pede, para o registro; ninguem confere."),
                    json!({"type": "string"}),
                ),
            },
            "responses": {
                "Erro": {
                    "description": "O erro em palavras. 400 entrada, 401 token, 403 perfil, 404 nao ha, 409 conflito, 413 corpo grande, 422 recusa de regra fiscal, 502 fisco fora do ar, 504 tempo esgotado (a emissao pode ter saido: confira as notas).",
                    "content": conteudo(&["application/json"], &json!({"$ref": "#/components/schemas/Erro"})),
                }
            },
            "schemas": {
                "Erro": {
                    "type": "object",
                    "properties": {
                        "erro": {
                            "type": "object",
                            "properties": {
                                "codigo": {"type": "string"},
                                "mensagem": {"type": "string"},
                                "campo": {"type": "string", "description": "O campo recusado, quando ha."},
                            },
                            "required": ["codigo", "mensagem"],
                        }
                    },
                    "required": ["erro"],
                }
            },
        },
    })
}

/// O documento do servidor com varios emissores: o mesmo, com o caminho de um emissor em `servers` (`apelido`) ou o molde
/// `/emissores/{apelido}`, e com o token em toda rota.
pub(super) fn documento_do_emissor(apelido: Option<&str>) -> Value {
    let mut d = documento();
    d["servers"] = match apelido {
        Some(a) => json!([{"url": format!("/emissores/{a}"), "description": "Este emissor."}]),
        None => json!([{
            "url": "/emissores/{apelido}",
            "description": "Um emissor do servidor (rustnf serve --emissores).",
            "variables": {"apelido": {"default": "apelido", "description": "O nome da subpasta do emissor."}},
        }]),
    };
    if let Some(caminhos) = d["paths"].as_object_mut() {
        for op in caminhos
            .values_mut()
            .filter_map(Value::as_object_mut)
            .flat_map(Map::values_mut)
        {
            op["security"] = json!([{"bearer": []}]);
            if let Some(descricao) = op["description"].as_str() {
                let texto = format!(
                    "Neste servidor toda rota pede o token do emissor; sem ele, 404. {descricao}"
                );
                op["description"] = json!(texto.replace(" Sem token.", ""));
            }
        }
    }
    d
}

/// `GET /openapi.json`: igual em todo servidor da mesma versao, sem dado de ninguem; por isso dispensa o token.
pub(super) async fn mostrar(State(estado): State<Arc<Estado>>) -> Response {
    let d = match &estado.apelido {
        Some(a) => documento_do_emissor(Some(a)),
        None => documento(),
    };
    resposta_json(StatusCode::OK, &d)
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::collections::BTreeSet;

    /// `/mcp` e' JSON-RPC: descrito pela especificacao do MCP, nao aqui.
    fn descrita_aqui(caminho: &str) -> bool {
        caminho != "/mcp"
    }

    #[test]
    fn toda_rota_da_tabela_esta_no_documento_e_nenhuma_sobra() {
        let tabela: BTreeSet<_> = ROTAS
            .iter()
            .filter(|(_, p, _)| descrita_aqui(p))
            .map(|(m, p, _)| (*m, *p))
            .collect();
        let aqui: BTreeSet<_> = DESCRITAS.iter().map(|r| (r.metodo, r.caminho)).collect();
        assert_eq!(tabela, aqui);
        assert_eq!(aqui.len(), DESCRITAS.len(), "rota repetida");
    }

    #[test]
    fn cada_operacao_tem_nome_unico_e_o_da_ferramenta_e_a_mesma_acao() {
        let nomes: BTreeSet<_> = DESCRITAS.iter().map(|r| r.id).collect();
        assert_eq!(nomes.len(), DESCRITAS.len());
        for r in DESCRITAS {
            let Some(f) = crate::mcp::buscar(r.id) else {
                continue;
            };
            let classe = ROTAS
                .iter()
                .find(|(m, p, _)| *m == r.metodo && *p == r.caminho)
                .map(|(_, _, c)| *c);
            assert_eq!(classe, Some(f.classe), "{}", r.id);
        }
    }

    #[test]
    fn o_que_vai_fora_do_corpo_na_api_nao_aparece_no_corpo() {
        let d = documento();
        let corpo = |rota: &str, metodo: &str| {
            d["paths"][rota][metodo]["requestBody"]["content"]["application/json"]["schema"].clone()
        };
        for rota in COM_IDEMPOTENCIA {
            let s = corpo(rota, "post");
            assert!(s["properties"].is_object(), "{rota}");
            assert!(s["properties"]["chave_idempotencia"].is_null(), "{rota}");
            assert!(d["paths"][rota]["post"]["parameters"]
                .to_string()
                .contains("IdempotencyKey"));
        }
        for (rota, nome) in [
            ("/clientes/{apelido}", "apelido"),
            ("/servicos/{codigo}", "codigo"),
            ("/produtos/{codigo}", "codigo"),
        ] {
            let s = corpo(rota, "put");
            assert!(s["properties"]["trocar"].is_null(), "{rota}");
            assert!(
                !s["required"].to_string().contains(&format!("\"{nome}\"")),
                "{rota}"
            );
        }
    }

    /// Um `null` no lugar de uma lista derruba o gerador de cliente, e o documento em volta continua valido.
    #[test]
    fn nenhum_campo_do_documento_e_nulo() {
        fn nulos(v: &Value, onde: &str, achados: &mut Vec<String>) {
            match v {
                Value::Null => achados.push(onde.to_string()),
                Value::Array(l) => l
                    .iter()
                    .enumerate()
                    .for_each(|(i, x)| nulos(x, &format!("{onde}/{i}"), achados)),
                Value::Object(o) => o
                    .iter()
                    .for_each(|(k, x)| nulos(x, &format!("{onde}/{k}"), achados)),
                _ => {}
            }
        }
        let mut achados = Vec::new();
        nulos(&documento(), "", &mut achados);
        assert!(achados.is_empty(), "{achados:?}");
    }

    #[test]
    fn so_a_rota_livre_dispensa_o_token() {
        let d = documento();
        for (m, p, c) in ROTAS.iter().filter(|(_, p, _)| descrita_aqui(p)) {
            let op = &d["paths"][*p][m.to_lowercase()];
            let sem_token =
                op["security"].is_null() || op["security"].as_array().unwrap().contains(&json!({}));
            assert_eq!(sem_token, *c == Classe::Livre, "{m} {p}");
        }
    }
}
