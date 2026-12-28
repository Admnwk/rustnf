// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A previa de um pedido, sem rede e sem gastar numero: o que a pessoa le antes de confirmar e o valor que os limites
//! conferem. A previa do pedido guardado e' a que ja esta no pedido; esta aqui e' a que se monta ao PEDIR e ao conferir
//! o limite de novo na confirmacao.

use chrono::Utc;
use rustnf::nfe::vigencias::Ambiente;
use rustnf::nfse::Dps;
use serde_json::{json, Map, Value};

use super::pedidos::{imagem_do_pedido, separar_modo, PedidoEntrega, TipoEntregaPedido};
use super::{Acao, Saida};
use crate::cadastros::mascarar;
use crate::config::{aplicar_emitente, Config, Emitente};
use crate::erro::Erro;
use crate::limites::centavos_do_texto as centavos;
use crate::nfce;
use crate::nfe;
use crate::notas::nfe::NotasNfe;
use crate::notas::Notas;
use crate::nucleo;

/// O que a previa devolve: o que se mostra e o valor para os limites.
#[derive(Debug)]
pub struct Previa {
    /// A previa, em palavras de quem nao e' contador.
    pub corpo: Value,
    /// O valor da nota em centavos, quando e' um documento novo.
    pub valor: Option<i128>,
    /// O ambiente em texto.
    pub ambiente: String,
    /// Os dados de quem emite, como vao na nota: a confirmacao os compara com os de agora.
    pub emissor: Value,
}

/// A configuracao e a pasta de um documento do modelo 55 ou 65.
#[derive(Clone, Copy)]
pub struct Documento<'a> {
    /// A configuracao vista por esse documento.
    pub config: &'a Config,
    /// A pasta (`nfe/` ou `nfce/`) dele, se ha pasta de notas.
    pub notas: Option<&'a NotasNfe>,
}

/// De onde a previa tira o que precisa: tudo emprestado de quem executa.
#[derive(Clone, Copy)]
pub struct Fontes<'a> {
    /// O `[emitente]`: completa o pedido da NFS-e.
    pub emitente: &'a Emitente,
    /// A pasta de notas da NFS-e (so' para o proximo numero da DPS).
    pub notas: Option<&'a Notas>,
    /// Folga do relogio, em segundos, para o `dhEmi`.
    pub folga_relogio: u32,
    /// O ambiente do emissor da NFS-e: 1 producao, 2 producao restrita.
    pub ambiente_nfse: u8,
    /// A NF-e (modelo 55).
    pub nfe: Documento<'a>,
    /// A NFC-e (modelo 65).
    pub nfce: Documento<'a>,
}

/// `producao: vale de verdade` ou `producao restrita: teste`.
#[must_use]
pub fn ambiente_em_palavras(producao: bool) -> String {
    if producao {
        "producao: vale de verdade".into()
    } else {
        "producao restrita: teste".into()
    }
}

fn texto<'a>(v: &'a Value, caminho: &[&str]) -> &'a str {
    caminho
        .iter()
        .try_fold(v, |acc, k| acc.get(k))
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn pessoa(nome: &str, documento: &str) -> Value {
    json!({"nome": nome, "documento": mascarar(documento)})
}

fn em_producao(d: Documento<'_>) -> bool {
    d.config.nfe.ambiente.eq_ignore_ascii_case("producao")
}

/// A acao com estes `args`, feita agora, vale de verdade (producao)? A emissao da NF-e e da NFC-e segue o `tp_amb` do pedido, se
/// ele o traz; o resto, a configuracao.
fn em_producao_agora(acao: Acao, args: &Value, f: &Fontes<'_>) -> bool {
    let da_nota = |d: Documento<'_>| {
        nfe::ambiente_do_pedido(args["pedido"].get("tp_amb"), d.config) == Ambiente::Producao
    };
    match acao {
        Acao::EmitirNfse | Acao::CancelarNfse | Acao::RegistrarEvento => f.ambiente_nfse == 1,
        Acao::EmitirNfe | Acao::EpecNfe => da_nota(f.nfe),
        Acao::EmitirNfce => da_nota(f.nfce),
        Acao::CancelarNfce | Acao::RetomarNfce => em_producao(f.nfce),
        Acao::CancelarNfe
        | Acao::CorrigirNfe
        | Acao::InutilizarNfe
        | Acao::RetomarNfe
        | Acao::ManifestarRecebida
        | Acao::BaixarComCiencia
        | Acao::ComprovarEntregaNfe
        | Acao::InsucessoEntregaNfe
        | Acao::CancelarEntregaNfe => em_producao(f.nfe),
    }
}

/// O emitente e a configuracao do documento da acao.
fn emitente_da<'a>(acao: Acao, f: &Fontes<'a>) -> &'a Emitente {
    match acao {
        Acao::EmitirNfse | Acao::CancelarNfse | Acao::RegistrarEvento => f.emitente,
        Acao::EmitirNfce | Acao::CancelarNfce | Acao::RetomarNfce => &f.nfce.config.emitente,
        Acao::EmitirNfe
        | Acao::EpecNfe
        | Acao::CancelarNfe
        | Acao::CorrigirNfe
        | Acao::InutilizarNfe
        | Acao::RetomarNfe
        | Acao::ManifestarRecebida
        | Acao::BaixarComCiencia
        | Acao::ComprovarEntregaNfe
        | Acao::InsucessoEntregaNfe
        | Acao::CancelarEntregaNfe => &f.nfe.config.emitente,
    }
}

fn documento_de(e: &Emitente) -> &str {
    if e.cnpj.is_empty() {
        &e.cpf
    } else {
        &e.cnpj
    }
}

/// So' letras e numeros, em maiusculas: o documento com e sem mascara e' o mesmo.
fn limpo(documento: &str) -> String {
    documento
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// O emitente do pedido ja completado, com o `documento` sem mascara.
fn emissor_de(completo: Option<&Value>, documento: &str) -> Value {
    let mut e = match completo {
        Some(Value::Object(m)) => Value::Object(m.clone()),
        _ => json!({}),
    };
    e["documento"] = json!(limpo(documento));
    e
}

/// A previa do que a configuracao assina (evento, inutilizacao, retomada): quem e' o emitente vai junto.
fn do_configurado(acao: Acao, args: &Value, mut corpo: Value, f: &Fontes<'_>) -> Previa {
    let e = emitente_da(acao, f);
    corpo["emitente"] = pessoa(&e.nome, documento_de(e));
    Previa {
        corpo,
        valor: None,
        ambiente: ambiente_da_acao(acao, args, f),
        emissor: json!({"documento": limpo(documento_de(e))}),
    }
}

/// O ambiente da acao, com as palavras de [`Previa::ambiente`]: a confirmacao o compara com o que a pessoa viu.
#[must_use]
pub fn ambiente_da_acao(acao: Acao, args: &Value, f: &Fontes<'_>) -> String {
    ambiente_em_palavras(em_producao_agora(acao, args, f))
}

/// Confere o pedido da NF-e ou da NFC-e (regras do MOC e das NT) sem rede e sem gastar numero. A recusa vai dentro do
/// JSON, com `ok: false`, e o erro vem em [`Saida::erro`].
#[must_use]
pub fn conferir_documento(d: Documento<'_>, pedido: Value, estrito: bool) -> Saida {
    let r = nfe::montar_pedido(d.config, d.notas, pedido, estrito);
    Saida {
        corpo: nfe::conferencia_json(&r),
        erro: r.err(),
    }
}

const SEM_PASTA: &str =
    "sem pasta de notas: configure [notas].pasta no arquivo ou RUSTNF_NOTAS_PASTA";

/// As NF-e que seguem sem resultado (pendentes e em EPEC), sem rede.
///
/// # Errors
///
/// [`Erro::Uso`] sem pasta de notas.
pub fn pendentes_nfe(notas: Option<&NotasNfe>) -> Result<Value, Erro> {
    let notas = notas.ok_or_else(|| Erro::Uso(SEM_PASTA.into()))?;
    Ok(json!({"notas": nfe::pendentes_json(&notas.a_resolver()?)?}))
}

/// O JSON da lista de pendentes da NFC-e: as notas, se o caixa pode fechar (nada pendente) e o aviso do que fazer e ate
/// quando.
#[must_use]
pub fn resumo_das_pendentes_nfce(lista: &[nfce::Pendente]) -> Value {
    json!({
        "notas": lista.iter().map(nfce::Pendente::para_json).collect::<Vec<_>>(),
        "pode_fechar_caixa": lista.is_empty(),
        "aviso": nfce::aviso_de_fechamento(lista),
    })
}

/// As NFC-e que ainda dependem da SEFAZ, sem rede.
///
/// # Errors
///
/// [`Erro::Uso`] sem pasta de notas.
pub fn pendentes_nfce(notas: Option<&NotasNfe>) -> Result<Value, Erro> {
    let notas = notas.ok_or_else(|| Erro::Uso(SEM_PASTA.into()))?;
    Ok(resumo_das_pendentes_nfce(&nfce::listar_pendentes_agora(
        notas,
    )?))
}

/// A previa do pedido `acao` com os `args` guardados.
///
/// # Errors
///
/// A recusa da conferencia, como na emissao direta.
pub fn montar(acao: Acao, args: &Value, f: &Fontes<'_>) -> Result<Previa, Erro> {
    match acao {
        Acao::EmitirNfse => da_nfse(args, f),
        Acao::EmitirNfe | Acao::EpecNfe => {
            let pedido = args["pedido"].clone();
            let estrito = args["estrito"].as_bool().unwrap_or(true);
            let s = conferir_documento(f.nfe, pedido.clone(), estrito);
            let completo = pedido_completo(f.nfe, &pedido);
            da_nfe(
                acao,
                &s,
                &pedido,
                &completo,
                em_producao_agora(acao, args, f),
            )
        }
        Acao::EmitirNfce => {
            let (mut pedido, _modo) = separar_modo(args["pedido"].clone())?;
            if let Some(o) = pedido.as_object_mut() {
                o.entry("modelo").or_insert(json!(65));
            }
            let estrito = args["estrito"].as_bool().unwrap_or(true);
            let s = conferir_documento(f.nfce, pedido.clone(), estrito);
            let completo = pedido_completo(f.nfce, &pedido);
            da_nfe(
                acao,
                &s,
                &pedido,
                &completo,
                em_producao_agora(acao, args, f),
            )
        }
        Acao::CancelarNfse | Acao::CancelarNfe | Acao::CancelarNfce => Ok(simples(
            acao,
            "cancelamento",
            args,
            &["chave", "motivo", "justificativa"],
            f,
        )),
        Acao::RegistrarEvento => Ok(simples(
            acao,
            "evento do contribuinte",
            args,
            &["chave", "tipo", "motivo", "justificativa"],
            f,
        )),
        Acao::CorrigirNfe => Ok(simples(
            acao,
            "carta de correcao da NF-e",
            args,
            &["chave", "texto"],
            f,
        )),
        Acao::InutilizarNfe => {
            // sem serie no pedido, vale a da configuracao: a pessoa ve qual e'
            let mut args = args.clone();
            if texto(&args, &["serie"]).trim().is_empty() && !args["serie"].is_number() {
                args["serie"] = json!(f.nfe.config.nfe.serie);
            }
            Ok(simples(
                acao,
                "inutilizacao de numeracao da NF-e",
                &args,
                &["serie", "inicio", "fim", "justificativa"],
                f,
            ))
        }
        Acao::ManifestarRecebida => Ok(simples(
            acao,
            "manifestacao do destinatario",
            args,
            &["chave", "tipo", "justificativa"],
            f,
        )),
        Acao::BaixarComCiencia => Ok(simples(
            acao,
            "ciencia da operacao (evento 210210) e baixa da NF-e recebida",
            args,
            &["chave", "ciencia"],
            f,
        )),
        Acao::ComprovarEntregaNfe | Acao::InsucessoEntregaNfe | Acao::CancelarEntregaNfe => {
            da_entrega(acao, args, f)
        }
        Acao::RetomarNfe => Ok(do_configurado(
            acao,
            args,
            json!({
                "documento": "retomada das NF-e pendentes",
                "pendentes": pendentes_nfe(f.nfe.notas).unwrap_or(Value::Null),
                "aviso": "reenvia a SEFAZ as notas que ficaram sem resposta",
            }),
            f,
        )),
        Acao::RetomarNfce => Ok(do_configurado(
            acao,
            args,
            json!({
                "documento": "retomada das NFC-e pendentes",
                "pendentes": pendentes_nfce(f.nfce.notas).unwrap_or(Value::Null),
                "aviso": "reenvia a SEFAZ as notas que ficaram sem resposta",
            }),
            f,
        )),
    }
}

/// A previa do evento de entrega. A imagem NAO aparece (so' o tamanho: ela nao vai a SEFAZ) e o documento de quem
/// recebeu sai mascarado.
fn da_entrega(acao: Acao, args: &Value, f: &Fontes<'_>) -> Result<Previa, Erro> {
    let tamanho = |b64: &str| imagem_do_pedido(b64).map(|b| format!("{} bytes", b.len()));
    let corpo = match PedidoEntrega::de(acao, args.clone())? {
        PedidoEntrega::Comprovar(p) => json!({
            "documento": "comprovante de entrega da NF-e (evento 110130)",
            "chave": p.chave,
            "recebedor": {"nome": p.nome, "documento": mascarar(&p.documento)},
            "entregue_em": p.entregue_em,
            "com_ponto": p.latitude.is_some(),
            "imagem": tamanho(&p.imagem_base64)?,
            "aviso": "so' o hash da imagem vai a SEFAZ: guarde a imagem",
        }),
        PedidoEntrega::Insucesso(p) => json!({
            "documento": "insucesso na entrega da NF-e (evento 110192)",
            "chave": p.chave,
            "motivo": args["motivo"],
            "justificativa": p.justificativa,
            "tentativa": p.tentativa,
            "tentativa_em": p.tentativa_em,
            "com_ponto": p.latitude.is_some(),
            "imagem": tamanho(&p.imagem_base64)?,
            "aviso": "so' o hash da imagem vai a SEFAZ: guarde a imagem",
        }),
        PedidoEntrega::Cancelar(p) => json!({
            "documento": match p.tipo {
                TipoEntregaPedido::Comprovante => "cancelamento do comprovante de entrega da NF-e (evento 110131)",
                TipoEntregaPedido::Insucesso => "cancelamento do insucesso na entrega da NF-e (evento 110193)",
            },
            "chave": p.chave,
        }),
    };
    Ok(do_configurado(acao, args, corpo, f))
}

fn simples(acao: Acao, o_que: &str, args: &Value, campos: &[&str], f: &Fontes<'_>) -> Previa {
    let mut corpo = Map::new();
    corpo.insert("documento".into(), json!(o_que));
    for c in campos {
        if let Some(v) = args.get(c) {
            corpo.insert((*c).into(), v.clone());
        }
    }
    do_configurado(acao, args, Value::Object(corpo), f)
}

fn da_nfse(args: &Value, f: &Fontes<'_>) -> Result<Previa, Erro> {
    let ambiente = f.ambiente_nfse;
    let mut pedido = args.clone();
    aplicar_emitente(&mut pedido, f.emitente);
    let sem_numero = pedido
        .get("numero")
        .is_none_or(|n| n.is_null() || n.as_str().is_some_and(|s| s.trim().is_empty()));
    if sem_numero {
        // so' para a conferencia; o numero verdadeiro sai na confirmacao
        let serie = match pedido.get("serie") {
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
            Some(Value::Number(n)) => n.to_string(),
            _ => "1".to_string(),
        };
        // sem pasta, 1; com a pasta ilegivel, o erro (antes a previa mostrava 1, calada)
        let n = match f.notas {
            Some(n) => n.proximo_numero(&serie)?,
            None => 1,
        };
        pedido["numero"] = json!(n);
    }
    let prestador = pedido.get("prestador").cloned();
    let mut dps: Dps = serde_json::from_value(pedido)?;
    nucleo::preparar_emissao(&mut dps, ambiente, f.folga_relogio);
    nucleo::conferir_dps(&dps)?;
    let municipal = &dps.valores.municipal;
    let mut iss = json!({
        "tributacao": municipal.tributacao,
        "retencao": municipal.retencao,
    });
    if let Some(a) = &municipal.aliquota {
        iss["aliquota_percentual"] = json!(a.as_str());
    }
    let mut tributos = json!({"iss": iss});
    if let Some(i) = &dps.ibscbs {
        tributos["ibs_cbs"] =
            json!({"cst": i.cst, "classificacao": i.cclass_trib, "operacao": i.cind_op});
    }
    let servico = &dps.servico;
    let mut valores = json!({"servico": dps.valores.servico.as_str()});
    if let Some(d) = &dps.valores.desconto_incondicionado {
        valores["desconto_incondicionado"] = json!(d.as_str());
    }
    if let Some(d) = &dps.valores.desconto_condicionado {
        valores["desconto_condicionado"] = json!(d.as_str());
    }
    let corpo = json!({
        "documento": "NFS-e (nota fiscal de servico)",
        "emitente": pessoa(&dps.prestador.pessoa.nome, &dps.prestador.pessoa.documento),
        "serie": dps.serie.as_str(),
        "cliente": dps.tomador.as_ref().map_or(Value::Null, |t| pessoa(&t.nome, &t.documento)),
        "servico": {
            "descricao": servico.descricao,
            "codigo_tributacao_nacional": servico.ctribnac.as_str(),
        },
        "valores": valores,
        "valor_total": dps.valores.servico.as_str(),
        "tributos": tributos,
    });
    Ok(Previa {
        valor: centavos(dps.valores.servico.as_str()),
        corpo,
        ambiente: ambiente_em_palavras(ambiente == 1),
        emissor: emissor_de(prestador.as_ref(), &dps.prestador.pessoa.documento),
    })
}

/// O pedido como a emissao o completa (o `emit` vem do `[emitente]` e do `[nfe]` quando o pedido nao o traz): e' a MESMA
/// regra da emissao, a de [`nfe::preparar`]. Se nao completa, a previa fica com o pedido como veio.
fn pedido_completo(d: Documento<'_>, pedido: &Value) -> Value {
    nfe::preparar(d.config, d.notas, pedido.clone(), Utc::now(), false, false)
        .map_or_else(|_| pedido.clone(), |p| p.pedido)
}

fn da_nfe(
    acao: Acao,
    s: &Saida,
    pedido: &Value,
    completo: &Value,
    producao: bool,
) -> Result<Previa, Erro> {
    if let Some(e) = &s.erro {
        return Err(e.clone());
    }
    let nome = if acao == Acao::EmitirNfce {
        "NFC-e (nota ao consumidor)"
    } else if acao == Acao::EpecNfe {
        "NF-e em contingencia EPEC"
    } else {
        "NF-e (modelo 55)"
    };
    let itens: Vec<Value> = pedido["itens"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|i| {
                    json!({
                        "descricao": texto(i, &["descricao"]),
                        "quantidade": i.get("quantidade").cloned().unwrap_or(Value::Null),
                        "valor_unitario": preco_do_item(i),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    // o que o cliente paga: com o IBS, a CBS e o Imposto Seletivo por fora, e' o vNFTot
    let total = match texto(&s.corpo, &["totais", "vNFTot"]) {
        "" => texto(&s.corpo, &["totais", "vNF"]),
        com_tributos => com_tributos,
    };
    let mut corpo = json!({
        "documento": nome,
        "emitente": pessoa(texto(completo, &["emit", "nome"]), texto(completo, &["emit", "documento"])),
        "serie": completo.get("serie").cloned().unwrap_or(Value::Null),
        "cliente": if pedido.get("dest").is_some_and(Value::is_object) {
            pessoa(texto(pedido, &["dest", "nome"]), texto(pedido, &["dest", "documento"]))
        } else {
            Value::Null
        },
        "itens": itens,
        "valor_total": total,
        "tributos": s.corpo.get("totais").cloned().unwrap_or(Value::Null),
        "avisos": s.corpo.get("avisos").cloned().unwrap_or_else(|| json!([])),
    });
    // a data que veio no pedido: sem ela, a nota sai com a hora do envio
    if let Some(emissao) = pedido.get("emissao").filter(|v| !v.is_null()) {
        corpo["emissao"] = emissao.clone();
    }
    Ok(Previa {
        corpo,
        valor: centavos(total),
        ambiente: ambiente_em_palavras(producao),
        emissor: emissor_de(
            completo.get("emit"),
            texto(completo, &["emit", "documento"]),
        ),
    })
}

/// O preco por unidade que a pessoa confirma: o do item ou, na venda pela etiqueta, o que o cliente paga.
fn preco_do_item(item: &Value) -> Value {
    ["valor_unitario", "preco_etiqueta"]
        .iter()
        .filter_map(|c| item.get(c))
        .find(|v| !v.is_null() && v.as_str() != Some(""))
        .cloned()
        .unwrap_or(Value::Null)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_preco_da_previa_e_o_que_foi_informado() {
        for (item, preco) in [
            (json!({"valor_unitario": "9.00"}), json!("9.00")),
            (
                json!({"valor_unitario": "", "preco_etiqueta": "14.00"}),
                json!("14.00"),
            ),
            (json!({"preco_etiqueta": 14}), json!(14)),
            (json!({"valor_unitario": null}), Value::Null),
        ] {
            assert_eq!(preco_do_item(&item), preco, "{item}");
        }
    }
}
