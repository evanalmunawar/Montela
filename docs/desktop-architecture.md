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
│   │                       # bukan build terpisah)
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

## Yang belum dikerjakan

- CI job build pipeline (Fase 5 item 3) — akan butuh job per-OS (Tauri bundle platform-specific: `.msi`/`.exe` Windows, `.dmg`/`.app` macOS, `.deb`/`.AppImage` Linux), kemungkinan pakai `tauri-apps/tauri-action` GitHub Action resmi.
- `cargo tauri dev`/`tauri build` belum pernah benar-benar dijalankan sampai selesai (CLI belum terpasang) — perlu divalidasi di CI atau instalasi CLI yang lebih sabar.
- Auto-update, code signing, notarization macOS — belum dibahas sama sekali, di luar scope MVP.
