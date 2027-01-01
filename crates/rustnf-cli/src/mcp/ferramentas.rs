// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As ferramentas do MCP: definicao (nome, descricao, `inputSchema`) e execucao. Erro de regra fiscal volta como
//! resultado da ferramenta com `isError: true`, nao como erro de protocolo.

use base64::Engine;
use rustnf::nfse::Dps;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{
    ferramentas_aguardando, ferramentas_cadastros, ferramentas_emitidas, ferramentas_nfce,
    ferramentas_nfe, ferramentas_recebidas, schemas, schemas_cadastros,
};
use crate::acesso::{Classe, Contexto, Perfil};
use crate::emissao;
use crate::erro::Erro;
use crate::http::{Acao, Efeito, Estado};
use crate::nucleo::{self, SituacaoNota};
use rustnf_app::eventos;

/// Definicao de uma ferramenta.
pub struct Ferramenta {
    /// Nome (letras, digitos, `_`, `-` e `.`).
    pub nome: &'static str,
    /// Titulo para exibicao.
    pub titulo: &'static str,
    /// O que ela faz.
    pub descricao: &'static str,
    /// O que ela faz: decide quem a ve e quem a chama (veja [`crate::acesso`]).
    pub classe: Classe,
    /// O que uma chamada toca: vira as marcas (`annotations`) que o cliente MCP le para saber o que so' le e o que pede
    /// confirmacao.
    pub uso: Uso,
    pub(super) schema: fn() -> Value,
}

/// O que uma chamada da ferramenta toca. Diferente da [`Classe`], que decide quem pode chamar: `consultar_nfe` e' de
/// leitura para o perfil, mas atualiza a pasta de notas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Uso {
    /// So' calcula ou le a pasta.
    Local,
    /// Pergunta ao fisco e nao grava nada.
    Consulta,
    /// Pergunta ao fisco e guarda a resposta na pasta de notas.
    Sincroniza,
    /// Grava uma copia (o pacote do mes), sem mudar nota nem cadastro.
    Copia,
    /// Grava, troca ou apaga um cadastro.
    Cadastro,
    /// Emite, cancela ou registra documento fiscal: nao ha como desfazer.
    Fiscal,
    /// Baixa um documento recebido e, se pedida, registra a ciencia da operacao, que e' evento fiscal.
    Baixa,
}

impl Uso {
    /// As marcas da especificacao (`ToolAnnotations`, revisoes 2025-11-25 e 2026-07-28) para quem tem este `perfil`, todas
    /// ditas: o padrao de quem falta e' o pior caso, e o cliente pediria confirmacao ate' para calcular.
    ///
    /// No `preparar`, a ferramenta de efeito so' cria um pedido aguardando a confirmacao de uma pessoa, sem falar com o fisco. A
    /// baixa, sem a ciencia, baixa de verdade em qualquer perfil: ela sempre fala com o fisco.
    fn marcas(self, perfil: Option<Perfil>) -> Value {
        // (so' le, pode estragar ou nao tem volta, repetir nao muda nada, fala com o fisco)
        let (le, estraga, repete, fora) = match (self, perfil) {
            (Self::Local, _) => (true, false, true, false),
            (Self::Consulta, _) => (true, false, true, true),
            // no `leitura` a ciencia e' recusada: a baixa so' baixa
            (Self::Sincroniza, _) | (Self::Baixa, Some(Perfil::Leitura)) => {
                (false, false, true, true)
            }
            (Self::Baixa, Some(Perfil::Preparar)) => (false, false, false, true),
            (Self::Copia, _) | (Self::Fiscal, Some(Perfil::Preparar)) => {
                (false, false, false, false)
            }
            (Self::Cadastro, _) => (false, true, true, false),
            (Self::Fiscal | Self::Baixa, _) => (false, true, false, true),
        };
        json!({
            "readOnlyHint": le,
            "destructiveHint": estraga,
            "idempotentHint": repete,
            "openWorldHint": fora,
        })
    }
}

const FERRAMENTAS: [Ferramenta; 11] = [
    Ferramenta {
        nome: "calcular_cbs_ibs",
        titulo: "Previa do IBS e da CBS",
        descricao: "Calcula a previa da base de calculo e do IBS/CBS de um servico, como a calculadora da Receita Federal. E' previa: vale o que voltar na NFS-e autorizada.",
        classe: Classe::Livre,
        uso: Uso::Local,
        schema: schemas::operacao,
    },
    Ferramenta {
        nome: "conferir_dps",
        titulo: "Conferir a DPS",
        descricao: "Confere a DPS contra as regras do Anexo I sem enviar nada. Recusa volta com isError e o campo recusado. Campo que a DPS nao conhece (nome errado) nao e' recusa: volta listado em campos_desconhecidos. Aceita cliente e servico por referencia (o apelido do cliente e o codigo do servico cadastrados): o programa completa o tomador, o servico e o valor pelo cadastro, e tambem o emitente e o numero provisorio, e devolve em cliente e servico o que usou; so' com o servidor iniciado com emissao e o Bearer, porque o cadastro tem dados de pessoas.",
        classe: Classe::Livre,
        uso: Uso::Local,
        schema: schemas_cadastros::dps_por_referencia,
    },
    Ferramenta {
        nome: "montar_dps",
        titulo: "Montar o XML da DPS",
        descricao: "Monta o XML da DPS (nao assinado) a partir do pedido. Aceita cliente e servico por referencia, como conferir_dps (so' com emissao e Bearer).",
        classe: Classe::Livre,
        uso: Uso::Local,
        schema: schemas_cadastros::dps_por_referencia,
    },
    Ferramenta {
        nome: "gerar_danfse",
        titulo: "Gerar o DANFSe",
        descricao: "Gera o DANFSe em PDF (NT 008) a partir do XML da NFS-e autorizada. O PDF volta em base64 num recurso embutido.",
        classe: Classe::Livre,
        uso: Uso::Local,
        schema: schemas::danfse,
    },
    Ferramenta {
        nome: "emitir_nfse",
        titulo: "Emitir a NFS-e",
        descricao: "Monta, assina com o certificado A1 do servidor e envia a DPS a Sefin Nacional. O emitente da configuracao do servidor completa o que o pedido nao traz; com pasta de notas configurada, o numero da DPS pode faltar (vale o proximo da serie) e a nota autorizada e' guardada. Campo que a DPS nao conhece (nome errado) recusa o pedido antes do envio. Aceita cliente e servico por referencia (o apelido do cliente e o codigo do servico cadastrados; veja listar_clientes e listar_servicos): o cadastro completa o tomador, o servico, o valor, a aliquota e o IBS/CBS so' onde o pedido nao traz, a referencia ambigua e' recusada com a lista dos candidatos, e o resultado devolve em cliente e servico o que foi usado. Confira antes com conferir_dps. Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas_cadastros::dps_de_emissao_por_referencia,
    },
    Ferramenta {
        nome: "consultar_nfse",
        titulo: "Consultar a NFS-e",
        descricao: "Consulta uma NFS-e na Sefin Nacional pela chave de acesso, com o certificado A1 do servidor. Nao altera nada.",
        classe: Classe::Leitura,
        uso: Uso::Consulta,
        schema: schemas::consulta,
    },
    Ferramenta {
        nome: "cancelar_nfse",
        titulo: "Cancelar a NFS-e",
        descricao: "Registra o cancelamento (evento 101101) da NFS-e e, com pasta de notas configurada, marca a nota como cancelada nela. Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas::cancelamento,
    },
    Ferramenta {
        nome: "consultar_dps",
        titulo: "Consultar a DPS",
        descricao: "Consulta na Sefin Nacional a DPS pelo Id (ou pelo numero e a serie, com o emitente da configuracao do servidor) e devolve a chave da NFS-e que ela gerou; com com_nota, a nota tambem. DPS sem NFS-e volta como nao encontrada. Nao altera nada.",
        classe: Classe::Leitura,
        uso: Uso::Consulta,
        schema: schemas::consulta_dps,
    },
    Ferramenta {
        nome: "consultar_evento",
        titulo: "Consultar um evento da NFS-e",
        descricao: "Consulta na Sefin Nacional um evento da NFS-e pela chave, o tipo (tpEvento) e a sequencia. O evento devolvido e' conferido contra a chave e o tipo pedidos. Evento que nao existe volta como nao encontrado. Nao altera nada.",
        classe: Classe::Leitura,
        uso: Uso::Consulta,
        schema: schemas::consulta_evento,
    },
    Ferramenta {
        nome: "registrar_evento",
        titulo: "Registrar um evento da NFS-e",
        descricao: "Registra um evento que o contribuinte pede, com o certificado A1 do servidor (por exemplo 101103, pedido de analise fiscal para cancelamento; com pasta de notas configurada, a nota passa a em analise fiscal). Nao serve para o cancelamento (use cancelar_nfse) nem para eventos do fisco. Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas::registro_de_evento,
    },
    Ferramenta {
        nome: "atualizar_situacoes",
        titulo: "Atualizar a situacao das notas",
        descricao: "Confere na Sefin Nacional a situacao das notas da pasta de notas do servidor (cancelada, substituida, em analise fiscal) e atualiza o indice. Uma consulta por vez, com intervalo entre elas; um filtro (periodo, situacao, busca) limita o lote. Nota que a pasta da como cancelada ou substituida e a Sefin nao mostra assim nunca volta para autorizada: volta nas falhas. Altera so' o indice da pasta de notas.",
        classe: Classe::Leitura,
        uso: Uso::Sincroniza,
        schema: schemas::atualizacao,
    },
];

/// Acha a ferramenta pelo nome.
#[must_use]
pub fn buscar(nome: &str) -> Option<&'static Ferramenta> {
    FERRAMENTAS
        .iter()
        .chain(ferramentas_nfe::FERRAMENTAS.iter())
        .chain(ferramentas_nfce::FERRAMENTAS.iter())
        .chain(ferramentas_recebidas::FERRAMENTAS.iter())
        .chain(ferramentas_emitidas::FERRAMENTAS.iter())
        .chain(ferramentas_cadastros::FERRAMENTAS.iter())
        .chain(ferramentas_aguardando::FERRAMENTAS.iter())
        .find(|f| f.nome == nome)
}

/// Todas as ferramentas, em ordem fixa.
pub fn todas() -> impl Iterator<Item = &'static Ferramenta> {
    FERRAMENTAS
        .iter()
        .chain(ferramentas_nfe::FERRAMENTAS.iter())
        .chain(ferramentas_nfce::FERRAMENTAS.iter())
        .chain(ferramentas_recebidas::FERRAMENTAS.iter())
        .chain(ferramentas_emitidas::FERRAMENTAS.iter())
        .chain(ferramentas_cadastros::FERRAMENTAS.iter())
        .chain(ferramentas_aguardando::FERRAMENTAS.iter())
}

/// O que se acrescenta a descricao de uma ferramenta de efeito no perfil `preparar`.
const AVISO_PREPARAR: &str = " NESTE TOKEN (perfil preparar) a chamada NAO executa nada: cria um pedido AGUARDANDO a confirmacao de uma pessoa e devolve a previa e o id; mostre a previa a pessoa, diga que ela confirma pelo programa e acompanhe por mostrar_aguardando. Nao ha como confirmar por aqui.";

/// Definicoes para `tools/list`, em ordem fixa: so' as que o perfil alcanca (sem token, so' as `Livre`). No perfil
/// `preparar` a descricao das ferramentas de efeito diz que a chamada cria um pedido aguardando.
#[must_use]
pub fn listar(perfil: Option<Perfil>) -> Vec<Value> {
    todas()
        .filter(|f| match perfil {
            None => f.classe == Classe::Livre,
            Some(p) => f.classe != Classe::Decisao && p.alcanca(f.classe),
        })
        .map(|f| {
            let mut descricao = f.descricao.to_string();
            if perfil == Some(Perfil::Preparar) && f.classe == Classe::Efeito {
                descricao.push_str(AVISO_PREPARAR);
            }
            json!({
                "name": f.nome,
                "title": f.titulo,
                "description": descricao,
                "inputSchema": (f.schema)(),
                "annotations": f.uso.marcas(perfil),
            })
        })
        .collect()
}

pub(super) fn resultado_texto(texto: String, erro: bool) -> Value {
    json!({"content": [{"type": "text", "text": texto}], "isError": erro})
}

pub(super) fn resultado_estruturado(v: Value, erro: bool) -> Value {
    json!({
        "content": [{"type": "text", "text": v.to_string()}],
        "structuredContent": v,
        "isError": erro,
    })
}

fn falha(e: &Erro) -> Value {
    resultado_texto(e.to_string(), true)
}

pub(super) fn argumentos<T: for<'de> Deserialize<'de>>(args: Value) -> Result<T, Erro> {
    Ok(serde_json::from_value(args)?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoDanfse {
    xml: String,
    #[serde(default)]
    situacao: Option<String>,
    #[serde(default)]
    canhoto: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoConsulta {
    chave: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoConsultaDps {
    #[serde(default)]
    id_dps: Option<String>,
    #[serde(default)]
    serie: Option<String>,
    #[serde(default)]
    numero: Option<Value>,
    #[serde(default)]
    com_nota: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoConsultaEvento {
    chave: String,
    tipo: String,
    #[serde(default = "primeira_sequencia")]
    sequencia: u32,
}

fn primeira_sequencia() -> u32 {
    1
}

/// O Id da DPS do pedido: o que veio, ou o montado pelo emitente do servidor, a serie e o numero.
fn id_da_consulta(estado: &Estado, p: &PedidoConsultaDps) -> Result<String, Erro> {
    if let Some(id) = &p.id_dps {
        return Ok(id.clone());
    }
    let numero = match &p.numero {
        Some(Value::String(n)) => n.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => return Err(Erro::Entrada("informe id_dps ou numero".into())),
    };
    eventos::id_da_dps(&estado.emitente, p.serie.as_deref(), &numero)
}

async fn danfse(args: Value) -> Result<Value, Erro> {
    let p: PedidoDanfse = argumentos(args)?;
    let situacao = p
        .situacao
        .as_deref()
        .map(SituacaoNota::ler)
        .transpose()?
        .unwrap_or_default();
    let canhoto = p.canhoto.unwrap_or(true);
    let xml = p.xml;
    let pdf = tokio::task::spawn_blocking(move || nucleo::gerar_danfse(&xml, situacao, canhoto))
        .await
        .map_err(|_| Erro::Interno)??;
    Ok(json!({
        "content": [
            {"type": "text", "text": format!("DANFSe gerado: {} bytes, application/pdf.", pdf.len())},
            {"type": "resource", "resource": {
                "uri": "urn:rustnf:danfse.pdf",
                "mimeType": "application/pdf",
                "blob": base64::engine::general_purpose::STANDARD.encode(&pdf),
            }},
        ],
        "isError": false,
    }))
}

pub(super) fn resultado_efeito(e: &Efeito) -> Value {
    resultado_estruturado(e.saida.corpo_com_erro(), e.saida.erro.is_some())
}

/// As ferramentas de efeito: o pedido e' preparado como sempre (cadastro por referencia, campo desconhecido, CSC) e
/// entra pela porta unica [`Estado::efeito`], que decide por perfil, limite e registro.
async fn efeito(
    estado: &Estado,
    ctx: &Contexto,
    acao: Acao,
    mut args: Value,
) -> Result<Value, Erro> {
    let autenticado = ctx.perfil.is_some();
    let mut usados = rustnf_app::cadastros::referencias::Usados::default();
    // a chave de idempotencia e' do pedido MCP, nao do documento: sai antes da conferencia dos campos desconhecidos
    let chave = match args
        .as_object_mut()
        .and_then(|o| o.remove("chave_idempotencia"))
    {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        Some(_) => {
            return Err(Erro::Uso(
                "chave_idempotencia tem de ser texto (de 1 a 255 caracteres ASCII visiveis)".into(),
            ))
        }
    };
    let com_chave;
    let ctx = if chave.is_some() {
        com_chave = Contexto {
            idempotencia: chave,
            ..ctx.clone()
        };
        &com_chave
    } else {
        ctx
    };
    match acao {
        Acao::EmitirNfse => {
            // `cliente` e `servico` por referencia saem do pedido aqui, antes da conferencia dos campos desconhecidos
            usados = estado.resolver_cadastros(&mut args)?;
            // campo de nome errado nao entra no XML: recusa antes de qualquer envio
            nucleo::recusar_desconhecidos(&args)?;
        }
        Acao::EmitirNfe | Acao::EpecNfe => {
            usados = estado.cliente_da_nfe(autenticado, &mut args, 55)?;
            args = json!({"pedido": args, "estrito": true});
        }
        Acao::EmitirNfce => {
            usados = estado.cliente_da_nfe(autenticado, &mut args, 65)?;
            crate::http::nfce::recusar_csc(&args)?;
            rustnf_app::agente::separar_modo(args.clone())?;
            args = json!({"pedido": args, "estrito": true});
        }
        Acao::RetomarNfe | Acao::RetomarNfce
            if !args.as_object().is_some_and(serde_json::Map::is_empty) =>
        {
            return Err(Erro::Entrada("esta ferramenta nao tem argumentos".into()));
        }
        _ => {}
    }
    let mut e = estado.efeito(ctx, acao, args).await?;
    usados.acrescentar_a(&mut e.saida.corpo);
    Ok(resultado_efeito(&e))
}

async fn rodar(
    f: &Ferramenta,
    estado: &Estado,
    args: Value,
    ctx: &Contexto,
) -> Result<Value, Erro> {
    let autenticado = ctx.perfil.is_some();
    if let Some(acao) = Acao::de_nome(f.nome) {
        return efeito(estado, ctx, acao, args).await;
    }
    // `baixar_recebida` so' le, a menos que `ciencia` seja true: ai registra o evento 210210 (efeito fiscal)
    if f.nome == "baixar_recebida" && args.get("ciencia").and_then(Value::as_bool) == Some(true) {
        return efeito(estado, ctx, Acao::BaixarComCiencia, args).await;
    }
    match f.nome {
        "calcular_cbs_ibs" => {
            let op: nucleo::Operacao = argumentos(args)?;
            // sem `publicadas` no pedido, valem as `[[aliquotas]]` da configuracao
            let v = nucleo::calcular_com(&op, &estado.aliquotas)?;
            let recusado = v["recusado"].as_bool().unwrap_or(false);
            Ok(resultado_estruturado(v, recusado))
        }
        "conferir_dps" => {
            let mut pedido = args;
            let usados = estado.referencias_para_conferir_com(autenticado, &mut pedido)?;
            let desconhecidos = nucleo::campos_desconhecidos(&pedido);
            let dps: Dps = argumentos(pedido)?;
            nucleo::conferir_dps(&dps)?;
            let mut v = nucleo::ok_simples();
            if !desconhecidos.is_empty() {
                v["campos_desconhecidos"] = json!(desconhecidos);
            }
            usados.acrescentar_a(&mut v);
            Ok(resultado_estruturado(v, false))
        }
        "montar_dps" => {
            let mut pedido = args;
            estado.referencias_para_conferir_com(autenticado, &mut pedido)?;
            let dps: Dps = argumentos(pedido)?;
            Ok(resultado_texto(nucleo::montar_dps(&dps)?, false))
        }
        "gerar_danfse" => danfse(args).await,
        "consultar_nfse" => {
            let em = estado.emissao.as_ref().ok_or(Erro::Interno)?;
            let p: PedidoConsulta = argumentos(args)?;
            let v = emissao::consultar(em.emissor.as_ref(), &p.chave).await?;
            Ok(resultado_estruturado(v, false))
        }
        "consultar_dps" => {
            let em = estado.emissao.as_ref().ok_or(Erro::Interno)?;
            let p: PedidoConsultaDps = argumentos(args)?;
            let id = id_da_consulta(estado, &p)?;
            let v = emissao::consultar_dps(em.emissor.as_ref(), &id, p.com_nota).await?;
            Ok(resultado_estruturado(v, false))
        }
        "consultar_evento" => {
            let em = estado.emissao.as_ref().ok_or(Erro::Interno)?;
            let p: PedidoConsultaEvento = argumentos(args)?;
            let v = emissao::consultar_evento(em.emissor.as_ref(), &p.chave, &p.tipo, p.sequencia)
                .await?;
            Ok(resultado_estruturado(v, false))
        }
        "atualizar_situacoes" => {
            let em = estado.emissao.as_ref().ok_or(Erro::Interno)?;
            let p: rustnf_app::atualizacao::Pedido = argumentos(args)?;
            let v = estado.atualizar(em, &p).await?;
            Ok(resultado_estruturado(v, false))
        }
        n if ferramentas_nfce::FERRAMENTAS.iter().any(|x| x.nome == n) => {
            ferramentas_nfce::rodar(n, estado, args).await
        }
        n if ferramentas_recebidas::FERRAMENTAS
            .iter()
            .any(|x| x.nome == n) =>
        {
            ferramentas_recebidas::rodar(n, estado, ctx, args).await
        }
        n if ferramentas_emitidas::FERRAMENTAS
            .iter()
            .any(|x| x.nome == n) =>
        {
            ferramentas_emitidas::rodar(n, estado, args).await
        }
        n if ferramentas_cadastros::FERRAMENTAS
            .iter()
            .any(|x| x.nome == n) =>
        {
            ferramentas_cadastros::rodar(n, estado, args).await
        }
        n if ferramentas_aguardando::FERRAMENTAS
            .iter()
            .any(|x| x.nome == n) =>
        {
            ferramentas_aguardando::rodar(n, estado, ctx, args)
        }
        _ => ferramentas_nfe::rodar(f.nome, estado, args, autenticado).await,
    }
}

/// Executa a ferramenta. Toda falha vira resultado com `isError: true`. Gravar cadastro vai ao registro, antes e depois.
pub(super) async fn executar(
    f: &Ferramenta,
    estado: &Estado,
    args: Value,
    ctx: &Contexto,
) -> Value {
    let linha = (f.classe == Classe::Cadastro).then(|| {
        let mut l = ctx.linha(f.nome);
        if let Some(alvo) = ["apelido", "codigo"]
            .iter()
            .find_map(|k| args.get(k).and_then(Value::as_str))
        {
            l = l.com_alvo(alvo);
        }
        l
    });
    if let Some(l) = &linha {
        if let Err(e) = estado.registrar(l) {
            return falha(&e);
        }
    }
    let r = rodar(f, estado, args, ctx).await;
    if let Some(l) = &linha {
        let (d, c) = match &r {
            Ok(_) => (rustnf_app::trilha::Desfecho::Ok, None),
            Err(Erro::Recusa { .. } | Erro::Entrada(_) | Erro::Uso(_)) => {
                (rustnf_app::trilha::Desfecho::Recusado, Some("recusa"))
            }
            Err(_) => (rustnf_app::trilha::Desfecho::Erro, Some("erro")),
        };
        rustnf_app::trilha::avisar_se_nao_gravou(estado.registrar(&l.desfecho(
            chrono::Utc::now(),
            d,
            c,
        )));
    }
    r.unwrap_or_else(|e| falha(&e))
}
