// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O erro do cadastro (da gravacao ou da conferencia) como a tela o mostra: o campo da tela que o erro nomeia e a frase,
//! em palavras (com acento, sem nome tecnico de campo). O erro DELE, da aplicacao, e' o que vale: aqui so' se escolhe onde
//! ele aparece e como se escreve.

use super::cadastro_form::{CampoCliente, CampoServico};

/// A mensagem de um campo, ja em palavras, e a quem ela se refere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroDeCampo<C> {
    /// O campo da tela; `None` = nao e' de um campo (a tela mostra no topo do formulario).
    pub campo: Option<C>,
    /// A frase.
    pub texto: String,
}

/// Troca, no texto de um erro da aplicacao, o que e' nome de campo ou vocabulario sem acento por palavras de quem usa.
const PALAVRAS: &[(&str, &str)] = &[
    (
        "o nif ou o sem_nif (um deles)",
        "o NIF ou o motivo de não ter NIF (um deles)",
    ),
    ("sem_nif", "o motivo de não ter NIF"),
    ("inscricao_estadual", "inscrição estadual"),
    ("inscricao_municipal", "inscrição municipal"),
    ("indicador_ie", "indicador"),
    ("ibscbs.cind_op", "indicador da operação"),
    ("ibscbs.cclass_trib", "classificação tributária"),
    ("ibscbs.cst", "classificação tributária"),
    (
        "seletivo.cclass_trib_is_reg",
        "a situação sem a suspensão do Imposto Seletivo",
    ),
    ("seletivo.cclass_trib_is", "a situação do Imposto Seletivo"),
    ("seletivo.p_alcool", "o teor alcoólico"),
    ("seletivo.p_is", "a alíquota do Imposto Seletivo"),
    ("seletivo.litros_alcool", "os litros de álcool"),
    ("so' ", "só "),
    ("e' ", "é "),
    ("nao ", "não "),
    ("digitos", "dígitos"),
    ("digito", "dígito"),
    ("obrigatorio", "obrigatório"),
    ("obrigatoria", "obrigatória"),
    ("numero", "número"),
    ("valido", "válido"),
    (" ate ", " até "),
    ("codigo", "código"),
    ("tributacao", "tributação"),
    ("maximo", "máximo"),
    ("maiusculas", "maiúsculas"),
    ("aliquota", "alíquota"),
    ("descricao", "descrição"),
    ("endereco", "endereço"),
    ("municipio", "município"),
    ("inscricao", "inscrição"),
    ("o ISSQN vai", "o ISS vai"),
    ("ilegivel", "ilegível"),
    ("possivel", "possível"),
    ("copia", "cópia"),
    ("esta ", "está "),
    ("ja ", "já "),
];

/// A mensagem da aplicacao em palavras: com acento, sem nome de campo tecnico e com a primeira letra maiuscula.
fn em_palavras(texto: &str) -> String {
    let mut t = format!(" {texto}");
    for (de, para) in PALAVRAS {
        t = t.replace(de, para);
    }
    let t = t.trim().to_string();
    let mut letras = t.chars();
    match letras.next() {
        Some(p) => p.to_uppercase().chain(letras).collect(),
        None => String::new(),
    }
}

/// Separa o erro da aplicacao em (nome do campo que ele cita, o resto): `cliente nao gravado, documento: o digito
/// verificador nao confere` vira (`documento`, `o digito verificador nao confere`).
fn separar(erro: &str) -> (Option<String>, String) {
    let sem_prefixo = erro
        .split_once(" nao gravado, ")
        .map_or(erro, |(_, resto)| resto);
    if let Some((campo, resto)) = sem_prefixo.split_once(": ") {
        if campo == "cadastros" {
            return (None, resto.to_string());
        }
        let nome_de_campo = !campo.is_empty()
            && campo
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '_' || c == '.');
        if nome_de_campo {
            return (Some(campo.to_string()), resto.to_string());
        }
    }
    (None, sem_prefixo.to_string())
}

/// O erro do cadastro de cliente (da gravacao ou da conferencia) como a tela o mostra: o campo e a frase.
#[must_use]
pub fn erro_do_cliente(erro: &str) -> ErroDeCampo<CampoCliente> {
    if erro.starts_with("ja existe um cliente com o apelido") {
        let apelido = erro.split('\'').nth(1).unwrap_or("").to_string();
        return ErroDeCampo {
            campo: Some(CampoCliente::Apelido),
            texto: format!(
                "Já existe um cliente com o apelido '{apelido}' (maiúsculas e acentos não contam). Escolha outro apelido, ou edite o cadastro que já existe."
            ),
        };
    }
    if erro.starts_with("nao ha cliente com o apelido") {
        return ErroDeCampo {
            campo: None,
            texto: "Este cliente não está mais no cadastro: alguém pode tê-lo apagado. A lista foi lida de novo.".into(),
        };
    }
    let (nome, resto) = separar(erro);
    let campo = nome.as_deref().and_then(CampoCliente::do_nome_da_aplicacao);
    // o texto do erro de um campo nao repete o nome dele: quem fala dele e' o rotulo ao lado
    ErroDeCampo {
        campo,
        texto: if campo.is_some() {
            em_palavras(&resto)
        } else {
            em_palavras(&format!(
                "{}{resto}",
                nome.map_or_else(String::new, |n| format!("{n}: "))
            ))
        },
    }
}

/// O erro do cadastro de servico como a tela o mostra.
#[must_use]
pub fn erro_do_servico(erro: &str) -> ErroDeCampo<CampoServico> {
    if erro.starts_with("ja existe um servico com o codigo") {
        let codigo = erro.split('\'').nth(1).unwrap_or("").to_string();
        return ErroDeCampo {
            campo: Some(CampoServico::Codigo),
            texto: format!(
                "Já existe um serviço com o código '{codigo}' (maiúsculas e acentos não contam). Escolha outro código, ou edite o cadastro que já existe."
            ),
        };
    }
    if erro.starts_with("nao ha servico com o codigo") {
        return ErroDeCampo {
            campo: None,
            texto: "Este serviço não está mais no cadastro: alguém pode tê-lo apagado. A lista foi lida de novo.".into(),
        };
    }
    let (nome, resto) = separar(erro);
    let campo = nome.as_deref().and_then(CampoServico::do_nome_da_aplicacao);
    ErroDeCampo {
        campo,
        texto: if campo.is_some() {
            em_palavras(&resto)
        } else {
            em_palavras(&format!(
                "{}{resto}",
                nome.map_or_else(String::new, |n| format!("{n}: "))
            ))
        },
    }
}

/// O que a janela diz de um erro de cadastro que nao e' de campo nenhum (arquivo ilegivel, pasta que nao grava...).
#[must_use]
pub fn erro_geral(erro: &str) -> String {
    em_palavras(erro.strip_prefix("cadastros: ").unwrap_or(erro))
}
