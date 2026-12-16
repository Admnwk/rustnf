// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ajudantes de texto dos cadastros: comparar sem diferenca de caixa e de acento, limpar documento e telefone,
//! conferir decimal e mascarar o documento.

use serde::{Deserialize, Deserializer};

use crate::notas::sem_acento;

/// Nome que a rota `/clientes/importar` (e `/servicos/importar`) ja usa: um cadastro com ele nao teria como ser lido
/// por `GET /clientes/{apelido}`.
const RESERVADOS: [&str; 1] = ["importar"];

/// A forma pela qual dois apelidos (ou dois codigos) se comparam: minusculas, sem acento, sem espaco nas pontas.
pub(super) fn chave_normal(texto: &str) -> String {
    sem_acento(texto.trim())
}

/// Confere um apelido ou codigo e o devolve sem espaco nas pontas.
pub(super) fn apelido(texto: &str, o_que: &str) -> Result<String, String> {
    let t = texto.trim();
    if t.is_empty() {
        return Err(format!("{o_que}: obrigatorio"));
    }
    if t.chars().count() > 60 {
        return Err(format!("{o_que}: no maximo 60 caracteres"));
    }
    if t.chars().any(|c| c.is_control() || matches!(c, '/' | '\\')) {
        return Err(format!(
            "{o_que}: nao pode ter barra nem caractere de controle"
        ));
    }
    if RESERVADOS.contains(&chave_normal(t).as_str()) {
        return Err(format!(
            "{o_que}: '{t}' e' um nome reservado, escolha outro"
        ));
    }
    Ok(t.to_string())
}

/// Texto livre sem espaco nas pontas, com teto de tamanho.
pub(super) fn livre(texto: &str, o_que: &str, maximo: usize) -> Result<String, String> {
    let t = texto.trim();
    if t.chars().count() > maximo {
        return Err(format!("{o_que}: no maximo {maximo} caracteres"));
    }
    if t.chars().any(|c| c.is_control() && c != '\n') {
        return Err(format!("{o_que}: nao pode ter caractere de controle"));
    }
    Ok(t.to_string())
}

/// So' as letras e os digitos, em maiuscula: `11.222.333/0001-81` vira `11222333000181`.
pub(super) fn alfanumerico(texto: &str) -> String {
    texto
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// So' os digitos.
pub(super) fn digitos(texto: &str) -> String {
    texto.chars().filter(char::is_ascii_digit).collect()
}

/// Um numero decimal positivo ou zero, com ate `casas` casas e ate 13 digitos inteiros: aceita virgula, devolve com
/// ponto. O separador sem casa depois (`5.`) e' recusado (antes passava como `5.` ao cadastro).
pub(super) fn decimal(texto: &str, o_que: &str, casas: usize) -> Result<String, String> {
    let t = texto.trim().replace(',', ".");
    let (inteiro, fracao) = t.split_once('.').unwrap_or((&t, ""));
    let so_digitos = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if inteiro.is_empty()
        || !so_digitos(inteiro)
        || !so_digitos(fracao)
        || t.matches('.').count() > 1
        || (t.contains('.') && fracao.is_empty())
    {
        return Err(format!("{o_que}: informe um numero, como 150 ou 150,50"));
    }
    if fracao.len() > casas {
        return Err(format!("{o_que}: no maximo {casas} casas decimais"));
    }
    if inteiro.trim_start_matches('0').len() > 13 {
        return Err(format!("{o_que}: no maximo 13 digitos antes da virgula"));
    }
    Ok(t)
}

/// CPF `123.***.***-09`, CNPJ `11.***.***/****-81`; outro formato, `***`. E' a mascara que o programa ja usa para
/// mostrar o documento de uma pessoa.
pub fn mascarar(documento: &str) -> String {
    let c = alfanumerico(documento);
    match (c.len(), c.get(..3), c.get(9..), c.get(..2), c.get(12..)) {
        (11, Some(a), Some(b), _, _) => format!("{a}.***.***-{b}"),
        (14, _, _, Some(a), Some(b)) => format!("{a}.***.***/****-{b}"),
        _ => "***".into(),
    }
}

/// Um `u8` opcional que o JSON traz como numero ou como texto (a celula de um CSV e' sempre texto); vazio e' ausente.
pub(super) fn u8_flexivel<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u8>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Cru {
        Numero(u8),
        Texto(String),
    }
    match Option::<Cru>::deserialize(d)? {
        None => Ok(None),
        Some(Cru::Numero(n)) => Ok(Some(n)),
        Some(Cru::Texto(t)) if t.trim().is_empty() => Ok(None),
        Some(Cru::Texto(t)) => t
            .trim()
            .parse()
            .map(Some)
            .map_err(|_| serde::de::Error::custom("esperado um numero pequeno")),
    }
}

/// Le um sim/nao do JSON (`true`) ou do CSV (texto): `true`, `sim`, `s` ou `1` e' sim; `false`, `nao`, `n`, `0` ou vazio
/// e' nao. Outra coisa e' recusada (nunca vira `false` calada).
pub(super) fn bool_flexivel<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Cru {
        Logico(bool),
        Texto(String),
    }
    match Option::<Cru>::deserialize(d)? {
        None => Ok(false),
        Some(Cru::Logico(b)) => Ok(b),
        Some(Cru::Texto(t)) => match sem_acento(t.trim()).as_str() {
            "true" | "sim" | "s" | "1" => Ok(true),
            "false" | "nao" | "n" | "0" | "" => Ok(false),
            _ => Err(serde::de::Error::custom(
                "esperado sim ou nao (true ou false)",
            )),
        },
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// P3 (varredura de 15/12): `5.` e inteiro de 14 digitos sao recusados.
    #[test]
    fn decimal_recusa_separador_sem_casa_e_inteiro_longo() {
        assert_eq!(decimal("5,5", "v", 2).as_deref(), Ok("5.5"));
        assert!(decimal("5.", "v", 2).is_err());
        assert!(decimal("12345678901234", "v", 2).is_err());
        assert_eq!(
            decimal("1234567890123", "v", 2).as_deref(),
            Ok("1234567890123")
        );
    }

    #[test]
    fn apelido_compara_sem_caixa_e_sem_acento() {
        assert_eq!(chave_normal("  Padaria SAO Joao "), "padaria sao joao");
        assert_eq!(chave_normal("São JOÃO"), chave_normal("sao joao"));
    }

    #[test]
    fn apelido_recusa_vazio_barra_e_reservado() {
        assert_eq!(apelido("  padaria ", "apelido").unwrap(), "padaria");
        assert!(apelido("   ", "apelido").is_err());
        assert!(apelido("a/b", "apelido").is_err());
        assert!(apelido("a\\b", "apelido").is_err());
        assert!(apelido("a\nb", "apelido").is_err());
        assert!(apelido("Importar", "apelido")
            .unwrap_err()
            .contains("reservado"));
        assert!(apelido(&"x".repeat(61), "apelido").is_err());
    }

    #[test]
    fn decimal_aceita_virgula_e_devolve_ponto() {
        assert_eq!(decimal("150,5", "valor", 2).unwrap(), "150.5");
        assert_eq!(decimal("0", "valor", 2).unwrap(), "0");
        assert!(decimal("1,234", "valor", 2).is_err());
        assert!(decimal("1.2.3", "valor", 2).is_err());
        assert!(decimal("-1", "valor", 2).is_err());
        assert!(decimal("", "valor", 2).is_err());
        assert!(decimal("1e3", "valor", 2).is_err());
    }

    #[test]
    fn mascara_do_documento() {
        assert_eq!(mascarar("52998224725"), "529.***.***-25");
        assert_eq!(mascarar("11.222.333/0001-81"), "11.***.***/****-81");
        assert_eq!(mascarar("123"), "***");
        assert_eq!(mascarar(""), "***");
    }

    #[test]
    fn numero_pequeno_como_numero_ou_texto() {
        #[derive(Deserialize)]
        struct T {
            #[serde(default, deserialize_with = "u8_flexivel")]
            n: Option<u8>,
        }
        let ler = |j: &str| serde_json::from_str::<T>(j).map(|t| t.n);
        assert_eq!(ler(r#"{"n": 2}"#).unwrap(), Some(2));
        assert_eq!(ler(r#"{"n": "2"}"#).unwrap(), Some(2));
        assert_eq!(ler(r#"{"n": ""}"#).unwrap(), None);
        assert_eq!(ler(r#"{"n": null}"#).unwrap(), None);
        assert_eq!(ler("{}").unwrap(), None);
        assert!(ler(r#"{"n": "x"}"#).is_err());
        assert!(ler(r#"{"n": 300}"#).is_err());
    }
}
