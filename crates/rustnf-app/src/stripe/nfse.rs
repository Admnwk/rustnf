// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A sessao paga do Checkout vira o pedido de uma NFS-e (o mesmo JSON de `rustnf emitir` e de `POST /emitir`).
//!
//! * **Tomador:** o CPF/CNPJ do campo do Checkout [`CAMPO_DOCUMENTO`] (texto ou numerico), conferido pelo digito; na
//!   falta, os `customer_details.tax_ids` `br_cpf`/`br_cnpj`. O nome do `customer_details` (o da empresa para o CNPJ, o da
//!   pessoa para o CPF); o e-mail so' se cabe na DPS (ate' 80 caracteres, com `@`).
//! * **Servico:** o codigo do cadastro de servicos no metadata [`METADATA_SERVICO`] do preco, ou do produto (expandido);
//!   na falta, o [`Regras::servico_padrao`]. Uma NFS-e leva um servico: codigos diferentes na compra ficam para a pessoa.
//! * **Valor:** o que o cliente pagou (`amount_total`, centavos, depois do cupom). A taxa do Stripe nao entra.
//! * **O resto** (o percentual do Simples, informacoes complementares) vem de [`Regras::base`]; o `[emitente]` e o
//!   numero da DPS, do fluxo de sempre.
//!
//! O programa nunca adivinha: dado que falta ou nao confere vira [`Decisao::Faltou`], com todos os motivos de uma vez,
//! e a pessoa emite pela tela. O pagamento de TESTE do Stripe nunca vira nota com o emitente em producao.

use std::collections::BTreeSet;

use rustnf::chave_dfe::{cnpj_valido, cpf_valido};
use serde_json::{json, Map, Value};

use crate::cadastros::mascarar;

/// A `key` do campo do Checkout com o CPF/CNPJ (o Stripe so' aceita `key` alfanumerica).
pub const CAMPO_DOCUMENTO: &str = "cpfcnpj";
/// A chave do metadata (do preco ou do produto, no Stripe) com o codigo do cadastro de servicos.
pub const METADATA_SERVICO: &str = "rustnf_servico";
/// O comeco da chave de idempotencia; o resto e' o id da sessao (`cs_...`).
pub const PREFIXO_CHAVE: &str = "stripe-";
/// O maior e-mail que a DPS leva (`toma/email`).
const EMAIL_MAX: usize = 80;
/// O que vem do pagamento e por isso nao cabe na [`Regras::base`].
const SO_DO_PAGAMENTO: [&str; 5] = ["tomador", "cliente", "servico", "numero", "serie"];

/// Como a sessao vira pedido.
#[derive(Debug, Clone, PartialEq)]
pub struct Regras {
    /// O emitente emite em producao? Pagamento de teste com producao e' ignorado; pagamento real com homologacao fica
    /// para a pessoa.
    pub producao: bool,
    /// A `key` do campo do Checkout com o CPF/CNPJ.
    pub campo_documento: String,
    /// O codigo do cadastro de servicos quando o Stripe nao diz (quem vende um servico so').
    pub servico_padrao: Option<String>,
    /// O que todo pedido leva alem do pagamento, por exemplo `{"valores": {"total": {"percentual_sn": "4.50"}}}`.
    /// Nunca o tomador, o cliente, o servico, o valor do servico, o numero ou a serie.
    pub base: Value,
}

impl Regras {
    /// As regras padrao: campo [`CAMPO_DOCUMENTO`], sem servico padrao, base vazia.
    #[must_use]
    pub fn nova(producao: bool) -> Self {
        Self {
            producao,
            campo_documento: CAMPO_DOCUMENTO.to_string(),
            servico_padrao: None,
            base: Value::Object(Map::new()),
        }
    }

    /// Confere a [`Regras::base`].
    ///
    /// # Errors
    ///
    /// O texto do problema, comecando por `[stripe]`: a base nao e' uma tabela, ou traz o que vem do pagamento.
    pub fn conferir(&self) -> Result<(), String> {
        let Some(base) = self.base.as_object() else {
            return Err("[stripe] base: precisa ser uma tabela".into());
        };
        if let Some(k) = SO_DO_PAGAMENTO.iter().find(|k| base.contains_key(**k)) {
            return Err(format!(
                "[stripe] base: `{k}` vem do pagamento, nao da configuracao"
            ));
        }
        match base.get("valores") {
            None => Ok(()),
            Some(Value::Object(v)) if v.contains_key("servico") => Err(
                "[stripe] base: `valores.servico` e' o valor pago, nao vem da configuracao".into(),
            ),
            Some(Value::Object(_)) => Ok(()),
            Some(_) => Err("[stripe] base: `valores` precisa ser uma tabela".into()),
        }
    }
}

/// O que fazer com a sessao.
#[derive(Debug, Clone, PartialEq)]
pub enum Decisao {
    /// O pedido da NFS-e, com a chave de idempotencia da sessao.
    Emitir {
        /// `stripe-<id da sessao>`.
        chave: String,
        /// O pedido (o mesmo JSON de `POST /emitir`).
        pedido: Value,
    },
    /// Venda paga, mas a nota nao sai sozinha: a pessoa emite pela tela. Os motivos nunca levam o documento inteiro.
    Faltou {
        /// `stripe-<id da sessao>`.
        chave: String,
        /// Tudo o que faltou, de uma vez.
        motivos: Vec<String>,
    },
    /// Nao e' venda que pede nota (ou e' pagamento de teste com o emitente em producao).
    Ignorar {
        /// Por que.
        motivo: String,
    },
}

/// Monta o pedido da NFS-e da sessao do Checkout buscada com `expand[]=line_items.data.price.product`.
#[must_use]
pub fn pedido(s: &Value, r: &Regras) -> Decisao {
    let ignorar = |motivo: &str| Decisao::Ignorar {
        motivo: motivo.to_string(),
    };
    if s.get("object").and_then(Value::as_str) != Some("checkout.session") {
        return ignorar("nao e' uma sessao do Checkout");
    }
    let Some(id) = s.get("id").and_then(Value::as_str).filter(|i| id_valido(i)) else {
        return ignorar("sessao do Checkout sem id valido");
    };
    if s.get("mode").and_then(Value::as_str) != Some("payment") {
        return ignorar("so' a venda avulsa do Checkout (mode payment) gera nota nesta versao");
    }
    if s.get("payment_status").and_then(Value::as_str) != Some("paid") {
        return ignorar("sessao ainda nao paga");
    }
    let real = s.get("livemode").and_then(Value::as_bool) == Some(true);
    if !real && r.producao {
        return ignorar("pagamento de teste do Stripe com o emitente em producao: nenhuma nota");
    }
    let chave = format!("{PREFIXO_CHAVE}{id}");
    let mut motivos = Vec::new();
    if real && !r.producao {
        motivos.push(
            "pagamento real com o emitente em homologacao: emita a nota de producao pela tela"
                .to_string(),
        );
    }
    if let Err(m) = r.conferir() {
        motivos.push(m);
    }
    let valor = valor_pago(s, &mut motivos);
    let servico = servico(s, r, &mut motivos);
    let tomador = tomador(s, r, &mut motivos);
    match (valor, servico, tomador) {
        (Some(valor), Some(servico), Some(tomador)) if motivos.is_empty() => {
            let mut pedido = r.base.clone();
            if let Some(p) = pedido.as_object_mut() {
                p.insert("servico".into(), Value::String(servico));
                p.insert("tomador".into(), Value::Object(tomador));
                let valores = p.entry("valores").or_insert_with(|| json!({}));
                if let Some(v) = valores.as_object_mut() {
                    v.insert("servico".into(), Value::String(valor));
                }
            }
            Decisao::Emitir { chave, pedido }
        }
        _ => Decisao::Faltou { chave, motivos },
    }
}

/// O id da sessao como o Stripe o forma (`cs_test_...`): so' letras, digitos e `_`; cabe na chave de idempotencia.
fn id_valido(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// O total pago em reais (`"150.00"`), ou o motivo de nao servir para a NFS-e.
fn valor_pago(s: &Value, motivos: &mut Vec<String>) -> Option<String> {
    let moeda = s
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or("ausente");
    if moeda != "brl" {
        motivos.push(format!(
            "moeda {moeda}: a nota e' em reais; emita pela tela com o valor convertido"
        ));
    }
    let total = |campo: &str| {
        s.pointer(&format!("/total_details/{campo}"))
            .and_then(Value::as_i64)
    };
    if total("amount_shipping").is_some_and(|c| c > 0) {
        motivos.push("a compra tem frete: a NFS-e nao leva frete; emita pela tela".into());
    }
    if total("amount_tax").is_some_and(|c| c > 0) {
        motivos.push(
            "a compra tem imposto calculado pelo Stripe: confira o valor e emita pela tela".into(),
        );
    }
    if s.pointer("/line_items/has_more").and_then(Value::as_bool) == Some(true) {
        motivos.push("a lista de itens da compra veio incompleta (mais de uma pagina)".into());
    }
    match s.get("amount_total").and_then(Value::as_i64) {
        Some(c) if c > 0 => Some(em_reais(c)),
        _ => {
            motivos.push("valor pago zero ou ausente na sessao".into());
            None
        }
    }
}

/// O total pago em reais (`"150.00"`) quando a sessao e' em reais e o total e' maior que zero; para mostrar a
/// pendencia a pessoa.
#[must_use]
pub fn reais(s: &Value) -> Option<String> {
    if s.get("currency").and_then(Value::as_str) != Some("brl") {
        return None;
    }
    s.get("amount_total")
        .and_then(Value::as_i64)
        .filter(|c| *c > 0)
        .map(em_reais)
}

/// Centavos positivos em reais, com ponto e duas casas.
fn em_reais(c: i64) -> String {
    format!("{}.{:02}", c / 100, c % 100)
}

/// O codigo do cadastro de servicos, igual em todos os itens.
fn servico(s: &Value, r: &Regras, motivos: &mut Vec<String>) -> Option<String> {
    let itens = s
        .pointer("/line_items/data")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    if itens.is_empty() {
        motivos.push("a sessao veio sem os itens (busque com expand line_items)".into());
        return None;
    }
    let mut codigos = BTreeSet::new();
    let mut sem_codigo = false;
    for item in itens {
        let do_metadata = |caminho: &str| {
            item.pointer(caminho)
                .and_then(|m| m.get(METADATA_SERVICO))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .map(str::to_string)
        };
        let codigo = do_metadata("/price/metadata")
            .or_else(|| do_metadata("/price/product/metadata"))
            .or_else(|| r.servico_padrao.clone().filter(|c| !c.trim().is_empty()));
        match codigo {
            Some(c) => {
                codigos.insert(c);
            }
            None => sem_codigo = true,
        }
    }
    if sem_codigo {
        motivos.push(format!(
            "item sem o servico: ponha `{METADATA_SERVICO}` (o codigo do cadastro de servicos) no metadata do preco ou \
             do produto no Stripe, ou `servico_padrao` em [stripe]"
        ));
        return None;
    }
    if codigos.len() > 1 {
        let lista: Vec<&str> = codigos.iter().map(String::as_str).collect();
        motivos.push(format!(
            "servicos diferentes na compra ({}): uma NFS-e leva um servico; emita pela tela",
            lista.join(", ")
        ));
        return None;
    }
    codigos.into_iter().next()
}

/// O tomador: documento conferido, nome e, se cabe, e-mail.
fn tomador(s: &Value, r: &Regras, motivos: &mut Vec<String>) -> Option<Map<String, Value>> {
    let dados = s.get("customer_details").unwrap_or(&Value::Null);
    let documento = documento(s, dados, r, motivos);
    let cnpj = documento.as_ref().is_some_and(|d| d.len() == 14);
    let ordem: [&str; 3] = if cnpj {
        ["business_name", "name", "individual_name"]
    } else {
        ["individual_name", "name", "business_name"]
    };
    let nome = ordem.iter().find_map(|c| {
        dados
            .get(*c)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|n| !n.is_empty())
    });
    if nome.is_none() {
        motivos.push(
            "o pagamento nao trouxe o nome do comprador: ligue no Checkout a coleta do endereco de cobranca".into(),
        );
    }
    let (documento, nome) = (documento?, nome?);
    let mut t = Map::new();
    t.insert("nome".into(), Value::String(nome.to_string()));
    t.insert("documento".into(), Value::String(documento));
    if let Some(e) = dados
        .get("email")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|e| e.contains('@') && e.chars().count() <= EMAIL_MAX)
    {
        t.insert("email".into(), Value::String(e.to_string()));
    }
    Some(t)
}

/// O CPF/CNPJ do campo do Checkout ou, na falta, dos `tax_ids` brasileiros; so' com o digito conferido.
fn documento(s: &Value, dados: &Value, r: &Regras, motivos: &mut Vec<String>) -> Option<String> {
    let do_campo = s
        .get("custom_fields")
        .and_then(Value::as_array)
        .and_then(|cs| {
            cs.iter()
                .find(|c| c.get("key").and_then(Value::as_str) == Some(r.campo_documento.as_str()))
        })
        .and_then(|c| {
            ["/text/value", "/numeric/value"]
                .iter()
                .find_map(|p| c.pointer(p).and_then(Value::as_str))
        })
        .filter(|v| !v.trim().is_empty());
    let do_stripe = || {
        dados
            .get("tax_ids")
            .and_then(Value::as_array)
            .and_then(|ids| {
                ids.iter()
                    .filter(|i| {
                        matches!(
                            i.get("type").and_then(Value::as_str),
                            Some("br_cpf" | "br_cnpj")
                        )
                    })
                    .find_map(|i| i.get("value").and_then(Value::as_str))
            })
    };
    let Some(bruto) = do_campo.or_else(do_stripe) else {
        motivos.push(format!(
            "o pagamento nao trouxe CPF/CNPJ: crie no Checkout o campo `{}` (custom_fields, obrigatorio)",
            r.campo_documento
        ));
        return None;
    };
    let d: String = bruto
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let confere = match d.len() {
        11 => cpf_valido(&d),
        14 => cnpj_valido(&d),
        _ => false,
    };
    if confere {
        Some(d)
    } else {
        motivos.push(format!(
            "o CPF/CNPJ do pagamento nao confere ({}): emita pela tela com o documento certo",
            mascarar(&d)
        ));
        None
    }
}
