# App Android (em construcao)

O app roda o rustnf no proprio celular: a tela e' Kotlin com Jetpack Compose e o motor e' a mesma camada de
aplicacao da CLI e da janela, compilada para o Android e chamada pelo UniFFI (crate `uniffi`).
Nao ha servidor nem pareamento com computador. O publico e' quem emite pelo celular (MEI e autonomos); a primeira
versao cuida so' da NFS-e.

Estado: em construcao, ainda sem versao publicada. O app ja' cadastra a empresa (MEI, serie e numero da proxima
nota, producao restrita por padrao), importa o certificado A1 (a senha fica cifrada com uma chave do Android
Keystore e o arquivo so' na pasta privada do app, sem copia na nuvem), testa a conexao com o SEFIN e emite a NFS-e.
Lista de notas, DANFSe e a versao para a Play Store vem nas proximas etapas.

## Pecas

- `crates/rustnf-ffi`: biblioteca `cdylib` com as funcoes expostas ao Kotlin (`#[uniffi::export]`) e o binario
  `uniffi-bindgen`, que gera as ligacoes Kotlin a partir da biblioteca compilada.
- `android/`: projeto Gradle (AGP 9, `minSdk` 26, `targetSdk` 36) para `arm64-v8a` (celulares) e `x86_64`
  (emulador). As ligacoes geradas e as bibliotecas `.so` nao vao para o git: o `construir.ps1` as produz.

## Como compilar

Precisa de: Android SDK (plataforma 36), NDK r28 ou mais novo, JDK 17, PowerShell 7, os alvos Rust e o
`cargo-ndk`:

```
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk
```

Variaveis de ambiente: `ANDROID_HOME`, `ANDROID_NDK_HOME`, `JAVA_HOME`. O OpenSSL e' compilado a partir do fonte
(exige perl e make); para usar um OpenSSL 3 ou 4 estatico ja compilado para o Android, aponte
`AARCH64_LINUX_ANDROID_OPENSSL_DIR` e `X86_64_LINUX_ANDROID_OPENSSL_DIR` para ele.

```
pwsh android/construir.ps1                 # os dois alvos e o APK de depuracao
pwsh android/construir.ps1 -Abis x86_64    # so' o emulador
```

O APK sai em `android/app/build/outputs/apk/debug/app-debug.apk`. As bibliotecas nativas saem alinhadas em
16 KB (exigencia do Android 15 e da Play Store), o que se confere com
`zipalign -c -P 16 -v 4 app-debug.apk`.

A versao do app (`versionName`) e' a do workspace Rust, lida do `Cargo.toml` da raiz; o `versionCode` sai dela
(0.23.1 vira 23001).

## Integracao continua

O job `android` do CI faz o mesmo em Linux a cada envio: instala o NDK e o `cargo-ndk`, roda o `construir.ps1`
(OpenSSL compilado do fonte), confere o alinhamento de 16 KB e guarda o APK de depuracao como artefato da execucao
(`rustnf-android-debug`).
