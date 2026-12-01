# Catatan Keputusan Teknis

Log keputusan penting dan alasannya, supaya tidak perlu dijelaskan ulang nanti.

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
