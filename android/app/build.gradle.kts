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
    compileSdk = 36

    defaultConfig {
        applicationId = "io.github.admnwk.rustnf"
        minSdk = 26
        targetSdk = 36
        versionCode = codigoVersao
        versionName = versaoRust
        ndk {
            // o celular (arm64-v8a) e o emulador do PC (x86_64)
            abiFilters += listOf("arm64-v8a", "x86_64")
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
    implementation(platform("androidx.compose:compose-bom:2024.06.00"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.9.0")
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.8.1")
    // as ligacoes geradas pelo UniFFI chamam a biblioteca Rust pelo JNA
    implementation("net.java.dev.jna:jna:5.19.1@aar")
}
