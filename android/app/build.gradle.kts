plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

// A versao do app e' a do workspace Rust (`[workspace.package]` do Cargo.toml da raiz): os dois andam juntos.
// O versionCode sai dela (0.23.1 -> 23001), sempre crescente entre versoes publicadas.
val versaoRust: String = rootDir.parentFile.resolve("Cargo.toml").readText()
    .substringAfter("[workspace.package]")
    .let { Regex("""(?m)^version\s*=\s*"([^"]+)"""").find(it) }
    ?.groupValues?.get(1)
    ?: error("versao do workspace nao encontrada no Cargo.toml da raiz")
val codigoVersao: Int = versaoRust.split('.').map { it.takeWhile(Char::isDigit).toInt() }
    .let { (maior, menor, correcao) -> maior * 1_000_000 + menor * 1_000 + correcao }

android {
    namespace = "io.github.admnwk.rustnf"
    // o Compose pede a 37.1 ou mais nova para compilar; o que muda no aparelho e' o targetSdk
    compileSdk = 37
    compileSdkMinor = 2

    defaultConfig {
        applicationId = "io.github.admnwk.rustnf"
        minSdk = 26
        targetSdk = 36
        versionCode = codigoVersao
        versionName = versaoRust
        ndk {
            // o celular (arm64-v8a) e o emulador do PC (x86_64); o `construir.ps1` passa so' os alvos que compilou
            // (`-Pabis=...`), para o APK nao levar biblioteca de terceiro de um alvo sem o motor
            abiFilters += (findProperty("abis") as String? ?: "arm64-v8a,x86_64").split(',').map(String::trim)
        }
    }

    // Assinatura da versao publicada: a chave vem do ambiente (o fluxo de release a recebe dos segredos do
    // repositorio). Sem ela, o `assembleRelease` sai sem assinatura e o `construir.ps1 -Release` recusa.
    val chave = System.getenv("RUSTNF_ANDROID_KEYSTORE")?.takeIf { it.isNotBlank() }
    signingConfigs {
        if (chave != null) {
            create("publicada") {
                storeFile = file(chave)
                storeType = "PKCS12"
                storePassword = System.getenv("RUSTNF_ANDROID_KEYSTORE_SENHA")
                keyAlias = System.getenv("RUSTNF_ANDROID_CHAVE") ?: "rustnf"
                keyPassword = System.getenv("RUSTNF_ANDROID_KEYSTORE_SENHA")
            }
        }
    }

    buildTypes {
        debug {
            // convive com a versao publicada no mesmo aparelho, sem tocar no que ela guardou
            applicationIdSuffix = ".teste"
            versionNameSuffix = "-teste"
        }
        release {
            if (chave != null) signingConfig = signingConfigs.getByName("publicada")
        }
    }

    buildFeatures {
        compose = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    // seta de voltar e visto dos passos (so' o conjunto basico, versao pelo BOM)
    implementation("androidx.compose.material:material-icons-core")
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.core:core-ktx:1.20.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    // as ligacoes geradas pelo UniFFI chamam a biblioteca Rust pelo JNA
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    // testes de unidade na JVM (mascaras de digitacao): `gradlew testDebugUnitTest`
    testImplementation("junit:junit:4.13.2")
}
