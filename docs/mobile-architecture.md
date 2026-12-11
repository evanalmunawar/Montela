# Arsitektur Mobile (Android) — Riset & Rencana

Fase 4 item 1: "Riset binding Rust engine ke Android (FFI/uniffi)". Dokumen
ini hasil riset + rekomendasi arsitektur, jadi acuan sebelum mulai coding
`mobile/`. Belum ada implementasi — murni perencanaan.

## Pilihan binding: `uniffi` (bukan JNI manual)

Dua opsi yang realistis untuk menjembatani `engine-core` (Rust) ke
Kotlin/Android:

1. **`uniffi-rs`** (dikembangkan Mozilla, dipakai produksi di Firefox Android
   & banyak project Rust-ke-mobile lain) — generate binding Kotlin otomatis
   dari definisi interface (`.udl` file atau macro `#[uniffi::export]`),
   menangani konversi tipe, error handling, dan pemanggilan FFI yang aman di
   baliknya.
2. **JNI manual** (`jni` crate) — tulis sendiri setiap fungsi `extern "C"`
   yang dipanggil lewat `System.loadLibrary` + `native` method di Kotlin,
   konversi tipe (String, byte array, dst) manual lewat `JNIEnv`.

**Rekomendasi: `uniffi`.** Alasan:

- Permukaan API yang perlu di-bind cukup besar (lihat daftar di bawah) —
  nulis JNI manual untuk semua ini (termasuk marshaling `Vec<u8>` RGBA besar
  bolak-balik) rawan bug memory/lifetime dan lambat untuk di-maintain solo.
- `uniffi` sudah battle-tested untuk pola yang mirip: satu Rust core dipakai
  banyak platform (sama persis kebutuhan Montela — Rust core dipakai
  Web/Android/Desktop).
- Error Rust (`Result<T, E>`) otomatis jadi exception Kotlin yang bertipe,
  tidak perlu encode manual ke error code integer seperti pola JNI mentah.
- Biaya: dependency build tambahan (`uniffi` crate + `uniffi-bindgen` codegen
  step di Gradle), dan sedikit overhead belajar macro/UDL-nya — sepadan
  dibanding kompleksitas JNI manual untuk API sebesar ini.

JNI manual baru masuk akal kalau permukaan API-nya kecil (beberapa fungsi
saja) — bukan kasus Montela.

## Permukaan API yang perlu di-bind

Pola yang sama seperti `wasm_api.rs` untuk web (lihat `docs/architecture.md`
bagian Engine), tapi disesuaikan dengan bentuk data yang natural untuk
Kotlin/uniffi:

- `Engine::new(name, output_width, output_height)` — konstruktor sesi.
- `load_project_json(json: String)` / `project_json() -> String` — timeline
  tetap dipertukarkan sebagai JSON string, SAMA PERSIS format yang dipakai
  web (`ProjectData`) — ini kunci supaya file `.montela` portable lintas
  platform tanpa konversi (lihat `project_file.rs` & `projectFile.ts`).
- `register_source(source_id: String, extension: String, bytes: Vec<u8>)` —
  uniffi bisa marshal `Vec<u8>` langsung (bukan lewat `Uint8Array`/JS seperti
  di WASM), jadi ini jalur paling natural untuk Android (baca file dari
  `ContentResolver`/filesystem lokal ke `ByteArray` Kotlin → `Vec<u8>` Rust).
- `render_at(position_us: i64) -> Vec<u8>` — frame RGBA mentah. Beda dari web
  (yang harus pakai `f64` karena keterbatasan tipe angka JS), Android/Kotlin
  punya `Long` asli jadi `TimeUs` bisa tetap `i64` end-to-end, tidak perlu
  konversi presisi seperti di `wasm_api.rs`.
- Fitur `ffmpeg` (video/audio decode native) **AKTIF di Android** — beda dari
  WASM yang tidak bisa compile FFmpeg sama sekali. Ini justru keuntungan:
  decoder video Android tidak perlu solusi pengganti seperti Mediabunny/
  WebCodecs di web (lihat `docs/roadmap.md` Fase 2, Import video) — FFmpeg
  native compile langsung jalan, asalkan FFmpeg dev libs/precompiled
  tersedia untuk target Android NDK (lihat risiko di bawah).

## Struktur project yang direncanakan

```
mobile/
├── rust/                    # Crate baru, BUKAN duplikasi engine-core
│   ├── Cargo.toml           # depends on montela-engine-core (path dependency)
│   ├── src/
│   │   └── lib.rs           # #[uniffi::export] — permukaan API di atas, mirror wasm_api.rs
│   └── uniffi.toml
└── android/                 # Project Android standar (Gradle)
    ├── app/
    │   ├── src/main/kotlin/...   # UI (lihat rekomendasi stack di bawah)
    │   └── src/main/jniLibs/     # .so hasil build Rust per-ABI (arm64-v8a, dst)
    └── build.gradle.kts          # step codegen uniffi + cargo-ndk
```

Poin penting: **binding Android HARUS jadi crate terpisah** (`mobile/rust/`)
yang depend ke `engine-core`, bukan menambah `#[uniffi::export]` langsung di
`engine-core`. Alasan: `engine-core` sudah punya target `wasm32-unknown-unknown`
(web) yang tidak butuh/tidak kompatibel dengan dependency `uniffi` sama
sekali — memisahkan crate menjaga `engine-core` tetap platform-agnostic,
sama persis seperti `wasm_api.rs` seharusnya dipisah dari modul inti (saat
ini `wasm_api.rs` masih satu crate dengan `engine-core` karena `wasm-bindgen`
cukup ringan sebagai dependency; `uniffi` lebih berat, jadi worth dipisah
sejak awal untuk mobile).

## Rekomendasi stack UI Android

**Kotlin + Jetpack Compose.** Ini pilihan standar/modern untuk Android native
development saat ini (setara React untuk web dari sisi paradigma deklaratif),
dan adalah target resmi yang didukung `uniffi` (binding Kotlin generatornya
paling matang dibanding target lain). Alternatif seperti Flutter/React
Native tidak direkomendasikan di sini karena:

- Project sudah punya engine native custom (Rust) — pairing paling natural
  adalah native Android (Kotlin) tanpa layer cross-platform tambahan di atas
  cross-platform engine yang sudah ada.
- Flutter/React Native akan butuh binding FFI tambahan LAGI di atas uniffi
  (Dart FFI / React Native Native Modules) — kompleksitas dobel tanpa
  manfaat jelas, karena target mobile saat ini hanya Android (iOS belum ada
  di roadmap).

## Risiko & hal yang perlu divalidasi saat implementasi nanti

1. **FFmpeg cross-compile untuk Android NDK.** `ffmpeg-next`/`ffmpeg-sys-next`
   butuh FFmpeg native libs ter-link untuk target ABI Android
   (`aarch64-linux-android`, dst) — ini BEDA dari setup CI yang sudah ada
   (`apt install` FFmpeg dev libs untuk Linux x86_64 biasa). Perlu riset
   lebih lanjut: precompiled FFmpeg Android (mis. dari project seperti
   `mobile-ffmpeg`/alternatifnya yang masih dipelihara) vs cross-compile
   manual. Ini kemungkinan item riset terpisah saat implementasi dimulai.
2. **Ukuran binary.** FFmpeg native + Rust engine per-ABI (`arm64-v8a`,
   `armeabi-v7a`, `x86_64`) bisa menambah ukuran APK signifikan — perlu
   dicek apakah App Bundle (AAB) dengan split per-ABI cukup mengatasi ini.
3. **`cargo-ndk`** diperlukan untuk build Rust ke target Android dari
   toolchain yang sama (menangani linker NDK otomatis) — akan jadi dependency
   build pipeline, divalidasi di tahap "Build pipeline via GitHub Actions"
   (item roadmap ketiga Fase 4, bukan fase riset ini).
4. **resvg/image crate** (dipakai untuk teks & gambar) murni Rust, tidak ada
   dependency native sistem — jadi cross-compile ke Android NDK untuk
   keduanya seharusnya mulus, tidak ada risiko sebesar FFmpeg.

## Urutan kerja berikutnya (bukan bagian riset ini, untuk referensi)

Sesuai 3 item Fase 4 di `docs/roadmap.md`:

1. ~~Riset binding (dokumen ini)~~ — selesai.
2. ~~UI mobile dasar~~ — selesai:
   - `mobile/rust/`: crate uniffi `montela-mobile` dengan `MontelaEngine`
     (`new`/`load_project_json`/`project_json`/`register_source`/`render_at`/
     `output_width`/`output_height`/`duration`) — mirror `wasm_api::Engine`,
     divalidasi lokal (`cargo test`, `cargo clippy -- -D warnings`, keduanya
     clean, 6 test baru semua pass). `Project::rebuild_index` diubah dari
     `pub(crate)` jadi `pub` di `engine-core` supaya bisa dipanggil dari
     crate binding manapun (bukan cuma `wasm_api.rs` yang satu crate dengan
     `engine-core`) — perubahan minimal, tidak mengubah perilaku apa pun,
     149 test `engine-core` yang sudah ada tetap pass.
   - `mobile/android/`: skeleton project Gradle (Kotlin + Jetpack Compose,
     sesuai rekomendasi di atas) dengan satu `MainActivity`/`EnginePreviewScreen`
     yang membuat `MontelaEngine`, render satu frame dari timeline kosong,
     dan menampilkannya sebagai `Bitmap` — proof-of-concept binding
     Rust-ke-Kotlin jalan end-to-end, sama fungsinya dengan `EnginePreview.tsx`
     untuk web. **BELUM BISA di-build/dijalankan di environment dev manapun
     yang tidak punya Android SDK/NDK** — lihat TODO di
     `mobile/android/app/build.gradle.kts`: binding Kotlin hasil generate
     `uniffi-bindgen` dan `.so` hasil `cargo-ndk` belum ada, keduanya baru
     dihasilkan di item roadmap berikutnya (build pipeline CI).
3. ~~Build pipeline via GitHub Actions~~ — selesai, menuntaskan Fase 4:
   - Job `mobile-android` baru di `.github/workflows/ci.yml`, paralel
     dengan job lain (`engine`/`engine-ffmpeg`/`engine-wasm`/`web`), tidak
     depend ke job manapun.
   - `uniffi-bindgen` dijadikan binary terpisah di `mobile/rust/`
     (`[[bin]] name = "uniffi-bindgen"`, `uniffi-bindgen.rs` cuma memanggil
     `uniffi::uniffi_bindgen_main()`) — dipakai CI lewat
     `cargo run --features=uniffi/cli --bin uniffi-bindgen -- generate
     --library <so> --language kotlin --out-dir <dir>` ("library mode":
     baca metadata interface langsung dari `.so` yang sudah di-build, bukan
     dari file `.udl` terpisah). Divalidasi berhasil generate Kotlin yang
     benar lokal (dari `.so` x86_64 host, bukan Android — `uniffi-bindgen`
     cuma baca metadata, tidak perlu jalan di Android) sebelum masuk CI.
   - `cargo-ndk` cross-compile `mobile/rust/` langsung ke
     `mobile/android/app/src/main/jniLibs/<abi>/` untuk 3 ABI: `arm64-v8a`
     (perangkat modern), `armeabi-v7a` (perangkat lama -- dipertahankan
     sampai ada data pengguna nyata, prinsip sama dengan item Fase 3.5
     "tunggu pengguna nyata"), `x86_64` (emulator).
   - NDK diinstall lewat action `nttld/setup-ndk` (versi `r27c`), Android
     SDK sudah pre-installed di runner GitHub-hosted (tidak perlu action
     tambahan untuk SDK).
   - **Gradle wrapper (`gradlew`, `gradle-wrapper.jar`) SENGAJA BELUM
     dicommit ke repo** — generate-nya butuh download jar dari
     `services.gradle.org`, yang diblok oleh network environment dev saat
     ini (sama pola pembatasan dengan Android SDK/NDK dan `rustup target
     add` untuk WASM sebelumnya). CI men-generate wrapper on-the-fly,
     dengan versi DISAMAKAN ke Gradle yang sudah terinstall di runner
     (`gradle wrapper --gradle-version "$(gradle --version | sed -n
     's/^Gradle //p')"`, bukan versi fix seperti `8.9` — percobaan pertama
     pakai versi fix gagal karena runner sudah punya Gradle 9.9.3
     terinstall, dan 2 versi Gradle berbeda terlibat sekaligus bikin build
     gagal) sebelum `./gradlew assembleDebug`. TODO: begitu ada akses dari
     lingkungan dev yang bisa reach `services.gradle.org`, generate &
     commit wrapper supaya `git clone && ./gradlew` langsung jalan tanpa
     setup tambahan.
   - **Sejak Kotlin 2.0, plugin `org.jetbrains.kotlin.plugin.compose`
     terpisah WAJIB** ditambahkan ketika `buildFeatures.compose = true`
     (dulu cukup lewat Kotlin Android plugin saja) — ditambahkan di
     `build.gradle.kts` root & `app/build.gradle.kts`, ketahuan dari
     kegagalan run CI pertama.
   - **Field error Rust jangan dinamai `message`** kalau errornya diekspos
     lewat `#[derive(uniffi::Error)]` — uniffi men-generate `override val
     message` otomatis di tiap subclass Kotlin exception (meng-override
     `Throwable.message` bawaan), jadi field bernama `message` di enum
     Rust bentrok ("Conflicting declarations") dan GAGAL DI-COMPILE. Fix:
     field di `MontelaError` (`mobile/rust/src/lib.rs`) dinamai `detail`,
     ketahuan dari kegagalan run CI kedua.
   - **Hasil akhir, dikonfirmasi dari run CI yang hijau**: APK debug
     berhasil dibuild dan ter-upload ke
     `https://github.com/evanalmunawar/Montela/releases/tag/develop`
     (~28 MB, asset `montela-debug-<sha pendek>.apk`) — bukti end-to-end
     pipeline Rust→uniffi→Kotlin→APK benar-benar jalan, bukan cuma lolos
     di atas kertas.
   - APK debug hasil build di-upload dua tempat: sebagai GitHub Actions
     artifact biasa (`actions/upload-artifact`, untuk histori tiap run),
     DAN sebagai asset di GitHub Release bertag `develop` (dibuat ulang/
     ditimpa tiap push ke `main` lewat `gh release delete ... || true` lalu
     `gh release create`, ditandai `--prerelease`, bukan versi stabil) --
     ini cara Kudo download APK terbaru langsung dari halaman Releases
     tanpa perlu buka tab Actions. Step ini butuh `permissions: contents:
     write` di level job (default `GITHUB_TOKEN` read-only) dan hanya
     jalan untuk event `push` ke `main` (bukan `pull_request`, supaya PR
     dari luar tidak bisa menimpa release ini).
   - Icon app Android (`mipmap-*/ic_launcher*.png`) digenerate dari
     `docs/assets/logo/montela-app-icon.svg` yang sudah ada (lewat
     `rsvg-convert`, semua density standar: mdpi/hdpi/xhdpi/xxhdpi/xxxhdpi),
     direferensikan di `AndroidManifest.xml`.
