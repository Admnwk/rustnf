// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ponte do rustnf para o app Android.
//!
//! O app Kotlin chama estas funcoes pelas ligacoes que o UniFFI gera. O motor roda no proprio
//! aparelho: nao ha servidor nem pareamento.

uniffi::setup_scaffolding!();

/// Versao do rustnf compilada no app.
#[uniffi::export]
pub fn versao() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// Versao do OpenSSL ligado ao app (o mesmo que faz o mTLS com a Sefin).
#[uniffi::export]
pub fn openssl_versao() -> String {
    openssl::version::version().to_owned()
}

/// CNPJ (numerico ou alfanumerico) com digitos verificadores corretos.
#[uniffi::export]
pub fn cnpj_valido(cnpj: String) -> bool {
    rustnf::chave_dfe::cnpj_valido(&cnpj)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cnpj_e_versao() {
        assert!(cnpj_valido("11222333000181".into()));
        assert!(!cnpj_valido("11222333000180".into()));
        assert_eq!(versao(), env!("CARGO_PKG_VERSION"));
        assert!(openssl_versao().starts_with("OpenSSL"));
    }
}
