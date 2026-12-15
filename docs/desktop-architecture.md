# Arsitektur Desktop (Tauri)

## Status

- **Fase 5 item 1 (Integrasi engine ke Tauri)**: ✅ selesai, dokumen ini.
- **Fase 5 item 2 (UI desktop, reuse komponen web)**: ✅ selesai, bagian "Layer abstraksi EngineClient" di bawah.
- **Fase 5 item 3 (Build pipeline via GitHub Actions)**: belum dikerjakan.

## Keputusan arsitektur utama

### 1. Native Rust via Tauri command, bukan reuse WASM di webview

Dua opsi dipertimbangkan untuk desktop:

- **(Dipilih) Native Rust via Tauri command** — webview Tauri (yang menjalankan UI React yang sama persis dengan web) memanggil fungsi Rust lewat IPC (`#[tauri::command]` + `invoke()`), bukan menjalankan WASM di dalam webview.
- (Tidak dipilih) Reuse WASM apa adanya — paling murah dari sisi effort (tidak ada kode baru di Rust), tapi WASM tetap terikat batasan sandbox browser (single-threaded, tidak bisa akses filesystem native langsung, overhead marshaling JS↔WASM) walau sudah "desktop".

Alasan memilih native Rust: export video (render semua frame + encode) adalah operasi paling berat di seluruh aplikasi, dan performa native (akses langsung ke FFmpeg lewat fitur `ffmpeg` di `engine-core`, tanpa batasan single-thread WASM) jauh lebih penting di desktop dibanding kemudahan reuse. Konsekuensinya: perlu kode binding baru (`desktop/src-tauri/src/engine_commands.rs`), BUKAN nol-effort seperti opsi WASM.

### 2. Layer abstraksi `EngineClient` di `web/src/`

Supaya UI React (`EnginePreview.tsx`, `ExportButton.tsx`, `splitClip.ts`, dkk.) tetap SATU codebase yang sama persis dipakai web maupun desktop (bukan duplikat/fork UI terpisah di `desktop/`), dibuat satu interface `EngineClient` (`web/src/engineClient.ts`) dengan dua implementasi:

- `engineClientWasm.ts` — WASM `Engine` (dipakai saat jalan di web biasa)
- `engineClientTauri.ts` — Tauri `invoke()` (dipakai saat jalan di webview Tauri)

Factory `createEngineClient(name, outputWidth, outputHeight)` memilih implementasi otomatis lewat deteksi runtime (`window.__TAURI_INTERNALS__` ada atau tidak) — pemanggil (komponen React) tidak perlu tahu/peduli platform mana yang sedang jalan.

**Keputusan desain penting: semua method `EngineClient` ASYNC (`Promise<...>`)**, walau `Engine` WASM aslinya sinkron. Ini karena IPC Tauri (`invoke()`) SELALU async — tidak ada cara membuat panggilan Tauri jadi sinkron dari sisi JS. Supaya satu interface bisa diimplementasikan BENAR oleh kedua sisi (bukan salah satu sisi melempar error atau pura-pura sinkron), interface bersama mengikuti sisi yang lebih ketat (async). Semua pemanggil sudah terbiasa `await importWasm()` sebelumnya, jadi menambah `await` di depan tiap panggilan method bukan perubahan pola yang besar.

Cakupan WASM `Engine` yang diaudit (grep seluruh `web/src/`) dan ikut dipindah ke `EngineClient`:
- `new Engine(name, width, height)` → `createEngineClient(name, width, height)`
- `registerSource` (dipakai `imageSources.ts`, `EnginePreview.tsx`, `ExportButton.tsx`)
- `registerRawRgba` (dipakai `videoFrameRegistration.ts`)
- `loadProjectJson` (semua pemanggil Engine)
- `renderAt` (`EnginePreview.tsx`, `ExportButton.tsx`)
- `splitClip` (`splitClip.ts`, dipakai sebagai instance Engine sekali-pakai TANPA `registerSource` sama sekali — operasi murni metadata timeline)
- `free` (wajib dipanggil tiap selesai pakai instance — reclaim WASM linear memory di web, hapus entri registry di Tauri)

Method `projectJson()`/`outputWidth()`/`outputHeight()` TIDAK dimasukkan ke `EngineClient` — dicek lewat grep, tidak ada satu pun pemanggil yang memakainya di `web/src/` saat ini.

### 3. Pola registry + handle di sisi Tauri (beda dari objek uniffi di mobile)

Beda dari `mobile/rust::MontelaEngine` (satu `#[uniffi::Object]` yang mengelola identitasnya sendiri lewat referensi Kotlin asli), Tauri command adalah FUNGSI BEBAS tanpa objek — tidak ada cara mengembalikan "referensi ke instance Rust" lewat IPC. Jadi dipakai pola REGISTRY: `EngineRegistry` (managed Tauri state, `HashMap<u32, EngineSession>` di belakang `Mutex`) menyimpan semua sesi editing aktif, dan sisi JS cuma pegang `handle: number` (id yang dikembalikan `engine_new`) untuk merujuk instance itu di panggilan berikutnya — mirip pola file descriptor OS.

`engine_free` WAJIB dipanggil (lewat `EngineClient.free()`) setelah selesai pakai instance, supaya tidak bocor memori: registry adalah `HashMap` biasa yang tidak auto-expire entrinya.

### 4. Transfer frame RGBA efisien lewat `tauri::ipc::Response`

`renderAt`/`engine_render_at` mengembalikan `tauri::ipc::Response::new(bytes)` (`InvokeResponseBody::Raw`), BUKAN `Vec<u8>` biasa. Alasan: `Vec<u8>` yang dikembalikan langsung dari `#[tauri::command]` di-serialize serde jadi JSON array of numbers — verbose dan lambat untuk frame RGBA yang bisa beberapa MB (mis. 1920x1080x4 ≈ 8MB). Sisi JS (`engineClientTauri.ts`) menerima ini sebagai `ArrayBuffer`.

`registerSource`/`registerRawRgba` MASIH mengirim bytes lewat `Vec<u8>` biasa di parameter request (arah sebaliknya, bukan response) — tidak optimal untuk file besar, tapi dibiarkan dulu sampai terbukti jadi bottleneck nyata lewat pemakaian user sungguhan (prinsip yang sama dipakai untuk keputusan ABI `armeabi-v7a` tetap dipertahankan di Android CI: tunggu data nyata, jangan optimasi prematur).

### 5. Export native (Fase 6) — command `engine_export` + native save dialog

Command baru `engine_export` (`engine_commands.rs`) memanggil `export::export()` (`engine-core`, lihat `docs/architecture.md`). Beberapa keputusan khusus di sisi Tauri:

- **`tauri-plugin-dialog`** (plugin resmi, v2.9.0) dipasang untuk native save-file dialog — user pilih sendiri lokasi & nama file output lewat dialog OS, bukan path hardcoded. Dipasang di Rust (`Cargo.toml` + `.plugin(tauri_plugin_dialog::init())` di `lib.rs`) dan JS (`@tauri-apps/plugin-dialog`, dipanggil dari `ExportButtonTauri.tsx` lewat `save()`).
- **File `capabilities/default.json` baru** — sebelumnya `desktop/src-tauri` SAMA SEKALI tidak punya direktori `capabilities/` (jalan dengan permission core implisit minimal bawaan Tauri v2). Menambah plugin butuh capability eksplisit, jadi dibuat `capabilities/default.json` yang grant `core:default` + `dialog:default` ke window `main`.
- **`SourceRegistry::fork_for_audio()`** (`engine-core`, lihat `docs/architecture.md`) dipanggil di dalam `engine_export` untuk menghasilkan registry audio terpisah dari registry visual sesi yang sedang aktif — `export::export()` butuh keduanya sebagai `&mut` bersamaan, yang tidak mungkin dari satu `SourceRegistry` yang sama.
- **Progress reporting lewat event, bukan polling**: `engine_export` meng-`emit` event custom `"export-progress"` (payload `{handle, frame, total_frames}`) tiap frame video selesai di-encode (closure `on_progress` yang diteruskan ke `export::export()`). Sisi JS dengar lewat `@tauri-apps/api/event`'s `listen()`, difilter berdasar `handle` yang cocok.
- **`EngineClient.exportToFile`** (method baru, opsional di interface `engineClient.ts`) — HANYA diimplementasikan `engineClientTauri.ts` (WASM tidak implement sama sekali, export web tetap 100% jalur terpisah lewat Mediabunny, lihat `ExportButtonWeb.tsx`). Sengaja memakai instance `Engine`/handle yang SAMA dengan yang sudah dipakai untuk setup (register source, load project) — draft pertama sempat membuat handle KEDUA khusus untuk export, ternyata berlebihan dan janggal (butuh objek `EngineClient` palsu untuk reuse helper registrasi), jadi dibatalkan dan diganti pendekatan reuse-handle ini.
- **`ExportButton.tsx` jadi router tipis**: komponen asli (Mediabunny/WebCodecs) di-rename jadi `ExportButtonWeb.tsx`, dan `ExportButton.tsx` baru memilih antara `ExportButtonWeb.tsx`/`ExportButtonTauri.tsx` lewat `lazy()`+`Suspense` + deteksi runtime yang sama (`'__TAURI_INTERNALS__' in window`) — supaya Mediabunny (besar, web-only) tidak pernah ikut ter-bundle/tereksekusi di build Tauri, dan sebaliknya `@tauri-apps/plugin-dialog` tidak ikut ke build web murni. `Dashboard.tsx` tidak berubah, tetap pakai `<ExportButton project={project} />` apa adanya.

## Struktur direktori

```
desktop/
├── src-tauri/
│   ├── Cargo.toml          # Crate `montela-desktop`, TERPISAH dari engine-core
│   │                       # (path dependency), sama pola seperti mobile/rust/
│   │                       # -- engine-core tetap platform-agnostic, tidak
│   │                       # menyeret dependency tauri ke build target WASM.
│   │                       # Fitur `ffmpeg` AKTIF (native, bukan WASM).
│   ├── build.rs            # `tauri_build::build()`, boilerplate standar
│   ├── tauri.conf.json     # devUrl: Vite dev server (localhost:5173),
│   │                       # frontendDist: ../../web/dist (REUSE build web,
│   │                       # bukan build terpisah). TIDAK ADA beforeDevCommand/
│   │                       # beforeBuildCommand -- dicoba awalnya, tapi
│   │                       # tauri-action menjalankan command itu dari ROOT
│   │                       # REPO (bukan dari `desktop/`), jadi path relatif
│   │                       # `--prefix ../../web` salah di CI (lihat run CI
│   │                       # yang gagal). Build web/ (dev server ATAU
│   │                       # `npm run build`) harus dijalankan MANUAL secara
│   │                       # terpisah sebelum `cargo tauri dev`/`tauri build`
│   │                       # -- baik lokal maupun di CI.
│   ├── icons/               # Digenerate dari docs/assets/logo/montela-app-icon.svg
│   │                       # (sama sumber seperti ikon Android), dicommit
│   │                       # sebagai asset statis (bukan build artifact)
│   └── src/
│       ├── main.rs         # Entry point, panggil montela_desktop::run()
│       ├── lib.rs          # Setup Tauri::Builder, daftar semua command
│       └── engine_commands.rs  # #[tauri::command] + EngineRegistry
```

## Dependency sistem (Linux)

Build `desktop/src-tauri` di Linux butuh `libgtk-3-dev`, `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev` (dan transitif-nya) terinstall lewat `apt`. Divalidasi lokal di environment dev ini (`cargo check`/`cargo clippy -- -D warnings`/`cargo build` semua bersih, 147+156 test `engine-core` tetap hijau) — BEDA dari mobile (Android SDK/NDK tidak tersedia lokal sama sekali, validasi sepenuhnya di CI), desktop Linux ternyata BISA divalidasi penuh secara lokal begitu system library ter-install.

`cargo tauri` CLI (untuk `tauri dev`/`tauri build`/`tauri icon`) belum berhasil ter-install lokal (compile time sangat lama, proses ter-interupsi beberapa kali oleh jeda sesi) — tidak krusial, karena `cargo build`/`check`/`clippy` langsung terhadap `desktop/src-tauri` sudah cukup untuk validasi Rust-side; `tauri build` (bundling .deb/.AppImage/.msi/.dmg per OS) akan divalidasi lewat CI (item roadmap berikutnya), sama pola seperti Android APK.

## Menjalankan dev lokal

Karena `tauri.conf.json` TIDAK punya `beforeDevCommand`/`beforeBuildCommand` (lihat catatan di struktur direktori di atas), `web/` harus dijalankan/dibuild manual secara terpisah:

```bash
# Terminal 1: jalankan dev server web/ (port 5173, sesuai devUrl)
cd web && npm run dev

# Terminal 2: jalankan shell desktop, connect ke dev server di atas
cd desktop/src-tauri && cargo tauri dev
```

Untuk build rilis, `web/` di-build dulu (`npm run build`, hasil di `web/dist/`) baru `cargo tauri build` di `desktop/src-tauri/` (sama urutan yang dipakai job CI `desktop`).

## Fase 5.3 — CI build pipeline

✅ selesai. Job `desktop` di `.github/workflows/ci.yml`, matrix 3 OS (`ubuntu-latest`/`windows-latest`/`macos-latest`), pakai `tauri-apps/tauri-action` untuk build+bundle platform-specific (`.deb`/`.AppImage` Linux, `.msi` Windows, `.dmg` macOS). Hasil bundle diupload ke release GitHub "develop" yang SAMA dengan APK Android — dipakai pola idempotent (`gh release view` untuk cek ada/tidak, lalu `create` atau `upload --clobber`), BUKAN delete+recreate seperti sebelumnya, karena sekarang banyak job (desktop x3 + mobile-android) menulis ke release yang sama secara paralel dan delete+recreate akan saling race.

**Bug 1 ditemukan & diperbaiki saat setup CI**: percobaan pertama memakai `beforeBuildCommand: "npm run build --prefix ../../web"` di `tauri.conf.json`, gagal di CI dengan `ENOENT .../web/package.json` — ternyata `tauri-action` menjalankan `beforeBuildCommand` dari **root repo** (bukan dari `desktop/`, walau `projectPath: desktop` di-set), jadi path relatif `../../web` salah arah. Diperbaiki dengan menghapus `beforeDevCommand`/`beforeBuildCommand` sepenuhnya dari config — CI (dan dev lokal) sekarang selalu build `web/` secara eksplisit sebagai step terpisah sebelum memanggil Tauri.

**Bug 2 ditemukan & diperbaiki**: setelah bug 1 diperbaiki, ketiga platform (Linux/Windows/macOS) gagal lagi di step `tauri build` dengan error `ffmpeg-sys-next` tidak menemukan `libavutil` lewat pkg-config. Penyebab: job `desktop` tidak menginstall FFmpeg dev libraries sama sekali (lupa, beda dari job `engine-ffmpeg` yang sudah punya step ini) -- dan `desktop/src-tauri` mengaktifkan fitur `ffmpeg` di `engine-core`. Cara install FFmpeg BEDA per-OS, tidak ada satu command universal:
- **Linux**: `apt-get install libavformat-dev libavcodec-dev ...` -- sama paket seperti job `engine-ffmpeg`, ditemukan lewat pkg-config seperti biasa.
- **Windows**: `vcpkg install ffmpeg:x64-windows` (vcpkg SUDAH PREINSTALLED di runner `windows-latest`, lewat `VCPKG_INSTALLATION_ROOT`) + `vcpkg integrate install`. Ditemukan `ffmpeg-sys-next` TANPA pkg-config sama sekali di MSVC -- build.rs-nya punya jalur deteksi khusus lewat crate `vcpkg` (`try_vcpkg` -> `vcpkg::find_package("ffmpeg")`), otomatis dynamic linking (bukan static) karena fitur `static` tidak diaktifkan di `Cargo.toml`.
- **macOS**: `brew install ffmpeg@7 pkg-config` -- ditemukan lewat pkg-config seperti Linux, `clang` sudah ada default (Xcode Command Line Tools).

Konsekuensi yang BELUM ditangani untuk Windows: dynamic linking berarti `.dll` FFmpeg harus ikut terdistribusi bersama `.msi` installer (ditangani sebagian lewat `vcpkg integrate install`/applocal deployment MSVC linker, tapi belum divalidasi apakah installer akhir benar-benar membawa semua DLL yang dibutuhkan di komputer user yang tidak punya FFmpeg terinstall).

**Bug 3 ditemukan & diperbaiki**: setelah bug 2 diperbaiki, job Linux sukses build TAPI step "Kumpulkan hasil bundle" menghasilkan `dist/` kosong tanpa error (lalu gagal di step upload release karena tidak ada file). Penyebab: `for pattern in ${{ matrix.bundle-glob }}; do ... done` -- pattern-nya TANPA tanda kutip (`*.deb *.AppImage`), dan bash meng-ekspansi `for pattern in *.deb *.AppImage` sebagai GLOB terhadap **current working directory** SEBELUM loop jalan (bukan dipakai sebagai string literal). Karena cwd (root repo) memang tidak punya file `*.deb`/`*.AppImage` di situ, dan `nullglob` aktif, ekspansi itu jadi kosong -- yang bikin SELURUH loop luar tidak pernah jalan sama sekali, diam-diam, tanpa pesan error apa pun. Diperbaiki dengan mengganti seluruh pendekatan: `matrix.bundle-extensions` sekarang cuma daftar ekstensi tanpa wildcard (`"deb AppImage"`, `"msi"`, `"dmg"`), dikumpulkan via `find desktop/src-tauri/target/release/bundle -type f -name "*.${ext}"` -- tidak ada shell glob sama sekali, jadi tidak rentan masalah ekspansi-dini ini.

Bersamaan dengan bug 2, ditemukan juga: job Linux sempat sukses `tauri build` tapi **job macOS gagal total di compile** (`ffmpeg-next` tidak compile, belasan error `E0425`/`E0609`/`E0004` -- `AV_CODEC_ID_V410` tidak ditemukan, field `supported_framerates`/`pix_fmts`/dkk hilang dari struct `AVCodec`). Root cause: Homebrew formula `ffmpeg` default sudah di versi **FFmpeg 9.1** -- satu major version lebih baru dari yang disupport crate `ffmpeg-next 8.1.0` (upstream FFmpeg merombak struct `AVCodec` antara versi 8 dan 9). Diperbaiki dengan memakai formula versioned `ffmpeg@7` (keg-only, `PKG_CONFIG_PATH` diarahkan manual lewat `brew --prefix ffmpeg@7`) alih-alih `ffmpeg` biasa. Linux (`apt-get install ffmpeg`, FFmpeg versi Ubuntu `noble` ~6.x) tidak kena masalah ini -- sudah lama terbukti kompatibel lewat job `engine-ffmpeg`.

**Bug 4 ditemukan & diperbaiki**: setelah bug 1-3 diperbaiki, job Linux & macOS sukses penuh (termasuk upload ke release "develop"), tapi **job Windows gagal dengan error PERSIS SAMA seperti bug 2** (`ffmpeg-next` gagal compile, field `AVCodec` hilang). Root cause: `vcpkg install ffmpeg:x64-windows` ad-hoc juga mengambil port `ffmpeg` dari baseline vcpkg terbaru, yang SAMA SEPERTI Homebrew sudah di versi FFmpeg 9.x.

Percobaan pertama memperbaiki ini (sempat di-commit lalu DIBATALKAN lagi, lihat di bawah) memakai **vcpkg manifest mode**: file `desktop/src-tauri/vcpkg.json` dengan `builtin-baseline` + `overrides` pin `ffmpeg` ke versi port lama yang kompatibel. Ternyata ini JALAN BUNTU total: setelah dua putaran debug lanjutan (commit baseline belum ter-fetch di clone lokal `C:\vcpkg`; lalu versi helper-port `vcpkg-cmake-get-vars` yang direferensikan port `ffmpeg` lama ternyata belum ada di version database manapun), `vcpkg install` akhirnya SUKSES penuh meng-install FFmpeg manifest-mode -- TAPI `ffmpeg-sys-next` tetap gagal menemukannya dengan error `could not read status file updates dir`. Root cause sebenarnya: crate Rust `vcpkg` (dipakai `ffmpeg-sys-next` build.rs lewat `vcpkg::find_package`) **sama sekali tidak paham vcpkg manifest mode** -- cuma tahu layout classic-mode (`<VCPKG_ROOT>/installed/<triplet>/`), sedangkan manifest mode install ke folder lokal `vcpkg_installed/<triplet>/` di sebelah `vcpkg.json`. Jadi walau instalasi vcpkg-nya sendiri berhasil, Rust build script tetap mencari di folder classic-mode yang kosong.

Fix final (manifest mode DIHAPUS seluruhnya, `vcpkg.json` dihapus): pakai **overlay port** classic-mode. File-file port `ffmpeg` versi `8.1.2#3` (8.x terbaru yang match major version `ffmpeg-next 8.1.0`, lebih baru & konsisten daripada `7.1.2` yang dipakai di percobaan manifest-mode) di-`git archive` langsung dari clone `C:\vcpkg` bawaan runner (git-tree `c40aaa40e075d25ef1e812daa7333778890b6b0d`) ke folder overlay sementara, lalu `vcpkg install ffmpeg:x64-windows --overlay-ports=<folder-itu>` -- vcpkg pakai definisi port lokal ini (bukan port default baseline yang sudah 9.x), tapi tetap install dengan classic-mode layout yang dipahami crate `vcpkg`. `git fetch`/`--unshallow` tetap dipertahankan sebelum `git archive`, supaya commit git-tree itu pasti ada di clone lokal.

Pola yang berulang di bug 2 & 4: SEMUA package manager sistem (Homebrew `ffmpeg`, vcpkg port `ffmpeg`) sudah mengarah ke FFmpeg 9.x terbaru, sedangkan `ffmpeg-next` crate (dipinjam dari `engine-core`, versi `8`) belum menyusul. Linux `apt` kebetulan lolos karena paket Ubuntu `noble` masih di versi FFmpeg lebih lama secara default. Ini utang teknis laten -- kalau `ffmpeg-next` di-upgrade ke versi yang support FFmpeg 9 suatu saat nanti, pin `ffmpeg@7`/overlay port `ffmpeg` ini perlu dilepas lagi.

**Pelajaran penting**: crate Rust `vcpkg` (bukan vcpkg CLI-nya sendiri) tidak mendukung manifest mode sama sekali -- kalau suatu saat butuh pin versi vcpkg lagi untuk dependency Rust lain yang pakai crate `vcpkg`, overlay port (bukan manifest `vcpkg.json`) adalah satu-satunya cara yang kompatibel.

Tidak bisa divalidasi penuh lokal untuk Windows/macOS (runner tidak tersedia di environment dev) — sama keterbatasan seperti Android SDK/NDK, divalidasi sepenuhnya lewat CI.

## Yang belum dikerjakan

- `cargo tauri` CLI belum berhasil ter-install lokal (compile time sangat lama, proses ter-interupsi beberapa kali oleh jeda sesi) — tidak krusial untuk validasi (CI pakai `tauri-action` yang install CLI-nya sendiri di runner).
- Auto-update, code signing, notarization macOS — belum dibahas sama sekali, di luar scope MVP.
