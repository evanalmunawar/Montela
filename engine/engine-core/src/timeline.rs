//! Timeline data model: Project, Track, dan Clip.
//!
//! Unit waktu yang dipakai di seluruh model adalah **microseconds** (µs),
//! disimpan sebagai `i64`. Alasan pakai microseconds daripada frame number:
//! frame rate bisa berbeda antar clip (mis. campur 24fps dan 60fps dalam
//! satu project), jadi waktu absolut lebih aman sebagai basis dan bisa
//! dikonversi ke frame kapan saja saat dibutuhkan untuk rendering.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::chroma::ChromaKey;
use crate::keyframe::AnimatedValue;
use crate::mask::Mask;

/// Posisi waktu dalam microseconds, dihitung dari awal timeline (0).
pub type TimeUs = i64;

/// ID unik untuk sebuah clip, track, atau source media.
/// Memakai String agar fleksibel (UUID, atau ID buatan sendiri).
pub type Id = String;

/// Jenis konten yang dibawa oleh sebuah track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Video,
    Audio,
    Text,
}

/// Error yang mungkin terjadi saat memanipulasi timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimelineError {
    /// Clip baru akan bertumpuk (overlap) dengan clip lain di track yang sama.
    ClipOverlap { track_id: Id, with_clip_id: Id },
    /// Durasi atau trim range yang diberikan tidak valid (misal durasi <= 0).
    InvalidDuration,
    /// Track dengan ID tersebut tidak ditemukan di project.
    TrackNotFound(Id),
    /// Clip dengan ID tersebut tidak ditemukan di track.
    ClipNotFound(Id),
    /// Grup dengan ID tersebut tidak ditemukan (tidak ada clip manapun yang
    /// punya `group_id` tersebut) di project.
    GroupNotFound(Id),
    /// Minimal 2 clip referensi diperlukan untuk membentuk grup baru (grup
    /// berisi 1 clip tidak ada gunanya, dan 0 clip bukan grup).
    GroupNeedsAtLeastTwoClips,
    /// Memindahkan sebuah grup akan menyebabkan salah satu anggotanya
    /// bertumpuk dengan clip lain di track yang sama (bukan sesama anggota
    /// grup) — seluruh pergerakan grup dibatalkan (atomic), bukan sebagian
    /// clip pindah dan sebagian tidak.
    GroupMoveWouldOverlap { clip_id: Id },
    /// `group_id` yang diberikan ke `group_clips` sudah dipakai grup lain
    /// yang masih ada di project. Panggil `ungroup` dulu kalau memang mau
    /// membentuk ulang grup dengan id yang sama.
    GroupIdAlreadyExists(Id),
    /// Posisi split yang diminta ada di luar rentang clip (<= awal atau >=
    /// akhir clip) -- split di tepi persis akan menghasilkan satu clip
    /// berdurasi 0, yang tidak valid (lihat `Clip::new`).
    SplitPointOutsideClip { clip_id: Id },
}

/// Transform visual sebuah clip: opacity, posisi, dan scale, masing-masing
/// bisa dianimasikan lewat keyframe (lihat `keyframe.rs`).
///
/// Posisi waktu yang dipakai untuk mengevaluasi keyframe di sini adalah
/// **waktu relatif terhadap awal clip** (0 = saat clip mulai tampil di
/// timeline), bukan waktu absolut project. Ini supaya kalau sebuah clip
/// digeser ke posisi lain di timeline, animasinya ikut bergeser bersamanya
/// alih-alih tetap terpaku ke waktu absolut lama — perilaku yang sama
/// dipakai software editing video pada umumnya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    /// 0.0 = sepenuhnya transparan, 1.0 = sepenuhnya opaque.
    pub opacity: AnimatedValue<f64>,
    /// Offset posisi horizontal dalam pixel, relatif ke posisi asal (0,0).
    /// Menggeser titik ANCHOR (lihat `anchor_x`/`anchor_y`), bukan selalu
    /// pojok kiri-atas frame -- supaya rotasi di sekitar anchor custom tetap
    /// "berputar di tempat" alih-alih melompat posisinya.
    pub position_x: AnimatedValue<f64>,
    /// Offset posisi vertikal dalam pixel, sama aturannya seperti `position_x`.
    pub position_y: AnimatedValue<f64>,
    /// Faktor skala: 1.0 = ukuran asli, 2.0 = dua kali lebih besar, dst.
    pub scale: AnimatedValue<f64>,
    /// Rotasi dalam derajat, searah jarum jam, 0.0 = tidak dirotasi.
    /// `#[serde(default)]`: file project lama (sebelum field ini ada) tetap
    /// valid, default 0.0 (tidak dirotasi, perilaku identik sebelum fitur
    /// ini ditambahkan).
    #[serde(default = "default_rotation")]
    pub rotation: AnimatedValue<f64>,
    /// Titik anchor horizontal -- fraksi 0.0..=1.0 dari lebar frame (BUKAN
    /// pixel absolut). Default 0.0 (pojok kiri-atas) -- SENGAJA BUKAN 0.5
    /// (tengah) meski tengah lebih intuitif untuk rotasi, supaya file
    /// project LAMA (dari sebelum anchor custom ada) tetap identik posisinya:
    /// `position_x`/`position_y` dulu selalu berarti "offset pojok kiri-atas"
    /// (lihat `blend_onto` di compositor.rs sebelum fitur ini), jadi default
    /// anchor harus pojok kiri-atas supaya perilaku itu tidak berubah untuk
    /// clip yang rotation-nya tetap 0. Fraksi dipakai (bukan pixel) supaya
    /// anchor tetap proporsional walau clip di-scale atau source berbeda
    /// resolusi. Ini titik pusat rotasi SEKALIGUS titik yang diposisikan
    /// oleh `position_x`/`position_y`.
    #[serde(default = "default_anchor")]
    pub anchor_x: AnimatedValue<f64>,
    /// Titik anchor vertikal, sama aturannya seperti `anchor_x`.
    #[serde(default = "default_anchor")]
    pub anchor_y: AnimatedValue<f64>,
    /// `true`: rotasi mengelilingi pusat frame, sementara `position_x/y` tetap
    /// berarti pojok kiri-atas frame sebelum diputar (`anchor_*` diabaikan).
    #[serde(default)]
    pub center_pivot: bool,
}

fn default_rotation() -> AnimatedValue<f64> {
    AnimatedValue::constant(0.0)
}

fn default_anchor() -> AnimatedValue<f64> {
    AnimatedValue::constant(0.0)
}

impl Transform {
    /// Transform netral: opacity 100%, tanpa pergeseran posisi, skala asli,
    /// tanpa rotasi, anchor di pojok kiri-atas (0.0, 0.0) -- lihat
    /// dokumentasi `anchor_x` untuk kenapa BUKAN tengah (0.5, 0.5). Dipakai
    /// sebagai default untuk clip yang belum di-keyframe sama sekali.
    pub fn identity() -> Self {
        Self {
            opacity: AnimatedValue::constant(1.0),
            position_x: AnimatedValue::constant(0.0),
            position_y: AnimatedValue::constant(0.0),
            scale: AnimatedValue::constant(1.0),
            rotation: AnimatedValue::constant(0.0),
            anchor_x: AnimatedValue::constant(0.0),
            anchor_y: AnimatedValue::constant(0.0),
            center_pivot: false,
        }
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self::identity()
    }
}

impl Transform {
    /// Versi `Transform` ini untuk clip hasil split KANAN di posisi relatif
    /// `split_at` -- lihat `AnimatedValue::split_at` untuk aturan
    /// reindex-nya (keyframe clip kiri dibiarkan apa adanya, lihat
    /// `Project::split_clip`).
    fn split_at(&self, split_at: TimeUs) -> Self {
        Self {
            opacity: self.opacity.split_at(split_at),
            position_x: self.position_x.split_at(split_at),
            position_y: self.position_y.split_at(split_at),
            scale: self.scale.split_at(split_at),
            rotation: self.rotation.split_at(split_at),
            anchor_x: self.anchor_x.split_at(split_at),
            anchor_y: self.anchor_y.split_at(split_at),
            center_pivot: self.center_pivot,
        }
    }
}

/// Horizontal alignment teks relatif terhadap lebar frame output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// Konten & gaya satu layer teks, melekat langsung ke sebuah `Clip` (bukan
/// file eksternal lewat `source_id`/`SourceRegistry` seperti media lain).
///
/// Dirender lewat `media/text.rs::render_text_layer()`, dipanggil langsung
/// oleh `compositor.rs` saat sebuah clip punya `text: Some(..)` -- lihat
/// komentar di `Clip::text` untuk kenapa field ini terpisah dari `source_id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextLayer {
    /// Isi teks yang ditampilkan. Boleh multi-baris (`\n`).
    pub content: String,
    /// Ukuran font dalam pixel (tinggi em), bukan "point" seperti di software
    /// desain grafis cetak -- konsisten dengan satuan semua geometri lain di
    /// engine ini (pixel, lihat `ShapeGeometry` di `mask.rs`).
    pub font_size: f64,
    /// Warna teks RGBA8 (bukan `AnimatedValue` -- keyframe warna teks adalah
    /// peningkatan lanjutan, belum didukung fase ini).
    pub color: [u8; 4],
    pub align: TextAlign,
    pub bold: bool,
    pub italic: bool,
    /// Nama keluarga font yang sudah didaftarkan (`media::text::register_font`).
    /// `None` atau tidak terdaftar = font bawaan (Inter).
    #[serde(default)]
    pub font: Option<String>,
    /// Garis tepi di belakang huruf.
    #[serde(default)]
    pub outline: Option<Stroke>,
    #[serde(default)]
    pub shadow: Option<TextShadow>,
    /// Warna kotak latar di belakang teks.
    #[serde(default)]
    pub background: Option<[u8; 4]>,
    /// Jarak antar huruf, fraksi dari `font_size`.
    #[serde(default)]
    pub letter_spacing: f64,
    /// `true`: rata kiri/kanan mengacu ke blok teks di tengah kanvas, bukan
    /// ke tepi kanvas.
    #[serde(default)]
    pub block: bool,
    /// Animasi per huruf / per kata.
    #[serde(default)]
    pub reveal: Option<TextReveal>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RevealKind {
    /// Huruf muncul satu per satu.
    Typewriter,
    /// Huruf naik dari bawah bergiliran sambil memudar masuk.
    Rise,
    /// Huruf bergoyang naik-turun terus-menerus.
    Wave,
    /// Kata muncul satu per satu.
    Words,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextReveal {
    pub kind: RevealKind,
    /// 0 = belum tampil, 1 = tampil penuh. Waktunya relatif ke awal klip.
    #[serde(default)]
    pub progress: AnimatedValue<f64>,
    /// Lama satu gelombang (hanya `Wave`).
    #[serde(default)]
    pub period: TimeUs,
}

/// Garis tepi. `width` fraksi dari ukuran huruf atau ukuran bentuk.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub color: [u8; 4],
    pub width: f64,
}

/// Bayangan teks; geser dan blur dalam fraksi `font_size`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TextShadow {
    pub color: [u8; 4],
    pub dx: f64,
    pub dy: f64,
    pub blur: f64,
}

/// Bentuk vektor, digambar di tengah kanvas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapeLayer {
    /// Data path di kotak 100x100: hanya `M L C Q Z` absolut, dipisah spasi.
    pub path: String,
    /// Tinggi bentuk, fraksi dari sisi terpendek kanvas.
    pub size: f64,
    /// Perbandingan lebar terhadap tinggi (1.0 = asli).
    pub stretch: f64,
    /// Derajat searah jarum jam, di sekitar pusat bentuk.
    #[serde(default)]
    pub rotation: f64,
    #[serde(default)]
    pub fill: Option<[u8; 4]>,
    #[serde(default)]
    pub stroke: Option<Stroke>,
    /// Kalau ada, menggantikan `stroke.width` dan bisa bergerak.
    #[serde(default)]
    pub stroke_width: Option<AnimatedValue<f64>>,
    #[serde(default)]
    pub cap: LineCap,
    #[serde(default)]
    pub join: LineJoin,
    /// Hiasan di awal dan akhir garis terbuka.
    #[serde(default)]
    pub start_end: LineEnd,
    #[serde(default)]
    pub end_end: LineEnd,
}

/// Bentuk ujung garis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineCap {
    Butt,
    #[default]
    Round,
    Square,
}

/// Bentuk sudut garis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineJoin {
    Bevel,
    #[default]
    Round,
    Miter,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineEnd {
    #[default]
    None,
    Arrow,
    Circle,
    Square,
    Diamond,
    Bar,
}

impl TextLayer {
    /// Buat `TextLayer` dengan gaya default yang masuk akal: putih solid,
    /// rata tengah, tidak bold/italic.
    pub fn new(content: impl Into<String>, font_size: f64) -> Self {
        Self {
            content: content.into(),
            font_size,
            color: [255, 255, 255, 255],
            align: TextAlign::Center,
            bold: false,
            italic: false,
            font: None,
            outline: None,
            shadow: None,
            background: None,
            letter_spacing: 0.0,
            block: false,
            reveal: None,
        }
    }
}

/// Mode campur (rumus W3C compositing).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    /// Linear Dodge.
    Add,
    Darken,
    Lighten,
    SoftLight,
    Difference,
    DarkerColor,
    ColorBurn,
    LinearBurn,
    LighterColor,
    ColorDodge,
    HardLight,
    /// Soft Light setengah kekuatan.
    SoftOverlay,
    VividLight,
    LinearLight,
    PinLight,
    Exclusion,
    Subtract,
    Divide,
    Hue,
    Saturation,
    Color,
    Luminosity,
    /// Lapisan di bawah hanya tampak di dalam bentuk klip ini; latar tetap.
    Mask,
    /// Kebalikan `Mask`: lapisan di bawah dilubangi.
    Exclude,
}

/// Satu potongan media di dalam track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    /// Cara klip ini dicampur dengan lapisan di bawahnya.
    #[serde(default)]
    pub blend: BlendMode,
    /// Hapus latar berwarna (green screen).
    #[serde(default)]
    pub chroma: Option<ChromaKey>,
    /// Border dan bayangan.
    #[serde(default)]
    pub style: Option<crate::layer_style::LayerStyle>,
    /// Isi warna/gradasi.
    #[serde(default)]
    pub fill: Option<crate::fill::Fill>,
    /// Klip pembantu (null object atau kamera): tidak digambar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rig: Option<crate::rig::Rig>,
    /// ID klip null yang diikuti.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Id>,
    /// Posisi induk saat ditautkan, supaya klip tidak melompat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_bind: Option<crate::rig::Place>,
    /// Tetap di layar walau ada kamera (judul, watermark).
    #[serde(default)]
    pub ignore_camera: bool,
    /// Color grading berbasis node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<crate::grade::Grade>,
    pub id: Id,
    /// ID ke source media (file video/audio) yang direferensikan clip ini.
    pub source_id: Id,
    /// Posisi mulai clip ini di timeline (bukan di source media).
    pub start_at: TimeUs,
    /// Durasi clip ini tampil di timeline.
    pub duration: TimeUs,
    /// Titik mulai pemotongan (trim) dari source media asli.
    pub source_in: TimeUs,
    /// Animasi opacity/posisi/scale clip ini. Default `Transform::identity()`
    /// untuk clip yang belum di-keyframe.
    ///
    /// `#[serde(default)]`: supaya file project lama (disimpan sebelum
    /// field ini ada) tetap bisa dibuka — field yang hilang di JSON akan
    /// diisi `Transform::default()` (= identity) alih-alih gagal deserialize.
    #[serde(default)]
    pub transform: Transform,
    /// Kurva kecepatan playback (speed ramping): multiplier terhadap
    /// kecepatan normal — 1.0 = normal, 2.0 = dua kali lebih cepat,
    /// 0.5 = setengah kecepatan (slow motion), dst.
    ///
    /// Berbeda dari `transform` (yang nilainya dipakai langsung sebagai
    /// posisi/opacity/scale pada satu waktu), `speed` adalah *rate* yang
    /// harus **diintegrasikan** dari awal clip untuk tahu seberapa jauh
    /// posisi di source media sudah berjalan — lihat
    /// `AnimatedValue::integrate` di `keyframe.rs` dan pemakaiannya di
    /// `compositor.rs`.
    ///
    /// `#[serde(default)]` dengan alasan sama seperti `transform`: file
    /// project lama tanpa field ini akan terisi `AnimatedValue::constant(1.0)`.
    #[serde(default = "default_speed")]
    pub speed: AnimatedValue<f64>,
    /// Mask opsional yang menyembunyikan sebagian area clip ini (shape
    /// rect/ellipse atau custom vector path) — lihat `mask.rs`. `None`
    /// berarti clip tampil penuh tanpa masking, yang juga jadi default
    /// untuk clip baru maupun file project lama (`#[serde(default)]`)
    /// yang belum punya field ini.
    #[serde(default)]
    pub mask: Option<Mask>,
    /// ID grup yang menaungi clip ini, jika ada. Clip dengan `group_id` yang
    /// SAMA dianggap satu grup — bisa lintas track (mis. grup video+audio
    /// sinkron) — dan dipindah/ditransform bersama lewat `Project::move_group`.
    /// Grouping murni konsep timeline/UI (bukan hal yang mempengaruhi
    /// rendering compositor), jadi disimpan di sini, bukan di `mask.rs`
    /// atau `compositor.rs`.
    ///
    /// `None` berarti clip tidak tergabung grup apapun — default untuk clip
    /// baru maupun file project lama (`#[serde(default)]`) yang belum punya
    /// field ini.
    #[serde(default)]
    pub group_id: Option<Id>,
    /// Volume audio clip ini: 1.0 = normal, 0.0 = bisu, 2.0 = dua kali lebih
    /// keras, dst. Keyframeable (`AnimatedValue`) sehingga fade in/out bisa
    /// direpresentasikan sebagai 2 keyframe (naik dari 0 di awal / turun ke
    /// 0 di akhir clip) -- lihat `fadeInClip`/`fadeOutClip` di
    /// `audioFade.ts` (web) yang menyisipkan keyframe tsb otomatis.
    ///
    /// MURNI field DATA di engine Rust ini -- TIDAK dipakai `compositor.rs`
    /// sama sekali (compositor hanya visual), karena TIDAK ADA audio mixdown
    /// di Rust (sama seperti `Track::muted`, lihat catatan modul di
    /// `compositor.rs`). Dicek di `audioMixdown.ts` (export) dan
    /// `audioPlaybackScheduler.ts` (preview realtime) lewat `GainNode`.
    /// Disimpan di sini (bukan hanya di TypeScript) supaya tetap satu sumber
    /// kebenaran yang persisten lintas platform (native project file Rust,
    /// `.montela` web) -- konsisten dengan `speed`/`mask` yang juga field
    /// data murni di `Clip`.
    ///
    /// `#[serde(default)]`: file project lama default volume 1.0 (normal),
    /// identik perilakunya dengan sebelum field ini ada.
    #[serde(default = "default_volume")]
    pub volume: AnimatedValue<f64>,
    /// Layer teks opsional. Kalau `Some`, clip ini dirender sebagai teks
    /// (lewat `media/text.rs::render_text_layer`) alih-alih mencoba
    /// me-resolve `source_id` lewat `SourceResolver` seperti clip media
    /// biasa — lihat `compositor.rs::render_at`.
    ///
    /// `source_id` tetap wajib diisi (konsisten dengan constructor
    /// `Clip::new`, dan supaya UI tetap bisa memakainya sebagai identifier
    /// unik clip teks di timeline kalau perlu), tapi TIDAK dipakai untuk
    /// resolve decoder saat `text` ada — isinya diabaikan compositor untuk
    /// clip semacam ini.
    ///
    /// `None` adalah default untuk clip media biasa maupun file project
    /// lama (`#[serde(default)]`) yang belum punya field ini.
    #[serde(default)]
    pub text: Option<TextLayer>,
    /// Transisi di AWAL clip ini (crossfade dengan clip sebelumnya di track
    /// yang sama, atau fade-from-black) -- lihat `transition.rs` untuk
    /// penjelasan lengkap kenapa ini tidak membuat clip benar-benar overlap
    /// di data timeline. `None` (default clip baru maupun file project lama,
    /// `#[serde(default)]`) berarti clip muncul langsung tanpa transisi.
    #[serde(default)]
    pub transition_in: Option<crate::transition::TransitionIn>,
    /// Transisi di AKHIR clip ini (fade-to-black). `None` adalah default,
    /// sama seperti `transition_in`.
    #[serde(default)]
    pub transition_out: Option<crate::transition::TransitionOut>,
    /// Efek warna & blur dasar (brightness/contrast/saturation/grayscale/
    /// blur), semua bisa di-keyframe -- lihat `effects.rs`. `None` (default
    /// clip baru maupun file project lama, `#[serde(default)]`) berarti
    /// tidak ada efek diterapkan sama sekali.
    #[serde(default)]
    pub effects: Option<crate::effects::Effects>,
    /// Putar 90°, balik, dan potong tepi frame source (video/gambar).
    #[serde(default)]
    pub framing: Option<Framing>,
    /// Klip bentuk vektor; seperti `text`, tidak punya file sumber.
    #[serde(default)]
    pub shape: Option<ShapeLayer>,
}

/// Perapian frame source. Urutan: putar, balik, lalu potong, jadi tepi
/// potongan selalu mengacu ke gambar yang dilihat user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Framing {
    /// Putaran searah jarum jam dalam kelipatan 90°.
    pub quarter_turns: u8,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    /// Bagian yang dibuang dari tiap tepi, fraksi 0.0..1.0 dari sisi frame.
    pub crop_left: f64,
    pub crop_top: f64,
    pub crop_right: f64,
    pub crop_bottom: f64,
}

/// Nilai default untuk field `speed`: kecepatan normal (1.0x) konstan.
/// Dipakai baik sebagai default saat membuat `Clip` baru maupun sebagai
/// fallback `#[serde(default = ...)]` saat deserialize file project lama.
fn default_speed() -> AnimatedValue<f64> {
    AnimatedValue::constant(1.0)
}

/// Dipakai baik sebagai default saat membuat `Clip` baru maupun sebagai
/// fallback `#[serde(default = ...)]` saat deserialize file project lama
/// (sebelum field `volume` ada) -- 1.0 = volume normal.
fn default_volume() -> AnimatedValue<f64> {
    AnimatedValue::constant(1.0)
}

impl Clip {
    pub fn new(
        id: impl Into<Id>,
        source_id: impl Into<Id>,
        start_at: TimeUs,
        duration: TimeUs,
    ) -> Result<Self, TimelineError> {
        if duration <= 0 {
            return Err(TimelineError::InvalidDuration);
        }
        Ok(Self {
            blend: BlendMode::Normal,
            chroma: None,
            style: None,
            fill: None,
            grade: None,
            rig: None,
            parent: None,
            parent_bind: None,
            ignore_camera: false,
            id: id.into(),
            source_id: source_id.into(),
            start_at,
            duration,
            source_in: 0,
            transform: Transform::identity(),
            speed: default_speed(),
            mask: None,
            group_id: None,
            volume: default_volume(),
            text: None,
            transition_in: None,
            transition_out: None,
            effects: None,
            framing: None,
            shape: None,
        })
    }

    /// Helper untuk membuat clip teks: `source_id` di-generate otomatis
    /// (lihat dokumentasi `Clip::text`, tidak dipakai untuk resolve decoder),
    /// `text` langsung diisi. Dipakai supaya pemanggil tidak perlu
    /// memikirkan `source_id` palsu untuk clip teks secara manual.
    pub fn new_text(
        id: impl Into<Id>,
        start_at: TimeUs,
        duration: TimeUs,
        text: TextLayer,
    ) -> Result<Self, TimelineError> {
        let id = id.into();
        let mut clip = Self::new(id.clone(), format!("text:{id}"), start_at, duration)?;
        clip.text = Some(text);
        Ok(clip)
    }

    /// Waktu relatif terhadap awal clip ini, dipakai untuk mengevaluasi
    /// keyframe transform. Mengembalikan 0 jika `absolute_time` sebelum
    /// clip ini mulai (di-clamp, tidak negatif).
    pub fn relative_time(&self, absolute_time: TimeUs) -> TimeUs {
        (absolute_time - self.start_at).max(0)
    }

    /// Posisi di source media pada waktu timeline absolut `absolute_time`,
    /// dengan memperhitungkan `source_in` (titik trim) dan `speed` (speed
    /// ramping). Mengintegrasikan kurva speed dari awal clip (waktu
    /// relatif 0) sampai `relative_time(absolute_time)`, supaya percepatan/
    /// perlambatan yang terjadi SEBELUM waktu ini ikut terhitung, bukan
    /// cuma mengalikan speed sesaat dengan waktu yang berlalu.
    pub fn source_position_at(&self, absolute_time: TimeUs) -> TimeUs {
        let relative = self.relative_time(absolute_time);
        let elapsed_in_source = self.speed.integrate(0, relative);
        self.source_in + elapsed_in_source.round() as TimeUs
    }

    /// Posisi akhir clip ini di timeline (eksklusif).
    pub fn end_at(&self) -> TimeUs {
        self.start_at + self.duration
    }

    /// Potong clip ini jadi dua di posisi waktu RELATIF `split_at` (0 =
    /// awal clip), mengembalikan `(clip_kiri, clip_kanan)`. `clip_kiri`
    /// mewarisi `self.id` apa adanya (supaya referensi lain yang sudah ada
    /// ke clip ini -- mis. `group_id` dari clip lain yang menunjuk ke sini
    /// lewat UI -- tetap valid), `clip_kanan` dapat id baru dari pemanggil
    /// (`new_right_id`, di-generate `Project::split_clip` karena di sinilah
    /// id unik dalam project dijamin tidak bentrok).
    ///
    /// Aturan per field (lihat juga `AnimatedValue::split_at`,
    /// `Transform::split_at`, `Effects::split_at`):
    /// - `duration`/`start_at`: dipotong tepat di `split_at`, tanpa gap.
    /// - `source_in`: clip kanan mulai dari titik source media yang sesuai
    ///   dengan `split_at` menurut kurva `speed` (bukan cuma `source_in +
    ///   split_at` mentah -- itu akan salah kalau speed bukan 1.0x).
    /// - `transform`/`speed`/`effects`: clip kiri dibiarkan APA ADANYA
    ///   (keyframe di luar durasi barunya otomatis tidak terpakai lagi,
    ///   `AnimatedValue::value_at` tidak mengekstrapolasi), clip kanan
    ///   di-reindex lewat `split_at` masing-masing tipe.
    /// - `mask`: digandakan apa adanya ke kedua clip (TIDAK di-split
    ///   koordinatnya) -- mask sengaja dibiarkan sederhana dulu, user bisa
    ///   menyesuaikan manual lewat UI kalau perlu beda antara kiri/kanan.
    /// - `group_id`: ikut digandakan ke clip kanan -- clip hasil split dari
    ///   clip yang sudah tergabung grup dianggap tetap satu grup yang sama.
    /// - `transition_in`/`transition_out`: clip kiri kehilangan
    ///   `transition_out` (sekarang berakhir di titik potong, bukan di
    ///   akhir asli), clip kanan kehilangan `transition_in` (sekarang mulai
    ///   di titik potong, bukan di awal asli) -- keduanya tidak lagi
    ///   berbatasan dengan clip tetangga ASLI yang jadi alasan transisi itu
    ///   dipasang.
    pub fn split_at(
        &self,
        split_at: TimeUs,
        new_right_id: impl Into<Id>,
    ) -> Result<(Clip, Clip), TimelineError> {
        if split_at <= 0 || split_at >= self.duration {
            return Err(TimelineError::SplitPointOutsideClip {
                clip_id: self.id.clone(),
            });
        }

        let mut left = self.clone();
        left.duration = split_at;
        left.transition_out = None;

        let mut right = self.clone();
        right.id = new_right_id.into();
        right.start_at = self.start_at + split_at;
        right.duration = self.duration - split_at;
        right.source_in = self.source_in + self.speed.integrate(0, split_at).round() as TimeUs;
        right.transform = self.transform.split_at(split_at);
        right.speed = self.speed.split_at(split_at);
        right.effects = self.effects.as_ref().map(|e| e.split_at(split_at));
        right.volume = self.volume.split_at(split_at);
        right.transition_in = None;

        Ok((left, right))
    }

    /// Cek apakah rentang waktu clip ini bertumpuk dengan clip lain.
    fn overlaps(&self, other: &Clip) -> bool {
        self.start_at < other.end_at() && other.start_at < self.end_at()
    }
}

/// Satu jalur (track) dalam timeline, berisi urutan clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: Id,
    pub kind: TrackKind,
    pub name: String,
    /// Track terkunci: mencegah clip di dalamnya dipindah/diedit lewat UI.
    /// Tidak memengaruhi render/compositing sama sekali -- murni constraint
    /// interaksi UI, jadi compositor (lihat `compositor.rs`) tidak perlu tahu
    /// soal field ini. `#[serde(default)]` supaya file project lama (dibuat
    /// sebelum field ini ada) tetap valid, default `false` (tidak terkunci).
    #[serde(default)]
    pub locked: bool,
    /// Track dibisukan: clip audio di track ini (atau audio yang diekstrak
    /// dari video di track ini) tidak ikut dicampur ke output suara. TIDAK
    /// memengaruhi render visual -- murni dicek di sisi audio mixdown/
    /// playback (lihat `audioMixdown.ts`/`audioPlaybackScheduler.ts` di web,
    /// karena mixdown audio memang tidak ada di engine Rust, lihat komentar
    /// di `compositor.rs`). `#[serde(default)]`, default `false`.
    #[serde(default)]
    pub muted: bool,
    /// Track di-solo: ketika ADA SATU ATAU LEBIH track di project dengan
    /// `solo == true`, hanya track-track yang di-solo itu yang ikut dicampur
    /// ke output suara -- semua track lain (termasuk yang `muted == false`)
    /// dibungkam sementara, seolah ikut ter-mute. Ini murni aturan audio
    /// mixdown/playback (sama persis dengan `muted`, lihat catatan di atas:
    /// dicek di `audioMixdown.ts`/`audioPlaybackScheduler.ts`, bukan di
    /// engine Rust). TIDAK memengaruhi render visual sama sekali. Ketika
    /// TIDAK ADA track yang di-solo sama sekali, field ini tidak berefek apa
    /// pun (semua track kembali mengikuti `muted` masing-masing seperti
    /// biasa). `#[serde(default)]`, default `false`.
    #[serde(default)]
    pub solo: bool,
    /// Pengaturan mixer baris ini.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mix: Option<crate::audio_fx::Channel>,
    /// Track disembunyikan: track ini di-skip seluruhnya saat compositing
    /// frame (lihat `compositor.rs::render_at`), seolah-olah tidak ada,
    /// termasuk untuk export (export juga lewat `render_at` yang sama).
    /// `#[serde(default)]`, default `false` (track terlihat).
    #[serde(default)]
    pub hidden: bool,
    clips: Vec<Clip>,
}

impl Track {
    pub fn new(id: impl Into<Id>, kind: TrackKind, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind,
            name: name.into(),
            locked: false,
            muted: false,
            solo: false,
            mix: None,
            hidden: false,
            clips: Vec::new(),
        }
    }

    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    /// Apakah track ini akan terdengar saat mixdown audio, dengan
    /// mempertimbangkan `muted` DAN `solo` dari SELURUH track di project
    /// (`all_tracks`) -- bukan hanya `self`. Mirror persis `isTrackAudible()`
    /// di `web/src/timelineTypes.ts` (lihat dokumentasi di sana untuk
    /// penjelasan aturan solo/mute lengkap): kalau ADA satu atau lebih track
    /// di `all_tracks` dengan `solo == true`, hanya track yang `solo == true`
    /// yang audible (mute diabaikan untuk kasus ini); kalau TIDAK ADA track
    /// yang di-solo sama sekali, berlaku aturan biasa (audible kecuali
    /// `muted == true`).
    ///
    /// Dipakai `audio_mixer.rs` (mixdown audio native/FFmpeg) -- jalur web
    /// (`audioMixdown.ts`) punya logic terpisah karena bekerja dengan tipe
    /// data JS sendiri (`TrackData`), bukan `Track` Rust ini.
    pub fn is_audible(&self, all_tracks: &[Track]) -> bool {
        let any_solo = all_tracks.iter().any(|t| t.solo);
        if any_solo {
            self.solo
        } else {
            !self.muted
        }
    }

    /// Tambahkan clip ke track ini. Gagal jika clip bertumpuk dengan clip lain.
    pub fn add_clip(&mut self, clip: Clip) -> Result<(), TimelineError> {
        if let Some(existing) = self.clips.iter().find(|c| c.overlaps(&clip)) {
            return Err(TimelineError::ClipOverlap {
                track_id: self.id.clone(),
                with_clip_id: existing.id.clone(),
            });
        }
        self.clips.push(clip);
        self.clips.sort_by_key(|c| c.start_at);
        Ok(())
    }

    pub fn remove_clip(&mut self, clip_id: &str) -> Result<(), TimelineError> {
        let len_before = self.clips.len();
        self.clips.retain(|c| c.id != clip_id);
        if self.clips.len() == len_before {
            return Err(TimelineError::ClipNotFound(clip_id.to_string()));
        }
        Ok(())
    }
}

/// Warna latar project. `Checker` menandai latar transparan dengan pola
/// kotak-kotak (ikut terekspor, karena MP4 tidak menyimpan transparansi).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Background {
    #[default]
    Empty,
    Black,
    White,
    LightGray,
    Green,
    Blue,
    Checker,
}

/// Satu project edit: kumpulan track yang membentuk sebuah timeline.
///
/// `track_index` sengaja tidak diserialize (`#[serde(skip)]`) karena ia
/// cuma cache lookup yang diturunkan dari `tracks` — menyimpannya di file
/// hanya menambah ukuran file dan berisiko jadi tidak sinkron kalau file
/// diedit manual. Saat deserialize, `track_index` direkonstruksi ulang
/// lewat `rebuild_index()` (lihat `project.rs`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    /// Latar tetap di bawah semua track (bukan klip).
    #[serde(default)]
    pub background: Background,
    tracks: Vec<Track>,
    /// Jalur master mixer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub master: Option<crate::audio_fx::Channel>,
    #[serde(skip)]
    track_index: HashMap<Id, usize>,
}

impl Project {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            background: Background::Empty,
            tracks: Vec::new(),
            master: None,
            track_index: HashMap::new(),
        }
    }

    /// Bangun ulang `track_index` dari isi `tracks`. HARUS dipanggil setelah
    /// deserialize manual dari JSON eksternal (`track_index` tidak ikut
    /// tersimpan di file, lihat catatan di atas) -- dipakai tiap binding
    /// platform yang menerima project JSON dari luar: `wasm_api.rs` (web),
    /// `mobile/rust/src/lib.rs` (Android). `pub` (bukan `pub(crate)`) karena
    /// binding platform itu crate terpisah dari `engine-core` sendiri (lihat
    /// `docs/mobile-architecture.md`).
    pub fn rebuild_index(&mut self) {
        self.track_index = self
            .tracks
            .iter()
            .enumerate()
            .map(|(idx, t)| (t.id.clone(), idx))
            .collect();
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn add_track(&mut self, track: Track) {
        self.track_index.insert(track.id.clone(), self.tracks.len());
        self.tracks.push(track);
    }

    pub fn track_mut(&mut self, track_id: &str) -> Result<&mut Track, TimelineError> {
        let idx = self
            .track_index
            .get(track_id)
            .ok_or_else(|| TimelineError::TrackNotFound(track_id.to_string()))?;
        Ok(&mut self.tracks[*idx])
    }

    /// Total durasi project: posisi akhir clip paling jauh di seluruh track.
    pub fn duration(&self) -> TimeUs {
        self.tracks
            .iter()
            .flat_map(|t| t.clips())
            .map(|c| c.end_at())
            .max()
            .unwrap_or(0)
    }

    /// Gabungkan clip-clip yang direferensikan lewat `(track_id, clip_id)`
    /// jadi satu grup ber-`group_id`, supaya nanti bisa dipindah bersama
    /// lewat `move_group`. Grup BOLEH lintas track (mis. menggabungkan clip
    /// video dengan clip audio yang harus tetap sinkron).
    ///
    /// `group_id` diberikan oleh pemanggil (bukan di-generate di sini) —
    /// konsisten dengan pola ID di seluruh engine ini, di mana semua ID
    /// (`Clip::new`, `Track::new`, dst) juga diberikan oleh pemanggil,
    /// bukan auto-generate, supaya UI/pemanggil yang mengendalikan skema
    /// ID-nya sendiri.
    ///
    /// Gagal (tanpa mengubah apapun) jika: kurang dari 2 referensi clip
    /// diberikan, ada referensi yang tidak ditemukan, atau `group_id` sudah
    /// dipakai grup lain yang ada (untuk mencegah tertukar/gabung tanpa
    /// sengaja — panggil `ungroup` dulu kalau memang mau membentuk ulang).
    pub fn group_clips(
        &mut self,
        group_id: impl Into<Id>,
        refs: &[(Id, Id)],
    ) -> Result<(), TimelineError> {
        if refs.len() < 2 {
            return Err(TimelineError::GroupNeedsAtLeastTwoClips);
        }
        let group_id = group_id.into();

        if self
            .tracks
            .iter()
            .flat_map(|t| t.clips())
            .any(|c| c.group_id.as_ref() == Some(&group_id))
        {
            return Err(TimelineError::GroupIdAlreadyExists(group_id));
        }

        // Validasi semua referensi ada SEBELUM mengubah apapun, supaya
        // operasi ini atomic (semua clip ter-group, atau tidak ada yang
        // berubah sama sekali).
        for (track_id, clip_id) in refs {
            let track = self.track_mut(track_id)?;
            if !track.clips.iter().any(|c| &c.id == clip_id) {
                return Err(TimelineError::ClipNotFound(clip_id.clone()));
            }
        }

        for (track_id, clip_id) in refs {
            let track = self.track_mut(track_id)?;
            if let Some(clip) = track.clips.iter_mut().find(|c| &c.id == clip_id) {
                clip.group_id = Some(group_id.clone());
            }
        }

        Ok(())
    }

    /// Lepaskan semua clip anggota `group_id` dari grup tersebut (set
    /// `group_id`-nya jadi `None`), di track manapun mereka berada.
    pub fn ungroup(&mut self, group_id: &str) -> Result<(), TimelineError> {
        let mut found = false;
        for track in &mut self.tracks {
            for clip in &mut track.clips {
                if clip.group_id.as_deref() == Some(group_id) {
                    clip.group_id = None;
                    found = true;
                }
            }
        }
        if !found {
            return Err(TimelineError::GroupNotFound(group_id.to_string()));
        }
        Ok(())
    }

    /// Daftar `(track_id, clip_id)` semua anggota grup `group_id`, di track
    /// manapun mereka berada. Berguna buat UI yang ingin menyorot/memilih
    /// seluruh anggota grup saat salah satu clip-nya diklik.
    pub fn group_members(&self, group_id: &str) -> Vec<(Id, Id)> {
        self.tracks
            .iter()
            .flat_map(|t| {
                t.clips
                    .iter()
                    .filter(move |c| c.group_id.as_deref() == Some(group_id))
                    .map(move |c| (t.id.clone(), c.id.clone()))
            })
            .collect()
    }

    /// Geser seluruh anggota grup `group_id` sebesar `delta` microseconds
    /// (boleh negatif, untuk geser ke kiri). Operasi ini ATOMIC: divalidasi
    /// dulu bahwa SEMUA anggota grup bisa pindah tanpa bertumpuk dengan clip
    /// LAIN (di luar grup) di track yang sama — kalau ada satu saja yang
    /// akan overlap, seluruh operasi dibatalkan dan tidak ada clip yang
    /// berubah posisi sama sekali.
    ///
    /// Pergerakan dalam grup sendiri (antar sesama anggota) tidak dicek
    /// overlap-nya di sini karena validasi dilakukan dengan cara
    /// "keluarkan dulu semua anggota grup dari track-nya masing-masing,
    /// cek posisi baru terhadap SISA clip (non-anggota), baru masukkan
    /// lagi" — jadi anggota grup tidak akan saling memblokir satu sama
    /// lain meskipun geraknya membuat mereka tetap bertampalan satu sama
    /// lain (yang memang wajar untuk clip video+audio yang sengaja dibuat
    /// bertumpukan waktu di track berbeda).
    pub fn move_group(&mut self, group_id: &str, delta: TimeUs) -> Result<(), TimelineError> {
        let members = self.group_members(group_id);
        if members.is_empty() {
            return Err(TimelineError::GroupNotFound(group_id.to_string()));
        }

        // Validasi dulu: delta tidak boleh membuat posisi manapun jadi
        // negatif. Dicek sebelum mengeluarkan clip apapun dari track-nya,
        // supaya kalau gagal, tidak ada state yang perlu di-restore sama
        // sekali (operasi belum menyentuh apapun).
        for (track_id, clip_id) in &members {
            let track = self.track_mut(track_id)?;
            let clip = track
                .clips
                .iter()
                .find(|c| &c.id == clip_id)
                .ok_or_else(|| TimelineError::ClipNotFound(clip_id.clone()))?;
            if clip.start_at + delta < 0 {
                return Err(TimelineError::InvalidDuration);
            }
        }

        // Fase 1: keluarkan SEMUA anggota grup dari track-nya masing-masing,
        // simpan clip ASLI (start_at belum diubah) berpasangan dengan
        // track_id-nya. Dengan semua anggota keluar, Fase 2 bisa memvalidasi
        // overlap posisi baru murni terhadap clip NON-anggota saja — anggota
        // grup tidak akan saling memblokir satu sama lain, yang memang wajar
        // untuk clip video+audio yang sengaja tetap bertumpukan di track
        // berbeda.
        let mut original: Vec<(Id, Clip)> = Vec::with_capacity(members.len());
        for (track_id, clip_id) in &members {
            let track = self.track_mut(track_id)?;
            let idx = track
                .clips
                .iter()
                .position(|c| &c.id == clip_id)
                .expect("sudah divalidasi ada di langkah sebelumnya");
            let clip = track.clips.remove(idx);
            original.push((track_id.clone(), clip));
        }

        // Fase 2: coba masukkan lagi semua clip dengan start_at + delta.
        // Kalau SATU SAJA gagal (overlap dengan clip non-anggota), batalkan
        // total — masukkan ulang SEMUA anggota (termasuk yang belum sempat
        // dicoba) dengan posisi ASLI-nya, baik yang sudah berhasil masuk
        // dengan posisi baru maupun yang belum.
        let mut inserted_with_new_position: Vec<Id> = Vec::with_capacity(original.len());
        for (i, (track_id, original_clip)) in original.iter().enumerate() {
            let mut moved_clip = original_clip.clone();
            moved_clip.start_at += delta;

            let insert_result = self
                .track_mut(track_id)
                .and_then(|t| t.add_clip(moved_clip));

            if let Err(_overlap_err) = insert_result {
                let failing_clip_id = original_clip.id.clone();

                // Batalkan clip yang SUDAH berhasil masuk dengan posisi baru
                // (0..i): keluarkan lagi, lalu masukkan ulang dengan posisi asli.
                for id in &inserted_with_new_position {
                    if let Some((tid, orig)) = original.iter().find(|(_, c)| &c.id == id) {
                        if let Ok(t) = self.track_mut(tid) {
                            let _ = t.remove_clip(id);
                            let _ = t.add_clip(orig.clone());
                        }
                    }
                }
                // Clip yang BELUM sempat dicoba sama sekali (i..) tidak
                // pernah dikeluarkan ulang-masuk di loop ini, tapi SUDAH
                // dikeluarkan di Fase 1 — masukkan kembali dengan posisi asli.
                for (tid, orig) in original.iter().skip(i) {
                    if let Ok(t) = self.track_mut(tid) {
                        let _ = t.add_clip(orig.clone());
                    }
                }

                return Err(TimelineError::GroupMoveWouldOverlap {
                    clip_id: failing_clip_id,
                });
            }

            inserted_with_new_position.push(original_clip.id.clone());
        }

        Ok(())
    }

    /// Potong clip `clip_id` di track `track_id` jadi dua clip terpisah di
    /// posisi waktu ABSOLUT `split_at_absolute` (posisi playhead, bukan
    /// relatif ke clip) -- lihat `Clip::split_at` untuk aturan lengkap per
    /// field. Clip kiri memakai id lama (`clip_id`), clip kanan diberi id
    /// baru `new_right_clip_id` (dibuat unik oleh pemanggil/UI, sama seperti
    /// pola id clip lain di codebase ini -- lihat `wasm_api.rs`).
    ///
    /// Clip hasil split TIDAK pernah overlap satu sama lain atau dengan clip
    /// lain (keduanya persis mengisi rentang clip asli tanpa gap/tumpang
    /// tindih), jadi tidak perlu validasi overlap seperti `add_clip` biasa.
    pub fn split_clip(
        &mut self,
        track_id: &str,
        clip_id: &str,
        split_at_absolute: TimeUs,
        new_right_clip_id: impl Into<Id>,
    ) -> Result<(), TimelineError> {
        let track = self.track_mut(track_id)?;
        let idx = track
            .clips
            .iter()
            .position(|c| c.id == clip_id)
            .ok_or_else(|| TimelineError::ClipNotFound(clip_id.to_string()))?;

        let original = &track.clips[idx];
        let split_at_relative = split_at_absolute - original.start_at;
        let (left, right) = original.split_at(split_at_relative, new_right_clip_id)?;

        track.clips.splice(idx..=idx, [left, right]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_rejects_zero_or_negative_duration() {
        assert_eq!(
            Clip::new("c1", "src1", 0, 0),
            Err(TimelineError::InvalidDuration)
        );
        assert_eq!(
            Clip::new("c1", "src1", 0, -5),
            Err(TimelineError::InvalidDuration)
        );
    }

    #[test]
    fn clip_end_at_is_start_plus_duration() {
        let clip = Clip::new("c1", "src1", 1_000, 5_000).unwrap();
        assert_eq!(clip.end_at(), 6_000);
    }

    #[test]
    fn track_accepts_non_overlapping_clips() {
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "src1", 0, 1_000).unwrap())
            .unwrap();
        track
            .add_clip(Clip::new("c2", "src1", 1_000, 1_000).unwrap())
            .unwrap();
        assert_eq!(track.clips().len(), 2);
    }

    #[test]
    fn track_rejects_overlapping_clips() {
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "src1", 0, 1_000).unwrap())
            .unwrap();
        let result = track.add_clip(Clip::new("c2", "src1", 500, 1_000).unwrap());
        assert_eq!(
            result,
            Err(TimelineError::ClipOverlap {
                track_id: "t1".to_string(),
                with_clip_id: "c1".to_string(),
            })
        );
    }

    #[test]
    fn track_remove_clip_works_and_errors_on_missing() {
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "src1", 0, 1_000).unwrap())
            .unwrap();
        track.remove_clip("c1").unwrap();
        assert!(track.clips().is_empty());
        assert_eq!(
            track.remove_clip("c1"),
            Err(TimelineError::ClipNotFound("c1".to_string()))
        );
    }

    #[test]
    fn project_duration_is_max_clip_end() {
        let mut project = Project::new("Test Project");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "src1", 0, 1_000).unwrap())
            .unwrap();
        track
            .add_clip(Clip::new("c2", "src1", 2_000, 3_000).unwrap())
            .unwrap();
        project.add_track(track);
        assert_eq!(project.duration(), 5_000);
    }

    #[test]
    fn project_duration_is_zero_for_empty_project() {
        let project = Project::new("Empty");
        assert_eq!(project.duration(), 0);
    }

    #[test]
    fn project_track_mut_errors_on_missing_track() {
        let mut project = Project::new("Test");
        assert_eq!(
            project.track_mut("nonexistent"),
            Err(TimelineError::TrackNotFound("nonexistent".to_string()))
        );
    }

    // --- Grouping ---

    fn project_with_two_tracks_two_clips_each() -> Project {
        let mut project = Project::new("Test");

        let mut video = Track::new("video", TrackKind::Video, "Video");
        video
            .add_clip(Clip::new("v1", "src", 0, 1_000).unwrap())
            .unwrap();
        video
            .add_clip(Clip::new("v2", "src", 5_000, 1_000).unwrap())
            .unwrap();
        project.add_track(video);

        let mut audio = Track::new("audio", TrackKind::Audio, "Audio");
        audio
            .add_clip(Clip::new("a1", "src", 0, 1_000).unwrap())
            .unwrap();
        audio
            .add_clip(Clip::new("a2", "src", 5_000, 1_000).unwrap())
            .unwrap();
        project.add_track(audio);

        project
    }

    #[test]
    fn group_clips_sets_same_group_id_across_tracks() {
        let mut project = project_with_two_tracks_two_clips_each();
        project
            .group_clips(
                "g1",
                &[
                    ("video".to_string(), "v1".to_string()),
                    ("audio".to_string(), "a1".to_string()),
                ],
            )
            .unwrap();

        let v1 = project
            .tracks()
            .iter()
            .find(|t| t.id == "video")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "v1")
            .unwrap();
        let a1 = project
            .tracks()
            .iter()
            .find(|t| t.id == "audio")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "a1")
            .unwrap();
        assert_eq!(v1.group_id.as_deref(), Some("g1"));
        assert_eq!(a1.group_id.as_deref(), Some("g1"));

        // Clip yang tidak direferensikan tidak ikut ter-group.
        let v2 = project
            .tracks()
            .iter()
            .find(|t| t.id == "video")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "v2")
            .unwrap();
        assert_eq!(v2.group_id, None);
    }

    #[test]
    fn group_clips_fails_with_fewer_than_two_refs() {
        let mut project = project_with_two_tracks_two_clips_each();
        let result = project.group_clips("g1", &[("video".to_string(), "v1".to_string())]);
        assert_eq!(result, Err(TimelineError::GroupNeedsAtLeastTwoClips));
    }

    #[test]
    fn group_clips_fails_and_changes_nothing_if_one_ref_missing() {
        let mut project = project_with_two_tracks_two_clips_each();
        let result = project.group_clips(
            "g1",
            &[
                ("video".to_string(), "v1".to_string()),
                ("video".to_string(), "does-not-exist".to_string()),
            ],
        );
        assert!(result.is_err());

        // Atomic: v1 TIDAK boleh ter-group walau referensi pertamanya valid,
        // karena referensi kedua gagal.
        let v1 = project
            .tracks()
            .iter()
            .find(|t| t.id == "video")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "v1")
            .unwrap();
        assert_eq!(v1.group_id, None);
    }

    #[test]
    fn group_clips_fails_if_group_id_already_used() {
        let mut project = project_with_two_tracks_two_clips_each();
        project
            .group_clips(
                "g1",
                &[
                    ("video".to_string(), "v1".to_string()),
                    ("audio".to_string(), "a1".to_string()),
                ],
            )
            .unwrap();

        let result = project.group_clips(
            "g1",
            &[
                ("video".to_string(), "v2".to_string()),
                ("audio".to_string(), "a2".to_string()),
            ],
        );
        assert_eq!(
            result,
            Err(TimelineError::GroupIdAlreadyExists("g1".to_string()))
        );
    }

    #[test]
    fn ungroup_clears_group_id_from_all_members() {
        let mut project = project_with_two_tracks_two_clips_each();
        project
            .group_clips(
                "g1",
                &[
                    ("video".to_string(), "v1".to_string()),
                    ("audio".to_string(), "a1".to_string()),
                ],
            )
            .unwrap();

        project.ungroup("g1").unwrap();

        let v1 = project
            .tracks()
            .iter()
            .find(|t| t.id == "video")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "v1")
            .unwrap();
        let a1 = project
            .tracks()
            .iter()
            .find(|t| t.id == "audio")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "a1")
            .unwrap();
        assert_eq!(v1.group_id, None);
        assert_eq!(a1.group_id, None);
    }

    #[test]
    fn ungroup_fails_for_nonexistent_group() {
        let mut project = project_with_two_tracks_two_clips_each();
        assert_eq!(
            project.ungroup("does-not-exist"),
            Err(TimelineError::GroupNotFound("does-not-exist".to_string()))
        );
    }

    #[test]
    fn group_members_lists_all_clips_across_tracks() {
        let mut project = project_with_two_tracks_two_clips_each();
        project
            .group_clips(
                "g1",
                &[
                    ("video".to_string(), "v1".to_string()),
                    ("audio".to_string(), "a1".to_string()),
                ],
            )
            .unwrap();

        let mut members = project.group_members("g1");
        members.sort();
        assert_eq!(
            members,
            vec![
                ("audio".to_string(), "a1".to_string()),
                ("video".to_string(), "v1".to_string())
            ]
        );
    }

    #[test]
    fn move_group_shifts_all_members_by_delta_across_tracks() {
        let mut project = project_with_two_tracks_two_clips_each();
        project
            .group_clips(
                "g1",
                &[
                    ("video".to_string(), "v1".to_string()),
                    ("audio".to_string(), "a1".to_string()),
                ],
            )
            .unwrap();

        project.move_group("g1", 2_000).unwrap();

        let v1 = project
            .tracks()
            .iter()
            .find(|t| t.id == "video")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "v1")
            .unwrap();
        let a1 = project
            .tracks()
            .iter()
            .find(|t| t.id == "audio")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "a1")
            .unwrap();
        assert_eq!(v1.start_at, 2_000);
        assert_eq!(a1.start_at, 2_000);
        // group_id tetap melekat setelah dipindah.
        assert_eq!(v1.group_id.as_deref(), Some("g1"));
    }

    #[test]
    fn move_group_rejects_negative_resulting_position_and_changes_nothing() {
        let mut project = project_with_two_tracks_two_clips_each();
        project
            .group_clips(
                "g1",
                &[
                    ("video".to_string(), "v1".to_string()),
                    ("audio".to_string(), "a1".to_string()),
                ],
            )
            .unwrap();

        let result = project.move_group("g1", -5_000); // v1/a1 start_at=0, delta=-5000 -> negatif
        assert_eq!(result, Err(TimelineError::InvalidDuration));

        // Tidak ada yang berubah sama sekali.
        let v1 = project
            .tracks()
            .iter()
            .find(|t| t.id == "video")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "v1")
            .unwrap();
        assert_eq!(v1.start_at, 0);
    }

    #[test]
    fn move_group_is_atomic_when_one_member_would_overlap_non_member_clip() {
        // v1 (start=0) dan a1 (start=0) digrup. Geser +5000 akan membuat
        // v1 baru (start=5000) bertumpuk dengan v2 (start=5000, non-anggota)
        // di track video — HARUS gagal dan TIDAK ada satupun clip berubah,
        // termasuk a1 yang sendirinya tidak akan overlap di track audio.
        let mut project = project_with_two_tracks_two_clips_each();
        project
            .group_clips(
                "g1",
                &[
                    ("video".to_string(), "v1".to_string()),
                    ("audio".to_string(), "a1".to_string()),
                ],
            )
            .unwrap();

        let result = project.move_group("g1", 5_000);
        assert!(matches!(
            result,
            Err(TimelineError::GroupMoveWouldOverlap { .. })
        ));

        // Atomic: baik v1 MAUPUN a1 harus tetap di posisi semula (0), bukan
        // hanya v1 yang gagal sementara a1 sudah terlanjur pindah.
        let v1 = project
            .tracks()
            .iter()
            .find(|t| t.id == "video")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "v1")
            .unwrap();
        let a1 = project
            .tracks()
            .iter()
            .find(|t| t.id == "audio")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "a1")
            .unwrap();
        assert_eq!(
            v1.start_at, 0,
            "v1 harus tetap di posisi semula setelah move_group dibatalkan"
        );
        assert_eq!(
            a1.start_at, 0,
            "a1 (anggota grup lain yg sempat berhasil pindah) harus di-restore juga"
        );

        // Clip non-anggota (v2) juga tidak boleh berubah.
        let v2 = project
            .tracks()
            .iter()
            .find(|t| t.id == "video")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "v2")
            .unwrap();
        assert_eq!(v2.start_at, 5_000);
    }

    #[test]
    fn move_group_allows_members_to_remain_overlapping_each_other_across_tracks() {
        // Anggota grup yang sengaja bertampalan waktu di track BERBEDA
        // (video+audio sinkron) tidak boleh saling memblokir satu sama lain
        // saat dipindah bersama.
        let mut project = project_with_two_tracks_two_clips_each();
        project
            .group_clips(
                "g1",
                &[
                    ("video".to_string(), "v1".to_string()),
                    ("audio".to_string(), "a1".to_string()),
                ],
            )
            .unwrap();

        // v1 dan a1 sama-sama start_at=0..1000 (sudah bertampalan secara
        // waktu, tapi beda track) — geser +1000 (masih di bawah v2/a2 yg di
        // 5000) harus berhasil tanpa masalah.
        let result = project.move_group("g1", 1_000);
        assert!(result.is_ok());

        let v1 = project
            .tracks()
            .iter()
            .find(|t| t.id == "video")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "v1")
            .unwrap();
        let a1 = project
            .tracks()
            .iter()
            .find(|t| t.id == "audio")
            .unwrap()
            .clips()
            .iter()
            .find(|c| c.id == "a1")
            .unwrap();
        assert_eq!(v1.start_at, 1_000);
        assert_eq!(a1.start_at, 1_000);
    }

    #[test]
    fn move_group_fails_for_nonexistent_group() {
        let mut project = project_with_two_tracks_two_clips_each();
        assert_eq!(
            project.move_group("does-not-exist", 1_000),
            Err(TimelineError::GroupNotFound("does-not-exist".to_string()))
        );
    }

    #[test]
    fn split_clip_produces_two_adjacent_clips_without_gap() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "src1", 1_000, 4_000).unwrap())
            .unwrap();
        project.add_track(track);

        // Playhead absolut di 3_000 = posisi relatif 2_000 dari awal clip (start_at 1_000).
        project.split_clip("t1", "c1", 3_000, "c1-right").unwrap();

        let clips = project.tracks()[0].clips();
        assert_eq!(clips.len(), 2);
        let left = clips.iter().find(|c| c.id == "c1").unwrap();
        let right = clips.iter().find(|c| c.id == "c1-right").unwrap();

        assert_eq!(left.start_at, 1_000);
        assert_eq!(left.duration, 2_000);
        assert_eq!(left.end_at(), 3_000);

        assert_eq!(right.start_at, 3_000);
        assert_eq!(right.duration, 2_000);
        assert_eq!(right.end_at(), 5_000);

        // Tidak ada gap atau overlap: akhir clip kiri == awal clip kanan.
        assert_eq!(left.end_at(), right.start_at);
    }

    #[test]
    fn split_clip_shifts_source_in_of_right_clip_by_elapsed_source_time() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        let mut clip = Clip::new("c1", "src1", 0, 4_000).unwrap();
        clip.source_in = 10_000; // clip ini mulai dari detik ke-10 di source media
        track.add_clip(clip).unwrap();
        project.add_track(track);

        // Split di posisi relatif 1_500 (speed normal 1.0x) -> source_in clip kanan harus 10_000 + 1_500.
        project.split_clip("t1", "c1", 1_500, "c1-right").unwrap();

        let clips = project.tracks()[0].clips();
        let right = clips.iter().find(|c| c.id == "c1-right").unwrap();
        assert_eq!(right.source_in, 11_500);
    }

    #[test]
    fn split_clip_rejects_split_point_outside_clip_range() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "src1", 1_000, 4_000).unwrap())
            .unwrap();
        project.add_track(track);

        // Posisi absolut 1_000 = relatif 0 (persis di awal clip) -> ditolak.
        assert_eq!(
            project.split_clip("t1", "c1", 1_000, "c1-right"),
            Err(TimelineError::SplitPointOutsideClip {
                clip_id: "c1".to_string()
            })
        );
        // Posisi absolut 5_000 = relatif 4_000 (persis di akhir clip) -> ditolak.
        assert_eq!(
            project.split_clip("t1", "c1", 5_000, "c1-right"),
            Err(TimelineError::SplitPointOutsideClip {
                clip_id: "c1".to_string()
            })
        );
    }

    #[test]
    fn split_clip_fails_for_nonexistent_clip() {
        let mut project = Project::new("Test");
        project.add_track(Track::new("t1", TrackKind::Video, "Video 1"));
        assert_eq!(
            project.split_clip("t1", "does-not-exist", 1_000, "right"),
            Err(TimelineError::ClipNotFound("does-not-exist".to_string()))
        );
    }

    #[test]
    fn split_clip_resets_transitions_at_the_new_boundary() {
        use crate::transition::{TransitionIn, TransitionOut};

        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        let mut clip = Clip::new("c1", "src1", 0, 4_000).unwrap();
        clip.transition_in = Some(TransitionIn::FadeFromBlack { duration: 500 });
        clip.transition_out = Some(TransitionOut::FadeToBlack { duration: 500 });
        track.add_clip(clip).unwrap();
        project.add_track(track);

        project.split_clip("t1", "c1", 2_000, "c1-right").unwrap();

        let clips = project.tracks()[0].clips();
        let left = clips.iter().find(|c| c.id == "c1").unwrap();
        let right = clips.iter().find(|c| c.id == "c1-right").unwrap();

        // Clip kiri masih punya transition_in (awalnya tidak berubah), tapi
        // transition_out-nya hilang karena sekarang berakhir di titik potong.
        assert!(left.transition_in.is_some());
        assert!(left.transition_out.is_none());
        // Clip kanan masih punya transition_out, tapi transition_in-nya
        // hilang karena sekarang mulai di titik potong.
        assert!(right.transition_in.is_none());
        assert!(right.transition_out.is_some());
    }

    #[test]
    fn split_clip_reindexes_transform_keyframes_for_right_clip() {
        use crate::keyframe::{Easing, Keyframe};

        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        let mut clip = Clip::new("c1", "src1", 0, 4_000).unwrap();
        // Opacity fade dari 0.0 (t=0) ke 1.0 (t=2_000), lalu konstan 1.0 sampai akhir.
        clip.transform
            .opacity
            .add_keyframe(Keyframe::new(0, 0.0, Easing::Linear));
        clip.transform
            .opacity
            .add_keyframe(Keyframe::new(2_000, 1.0, Easing::Linear));
        track.add_clip(clip).unwrap();
        project.add_track(track);

        // Split tepat di tengah fade (posisi relatif 1_000 -> opacity harusnya 0.5 di situ).
        project.split_clip("t1", "c1", 1_000, "c1-right").unwrap();

        let clips = project.tracks()[0].clips();
        let right = clips.iter().find(|c| c.id == "c1-right").unwrap();
        // Clip kanan harus mulai dengan opacity ~0.5 (nilai di titik potong),
        // bukan melompat balik ke 0.0 (nilai keyframe awal clip asli).
        let opacity_at_right_start = right.transform.opacity.value_at(0).unwrap();
        assert!(
            (opacity_at_right_start - 0.5).abs() < 1e-9,
            "opacity di awal clip kanan = {opacity_at_right_start}, diharapkan ~0.5"
        );
    }

    #[test]
    fn clip_new_defaults_volume_to_normal() {
        let clip = Clip::new("c1", "src1", 0, 1_000).unwrap();
        assert_eq!(clip.volume.value_at(0), Some(1.0));
    }

    #[test]
    fn split_clip_reindexes_volume_keyframes_for_right_clip() {
        use crate::keyframe::{Easing, Keyframe};

        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Audio, "Audio 1");
        let mut clip = Clip::new("c1", "src1", 0, 4_000).unwrap();
        // Fade-out volume: konstan 1.0 sampai t=2_000, lalu turun ke 0.0 di t=4_000.
        clip.volume
            .add_keyframe(Keyframe::new(2_000, 1.0, Easing::Linear));
        clip.volume
            .add_keyframe(Keyframe::new(4_000, 0.0, Easing::Linear));
        track.add_clip(clip).unwrap();
        project.add_track(track);

        // Split di tengah fade-out (posisi relatif 3_000 -> volume harusnya 0.5).
        project.split_clip("t1", "c1", 3_000, "c1-right").unwrap();

        let clips = project.tracks()[0].clips();
        let right = clips.iter().find(|c| c.id == "c1-right").unwrap();
        let volume_at_right_start = right.volume.value_at(0).unwrap();
        assert!(
            (volume_at_right_start - 0.5).abs() < 1e-9,
            "volume di awal clip kanan = {volume_at_right_start}, diharapkan ~0.5"
        );
    }
}
