//! Binding WASM: permukaan API yang diekspos ke JavaScript/web lewat
//! `wasm-bindgen`.
//!
//! Berbeda dari `project_file.rs` (save/load ke file JSON di disk, native
//! only), modul ini dirancang khusus untuk lingkungan browser yang tidak
//! punya filesystem:
//! - Project dikirim/diterima sebagai string JSON biasa (serde langsung dari
//!   `Project`, bukan lewat wrapper `ProjectFile` yang bicara path relatif)
//! - Source media didaftarkan lewat bytes in-memory (`SourceRegistry::register_bytes`),
//!   bukan path — di web, ini biasanya hasil `File.arrayBuffer()` dari file
//!   yang di-drop/dipilih user
//! - Hasil render dikembalikan sebagai buffer RGBA mentah (`Vec<u8>`), supaya
//!   sisi JS tinggal bungkus jadi `ImageData` dan gambar ke `<canvas>`
//!
//! `TimeUs` (posisi waktu, satuan microseconds) adalah `i64` di Rust, tapi
//! JS `number` adalah `f64` — dipakai `f64` di seluruh boundary WASM modul
//! ini (aman untuk microseconds dalam rentang video wajar: presisi penuh
//! `f64` sampai 2^53 µs, jauh lebih dari cukup) lalu dikonversi ke `i64` di
//! dalam.

use wasm_bindgen::prelude::*;

use crate::compositor::Compositor;
use crate::media::{Dimensions, SourceRegistry};
use crate::timeline::Project;

/// Satu sesi editing di web: timeline (`Project`) + source media yang sudah
/// didaftarkan (`SourceRegistry`), siap dirender ke frame RGBA kapan saja.
///
/// Satu instance dipakai sepanjang sesi edit di tab browser; `render_at`
/// dipanggil berulang kali (mis. tiap kali playhead timeline digeser atau
/// player preview jalan).
#[wasm_bindgen]
pub struct Engine {
    project: Project,
    registry: SourceRegistry,
    output_size: Dimensions,
}

#[wasm_bindgen]
impl Engine {
    /// Buat sesi baru dari `Project` kosong dengan `name` dan ukuran output
    /// (dimensi render, mis. 1920x1080) yang diberikan. Dipakai saat
    /// memulai project baru (bukan membuka project lama).
    #[wasm_bindgen(constructor)]
    pub fn new(name: &str, output_width: u32, output_height: u32) -> Engine {
        let output_size = Dimensions {
            width: output_width,
            height: output_height,
        };
        Engine {
            project: Project::new(name),
            registry: SourceRegistry::new(output_size),
            output_size,
        }
    }

    /// Ganti seluruh timeline dengan `Project` hasil deserialize dari
    /// `project_json` (format JSON yang sama seperti yang dihasilkan
    /// `project_json()`). Dipakai saat membuka project yang tersimpan di
    /// penyimpanan sisi web (mis. IndexedDB), bukan dari file lewat
    /// filesystem seperti di native.
    ///
    /// Source media tidak ikut dibawa oleh JSON ini (lihat dokumentasi
    /// modul) — panggil `register_source` lagi untuk tiap source_id yang
    /// dipakai timeline-nya setelah ini.
    #[wasm_bindgen(js_name = loadProjectJson)]
    pub fn load_project_json(&mut self, project_json: &str) -> Result<(), String> {
        let mut project: Project = serde_json::from_str(project_json)
            .map_err(|e| format!("JSON project tidak valid: {e}"))?;
        project.rebuild_index();
        self.project = project;
        Ok(())
    }

    /// Serialize timeline saat ini jadi string JSON, untuk disimpan sisi web
    /// (mis. ke IndexedDB atau diunduh user sebagai file `.montela`).
    #[wasm_bindgen(js_name = projectJson)]
    pub fn project_json(&self) -> Result<String, String> {
        serde_json::to_string(&self.project).map_err(|e| format!("gagal serialize project: {e}"))
    }

    /// Potong clip `clip_id` di track `track_id` jadi dua clip terpisah pada
    /// posisi playhead `split_at_absolute_us` (microseconds, waktu absolut
    /// timeline, BUKAN relatif ke clip) -- lihat `timeline.rs::Project::split_clip`
    /// untuk aturan lengkap per field (keyframe transform/speed/efek
    /// di-reindex dengan benar, transisi di-reset di titik potong baru, dll).
    ///
    /// Mutasi langsung `self.project` (project harus sudah di-`loadProjectJson`
    /// lebih dulu) dan mengembalikan `projectJson()` hasil mutasi, supaya
    /// pemanggil (sisi JS, lihat `Timeline.tsx`) tinggal pakai hasilnya
    /// sebagai `ProjectData` baru lewat `onChange` -- pola yang sama seperti
    /// operasi lain di web (semua mutasi `ProjectData` lewat `onChange`,
    /// lihat `useProjectHistory.ts`), bukan lewat state tersembunyi di WASM.
    ///
    /// `clip_id` dipakai apa adanya untuk clip KIRI, `new_right_clip_id`
    /// (dibuat unik oleh pemanggil, mis. `crypto.randomUUID()` di JS) untuk
    /// clip KANAN.
    #[wasm_bindgen(js_name = splitClip)]
    pub fn split_clip(
        &mut self,
        track_id: &str,
        clip_id: &str,
        split_at_absolute_us: f64,
        new_right_clip_id: &str,
    ) -> Result<String, String> {
        self.project
            .split_clip(
                track_id,
                clip_id,
                split_at_absolute_us as i64,
                new_right_clip_id,
            )
            .map_err(|e| format!("{e:?}"))?;
        self.project_json()
    }

    /// Daftarkan satu source media dari bytes in-memory (mis. isi file yang
    /// di-drop user, dibaca lewat `File.arrayBuffer()` di sisi JS).
    ///
    /// `extension` menentukan decoder mana yang dipakai (sama seperti
    /// ekstensi file di `SourceRegistry::register` versi native), tanpa
    /// titik di depannya (mis. "png", "svg").
    #[wasm_bindgen(js_name = registerSource)]
    pub fn register_source(&mut self, source_id: &str, extension: &str, bytes: &[u8]) {
        self.registry
            .register_bytes(source_id, extension, bytes.to_vec());
    }

    /// Daftarkan (atau ganti) satu frame RGBA mentah yang sudah di-decode di
    /// LUAR engine ini — dipakai VIDEO di web: FFmpeg (satu-satunya decoder
    /// video) tidak bisa dikompilasi ke WASM, jadi video di-decode di sisi JS
    /// (Mediabunny/WebCodecs) per posisi waktu, lalu hasil pixel-nya
    /// diserahkan ke sini sebagai "foto" satu frame — lihat `media/rawframe.rs`.
    ///
    /// `rgba` harus berpanjang persis `width * height * 4` (RGBA8 straight
    /// alpha, sama format dengan hasil `render_at`), kalau tidak source ini
    /// gagal di-resolve secara diam-diam (dianggap transparan oleh compositor,
    /// sama seperti source_id lain yang tidak bisa di-resolve) — tidak panic.
    ///
    /// Pemanggil (sisi JS) bertanggung jawab memanggil ini ULANG setiap kali
    /// posisi playhead berubah dan ada clip video aktif di posisi itu, SEBELUM
    /// `render_at`/`load_project_json` dipanggil pada frame yang sama — lihat
    /// `EnginePreview.tsx`/`ExportButton.tsx`.
    #[wasm_bindgen(js_name = registerRawRgba)]
    pub fn register_raw_rgba(&mut self, source_id: &str, width: u32, height: u32, rgba: &[u8]) {
        self.registry
            .register_raw_rgba(source_id, width, height, rgba.to_vec());
    }

    /// Render satu frame pada posisi waktu `position_us` (microseconds sejak
    /// awal timeline), mengembalikan buffer RGBA8 mentah (4 byte per pixel,
    /// row-major, straight alpha) dengan panjang `output_width * output_height * 4`.
    ///
    /// Sisi JS membungkus hasil ini langsung jadi `ImageData` dan menggambar
    /// ke `<canvas>` lewat `putImageData` — tidak perlu encode/decode format
    /// gambar apa pun di tengah jalan.
    #[wasm_bindgen(js_name = renderAt)]
    pub fn render_at(&mut self, position_us: f64) -> Result<Vec<u8>, String> {
        let compositor = Compositor::new(self.output_size);
        let position = position_us as i64;

        let frame = compositor
            .render_at(&self.project, position, &mut self.registry)
            .map_err(|e| format!("{e:?}"))?;

        Ok(frame.rgba)
    }

    /// Lebar output render saat ini, dalam pixel.
    #[wasm_bindgen(js_name = outputWidth)]
    pub fn output_width(&self) -> u32 {
        self.output_size.width
    }

    /// Tinggi output render saat ini, dalam pixel.
    #[wasm_bindgen(js_name = outputHeight)]
    pub fn output_height(&self) -> u32 {
        self.output_size.height
    }

    /// Durasi total timeline saat ini (microseconds), yaitu titik akhir clip
    /// paling panjang di seluruh track.
    pub fn duration(&self) -> f64 {
        self.project.duration() as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Generate PNG 1x1 merah solid secara nyata (bukan hardcode byte) lewat
    /// crate `image`, supaya pasti valid (checksum CRC dst otomatis benar).
    fn red_png_1x1() -> Vec<u8> {
        let img = ::image::RgbaImage::from_pixel(1, 1, ::image::Rgba([255, 0, 0, 255]));
        let mut bytes = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut bytes),
            ::image::ImageFormat::Png,
        )
        .unwrap();
        bytes
    }

    #[test]
    fn new_engine_has_empty_timeline_and_requested_output_size() {
        let engine = Engine::new("Test Project", 4, 4);
        assert_eq!(engine.output_width(), 4);
        assert_eq!(engine.output_height(), 4);
        assert_eq!(engine.duration(), 0.0);
    }

    #[test]
    fn render_at_without_clips_returns_blank_transparent_frame() {
        let mut engine = Engine::new("Test Project", 2, 2);
        let rgba = engine.render_at(0.0).unwrap();
        assert_eq!(rgba.len(), 2 * 2 * 4);
        assert!(
            rgba.iter().all(|&b| b == 0),
            "frame kosong harus transparan penuh"
        );
    }

    #[test]
    fn register_source_and_render_shows_registered_image() {
        use crate::timeline::{Clip, Track, TrackKind};

        let mut engine = Engine::new("Test Project", 1, 1);
        engine.register_source("img1", "png", &red_png_1x1());

        let mut track = Track::new("v1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "img1", 0, 1_000_000).unwrap())
            .unwrap();
        engine.project.add_track(track);

        let rgba = engine.render_at(0.0).unwrap();
        assert_eq!(
            rgba,
            vec![255, 0, 0, 255],
            "PNG merah solid harus tampil penuh di frame"
        );
    }

    #[test]
    fn register_raw_rgba_and_render_shows_registered_pixel() {
        use crate::timeline::{Clip, Track, TrackKind};

        let mut engine = Engine::new("Test Project", 1, 1);
        engine.register_raw_rgba("vid1", 1, 1, &[0, 255, 0, 255]);

        let mut track = Track::new("v1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "vid1", 0, 1_000_000).unwrap())
            .unwrap();
        engine.project.add_track(track);

        let rgba = engine.render_at(0.0).unwrap();
        assert_eq!(
            rgba,
            vec![0, 255, 0, 255],
            "frame RGBA mentah harus tampil penuh"
        );
    }

    #[test]
    fn register_raw_rgba_called_again_updates_the_rendered_frame() {
        use crate::timeline::{Clip, Track, TrackKind};

        let mut engine = Engine::new("Test Project", 1, 1);
        engine.register_raw_rgba("vid1", 1, 1, &[0, 255, 0, 255]);

        let mut track = Track::new("v1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "vid1", 0, 1_000_000).unwrap())
            .unwrap();
        engine.project.add_track(track);

        assert_eq!(engine.render_at(0.0).unwrap(), vec![0, 255, 0, 255]);

        // Register ulang source_id yang sama dengan frame baru (simulasi
        // playhead berpindah ke posisi lain di dalam clip video) -- hasil
        // render berikutnya harus pakai frame BARU, bukan cache frame lama.
        engine.register_raw_rgba("vid1", 1, 1, &[0, 0, 255, 255]);
        assert_eq!(engine.render_at(0.0).unwrap(), vec![0, 0, 255, 255]);
    }

    #[test]
    fn load_project_json_round_trips_with_project_json() {
        use crate::timeline::{Clip, Track, TrackKind};

        let mut engine = Engine::new("Original", 10, 10);
        let mut track = Track::new("v1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "img1", 0, 2_000_000).unwrap())
            .unwrap();
        engine.project.add_track(track);

        let json = engine.project_json().unwrap();

        let mut other = Engine::new("Placeholder", 10, 10);
        other.load_project_json(&json).unwrap();

        assert_eq!(other.duration(), 2_000_000.0);
        assert_eq!(other.project.tracks().len(), 1);
    }

    /// Regresi: JSON ini harus identik persis dengan yang ditulis manual di
    /// `web/src/EnginePreview.tsx` (proof-of-concept render ke canvas).
    /// Kalau test ini gagal karena perubahan skema `Project`/`Clip`, JSON di
    /// sisi web itu juga harus diupdate mengikuti.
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

        let mut engine = Engine::new("Placeholder", 64, 64);
        engine.load_project_json(json).unwrap();

        assert_eq!(engine.project.tracks().len(), 1);
        assert_eq!(engine.project.tracks()[0].clips().len(), 1);
        assert_eq!(engine.duration(), 1_000_000.0);
    }

    #[test]
    fn load_project_json_rejects_invalid_json() {
        let mut engine = Engine::new("Test", 10, 10);
        let result = engine.load_project_json("bukan json sama sekali {{{");
        assert!(result.is_err());
    }

    #[test]
    fn split_clip_mutates_project_and_returns_updated_json() {
        use crate::timeline::{Clip, Track, TrackKind};

        let mut engine = Engine::new("Test", 4, 4);
        let mut track = Track::new("v1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "img1", 0, 4_000).unwrap())
            .unwrap();
        engine.project.add_track(track);

        let updated_json = engine.split_clip("v1", "c1", 1_000.0, "c1-right").unwrap();

        // Project internal engine sendiri ikut termutasi (bukan cuma JSON
        // yang dikembalikan) -- pemanggil WASM yang lupa load_project_json
        // ulang masih melihat hasil split pada render berikutnya.
        let clips = engine.project.tracks()[0].clips();
        assert_eq!(clips.len(), 2);
        assert!(clips.iter().any(|c| c.id == "c1" && c.duration == 1_000));
        assert!(clips
            .iter()
            .any(|c| c.id == "c1-right" && c.start_at == 1_000 && c.duration == 3_000));

        // JSON yang dikembalikan juga mencerminkan hasil yang sama (round-trip).
        assert!(updated_json.contains("c1-right"));
    }

    #[test]
    fn split_clip_returns_error_string_for_nonexistent_clip() {
        let mut engine = Engine::new("Test", 4, 4);
        let result = engine.split_clip("does-not-exist", "c1", 1_000.0, "c1-right");
        assert!(result.is_err());
    }
}
