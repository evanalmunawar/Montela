# Catatan Keputusan Teknis

Log keputusan penting dan alasannya, supaya tidak perlu dijelaskan ulang nanti.

## 2026-12-31 — Suara preview di app Flutter

- Campuran dibuat `audio_mixer::mixdown` di engine, diputar dari Rust: AAudio (`ndk`) di Android, `cpal` di Linux dan Windows. `cpal` tidak dipakai di Android karena butuh konteks Java yang tidak tersedia lewat `dart:ffi`.
- Posisi suara jadi jam preview supaya gambar sinkron.
- Batasan: campuran dibuat untuk seluruh proyek tiap kali putar (decode di-cache); proyek panjang akan boros memori, perlu dicampur bertahap nanti.

## 2026-12-30 — UI pindah ke Flutter; logika editing ke `editor-core`

- UI Android, Linux, dan Windows akan ditulis sekali dalam Flutter (dipanggil lewat `dart:ffi` ke crate `engine/app-ffi`; `flutter_rust_bridge` tidak dipakai supaya tidak perlu pembangkit kode). Editor Kotlin tetap dipakai dan tidak diubah sampai Flutter setara.
- Aturan timeline (magnet, rapat otomatis, potong, pindah baris, kecepatan, undo) disalin ke crate `engine/editor-core`. Format proyek sama dengan editor Android; field yang tidak diurus dibawa utuh.
- Field engine (`transform`, `volume`, `style`, `fill`, `reveal`, `stroke_width`) diturunkan dari `ui_*` saat render/simpan (`Document::to_engine_json`), bukan di tiap aksi edit. Belum dipindah: teks, gaya, isi, dan bentuk hanya bisa dibawa utuh dan digeser saat dipotong; aksi untuk mengubahnya menyusul bersama UI Flutter.
- CI: FFmpeg Android di-cache (`.github/scripts/build-ffmpeg-android.sh`), build macOS dimatikan.

## 2026-12-14 — Fase 6 (export native): encoder & strategi muxing

- **Encoder video+audio**: pakai `ffmpeg-next` (crate yang SAMA PERSIS dengan yang sudah dipakai `FfmpegVideoDecoder`/`FfmpegAudioDecoder`) — bukan dependency baru. Codec H.264 (libx264) untuk video, AAC untuk audio. Alasan: sudah jadi dependency wajib untuk decode di semua platform native (desktop/mobile), jadi tidak menambah beban build/binary size, dan behavior encode-decode konsisten (1 library, bukan 2 potensial berbeda versi/implementasi).
- **Muxing**: `ffmpeg-next::format::context::output` (`format::output(path)` → `add_stream`/`write_header`/`write_interleaved`/`write_trailer`) — mux video+audio jadi satu file MP4 (container tunggal dulu, bukan pilihan format seperti web MP4/WebM; bisa ditambah nanti kalau dibutuhkan).
- **Pola kerja** (dikonfirmasi lewat source `ffmpeg-next` 8.1.0 `examples/transcode-x264.rs` & `transcode-audio.rs`, API resmi crate — bukan reverse-engineering): per frame, `encoder.send_frame()` → loop `encoder.receive_packet()` → `packet.rescale_ts()` (time_base encoder ke time_base stream output) → `packet.write_interleaved()`. Dibungkus `octx.write_header()` di awal dan `octx.write_trailer()` + flush encoder (`send_eof()`) di akhir.
- **Beda dari contoh resmi (yang transcode file ke file)**: tidak ada decoder di jalur ini — source frame video sudah RGBA8 mentah dari `Compositor::render_at` (bukan dari decode file), dan source audio sudah PCM f32 interleaved dari `audio_mixer::mixdown` (bukan dari decode file). Jadi tidak perlu tahap decode sama sekali, langsung convert format:
  - Video: RGBA8 → YUV420P (format yang dibutuhkan H.264) lewat `software::scaling::Context` (SAMA fungsi yang sudah dipakai `FfmpegVideoDecoder` untuk arah sebaliknya, YUV→RGBA).
  - Audio: f32 interleaved → format yang diminta encoder AAC (biasanya `fltp`, planar) lewat `software::resampling::Context`.
- **Scope iterasi pertama**: modul baru `export.rs` di `engine-core`, fungsi murni (loop render + mixdown + encode + mux ke file), BELUM terhubung ke Tauri command atau mobile/uniffi (itu 2 item roadmap Fase 6 berikutnya) — supaya logic inti teruji independen dulu sebelum dipasang ke permukaan API platform manapun.
- **2 bug PRE-EXISTING ditemukan & diperbaiki saat implementasi** (bukan regresi dari modul export, tapi baru benar-benar "kena" di sini karena export adalah pemanggil pertama yang sampling sistematis seluruh durasi, termasuk track Audio sungguhan dan posisi dekat akhir file):
  1. **`compositor.rs::render_at` tidak pernah skip track `TrackKind::Audio`** — track Audio diperlakukan sama seperti track visual, mencoba resolve `source_id` clip audio lewat resolver VISUAL (`SourceResolver`), yang gagal (`SourceNotResolved`) karena source audio secara desain tidak pernah didaftarkan ke resolver itu (hanya ke `AudioSourceResolver` yang terpisah). Sebelumnya tidak pernah ketahuan karena jalur web juga tidak pernah mendaftarkan source audio ke resolver visual DAN tidak ada test yang memanggil `render_at` pada project dengan clip audio aktif. Fix: tambah pengecekan `track.kind == TrackKind::Audio` → `continue`, sejajar dengan pengecekan `track.hidden` yang sudah ada. Track Text TIDAK di-skip (clip teks memang dirender visual).
  2. **`FfmpegVideoDecoder::decode_at` gagal dekat akhir file pendek single-GOP** — root cause: setelah loop packet dari demuxer habis, decoder TIDAK pernah di-flush (`send_eof()`), jadi 1-2 frame terakhir yang tertahan di buffer internal decoder (lookahead/reordering, umum pada encoder seperti libx264) tidak pernah ter-`receive_frame`, walau posisinya masih valid (di dalam durasi video). Reproduksi: video 2 detik @10fps (20 frame, 1 GOP karena durasi pendek) — posisi 1.8s & 1.9s gagal dengan "Tidak ada frame ditemukan" sebelum fix. Fix: kalau belum ketemu frame setelah loop packet, `send_eof()` lalu lanjut `receive_frame()` loop sebelum benar-benar menyerah. Test regresi: `decode_at_succeeds_near_end_of_short_single_gop_clip` di `media/video.rs`.
- **Gotcha resampler audio (sama persis yang sudah didokumentasikan untuk `FfmpegAudioDecoder` di `media/audio.rs`)**: frame `ffmpeg::frame::Audio` yang baru dibuat perlu `set_channel_layout()` eksplisit sebelum `resampler.run()`, kalau tidak `swr_convert_frame` gagal dengan "Input changed" walau konfigurasinya sebenarnya konsisten.

## 2026-11-30 — Video decoder FFmpeg: implementasi nyata, bukan lagi placeholder

- Sebelumnya (lihat catatan 2026-11-28 di bawah) environment dev ini tidak punya FFmpeg dev libraries, jadi `FfmpegVideoDecoder` hanya skeleton dengan `TODO`. Di sesi ini, **FFmpeg dev libs berhasil diinstall via apt** (`libavformat-dev`, `libavcodec-dev`, `libavutil-dev`, `libswscale-dev`, `libavfilter-dev`, `libavdevice-dev`, plus `clang` untuk `bindgen` yang dipakai `ffmpeg-sys-next`) — jadi implementasi nyata bisa langsung dikerjakan DAN divalidasi lokal, bukan cuma lewat CI
- **`metadata()`**: buka `format::input`, cari video stream terbaik (`streams().best(MediaType::Video)`), baca dimensions dari decoder context, durasi dari `stream.duration()` (fallback ke durasi format context dalam `AV_TIME_BASE` kalau stream tidak mengisinya), frame rate dari `avg_frame_rate()` (bukan `r_frame_rate()`, supaya lebih akurat untuk variable frame rate)
- **`decode_at(position)`**: posisi (microseconds, `TimeUs`) dikonversi ke satuan `time_base` stream, lalu `seek()`. FFmpeg seek hanya presisi sampai keyframe TERDEKAT SEBELUM target — jadi setelah seek, kode tetap decode maju (loop `send_packet`/`receive_frame`) sampai menemukan frame dengan PTS >= target, baru di-return
- **Konversi ke RGBA8**: pakai `swscale` (`software::scaling::Context`) ke `Pixel::RGBA`. `AV_PIX_FMT_RGBA` dari FFmpeg sudah straight alpha (tidak seperti `tiny_skia`/resvg yang premultiplied, lihat catatan di bawah) — jadi tidak perlu `unpremultiply()` di sini, kontrak `Frame.rgba` otomatis terpenuhi
- **Penting**: data dari `frame.data(0)` mengikuti `stride(0)` FFmpeg, yang bisa lebih lebar dari `width * 4` karena padding alignment internal — kalau langsung `.to_vec()` tanpa memotong per baris sesuai stride, hasil `Frame.rgba` akan salah/korup untuk lebar video yang tidak kelipatan alignment tertentu. Fix: salin baris per baris memakai `row_bytes = width * 4`, bukan copy mentah seluruh buffer
- **Terhubung ke `SourceRegistry`**: ekstensi `.mp4`/`.mov`/`.mkv` sekarang dipetakan ke `FfmpegVideoDecoder` di belakang `#[cfg(feature = "ffmpeg")]`; tanpa feature itu (target WASM web), ekstensi video dikenali tapi `resolve()` balik `None` (bukan panic) — exact behavior yang dibutuhkan sampai decoder pengganti web (WebCodecs) ada
- **Testing**: video test fixture di-generate pakai **binary `ffmpeg` CLI** (bukan lewat kode `ffmpeg-next` sendiri) supaya test benar-benar independen dari kode yang diuji. Satu bug test (bukan bug kode) ditemukan di sini: nama warna CSS/FFmpeg `"green"` itu `#008000` (gelap), bukan hijau murni `#00FF00` — awalnya bikin assertion test salah hitung hasil blend. Fix: pakai `"lime"` untuk hijau murni di test yang butuh nilai channel presisi
- **CI**: job baru `engine-ffmpeg` di `ci.yml`, install dev libs yang sama via apt lalu build+test+clippy dengan `--features ffmpeg`, terpisah dari job `engine` biasa (default, tanpa feature ini) dan `engine-wasm`

## 2026-11-29 — SourceRegistry + bug premultiplied alpha dari resvg

- **`SourceRegistry`** (`media/registry.rs`) jadi implementasi `SourceResolver` yang dipakai sehari-hari: mendaftarkan `source_id` → path file, lalu otomatis memilih decoder (image/vector) berdasarkan ekstensi file, dengan lazy-init + cache per source
- **Bug ditemukan lewat test integrasi end-to-end** (bukan unit test ber-mock): saat overlay SVG semi-transparan di-blend di atas background foto, warnanya terlalu redup dari yang seharusnya
  - Penyebab: `tiny_skia::Pixmap` (dipakai resvg) menyimpan pixel dalam format **premultiplied alpha** (RGB sudah dikali alpha), sementara `compositor.rs` mengasumsikan semua `Frame.rgba` dalam format **straight alpha** (sama seperti output crate `image`)
  - Tanpa konversi, alpha diterapkan dua kali (sekali oleh resvg, sekali oleh compositor) → warna jadi terlalu gelap/transparan
  - **Fix**: tambah fungsi `unpremultiply()` di `media/vector.rs`, dipanggil sebelum `Frame` dikembalikan dari `VectorDecoder::decode_at`
  - **Pelajaran**: `Frame.rgba` di seluruh engine ini adalah kontrak implisit "straight alpha" — kalau nanti nambah decoder baru yang sumbernya punya representasi alpha berbeda (premultiplied, dll), wajib dikonversi ke straight alpha dulu sebelum dikembalikan sebagai `Frame`
  - Ini juga alasan kenapa test end-to-end dengan data asli (bukan cuma mock) penting — bug ini nggak akan ketahuan dari unit test yang pakai `SolidColorDecoder` buatan sendiri karena itu nggak lewat resvg sama sekali

## 2026-11-29 — WASM build divalidasi di CI, bukan lokal

- Environment dev yang dipakai untuk coding (sesi ini) tidak bisa menginstall target `wasm32-unknown-unknown` secara lokal — `rustup target add` butuh akses ke `static.rust-lang.org` yang diblokir oleh network policy environment ini
- `wasm-pack` tetap berhasil diinstall (lewat `cargo install`, via crates.io)
- Solusi: job `engine-wasm` ditambahkan di CI (`.github/workflows/ci.yml`) yang menjalankan `cargo build --target wasm32-unknown-unknown` di setiap push — GitHub Actions runner tidak punya restriksi ini, jadi validasi build WASM tetap jalan otomatis walau tidak bisa dicek lokal di sesi dev ini
- Implikasi: setiap perubahan ke `engine-core` yang mempengaruhi kompatibilitas WASM (menambah dependency baru, dll) baru akan ketahuan gagal/berhasil setelah di-push, bukan sebelum commit

## 2026-11-28 — Nama & brand

- **Nama**: Montela (dari "montase", istilah editing video)
- **Logo**: konsep "overlapping clips" — dua frame bertumpuk miring, gradient teal → ungu
- **Domain sementara**: `montela.evanalmunawar.my.id` (subdomain dari domain portofolio pribadi, belum beli domain sendiri)

## 2026-11-28 — Struktur repo

- **Monorepo**, bukan multi-repo — web, mobile, desktop, engine semua dalam satu repo `Montela`
- Catatan/log teknis disimpan di `/docs` per topik, README tetap ringkas untuk user-facing info

## 2026-11-28 — Stack engine

- **Rust → WASM** untuk engine core, dipakai ulang di web/desktop/mobile
- Alasan: performa, memory safety, portability lewat satu codebase
- Alternatif yang dipertimbangkan: C++ (lebih umum di industri tapi rawan memory bug), TypeScript murni (cepat buat prototype tapi susah reuse ke native platform)

## 2026-11-28 — Stack web

- **React + Vite** (bukan Next.js)
- Alasan: Montela adalah app-like tool (mirip Figma/CapCut web), tidak butuh SSR/SEO; Vite lebih ringan untuk build di CI

## 2026-11-28 — Build strategy

- Build mobile & desktop dilakukan via **GitHub Actions**, bukan lokal — keterbatasan resource komputer development

## 2026-11-28 — Modul media: scope & decoder video

- Scope media mencakup **video, foto/gambar, dan vektor** — bukan cuma video (dibutuhkan untuk overlay/watermark/logo saat edit)
- Struktur modular per jenis media (`media/image.rs`, `media/video.rs`, dst), bukan satu file besar — target maksimal ~2000 baris per file, dipecah ke submodule/folder begitu mendekati batas itu
- **Image decoder**: pure Rust pakai crate `image` — bisa dikompilasi ke WASM tanpa masalah, format JPEG/PNG/WebP/GIF/BMP sudah matang
- **Video decoder**: pakai **FFmpeg** (lewat `ffmpeg-next`), bukan dari nol — decode codec video (H.264, H.265/HEVC termasuk dari iPhone, VP9) terlalu kompleks untuk dibangun sendiri dalam waktu wajar
  - Implementasi FFmpeg ada di belakang Cargo feature flag `ffmpeg` (tidak aktif secara default) karena FFmpeg adalah library native yang **tidak bisa dikompilasi ke WASM**, dan butuh FFmpeg dev libraries terinstall di sistem build (saat catatan ini ditulis: binary FFmpeg ada tapi dev libs/header tidak ada, jadi fitur ini belum bisa divalidasi jalan — masih placeholder dengan `TODO` di kode. **Update 2026-11-30**: dev libs berhasil diinstall di environment dev, implementasi nyata selesai — lihat catatan di atas)
  - Untuk target web nanti, rencana pakai **WebCodecs API** (decoder bawaan browser, lebih ringan, hardware-accelerated) sebagai pilihan utama, dengan FFmpeg.wasm sebagai fallback untuk format yang WebCodecs tidak dukung. Belum diimplementasikan — baru keputusan arah.
- Semua decoder (FFmpeg, image, nanti WebCodecs) mengimplementasikan trait `FrameDecoder` yang sama, supaya timeline/compositing tidak bergantung ke decoder spesifik
- **Catatan lisensi** (perlu ditinjau ulang sebelum distribusi skala besar):
  - FFmpeg: build LGPL aman dipakai gratis asal linking dynamic (bukan static) dan ada disclosure penggunaan; build GPL lebih restriktif
  - HEVC/H.265: ada patent licensing fee dari MPEG LA/HEVC Advance/Access Advance untuk distribusi komersial dalam skala besar. Untuk app gratis/open-source saat ini dianggap aman, terutama kalau decode HEVC memakai hardware decoder bawaan OS (legal dipakai lewat sistem) daripada software decode sendiri

## 2026-12-02 — Bug `ffmpeg-sys-next v7.1.3` + `Cargo.lock` di-commit

- CI job `engine-ffmpeg` gagal build dengan error `fatal error: '/usr/include/libavcodec/avfft.h' file not found`, padahal build lokal sukses. Investigasi:
  - `avfft.h` adalah header FFT API lama FFmpeg yang **sudah dihapus sejak FFmpeg 5.0** (digantikan `libavutil/tx.h`)
  - `ffmpeg-sys-next v7.1.3` punya bug: build script-nya selalu mencoba bind `libavcodec/avfft.h` tanpa cek dulu apakah filenya ada — beda dengan header lain yang memang di-guard versi (mis. `vaapi.h` untuk FFmpeg < 5)
  - Build lokal (sandbox dev) kebetulan lolos karena FFmpeg yang terinstal di situ (6.1.1, paket distro Ubuntu) masih menyertakan `avfft.h`; runner CI GitHub Actions dapat kombinasi lib yang tidak menyertakannya, jadi gagal
  - Sempat dicoba workaround symlink manual di `ci.yml` (dua kali, beda pendekatan) — tidak menyelesaikan akar masalah dan ternyata filenya memang tidak ada sama sekali di runner
  - **Fix sebenarnya**: upgrade `ffmpeg-next`/`ffmpeg-sys-next` dari v7 ke **v8** — versi ini sudah menambahkan pengecekan `Path::exists()` sebelum include `avfft.h`, jadi otomatis di-skip kalau tidak ada, tanpa perlu workaround apa pun
- **`Cargo.lock` sekarang sengaja di-commit** (sebelumnya di-ignore). Engine ini aplikasi (dipakai via FFI/WASM di web/mobile/desktop), bukan library yang didistribusikan lewat crates.io, jadi semestinya dikunci reproducible dari awal — tanpa lockfile ter-commit, CI dan dev lokal bisa resolve versi dependency berbeda dan baru ketahuan gagal saat salah satu dapat versi yang buggy, seperti kasus ini

## Flutter: paritas dengan aplikasi Kotlin lama

Semua fitur aplikasi lama dipindah ke `flutter_app/`. Format data klip (`ui_*`)
dibuat sama, dan logika editing ada di Rust (`editor-core`, `app-ffi`) supaya UI
hanya mengirim perintah JSON. Updater belum dipindah karena ID aplikasi Flutter
masih berbeda; menyusul saat aplikasi lama digantikan.

## Null object dan kamera

Klip pembantu (`rig: "Null" | "Camera"`) tidak digambar. Transform induk dan
kamera disusun saat render (`engine-core/src/rig.rs`), bukan dipanggang ke
keyframe klip, jadi animasi induk tetap bisa diubah belakangan.

- Menautkan menyimpan posisi induk saat itu (`parent_bind`) sehingga klip tidak
  melompat; melepas tautan menerapkan gerak warisan ke klip.
- Induk hanya boleh null. Null berlaku sepanjang proyek; kamera hanya selama
  klipnya, dan yang paling atas yang dipakai.
- Kamera memengaruhi semua lapisan kecuali yang ditandai `ignore_camera`; latar
  polos tidak ikut bergerak. Zoom dibatasi 0.1x sampai 5x demi memori.
- Klip null/kamera tidak bisa dipotong karena pengikut menunjuk satu klip.

## Color grading node

Klip menyimpan graf bebas di `ui_grade` (node koreksi, kurva, gabung); `bake`
menurunkannya ke `grade` untuk engine (`engine-core/src/grade.rs`).

- Semua node hanya memetakan warna, jadi graf dihitung sekali per frame ke LUT
  33³ lalu dipakai ke pixel. Biaya per frame hampir tidak tergantung jumlah node.
  Konsekuensinya node spasial (blur, vignette, mask per node) tidak bisa masuk
  LUT; kalau dibutuhkan, grafnya harus dipecah.
- Setiap parameter bisa diberi penanda sehingga warna berpindah mulus.
- Diterapkan setelah efek klip, sebelum bingkai dan warna isi.
- Masukan yang putus atau melingkar dianggap gambar asli.

## Node koreksi global

- `ui_graph` (tingkat proyek) menyimpan node koreksi/kurva; tiap klip menyimpan
  sambungannya di `ui_links`: `{node, from, full}` (waktu di dalam klip).
- Saat disimpan, sambungan ditempel di ujung graf warna milik klip. Sebelum
  `from` warna asli, lalu naik bertahap sampai penuh di `full`.
- Penanda node global memakai waktu timeline.
- Belum ada sambungan node ke node; urutan beberapa koreksi mengikuti urutan node.

## Mixer audio

- Satu jalur per baris bersuara (`ui_mix` di baris, `muted`/`solo`) plus master
  (`ui_master`). Penanda fader dan pan memakai waktu timeline.
- Urutan per baris: kurangi desis (spektral), EQ, kompresor, fader/pan; lalu
  dijumlahkan, jalur master, dan pembatas puncak.
- Diolah di `mixdown`, jadi preview dan ekspor sama. Selagi memutar, perubahan
  dicampur ulang sesaat setelah jari berhenti.
- Level meter dihitung saat mencampur (puncak per 50 ms).
