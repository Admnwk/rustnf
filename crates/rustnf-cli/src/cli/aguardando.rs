// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `rustnf aguardando ...` e `rustnf trilha`: a pessoa na maquina decide o que o agente pediu. Confirmar executa o que
//! ficou guardado pelo MESMO caminho da emissao direta ([`crate::http::Estado::confirmar`]); nenhum token entra aqui.

use std::path::Path;

use chrono::Utc;
use rustnf_app::aguardando::Aguardando;
use rustnf_app::cofre::Cofre;
use rustnf_app::config::Efetiva;
use rustnf_app::trilha::{self, Trilha};
use serde_json::{json, Value};

use super::comandos::{escrever_json, escrever_stdout};
use super::servir::{estado_com_emissao, Certificado};
use super::{configuracao, AcaoAguardando, ArgTrilha};
use crate::acesso::{Contexto, Tokens};
use crate::erro::Erro;
use crate::http::{corpo_do_pedido, resumo_do_pedido, Config, Estado, Token};
use crate::nucleo;

fn pasta(e: &Efetiva) -> Result<std::path::PathBuf, Erro> {
    configuracao::notas_da(e)?
        .map(|n| n.pasta().to_path_buf())
        .ok_or_else(|| {
            Erro::Uso(
                "os pedidos aguardando moram na pasta de notas: configure [notas].pasta".into(),
            )
        })
}

fn estado_de_leitura(e: &Efetiva) -> Result<Estado, Erro> {
    Ok(Estado::somente_leitura(Config::default()).com_notas(configuracao::notas_da(e)?))
}

fn linha(rotulo: &str, valor: &Value) -> Option<String> {
    let texto = match valor {
        Value::Null => return None,
        Value::String(s) if s.is_empty() => return None,
        Value::String(s) => s.clone(),
        outro => outro.to_string(),
    };
    Some(format!("{rotulo}: {texto}"))
}

fn pessoa(v: &Value) -> Value {
    match (
        v.get("nome").and_then(Value::as_str),
        v.get("documento").and_then(Value::as_str),
    ) {
        (Some(n), Some(d)) => json!(format!("{n} ({d})")),
        _ => Value::Null,
    }
}

/// A previa em palavras: o que a pessoa le antes de confirmar.
#[must_use]
pub(super) fn texto_da_previa(a: &Aguardando) -> String {
    let c = corpo_do_pedido(a);
    let mut l = vec![format!(
        "Pedido {} ({}): {}",
        a.id,
        a.estado.texto(),
        c["mensagem"].as_str().unwrap_or("")
    )];
    for (rotulo, valor) in [
        ("Documento", c["documento"].clone()),
        ("Ambiente", c["ambiente"].clone()),
        ("Emitente", pessoa(&c["emitente"])),
        ("Cliente", pessoa(&c["cliente"])),
        ("Servico", c["servico"]["descricao"].clone()),
        ("Valor total", c["valor_total"].clone()),
        ("Valido ate", c["valido_ate"].clone()),
        ("Motivo da recusa", c["motivo"].clone()),
        ("Erro", c["erro"].clone()),
    ] {
        l.extend(linha(rotulo, &valor));
    }
    if let Some(itens) = c["itens"].as_array() {
        for i in itens {
            l.push(format!(
                "Item: {} x {} a {}",
                i["quantidade"],
                i["descricao"].as_str().unwrap_or(""),
                i["valor_unitario"]
            ));
        }
    }
    for k in [
        "tributos",
        "limites",
        "chave",
        "serie",
        "inicio",
        "fim",
        "tipo",
        "justificativa",
    ] {
        l.extend(linha(k, &c[k]));
    }
    l.push(format!(
        "Pediu: {}/{} (solicitante declarado: {})",
        a.pediu.face,
        a.pediu.perfil,
        if a.pediu.solicitante.is_empty() {
            "nao declarou"
        } else {
            &a.pediu.solicitante
        }
    ));
    l.join("\n")
}

fn imprimir_lista(lista: &[Aguardando], json: bool) -> Result<(), Erro> {
    if json {
        let v: Vec<Value> = lista.iter().map(resumo_do_pedido).collect();
        return escrever_json(&json!({"aguardando": v}));
    }
    if lista.is_empty() {
        return escrever_stdout(b"nenhum pedido aguardando\n");
    }
    let mut s = String::new();
    for a in lista {
        let r = resumo_do_pedido(a);
        s.push_str(&format!(
            "{} {:<10} {:<22} {} {} (ate {})\n",
            a.id,
            a.estado.texto(),
            a.acao,
            r["documento"].as_str().unwrap_or(""),
            r["valor_total"]
                .as_str()
                .map(|v| format!("R$ {v}"))
                .unwrap_or_default(),
            a.valido_ate,
        ));
    }
    escrever_stdout(s.as_bytes())
}

/// Executa `rustnf aguardando <acao>`.
///
/// # Errors
///
/// Qualquer [`Erro`]; o codigo de saida sai de [`Erro::codigo_saida`].
pub(super) async fn executar(
    acao: AcaoAguardando,
    config: Option<&Path>,
    cofre: &dyn Cofre,
) -> Result<(), Erro> {
    let e = configuracao::carregar(config)?;
    let ctx = Contexto::local();
    match acao {
        AcaoAguardando::Listar(a) => {
            let lista = estado_de_leitura(&e)?.listar_aguardando(&ctx)?;
            imprimir_lista(&lista, a.json)
        }
        AcaoAguardando::Mostrar(a) => {
            let p = estado_de_leitura(&e)?.mostrar_aguardando(&ctx, &a.id)?;
            if a.json {
                escrever_json(&corpo_do_pedido(&p))
            } else {
                escrever_stdout(format!("{}\n", texto_da_previa(&p)).as_bytes())
            }
        }
        AcaoAguardando::Recusar(a) => {
            if a.motivo.trim().is_empty() {
                return Err(Erro::Uso("informe o motivo da recusa (--motivo)".into()));
            }
            let p = estado_de_leitura(&e)?.recusar_aguardando(&ctx, &a.id, &a.motivo)?;
            if a.json {
                escrever_json(&corpo_do_pedido(&p))
            } else {
                escrever_stdout(format!("pedido {} recusado\n", p.id).as_bytes())
            }
        }
        AcaoAguardando::Limpar(a) => {
            let n =
                rustnf_app::aguardando::Armazem::abrir(pasta(&e)?).limpar(a.antes, Utc::now())?;
            escrever_stdout(format!("{n} pedido(s) apagado(s)\n").as_bytes())
        }
        AcaoAguardando::Confirmar(a) => {
            let mut ctx = ctx;
            ctx.acima_do_limite = a.acima_do_limite;
            // o estado com certificado e' o mesmo do servidor; o token aqui nao serve a nada (ninguem fala por HTTP)
            let sorteado: String = rustnf::aleatorio::bytes::<20>()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let estado = estado_com_emissao(
                &e,
                cofre,
                Config {
                    folga_relogio: e.config.sefin.folga_relogio_s,
                    ..Config::default()
                },
                &Certificado {
                    pfx: a.sefin.pfx.as_deref(),
                    senha: &a.sefin.senha,
                    ambiente: a.sefin.ambiente,
                    assinatura: a.sefin.assinatura,
                },
                Tokens::so_emitir(Token::novo(sorteado)?),
            )?;
            let (p, s) = estado.confirmar(&ctx, &a.id).await?;
            if a.json {
                escrever_json(&s.corpo_com_erro())?;
            } else {
                escrever_stdout(
                    format!(
                        "pedido {} {}\n{}\n",
                        p.id,
                        p.estado.texto(),
                        nucleo::resumo_texto(&s.corpo)
                    )
                    .as_bytes(),
                )?;
            }
            s.erro.map_or(Ok(()), Err)
        }
    }
}

/// Executa `rustnf trilha`.
///
/// # Errors
///
/// Qualquer [`Erro`].
pub(super) fn trilha(a: &ArgTrilha, config: Option<&Path>) -> Result<(), Erro> {
    let e = configuracao::carregar(config)?;
    let agora = Utc::now();
    let linhas = Trilha::abrir(pasta(&e)?).ler(a.mes.as_deref(), agora)?;
    if a.json {
        let mes = a
            .mes
            .clone()
            .unwrap_or_else(|| agora.format("%Y-%m").to_string());
        return escrever_json(&trilha::como_json(&mes, linhas));
    }
    if linhas.is_empty() {
        return escrever_stdout(b"o registro deste mes esta vazio\n");
    }
    let texto: String = linhas
        .iter()
        .map(|l| format!("{}\n", trilha::resumo(l)))
        .collect();
    escrever_stdout(texto.as_bytes())
}
