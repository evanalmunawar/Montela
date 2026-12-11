// Root build file. Konfigurasi per-module ada di app/build.gradle.kts.
plugins {
    id("com.android.application") version "8.7.0" apply false
    id("org.jetbrains.kotlin.android") version "2.0.21" apply false
    // Sejak Kotlin 2.0, Compose Compiler plugin terpisah WAJIB dipasang
    // ketika `buildFeatures.compose = true` (dulu cukup lewat Kotlin
    // Compose extension bawaan) -- versi harus sama dengan Kotlin plugin
    // di atas.
    id("org.jetbrains.kotlin.plugin.compose") version "2.0.21" apply false
}
