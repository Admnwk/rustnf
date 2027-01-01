// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Do cadastro para a nota e da nota para o cadastro. Escolher um cliente ou um servico na Nova nota (e na Nova NF-e)
//! preenche os campos da tela PELA MESMA conversao que o pedido por referencia usa (`Cliente::para_tomador`,
//! `Cliente::para_dest`, `referencias::pedido_do_servico`): aqui so' se leva o JSON que a aplicacao devolve para o campo da
//! tela. Nenhuma regra do cadastro e' reescrita. "Guardar como cliente" faz o caminho de volta, ate o formulario.

use rustnf_app::cadastros::referencias::pedido_do_servico;
use rustnf_app::cadastros::{Cliente, Servico};
use rustnf_app::config::Emitente;
use serde_json::{json, Value};

use super::cadastro_form::{
    apelido_sugerido, CampoCliente, CampoServico, FormCliente, FormServico,
};
use super::mascara::{arrumar_dinheiro, decimal_para_dinheiro, dinheiro_para_decimal};
use super::nfe_campos::CampoNova;
use super::nfe_fiscal::Contribuinte;
use super::nfe_nova::DadosNfe;
use super::nota::{CampoNota, DadosNota};

/// Os campos da Nova nota que descrevem o tomador e o endereco dele: o que "Escolher cliente" troca por inteiro.
pub const CAMPOS_DO_TOMADOR: [CampoNota; 11] = [
    CampoNota::TomadorDocumento,
    CampoNota::TomadorNome,
    CampoNota::TomadorIm,
    CampoNota::TomadorEmail,
    CampoNota::TomadorFone,
    CampoNota::EnderecoCep,
    CampoNota::EnderecoLogradouro,
    CampoNota::EnderecoNumero,
    CampoNota::EnderecoComplemento,
    CampoNota::EnderecoBairro,
    CampoNota::EnderecoMunicipio,
];

/// Os campos da Nova nota que dizem QUAL e' o servico: o que "Escolher servico" troca por inteiro. O valor e a aliquota
/// ficam de fora: so' entram quando estao vazios.
pub const CAMPOS_DO_SERVICO: [CampoNota; 6] = [
    CampoNota::Descricao,
    CampoNota::Ctribnac,
    CampoNota::Nbs,
    CampoNota::CtribMun,
    CampoNota::CindOp,
    CampoNota::ClassTrib,
];

fn texto<'a>(v: &'a Value, chave: &str) -> &'a str {
    v.get(chave).and_then(Value::as_str).unwrap_or("")
}

// ------------------------------------------------------------------------------------------------- cliente na NFS-e

/// A frase de quem tenta pôr um cliente do exterior onde so' cabe cliente do Brasil.
fn recusa_do_exterior(c: &Cliente, onde: &str) -> String {
    format!(
        "O cliente '{}' é do exterior, e {onde} só aceita cliente do Brasil. Para este cliente, peça a nota ao assistente (ele aceita cliente do exterior pelo cadastro na NFS-e).",
        c.apelido
    )
}

/// Poe o cliente do cadastro nos campos do tomador e do endereco: o tomador vira o do cliente, por inteiro (o campo que o
/// cadastro nao tem fica vazio, para nao misturar duas pessoas). Devolve os campos que mudaram de lugar.
///
/// # Errors
///
/// A frase da recusa: o cliente do exterior nao cabe na Nova nota, que nao tem NIF nem endereco de fora.
pub fn cliente_para_nota(c: &Cliente, d: &mut DadosNota) -> Result<Vec<CampoNota>, String> {
    let t = c.para_tomador();
    if c.e_do_exterior() || t.get("nif").is_some() || t.get("sem_nif").is_some() {
        return Err(recusa_do_exterior(c, "a Nova nota"));
    }
    let ender = t.get("endereco").cloned().unwrap_or_else(|| json!({}));
    for campo in CAMPOS_DO_TOMADOR {
        d.definir(campo, "");
    }
    d.sem_tomador = false;
    for (campo, valor) in [
        (CampoNota::TomadorDocumento, texto(&t, "documento")),
        (CampoNota::TomadorNome, texto(&t, "nome")),
        (CampoNota::TomadorIm, texto(&t, "im")),
        (CampoNota::TomadorEmail, texto(&t, "email")),
        (CampoNota::TomadorFone, texto(&t, "fone")),
        (CampoNota::EnderecoCep, texto(&ender, "cep")),
        (CampoNota::EnderecoLogradouro, texto(&ender, "logradouro")),
        (CampoNota::EnderecoNumero, texto(&ender, "numero")),
        (CampoNota::EnderecoComplemento, texto(&ender, "complemento")),
        (CampoNota::EnderecoBairro, texto(&ender, "bairro")),
        (CampoNota::EnderecoMunicipio, texto(&ender, "cmun")),
    ] {
        d.definir(campo, valor);
    }
    Ok(CAMPOS_DO_TOMADOR.to_vec())
}

/// Os campos do tomador, no texto da tela.
fn do_tomador(d: &DadosNota) -> Vec<String> {
    CAMPOS_DO_TOMADOR.iter().map(|c| d.texto(*c)).collect()
}

/// "Escolher cliente" trocaria algo que a pessoa ja digitou? Verdade quando o tomador tem algum campo preenchido e o
/// cliente do cadastro o mudaria. Nota sem tomador, ou formulario do tomador vazio, ou o mesmo cliente: nao pergunta.
#[must_use]
pub fn troca_o_tomador_digitado(c: &Cliente, d: &DadosNota) -> bool {
    if d.sem_tomador {
        return false;
    }
    let antes = do_tomador(d);
    if antes.iter().all(|t| t.trim().is_empty()) {
        return false;
    }
    let mut depois = d.clone();
    if cliente_para_nota(c, &mut depois).is_err() {
        return false;
    }
    do_tomador(&depois) != antes
}

// ------------------------------------------------------------------------------------------------- servico na NFS-e

/// O que "Escolher servico" fez na nota.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServicoAplicado {
    /// Os campos que a escolha mexeu (a tela os poe de volta nos campos).
    pub campos: Vec<CampoNota>,
    /// O que do cadastro nao coube na nota, em palavras.
    pub avisos: Vec<String>,
}

/// O que ja decidiu quem monta a nota, no formato do pedido: a tributacao, a retencao e, se digitados, o valor e a
/// aliquota (o que o pedido traz vale sobre o cadastro).
fn base_do_pedido(d: &DadosNota) -> Value {
    let mut municipal = json!({"tributacao": d.tributacao, "retencao": d.retencao});
    let aliquota = d.aliquota_iss.trim().replace(',', ".");
    if !aliquota.is_empty() {
        municipal["aliquota"] = json!(aliquota);
    }
    let mut valores = json!({"municipal": municipal});
    if let Some(v) = dinheiro_para_decimal(&d.valor_servico) {
        valores["servico"] = json!(v);
    }
    json!({"valores": valores})
}

/// O pedido que o servico cadastrado produz sobre o que a nota ja tem: o MESMO que o pedido por referencia entrega.
fn pedido_do_cadastro(s: &Servico, d: &DadosNota, emitente: &Emitente) -> Value {
    pedido_do_servico(s, &base_do_pedido(d), emitente)
}

/// Poe o servico do cadastro nos campos da nota: troca por inteiro os campos que dizem qual e' o servico
/// ([`CAMPOS_DO_SERVICO`]) e completa, so' se estiverem vazios, o valor e a aliquota do ISS (esta so' quando o regime do
/// emitente a leva na nota, pela regra da aplicacao).
pub fn servico_para_nota(s: &Servico, d: &mut DadosNota, emitente: &Emitente) -> ServicoAplicado {
    let p = pedido_do_cadastro(s, d, emitente);
    let mut feito = ServicoAplicado::default();
    for campo in CAMPOS_DO_SERVICO {
        d.definir(campo, "");
    }
    let serv = p.get("servico").cloned().unwrap_or_else(|| json!({}));
    let ibs = p.get("ibscbs").cloned().unwrap_or_else(|| json!({}));
    for (campo, valor) in [
        (CampoNota::Descricao, texto(&serv, "descricao")),
        (CampoNota::Ctribnac, texto(&serv, "ctribnac")),
        (CampoNota::Nbs, texto(&serv, "cnbs")),
        (CampoNota::CindOp, texto(&ibs, "cind_op")),
        (CampoNota::ClassTrib, texto(&ibs, "cclass_trib")),
    ] {
        d.definir(campo, valor);
        feito.campos.push(campo);
    }
    // o codigo municipal da nota tem 3 digitos; o do cadastro pode ser maior: nao se corta calado
    let municipal = texto(&serv, "ctribmun");
    if !municipal.is_empty() {
        if municipal.chars().all(|c| c.is_ascii_digit()) && municipal.len() <= 3 {
            d.definir(CampoNota::CtribMun, municipal);
        } else {
            feito.avisos.push(format!(
                "O código de tributação municipal do cadastro ('{municipal}') não cabe na nota (3 dígitos) e não foi preenchido."
            ));
        }
    }
    feito.campos.push(CampoNota::CtribMun);
    if !texto(&ibs, "cind_op").is_empty() || !texto(&ibs, "cclass_trib").is_empty() {
        d.ibscbs_ativo = true;
    }
    if d.valor_servico.trim().is_empty() {
        if let Some(v) = p.pointer("/valores/servico").and_then(Value::as_str) {
            d.definir(
                CampoNota::ValorServico,
                &arrumar_dinheiro(&decimal_para_dinheiro(v)),
            );
            feito.campos.push(CampoNota::ValorServico);
        }
    }
    if d.aliquota_iss.trim().is_empty() {
        if let Some(a) = p
            .pointer("/valores/municipal/aliquota")
            .and_then(Value::as_str)
        {
            d.definir(CampoNota::AliquotaIss, &a.replace('.', ","));
            feito.campos.push(CampoNota::AliquotaIss);
        }
    }
    feito
}

/// Os campos que dizem qual e' o servico, no texto da tela.
fn do_servico(d: &DadosNota) -> Vec<String> {
    CAMPOS_DO_SERVICO.iter().map(|c| d.texto(*c)).collect()
}

/// "Escolher servico" trocaria algo que a pessoa ja digitou?
#[must_use]
pub fn troca_o_servico_digitado(s: &Servico, d: &DadosNota, emitente: &Emitente) -> bool {
    let antes = do_servico(d);
    if antes.iter().all(|t| t.trim().is_empty()) {
        return false;
    }
    let mut depois = d.clone();
    servico_para_nota(s, &mut depois, emitente);
    do_servico(&depois) != antes
}

// ------------------------------------------------------------------------------------------------- cliente na NF-e

/// Os campos da Nova NF-e que descrevem o cliente.
pub const CAMPOS_DO_CLIENTE_NFE: [CampoNova; 10] = [
    CampoNova::Documento,
    CampoNova::Nome,
    CampoNova::Ie,
    CampoNova::Email,
    CampoNova::Cep,
    CampoNova::Logradouro,
    CampoNova::Numero,
    CampoNova::Complemento,
    CampoNova::Bairro,
    CampoNova::CodMunicipio,
];

/// Poe o cliente do cadastro nos campos do cliente da NF-e, pela conversao do pedido por referencia
/// (`Cliente::para_dest(55)`). O indicador da inscricao estadual do cadastro vira a escolha de contribuinte da tela.
///
/// # Errors
///
/// A frase da recusa da conversao (cliente do exterior), sem preencher nada.
pub fn cliente_para_nfe(c: &Cliente, d: &mut DadosNfe) -> Result<Vec<CampoNova>, String> {
    let dest = c.para_dest(55).map_err(|m| {
        if c.e_do_exterior() {
            recusa_do_exterior(c, "a Nova NF-e")
        } else {
            m
        }
    })?;
    let ender = dest.get("endereco").cloned().unwrap_or_else(|| json!({}));
    for campo in CAMPOS_DO_CLIENTE_NFE {
        campo.definir(d, "");
    }
    d.exterior = false;
    for (campo, valor) in [
        (CampoNova::Documento, texto(&dest, "documento")),
        (CampoNova::Nome, texto(&dest, "nome")),
        (CampoNova::Ie, texto(&dest, "ie")),
        (CampoNova::Email, texto(&dest, "email")),
        (CampoNova::Cep, texto(&ender, "cep")),
        (CampoNova::Logradouro, texto(&ender, "logradouro")),
        (CampoNova::Numero, texto(&ender, "numero")),
        (CampoNova::Complemento, texto(&ender, "complemento")),
        (CampoNova::Bairro, texto(&ender, "bairro")),
        (CampoNova::CodMunicipio, texto(&ender, "cod_municipio")),
    ] {
        campo.definir(d, valor);
    }
    d.contribuinte = match dest.get("ind_ie_dest").and_then(Value::as_u64) {
        Some(1) => Some(Contribuinte::ComIe),
        Some(2) => Some(Contribuinte::Isento),
        Some(9) => Some(Contribuinte::Nao),
        _ => None,
    };
    Ok(CAMPOS_DO_CLIENTE_NFE.to_vec())
}

/// Os campos do cliente da NF-e, no texto da tela, com a escolha de contribuinte.
fn do_cliente_nfe(d: &DadosNfe) -> (Vec<String>, Option<Contribuinte>) {
    (
        CAMPOS_DO_CLIENTE_NFE.iter().map(|c| c.texto(d)).collect(),
        d.contribuinte,
    )
}

/// "Escolher cliente" na NF-e trocaria algo que a pessoa ja digitou?
#[must_use]
pub fn troca_o_cliente_digitado(c: &Cliente, d: &DadosNfe) -> bool {
    let (antes, contribuinte) = do_cliente_nfe(d);
    if antes.iter().all(|t| t.trim().is_empty()) && contribuinte.is_none() {
        return false;
    }
    let mut depois = d.clone();
    if cliente_para_nfe(c, &mut depois).is_err() {
        return false;
    }
    do_cliente_nfe(&depois) != (antes, contribuinte)
}

// ------------------------------------------------------------------------------------------ da nota para o cadastro

/// O formulario de cliente com o que esta no tomador da nota (o apelido e' sugerido pelo nome; nada e' gravado).
#[must_use]
pub fn cliente_da_nota(d: &DadosNota) -> FormCliente {
    let mut f = FormCliente::novo();
    for (campo, valor) in [
        (CampoCliente::Documento, d.tomador_documento.as_str()),
        (CampoCliente::Nome, d.tomador_nome.as_str()),
        (CampoCliente::InscricaoMunicipal, d.tomador_im.as_str()),
        (CampoCliente::Email, d.tomador_email.as_str()),
        (CampoCliente::Telefone, d.tomador_fone.as_str()),
        (CampoCliente::Cep, d.end_cep.as_str()),
        (CampoCliente::Logradouro, d.end_logradouro.as_str()),
        (CampoCliente::Numero, d.end_numero.as_str()),
        (CampoCliente::Complemento, d.end_complemento.as_str()),
        (CampoCliente::Bairro, d.end_bairro.as_str()),
        (CampoCliente::Municipio, d.end_municipio.as_str()),
    ] {
        f.definir(campo, valor);
    }
    f.definir(CampoCliente::Apelido, &apelido_sugerido(&d.tomador_nome));
    f
}

/// O formulario de servico com o que esta nos campos do servico da nota (o codigo e' sugerido pela descricao).
#[must_use]
pub fn servico_da_nota(d: &DadosNota) -> FormServico {
    let mut f = FormServico::novo();
    let descricao: String = d.descricao.split_whitespace().collect::<Vec<_>>().join(" ");
    for (campo, valor) in [
        (CampoServico::Descricao, descricao.as_str()),
        (CampoServico::Ctribnac, d.ctribnac.as_str()),
        (CampoServico::Nbs, d.nbs.as_str()),
        (CampoServico::CtribMun, d.ctribmun.as_str()),
        (CampoServico::Aliquota, d.aliquota_iss.as_str()),
        (CampoServico::Valor, d.valor_servico.as_str()),
    ] {
        f.definir(campo, valor);
    }
    if d.ibscbs_ativo {
        f.definir(CampoServico::CindOp, &d.cind_op);
        f.definir(CampoServico::ClassTrib, &d.cclass_trib);
    }
    f.definir(CampoServico::Codigo, &apelido_sugerido(&descricao));
    f
}

/// O formulario de cliente com o que esta no cliente da NF-e.
#[must_use]
pub fn cliente_da_nfe(d: &DadosNfe) -> FormCliente {
    let mut f = FormCliente::novo();
    for (campo, valor) in [
        (CampoCliente::Documento, d.documento.as_str()),
        (CampoCliente::Nome, d.nome.as_str()),
        (CampoCliente::InscricaoEstadual, d.ie.as_str()),
        (CampoCliente::Email, d.email.as_str()),
        (CampoCliente::Cep, d.cep.as_str()),
        (CampoCliente::Logradouro, d.logradouro.as_str()),
        (CampoCliente::Numero, d.numero.as_str()),
        (CampoCliente::Complemento, d.complemento.as_str()),
        (CampoCliente::Bairro, d.bairro.as_str()),
        (CampoCliente::Municipio, d.cod_municipio.as_str()),
    ] {
        f.definir(campo, valor);
    }
    f.indicador_ie = d.contribuinte.map(Contribuinte::ind_ie_dest);
    f.definir(CampoCliente::Apelido, &apelido_sugerido(&d.nome));
    f
}

#[cfg(test)]
#[path = "cadastro_escolha_testes.rs"]
mod testes;
