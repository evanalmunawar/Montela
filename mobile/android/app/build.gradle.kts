// App module Android Montela. Skeleton UI dasar (Fase 4 item 2): satu layar
// Compose yang memanggil MontelaEngine.renderAt lewat binding uniffi
// (mobile/rust/, lihat docs/mobile-architecture.md) dan menampilkan hasilnya
// sebagai Bitmap.
//
// TODO (Fase 4 item 3, "Build pipeline via GitHub Actions"): tambahkan step
// `cargo-ndk` untuk cross-compile mobile/rust/ ke .so per-ABI dan generate
// binding Kotlin lewat uniffi-bindgen, lalu letakkan hasilnya di
// src/main/jniLibs/<abi>/ dan src/main/kotlin/ (generated) sebelum module
// ini bisa benar-benar di-build. Skeleton ini SENGAJA belum menyertakan
// langkah tersebut karena environment dev saat ini tidak punya Android
// SDK/NDK/Rust target Android terinstall untuk divalidasi lokal.
plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "my.id.montela.app"
    compileSdk = 35

    defaultConfig {
        applicationId = "my.id.montela.app"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.0.1"
    }

    buildFeatures {
        compose = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    // Signing config untuk build release -- SELALU dibaca dari env var
    // (bukan hardcode path/password di repo), supaya keystore asli (dibuat
    // 2026-12-19, disimpan terpisah oleh Kudo) tidak pernah masuk git.
    // CI (lihat .github/workflows/ci.yml job mobile-android) men-decode
    // secret ANDROID_KEYSTORE_BASE64 jadi file sebelum step build, lalu
    // mengisi 3 env var di bawah dari secret lain.
    //
    // Kalau env var ini TIDAK ada (mis. build lokal developer tanpa akses ke
    // secret CI), signingConfig release sengaja di-skip (lihat blok
    // buildTypes di bawah) -- assembleRelease tetap bisa jalan lokal untuk
    // keperluan testing, hasilnya cuma APK unsigned yang tidak bisa
    // diinstall langsung ke device tanpa di-sign manual dulu.
    val releaseKeystorePath = System.getenv("ANDROID_KEYSTORE_PATH")
    val releaseKeystorePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
    val releaseKeyAlias = System.getenv("ANDROID_KEY_ALIAS")
    val releaseKeyPassword = System.getenv("ANDROID_KEY_PASSWORD")
    val hasReleaseSigningEnv = !releaseKeystorePath.isNullOrBlank() &&
        !releaseKeystorePassword.isNullOrBlank() &&
        !releaseKeyAlias.isNullOrBlank() &&
        !releaseKeyPassword.isNullOrBlank()

    if (hasReleaseSigningEnv) {
        signingConfigs {
            create("release") {
                storeFile = file(releaseKeystorePath!!)
                storePassword = releaseKeystorePassword
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPassword
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            if (hasReleaseSigningEnv) {
                signingConfig = signingConfigs.getByName("release")
            }
        }
    }

    // Split APK per-ABI (arm64-v8a, armeabi-v7a, x86_64) -- MENGGANTIKAN 1
    // APK universal yang sebelumnya menggabung ke-3 .so native (FFmpeg +
    // engine Rust) sekaligus, bikin ukuran APK jauh lebih besar dari
    // perlu untuk device manapun (device ARM64 modern tetap ikut membawa
    // .so armeabi-v7a & x86_64 yang tidak pernah dipakai). Dengan splits
    // ini, Gradle menghasilkan 1 APK terpisah PER ABI, masing-masing hanya
    // berisi .so untuk ABI itu saja.
    //
    // `universalApk = false` -- sengaja TIDAK menghasilkan APK universal
    // tambahan (akan menggandakan waktu build CI tanpa kepakai, karena
    // user selalu didistribusikan 3 APK per-ABI lewat android.zip, lihat
    // ci.yml).
    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "armeabi-v7a", "x86_64")
            isUniversalApk = false
        }
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation(platform("androidx.compose:compose-bom:2024.10.01"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui-tooling-preview")
    // Ikon Add/Delete/PlayArrow dipakai toolbar editor (MainActivity.kt) --
    // ada di artifact "core" (bukan "extended"), cukup untuk ikon umum yang
    // dipakai di sini tanpa menambah ukuran APK signifikan.
    implementation("androidx.compose.material:material-icons-core")
    // ViewModel + integrasi Compose (`viewModel()`) -- EditorViewModel
    // (state timeline/preview/export) dipegang lifecycle-aware lewat ini,
    // bukan `remember{}` biasa, supaya selamat dari configuration change
    // (rotasi layar) tanpa kehilangan state timeline yang sedang disusun.
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.7")
    // viewModelScope.launch (EditorViewModel: import/export async) butuh
    // coroutine dispatcher Android (Dispatchers.Main) dari artifact ini,
    // BUKAN cuma kotlinx-coroutines-core polos.
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    // JNA dibutuhkan uniffi untuk binding Kotlin yang di-generate dari
    // mobile/rust/ (lihat docs/mobile-architecture.md) -- dipasang di sini
    // sejak awal meski binding belum di-generate, supaya tidak terlupa saat
    // item roadmap berikutnya (build pipeline) dikerjakan.
    implementation("net.java.dev.jna:jna:5.14.0@aar")
}
