// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O pedido por referencia: o pedido traz `"cliente": "padaria"` e `"servico": "consulta"` em vez de todos os dados, e
//! o cadastro completa o resto.
//!
//! * NFS-e ([`resolver_nfse`]): `cliente` vira o `tomador`; `servico` completa a descricao e os codigos do servico, o
//!   valor, a aliquota do ISSQN e o grupo IBS/CBS. `servico` tambem pode ser um objeto com o `codigo` do cadastro e
//!   os campos do pedido que devem valer sobre ele (`{"codigo": "consulta", "descricao": "Revisao de 10 mil km"}`).
//! * NF-e e NFC-e ([`resolver_nfe`]): `cliente` vira o `dest` (o destinatario; na NFC-e, o consumidor); o `produto` de
//!   cada item (`"itens": [{"produto": "cafe", "quantidade": "2"}]`) completa o item com o cadastro do produto.
//!
//! O que o pedido traz vale sobre o cadastro. Um `tomador` (ou `dest`) explicito JUNTO de `cliente` e' recusado: o
//! cadastro nao se mistura com os dados de outra pessoa. Os campos `cliente` e `servico` saem do pedido AQUI, antes da
//! conferencia dos campos desconhecidos, que continua recusando o nome errado (o `produto` de cada item tambem).

use std::path::Path;

use serde_json::{json, Map, Value};

use super::{resolver_em, sem_pasta, Cadastros, Item, Servico};
use crate::config::{aplicar_emitente, ausente, completar_aliquota_iss, Config, Emitente};
use crate::erro::Erro;
use crate::notas::Notas;

/// A pasta de notas da configuracao, onde moram os cadastros; sem ela, `None`.
#[must_use]
pub fn pasta_de(config: &Config) -> Option<&Path> {
    let pasta = config.notas.pasta.trim();
    (!pasta.is_empty()).then(|| Path::new(&config.notas.pasta))
}

/// O que foi usado do cadastro: volta no resultado, para quem pediu conferir o que o programa completou.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Usados {
    /// `{"apelido", "nome", "documento"}` (documento mascarado).
    pub cliente: Option<Value>,
    /// `{"codigo", "descricao"}`.
    pub servico: Option<Value>,
    /// `{"item", "codigo", "descricao"}` de cada item da NF-e ou da NFC-e completado pelo cadastro de produtos (`item`
    /// e' o numero do item na nota, de 1 em diante).
    pub produtos: Vec<Value>,
}

impl Usados {
    /// Nada do cadastro foi usado.
    #[must_use]
    pub fn vazio(&self) -> bool {
        self.cliente.is_none() && self.servico.is_none() && self.produtos.is_empty()
    }

    /// Poe `cliente`, `servico` e `produtos` na resposta (um objeto JSON), quando foram usados.
    pub fn acrescentar_a(&self, resposta: &mut Value) {
        let Some(objeto) = resposta.as_object_mut() else {
            return;
        };
        if let Some(c) = &self.cliente {
            objeto.insert("cliente".into(), c.clone());
        }
        if let Some(s) = &self.servico {
            objeto.insert("servico".into(), s.clone());
        }
        if !self.produtos.is_empty() {
            objeto.insert("produtos".into(), Value::Array(self.produtos.clone()));
        }
    }
}

/// O pedido da NFS-e pede cadastro? Tem `cliente`, ou `servico` em texto, ou `servico` com o `codigo` do cadastro.
#[must_use]
pub fn tem_referencia(pedido: &Value) -> bool {
    pedido.as_object().is_some_and(com_referencia)
}

fn com_referencia(raiz: &Map<String, Value>) -> bool {
    let cliente = raiz.get("cliente").is_some_and(|c| !c.is_null());
    let servico = match raiz.get("servico") {
        Some(Value::String(_)) => true,
        Some(Value::Object(o)) => o.contains_key("codigo"),
        _ => false,
    };
    cliente || servico
}

/// O pedido da NF-e ou da NFC-e pede cadastro? Tem `cliente`, ou um item com `produto`.
#[must_use]
pub fn tem_referencia_nfe(pedido: &Value) -> bool {
    pedido.get("cliente").is_some_and(|c| !c.is_null())
        || pedido
            .get("itens")
            .and_then(Value::as_array)
            .is_some_and(|itens| itens.iter().any(com_produto))
}

/// O item pede o cadastro de produtos?
fn com_produto(item: &Value) -> bool {
    item.get("produto").is_some_and(|p| !p.is_null())
}

/// Sem cadastro para a referencia, quem pede nota ouve "nao cadastrado" como recusa do pedido (nao como "rota
/// inexistente").
fn do_pedido(e: Erro) -> Erro {
    match e {
        Erro::NaoEncontrada(m) => Erro::Entrada(m),
        outro => outro,
    }
}

/// O texto de uma referencia: tem de ser texto e nao vazio.
fn referencia(v: &Value, campo: &str) -> Result<String, Erro> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Ok(s.trim().to_string()),
        _ => Err(Erro::Entrada(format!(
            "{campo}: informe em texto o apelido, o documento ou parte do nome do cadastro"
        ))),
    }
}

/// Resolve `cliente` e `servico` do pedido da NFS-e e os poe no pedido (veja o modulo). Pedido sem referencia fica
/// exatamente como esta. Nada e' alterado se alguma referencia falhar.
///
/// # Errors
///
/// [`Erro::Entrada`] se faltar a pasta de notas, se vier `tomador` junto de `cliente`, se a referencia nao for texto, nao
/// estiver cadastrada ou casar com mais de um cadastro (a mensagem lista os candidatos); o arquivo ilegivel.
pub fn resolver_nfse(
    pedido: &mut Value,
    pasta: Option<&Path>,
    emitente: &Emitente,
) -> Result<Usados, Erro> {
    let Some(raiz) = pedido.as_object_mut() else {
        return Ok(Usados::default());
    };
    if raiz.get("cliente").is_some_and(Value::is_null) {
        raiz.remove("cliente");
    }
    if !com_referencia(raiz) {
        return Ok(Usados::default());
    }
    let ref_cliente = raiz
        .get("cliente")
        .map(|v| referencia(v, "cliente"))
        .transpose()?;
    let ref_servico = match raiz.get("servico") {
        Some(Value::String(s)) => Some(referencia(&json!(s), "servico")?),
        Some(Value::Object(o)) => o
            .get("codigo")
            .map(|v| referencia(v, "servico.codigo"))
            .transpose()?,
        _ => None,
    };
    if ref_cliente.is_some() && raiz.get("tomador").is_some_and(|t| !t.is_null()) {
        return Err(Erro::Entrada(
            "use cliente ou tomador, nao os dois: o cliente cadastrado nao se mistura com os dados de outra pessoa".into(),
        ));
    }
    let cadastros = Cadastros::abrir(pasta.ok_or_else(sem_pasta)?)?;
    let cliente = ref_cliente
        .map(|r| cadastros.clientes().resolver(&r).map_err(do_pedido))
        .transpose()?;
    let servico = ref_servico
        .map(|r| cadastros.servicos().resolver(&r).map_err(do_pedido))
        .transpose()?;
    let mut usados = Usados::default();
    if let Some(c) = cliente {
        raiz.remove("cliente");
        raiz.insert("tomador".into(), c.para_tomador());
        usados.cliente = Some(c.mostrar_usado());
    }
    if let Some(s) = servico {
        aplicar_servico(pedido, &s, emitente);
        usados.servico = Some(s.mostrar_usado());
    }
    Ok(usados)
}

/// Completa o pedido da NFS-e com um servico do cadastro: e' a regra que `resolver_nfse` aplica ao `servico` do pedido, e
/// a unica: a descricao e os codigos, o valor padrao, o grupo IBS/CBS e a aliquota do ISSQN, esta so' quando o regime do
/// `emitente` a leva na DPS. O que o pedido traz vale sobre o cadastro. Quem monta o pedido por outro caminho (a janela)
/// chama a mesma regra por [`pedido_do_servico`].
pub fn aplicar_servico(pedido: &mut Value, servico: &Servico, emitente: &Emitente) {
    // a aliquota do cadastro e' um padrao como a do `[emitente]`: depende do regime do prestador, entao o emitente
    // completa o pedido antes (idempotente: o que o pedido traz vale), SEM a aliquota padrao dele, que so' entra no fim: a
    // ordem e' pedido, depois servico cadastrado, depois emitente
    let sem_aliquota = Emitente {
        aliquota_iss: String::new(),
        ..emitente.clone()
    };
    aplicar_emitente(pedido, &sem_aliquota);
    let Some(raiz) = pedido.as_object_mut() else {
        return;
    };
    match raiz.get_mut("servico") {
        Some(Value::Object(o)) => {
            o.remove("codigo");
        }
        _ => {
            raiz.remove("servico");
        }
    }
    servico.completar(raiz);
    if !servico.aliquota.is_empty() {
        // `valores` tem de existir para a regra decidir; a DPS o exige de qualquer jeito
        if raiz.get("valores").is_none_or(Value::is_null) {
            raiz.insert("valores".into(), json!({}));
        }
        completar_aliquota_iss(raiz, &servico.aliquota);
    }
    completar_aliquota_iss(raiz, &emitente.aliquota_iss);
}

/// O pedido da NFS-e que o servico do cadastro produz sobre o que o pedido (`base`) ja traz, para o `emitente` desta
/// configuracao: o mesmo que `resolver_nfse` entrega para `"servico": "<codigo>"`. `base` traz o que quem monta o pedido ja
/// decidiu (por exemplo `valores.municipal.tributacao`, que a regra da aliquota consulta).
#[must_use]
pub fn pedido_do_servico(servico: &Servico, base: &Value, emitente: &Emitente) -> Value {
    let mut pedido = base.clone();
    if !pedido.is_object() {
        pedido = json!({});
    }
    aplicar_servico(&mut pedido, servico, emitente);
    pedido
}

/// Como [`resolver_nfse`] para quem so' confere ou monta a DPS (que nao enviam nada): quando o pedido usa o cadastro,
/// completa tambem com o `[emitente]` e, sem `numero`, com o proximo numero da serie na pasta de notas (so' leitura:
/// nao reserva numero), do mesmo jeito que a emissao faria. Pedido sem referencia fica como esta.
///
/// # Errors
///
/// Os de [`resolver_nfse`] e o de ler o numero da pasta de notas.
pub fn resolver_para_conferir(
    pedido: &mut Value,
    pasta: Option<&Path>,
    emitente: &Emitente,
) -> Result<Usados, Erro> {
    let usados = resolver_nfse(pedido, pasta, emitente)?;
    if usados.vazio() {
        return Ok(usados);
    }
    aplicar_emitente(pedido, emitente);
    if let (Some(raiz), Some(pasta)) = (pedido.as_object(), pasta) {
        if ausente(raiz, "numero") {
            let serie = crate::pedido::serie_do_pedido(pedido);
            let numero = Notas::abrir(pasta)?.proximo_numero(&serie)?;
            pedido["numero"] = json!(numero);
        }
    }
    Ok(usados)
}

/// Resolve `cliente` do pedido da NF-e (`modelo` 55) ou da NFC-e (65) e o poe como `dest`, e o `produto` de cada item,
/// que completa o item ([`super::Produto::completar`]). Pedido sem referencia fica como esta. Nada e' alterado se alguma
/// referencia falhar.
///
/// # Errors
///
/// Como [`resolver_nfse`]; o cliente do exterior, que so' a NFS-e aceita por referencia; e a referencia de produto que
/// falha, com o numero do item.
pub fn resolver_nfe(pedido: &mut Value, pasta: Option<&Path>, modelo: u8) -> Result<Usados, Erro> {
    let Some(raiz) = pedido.as_object_mut() else {
        return Ok(Usados::default());
    };
    if raiz.get("cliente").is_some_and(Value::is_null) {
        raiz.remove("cliente");
    }
    let ref_cliente = raiz
        .get("cliente")
        .map(|v| referencia(v, "cliente"))
        .transpose()?;
    let mut refs_produto = Vec::new();
    if let Some(itens) = raiz.get_mut("itens").and_then(Value::as_array_mut) {
        for (n, item) in itens.iter_mut().enumerate() {
            let Some(objeto) = item.as_object_mut() else {
                continue;
            };
            if objeto.get("produto").is_some_and(Value::is_null) {
                objeto.remove("produto");
            }
            if let Some(v) = objeto.get("produto") {
                refs_produto.push((n, referencia(v, &format!("itens[{}].produto", n + 1))?));
            }
        }
    }
    if ref_cliente.is_none() && refs_produto.is_empty() {
        return Ok(Usados::default());
    }
    if ref_cliente.is_some() && raiz.get("dest").is_some_and(|d| !d.is_null()) {
        return Err(Erro::Entrada(
            "use cliente ou dest, nao os dois: o cliente cadastrado nao se mistura com os dados de outra pessoa".into(),
        ));
    }
    let cadastros = Cadastros::abrir(pasta.ok_or_else(sem_pasta)?)?;
    let dest = match &ref_cliente {
        None => None,
        Some(r) => {
            let cliente = cadastros.clientes().resolver(r).map_err(do_pedido)?;
            let dest = cliente.para_dest(modelo).map_err(Erro::Entrada)?;
            Some((cliente.mostrar_usado(), dest))
        }
    };
    let mut produtos = Vec::new();
    if !refs_produto.is_empty() {
        let lista = cadastros.produtos().listar("")?;
        for (n, r) in &refs_produto {
            let p = resolver_em(&lista, r).map_err(|e| match do_pedido(e) {
                Erro::Entrada(m) => Erro::Entrada(format!("itens[{}].produto: {m}", n + 1)),
                outro => outro,
            })?;
            produtos.push((*n, p.clone()));
        }
    }
    let mut usados = Usados::default();
    if let Some((usado, dest)) = dest {
        raiz.remove("cliente");
        raiz.insert("dest".into(), dest);
        usados.cliente = Some(usado);
    }
    if let Some(itens) = raiz.get_mut("itens").and_then(Value::as_array_mut) {
        for (n, p) in produtos {
            if let Some(item) = itens.get_mut(n).and_then(Value::as_object_mut) {
                item.remove("produto");
                p.completar(item);
                let mut usado = p.mostrar_usado();
                usado["item"] = json!(n + 1);
                usados.produtos.push(usado);
            }
        }
    }
    Ok(usados)
}
