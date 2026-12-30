// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As ferramentas da NF-e do MCP. Cada uma chama o mesmo metodo de [`ServidorNfe`](crate::http::ServidorNfe) que a rota
//! `/nfe/` correspondente chama. Recusa fiscal volta como resultado com `isError: true` e o JSON completo da SEFAZ.

use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};

use super::ferramentas::{argumentos, resultado_estruturado, Ferramenta, Uso};
use super::schemas_nfe as schemas;
use crate::acesso::Classe;
use crate::erro::Erro;
use crate::http::nfe::Saida;
use crate::http::nfe_recebidas::{situacao_do_filtro, PedidoBaixar, PedidoSincronizar};
use crate::http::Estado;

pub(super) const FERRAMENTAS: [Ferramenta; 20] = [
    Ferramenta {
        nome: "conferir_nfe",
        titulo: "Conferir a NF-e",
        descricao: "Confere o pedido da NF-e (modelo 55) contra as regras do MOC e das Notas Tecnicas, sem rede e sem gastar numero. Recusa volta com isError, o campo e a rejeicao que a SEFAZ devolveria; campo que o leiaute nao conhece tambem recusa. Aceita cliente (o apelido de um cliente cadastrado) no lugar do dest e, em cada item, produto (o codigo de um produto cadastrado; o cadastro completa o item); so' com o servidor iniciado com emissao e o Bearer, porque o cadastro tem dados de pessoas.",
        classe: Classe::Livre,
        uso: Uso::Local,
        schema: schemas::pedido,
    },
    Ferramenta {
        nome: "montar_nfe",
        titulo: "Montar o XML da NF-e",
        descricao: "Monta o XML da NF-e a partir do pedido. NUNCA assina (a assinatura e' da emissao): serve com ou sem certificado, nao envia nada e nao reserva o numero.",
        classe: Classe::Livre,
        uso: Uso::Local,
        schema: schemas::pedido,
    },
    Ferramenta {
        nome: "gerar_danfe",
        titulo: "Gerar o DANFE",
        descricao: "Gera o DANFE em PDF a partir do XML da NF-e autorizada (nfeProc). O PDF volta em base64 num recurso embutido.",
        classe: Classe::Livre,
        uso: Uso::Local,
        schema: schemas::danfe,
    },
    Ferramenta {
        nome: "buscar_ncm",
        titulo: "Procurar o NCM",
        descricao: "Procura o NCM do produto pela descricao (camiseta algodao) ou diz se um codigo vale na data, na tabela oficial da NCM embutida no programa (a resposta diz de quando e' a tabela); sem rede. A busca devolve TODOS os que casaram ate o limite, com a arvore da descricao: o programa nunca escolhe. Mais de um resultado: mostre as opcoes a pessoa e deixe ELA escolher (na duvida, o contador); com muitos, peca mais palavras. Codigo fora da tabela embutida nao impede a emissao (a montagem avisa; a SEFAZ recusa o NCM inexistente com a 778).",
        classe: Classe::Livre,
        uso: Uso::Local,
        schema: schemas::ncm,
    },
    Ferramenta {
        nome: "explicar_retorno_nfe",
        titulo: "Explicar um retorno da SEFAZ",
        descricao: "Explica um codigo de retorno da SEFAZ (cStat) da NF-e ou da NFC-e: a mensagem oficial, o que houve com a nota, o que fazer a seguir, o passo da emissao e, com o xMotivo em motivo, o item. Sem rede; nao altera nada.",
        classe: Classe::Livre,
        uso: Uso::Local,
        schema: schemas::explicar,
    },
    Ferramenta {
        nome: "emitir_nfe",
        titulo: "Emitir a NF-e",
        descricao: "Monta, assina com o certificado A1 do servidor e envia a NF-e a SEFAZ. O numero vem da pasta de notas; a nota e' gravada como pendente ANTES do envio, entao uma queda no meio nunca perde a chave (use retomar_pendentes_nfe). Campo que o leiaute nao conhece recusa o pedido antes do envio. Aceita cliente (o apelido de um cliente cadastrado) no lugar do dest e, em cada item, produto (o codigo de um produto cadastrado; o cadastro completa o item); a referencia ambigua e' recusada com a lista dos candidatos. O pedido com o numero e a serie de uma nota em EPEC que a SEFAZ da UF recusou e' a correcao dela: sai com a MESMA chave, sem o campo emissao, e nao muda o destinatario, o valor nem o ICMS que o EPEC registrou. Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas::pedido_emissao,
    },
    Ferramenta {
        nome: "consultar_nfe",
        titulo: "Consultar a NF-e",
        descricao: "Consulta a NF-e na SEFAZ pela chave de acesso e atualiza a pasta de notas com o que ela responde (autorizada, denegada, cancelada). Nao emite nada.",
        classe: Classe::Leitura,
        uso: Uso::Sincroniza,
        schema: schemas::consulta,
    },
    Ferramenta {
        nome: "cancelar_nfe",
        titulo: "Cancelar a NF-e",
        descricao: "Registra o cancelamento (evento 110111) da NF-e autorizada e marca a nota como cancelada na pasta. Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas::cancelamento,
    },
    Ferramenta {
        nome: "corrigir_nfe",
        titulo: "Corrigir a NF-e",
        descricao: "Registra a carta de correcao (evento 110110) da NF-e autorizada; a sequencia vem da pasta de notas. Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas::correcao,
    },
    Ferramenta {
        nome: "comprovar_entrega_nfe",
        titulo: "Comprovar a entrega da NF-e",
        descricao: "Registra o Comprovante de Entrega (evento 110130, facultativo, no Ambiente Nacional) da NF-e autorizada: quem recebeu, quando e, se houver, o ponto. A imagem (assinatura, foto) vai em base64 e NAO vai a SEFAZ: vai so' o hash dela, e quem guarda a imagem e' a empresa. A sequencia vem da pasta de notas; um segundo comprovante so' depois de cancelar o primeiro (cancelar_entrega_nfe). Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas::comprovante_entrega,
    },
    Ferramenta {
        nome: "registrar_insucesso_nfe",
        titulo: "Registrar o insucesso na entrega da NF-e",
        descricao: "Registra o Insucesso na Entrega (evento 110192, facultativo, na SVRS): a mercadoria nao foi entregue (recebedor nao encontrado, recusa, endereco inexistente ou outro, este com justificativa). A imagem (foto da fachada, por exemplo) vai em base64 e NAO vai a SEFAZ: vai so' o hash dela. Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas::insucesso_entrega,
    },
    Ferramenta {
        nome: "cancelar_entrega_nfe",
        titulo: "Cancelar o evento de entrega da NF-e",
        descricao: "Cancela o comprovante (evento 110131) ou o insucesso (110193) que esta valendo; a sequencia e o protocolo saem da pasta de notas. A NF-e com um deles valendo nao se cancela (rejeicao 826): cancele o evento de entrega antes. Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas::cancelamento_entrega,
    },
    Ferramenta {
        nome: "inutilizar_nfe",
        titulo: "Inutilizar numeros da NF-e",
        descricao: "Inutiliza uma faixa de numeros da serie que nao serao mais usados. Em AC, BA e SP o pedido nao se aplica mais e e' recusado antes da rede. Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas::inutilizacao,
    },
    Ferramenta {
        nome: "status_sefaz",
        titulo: "Estado do servico da SEFAZ",
        descricao: "Pergunta a SEFAZ da UF do emitente (ou a SVC) se o servico de autorizacao esta em operacao. Servico parado volta com isError. Nao altera nada.",
        classe: Classe::Leitura,
        uso: Uso::Consulta,
        schema: schemas::status,
    },
    Ferramenta {
        nome: "registrar_epec",
        titulo: "Registrar a NF-e em contingencia EPEC",
        descricao: "Emite a NF-e em contingencia EPEC: assina, registra o evento na SEFAZ e guarda a nota para a transmissao posterior (retomar_pendentes_nfe). Se a venda ja tinha uma NF-e sem resposta da SEFAZ, informe a chave dela em `substitui`: o EPEC sai com numero novo e a nota sem resposta passa a ser so' consultada (a retomada diz se cancela e o que fazer com o numero). Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas::pedido_epec,
    },
    Ferramenta {
        nome: "retomar_pendentes_nfe",
        titulo: "Retomar as NF-e pendentes",
        descricao: "Consulta a SEFAZ pela MESMA chave de cada nota que ficou sem resultado (e transmite as de EPEC); nunca gera outra nota no lugar. A nota que um EPEC substituiu so' e' consultada, nunca reenviada, e volta com `a_fazer`: cancelar (a SEFAZ a autorizou), inutilizar (a SEFAZ nao a tem), consultar (retome de novo) ou falar_com_o_contador (a SEFAZ tem o EPEC dela e o da nota que a substituiu). Em AC, BA e SP nao se inutiliza: retomada de novo 1 hora depois, a que a SEFAZ nao tem sai da pasta com o status numero_pulado, sem nada a enviar. O status epec_sem_nota e' o da nota com EPEC registrado que saiu da pasta sem ser transmitida: nao emita outra, fale com o contador; epec_sem_marca, o da que tem EPEC e a pasta nao gravou isso: acerte a pasta e retome. A de EPEC recusada na transmissao segue em EPEC, com o motivo em `recusa`: corrija com emitir_nfe, com o numero e a serie dela. Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas::sem_argumentos,
    },
    Ferramenta {
        nome: "sincronizar_recebidas",
        titulo: "Baixar os documentos recebidos",
        descricao: "Baixa do Ambiente Nacional (distribuicao de DF-e) as NF-e em que a empresa e destinataria e os eventos delas, do ultimo NSU ate o fim da fila, e grava na pasta de notas (nfe/recebidas) antes de andar o cursor. Respeita a espera de uma hora e o bloqueio 656: antes da hora responde quando tentar, sem chamar a rede. Antes de manifestar chega so o resumo de cada NF-e.",
        classe: Classe::Leitura,
        uso: Uso::Sincroniza,
        schema: schemas::sincronizacao,
    },
    Ferramenta {
        nome: "listar_recebidas",
        titulo: "Listar as NF-e recebidas",
        descricao: "Lista as NF-e recebidas que estao na pasta de notas (chave, emitente, valor, data e situacao: resumo, completa, ciencia, confirmada, desconhecida, nao_realizada, cancelada, denegada). So le a pasta: nao usa a rede.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas::lista_recebidas,
    },
    Ferramenta {
        nome: "baixar_recebida",
        titulo: "Baixar uma NF-e recebida",
        descricao: "Baixa a NF-e de uma chave no Ambiente Nacional. So a nota completa vem para quem ja manifestou; com ciencia=true a ciencia da operacao (evento fiscal 210210) e registrada antes, se a nota ainda nao tem manifestacao. SEM ciencia so' le (qualquer perfil). COM ciencia=true tem EFEITO FISCAL: o token de emitir executa; o de preparar so' cria um pedido aguardando a confirmacao de uma pessoa; o de leitura e' recusado (403).",
        classe: Classe::Leitura,
        uso: Uso::Baixa,
        schema: schemas::baixa,
    },
    Ferramenta {
        nome: "manifestar_recebida",
        titulo: "Manifestar o destinatario",
        descricao: "Registra a manifestacao do destinatario no Ambiente Nacional: ciencia, confirmacao, desconhecimento ou nao_realizada (esta com justificativa). E um EVENTO FISCAL assinado com o certificado da empresa; vale a ultima manifestacao conclusiva e nao ha desfazer. Operacao com efeito fiscal.",
        classe: Classe::Efeito,
        uso: Uso::Fiscal,
        schema: schemas::manifestacao,
    },
];

fn resultado(s: &Saida) -> Value {
    resultado_estruturado(s.corpo_com_erro(), s.erro.is_some())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoDanfe {
    xml: String,
    #[serde(default)]
    canhoto: Option<bool>,
    #[serde(default)]
    cancelada: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoConsulta {
    chave: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoStatus {
    #[serde(default)]
    svc: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoLista {
    #[serde(default)]
    situacao: Option<String>,
    #[serde(default)]
    busca: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoNcm {
    texto: String,
    #[serde(default)]
    data: Option<String>,
    #[serde(default)]
    limite: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoExplicar {
    cstat: String,
    #[serde(default)]
    motivo: String,
}

/// O texto do resultado com o aviso do documento impresso, se houver.
pub(super) fn com_aviso(texto: String, aviso: Option<&str>) -> String {
    match aviso {
        Some(a) => format!("{texto} Aviso: {a}."),
        None => texto,
    }
}

async fn danfe(estado: &Estado, args: Value) -> Result<Value, Erro> {
    let p: PedidoDanfe = argumentos(args)?;
    let impresso = estado.nfe.danfe(p.xml, p.canhoto, p.cancelada).await?;
    let pdf = &impresso.bytes;
    Ok(json!({
        "content": [
            {"type": "text", "text": com_aviso(format!("DANFE gerado: {} bytes, application/pdf.", pdf.len()), impresso.aviso)},
            {"type": "resource", "resource": {
                "uri": "urn:rustnf:danfe.pdf",
                "mimeType": "application/pdf",
                "blob": base64::engine::general_purpose::STANDARD.encode(pdf),
            }},
        ],
        "isError": false,
    }))
}

/// Executa a ferramenta da NF-e `nome`. O pedido com campo desconhecido e' recusado antes de qualquer envio (estrito).
pub(super) async fn rodar(
    nome: &str,
    estado: &Estado,
    mut args: Value,
    autenticado: bool,
) -> Result<Value, Erro> {
    let nfe = &estado.nfe;
    match nome {
        "conferir_nfe" => {
            let usados = estado.cliente_da_nfe(autenticado, &mut args, 55)?;
            let mut s = nfe.conferir(args, true);
            usados.acrescentar_a(&mut s.corpo);
            Ok(resultado(&s))
        }
        "montar_nfe" => {
            let usados = estado.cliente_da_nfe(autenticado, &mut args, 55)?;
            let mut v = nfe.montar(args, true)?;
            usados.acrescentar_a(&mut v);
            Ok(resultado_estruturado(v, false))
        }
        "gerar_danfe" => danfe(estado, args).await,
        "buscar_ncm" => {
            let p: PedidoNcm = argumentos(args)?;
            let v = rustnf_app::nfe::ncm_do_pedido(&p.texto, p.data.as_deref(), p.limite)?;
            Ok(resultado_estruturado(v, false))
        }
        "explicar_retorno_nfe" => {
            let p: PedidoExplicar = argumentos(args)?;
            let v = rustnf_app::nfe::explicar_json(&p.cstat, &p.motivo)?;
            Ok(resultado_estruturado(v, false))
        }
        "consultar_nfe" => {
            let p: PedidoConsulta = argumentos(args)?;
            Ok(resultado(&nfe.consultar(&p.chave).await?))
        }
        "status_sefaz" => {
            let p: PedidoStatus = argumentos(args)?;
            Ok(resultado(&nfe.status(p.svc).await?))
        }
        "sincronizar_recebidas" => {
            let p: PedidoSincronizar = argumentos(args)?;
            Ok(resultado(&nfe.sincronizar_recebidas(&p).await?))
        }
        "listar_recebidas" => {
            let p: PedidoLista = argumentos(args)?;
            let situacao = situacao_do_filtro(p.situacao.as_deref())?;
            Ok(resultado_estruturado(
                nfe.listar_recebidas(situacao, &p.busca)?,
                false,
            ))
        }
        "baixar_recebida" => {
            let p: PedidoBaixar = argumentos(args)?;
            Ok(resultado(&nfe.baixar_recebida(&p).await?))
        }
        _ => Err(Erro::Interno),
    }
}
