//! Transisi antar-clip: crossfade, fade-from-black, fade-to-black.
//!
//! Berbeda dari `Mask`/`Transform` (yang murni properti SATU clip),
//! `TransitionIn::Crossfade` butuh akses ke clip LAIN -- clip sebelumnya di
//! track yang sama -- karena blending dua clip adalah inti crossfade. Namun
//! `Track::add_clip` tetap menolak clip yang overlap secara data (lihat
//! `timeline.rs::Clip::overlaps`): transisi TIDAK membuat dua clip
//! benar-benar bertumpuk di timeline, melainkan compositor yang, selama
//! durasi transisi di AWAL sebuah clip, secara virtual "menengok" ke
//! belakang untuk mengambil frame clip sebelumnya pada posisi akhirnya dan
//! mem-blend keduanya -- lihat `compositor.rs::render_at`.
//!
//! Ini konsisten dengan software editing lain (Premiere/CapCut dst): secara
//! visual transisi terlihat seperti dua clip bertumpuk, tapi data timeline di
//! baliknya tetap merepresentasikan clip-clip yang berurutan tanpa celah.

use serde::{Deserialize, Serialize};

use crate::timeline::TimeUs;

/// Transisi yang terjadi di AWAL sebuah clip, melekat sebagai
/// `Clip::transition_in`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TransitionIn {
    /// Clip SEBELUMNYA di track yang sama (fade-out) dan clip ini (fade-in)
    /// di-blend bersama selama `duration` di awal clip ini. Kalau tidak ada
    /// clip sebelumnya di track yang sama (clip ini yang pertama), berlaku
    /// seperti `FadeFromBlack` sebagai fallback -- lihat
    /// `compositor.rs::resolve_transition_in_frame`.
    Crossfade {
        duration: TimeUs,
    },
    /// Clip ini fade-in dari hitam (opacity 0 -> 1) selama `duration` di
    /// awal clip, tanpa melibatkan clip lain sama sekali.
    FadeFromBlack {
        duration: TimeUs,
    },
    SlideLeft {
        duration: TimeUs,
    },
    SlideRight {
        duration: TimeUs,
    },
    SlideUp {
        duration: TimeUs,
    },
    Zoom {
        duration: TimeUs,
    },
    Wipe {
        duration: TimeUs,
    },
    Blur {
        duration: TimeUs,
    },
}

impl TransitionIn {
    pub fn duration(&self) -> TimeUs {
        match self {
            TransitionIn::Crossfade { duration }
            | TransitionIn::FadeFromBlack { duration }
            | TransitionIn::SlideLeft { duration }
            | TransitionIn::SlideRight { duration }
            | TransitionIn::SlideUp { duration }
            | TransitionIn::Zoom { duration }
            | TransitionIn::Wipe { duration }
            | TransitionIn::Blur { duration } => *duration,
        }
    }
}

/// Transisi yang terjadi di AKHIR sebuah clip, melekat sebagai
/// `Clip::transition_out`.
///
/// Sengaja hanya `FadeToBlack` (bukan juga varian crossfade "out") --
/// crossfade antar dua clip bersebelahan sudah sepenuhnya direpresentasikan
/// lewat `TransitionIn::Crossfade` di clip BERIKUTNYA, jadi menambah varian
/// crossfade di sisi `transition_out` juga hanya akan jadi cara kedua untuk
/// menyatakan hal yang sama (dan berpotensi ambigu kalau keduanya diisi
/// berbeda di clip yang bersebelahan).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TransitionOut {
    /// Clip ini fade-out ke hitam (opacity 1 -> 0) selama `duration` di
    /// akhir clip.
    FadeToBlack { duration: TimeUs },
}

impl TransitionOut {
    pub fn duration(&self) -> TimeUs {
        match self {
            TransitionOut::FadeToBlack { duration } => *duration,
        }
    }
}

/// Hitung progress (0.0..=1.0) sebuah transisi pada `relative_time` tertentu
/// (waktu relatif terhadap awal/akhir clip, TERGANTUNG transisi masuk atau
/// keluar -- pemanggil bertanggung jawab memberi waktu relatif yang benar).
///
/// `relative_time` di luar rentang `[0, duration]` di-clamp (clip yang sudah
/// lewat durasi transisi dianggap progress penuh = 1.0, tidak pernah
/// extrapolasi di luar rentang).
pub fn transition_progress(relative_time: TimeUs, duration: TimeUs) -> f64 {
    if duration <= 0 {
        return 1.0;
    }
    (relative_time as f64 / duration as f64).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_progress_clamps_to_valid_range() {
        assert_eq!(transition_progress(-100, 1000), 0.0);
        assert_eq!(transition_progress(0, 1000), 0.0);
        assert_eq!(transition_progress(500, 1000), 0.5);
        assert_eq!(transition_progress(1000, 1000), 1.0);
        assert_eq!(transition_progress(2000, 1000), 1.0);
    }

    #[test]
    fn transition_progress_zero_duration_is_always_complete() {
        assert_eq!(transition_progress(0, 0), 1.0);
    }

    #[test]
    fn transition_in_duration_extracts_correctly() {
        assert_eq!(TransitionIn::Crossfade { duration: 500 }.duration(), 500);
        assert_eq!(
            TransitionIn::FadeFromBlack { duration: 300 }.duration(),
            300
        );
    }

    #[test]
    fn transition_out_duration_extracts_correctly() {
        assert_eq!(TransitionOut::FadeToBlack { duration: 400 }.duration(), 400);
    }
}
