# Roadmap Montela

Status per 2026-12-03.

## Fase 0 — Fondasi (sedang berjalan)

- [x] Nama & brand: Montela
- [x] Logo (konsep "overlapping clips", varian full color/monochrome/app icon)
- [x] Struktur monorepo
- [x] Skeleton engine Rust (`engine-core`, build ke native + rencana WASM)
- [x] Skeleton web (React + Vite)
- [x] CI dasar (GitHub Actions: build check web & engine)
- [x] Timeline data model (Project/Track/Clip, unit microseconds, validasi overlap)
- [x] Modul media: struktur modular + trait `FrameDecoder` abstrak
- [x] Image decoder (JPEG/PNG/WebP/GIF/BMP, pure Rust, siap WASM)
- [x] Vector decoder (SVG, rasterisasi via resvg, pure Rust, siap WASM)
- [x] Compositor dasar (alpha blending antar track, posisi-berbasis-waktu)
- [x] SourceRegistry — integrasi image/vector ke compositor via source_id, otomatis pilih decoder dari ekstensi file (+ fix bug premultiplied alpha dari resvg)
- [x] Project save/load ke file JSON (format `.montela`), path source media disimpan relatif terhadap folder project
- [x] Sistem keyframe generik (`keyframe.rs`): `AnimatedValue<T>` + easing (Linear/EaseIn/EaseOut/EaseInOut/CubicBezier). Fondasi reusable
- [x] Pasang keyframe ke transform clip (opacity, posisi x/y, scale) — `Transform` di `timeline.rs`, diterapkan di `compositor.rs` saat render. Dievaluasi di waktu relatif clip (ikut saat clip digeser). Backward compatible dengan file project lama (`#[serde(default)]`)
- [x] Pasang keyframe ke speed ramping (kecepatan playback video) — field `speed: AnimatedValue<f64>` di `Clip`, posisi source media dihitung lewat integrasi kurva speed (`AnimatedValue::integrate` + `Clip::source_position_at`), diterapkan di `compositor.rs`. Backward compatible dengan file project lama (`#[serde(default)]`)
- [x] Video decoder via FFmpeg — implementasi nyata (`metadata()` + `decode_at()` dengan seek+decode+scale ke RGBA8) pakai `ffmpeg-next`, di balik feature flag `ffmpeg`. Terhubung ke `SourceRegistry` (otomatis dipilih untuk `.mp4`/`.mov`/`.mkv`). Divalidasi dengan video test nyata (generate via binary ffmpeg), termasuk test end-to-end video+watermark SVG lewat compositor. CI punya job terpisah (`engine-ffmpeg`) yang install dev libs & jalankan test+clippy feature ini
- [x] Setup WASM build pipeline — job CI `engine-wasm` menjalankan `cargo build --target wasm32-unknown-unknown` tiap push (tidak bisa divalidasi lokal di sesi dev ini karena network restriction, lihat decisions.md)
- [x] Shape masking (`mask.rs`) — rect/ellipse (dengan feather & invert) dan custom vector path (SVG) sebagai mask alpha untuk clip. Field `mask: Option<Mask>` di `Clip`, dievaluasi & diterapkan di `compositor.rs` sebelum scale. Backward compatible dengan file project lama (`#[serde(default)]`)
- [x] Track/alpha mask dari clip lain (`MaskShape::Track`) — mode Alpha (alpha channel clip sumber) atau Luma (luminance BT.601), dengan resize otomatis kalau dimensi beda. Didaftarkan sebagai source biasa lewat `SourceRegistry`, sama seperti mask vector
- [x] Group/ungroup clip — field `group_id` di `Clip` + API `Project::group_clips/ungroup/group_members/move_group`, lintas track (video+audio sinkron), `move_group` atomic (divalidasi dulu semua anggota, dibatalkan total kalau ada yang akan overlap dengan clip non-anggota)

## Fase 1 — Web MVP

- [x] Render preview sederhana ke canvas/UI (pakai compositor yang sudah ada) — proof-of-concept end-to-end: refactor decoder image/vector ke bytes-based (native + WASM compatible via `from_bytes`), binding `wasm_api.rs` (`Engine` lewat `wasm-bindgen`, target wasm-pack `bundler`), build pipeline (`wasm-pack` + Vite, job CI `engine-wasm` & `web` validasi full build), komponen `EnginePreview.tsx` gambar hasil render ke `<canvas>`. Belum ada UI timeline sungguhan di atasnya — lihat item berikutnya
- [x] Landing page untuk SEO (bukan langsung masuk ke app editor) — satu domain, beda path (bukan domain/subdomain terpisah): `/` = `Landing.tsx` (SEO-friendly, meta tags di `index.html`), `/dashboard` = `Dashboard.tsx` (app editor, isi App.tsx lama). Routing pakai `react-router-dom` (`BrowserRouter`). Deploy ke Cloudflare Pages butuh `public/_redirects` (SPA fallback, supaya `/dashboard` tidak 404 saat diakses langsung)
- [x] UI timeline dasar (drag-drop clip) — `Timeline.tsx` render track/clip dari `ProjectData`, drag horizontal (pointer events) geser `start_at` clip di track yang sama, snap presisi ke tepi clip tetangga lewat `clampClipStartAt` (`timelineTypes.ts`, mirror `Clip::overlaps` Rust), dengan celah visual antar clip yang menempel pas (hitbox drag vs kotak visual dipisah). `EnginePreview` jadi controlled component, render ulang tiap project berubah. Scope: baru geser dalam track yang sama, belum pindah antar track
- [x] Export video sederhana (satu format output) — `ExportButton.tsx`: render seluruh durasi project frame-by-frame (30fps) lewat `Engine.renderAt()` ke canvas off-screen, encode jadi WebM (VP9) lewat `Mediabunny` (wrapper `CanvasSource`/`Output` di atas WebCodecs API browser native — bukan encoder pihak ketiga seperti ffmpeg.wasm, sesuai prinsip "library sendiri dulu"), trigger download otomatis. Browser tanpa WebCodecs (Safari/Firefox lama) dapat pesan tidak didukung (`webCodecsSupport.ts`)
- [x] Deploy ke `montela.evanalmunawar.my.id` (Cloudflare Pages) — Build command `bash scripts/cf-build.sh` (install rustup+wasm-pack dulu, lihat `docs/architecture.md`), root directory `web`, output `dist`. Terverifikasi jalan: landing page + `/dashboard` + drag timeline semua terkonfirmasi berfungsi di deploy nyata

## Fase 2 — Web fitur lanjutan

- [x] UI timeline multi-track (tambah/hapus track, drag clip antar track) — `Timeline.tsx`: drag vertikal pindah clip ke track lain (deteksi track di bawah kursor lewat bounding rect tiap lane), tetap snap presisi ke tepi clip tetangga di track tujuan (`clampClipStartAt`). Tombol tambah track (Video/Audio/Teks) & hapus track. **Catatan**: ini baru UI/data model saja — engine Rust belum punya decoder audio maupun text rendering (compositor baru handle visual: image/vector/video), jadi track Audio/Text yang ditambah di UI belum menghasilkan apa-apa saat render/export. Lihat 2 sub-item baru di bawah
- [ ] Audio: decoder + mixing multi-track + sinkronisasi ke video
  - [x] Import & decode audio (web) — `audioSources.ts` (decode via Web Audio API `decodeAudioData`, registry in-memory `source_id -> AudioBuffer`, terpisah dari `Engine` WASM karena engine Rust belum punya decoder audio sama sekali), `AudioImport.tsx` (UI upload, tambah clip baru ke track Audio). Clip audio tampil beda warna di `Timeline.tsx` (hijau) dengan nama file asli. **Belum terdengar saat preview/export** — itu 2 sub-item berikutnya
  - [x] Playback preview tersinkron timeline — `PlaybackTransport.tsx`: play/pause + playhead berjalan otomatis (requestAnimationFrame), berhenti sendiri di akhir durasi project (`projectDurationUs`, mirror `Project::duration` Rust). `audioPlaybackScheduler.ts`: jadwalkan semua clip Audio relevan sekali di awal play lewat `AudioBufferSourceNode.start(when, offset, duration)` berbasis `AudioContext.currentTime` (bukan reschedule tiap frame). Sinkron video (clock rAF) vs audio (clock AudioContext) cukup dekat untuk preview MVP, BUKAN sample-accurate permanen — lihat catatan drift di komentar `PlaybackTransport.tsx`
  - [x] Export dengan audio ter-mux — `audioMixdown.ts`: mixdown semua track Audio jadi satu `AudioBuffer` lewat `OfflineAudioContext` (render lebih cepat dari real-time, beda dari `audioPlaybackScheduler.ts` yang real-time untuk preview). `ExportButton.tsx`: buffer hasil mixdown ditambahkan sebagai audio track (codec Opus) lewat Mediabunny `AudioBufferSource`, di-mux bareng video track (VP9) jadi satu file WebM. Kalau tidak ada clip audio sama sekali, audio track di-skip (tetap video-only, tidak error). **Sub-item "Audio" di roadmap Fase 2 ini SELESAI untuk jalur web** — jalur native (FFmpeg, untuk desktop nanti) item terpisah di bawah
  - [x] Audio native (FFmpeg, untuk desktop/mobile) — `engine/engine-core/src/media/audio.rs`: trait `AudioDecoder` + `FfmpegAudioDecoder`, decode seluruh file audio (MP3/WAV/AAC/OGG, dst) jadi PCM seragam (48kHz, stereo, f32 interleaved) siap dicampur. Terpisah dari trait `FrameDecoder` media visual karena audio butuh RANGE sample, bukan satu frame per posisi waktu. Detail teknis & 2 gotcha FFmpeg (channel layout kosong di frame decode, validasi channel_layout frame sendiri oleh `swr_convert_frame`) di `docs/architecture.md`. **Belum diintegrasikan ke `SourceRegistry`/`Compositor`** — masih decoder standalone, integrasi penuh (desktop/mobile mixing) menyusul di Fase 3/4
- [x] Text layer: render teks (posisi/font/warna dasar) ke frame — `media/text.rs`: `TextLayer` (konten, font_size, warna RGBA, alignment, bold/italic) melekat langsung ke `Clip` (field `text: Option<TextLayer>`, mirip `mask`/`transform`), BUKAN lewat `SourceRegistry` seperti media lain. Dirender via SVG `<text>` + `resvg` (pure Rust, WASM-safe), font **Inter** di-embed di binary (SIL OFL, `assets/fonts/`) supaya tidak bergantung font sistem. `compositor.rs` merender teks langsung untuk clip yang punya `text: Some(..)`, skip resolve `source_id` sepenuhnya. `Clip::new_text()` helper untuk bikin clip teks. UI web: `TextEditor.tsx` (form tambah/edit konten, ukuran font, warna, alignment, bold/italic), diklik lewat clip teks di `Timeline.tsx` (`onSelectClip`) untuk mode edit, atau form kosong untuk tambah clip teks baru ke track Text pertama
- [x] Transisi dasar — `transition.rs`: `TransitionIn` (`Crossfade { duration }`/`FadeFromBlack { duration }`, field `Clip::transition_in`) dan `TransitionOut` (`FadeToBlack { duration }`, field `Clip::transition_out`). Clip TIDAK pernah benar-benar overlap di data (`Track::add_clip` tetap menolak overlap) — transisi murni efek visual yang dihitung `compositor.rs` saat clip berada di window durasi transisinya: Crossfade merender clip sebelumnya di track yang sama pada posisi akhirnya lalu blend opacity dengan clip sekarang; FadeFromBlack/FadeToBlack cukup ramping opacity 0↔1 tanpa perlu clip lain. Detail lengkap di `docs/architecture.md`.
- [x] Efek dasar per-clip — `effects.rs`: `Effects` (brightness/contrast/saturation/grayscale/blur, semua `AnimatedValue<f64>` bisa di-keyframe, field `Clip::effects`). Operasi pixel pure-Rust (tanpa dependency baru): box blur dua pass, grayscale/saturation lewat luminance BT.601. Diterapkan di `render_clip_frame()` sebelum scale (sesudah mask). Detail lengkap & urutan penerapan efek di `docs/architecture.md`.
- [x] UI web untuk transisi, efek, dan keyframe editor sederhana — `ClipPropertiesPanel.tsx`: panel yang muncul saat clip Video/Audio dipilih di `Timeline.tsx` (perluasan `onSelectClip`, sebelumnya hanya dipakai clip Teks). Berisi dropdown + input durasi untuk `transition_in`/`transition_out`, dan 5 kontrol efek (brightness/contrast/saturation/grayscale/blur) lewat `KeyframeEditor.tsx` (komponen reusable): slider nilai pada posisi playhead saat ini (relatif terhadap awal clip), daftar titik keyframe yang bisa ditambah/dihapus. Keyframe baru dari UI selalu `easing: Linear` (easing lain tetap valid dibaca kalau sudah ada di data lama). `timelineTypes.ts` menambah tipe mirror JSON untuk `AnimatedValue<T>`/`Keyframe<T>`/`Easing`/`TransitionIn`/`TransitionOut`/`Effects` beserta helper `animatedValueAt` (evaluasi nilai di satu waktu, linear-only, mirror `AnimatedValue::value_at` Rust) dan `identityEffects`. Scope UI keyframe sengaja hanya Effects (bukan Transform/opacity/position/scale) untuk iterasi ini.
- [x] Import gambar (web) — `ImageImport.tsx`: upload PNG/JPG/WebP/GIF/BMP/SVG, bytes mentah disimpan di `imageSources.ts` (registry `source_id -> Uint8Array`, BUKAN decode di JS — decoder gambar/vector sudah ada di Rust/WASM, `media/image.rs`/`media/vector.rs`). Tambah clip baru ke track Video pertama, durasi default 3 detik. `registerAllImageSourcesTo()` dipanggil dari `EnginePreview.tsx` (tiap render ulang, idempotent) dan `ExportButton.tsx` (tiap export, instance `Engine` baru) supaya source baru yang diupload setelah setup awal tetap ter-register ke instance Engine manapun yang aktif.
- [x] Import video (web) — FFmpeg (decoder Rust) native-only, TIDAK bisa compile ke WASM, jadi video di-decode di sisi JS lewat Mediabunny `Input`+`CanvasSink` (`videoSources.ts`, wrapper WebCodecs `VideoDecoder` browser — sumber yang sama persis dipakai `ExportButton.tsx` untuk ENCODE). Supaya clip video tetap dapat SEMUA fitur compositor Rust (mask, transform, transisi, efek keyframe) alih-alih reimplementasi semuanya di JS, dibuat API WASM baru `registerRawRgba` (`media/rawframe.rs`: decoder "pass-through" yang selalu mengembalikan satu frame RGBA yang sudah di-decode di luar; `registry.rs::register_raw_rgba`, `PendingSource::RawRgba`) — `videoFrameRegistration.ts` memanggil ini tiap frame untuk clip video yang aktif di posisi waktu itu, dipanggil dari `EnginePreview.tsx` (tiap render ulang) dan `ExportButton.tsx` (tiap frame export) SEBELUM `renderAt`. Audio di dalam file video (kalau ada) di-extract terpisah lewat `AudioBufferSink` Mediabunny, digabung jadi satu `AudioBuffer` via `OfflineAudioContext`, lalu didaftarkan ke registry audio yang SUDAH ADA (`audioSources.ts::registerPrebuiltAudioBuffer`) sebagai clip Audio tambahan — jadi mixdown/playback audio existing otomatis ikut memprosesnya tanpa perubahan apapun di sana. `VideoImport.tsx`: UI upload MP4/MOV/WebM/MKV, durasi clip dari durasi asli file (beda dari `ImageImport.tsx` yang pakai durasi tetap).
- [ ] Import/baca format template dari aplikasi lain (riset format dulu) — ditunda, lebih relevan setelah software dipakai pengguna nyata
- [x] Export berbagai format/resolusi — `ExportButton.tsx`: dropdown format (MP4/H.264+AAC, WebM/VP9+Opus — `EXPORT_FORMATS`, keduanya didukung Mediabunny tanpa dependency baru) dan resolusi (preset 720p/1080p/4K — `RESOLUTION_PRESETS` — atau custom width/height). Resolusi dikirim langsung ke konstruktor `Engine` WASM (`new Engine(name, width, height)`, sudah menerima width/height sejak awal) jadi tidak perlu perubahan apapun di sisi Rust. Canvas dibuat baru tiap export (bukan reuse via ref) supaya selalu cocok ukuran yang dipilih saat itu.

## Fase 3 — Web jadi editor profesional (dipakai serius, bukan cuma demo)

Disusun dari analisis fitur standar NLE (non-linear editor) modern, gratis maupun berbayar (CapCut, DaVinci Resolve, Shotcut, OpenShot, Kdenlive, Premiere Pro, Final Cut Pro) — fokus ke editing manual klasik (bukan AI-generative). Urutan sub-bagian = urutan prioritas.

### 3.0 — Persistensi & keamanan kerja (prioritas tertinggi)

Gap paling kritis ditemukan saat analisis: project SAAT INI cuma hidup di `useState` React — hilang total kalau refresh/tutup tab, dan tidak ada undo/redo sama sekali. Ini lebih mendasar dari fitur manapun di bawah — tanpa ini, resiko kehilangan kerja membuat software belum layak "dipakai serius" walau fitur editingnya lengkap.

- [x] Simpan project otomatis (autosave ke `localStorage`, debounced 1 detik, dimuat otomatis saat app dibuka lagi — lihat `useProjectHistory.ts`)
- [x] Undo/redo multi-level (riwayat penuh `ProjectData` di `useProjectHistory.ts`; panggilan `onChange` beruntun dalam 500ms, mis. saat drag clip, di-coalesce jadi satu entry supaya undo tetap berguna; tombol Undo/Redo + shortcut Ctrl+Z/Ctrl+Shift+Z di `Dashboard.tsx`)
- [x] Export/import project sebagai file (`.montela` = arsip ZIP via `fflate` berisi `project.json` + semua media asli di `assets/`, beda dari format native Rust yang pakai path relatif ke disk — web tidak punya path file, jadi medianya dibundel langsung supaya file tetap portable; lihat `projectFile.ts`, UI di `ProjectFileControls.tsx`)

### 3.1 — Timeline & manipulasi clip

- [x] Split/cut clip di posisi playhead — `Project::split_clip`/`Clip::split_at` (Rust, `timeline.rs`): memotong `start_at`/`duration`/`source_in` (`source_in` disesuaikan lewat kurva `speed`, bukan cuma offset mentah), reindex keyframe `transform`/`speed`/`effects` lewat `AnimatedValue::split_at` (clip kanan mulai dari nilai animasi persis di titik potong, bukan melompat ke keyframe berikutnya), reset `transition_in`/`transition_out` di batas baru. Diekspos lewat WASM `Engine.splitClip` (`wasm_api.rs`) dan dipanggil dari tombol "Split Clip" di `Dashboard.tsx` (`splitClip.ts`) — aktif hanya kalau playhead ada di DALAM clip terpilih
- [x] Ripple delete (hapus clip + geser otomatis clip sesudahnya di track yang sama, tutup gap) berpasangan dengan "lift" (hapus, sisakan gap) — `deleteClip`/`rippleDeleteClip` (`timelineTypes.ts`, murni TypeScript, tidak lewat WASM karena tidak ada keyframe yang perlu di-reindex), tombol "Delete"/"Ripple Delete" di `Dashboard.tsx`. Ripple SENGAJA hanya menggeser clip di track yang sama (tidak ikut geser track lain) supaya tidak merusak sinkronisasi audio-video antar track
- [x] Snapping saat drag (ke tepi clip tetangga lintas track, playhead, titik 0) — `collectSnapTargets`/`snapStartAt` (`Timeline.tsx`), radius snap 8px dikonversi ke microseconds. Snap diterapkan ke KEDUA ujung clip (awal & akhir, bukan cuma `start_at`) sebelum hasilnya di-clamp lewat `clampClipStartAt` yang sudah ada (urutan: snap dulu untuk "menempel", clamp belakangan supaya tetap valid/tidak overlap)
- [x] Multi-select clip untuk operasi massal (hapus/ripple delete/geser bersama) — logic murni TypeScript (`bulkSelect.ts`: `bulkDeleteClips`/`bulkRippleDeleteClips`/`moveBulkSelection`, mirror pola `groupClips.ts` tapi seleksi SEMENTARA, tidak pernah ditulis ke `ProjectData` — beda dari `group_id` yang permanen). Seleksi lewat "Mode Pilih Banyak" (tombol toggle di `Dashboard.tsx`), BUKAN Shift/Ctrl+klik — supaya jalan juga di layar sentuh (tidak ada modifier key di mobile): sekali mode aktif, tap/klik clip APAPUN langsung toggle masuk/keluar seleksi (`Timeline.tsx`: `bulkSelectionMode`/`bulkSelection`/`onToggleBulkSelection`, drag salah satu anggota terpilih menggeser SEMUA anggota bersama lewat `BulkDragState`, mirip drag grup — horizontal murni, atomik, tanpa pindah track/snapping)
- [x] Lock & mute/hide per track — 3 field baru di `Track` (Rust, `timeline.rs`): `locked`/`muted`/`hidden`, semua `#[serde(default)]` supaya file project lama tetap valid. `locked` murni UI (`Timeline.tsx`: `handlePointerDown` skip kalau track terkunci, klik untuk buka editor tetap jalan lewat `onClick` terpisah) — tidak menyentuh Rust/compositor sama sekali. `hidden` dicek di `compositor.rs::render_at` (skip seluruh track dari compositing, berlaku utk preview MAUPUN export karena keduanya lewat fungsi yang sama). `muted` TIDAK dicek di Rust (tidak ada mixdown audio di engine) — dicek di `audioMixdown.ts` (export) dan `audioPlaybackScheduler.ts` (preview realtime). UI: 2-3 tombol toggle (🔒/🔇 atau 🔒/👁 tergantung jenis track) di header tiap track, track hidden diredupkan (opacity) secara visual
- [x] Reorder track (z-order/layer depan-belakang) — murni TypeScript (`moveTrack` di `timelineTypes.ts`, geser index track di array `tracks`), TANPA perubahan Rust/WASM sama sekali: `track_index` (cache lookup Rust) di-rebuild otomatis dari urutan `tracks` tiap kali project JSON di-deserialize ulang (`rebuild_index()` di `timeline.rs`), jadi urutan array baru dari TypeScript langsung aman dipakai compositor (index lebih tinggi = digambar lebih atas). UI: tombol ▲▼ di header tiap track (`Timeline.tsx`), disabled di batas atas/bawah
- [x] UI pilih & group/ungroup clip di timeline — logic (`groupClips`/`ungroupClips`/`moveGroup`) diimplementasi ulang murni di TypeScript (`groupClips.ts`, mirror `group_clips`/`ungroup`/`move_group` Rust Fase 0; tidak lewat WASM karena sesederhana baca/tulis `group_id` + geser `start_at`, tanpa keyframe). UI: Ctrl/Cmd+klik clip di `Timeline.tsx` untuk memilih beberapa clip (highlight kuning), tombol "Group"/"Ungroup" di `Dashboard.tsx`. Clip yang sudah jadi anggota grup (outline putih putus-putus) otomatis ikut bergeser bersama saat salah satu anggotanya di-drag (grup sengaja tidak mendukung pindah track/snapping saat drag, demi kesederhanaan)

### 3.2 — Transform & layer lanjutan

- [x] Rotasi objek (video/gambar/teks/shape) + [x] Anchor point custom + [x] UI web untuk transform — dikerjakan sekaligus (saling terkait erat):
  - `Transform` (timeline.rs) dapat 3 field baru: `rotation: AnimatedValue<f64>` (derajat, searah jarum jam), `anchor_x`/`anchor_y: AnimatedValue<f64>` (fraksi 0.0..=1.0 dari lebar/tinggi frame, BUKAN pixel). Default anchor SENGAJA (0.0, 0.0) — pojok kiri-atas, bukan (0.5, 0.5) tengah yang lebih intuitif — supaya project LAMA (`position_x`/`position_y` sejak Fase 0) tetap identik posisinya (breaking change dihindari, lihat komentar `default_anchor()`). Semua 3 field baru `#[serde(default)]`.
  - `compositor.rs::apply_transform`: scale dulu (seperti sebelumnya), lalu kalau `rotation != 0` di-rotate (nearest-neighbor, inverse mapping) di sekitar titik anchor (dalam pixel di frame yang sudah di-scale), menghasilkan frame baru berukuran bounding-box rotasi (supaya sudut tidak terpotong) + posisi anchor baru di frame itu (`AnchorOffset`). `render_at` memakai `AnchorOffset` untuk menghitung offset `blend_onto` yang benar: `position_x/y` selalu menunjuk titik ANCHOR (bukan pojok kiri-atas), supaya rotasi "berputar di tempat" alih-alih melompat posisinya saat rotation diubah dari 0.
  - Web: `TransformData` dideklarasikan eksplisit di `timelineTypes.ts` (sebelumnya cuma lewat index signature `ClipData`), sama pola seperti `EffectsData`. UI baru di `ClipPropertiesPanel.tsx`: section "Transform (keyframeable)" dengan 6 `KeyframeEditor` (posisi X/Y, scale, rotasi, anchor X/Y) — pola identik section Effects yang sudah ada.

### 3.3 — Audio

- [x] Volume per-clip (keyframeable) + [x] Fade in/out lewat handle drag — dikerjakan sekaligus (fade adalah kasus khusus keyframe volume: 2 keyframe naik dari 0 di awal / turun ke 0 di akhir, BUKAN field durasi terpisah):
  - `Clip.volume: AnimatedValue<f64>` (timeline.rs, default 1.0, `#[serde(default)]`) — field DATA MURNI, TIDAK dipakai `compositor.rs` sama sekali (tidak ada audio mixdown di Rust, sama seperti `Track::muted`). Ikut di-reindex oleh `Clip::split_at` (split di tengah fade tetap akurat).
  - Web: `scheduleVolumeGain` (`audioMixdown.ts`, dipakai bersama oleh `audioPlaybackScheduler.ts`) menjadwalkan `GainNode.gain` lewat `setValueAtTime`/`linearRampToValueAtTime` mengikuti keyframe volume — disisipkan antara `source` dan `destination` baik di export (`OfflineAudioContext`) maupun preview realtime.
  - `audioFade.ts` (baru): `setFadeIn`/`setFadeOut` menyisipkan/mengubah keyframe volume di awal/akhir clip; `detectFadeInUs`/`detectFadeOutUs` membaca durasi fade saat ini dari keyframe yang ada (untuk posisi handle).
  - UI: 2 handle segitiga kecil di pojok kiri-bawah/kanan-bawah tiap clip Audio (`Timeline.tsx`, drag state terpisah `FadeDragState`) + section "Volume (keyframeable)" di `ClipPropertiesPanel.tsx` untuk edit manual keyframe.
- [x] Mute per track audio — sudah selesai bareng item "Lock & mute/hide per track" di 3.1 (lihat `Track::muted`, dicek di `audioMixdown.ts`/`audioPlaybackScheduler.ts`)
- [x] Solo per track audio (bisukan SEMUA track audio LAIN selain yang di-solo — beda dari mute biasa yang cuma membisukan track itu sendiri):
  - `Track.solo: bool` baru (timeline.rs, default `false`, `#[serde(default)]`) — pola identik `Track::muted`: field data murni, TIDAK dipakai `compositor.rs` (visual tidak terpengaruh), hanya dicek di sisi audio.
  - `TrackData.solo` (timelineTypes.ts) + helper `isTrackAudible(track, allTracks)`: kalau ADA track dengan `solo === true` di project, hanya track yang di-solo yang audible (abaikan `muted` track lain); kalau TIDAK ADA track yang di-solo sama sekali, berlaku aturan lama (audible kecuali `muted`).
  - `audioMixdown.ts` dan `audioPlaybackScheduler.ts` dipindah dari cek `track.muted` manual ke `isTrackAudible(track, project.tracks)` supaya solo & mute konsisten di export maupun preview realtime.
  - UI: tombol toggle solo (🎙️/🎧) baru di header track Audio (`Timeline.tsx`), di sebelah tombol mute, pakai pola toggle flag yang sama (`handleToggleTrackFlag`).
- [x] Waveform display di timeline — murni visual sisi web, tidak ada perubahan Rust:
  - `AudioWaveform.tsx` (baru): komponen React yang baca `AudioBuffer` dari `audioSources.ts` (TIDAK decode ulang) dan menggambar waveform ke `<canvas>`, mencampur semua channel jadi mono (rata-rata min/max per kolom), hanya rentang `[source_in, source_in+duration)` yang dipakai clip ini (konsisten dengan `audioMixdown.ts`), di-scale pakai `devicePixelRatio` supaya tajam di layar HiDPI.
  - `Timeline.tsx`: `<AudioWaveform>` dirender sebagai overlay absolute di dalam tiap clip Audio, DI BAWAH teks nama clip & handle fade (stacking order lewat urutan markup), `pointer-events: none` supaya tidak mengganggu drag/klik/fade-handle clip.
  - Murni dekoratif: tidak memengaruhi data project atau audio mixdown sama sekali.

### 3.4 — Export lanjutan

- [ ] Preset aspect ratio per-platform (9:16 TikTok/Reels/Shorts, 1:1 Instagram feed, 16:9 YouTube) — dibangun di atas preset resolusi yang sudah ada (Fase 2)

### 3.5 — Ditunda (dicatat, bukan prioritas sekarang)

- Blending modes (Multiply/Screen/Overlay/dll, di luar alpha blend biasa)
- Nested sequences
- Chroma key
- 3-point editing / rolling edit dari source player
- Color wheels 3-way (lift/gamma/gain) & 3D LUT — versi dasar (brightness/contrast/saturation) sudah ada sejak Fase 2
- Animated text presets & title templates (teks dasar sudah ada sejak Fase 2)
- Auto-caption/speech-to-text (masuk kategori AI-generative, di luar scope editing manual)
- Audio ducking otomatis
- Proxy/preview rendah untuk editing lancar di file besar/4K (optimisasi performa, bukan fungsional)
- Keyboard shortcuts (menyusul setelah fitur inti ada)
- Import/baca format template dari aplikasi lain (lihat item Fase 2 — tetap ditunda sampai ada pengguna nyata)

## Fase 4 — Mobile (Android)

- [ ] Riset binding Rust engine ke Android (FFI/uniffi)
- [ ] UI mobile dasar
- [ ] Build pipeline via GitHub Actions

## Fase 5 — Desktop

- [ ] Integrasi engine ke Tauri
- [ ] UI desktop (reuse sebagian komponen web bila memungkinkan)
- [ ] Build pipeline via GitHub Actions

---

Catatan: roadmap ini akan berubah seiring progress. Keputusan teknis detail dicatat terpisah di `/docs/decisions.md`.
