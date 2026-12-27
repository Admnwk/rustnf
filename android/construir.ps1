# Compila o motor Rust para Android, gera as ligacoes Kotlin e monta o APK de depuracao.
#
# Precisa no ambiente:
#   ANDROID_HOME        SDK do Android (platform 37.2, build-tools)
#   ANDROID_NDK_HOME    NDK r28 ou mais novo
#   JAVA_HOME           JDK 17
#   cargo-ndk           `cargo install cargo-ndk` e os alvos `rustup target add aarch64-linux-android x86_64-linux-android`
#   OpenSSL por alvo    AARCH64_LINUX_ANDROID_OPENSSL_DIR e X86_64_LINUX_ANDROID_OPENSSL_DIR
#                       (OpenSSL 3 ou 4 estatico compilado para o Android). Sem elas, o OpenSSL e' compilado
#                       a partir do fonte, o que exige perl e make.
#
# Versao publicada (-Release): APK assinado com a chave apontada por RUSTNF_ANDROID_KEYSTORE (PKCS12) e
# RUSTNF_ANDROID_KEYSTORE_SENHA (loja e chave); alias em RUSTNF_ANDROID_CHAVE, padrao `rustnf`.
#
# Uso: pwsh android/construir.ps1 [-Abis arm64-v8a,x86_64] [-SoRust] [-Release]
param(
    [string[]]$Abis = @('arm64-v8a', 'x86_64'),
    [switch]$SoRust,
    [switch]$Release
)
$ErrorActionPreference = 'Stop'
$Abis = $Abis -split ',' | Where-Object { $_ }   # `pwsh -File` entrega a lista como um texto so'
$android = $PSScriptRoot
$raiz = Split-Path $android -Parent
$jni = Join-Path $android 'app/src/main/jniLibs'
$kt = Join-Path $android 'app/src/main/java'

# com OpenSSL pronto para o alvo, usa-o em vez de compilar; so' naquele alvo (o host segue com o seu)
foreach ($p in 'AARCH64_LINUX_ANDROID', 'X86_64_LINUX_ANDROID') {
    if ([Environment]::GetEnvironmentVariable("${p}_OPENSSL_DIR")) {
        [Environment]::SetEnvironmentVariable("${p}_OPENSSL_NO_VENDOR", '1')
        [Environment]::SetEnvironmentVariable("${p}_OPENSSL_STATIC", '1')
    }
}

Push-Location $raiz
try {
    # sem sobra de outra rodada: o APK leva so' os alvos pedidos agora
    if (Test-Path $jni) { Remove-Item -Recurse -Force $jni }
    $alvos = foreach ($a in $Abis) { '-t'; $a }
    cargo ndk @alvos --platform 26 -o $jni build -p rustnf-ffi --release --locked
    if ($LASTEXITCODE) { throw "cargo ndk falhou ($LASTEXITCODE)" }

    # as ligacoes saem da biblioteca de um dos alvos (sao as mesmas para todos)
    $so = Join-Path $jni "$($Abis[0])/librustnf_ffi.so"
    cargo run --locked -p rustnf-ffi --features bindgen --bin uniffi-bindgen -- generate --language kotlin --no-format --out-dir $kt $so
    if ($LASTEXITCODE) { throw "uniffi-bindgen falhou ($LASTEXITCODE)" }
} finally {
    Pop-Location
}

if ($SoRust) { return }

Push-Location $android
try {
    $gradlew = if ($IsWindows -or $env:OS -eq 'Windows_NT') { '.\gradlew.bat' } else { './gradlew' }
    if ($Release) {
        if (-not $env:RUSTNF_ANDROID_KEYSTORE) { throw 'versao publicada sem chave: defina RUSTNF_ANDROID_KEYSTORE' }
        & $gradlew assembleRelease "-Pabis=$($Abis -join ',')" --no-daemon
        if ($LASTEXITCODE) { throw "gradle falhou ($LASTEXITCODE)" }
        Get-Item (Join-Path $android 'app/build/outputs/apk/release/app-release.apk')
    } else {
        & $gradlew assembleDebug "-Pabis=$($Abis -join ',')" --no-daemon
        if ($LASTEXITCODE) { throw "gradle falhou ($LASTEXITCODE)" }
        Get-Item (Join-Path $android 'app/build/outputs/apk/debug/app-debug.apk')
    }
} finally {
    Pop-Location
}
