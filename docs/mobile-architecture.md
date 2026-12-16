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

## Export native Android (Fase 6) — FFmpeg cross-compile 3 ABI + `MontelaEngine::export`

Menuntaskan item Fase 6 terakhir untuk mobile (equivalent `engine_export`
Tauri di desktop, lihat `docs/desktop-architecture.md` bagian 5). Dua bagian
besar: (A) membuat FFmpeg native ter-link untuk 3 ABI Android di CI — risiko
#1 yang disebut di atas, sebelumnya belum tervalidasi sama sekali — dan (B)
menyambungkan `engine-core::export::export()` ke permukaan uniffi.

### A. Cross-compile FFmpeg untuk Android (3 ABI, di job `mobile-android`)

**Konteks penting**: FFmpegKit (solusi precompiled FFmpeg-Android yang
paling dikenal, oleh arthenica) **resmi di-retire 1 April 2025** — binary-nya
ditarik dari Maven Central. Fork komunitas yang masih ada
("ffmpegkit-maintained") tidak cukup untuk project ini: cuma `arm64-v8a`
(hilang `armeabi-v7a`/`x86_64`), dan cuma LGPL (tanpa x264 — tidak bisa
*encode* H.264, cuma decode). Satu-satunya jalur yang viable: **cross-compile
sendiri dari source**, memakai script build `android.sh` milik
`arthenica/ffmpeg-kit` (ada di root repo itu, bukan di subdirektori) dengan
flag `--enable-gpl --enable-x264`. **Konsekuensi lisensi: build FFmpeg
Android project ini sekarang GPL** (karena x264), berbeda dari build FFmpeg
desktop yang mungkin dikonfigurasi lebih permisif — perlu diperhatikan kalau
nanti distribusi APK dipertimbangkan ulang dari sisi lisensi.

Kombinasi `ffmpeg-sys-next` + `cargo-ndk` + FFmpeg hasil build `ffmpeg-kit`
ini belum pernah divalidasi siapa pun sebelumnya (tidak ada issue/discussion
GitHub yang membahas kombinasi persis ini) — seluruh langkah di bawah
ditemukan lewat trial-and-error di CI, bukan mengikuti panduan yang sudah
ada.

Urutan build di job `mobile-android` (`.github/workflows/ci.yml`):

1. **NDK dipin ke `r26c`** (bukan `r27c` yang dipakai sebelumnya murni untuk
   Rust cross-compile) — dipilih karena patch clang strict-mode di bawah
   divalidasi khusus terhadap r26c; NDK yang sama dipakai baik untuk build
   FFmpeg maupun `cargo ndk` supaya tidak ada mismatch toolchain antar 2
   versi NDK berbeda dalam satu job.
2. **`nasm` di-install** (`apt-get install -y nasm`) — dibutuhkan x264 untuk
   assembly SIMD x86/x86_64 (arm/arm64 tidak butuh). Hilang secara default
   di runner, gejalanya `x264: failed` tanpa pesan jelas sampai `build.log`
   di-dump eksplisit ("(*) nasm command not found").
3. **`ANDROID_SDK_ROOT` TIDAK di-override** — percobaan pertama salah
   mengarahkannya ke path NDK (sama dengan `ANDROID_NDK_ROOT`), merusak
   lookup CMake dependency `cpu-features` (`android.sh` mencarinya khusus di
   `$ANDROID_SDK_ROOT/cmake`). Runner GitHub Actions sudah punya Android SDK
   lengkap (termasuk cmake) ter-pre-install dengan env var sudah benar — cuma
   `ANDROID_NDK_ROOT` yang perlu di-set manual (ke path output
   `nttld/setup-ndk`).
4. **Clone `arthenica/ffmpeg-kit`**, patch `android/jni/Android.mk` lewat
   `sed` menambahkan `-Wno-single-bit-bitfield-constant-conversion
   -Wno-unused-parameter` ke setiap baris yang mengandung `-Werror` (bukan
   substring CFLAGS spesifik — percobaan pertama yang menyasar string persis
   salah match ke modul yang tidak bermasalah, modul yang sungguhan gagal
   compile punya variabel CFLAGS berbeda) — dibutuhkan karena clang
   strict-mode di NDK r26c+ menolak satu inisialisasi bit-field di
   `fftools_ffmpeg_mux_init.c` yang dulunya cuma warning.
5. **`./android.sh --enable-gpl --enable-x264 --disable-arm-v7a
   --disable-x86`** — nama arsitektur di flag CLI `android.sh` BEDA dari
   konvensi Rust/Android biasa (`arm-v7a`/`arm-v7a-neon`/`arm64-v8a`/
   `x86`/`x86-64`, bukan `armeabi-v7a`/`x86_64`); tidak ada flag
   `--disable-<library>` per-codec di level CLI ini (cuma per-arsitektur) —
   jadi build FFmpeg saat ini masih "full"/belum di-trim ukurannya (optimasi
   ukuran sengaja ditunda, lihat bagian Risiko). Tahap akhir `android.sh`
   (packaging AAR Kotlin/Gradle) SENGAJA dibiarkan gagal (`|| echo ...`
   bukan `&&`/exit 1) karena tidak relevan — cuma native `.so` + header C
   yang dibutuhkan (sudah lengkap sebelum tahap ini lewat `make install`),
   dan tahap AAR itu reliably gagal di runner karena mismatch versi
   JDK/Gradle bundled ("Unsupported class file major version 69").
6. **Fix nama file `_neon`**: output `arm-v7a-neon` dari `ffmpeg-kit`
   menamai `.so`-nya dengan suffix `_neon` (mis. `libavcodec_neon.so`),
   sementara `ffmpeg-sys-next` meng-generate flag linker nama polos
   (`-lavcodec`) — fix: symlink yang menghapus suffix
   (`for f in *_neon.so; do ln -sf "$f" "${f%_neon.so}.so"; done`) di
   `prebuilt/android-arm-neon/ffmpeg/lib`. Ketahuan lewat `ld.lld: error:
   unable to find library` khusus untuk ABI ini saja (arm64-v8a & x86_64
   tidak kena masalah ini).
7. **3 `cargo ndk` invocation TERPISAH** (bukan satu command `-t arm64-v8a -t
   armeabi-v7a -t x86_64` seperti sebelum FFmpeg ada) — karena
   `ffmpeg-sys-next`'s `build.rs` baca `FFMPEG_DIR` untuk SATU target ABI per
   invocation, dan tiap ABI build FFmpeg ke direktori `prebuilt/` terpisah.
   Tiap step set `FFMPEG_DIR` ke direktori yang sesuai
   (`prebuilt/android-{arm-neon,arm64,x86_64}/ffmpeg`), tambahkan
   `--features montela-engine-core/ffmpeg` (unifikasi fitur cargo lewat CLI,
   valid walau `mobile/rust` sendiri juga sudah punya passthrough feature
   `ffmpeg` sendiri di `Cargo.toml`), tetap tulis ke `jniLibs/` yang sama
   (semua ABI gabung di satu tree untuk APK akhir).

Hasil akhir divalidasi hijau di CI (semua 8 job termasuk `mobile-android`
dengan 3 ABI FFmpeg penuh) sebelum lanjut ke bagian B.

### B. `MontelaEngine::export` — permukaan uniffi untuk export native

Mirror persis pola `engine_commands.rs::engine_export` sisi Tauri (lihat
`docs/desktop-architecture.md`), disesuaikan untuk boundary uniffi:

- **Progress callback lewat foreign trait** (bukan event Tauri):
  `#[uniffi::export(with_foreign)] trait ExportProgressListener { fn
  on_progress(&self, frame: u64, total_frames: u64) -> Result<(),
  MontelaError>; }`. Kotlin mengimplementasikan trait ini, Rust menerimanya
  sebagai `Arc<dyn ExportProgressListener>`. Dua batasan uniffi 0.29 untuk
  foreign trait: tiap method WAJIB `Result<_, _>` (uniffi panic kalau sisi
  foreign melempar error tak tertangani), dan semua parameter WAJIB by
  value (referensi tidak didukung lintas boundary ini). Kegagalan
  `on_progress` (mis. Kotlin membatalkan export) SENGAJA diabaikan di dalam
  closure Rust yang membungkusnya (`let _ = listener.on_progress(...)`) —
  cuma progress reporting yang berhenti, encode yang sedang berjalan tetap
  diselesaikan, identik dengan `engine_export` mengabaikan kegagalan
  `app.emit(...)`.
- **`fork_for_audio()`** dipakai identik dengan jalur Tauri, untuk masalah
  borrow checker yang sama (butuh `&mut dyn SourceResolver` DAN `&mut dyn
  AudioSourceResolver` simultan dari satu `SourceRegistry`).
- **Error** dibungkus varian baru `MontelaError::ExportFailed { detail:
  String }` (`e.to_string()` dari `export::ExportError`), konsisten dengan
  konvensi field `detail` (bukan `message`) yang sudah ada di file ini.
- **`export_impl` di `impl` block TERPISAH** dari blok `#[uniffi::export]`
  utama — dua definisi `fn export_impl` yang saling eksklusif lewat
  `#[cfg(feature = "ffmpeg")]`/`#[cfg(not(...))]` DI DALAM satu blok
  `#[uniffi::export]` membuat macro itu meng-expand keduanya sebelum
  cfg-stripping selesai, menghasilkan item scaffolding uniffi dengan nama
  bentrok ("defined multiple times") — fix: pindahkan `export_impl` ke
  `impl MontelaEngine` polos (tanpa atribut uniffi) yang terpisah, dipanggil
  dari method `export` publik (satu-satunya yang diekspos lewat
  `#[uniffi::export]`).
- **Feature passthrough** `[features] ffmpeg =
  ["montela-engine-core/ffmpeg"]` ditambahkan di `mobile/rust/Cargo.toml`
  untuk kejelasan manifest, walau CI sebenarnya sudah berfungsi tanpa ini
  lewat sintaks unifikasi `--features montela-engine-core/ffmpeg` langsung
  dari CLI.
- **`output_path` murni path filesystem** (sama seperti sisi Tauri) — sisi
  Kotlin bertanggung jawab menyediakan path yang bisa ditulis (mis.
  `Context.getCacheDir()`/`getExternalFilesDir()`) dan, kalau perlu muncul di
  galeri/scoped storage, menyalin hasilnya ke `MediaStore` setelah export
  selesai — di luar cakupan Rust ini sama sekali.
- Divalidasi: `cargo test`/`cargo clippy --all-targets -- -D warnings` clean
  TANPA fitur `ffmpeg` (stub `export_impl` mengembalikan `ExportFailed` yang
  jelas, 6 test lama tetap pass, tanpa warning dead-code berkat `#[cfg]` yang
  konsisten di helper test), DAN `cargo test --features ffmpeg`/`cargo
  clippy --all-targets --features ffmpeg -- -D warnings` juga clean (7 test
  termasuk satu test baru end-to-end: `register_source` bytes → `export()`
  via binding uniffi → file MP4 benar-benar ada → `ExportProgressListener`
  benar-benar terpanggil).

### Ukuran FFmpeg Android — trimming per-library

Build awal ("full", belum di-trim): `libavcodec.so` saja ~8.8 MB, total
prebuilt (FFmpeg+x264+cpu-features) ~20 MB untuk `arm64-v8a` sendiri.
`android.sh` TIDAK punya flag CLI `--disable-<library>` per-codec (cuma
enable/disable per-arsitektur) — jadi trimming dilakukan dengan menyisipkan
flag `./configure` langsung ke variabel `$CONFIGURE_POSTFIX` di script
internal `scripts/android/ffmpeg.sh` (lewat `sed` di CI, pola yang sama
dengan patch clang strict-mode yang sudah ada, bukan file yang dicommit ke
repo `ffmpeg-kit` sendiri karena itu di-clone fresh tiap run CI).

`--disable-everything` membuang SEMUA decoder/encoder/(de)muxer/parser/
protocol/filter bawaan FFmpeg (ratusan codec yang tidak pernah dipakai
Montela — Theora, FLAC, RealMedia, dst), lalu dinyalakan ulang HANYA yang
benar-benar dibutuhkan:

- **Decoder**: `h264`, `hevc` (H.265 — banyak HP modern, terutama iPhone
  dan flagship Android, merekam default H.265), `aac`.
- **Encoder**: `libx264`, `aac` — satu-satunya target output `export.rs`
  (H.264+AAC, lihat `docs/decisions.md`). **Temuan penting divalidasi
  lokal**: `--enable-libx264`/`--enable-gpl` (yang sudah dipasang
  `android.sh` sendiri) TIDAK otomatis menyalakan encoder-nya — tanpa
  `--enable-encoder=libx264,aac` eksplisit, `./configure` tetap SUKSES tapi
  "Enabled encoders:" benar-benar kosong (ketahuan lewat validasi lokal di
  host, bukan di CI Android, sebelum flag ini di-push — lihat di bawah).
- **Demuxer**: `mov` (satu demuxer FFmpeg ini sekaligus menangani mp4/mov/
  m4a/3gp — bukan beberapa demuxer terpisah), `matroska` (mkv) — persis
  mengikuti 3 ekstensi yang dikenal `media/registry.rs::classify_extension`
  (`mp4`/`mov`/`mkv`), tidak ada kontainer lain yang perlu didukung.
- **Muxer**: `mp4` — satu-satunya format output `export.rs`.
- **Parser**: `h264`, `hevc`, `aac` — wajib menyertai decoder yang sama
  (FFmpeg memisahkan parsing bitstream dari decoding sebagai 2 komponen
  berbeda).
- **Protocol**: `file` — baca/tulis file lokal saja, TIDAK butuh network
  (http/rtmp/dst) sama sekali untuk Montela.
- `swscale` (convert RGBA↔YUV420P) dan `swresample` (convert sample format
  audio) TIDAK kena `--disable-everything` — keduanya library terpisah dari
  avcodec/avformat, tetap aktif seperti sebelumnya, tidak di-filter.

Divalidasi lokal SEBELUM dipush ke CI: `./configure` + `make` FFmpeg dari
source asli (x86_64 host, bukan cross-compile Android — tapi logic
enable/disable komponennya identik, independen dari target arsitektur)
dengan kombinasi flag yang sama persis, mengonfirmasi build sukses dan
"Enabled encoders: aac, libx264" + "Enabled decoders: aac, h264, hevc" +
"Enabled demuxers: matroska, mov" + "Enabled muxers: mov, mp4" cocok
persis seperti yang diharapkan — baru setelah itu diterapkan ke CI
Android. Ukuran hasil trim ini dicetak di log CI (`du -sh` per ABI setelah
build) untuk pembanding langsung dengan baseline ~20 MB di atas.
