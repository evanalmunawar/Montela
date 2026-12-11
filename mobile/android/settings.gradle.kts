// Skeleton project Android (Fase 4 item 2) -- lihat docs/mobile-architecture.md
// untuk rencana lengkap. BELUM bisa di-build sama sekali di environment dev
// ini (tidak ada Android SDK/NDK terinstall) -- divalidasi lewat GitHub
// Actions (item roadmap berikutnya: "Build pipeline via GitHub Actions"),
// sama seperti kasus target wasm32 yang juga tidak bisa di-build lokal.

pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "montela-android"
include(":app")
