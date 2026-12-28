//! Binding uniffi: permukaan API yang diekspos ke Kotlin/Android lewat
//! `uniffi` (bukan JNI manual) -- lihat `docs/mobile-architecture.md` untuk
//! rasional pemilihan uniffi dan struktur project ini.
//!
//! Crate TERPISAH dari `montela-engine-core` (dipakai lewat path dependency,
//! lihat `Cargo.toml`), bukan menambah `#[uniffi::export]` langsung di
//! engine-core -- supaya engine-core tetap platform-agnostic (tidak
//! menyeret dependency `uniffi` ke build target WASM/web).
//!
//! Mirror `wasm_api.rs` (binding web lewat wasm-bindgen), tapi dengan tipe
//! yang natural untuk Kotlin:
//! - `TimeUs` (posisi waktu, microseconds) tetap `i64` end-to-end -- BEDA
//!   dari `wasm_api.rs` yang terpaksa pakai `f64` di boundary karena `number`
//!   JS tidak punya integer 64-bit asli. Kotlin punya `Long` asli, jadi tidak
//!   perlu konversi presisi seperti di sisi web.
//! - `Vec<u8>` (bytes source media, buffer RGBA) di-marshal otomatis oleh
//!   uniffi jadi `ByteArray` Kotlin, tanpa perlu lapisan `&[u8]`/to_vec()
//!   manual seperti wasm-bindgen.
//! - Error Rust (`Result<T, MontelaError>`) otomatis jadi exception Kotlin
//!   bertipe (`MontelaException`) lewat `#[derive(uniffi::Error)]`, bukan
//!   `Result<T, String>` seperti di `wasm_api.rs` (wasm-bindgen tidak
//!   mendukung tipe error kaya di boundary-nya).
//!
//! Timeline tetap dipertukarkan sebagai JSON string, format PERSIS SAMA
//! dengan `ProjectData` di web (`timelineTypes.ts`) -- kunci supaya file
//! `.montela` portable lintas platform tanpa konversi, lihat
//! `project_file.rs`/`projectFile.ts`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use montela_engine_core::compositor::{content_size, Compositor};
use montela_engine_core::media::{Dimensions, SourceRegistry};
use montela_engine_core::timeline::Project;

uniffi::setup_scaffolding!();

/// Error yang bisa dikembalikan ke sisi Kotlin. Lebih kaya daripada
/// `Result<T, String>` ala `wasm_api.rs` karena uniffi mendukung enum error
/// bertipe penuh di boundary-nya -- Kotlin menerima ini sebagai
/// `MontelaException` dengan subtype yang bisa di-`catch` spesifik kalau
/// perlu, bukan cuma pesan string generik.
///
/// Field dinamai `detail` (BUKAN `message`) dengan sengaja: uniffi
/// men-generate `override val message` di tiap subclass Kotlin untuk
/// meng-override `Throwable.message` bawaan -- kalau field di sini juga
/// bernama `message`, hasilnya 2 deklarasi `message` yang bentrok
/// ("Conflicting declarations") dan GAGAL DI-COMPILE Kotlin-nya.
#[derive(Debug, uniffi::Error, thiserror::Error)]
pub enum MontelaError {
    #[error("JSON project tidak valid: {detail}")]
    InvalidProjectJson { detail: String },
    #[error("gagal serialize project: {detail}")]
    SerializeFailed { detail: String },
    #[error("render gagal: {detail}")]
    RenderFailed { detail: String },
    /// Export gagal -- bungkus `export::ExportError` dari engine-core (semua
    /// variannya diratakan jadi satu string `detail`, sama seperti cara
    /// `engine_commands.rs::engine_export` sisi Tauri memformat error-nya
    /// lewat `format!("export gagal: {e}")`, supaya pesan yang dilihat
    /// pengguna Android & desktop konsisten).
    #[error("export gagal: {detail}")]
    ExportFailed { detail: String },
}

/// Callback foreign-trait untuk melaporkan progress export ke sisi Kotlin --
/// pola `#[uniffi::export(with_foreign)]` persis seperti contoh resmi di
/// <https://mozilla.github.io/uniffi-rs/0.29/foreign_traits.html>. Kotlin
/// mengimplementasikan trait ini (mis. untuk update progress bar), lalu
/// instance-nya diteruskan ke `MontelaEngine::export` sebagai `Arc<dyn
/// ExportProgressListener>`.
///
/// Dua batasan uniffi 0.29 untuk foreign trait yang WAJIB dipatuhi: (1)
/// setiap method HARUS mengembalikan `Result<_, _>` (uniffi panic kalau sisi
/// foreign melempar error yang tidak tertangani), (2) semua parameter harus
/// lewat BY VALUE (referensi tidak didukung lintas boundary foreign-trait
/// ini) -- karenanya `frame`/`total_frames` di sini bertipe `u64` biasa,
/// bukan `&u64`.
#[uniffi::export(with_foreign)]
pub trait ExportProgressListener: Send + Sync {
    fn on_progress(&self, frame: u64, total_frames: u64) -> Result<(), MontelaError>;
}

/// SVG jadi PNG saat diimpor (Android tidak bisa membaca SVG sendiri).
#[uniffi::export]
pub fn svg_to_png(bytes: Vec<u8>, max_side: u32) -> Result<Vec<u8>, MontelaError> {
    montela_engine_core::media::vector::svg_to_png(&bytes, max_side, Some("/system/fonts"))
        .map_err(|e| MontelaError::RenderFailed { detail: format!("{e:?}") })
}

/// Satu sesi editing di Android: timeline (`Project`) + source media yang
/// sudah didaftarkan (`SourceRegistry`), siap dirender ke frame RGBA kapan
/// saja -- mirror `wasm_api::Engine` persis, lihat modul itu untuk
/// penjelasan tiap method yang sama di sini.
///
/// Dibungkus `Mutex` di dalam (bukan `&mut self` langsung seperti
/// `wasm_api::Engine`) karena objek `#[uniffi::export]` diekspos ke Kotlin
/// sebagai referensi yang bisa dipanggil dari thread mana pun (uniffi
/// mensyaratkan `Sync` untuk `Object` yang diekspos) -- `wasm-bindgen`
/// tidak punya kendala ini karena JS single-threaded.
#[derive(uniffi::Object)]
pub struct MontelaEngine {
    inner: Mutex<EngineState>,
    /// Di luar mutex: ekspor memegang `inner` sampai selesai.
    cancelled: AtomicBool,
}

struct EngineState {
    project: Project,
    registry: SourceRegistry,
    output_size: Dimensions,
}

#[uniffi::export]
impl MontelaEngine {
    /// Buat sesi baru dari `Project` kosong dengan `name` dan ukuran output
    /// (dimensi render, mis. 1920x1080) yang diberikan.
    #[uniffi::constructor]
    pub fn new(name: String, output_width: u32, output_height: u32) -> Self {
        let output_size = Dimensions {
            width: output_width,
            height: output_height,
        };
        MontelaEngine {
            cancelled: AtomicBool::new(false),
            inner: Mutex::new(EngineState {
                project: Project::new(&name),
                registry: SourceRegistry::new(output_size),
                output_size,
            }),
        }
    }

    /// Sama seperti [`Self::new`], TAPI timeline-nya langsung diisi SATU
    /// clip teks demo ("MONTELA", putih, rata tengah) yang memenuhi seluruh
    /// frame dari waktu 0 sampai `duration_us`.
    ///
    /// Dipakai KHUSUS oleh layar proof-of-concept Android
    /// (`MainActivity.kt::EnginePreviewScreen`) -- sebelumnya layar itu
    /// me-render `Self::new` biasa (timeline kosong), yang MEMANG
    /// menghasilkan frame transparan penuh by design (lihat test
    /// `render_at_without_clips_returns_blank_transparent_frame` di bawah).
    /// Transparan-penuh di atas `Surface` Compose yang juga putih/transparan
    /// terlihat PERSIS SAMA seperti kalau binding-nya gagal total (layar
    /// kosong tanpa indikasi apa pun), jadi proof-of-concept itu tidak
    /// benar-benar membuktikan apa-apa secara visual ke pengguna awam --
    /// cuma berguna lewat Logcat/debugger. Clip teks di sini TIDAK butuh
    /// `register_source` (lihat dokumentasi `Clip::new_text`/`TextLayer`,
    /// teks melekat langsung ke clip, bukan source media eksternal), jadi
    /// aman dipanggil dari constructor tanpa langkah tambahan di sisi
    /// Kotlin.
    #[uniffi::constructor]
    pub fn new_with_demo_text(name: String, output_width: u32, output_height: u32, duration_us: i64) -> Self {
        use montela_engine_core::timeline::{Clip, Track, TrackKind, TextLayer};

        let engine = Self::new(name, output_width, output_height);
        let mut track = Track::new("demo-text-track", TrackKind::Text, "Demo");
        let text = TextLayer::new("MONTELA", (output_height as f64) * 0.2);
        // `Clip::new_text` cuma gagal kalau `duration_us <= 0` (lihat
        // `Clip::new`/`InvalidDuration`) -- pemanggil dari Kotlin selalu
        // memberi durasi dari UI yang sudah tervalidasi positif (mis.
        // `renderAt` dipanggil dengan hasil `duration()`), jadi `unwrap()`
        // di sini aman dan menyederhanakan boundary uniffi (tidak perlu
        // `Result` tambahan untuk kegagalan yang seharusnya tidak pernah
        // terjadi dalam pemakaian demo ini).
        track
            .add_clip(Clip::new_text("demo-text-clip", 0, duration_us, text).expect("duration_us demo harus > 0"))
            .expect("clip tunggal di track baru tidak mungkin overlap");
        engine.inner.lock().unwrap().project.add_track(track);
        engine
    }

    /// Ganti seluruh timeline dengan `Project` hasil deserialize dari
    /// `project_json` (format JSON yang sama seperti yang dihasilkan
    /// `project_json()`, dan sama seperti `ProjectData` web). Source media
    /// tidak ikut dibawa JSON ini -- panggil `register_source` lagi untuk
    /// tiap source_id yang dipakai timeline-nya setelah ini.
    pub fn load_project_json(&self, project_json: String) -> Result<(), MontelaError> {
        let mut project: Project = serde_json::from_str(&project_json).map_err(|e| MontelaError::InvalidProjectJson {
            detail: e.to_string(),
        })?;
        project.rebuild_index();
        self.inner.lock().unwrap().project = project;
        Ok(())
    }

    /// Serialize timeline saat ini jadi string JSON, untuk disimpan sisi
    /// Android (mis. file lokal `.montela` lewat `ContentResolver`).
    pub fn project_json(&self) -> Result<String, MontelaError> {
        let state = self.inner.lock().unwrap();
        serde_json::to_string(&state.project).map_err(|e| MontelaError::SerializeFailed { detail: e.to_string() })
    }

    /// Daftarkan satu source media dari bytes in-memory (mis. isi file yang
    /// dibaca lewat `ContentResolver`/filesystem lokal Android ke
    /// `ByteArray` Kotlin). `extension` menentukan decoder mana yang
    /// dipakai, tanpa titik di depannya (mis. "png", "mp4").
    ///
    /// Beda dari `wasm_api.rs`: di Android, FFmpeg (fitur `ffmpeg` di
    /// `engine-core`) AKTIF -- video/audio native bisa langsung di-decode di
    /// sini tanpa perlu solusi pengganti seperti Mediabunny/WebCodecs di web
    /// (lihat `docs/mobile-architecture.md`).
    pub fn register_source(&self, source_id: String, extension: String, bytes: Vec<u8>) {
        self.inner.lock().unwrap().registry.register_bytes(&source_id, &extension, bytes);
    }

    /// Daftarkan source lewat path file lokal. Wajib untuk video & audio:
    /// decoder FFmpeg membaca dari path, tidak bisa dari bytes in-memory.
    pub fn register_source_path(&self, source_id: String, path: String) {
        self.inner.lock().unwrap().registry.register(source_id, path);
    }

    /// Daftarkan file font; mengembalikan nama keluarga untuk `text.font`.
    /// Ukuran (lebar, tinggi) bidang teks/bentuk sebuah clip, untuk rasio layar crop.
    pub fn fill_size(&self, clip_id: String, position_us: i64) -> Result<Vec<u32>, MontelaError> {
        let state = self.inner.lock().unwrap();
        let clip = state.project.tracks().iter().flat_map(|t| t.clips()).find(|c| c.id == clip_id);
        let Some(clip) = clip else {
            return Ok(vec![state.output_size.width, state.output_size.height]);
        };
        let time = position_us.saturating_sub(clip.start_at).max(0);
        let (w, h) = content_size(clip, state.output_size, time).map_err(|e| MontelaError::RenderFailed { detail: format!("{e:?}") })?;
        Ok(vec![w, h])
    }

    pub fn register_font(&self, bytes: Vec<u8>) -> Result<String, MontelaError> {
        montela_engine_core::media::register_font(bytes)
            .map_err(|e| MontelaError::InvalidProjectJson { detail: format!("{e:?}") })
    }

    /// Render satu frame pada posisi waktu `position_us` (microseconds sejak
    /// awal timeline), mengembalikan buffer RGBA8 mentah (4 byte per pixel,
    /// row-major, straight alpha) dengan panjang
    /// `output_width * output_height * 4`.
    ///
    /// Sisi Kotlin membungkus hasil ini jadi `Bitmap` (mis. lewat
    /// `Bitmap.createBitmap` + `copyPixelsFromBuffer`) untuk ditampilkan di
    /// Compose `Image`/`Canvas`.
    pub fn render_at(&self, position_us: i64) -> Result<Vec<u8>, MontelaError> {
        let mut state = self.inner.lock().unwrap();
        let output_size = state.output_size;
        let compositor = Compositor::new(output_size);
        let EngineState { project, registry, .. } = &mut *state;
        let frame = compositor
            .render_at(project, position_us, registry)
            .map_err(|e| MontelaError::RenderFailed { detail: format!("{e:?}") })?;
        Ok(frame.rgba)
    }

    /// Sama seperti `render_at`, tapi diperkecil `scale` kali supaya preview
    /// ringan. Ukuran buffer: lebar x tinggi dikali `scale`, dibulatkan.
    pub fn render_preview_at(&self, position_us: i64, scale: f64) -> Result<Vec<u8>, MontelaError> {
        let mut state = self.inner.lock().unwrap();
        let compositor = Compositor::preview(state.output_size, scale.clamp(0.05, 1.0));
        let EngineState { project, registry, .. } = &mut *state;
        let frame = compositor
            .render_at(project, position_us, registry)
            .map_err(|e| MontelaError::RenderFailed { detail: format!("{e:?}") })?;
        Ok(frame.rgba)
    }

    /// Lebar output render saat ini, dalam pixel.
    pub fn output_width(&self) -> u32 {
        self.inner.lock().unwrap().output_size.width
    }

    /// Tinggi output render saat ini, dalam pixel.
    pub fn output_height(&self) -> u32 {
        self.inner.lock().unwrap().output_size.height
    }

    /// Durasi total timeline saat ini (microseconds), yaitu titik akhir clip
    /// paling panjang di seluruh track.
    pub fn duration(&self) -> i64 {
        self.inner.lock().unwrap().project.duration()
    }

    /// Export timeline saat ini jadi satu file MP4 (H.264 + AAC) di
    /// `output_path` -- path filesystem biasa (mis. direktori cache/files
    /// khusus app di Android, lihat `Context.getCacheDir()`/
    /// `getExternalFilesDir()`); menyalin hasilnya ke scoped storage/
    /// `MediaStore` (kalau dibutuhkan, mis. agar muncul di galeri) adalah
    /// tanggung jawab sisi Kotlin, di luar cakupan Rust ini -- sama seperti
    /// `output_path` juga cuma path filesystem biasa di jalur Tauri desktop
    /// (lihat `engine_commands.rs::engine_export`; native save-dialog yang
    /// memilih path itu murni logic Tauri/JS, bukan Rust).
    ///
    /// Mirror PERSIS pola `engine_commands.rs::engine_export` sisi desktop:
    /// `SourceRegistry::fork_for_audio()` untuk dapat resolver visual DAN
    /// resolver audio sebagai dua `&mut` terpisah (lihat dokumentasi method
    /// itu untuk kenapa dibutuhkan), lalu panggil
    /// `montela_engine_core::export::export()` yang sama persis dipakai di
    /// kedua platform native.
    ///
    /// `listener` menerima progress lewat `on_progress(frame, total_frames)`
    /// -- kalau implementasi Kotlin mengembalikan error (mis. export
    /// dibatalkan user dari UI), error itu SENGAJA diabaikan di sini dan
    /// bukan menghentikan proses export yang sedang berjalan, persis seperti
    /// `engine_commands.rs` mengabaikan kegagalan `app.emit(...)` -- hanya
    /// progress reporting yang berhenti, video yang sedang di-encode tetap
    /// diselesaikan sampai akhir.
    /// Hentikan ekspor yang berjalan (atau yang akan dimulai) di engine ini.
    pub fn cancel_export(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// Ekspor suara timeline saja sebagai MP3.
    pub fn export_audio(
        &self,
        output_path: String,
        bitrate_kbps: u32,
        listener: Arc<dyn ExportProgressListener>,
    ) -> Result<(), MontelaError> {
        self.export_audio_impl(output_path, bitrate_kbps, listener)
    }

    pub fn export(
        &self,
        output_path: String,
        width: u32,
        height: u32,
        fps: u32,
        listener: Arc<dyn ExportProgressListener>,
    ) -> Result<(), MontelaError> {
        self.export_impl(output_path, width, height, fps, listener)
    }
}

// `export_impl` SENGAJA di `impl` block TERPISAH dari `#[uniffi::export]` di
// atas (bukan method lain di blok yang sama) -- punya 2 definisi `fn
// export_impl` dengan `#[cfg(feature = "ffmpeg")]`/`#[cfg(not(...))]` yang
// saling eksklusif di DALAM satu blok `#[uniffi::export]` membuat macro itu
// meng-expand keduanya sebelum cfg-stripping selesai, menghasilkan item
// uniffi-scaffolding yang namanya bentrok ("defined multiple times") --
// tidak masalah kalau keduanya berada di `impl` polos tanpa atribut uniffi
// sama sekali, seperti di sini.
impl MontelaEngine {
    #[cfg(feature = "ffmpeg")]
    fn export_audio_impl(
        &self,
        output_path: String,
        bitrate_kbps: u32,
        listener: Arc<dyn ExportProgressListener>,
    ) -> Result<(), MontelaError> {
        let state = self.inner.lock().unwrap();
        let mut audio_registry = state.registry.fork_for_audio();
        let mut on_progress = |done: u64, total: u64| {
            let _ = listener.on_progress(done, total);
            !self.cancelled.load(Ordering::Relaxed)
        };
        montela_engine_core::export::export_mp3(
            &state.project,
            std::path::Path::new(&output_path),
            bitrate_kbps,
            &mut audio_registry,
            Some(&mut on_progress),
        )
        .map_err(|e| MontelaError::ExportFailed { detail: e.to_string() })
    }

    #[cfg(not(feature = "ffmpeg"))]
    fn export_audio_impl(
        &self,
        _output_path: String,
        _bitrate_kbps: u32,
        _listener: Arc<dyn ExportProgressListener>,
    ) -> Result<(), MontelaError> {
        Err(MontelaError::ExportFailed { detail: "fitur ffmpeg tidak aktif di build ini".to_string() })
    }

    #[cfg(feature = "ffmpeg")]
    fn export_impl(
        &self,
        output_path: String,
        width: u32,
        height: u32,
        fps: u32,
        listener: Arc<dyn ExportProgressListener>,
    ) -> Result<(), MontelaError> {
        use montela_engine_core::export::{self, ExportSettings};

        let mut state = self.inner.lock().unwrap();
        let mut audio_registry = state.registry.fork_for_audio();
        let settings = ExportSettings {
            output_size: Dimensions { width, height },
            fps,
            output_path: output_path.into(),
        };

        let mut on_progress = |frame: u64, total_frames: u64| {
            let _ = listener.on_progress(frame, total_frames);
            !self.cancelled.load(Ordering::Relaxed)
        };

        let full_size = state.output_size;
        let EngineState { project, registry, .. } = &mut *state;
        export::export_from(project, full_size, &settings, registry, &mut audio_registry, Some(&mut on_progress))
            .map_err(|e| MontelaError::ExportFailed { detail: e.to_string() })
    }

    /// Stub saat fitur `ffmpeg` tidak aktif (mis. build/test host biasa
    /// tanpa `--features montela-engine-core/ffmpeg`) -- CI Android SELALU
    /// mengaktifkan fitur ini (lihat `.github/workflows/ci.yml`), jadi stub
    /// ini murni supaya crate tetap bisa di-compile & di-test tanpa FFmpeg
    /// terpasang (mis. `cargo test` lokal tanpa dependency sistem FFmpeg),
    /// bukan jalur yang akan pernah dipakai di APK Android sungguhan.
    #[cfg(not(feature = "ffmpeg"))]
    fn export_impl(
        &self,
        _output_path: String,
        _width: u32,
        _height: u32,
        _fps: u32,
        _listener: Arc<dyn ExportProgressListener>,
    ) -> Result<(), MontelaError> {
        Err(MontelaError::ExportFailed {
            detail: "fitur ffmpeg tidak aktif di build ini -- export tidak tersedia".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn red_png_1x1() -> Vec<u8> {
        let img = ::image::RgbaImage::from_pixel(1, 1, ::image::Rgba([255, 0, 0, 255]));
        let mut bytes = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut bytes), ::image::ImageFormat::Png)
            .unwrap();
        bytes
    }

    #[test]
    fn new_engine_has_empty_timeline_and_requested_output_size() {
        let engine = MontelaEngine::new("Test Project".to_string(), 4, 4);
        assert_eq!(engine.output_width(), 4);
        assert_eq!(engine.output_height(), 4);
        assert_eq!(engine.duration(), 0);
    }

    #[test]
    fn render_at_without_clips_returns_blank_transparent_frame() {
        let engine = MontelaEngine::new("Test Project".to_string(), 2, 2);
        let rgba = engine.render_at(0).unwrap();
        assert_eq!(rgba.len(), 2 * 2 * 4);
        assert!(rgba.iter().all(|&b| b == 0), "frame kosong harus transparan penuh");
    }

    #[test]
    fn new_with_demo_text_renders_non_transparent_frame() {
        // Regresi untuk bug 2026-12-20: layar proof-of-concept Android
        // (MainActivity.kt) sebelumnya pakai `MontelaEngine::new` biasa
        // (timeline kosong, SELALU transparan penuh -- lihat test di atas),
        // yang terlihat PERSIS SAMA seperti binding gagal total di layar HP
        // (tidak crash, tidak ada pesan error, tapi kosong). Test ini
        // memastikan `new_with_demo_text` benar-benar menghasilkan piksel
        // yang TIDAK transparan (ada tulisan "MONTELA"), supaya regresi
        // "diam-diam balik ke timeline kosong" ketahuan di CI, bukan cuma
        // ketahuan lagi lewat laporan pengguna di device nyata.
        let engine = MontelaEngine::new_with_demo_text("Demo".to_string(), 64, 36, 1_000_000);
        let rgba = engine.render_at(0).unwrap();
        assert_eq!(rgba.len(), 64 * 36 * 4);
        assert!(
            rgba.chunks_exact(4).any(|px| px[3] != 0),
            "frame demo harus punya piksel non-transparan (teks \"MONTELA\")"
        );
    }

    #[test]
    fn register_source_and_render_shows_registered_image() {
        use montela_engine_core::timeline::{Clip, Track, TrackKind};

        let engine = MontelaEngine::new("Test Project".to_string(), 1, 1);
        engine.register_source("img1".to_string(), "png".to_string(), red_png_1x1());

        let mut track = Track::new("v1", TrackKind::Video, "Video 1");
        track.add_clip(Clip::new("c1", "img1", 0, 1_000_000).unwrap()).unwrap();
        {
            let mut state = engine.inner.lock().unwrap();
            state.project.add_track(track);
        }

        let rgba = engine.render_at(0).unwrap();
        assert_eq!(rgba, vec![255, 0, 0, 255], "PNG merah solid harus tampil penuh di frame");
    }

    #[test]
    fn load_project_json_round_trips_with_project_json() {
        use montela_engine_core::timeline::{Clip, Track, TrackKind};

        let engine = MontelaEngine::new("Original".to_string(), 10, 10);
        let mut track = Track::new("v1", TrackKind::Video, "Video 1");
        track.add_clip(Clip::new("c1", "img1", 0, 2_000_000).unwrap()).unwrap();
        {
            let mut state = engine.inner.lock().unwrap();
            state.project.add_track(track);
        }

        let json = engine.project_json().unwrap();

        let other = MontelaEngine::new("Placeholder".to_string(), 10, 10);
        other.load_project_json(json).unwrap();

        assert_eq!(other.duration(), 2_000_000);
    }

    #[test]
    fn load_project_json_rejects_invalid_json() {
        let engine = MontelaEngine::new("Test".to_string(), 10, 10);
        let result = engine.load_project_json("bukan json sama sekali {{{".to_string());
        assert!(result.is_err());
    }

    /// Listener progress yang cuma mencatat tiap panggilan `on_progress` ke
    /// `Vec` -- dipakai test export untuk memastikan callback foreign-trait
    /// benar-benar terpanggil (bukan diam-diam di-skip), bukan untuk
    /// memverifikasi nilai frame/total_frames persis (angka itu bergantung
    /// FPS internal encoder, sudah diverifikasi lewat test `export.rs`
    /// sendiri di engine-core).
    #[cfg(feature = "ffmpeg")]
    #[derive(Debug)]
    struct RecordingProgressListener {
        calls: Mutex<Vec<(u64, u64)>>,
    }

    #[cfg(feature = "ffmpeg")]
    impl ExportProgressListener for RecordingProgressListener {
        fn on_progress(&self, frame: u64, total_frames: u64) -> Result<(), MontelaError> {
            self.calls.lock().unwrap().push((frame, total_frames));
            Ok(())
        }
    }

    /// Regresi end-to-end Fase 6 sisi Android: `MontelaEngine::export`
    /// (dengan fitur `ffmpeg` aktif, lihat `[features] ffmpeg` di
    /// `Cargo.toml`) harus benar-benar menghasilkan file MP4 lewat jalur
    /// yang PERSIS SAMA dipakai Android sungguhan -- `register_source`
    /// (bytes in-memory, bukan `register` path-based yang dipakai test
    /// `export.rs` di engine-core) lalu `export()` lewat uniffi, bukan
    /// memanggil `montela_engine_core::export::export()` langsung. Test
    /// korektnes isi video/audio MP4 itu sendiri (durasi, kedua stream ada)
    /// sudah lengkap di `engine-core/src/export.rs`; test ini fokus pada
    /// permukaan binding uniffi: `fork_for_audio()` terpanggil dengan benar
    /// (tidak panic borrow), `ExportProgressListener` foreign-trait
    /// terpanggil, dan file output benar-benar ada.
    #[cfg(feature = "ffmpeg")]
    #[test]
    fn export_via_uniffi_binding_produces_output_file_and_reports_progress() {
        use montela_engine_core::timeline::{Clip, Track, TrackKind};

        let engine = MontelaEngine::new("Test Export".to_string(), 16, 16);
        engine.register_source("img1".to_string(), "png".to_string(), red_png_1x1());

        let mut track = Track::new("v1", TrackKind::Video, "Video 1");
        track.add_clip(Clip::new("c1", "img1", 0, 500_000).unwrap()).unwrap();
        {
            let mut state = engine.inner.lock().unwrap();
            state.project.add_track(track);
        }

        let output_path = std::env::temp_dir().join("montela_mobile_test_export_via_uniffi.mp4");
        let _ = std::fs::remove_file(&output_path);

        let listener = Arc::new(RecordingProgressListener { calls: Mutex::new(Vec::new()) });

        engine
            .export(output_path.to_str().unwrap().to_string(), 16, 16, 10, listener.clone())
            .expect("export lewat binding uniffi harus berhasil");

        assert!(output_path.exists(), "file output MP4 harus benar-benar dibuat");
        assert!(
            !listener.calls.lock().unwrap().is_empty(),
            "ExportProgressListener::on_progress harus terpanggil minimal sekali"
        );

        let _ = std::fs::remove_file(&output_path);
    }

    /// Regresi: JSON ini harus identik persis dengan yang dipakai
    /// `wasm_api.rs::tests::hand_written_project_json_from_web_demo_deserializes_correctly`
    /// -- bukti format JSON timeline sungguh-sungguh portable lintas binding
    /// (web WASM & Android uniffi membaca `ProjectData` yang sama persis).
    #[test]
    fn hand_written_project_json_from_web_demo_deserializes_correctly() {
        let json = r#"{
            "name": "Preview Test",
            "tracks": [
                {
                    "id": "v1",
                    "kind": "Video",
                    "name": "Video 1",
                    "clips": [{"id": "c1", "source_id": "demo-red", "start_at": 0, "duration": 1000000, "source_in": 0}]
                }
            ]
        }"#;

        let engine = MontelaEngine::new("Placeholder".to_string(), 64, 64);
        engine.load_project_json(json.to_string()).unwrap();

        assert_eq!(engine.duration(), 1_000_000);
    }

    #[cfg(feature = "ffmpeg")]
    #[test]
    fn cancel_export_stops_with_error() {
        use montela_engine_core::timeline::{Clip, Track, TrackKind};

        let engine = MontelaEngine::new("Test Export".to_string(), 16, 16);
        engine.register_source("img1".to_string(), "png".to_string(), red_png_1x1());

        let mut track = Track::new("v1", TrackKind::Video, "Video 1");
        track.add_clip(Clip::new("c1", "img1", 0, 500_000).unwrap()).unwrap();
        {
            let mut state = engine.inner.lock().unwrap();
            state.project.add_track(track);
        }

        let output_path = std::env::temp_dir().join("montela_mobile_test_cancel.mp4");
        let _ = std::fs::remove_file(&output_path);

        let listener = Arc::new(RecordingProgressListener { calls: Mutex::new(Vec::new()) });

        engine.cancel_export();
        let error = engine
            .export(output_path.to_str().unwrap().to_string(), 16, 16, 10, listener.clone())
            .expect_err("ekspor yang dibatalkan harus gagal");

        assert!(error.to_string().contains("dibatalkan"));
        assert_eq!(listener.calls.lock().unwrap().len(), 1, "berhenti sesudah frame pertama");

        let _ = std::fs::remove_file(&output_path);
    }


    #[cfg(feature = "ffmpeg")]
    #[test]
    fn export_audio_writes_mp3() {
        use montela_engine_core::timeline::{Clip, Track, TrackKind};

        // WAV mono 48 kHz, 0,5 detik.
        let samples = 24_000u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + samples * 2).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        for value in [16u32, 0x0001_0001, 48_000, 96_000, 0x0010_0002] {
            wav.extend_from_slice(&value.to_le_bytes());
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples * 2).to_le_bytes());
        for i in 0..samples {
            wav.extend_from_slice(&(((i % 100) as i16 - 50) * 200).to_le_bytes());
        }

        let engine = MontelaEngine::new("Test MP3".to_string(), 16, 16);
        let input = std::env::temp_dir().join("montela_mobile_test_audio.wav");
        std::fs::write(&input, wav).unwrap();
        engine.register_source_path("a1".to_string(), input.to_str().unwrap().to_string());
        let mut track = Track::new("a", TrackKind::Audio, "Audio 1");
        track.add_clip(Clip::new("c1", "a1", 0, 500_000).unwrap()).unwrap();
        engine.inner.lock().unwrap().project.add_track(track);

        let output = std::env::temp_dir().join("montela_mobile_test_audio.mp3");
        let listener = Arc::new(RecordingProgressListener { calls: Mutex::new(Vec::new()) });
        engine
            .export_audio(output.to_str().unwrap().to_string(), 128, listener)
            .expect("ekspor MP3 harus berhasil");
        assert!(std::fs::metadata(&output).unwrap().len() > 4_000);
        let _ = std::fs::remove_file(&output);
    }
}
