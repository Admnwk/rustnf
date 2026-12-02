// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Frases com o numero certo: `1 nota`, `2 notas`, nunca `nota(s)`.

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
    fn um_e_singular_zero_e_mais_sao_plural() {
        assert_eq!(quantas(0, "lote", "lotes"), "0 lotes");
        assert_eq!(quantas(1, "lote", "lotes"), "1 lote");
        assert_eq!(quantas(2, "lote", "lotes"), "2 lotes");
    }
}
