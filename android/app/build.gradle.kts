plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "io.github.admnwk.rustnf"
    compileSdk = 36

    defaultConfig {
        applicationId = "io.github.admnwk.rustnf"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.23.0"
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
