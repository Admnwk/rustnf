// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Frases com o numero certo (`1 nota`, `2 notas`, nunca `nota(s)`) e texto com os acentos na forma composta.

use unicode_normalization::char::canonical_combining_class;
use unicode_normalization::UnicodeNormalization;

/// O texto na forma composta (Unicode NFC), sem as marcas soltas que nao se compoem com a letra anterior.
///
/// Texto colado de alguns sistemas (o do macOS, por exemplo) traz o acento separado da letra: `a` seguido do til
/// combinante, em vez de `ã`. Quem troca letra acentuada por letra sem acento, ou compara sem acento, so' reconhece a
/// forma composta; a marca solta viraria `?` no XML ou faria a busca falhar.
#[must_use]
pub fn composto(texto: &str) -> String {
    texto
        .nfc()
        .filter(|&c| canonical_combining_class(c) == 0)
        .collect()
}

/// O texto em minusculas e sem acento (decomposto, marcas fora), para comparar o que se digita com uma lista:
/// `sao` acha `SÃO`.
#[must_use]
pub fn sem_acento(texto: &str) -> String {
    texto
        .to_lowercase()
        .nfkd()
        .filter(|c| canonical_combining_class(*c) == 0)
        .collect()
}

/// `palavra` no singular se `n` for 1, no plural nos demais casos (0 inclusive): `1 nota`, `0 notas`, `2 notas`.
#[must_use]
pub fn plural<'a>(n: usize, singular: &'a str, plural: &'a str) -> &'a str {
    if n == 1 {
        singular
    } else {
        plural
    }
}

/// `n` com a palavra no numero certo: `1 nota`, `2 notas`.
#[must_use]
pub fn quantas(n: usize, singular: &str, plural_: &str) -> String {
    format!("{n} {}", plural(n, singular, plural_))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn acento_separado_da_letra_vira_a_letra_acentuada() {
        assert_eq!(composto("Joa\u{303}o"), "João");
        assert_eq!(composto("Sa\u{303}o Jose\u{301}"), "São José");
        assert_eq!(composto("João"), "João");
        // marca que nao se compoe com a letra anterior sai
        assert_eq!(composto("x\u{303}y"), "xy");
    }

    #[test]
    fn sem_acento_compara_sem_caixa_nem_acento() {
        assert_eq!(sem_acento("SÃO JOSÉ"), "sao jose");
        assert_eq!(sem_acento("Joa\u{303}o"), "joao");
        assert_eq!(sem_acento("Pará D'Oeste"), "para d'oeste");
    }

    #[test]
    fn um_e_singular_zero_e_mais_sao_plural() {
        assert_eq!(quantas(0, "lote", "lotes"), "0 lotes");
        assert_eq!(quantas(1, "lote", "lotes"), "1 lote");
        assert_eq!(quantas(2, "lote", "lotes"), "2 lotes");
    }
}
