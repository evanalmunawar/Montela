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

use std::sync::Mutex;

use montela_engine_core::compositor::Compositor;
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
            inner: Mutex::new(EngineState {
                project: Project::new(&name),
                registry: SourceRegistry::new(output_size),
                output_size,
            }),
        }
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
}
