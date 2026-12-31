//! Sistem keyframe generik: fondasi animasi untuk properti apa pun
//! (opacity, posisi, scale, kecepatan playback/speed ramping, dst).
//!
//! Dibuat generik dan reusable dari awal (bukan dibuat khusus untuk satu
//! properti) karena transform (posisi/opacity/scale) dan speed ramping
//! sama-sama butuh mekanisme yang sama: beberapa titik waktu dengan nilai
//! tertentu, diinterpolasi di antaranya memakai kurva easing supaya
//! transisinya mulus (bukan patah-patah/linear kaku).
//!
//! Konsep "grafik kecepatan" di software editing (After Effects, Premiere,
//! dst) adalah representasi visual dari `Easing` di sini — kurva yang
//! menentukan bagaimana nilai berubah dari satu keyframe ke keyframe
//! berikutnya, bukan cuma garis lurus.

use serde::{Deserialize, Serialize};

use crate::timeline::TimeUs;

/// Kurva easing: menentukan laju perubahan nilai di antara dua keyframe.
/// `t` masuk selalu dalam rentang [0.0, 1.0] (posisi relatif di antara dua
/// keyframe), dan setiap varian mengembalikan `t` yang sudah "dibengkokkan"
/// sesuai kurvanya sebelum dipakai untuk interpolasi nilai aktual.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Easing {
    /// Kecepatan konstan — garis lurus, tanpa percepatan/perlambatan.
    Linear,
    /// Mulai lambat, makin cepat menuju akhir.
    EaseIn,
    /// Mulai cepat, melambat menuju akhir.
    EaseOut,
    /// Lambat di awal dan akhir, cepat di tengah.
    EaseInOut,
    /// Kurva Bezier kubik custom, didefinisikan oleh 2 control point
    /// (x1, y1, x2, y2) — sama seperti `cubic-bezier()` di CSS, dan sama
    /// seperti kurva yang bisa digambar manual di software editing video.
    /// Titik awal (0,0) dan akhir (1,1) selalu tetap.
    CubicBezier(f32, f32, f32, f32),
}

impl Easing {
    /// Terapkan kurva ke posisi relatif `t` (0.0..=1.0), menghasilkan `t`
    /// yang sudah dibengkokkan sesuai kurva.
    pub fn apply(&self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::EaseIn => t * t,
            Easing::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            Easing::EaseInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
                }
            }
            Easing::CubicBezier(x1, y1, x2, y2) => {
                cubic_bezier_y_at_x(t, *x1 as f64, *y1 as f64, *x2 as f64, *y2 as f64)
            }
        }
    }
}

/// Evaluasi kurva Bezier kubik (gaya CSS `cubic-bezier`) pada posisi x=`t`,
/// mengembalikan y yang berpadanan. Dicari lewat pendekatan numerik
/// (binary search di parameter kurva) karena Bezier tidak punya invers
/// tertutup yang sederhana.
fn cubic_bezier_y_at_x(t: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    // Titik Bezier kubik pada parameter u: P(u) = (1-u)^3*P0 + 3(1-u)^2*u*P1
    //   + 3(1-u)*u^2*P2 + u^3*P3, dengan P0=(0,0), P3=(1,1).
    let bezier = |u: f64, p1: f64, p2: f64| -> f64 {
        let mu = 1.0 - u;
        3.0 * mu * mu * u * p1 + 3.0 * mu * u * u * p2 + u * u * u
    };

    // Cari u sedemikian hingga bezier_x(u) ~= t, lalu evaluasi bezier_y(u).
    let mut lo = 0.0f64;
    let mut hi = 1.0f64;
    let mut u = t;
    for _ in 0..20 {
        let x = bezier(u, x1, x2);
        if (x - t).abs() < 1e-6 {
            break;
        }
        if x < t {
            lo = u;
        } else {
            hi = u;
        }
        u = (lo + hi) / 2.0;
    }

    bezier(u, y1, y2)
}

/// Trait untuk tipe yang bisa diinterpolasi secara linear antara dua nilai.
/// Diimplementasikan untuk tipe numerik dasar di bawah; tipe lain (posisi
/// 2D, warna, dst) tinggal mengimplementasikan ini untuk ikut bisa dipakai
/// sistem keyframe tanpa mengubah `AnimatedValue` sama sekali.
pub trait Interpolate: Copy {
    fn lerp(a: Self, b: Self, t: f64) -> Self;
}

impl Interpolate for f64 {
    fn lerp(a: Self, b: Self, t: f64) -> Self {
        a + (b - a) * t
    }
}

impl Interpolate for f32 {
    fn lerp(a: Self, b: Self, t: f64) -> Self {
        a + (b - a) * t as f32
    }
}

/// Satu titik keyframe: nilai `value` pada waktu `at`, dengan `easing` yang
/// menentukan kurva transisi dari keyframe ini menuju keyframe berikutnya.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Keyframe<T> {
    pub at: TimeUs,
    pub value: T,
    pub easing: Easing,
}

impl<T> Keyframe<T> {
    pub fn new(at: TimeUs, value: T, easing: Easing) -> Self {
        Self { at, value, easing }
    }
}

/// Kumpulan keyframe yang membentuk animasi untuk satu properti (mis.
/// opacity sebuah clip, atau multiplier kecepatan playback-nya).
///
/// Keyframe selalu disimpan terurut berdasarkan waktu (`at`), dijaga oleh
/// `add_keyframe`. Sebelum keyframe pertama, nilai konstan = keyframe
/// pertama; setelah keyframe terakhir, nilai konstan = keyframe terakhir
/// (tidak ada ekstrapolasi).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AnimatedValue<T> {
    keyframes: Vec<Keyframe<T>>,
}

impl<T: Interpolate> AnimatedValue<T> {
    pub fn new() -> Self {
        Self {
            keyframes: Vec::new(),
        }
    }

    /// Buat `AnimatedValue` dengan nilai konstan tunggal (tanpa animasi).
    /// Berguna sebagai default untuk clip yang belum di-keyframe sama sekali.
    pub fn constant(value: T) -> Self {
        Self {
            keyframes: vec![Keyframe::new(0, value, Easing::Linear)],
        }
    }

    pub fn keyframes(&self) -> &[Keyframe<T>] {
        &self.keyframes
    }

    /// Reindex seluruh keyframe untuk clip yang di-split di posisi relatif
    /// `split_at` (lihat `timeline.rs::Project::split_clip`): keyframe
    /// sebelum `split_at` ikut ke clip KIRI (nilainya tetap konstan di
    /// luar jangkauan -- lihat `value_at` -- jadi aman dibiarkan apa adanya,
    /// tidak perlu dipotong secara eksplisit), sementara ini mengembalikan
    /// versi untuk clip KANAN: keyframe pada/sesudah `split_at` digeser
    /// mundur `split_at` (supaya relatif terhadap awal clip kanan yang
    /// baru), dan satu keyframe TAMBAHAN disisipkan di waktu 0 dengan nilai
    /// `self.value_at(split_at)` -- supaya clip kanan mulai persis dari nilai
    /// animasi yang sedang berjalan di titik potong, bukan melompat ke nilai
    /// keyframe berikutnya yang tersisa.
    pub fn split_at(&self, split_at: TimeUs) -> Self {
        let value_at_split = self.value_at(split_at);
        let mut shifted: Vec<Keyframe<T>> = self
            .keyframes
            .iter()
            .filter(|k| k.at > split_at)
            .map(|k| Keyframe::new(k.at - split_at, k.value, k.easing))
            .collect();
        if let Some(value) = value_at_split {
            let easing = self
                .keyframes
                .iter()
                .find(|k| k.at > split_at)
                .map(|k| k.easing)
                .unwrap_or(Easing::Linear);
            shifted.insert(0, Keyframe::new(0, value, easing));
        }
        Self { keyframes: shifted }
    }

    /// Tambahkan keyframe baru, menjaga urutan berdasarkan waktu. Jika
    /// sudah ada keyframe persis di waktu yang sama, keyframe lama diganti.
    pub fn add_keyframe(&mut self, keyframe: Keyframe<T>) {
        match self.keyframes.binary_search_by_key(&keyframe.at, |k| k.at) {
            Ok(idx) => self.keyframes[idx] = keyframe,
            Err(idx) => self.keyframes.insert(idx, keyframe),
        }
    }

    /// Hitung nilai properti ini pada posisi waktu `t`, hasil interpolasi
    /// antara dua keyframe terdekat (atau nilai keyframe tunggal/terdekat
    /// kalau `t` di luar rentang keyframe yang ada).
    pub fn value_at(&self, t: TimeUs) -> Option<T> {
        if self.keyframes.is_empty() {
            return None;
        }
        if self.keyframes.len() == 1 {
            return Some(self.keyframes[0].value);
        }

        // Sebelum keyframe pertama -> clamp ke nilai keyframe pertama.
        if t <= self.keyframes[0].at {
            return Some(self.keyframes[0].value);
        }
        // Setelah keyframe terakhir -> clamp ke nilai keyframe terakhir.
        if t >= self.keyframes[self.keyframes.len() - 1].at {
            return Some(self.keyframes[self.keyframes.len() - 1].value);
        }

        // Cari pasangan keyframe (prev, next) yang mengapit t.
        let next_idx = self.keyframes.partition_point(|k| k.at <= t);
        let prev = &self.keyframes[next_idx - 1];
        let next = &self.keyframes[next_idx];

        let span = (next.at - prev.at) as f64;
        let raw_t = if span > 0.0 {
            (t - prev.at) as f64 / span
        } else {
            0.0
        };
        let eased_t = prev.easing.apply(raw_t);

        Some(T::lerp(prev.value, next.value, eased_t))
    }
}

impl AnimatedValue<f64> {
    /// Jumlah langkah numerical integration per microsecond rentang waktu.
    /// Dipilih cukup halus untuk kurva easing yang umum tanpa membebani CPU
    /// secara berarti (lihat `integrate` untuk kenapa integrasi dibutuhkan).
    const INTEGRATION_STEPS: u32 = 64;

    /// Integrasikan kurva ini dari waktu `from` ke `to`, menghasilkan luas
    /// area di bawah kurva (dengan metode Riemann sum/trapesium sederhana).
    ///
    /// Ini dipakai khusus untuk **speed ramping**: `speed` adalah sebuah
    /// *rate* (multiplier kecepatan terhadap waktu), bukan posisi absolut.
    /// Untuk tahu seberapa jauh posisi di source media sudah berjalan pada
    /// waktu timeline `to`, kita butuh integral dari speed terhadap waktu —
    /// bukan sekadar `value_at(to)` seperti pada opacity/posisi/scale, yang
    /// semuanya posisi absolut dan tidak butuh integrasi.
    ///
    /// Memakai integrasi numerik (bukan closed-form) karena kurva easing
    /// (termasuk `CubicBezier` custom) tidak selalu punya antiturunan yang
    /// sederhana untuk dihitung analitik.
    pub fn integrate(&self, from: TimeUs, to: TimeUs) -> f64 {
        if to <= from {
            return 0.0;
        }

        let span = (to - from) as f64;
        let steps = Self::INTEGRATION_STEPS.max(1);
        let step_size = span / steps as f64;

        // Aturan trapesium: rata-rata nilai di awal & akhir tiap langkah,
        // dikali lebar langkah.
        let mut total = 0.0;
        let mut prev_value = self.value_at(from).unwrap_or(1.0);
        for i in 1..=steps {
            let t = from + ((span * i as f64 / steps as f64).round() as TimeUs);
            let current_value = self.value_at(t).unwrap_or(1.0);
            total += (prev_value + current_value) / 2.0 * step_size;
            prev_value = current_value;
        }

        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_at_returns_none_for_empty_animated_value() {
        let anim: AnimatedValue<f64> = AnimatedValue::new();
        assert_eq!(anim.value_at(0), None);
    }

    #[test]
    fn constant_returns_same_value_at_any_time() {
        let anim = AnimatedValue::constant(0.5_f64);
        assert_eq!(anim.value_at(0), Some(0.5));
        assert_eq!(anim.value_at(999_999), Some(0.5));
    }

    #[test]
    fn value_at_clamps_before_first_and_after_last_keyframe() {
        let mut anim: AnimatedValue<f64> = AnimatedValue::new();
        anim.add_keyframe(Keyframe::new(1_000, 0.0, Easing::Linear));
        anim.add_keyframe(Keyframe::new(2_000, 1.0, Easing::Linear));

        assert_eq!(anim.value_at(0), Some(0.0));
        assert_eq!(anim.value_at(5_000), Some(1.0));
    }

    #[test]
    fn value_at_interpolates_linearly_at_midpoint() {
        let mut anim: AnimatedValue<f64> = AnimatedValue::new();
        anim.add_keyframe(Keyframe::new(0, 0.0, Easing::Linear));
        anim.add_keyframe(Keyframe::new(1_000, 10.0, Easing::Linear));

        assert_eq!(anim.value_at(500), Some(5.0));
        assert_eq!(anim.value_at(250), Some(2.5));
    }

    #[test]
    fn add_keyframe_keeps_keyframes_sorted_regardless_of_insertion_order() {
        let mut anim: AnimatedValue<f64> = AnimatedValue::new();
        anim.add_keyframe(Keyframe::new(2_000, 20.0, Easing::Linear));
        anim.add_keyframe(Keyframe::new(0, 0.0, Easing::Linear));
        anim.add_keyframe(Keyframe::new(1_000, 10.0, Easing::Linear));

        let times: Vec<_> = anim.keyframes().iter().map(|k| k.at).collect();
        assert_eq!(times, vec![0, 1_000, 2_000]);
    }

    #[test]
    fn add_keyframe_replaces_existing_keyframe_at_same_time() {
        let mut anim: AnimatedValue<f64> = AnimatedValue::new();
        anim.add_keyframe(Keyframe::new(1_000, 1.0, Easing::Linear));
        anim.add_keyframe(Keyframe::new(1_000, 99.0, Easing::Linear));

        assert_eq!(anim.keyframes().len(), 1);
        assert_eq!(anim.value_at(1_000), Some(99.0));
    }

    #[test]
    fn ease_in_starts_slow_and_accelerates() {
        let mut anim: AnimatedValue<f64> = AnimatedValue::new();
        anim.add_keyframe(Keyframe::new(0, 0.0, Easing::EaseIn));
        anim.add_keyframe(Keyframe::new(1_000, 100.0, Easing::Linear));

        // Pada t=25% waktu, ease-in harus menghasilkan nilai < 25% (lebih lambat
        // dari linear di awal).
        let v = anim.value_at(250).unwrap();
        assert!(
            v < 25.0,
            "ease-in seharusnya lebih lambat dari linear di awal, got {v}"
        );
    }

    #[test]
    fn ease_out_starts_fast_and_decelerates() {
        let mut anim: AnimatedValue<f64> = AnimatedValue::new();
        anim.add_keyframe(Keyframe::new(0, 0.0, Easing::EaseOut));
        anim.add_keyframe(Keyframe::new(1_000, 100.0, Easing::Linear));

        // Pada t=25% waktu, ease-out harus menghasilkan nilai > 25% (lebih cepat
        // dari linear di awal).
        let v = anim.value_at(250).unwrap();
        assert!(
            v > 25.0,
            "ease-out seharusnya lebih cepat dari linear di awal, got {v}"
        );
    }

    #[test]
    fn linear_easing_matches_plain_lerp_exactly() {
        let mut anim: AnimatedValue<f64> = AnimatedValue::new();
        anim.add_keyframe(Keyframe::new(0, 0.0, Easing::Linear));
        anim.add_keyframe(Keyframe::new(1_000, 100.0, Easing::Linear));

        for t in [0, 100, 300, 500, 700, 999, 1_000] {
            let expected = t as f64 / 10.0;
            let got = anim.value_at(t).unwrap();
            assert!(
                (got - expected).abs() < 1e-9,
                "t={t}: expected {expected}, got {got}"
            );
        }
    }

    #[test]
    fn cubic_bezier_linear_equivalent_matches_plain_linear() {
        // cubic-bezier(0,0,1,1) secara matematis setara dengan garis lurus.
        let mut anim: AnimatedValue<f64> = AnimatedValue::new();
        anim.add_keyframe(Keyframe::new(
            0,
            0.0,
            Easing::CubicBezier(0.0, 0.0, 1.0, 1.0),
        ));
        anim.add_keyframe(Keyframe::new(1_000, 100.0, Easing::Linear));

        let v = anim.value_at(500).unwrap();
        assert!((v - 50.0).abs() < 0.5, "expected ~50.0, got {v}");
    }

    #[test]
    fn easing_apply_clamps_out_of_range_t() {
        assert_eq!(Easing::Linear.apply(-0.5), 0.0);
        assert_eq!(Easing::Linear.apply(1.5), 1.0);
    }

    #[test]
    fn single_keyframe_returns_constant_value_everywhere() {
        let mut anim: AnimatedValue<f64> = AnimatedValue::new();
        anim.add_keyframe(Keyframe::new(1_000, 42.0, Easing::Linear));

        assert_eq!(anim.value_at(0), Some(42.0));
        assert_eq!(anim.value_at(1_000), Some(42.0));
        assert_eq!(anim.value_at(999_999), Some(42.0));
    }

    #[test]
    fn integrate_constant_speed_1x_equals_elapsed_time() {
        // Speed konstan 1.0x: posisi source media harus maju persis sama
        // dengan waktu timeline yang berlalu (playback normal).
        let anim = AnimatedValue::constant(1.0);
        let result = anim.integrate(0, 1_000);
        assert!(
            (result - 1_000.0).abs() < 0.5,
            "expected ~1000.0, got {result}"
        );
    }

    #[test]
    fn integrate_constant_speed_2x_doubles_elapsed_time() {
        // Speed konstan 2.0x selama 1000us timeline: source media harus
        // maju 2000us (dua kali lebih cepat dari playback normal).
        let anim = AnimatedValue::constant(2.0);
        let result = anim.integrate(0, 1_000);
        assert!(
            (result - 2_000.0).abs() < 1.0,
            "expected ~2000.0, got {result}"
        );
    }

    #[test]
    fn integrate_constant_speed_half_halves_elapsed_time() {
        // Speed 0.5x (slow motion): source media hanya maju setengah dari
        // waktu timeline yang berlalu.
        let anim = AnimatedValue::constant(0.5);
        let result = anim.integrate(0, 1_000);
        assert!(
            (result - 500.0).abs() < 0.5,
            "expected ~500.0, got {result}"
        );
    }

    #[test]
    fn integrate_returns_zero_for_empty_or_backwards_range() {
        let anim = AnimatedValue::constant(1.0);
        assert_eq!(anim.integrate(1_000, 1_000), 0.0);
        assert_eq!(
            anim.integrate(1_000, 500),
            0.0,
            "range mundur harus menghasilkan 0, bukan negatif"
        );
    }

    #[test]
    fn integrate_ramped_speed_is_between_min_and_max_speed_bounds() {
        // Speed naik linear dari 1.0x ke 3.0x selama 1000us: total jarak
        // source media yang dilalui harus lebih dari 1.0*1000 (batas bawah
        // kalau speed konstan di nilai minimum) dan kurang dari 3.0*1000
        // (batas atas kalau speed konstan di nilai maksimum).
        let mut anim: AnimatedValue<f64> = AnimatedValue::new();
        anim.add_keyframe(Keyframe::new(0, 1.0, Easing::Linear));
        anim.add_keyframe(Keyframe::new(1_000, 3.0, Easing::Linear));

        let result = anim.integrate(0, 1_000);
        assert!(
            result > 1_000.0 && result < 3_000.0,
            "expected between 1000 and 3000, got {result}"
        );
        // Untuk speed linear 1x->3x, rata-ratanya 2x, jadi hasil harus ~2000.
        assert!(
            (result - 2_000.0).abs() < 20.0,
            "expected ~2000.0 untuk ramp linear, got {result}"
        );
    }
}
