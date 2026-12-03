# Arsitektur Montela

## Gambaran umum

Montela adalah video editor profesional gratis, dibangun dari nol dengan engine custom. Monorepo ini berisi semua platform: web, mobile, dan desktop.

```
montela/
├── engine/     # Core engine (Rust) — timeline, compositing, rendering
├── web/        # Aplikasi web (React + Vite)
├── mobile/     # Aplikasi Android (belum dimulai)
├── desktop/    # Aplikasi desktop (belum dimulai, rencana: Tauri)
├── docs/       # Dokumentasi & catatan teknis
└── .github/    # CI/CD workflows
```

## Urutan pengembangan

1. **Web** — platform pertama, fokus awal
2. **Mobile (Android)** — setelah web stabil
3. **Desktop** — terakhir, dibangun via GitHub Actions (bukan build lokal, karena keterbatasan hardware dev)

## Prinsip inti

- **Engine custom dari nol.** Tidak meniru aplikasi lain (CapCut, Alight Motion, Filmora). Dukungan membaca format template dari aplikasi lain (interoperabilitas) diperbolehkan selama tidak menyalin kode/aset berhak cipta mereka.
- **Library sendiri dulu, pihak ketiga kalau terpaksa.** Prioritas membangun komponen sendiri; baru pakai library eksternal kalau memang tidak feasible dibangun sendiri dalam waktu wajar.

## Engine (Rust)

- Satu codebase Rust (`/engine/engine-core`) dipakai di semua platform:
  - **Web**: dikompilasi ke WASM lewat `wasm-pack` (target `bundler` — modul siap pakai begitu diimpor, tidak ada `init()`/default export), API publik diekspos lewat `wasm_api.rs`
  - **Desktop**: native binary, diintegrasikan lewat Tauri
  - **Mobile**: via FFI (rencana: `uniffi` atau binding manual)
- Alasan pilih Rust: performa mendekati native, memory-safe (penting untuk project solo jangka panjang), ekosistem graphics/video sudah cukup matang (`wgpu`, `symphonia`, dll) untuk dipakai sebagai fondasi tanpa menulis semuanya dari nol-nol.

### Struktur modul engine-core

- `timeline.rs` — model data `Project` → `Track` → `Clip`, unit waktu microseconds
- `media/` — decoder per jenis media, semua mengimplementasikan trait `FrameDecoder`:
  - `source.rs` — tipe umum (`Frame`, `MediaMetadata`, dst) & trait `FrameDecoder`
  - `image.rs` — JPEG/PNG/WebP/GIF/BMP (pure Rust). `from_bytes()` adalah konstruktor inti (WASM-safe, tidak sentuh filesystem); `new(path)` adalah wrapper native-only (`#[cfg(not(target_arch = "wasm32"))]`) yang `fs::read` lalu delegasi ke `from_bytes`
  - `vector.rs` — SVG, rasterisasi ke ukuran target (pure Rust). Pola bytes-vs-path sama seperti `image.rs`: `from_bytes()` inti, `new(path)` native-only
  - `video.rs` — MP4/MOV/MKV via FFmpeg (`ffmpeg-next`, native only, di belakang feature flag `ffmpeg`). `metadata()` baca dimensions/duration/frame_rate dari video stream terbaik; `decode_at()` seek ke posisi microseconds terdekat lalu decode maju sampai menemukan frame dengan PTS yang tepat, convert ke RGBA8 (`AV_PIX_FMT_RGBA`, straight alpha — sudah sesuai kontrak `Frame.rgba` tanpa perlu unpremultiply seperti `vector.rs`) lewat `swscale`. `SourceRegistry` otomatis memilih decoder ini untuk ekstensi `.mp4`/`.mov`/`.mkv` saat feature `ffmpeg` aktif; tanpa feature itu (target WASM web), ekstensi video dikenali tapi `resolve()` mengembalikan `None` sampai decoder pengganti untuk web (WebCodecs, rencana) ada.
  - `registry.rs` — `SourceRegistry`, implementasi `SourceResolver` yang memetakan `source_id` ke sumber data dan otomatis memilih decoder yang tepat dari ekstensinya. Dua cara registrasi lewat `PendingSource`: `Path` (native-only, `register(source_id, path)`, baca dari disk saat `resolve()`) dan `Bytes` (universal, `register_bytes(source_id, extension, bytes)` — satu-satunya opsi di WASM karena browser tidak punya filesystem)
- `compositor.rs` — menggabungkan frame dari beberapa track pada satu posisi waktu jadi satu output frame (alpha blending, track atas menumpuk track bawah). Tidak terikat ke jenis decoder tertentu — pencarian decoder per source diserahkan ke pemanggil lewat trait `SourceResolver`.
- `project_file.rs` — save/load `Project` ke/dari file JSON (format `.montela`). Path source media disimpan relatif terhadap lokasi file project (bukan absolut), supaya folder project bisa dipindah/dicopy ke komputer lain tanpa merusak referensi media. Saat load, `SourceRegistry` langsung dibangun ulang dari daftar source yang tersimpan. Native-only (`#[cfg(not(target_arch = "wasm32"))]`) karena memanggil `SourceRegistry::register` (path-based) — browser tidak punya filesystem. Untuk web, lihat `wasm_api.rs`: `loadProjectJson`/`projectJson` lewat string JSON + `registerSource` lewat bytes in-memory
- `wasm_api.rs` — lapisan binding `#[wasm_bindgen]` yang diekspos ke JS/web, struct `Engine` (bukan akses langsung ke `Project`/`Compositor`/`SourceRegistry` dari JS): `loadProjectJson`/`projectJson` (serialize/deserialize `Project` lewat string JSON), `registerSource` (daftarkan source lewat bytes, bukan path), `renderAt` (render satu frame di posisi microseconds tertentu lewat `Compositor`, kembalikan RGBA bytes), `outputWidth`/`outputHeight`/`duration`. Error pakai `String` (bukan `JsError`) di semua method publik, supaya tetap bisa dites native lewat `cargo test` biasa (`JsError::new()` panic di luar runtime JS/WASM nyata) sekaligus otomatis jadi JS exception oleh wasm-bindgen
- `keyframe.rs` — fondasi animasi generik: `AnimatedValue<T>` (kumpulan `Keyframe<T>` terurut waktu) + `Easing` (Linear/EaseIn/EaseOut/EaseInOut/CubicBezier custom). Generik lewat trait `Interpolate`, supaya properti apa pun (opacity, posisi, scale, multiplier speed ramping) bisa dianimasikan tanpa duplikasi logic interpolasi.
- `Transform` (di `timeline.rs`) — opacity/position_x/position_y/scale sebagai `AnimatedValue<f64>`, melekat ke tiap `Clip`. Dievaluasi di `compositor.rs` memakai **waktu relatif terhadap awal clip** (bukan waktu absolut project), supaya animasi ikut bergeser kalau clip dipindah di timeline. Default `Transform::identity()` untuk clip yang belum di-keyframe, dan field ini `#[serde(default)]` di `Clip` supaya file project lama (sebelum fitur ini ada) tetap bisa dibuka.
- **Speed ramping** (kecepatan playback video) — field `speed: AnimatedValue<f64>` di `Clip` (`timeline.rs`), multiplier terhadap kecepatan normal (1.0 = normal, 2.0 = 2x lebih cepat, 0.5 = slow motion). Berbeda dari `Transform`: speed adalah *rate*, bukan nilai absolut, sehingga untuk tahu posisi di source media pada suatu waktu timeline, kurva speed harus **diintegrasikan** dari awal clip, bukan sekadar dibaca langsung (`value_at`). Diimplementasikan lewat `AnimatedValue<f64>::integrate()` (`keyframe.rs`), numerical integration (Riemann sum/trapesium, 64 langkah) karena kurva easing custom (CubicBezier) tidak selalu punya antiturunan tertutup. Dipakai lewat `Clip::source_position_at()`, yang dipanggil `compositor.rs` saat `render_at()` menggantikan kalkulasi posisi source linear yang lama. Default konstan 1.0x untuk clip yang belum di-keyframe speed-nya, `#[serde(default = "default_speed")]` untuk backward compatibility dengan file project lama.

**Kontrak format piksel**: semua `Frame.rgba` di seluruh engine memakai *straight alpha* (RGB tidak dikalikan alpha), bukan premultiplied. Decoder yang sumbernya memakai representasi lain (seperti `tiny_skia`/resvg yang premultiplied) wajib dikonversi sebelum dikembalikan sebagai `Frame` — lihat `docs/decisions.md` untuk kasus nyata yang pernah ditemukan.

- `mask.rs` — masking: menyembunyikan sebagian area sebuah clip lewat bentuk tertentu. `Mask` (field opsional `mask: Option<Mask>` di `Clip`) mendukung 4 jenis `MaskShape`: `Rect` (dengan opsional rounded corner), `Ellipse`, `Vector` (custom path dari file SVG, di-resolve lewat `SourceResolver` yang sama seperti source media clip biasa — jadi mask vector harus didaftarkan sebagai source lewat `SourceRegistry::register`), dan `Track` (track/alpha matte: memakai clip LAIN sebagai sumber mask, mirip track matte di After Effects/Premiere — mode `Alpha` pakai alpha channel clip sumber, mode `Luma` pakai luminance BT.601-nya; frame sumber di-resize nearest-neighbor kalau dimensinya beda). Geometri shape (`ShapeGeometry`: x/y/width/height) pakai `AnimatedValue<f64>` yang sama seperti `Transform`, jadi mask-nya sendiri bisa di-keyframe (mis. untuk efek reveal). Mendukung `invert` (balik area yang di-mask) dan `feather_px` (transisi halus di tepi, lewat signed-distance-field sederhana untuk rect/ellipse — tidak berlaku untuk Vector/Track). Dievaluasi jadi `AlphaMask` (buffer grayscale 0..255) oleh `evaluate_mask()`, lalu `apply_mask()` mengalikannya ke alpha channel `Frame` — diterapkan di `compositor.rs` pada frame ASLI clip (sebelum scale), karena geometri mask relatif terhadap dimensi source frame, konsisten dengan `position_x/y` pada `Transform`. `#[serde(default)]` di `Clip` (default `None`) untuk backward compatibility dengan file project lama.
  - Keterbatasan `Track` mask saat ini: clip mask di-decode langsung pakai `relative_time` clip yang DI-MASK, belum memakai `source_in`/`speed` milik clip mask itu sendiri — cukup untuk kasus umum (clip mask dari awal source, tanpa speed ramping sendiri), dukungan penuh adalah peningkatan lanjutan.
- **Grouping** (`Project` di `timeline.rs`) — field `group_id: Option<Id>` di `Clip` menandai clip-clip yang tergabung satu grup (boleh lintas track, mis. video+audio sinkron). API di `Project`: `group_clips(group_id, refs)` (bentuk grup baru dari daftar `(track_id, clip_id)`, minimal 2, gagal total kalau ada referensi tidak valid atau `group_id` sudah dipakai), `ungroup(group_id)` (lepas semua anggota), `group_members(group_id)` (query anggota), dan `move_group(group_id, delta)` (geser semua anggota bersama sebesar `delta` microseconds). `group_id` diberikan oleh pemanggil (bukan di-generate di sini), konsisten dengan pola ID di seluruh engine (`Clip::new`, `Track::new`, dst semuanya menerima ID dari luar). `move_group` **atomic**: divalidasi dulu semua anggota bisa pindah tanpa bertumpuk dengan clip NON-anggota di track yang sama — kalau satu saja gagal, seluruh operasi dibatalkan (tidak ada clip yang berubah posisi sama sekali). Anggota grup yang sengaja bertampalan waktu di track berbeda (clip video+audio sinkron) tidak saling memblokir satu sama lain. Grouping murni konsep timeline/UI, tidak memengaruhi compositor/rendering sama sekali. `#[serde(default)]` di `Clip` (default `None`) untuk backward compatibility.

Pola yang dipakai konsisten: setiap "kemampuan" (decode, composite) didefinisikan sebagai trait, supaya lapisan di atasnya (timeline, UI, render pipeline) tidak bergantung pada implementasi konkret. Ini juga yang memudahkan penggantian decoder video native (FFmpeg) dengan WebCodecs di web nanti tanpa mengubah compositor atau timeline.

## Web (React + Vite)

- Vite dipilih (bukan Next.js) karena bagian app editor (timeline, compositing, render) adalah aplikasi app-like (seperti Figma/CapCut web), bukan halaman yang butuh SSR.
- React untuk ekosistem UI kompleks (timeline drag-drop, virtualized list, state management berat).
- Web punya landing page untuk SEO (bukan langsung masuk ke app editor) — **satu domain, beda path**, bukan domain/subdomain terpisah: `montela.evanalmunawar.my.id/` = landing (`Landing.tsx`), `montela.evanalmunawar.my.id/dashboard` = app editor (`Dashboard.tsx`). Routing client-side pakai `react-router-dom` (`App.tsx` jadi router shell berisi `<BrowserRouter>`/`<Routes>`). Karena ini SPA (bukan SSR), deploy ke Cloudflare Pages perlu `web/public/_redirects` (`/* /index.html 200`) supaya path seperti `/dashboard` tidak 404 saat diakses langsung (reload, direct link) — Cloudflare Pages harus tetap serve `index.html` dan biarkan react-router yang menentukan halaman mana yang dirender.
- Engine Rust dikompilasi ke WASM lewat `wasm-pack` (lihat bagian Engine di atas), dibuild sebagai langkah terpisah sebelum `vite build` (`npm run build:wasm`). Hasil build (`web/src/wasm/*.js`/`*.wasm`) adalah build artifact, tidak dicommit — kecuali `montela_engine.d.ts` (placeholder type declaration, ditimpa wasm-pack tiap build nyata, lihat komentar di file itu & di `.gitignore`).
- **Export video** (`ExportButton.tsx`) — render seluruh durasi project frame-by-frame (fixed 30fps untuk MVP) lewat `Engine.renderAt()` ke canvas off-screen (instance `Engine` terpisah dari yang dipakai `EnginePreview`, supaya render-semua-frame yang berat tidak bentrok dengan preview real-time), lalu encode jadi WebM (codec VP9, + Opus kalau ada audio — lihat poin Audio di bawah) lewat **Mediabunny** (`CanvasSource`/`AudioBufferSource` + `Output` + `BufferTarget`). Mediabunny di sini hanya berperan sebagai *muxer* (pembungkus container WebM di atas chunk yang sudah di-encode) — encoding videonya sendiri memakai **WebCodecs API**, API encoder native browser (bukan library encoder pihak ketiga seperti ffmpeg.wasm yang ~20-30MB dan CPU-only), konsisten dengan prinsip "library sendiri dulu, pihak ketiga kalau terpaksa". Konsekuensi: browser tanpa WebCodecs (Safari/Firefox versi lama) tidak bisa export — dicek lewat `webCodecsSupport.ts` (`'VideoEncoder' in window`) sebelum tombol export aktif.
- **Audio (jalur web)** — engine Rust BELUM punya decoder audio sama sekali (compositor hanya handle visual: image/vector/video via FFmpeg, yang tidak bisa dikompilasi ke WASM), jadi audio di web ditangani murni di sisi JS lewat Web Audio API, terpisah dari `Engine` WASM:
  - `audioSources.ts` — registry in-memory `source_id -> AudioBuffer`, decode via `AudioContext.decodeAudioData` (`registerAudioSource`, dipakai `AudioImport.tsx` untuk UI upload file audio).
  - `audioPlaybackScheduler.ts` — untuk **preview** (`PlaybackTransport.tsx`): jadwalkan semua clip Audio relevan SEKALI di awal play lewat `AudioBufferSourceNode.start(when, offset, duration)` berbasis `AudioContext.currentTime` (real-time, bukan reschedule tiap frame). Video (clock rAF) dan audio (clock AudioContext) mulai dari referensi waktu yang sama saat play ditekan — cukup sinkron untuk preview MVP, bukan sample-accurate permanen (bisa drift sedikit untuk durasi play yang panjang).
  - `audioMixdown.ts` — untuk **export** (`ExportButton.tsx`): mixdown semua track Audio jadi satu `AudioBuffer` utuh lewat `OfflineAudioContext` (render lebih cepat dari real-time, bukan mengikuti jam asli seperti scheduler preview), lalu buffer itu ditambahkan sebagai audio track (Opus) di `Output` Mediabunny, di-mux bareng video track jadi satu file WebM. Kalau tidak ada clip audio sama sekali, audio track di-skip (export tetap video-only).
  - Jalur native (FFmpeg, untuk desktop nanti) belum dikerjakan — akan mengikuti pola `FfmpegVideoDecoder` di `media/video.rs` (`FfmpegAudioDecoder` dengan `MediaType::Audio`), tapi itu pekerjaan terpisah di masa depan.

## Build & deployment

- Build web dan dokumentasi ke-host di `montela.evanalmunawar.my.id` (subdomain, bukan domain terpisah untuk saat ini), lewat **Cloudflare Pages** (Git integration, auto-deploy tiap push ke `main`).
  - Root directory: `web`. Build output directory: `dist`.
  - Build command: `bash scripts/cf-build.sh` (BUKAN `npm run build` langsung) — environment build Cloudflare Pages tidak punya Rust/wasm-pack terpasang secara default, padahal `npm run build` butuh itu (step `build:wasm`, lihat `package.json`). Script `web/scripts/cf-build.sh` install rustup + target `wasm32-unknown-unknown` + wasm-pack dulu (pola sama seperti di `.github/workflows/ci.yml`, sudah terbukti jalan di CI), baru menjalankan `npm run build` seperti biasa.
  - Butuh `web/public/_redirects` (lihat poin landing page di atas) supaya routing SPA (`/dashboard`) tidak 404.
- Build mobile/desktop dijalankan lewat **GitHub Actions**, bukan lokal, karena keterbatasan resource komputer development.

## Status saat ini

Lihat `/docs/roadmap.md` untuk progress detail per platform.
