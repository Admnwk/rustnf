// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `inputSchema` (JSON Schema 2020-12) das ferramentas da NF-e. O pedido da NF-e e' grande (`docs/NFE_PEDIDO.md`): o
//! schema nomeia os campos da raiz e deixa o miolo (itens, impostos, transporte) para o documento. Campo desconhecido o
//! servidor recusa antes de qualquer envio.

use serde_json::{json, Value};

fn texto(descricao: &str) -> Value {
    json!({"type": "string", "description": descricao})
}

fn objeto(descricao: &str) -> Value {
    json!({"type": "object", "description": descricao})
}

fn lista(descricao: &str) -> Value {
    json!({"type": "array", "description": descricao})
}

/// A lista `itens`: cada item e' o objeto do leiaute (docs/NFE_PEDIDO.md) e pode pedir o cadastro de produtos (`produto`).
fn itens(descricao: &str) -> Value {
    json!({
        "type": "array",
        "description": descricao,
        "items": {
            "type": "object",
            "properties": {
                "produto": super::schemas_cadastros::produto_do_item(),
                "preco_etiqueta": texto("Preco de uma unidade como o cliente o ve na etiqueta, ja' com o IBS e a CBS, no lugar de valor_unitario. O programa calcula os valores sem o imposto; ibscbs vai so' com cst, cclass_trib e data, sem vbc, e no ICMS 00 ou 20 basta p_icms.")
            }
        }
    })
}

/// Os campos da raiz do pedido da NF-e: nome e descricao. O que o pedido nao traz vem do `[emitente]`, do `[nfe]` e da
/// pasta de notas do servidor.
const CAMPOS_DA_RAIZ: [(&str, &str); 15] = [
    ("serie", "Serie; sem ela vale [nfe].serie."),
    (
        "numero",
        "Numero da nota; sem ele vale o proximo da serie na pasta de notas.",
    ),
    (
        "emissao",
        "Data e hora da emissao (dhEmi), com fuso; sem ela vale agora.",
    ),
    ("nat_op", "Natureza da operacao (natOp)."),
    (
        "dest",
        "Destinatario: documento, nome, ind_ie_dest e endereco.",
    ),
    (
        "itens",
        "Itens da nota (de 1 a 990): produto, CFOP, valores e impostos. Com o produto cadastrado, o item pode ser so' {\"produto\": \"cafe\", \"quantidade\": \"2\"} (veja listar_produtos).",
    ),
    ("pagamentos", "Pagamentos (de 1 a 100): t_pag e valor."),
    ("troco", "Troco (vTroco), ou \"auto\": o que o dinheiro (t_pag 01) passa do total da nota."),
    ("ind_final", "Consumidor final: 1 sim, 0 nao."),
    ("ind_pres", "Presenca do comprador (indPres)."),
    ("tp_nf", "0 entrada, 1 saida."),
    ("fin_nfe", "Finalidade da NF-e (finNFe)."),
    (
        "transp",
        "Transporte: modalidade do frete, transportadora, volumes.",
    ),
    ("cobr", "Cobranca: fatura e duplicatas."),
    ("inf_cpl", "Informacoes complementares (infCpl)."),
];

const CAMPOS_ESTRUTURADOS: [&str; 5] = ["dest", "itens", "pagamentos", "transp", "cobr"];

/// Os nomes dos campos da raiz que o schema do pedido declara (os testes conferem cada um contra o leiaute).
#[must_use]
pub fn campos_do_pedido() -> Vec<&'static str> {
    CAMPOS_DA_RAIZ.iter().map(|(nome, _)| *nome).collect()
}

/// Schema do pedido da NF-e (`conferir_nfe`, `montar_nfe`, `emitir_nfe` e `registrar_epec`).
#[must_use]
pub fn pedido() -> Value {
    let mut props = serde_json::Map::new();
    for (nome, descricao) in CAMPOS_DA_RAIZ {
        let schema = match nome {
            "itens" => itens(descricao),
            "pagamentos" => lista(descricao),
            n if CAMPOS_ESTRUTURADOS.contains(&n) => objeto(descricao),
            _ => json!({"type": ["string", "number"], "description": descricao}),
        };
        props.insert(nome.to_string(), schema);
    }
    props.insert("cliente".into(), super::schemas_cadastros::cliente_da_nfe());
    props.insert(
        "emit".into(),
        objeto("Emitente; sem ele vale o [emitente] e o [nfe] da configuracao do servidor."),
    );
    json!({
        "type": "object",
        "description": "Pedido da NF-e (docs/NFE_PEDIDO.md). Campo que o leiaute nao conhece recusa o pedido.",
        "properties": props,
        "required": ["itens", "pagamentos"]
    })
}

/// Schema de `emitir_nfe`: o pedido da NF-e mais a chave de idempotencia.
#[must_use]
pub fn pedido_emissao() -> Value {
    super::schemas::com_idempotencia(pedido())
}

/// Schema de `registrar_epec`: o pedido da NF-e e, se a venda ja tinha uma nota sem resposta da SEFAZ, `substitui`.
#[must_use]
pub fn pedido_epec() -> Value {
    let mut s = pedido();
    s["properties"]["substitui"] = texto(
        "Chave de acesso (44 posicoes, letra so' no CNPJ) da NF-e que ficou SEM RESPOSTA da SEFAZ e cuja venda este EPEC registra. O EPEC sai com \
         o proximo numero livre (Manual de Contingencia da NF-e, item 2.3.3) e a nota sem resposta passa a ser so' consultada \
         pela retomada: se a SEFAZ a autorizou, cancele-a; se nao a tem, ela diz o que fazer com o numero. Sem o campo, e' um EPEC comum.",
    );
    super::schemas::com_idempotencia(s)
}

/// Schema de `gerar_danfe`.
#[must_use]
pub fn danfe() -> Value {
    json!({
        "type": "object",
        "properties": {
            "xml": texto("XML da NF-e autorizada (nfeProc)."),
            "canhoto": {"type": "boolean", "description": "Com o canhoto; sem o campo vale [nfe].canhoto."},
            "cancelada": {"type": "boolean", "description": "Marca d'agua de cancelada; padrao false."}
        },
        "required": ["xml"],
        "additionalProperties": false
    })
}

/// Schema de `consultar_nfe`.
#[must_use]
pub fn consulta() -> Value {
    json!({
        "type": "object",
        "properties": {"chave": texto("Chave de acesso da NF-e (44 posicoes, letra so' no CNPJ).")},
        "required": ["chave"],
        "additionalProperties": false
    })
}

/// Schema de `cancelar_nfe`.
#[must_use]
pub fn cancelamento() -> Value {
    json!({
        "type": "object",
        "properties": {
            "chave": texto("Chave de acesso da NF-e (44 posicoes, letra so' no CNPJ)."),
            "justificativa": texto("Justificativa (15 a 255 caracteres); fica no documento fiscal."),
            "protocolo": texto("Protocolo de autorizacao; so' se a nota nao esta na pasta de notas do servidor.")
        },
        "required": ["chave", "justificativa"],
        "additionalProperties": false
    })
}

/// Schema de `corrigir_nfe`.
#[must_use]
pub fn correcao() -> Value {
    json!({
        "type": "object",
        "properties": {
            "chave": texto("Chave de acesso da NF-e (44 posicoes, letra so' no CNPJ)."),
            "texto": texto("Texto da correcao (15 a 1000 caracteres)."),
            "sequencia": {"type": "integer", "minimum": 1, "description": "Sequencia do evento; sem ela a pasta de notas numera."}
        },
        "required": ["chave", "texto"],
        "additionalProperties": false
    })
}

fn ponto() -> (Value, Value) {
    (
        json!({"type": "number", "minimum": -90, "maximum": 90, "description": "Latitude do ponto, em graus decimais (com a longitude)."}),
        json!({"type": "number", "minimum": -180, "maximum": 180, "description": "Longitude do ponto, em graus decimais (com a latitude)."}),
    )
}

fn sequencia_fora_da_pasta() -> Value {
    json!({"type": "integer", "minimum": 1, "maximum": 20, "description": "Sequencia do evento: so' para a nota que nao esta na pasta de notas do servidor."})
}

/// Schema de `comprovar_entrega_nfe`.
#[must_use]
pub fn comprovante_entrega() -> Value {
    let (lat, lon) = ponto();
    json!({
        "type": "object",
        "properties": {
            "chave": texto("Chave de acesso da NF-e (44 posicoes, letra so' no CNPJ)."),
            "imagem_base64": texto("A imagem capturada na entrega (assinatura de quem recebeu, foto), em base64. So' o hash dela vai a SEFAZ: GUARDE a imagem."),
            "documento": texto("Documento de identificacao de quem recebeu (2 a 20 caracteres)."),
            "nome": texto("Nome de quem recebeu (2 a 60 caracteres)."),
            "entregue_em": texto("Quando a entrega terminou, AAAA-MM-DDThh:mm:ss com o fuso (-03:00). Obrigatorio: o pedido pode esperar a confirmacao de uma pessoa."),
            "latitude": lat,
            "longitude": lon,
            "sequencia": sequencia_fora_da_pasta()
        },
        "required": ["chave", "imagem_base64", "documento", "nome", "entregue_em"],
        "additionalProperties": false
    })
}

/// Schema de `registrar_insucesso_nfe`.
#[must_use]
pub fn insucesso_entrega() -> Value {
    let (lat, lon) = ponto();
    json!({
        "type": "object",
        "properties": {
            "chave": texto("Chave de acesso da NF-e (44 posicoes, letra so' no CNPJ)."),
            "imagem_base64": texto("A imagem capturada na tentativa (foto da fachada, por exemplo), em base64. So' o hash dela vai a SEFAZ: GUARDE a imagem."),
            "motivo": {"type": "string", "enum": ["recebedor_nao_encontrado", "recusa", "endereco_inexistente", "outro"], "description": "Por que a entrega nao aconteceu; `outro` exige a justificativa."},
            "justificativa": texto("Justificativa, de 25 a 250 caracteres: so' e sempre com o motivo `outro`."),
            "tentativa": {"type": "integer", "minimum": 1, "maximum": 999, "description": "Numero da tentativa que nao deu certo."},
            "tentativa_em": texto("Quando a tentativa terminou, AAAA-MM-DDThh:mm:ss com o fuso (-03:00). Obrigatorio: o pedido pode esperar a confirmacao de uma pessoa."),
            "latitude": lat,
            "longitude": lon,
            "sequencia": sequencia_fora_da_pasta()
        },
        "required": ["chave", "imagem_base64", "motivo", "tentativa_em"],
        "additionalProperties": false
    })
}

/// Schema de `cancelar_entrega_nfe`.
#[must_use]
pub fn cancelamento_entrega() -> Value {
    json!({
        "type": "object",
        "properties": {
            "chave": texto("Chave de acesso da NF-e (44 posicoes, letra so' no CNPJ)."),
            "tipo": {"type": "string", "enum": ["comprovante", "insucesso"], "description": "Qual evento se cancela: o comprovante (110131) ou o insucesso (110193)."},
            "protocolo": texto("Protocolo do REGISTRO do evento que se cancela: so' para a nota que nao esta na pasta de notas do servidor."),
            "sequencia": sequencia_fora_da_pasta()
        },
        "required": ["chave", "tipo"],
        "additionalProperties": false
    })
}

/// Schema de `inutilizar_nfe`.
#[must_use]
pub fn inutilizacao() -> Value {
    json!({
        "type": "object",
        "properties": {
            "serie": texto("Serie; sem ela vale [nfe].serie."),
            "inicio": {"type": "integer", "minimum": 1, "description": "Primeiro numero da faixa."},
            "fim": {"type": "integer", "minimum": 1, "description": "Ultimo numero da faixa."},
            "justificativa": texto("Justificativa (15 a 255 caracteres).")
        },
        "required": ["inicio", "fim", "justificativa"],
        "additionalProperties": false
    })
}

/// Schema de `status_sefaz`.
#[must_use]
pub fn status() -> Value {
    json!({
        "type": "object",
        "properties": {
            "svc": {"type": "boolean", "description": "Perguntar a SVC (contingencia) em vez da SEFAZ da UF; padrao false."}
        },
        "additionalProperties": false
    })
}

/// Schema de `buscar_ncm`.
#[must_use]
pub fn ncm() -> Value {
    json!({
        "type": "object",
        "properties": {
            "texto": texto("Palavras da descricao do produto (\"camiseta algodao\"; acento e maiuscula nao importam) ou o codigo do NCM, com ou sem pontos (\"2203.00.00\"; 8 algarismos conferem o codigo, 2 o capitulo; outro numero procura os NCM que comecam assim)."),
            "data": texto("Dia em que o NCM deve valer (AAAA-MM-DD); sem ela, hoje em Brasilia."),
            "limite": {"type": "integer", "minimum": 1, "maximum": rustnf_app::nfe::NCM_LIMITE_MAXIMO, "description": "No maximo quantos NCM a busca devolve; padrao 50."}
        },
        "required": ["texto"],
        "additionalProperties": false
    })
}

/// Schema de `explicar_retorno_nfe`.
#[must_use]
pub fn explicar() -> Value {
    json!({
        "type": "object",
        "properties": {
            "cstat": texto("O codigo de retorno da SEFAZ (cStat), como 539 ou 0539."),
            "motivo": texto("O xMotivo que veio junto, quando ha: dele sai o item da nota ([nItem:3]).")
        },
        "required": ["cstat"],
        "additionalProperties": false
    })
}

/// Schema de `retomar_pendentes_nfe`: sem argumentos.
#[must_use]
pub fn sem_argumentos() -> Value {
    json!({"type": "object", "properties": {}, "additionalProperties": false})
}

/// Schema de `sincronizar_recebidas`.
#[must_use]
pub fn sincronizacao() -> Value {
    json!({
        "type": "object",
        "properties": {
            "lotes": {"type": "integer", "minimum": 1, "maximum": 200, "description": "No maximo quantos lotes (de ate 50 documentos) ler; padrao 20."}
        },
        "additionalProperties": false
    })
}

/// Schema de `listar_recebidas`.
#[must_use]
pub fn lista_recebidas() -> Value {
    json!({
        "type": "object",
        "properties": {
            "situacao": {
                "type": "string",
                "enum": ["resumo", "completa", "ciencia", "confirmada", "desconhecida", "nao_realizada", "cancelada", "denegada"],
                "description": "So' as notas nesta situacao."
            },
            "busca": texto("So' as que casam com o texto: nome do emitente (sem acento), CNPJ/CPF dele ou chave.")
        },
        "additionalProperties": false
    })
}

/// Schema de `baixar_recebida`.
#[must_use]
pub fn baixa() -> Value {
    json!({
        "type": "object",
        "properties": {
            "chave": texto("Chave de acesso da NF-e (44 posicoes, letra so' no CNPJ)."),
            "ciencia": {"type": "boolean", "description": "Registra a ciencia da operacao (evento fiscal 210210) antes, se a nota ainda nao tem manifestacao; sem ela o Ambiente Nacional entrega so' o resumo. Padrao false. Com true e' efeito fiscal: so' o token de emitir executa; o de preparar cria um pedido aguardando confirmacao."}
        },
        "required": ["chave"],
        "additionalProperties": false
    })
}

/// Schema de `manifestar_recebida`.
#[must_use]
pub fn manifestacao() -> Value {
    json!({
        "type": "object",
        "properties": {
            "chave": texto("Chave de acesso da NF-e (44 posicoes, letra so' no CNPJ)."),
            "tipo": {
                "type": "string",
                "enum": ["ciencia", "confirmacao", "desconhecimento", "nao_realizada"],
                "description": "ciencia (210210), confirmacao (210200), desconhecimento (210220) ou nao_realizada (210240)."
            },
            "justificativa": texto("De 15 a 255 caracteres: obrigatoria na nao_realizada, opcional no desconhecimento, proibida nas outras; fica no documento fiscal.")
        },
        "required": ["chave", "tipo"],
        "additionalProperties": false
    })
}
