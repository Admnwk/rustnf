// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O nucleo do protocolo, o mesmo nos dois transportes: JSON-RPC, era (2026-07-28 ou 2025-11-25), `_meta`, metodos,
//! ferramentas, perfil e registro de quem pediu.
//!
//! O que e' DO TRANSPORTE fica fora: o HTTP confere cabecalhos e traduz [`Situacao`] em status, e o stdio le e escreve
//! linhas. Cada transporte entrega ao nucleo um [`Envelope`], com so' o que depende dele: onde a versao e o metodo sao
//! espelhados (cabecalhos no HTTP; nada no stdio, onde "ha so' o corpo"), como se confere a revisao anterior e de
//! onde vem o solicitante declarado.

use serde_json::{json, Map, Value};

use super::ferramentas::{self, buscar, listar};
use super::{
    META_CAPACIDADES, META_SERVIDOR, META_VERSAO, METODO, PARAMETROS, PARSE, REQUISICAO,
    VERSAO_LEGADA, VERSAO_MODERNA, VERSAO_NAO_SUPORTADA,
};
use crate::acesso::{Classe, Contexto, Perfil};
use crate::erro::Erro;
use crate::http::Estado;
use rustnf_app::trilha::Solicitante;

/// Como o resultado do nucleo se classifica; o HTTP o traduz em status (200, 400, 404), o stdio ignora.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Situacao {
    /// Atendido (ou erro JSON-RPC de aplicacao, que o HTTP tambem entrega com 200).
    Ok,
    /// Requisicao mal formada ou rejeitada antes de executar.
    Invalida,
    /// Metodo que a revisao moderna nao conhece.
    Inexistente,
}

pub(super) enum Saida {
    /// Notificacao ou resposta do cliente: aceita, sem corpo.
    Aceito,
    /// Resposta JSON-RPC.
    Rpc(Situacao, Value),
    /// Recusa fora do JSON-RPC: 401 ou 403 no HTTP.
    Recusa(Erro),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Era {
    Moderna,
    Legada,
}

/// O que depende do transporte.
pub(super) trait Envelope: Sync {
    /// `http` ou `stdio`: vai ao registro de quem pediu.
    fn transporte(&self) -> &'static str;
    /// O envelope diz que a mensagem e' da revisao moderna (cabecalho `MCP-Protocol-Version`)?
    fn declara_moderna(&self) -> bool;
    /// Confere o espelho da versao do `_meta` (a revisao moderna).
    fn conferir_versao(&self, versao: &str, id: &Value) -> Result<(), Saida>;
    /// Confere o espelho do metodo e do nome da ferramenta (a revisao moderna).
    fn conferir_metodo(
        &self,
        metodo: &str,
        params: Option<&Value>,
        id: &Value,
    ) -> Result<(), Saida>;
    /// Confere uma requisicao da revisao anterior (que nao e' o `initialize`).
    fn conferir_legada(&self, metodo: &str, id: &Value) -> Result<(), Saida>;
    /// O solicitante declarado FORA do corpo (cabecalho); vazio se nao ha.
    fn solicitante_do_envelope(&self) -> Solicitante;
    /// O solicitante que a sessao guardou do `initialize`; vazio se nao ha.
    fn solicitante_da_sessao(&self) -> Solicitante;
    /// O `initialize` foi aceito: a sessao guarda o cliente.
    fn iniciou(&self, cliente: Solicitante);
    /// A recusa do perfil: 401 ou 403 no HTTP; no stdio, o resultado da ferramenta com `isError`.
    fn recusa(&self, era: Era, id: &Value, erro: Erro) -> Saida;
}

pub(super) fn erro_rpc(
    situacao: Situacao,
    id: &Value,
    codigo: i64,
    mensagem: &str,
    dados: Option<Value>,
) -> Saida {
    let mut erro = json!({"code": codigo, "message": mensagem});
    if let Some(d) = dados {
        erro["data"] = d;
    }
    Saida::Rpc(situacao, json!({"jsonrpc": "2.0", "id": id, "error": erro}))
}

pub(super) fn sucesso(id: &Value, resultado: Value) -> Saida {
    Saida::Rpc(
        Situacao::Ok,
        json!({"jsonrpc": "2.0", "id": id, "result": resultado}),
    )
}

pub(super) fn nao_suportada(id: &Value, pedida: Option<&str>) -> Saida {
    erro_rpc(
        Situacao::Invalida,
        id,
        VERSAO_NAO_SUPORTADA,
        "Unsupported protocol version",
        Some(json!({"supported": [VERSAO_MODERNA, VERSAO_LEGADA], "requested": pedida})),
    )
}

pub(super) fn divergencia(id: &Value, mensagem: &str) -> Saida {
    erro_rpc(Situacao::Invalida, id, super::CABECALHO, mensagem, None)
}

/// Quem diz estar chamando: o do envelope (cabecalho) ou, sem ele, o `clientInfo` do `_meta` (nome e versao) e, por
/// fim, o que o `initialize` da sessao declarou. Nada disso e' conferido: vai ao registro como DECLARADO.
fn solicitante_mcp(env: &dyn Envelope, params: Option<&Value>) -> Solicitante {
    let do_envelope = env.solicitante_do_envelope();
    if !do_envelope.nome.is_empty() {
        return do_envelope;
    }
    let info = params
        .and_then(|p| p.get("_meta"))
        .and_then(|m| m.get("io.modelcontextprotocol/clientInfo"));
    let do_meta = declarado_de(info);
    if !do_meta.nome.is_empty() {
        return do_meta;
    }
    env.solicitante_da_sessao()
}

/// O `clientInfo` (do `_meta` ou do `initialize`) como solicitante declarado.
fn declarado_de(info: Option<&Value>) -> Solicitante {
    let campo = |k: &str| {
        info.and_then(|i| i.get(k))
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    let (nome, versao) = (campo("name"), campo("version"));
    Solicitante::declarado(&if versao.is_empty() {
        nome.to_string()
    } else {
        format!("{nome} {versao}")
    })
}

fn identidade() -> Value {
    json!({"name": "rustnf", "title": "rustnf: NFS-e nacional", "version": env!("CARGO_PKG_VERSION")})
}

/// Acrescenta o que a revisao moderna exige em todo resultado.
pub(super) fn completar(era: Era, mut resultado: Value) -> Value {
    if era == Era::Moderna {
        resultado["resultType"] = json!("complete");
        resultado["_meta"] = json!({ META_SERVIDOR: identidade() });
    }
    resultado
}

/// `ttlMs` e `cacheScope`, obrigatorios nos resultados de lista e de descoberta da revisao moderna.
fn com_cache(era: Era, mut resultado: Value, escopo: &str) -> Value {
    if era == Era::Moderna {
        resultado["ttlMs"] = json!(0);
        resultado["cacheScope"] = json!(escopo);
    }
    completar(era, resultado)
}

/// Confere o que a revisao moderna exige de toda requisicao: `_meta`, o espelho do transporte e a versao.
fn validar_moderna(
    env: &dyn Envelope,
    metodo: &str,
    params: Option<&Value>,
    id: &Value,
) -> Result<(), Saida> {
    let meta = params
        .and_then(|p| p.get("_meta"))
        .and_then(Value::as_object);
    let versao = meta
        .and_then(|m| m.get(META_VERSAO))
        .and_then(Value::as_str);
    let capacidades = meta
        .and_then(|m| m.get(META_CAPACIDADES))
        .is_some_and(Value::is_object);
    let Some(versao) = versao.filter(|_| capacidades) else {
        return Err(erro_rpc(
            Situacao::Invalida,
            id,
            PARAMETROS,
            "faltam campos obrigatorios em _meta (protocolVersion e clientCapabilities)",
            None,
        ));
    };
    env.conferir_versao(versao, id)?;
    if versao != VERSAO_MODERNA {
        return Err(nao_suportada(id, Some(versao)));
    }
    env.conferir_metodo(metodo, params, id)
}

fn inicializar(
    env: &dyn Envelope,
    id: &Value,
    params: Option<&Value>,
    perfil: Option<Perfil>,
) -> Saida {
    let valido = params.is_some_and(|p| {
        p.get("protocolVersion").is_some_and(Value::is_string)
            && p.get("capabilities").is_some_and(Value::is_object)
            && p.get("clientInfo").is_some_and(Value::is_object)
    });
    if !valido {
        return erro_rpc(
            Situacao::Ok,
            id,
            PARAMETROS,
            "initialize exige protocolVersion, capabilities e clientInfo",
            None,
        );
    }
    env.iniciou(declarado_de(params.and_then(|p| p.get("clientInfo"))));
    sucesso(
        id,
        json!({
            "protocolVersion": VERSAO_LEGADA,
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": identidade(),
            "instructions": super::instrucoes(perfil),
        }),
    )
}

fn descobrir(id: &Value, perfil: Option<Perfil>) -> Saida {
    sucesso(
        id,
        com_cache(
            Era::Moderna,
            json!({
                "supportedVersions": [VERSAO_MODERNA, VERSAO_LEGADA],
                "capabilities": {"tools": {}},
                "instructions": super::instrucoes(perfil),
            }),
            // as instrucoes dependem do token: nao se guarda em cache publico
            if perfil.is_some() {
                "private"
            } else {
                "public"
            },
        ),
    )
}

async fn chamar(
    estado: &Estado,
    env: &dyn Envelope,
    era: Era,
    id: &Value,
    params: Option<&Value>,
    ctx: &Contexto,
) -> Saida {
    let Some(nome) = params.and_then(|p| p.get("name")).and_then(Value::as_str) else {
        return erro_rpc(
            Situacao::Ok,
            id,
            PARAMETROS,
            "tools/call exige params.name",
            None,
        );
    };
    let args = match params.and_then(|p| p.get("arguments")) {
        None | Some(Value::Null) => json!({}),
        Some(a) if a.is_object() => a.clone(),
        Some(_) => {
            return erro_rpc(
                Situacao::Ok,
                id,
                PARAMETROS,
                "arguments deve ser um objeto",
                None,
            )
        }
    };
    let desconhecida = || {
        erro_rpc(
            Situacao::Ok,
            id,
            PARAMETROS,
            &format!("Unknown tool: {nome}"),
            None,
        )
    };
    let Some(f) = buscar(nome) else {
        return desconhecida();
    };
    // `baixar_recebida` com `ciencia: true` registra o evento 210210: vale como `Efeito` para o perfil
    let classe = if nome == "baixar_recebida"
        && args.get("ciencia").and_then(Value::as_bool) == Some(true)
    {
        Classe::Efeito
    } else {
        f.classe
    };
    if classe != Classe::Livre {
        if estado.emissao.is_none() {
            return desconhecida();
        }
        let Some(perfil) = ctx.perfil else {
            return env.recusa(era, id, Erro::NaoAutorizado);
        };
        if classe == Classe::Decisao || !perfil.alcanca(classe) {
            let linha = ctx.linha(nome);
            rustnf_app::trilha::avisar_se_nao_gravou(estado.registrar(&linha));
            rustnf_app::trilha::avisar_se_nao_gravou(estado.registrar(&linha.desfecho(
                chrono::Utc::now(),
                rustnf_app::trilha::Desfecho::Recusado,
                Some("perfil"),
            )));
            return env.recusa(era, id, perfil.recusa(classe));
        }
    }
    sucesso(
        id,
        completar(era, ferramentas::executar(f, estado, args, ctx).await),
    )
}

/// Trata UMA mensagem JSON-RPC (os bytes de um corpo HTTP ou de uma linha do stdio).
pub(super) async fn processar(
    estado: &Estado,
    env: &dyn Envelope,
    bytes: &[u8],
    perfil: Option<Perfil>,
) -> Saida {
    let sem_id = Value::Null;
    let Ok(mensagem) = serde_json::from_slice::<Value>(bytes) else {
        return erro_rpc(Situacao::Invalida, &sem_id, PARSE, "Parse error", None);
    };
    let Some(obj) = mensagem.as_object() else {
        return erro_rpc(
            Situacao::Invalida,
            &sem_id,
            REQUISICAO,
            "a mensagem deve ser um unico objeto JSON-RPC (lotes nao sao aceitos)",
            None,
        );
    };
    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return erro_rpc(
            Situacao::Invalida,
            &sem_id,
            REQUISICAO,
            "jsonrpc deve ser \"2.0\"",
            None,
        );
    }
    let Some(metodo) = obj.get("method").and_then(Value::as_str) else {
        // resposta do cliente: a revisao anterior manda aceitar com 202
        return if obj.contains_key("result") || obj.contains_key("error") {
            Saida::Aceito
        } else {
            erro_rpc(
                Situacao::Invalida,
                &sem_id,
                REQUISICAO,
                "mensagem sem method",
                None,
            )
        };
    };
    let Some(id) = obj.get("id") else {
        return Saida::Aceito; // notificacao
    };
    if !(id.is_string() || id.is_i64() || id.is_u64()) {
        return erro_rpc(
            Situacao::Invalida,
            &sem_id,
            REQUISICAO,
            "id deve ser texto ou inteiro",
            None,
        );
    }
    let params = obj.get("params");
    let meta_tem_versao = params
        .and_then(|p| p.get("_meta"))
        .and_then(Value::as_object)
        .is_some_and(|m: &Map<String, Value>| m.contains_key(META_VERSAO));
    let era = if metodo == "server/discover" || meta_tem_versao || env.declara_moderna() {
        Era::Moderna
    } else {
        Era::Legada
    };
    if era == Era::Legada && metodo == "initialize" {
        return inicializar(env, id, params, perfil);
    }
    let validada = match era {
        Era::Moderna => validar_moderna(env, metodo, params, id),
        Era::Legada => env.conferir_legada(metodo, id),
    };
    if let Err(saida) = validada {
        return saida;
    }
    match (metodo, era) {
        ("server/discover", _) => descobrir(id, perfil),
        ("ping", Era::Legada) => sucesso(id, json!({})),
        ("tools/list", _) => {
            let perfil = perfil.filter(|_| estado.emissao.is_some());
            sucesso(
                id,
                com_cache(era, json!({"tools": listar(perfil)}), "private"),
            )
        }
        ("tools/call", _) => {
            let ctx = Contexto {
                face: rustnf_app::trilha::Face::Mcp,
                perfil,
                solicitante: solicitante_mcp(env, params),
                acima_do_limite: false,
                transporte: Some(env.transporte()),
                idempotencia: None,
            };
            chamar(estado, env, era, id, params, &ctx).await
        }
        _ => erro_rpc(
            if era == Era::Moderna {
                Situacao::Inexistente
            } else {
                Situacao::Ok
            },
            id,
            METODO,
            "Method not found",
            None,
        ),
    }
}
