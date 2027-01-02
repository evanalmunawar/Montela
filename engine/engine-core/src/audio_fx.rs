//! Pengolahan suara untuk mixer: pengurang desis, EQ, perata keras-pelan,
//! fader/pan, dan pembatas puncak. Semua bekerja pada PCM f32 stereo 48 kHz.

use std::f32::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use crate::audio_mixer::{MIXDOWN_CHANNELS, MIXDOWN_SAMPLE_RATE};
use crate::keyframe::AnimatedValue;
use crate::timeline::TimeUs;

const CHANNELS: usize = MIXDOWN_CHANNELS as usize;
const RATE: f32 = MIXDOWN_SAMPLE_RATE as f32;

/// Satu jalur mixer: sebuah baris timeline, atau master.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channel {
    /// Fader (1 = apa adanya), penandanya memakai waktu timeline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gain: Option<AnimatedValue<f64>>,
    /// -1 kiri, 0 tengah, 1 kanan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pan: Option<AnimatedValue<f64>>,
    /// EQ dalam desibel.
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    /// Perata keras-pelan (kompresor) 0..1.
    pub level: f32,
    /// Pengurang desis 0..1.
    pub denoise: f32,
}

impl Channel {
    /// Urutan: desis, EQ, perata, lalu fader dan pan.
    pub fn apply(&self, samples: &mut [f32]) {
        if self.denoise > 0.0 {
            denoise(samples, self.denoise.min(1.0));
        }
        for (filter, db) in [
            (Filter::LowShelf(200.0), self.bass),
            (Filter::Peak(1_000.0), self.mid),
            (Filter::HighShelf(4_000.0), self.treble),
        ] {
            if db.abs() > 0.05 {
                Biquad::new(filter, db.clamp(-18.0, 18.0)).run(samples);
            }
        }
        if self.level > 0.0 {
            compress(samples, self.level.min(1.0));
        }
        self.fade(samples);
    }

    fn fade(&self, samples: &mut [f32]) {
        if self.gain.is_none() && self.pan.is_none() {
            return;
        }
        const BLOCK: usize = 64;
        let at = |value: &Option<AnimatedValue<f64>>, time: TimeUs, fallback: f64| {
            value
                .as_ref()
                .and_then(|v| v.value_at(time))
                .unwrap_or(fallback) as f32
        };
        let sides = |frame: usize| {
            let time = (frame as i64 * 1_000_000) / MIXDOWN_SAMPLE_RATE as i64;
            let gain = at(&self.gain, time, 1.0).max(0.0);
            let pan = at(&self.pan, time, 0.0).clamp(-1.0, 1.0);
            [gain * (1.0 - pan).min(1.0), gain * (1.0 + pan).min(1.0)]
        };
        for (block, chunk) in samples.chunks_mut(BLOCK * CHANNELS).enumerate() {
            // Diratakan antar blok supaya perubahan fader tidak berbunyi "klik".
            let (from, to) = (sides(block * BLOCK), sides((block + 1) * BLOCK));
            for (i, frame) in chunk.chunks_mut(CHANNELS).enumerate() {
                let t = i as f32 / BLOCK as f32;
                for (side, sample) in frame.iter_mut().enumerate() {
                    *sample *= from[side] + (to[side] - from[side]) * t;
                }
            }
        }
    }
}

enum Filter {
    LowShelf(f32),
    Peak(f32),
    HighShelf(f32),
}

/// Filter biquad (rumus "Audio EQ Cookbook" R. Bristow-Johnson).
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
}

impl Biquad {
    fn new(filter: Filter, db: f32) -> Self {
        let amp = 10f32.powf(db / 40.0);
        let frequency = match filter {
            Filter::LowShelf(f) | Filter::Peak(f) | Filter::HighShelf(f) => f,
        };
        let omega = TAU * frequency / RATE;
        let (sin, cos) = omega.sin_cos();
        let alpha = sin / (2.0 * 0.707);
        let shelf = 2.0 * amp.sqrt() * alpha;
        let (b0, b1, b2, a0, a1, a2) = match filter {
            Filter::Peak(_) => (
                1.0 + alpha * amp,
                -2.0 * cos,
                1.0 - alpha * amp,
                1.0 + alpha / amp,
                -2.0 * cos,
                1.0 - alpha / amp,
            ),
            Filter::LowShelf(_) => (
                amp * ((amp + 1.0) - (amp - 1.0) * cos + shelf),
                2.0 * amp * ((amp - 1.0) - (amp + 1.0) * cos),
                amp * ((amp + 1.0) - (amp - 1.0) * cos - shelf),
                (amp + 1.0) + (amp - 1.0) * cos + shelf,
                -2.0 * ((amp - 1.0) + (amp + 1.0) * cos),
                (amp + 1.0) + (amp - 1.0) * cos - shelf,
            ),
            Filter::HighShelf(_) => (
                amp * ((amp + 1.0) + (amp - 1.0) * cos + shelf),
                -2.0 * amp * ((amp - 1.0) + (amp + 1.0) * cos),
                amp * ((amp + 1.0) + (amp - 1.0) * cos - shelf),
                (amp + 1.0) - (amp - 1.0) * cos + shelf,
                2.0 * ((amp - 1.0) - (amp + 1.0) * cos),
                (amp + 1.0) - (amp - 1.0) * cos - shelf,
            ),
        };
        Self {
            b: [b0 / a0, b1 / a0, b2 / a0],
            a: [a1 / a0, a2 / a0],
        }
    }

    fn run(&self, samples: &mut [f32]) {
        let mut state = [[0.0f32; 2]; CHANNELS];
        for frame in samples.chunks_mut(CHANNELS) {
            for (sample, z) in frame.iter_mut().zip(&mut state) {
                let x = *sample;
                let y = self.b[0] * x + z[0];
                z[0] = self.b[1] * x - self.a[0] * y + z[1];
                z[1] = self.b[2] * x - self.a[1] * y;
                *sample = y;
            }
        }
    }
}

/// Kompresor: bagian keras ditahan, lalu semuanya diangkat sedikit.
fn compress(samples: &mut [f32], amount: f32) {
    let threshold = -10.0 - 20.0 * amount;
    let slope = 1.0 - 1.0 / (1.0 + 5.0 * amount);
    let makeup = -threshold * slope * 0.5;
    let step = |ms: f32| (-1.0 / (ms * 0.001 * RATE)).exp();
    let (attack, release) = (step(5.0), step(150.0));
    let mut envelope = 0.0f32;
    for frame in samples.chunks_mut(CHANNELS) {
        let peak = frame.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let keep = if peak > envelope { attack } else { release };
        envelope = keep * envelope + (1.0 - keep) * peak;
        let over = (20.0 * envelope.max(1e-6).log10() - threshold).max(0.0);
        let gain = 10f32.powf((makeup - over * slope) / 20.0);
        frame.iter_mut().for_each(|s| *s *= gain);
    }
}

const FRAME: usize = 1024;
const HOP: usize = FRAME / 2;
/// Jumlah jendela contoh untuk menebak suara desis.
const PROBES: usize = 500;

/// FFT radix-2 di tempat; panjang harus pangkat dua. `inverse` tanpa bagi N.
fn fft(re: &mut [f32], im: &mut [f32], inverse: bool) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= n {
        let angle = if inverse { TAU } else { -TAU } / size as f32;
        for k in 0..size / 2 {
            let (sin, cos) = (angle * k as f32).sin_cos();
            for start in (0..n).step_by(size) {
                let (a, b) = (start + k, start + k + size / 2);
                let (tr, ti) = (re[b] * cos - im[b] * sin, re[b] * sin + im[b] * cos);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        size *= 2;
    }
}

/// Pengurang desis: suara yang selalu ada di tiap frekuensi (diambil dari
/// bagian paling sunyi) dikurangi, suara yang jauh di atasnya dibiarkan.
fn denoise(samples: &mut [f32], amount: f32) {
    let frames = samples.len() / CHANNELS;
    // Akar Hann: dipakai dua kali, jumlah tumpukannya tepat satu.
    let window: Vec<f32> = (0..FRAME)
        .map(|i| (PI * i as f32 / FRAME as f32).sin())
        .collect();
    for channel in 0..CHANNELS {
        let input: Vec<f32> = samples
            .iter()
            .skip(channel)
            .step_by(CHANNELS)
            .copied()
            .collect();
        let spectrum = |start: isize, re: &mut [f32], im: &mut [f32]| {
            for i in 0..FRAME {
                let at = start + i as isize;
                re[i] = if at >= 0 && (at as usize) < input.len() {
                    input[at as usize] * window[i]
                } else {
                    0.0
                };
                im[i] = 0.0;
            }
            fft(re, im, false);
        };
        let (mut re, mut im) = (vec![0.0; FRAME], vec![0.0; FRAME]);

        // Hanya jendela yang ada isinya; celah kosong di timeline tidak dihitung.
        let filled: Vec<usize> = (0..frames.saturating_sub(FRAME))
            .step_by(HOP)
            .filter(|&s| input[s..s + FRAME].iter().any(|v| v.abs() > 1e-5))
            .collect();
        if filled.is_empty() {
            continue;
        }
        let every = filled.len().div_ceil(PROBES);
        let mut seen = vec![Vec::new(); HOP + 1];
        for &start in filled.iter().step_by(every) {
            spectrum(start as isize, &mut re, &mut im);
            for (bin, values) in seen.iter_mut().enumerate() {
                values.push(re[bin].hypot(im[bin]));
            }
        }
        let threshold: Vec<f32> = seen
            .into_iter()
            .map(|mut v| {
                v.sort_by(f32::total_cmp);
                v[v.len() * 15 / 100] * (2.0 + 2.0 * amount)
            })
            .collect();

        let floor = 1.0 - 0.9 * amount;
        let mut gain = vec![1.0f32; HOP + 1];
        let mut out = vec![0.0f32; frames];
        let mut start = -(HOP as isize);
        while start < frames as isize {
            spectrum(start, &mut re, &mut im);
            for bin in 0..=HOP {
                let size = re[bin].hypot(im[bin]).max(1e-9);
                let wanted = (1.0 - (threshold[bin] / size).powi(2)).max(floor);
                // Turunnya pelan supaya tidak timbul bunyi "gemericik".
                gain[bin] = if wanted > gain[bin] {
                    wanted
                } else {
                    (gain[bin] + wanted) / 2.0
                };
                re[bin] *= gain[bin];
                im[bin] *= gain[bin];
                if bin > 0 && bin < HOP {
                    re[FRAME - bin] *= gain[bin];
                    im[FRAME - bin] *= gain[bin];
                }
            }
            fft(&mut re, &mut im, true);
            for i in 0..FRAME {
                let at = start + i as isize;
                if at >= 0 && (at as usize) < frames {
                    out[at as usize] += re[i] / FRAME as f32 * window[i];
                }
            }
            start += HOP as isize;
        }
        for (sample, value) in samples.iter_mut().skip(channel).step_by(CHANNELS).zip(out) {
            *sample = value;
        }
    }
}

/// Puncak di atas 0,9 dilengkungkan supaya tidak pecah saat dijumlahkan.
pub fn limit(samples: &mut [f32]) {
    const KNEE: f32 = 0.9;
    for sample in samples {
        let size = sample.abs();
        if size > KNEE {
            *sample =
                (KNEE + (1.0 - KNEE) * ((size - KNEE) / (1.0 - KNEE)).tanh()).copysign(*sample);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyframe::{Easing, Keyframe};

    fn tone(frequency: f32, level: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let v = level * (TAU * frequency * i as f32 / RATE).sin();
                [v, v]
            })
            .collect()
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn denoise_removes_hiss_and_keeps_voice() {
        let mut seed = 1u32;
        let mut noisy = tone(500.0, 0.3, 96_000);
        // Nada hanya di detik kedua; detik pertama cuma desis.
        noisy[..96_000].fill(0.0);
        for s in &mut noisy {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            *s += 0.02 * ((seed >> 16) as f32 / 32_768.0 - 1.0);
        }
        let mut out = noisy.clone();
        denoise(&mut out, 1.0);
        let hiss = 10_000..80_000;
        assert!(rms(&out[hiss.clone()]) < rms(&noisy[hiss]) * 0.35);
        let voice = 110_000..180_000;
        assert!(rms(&out[voice.clone()]) > rms(&noisy[voice]) * 0.9);
    }

    #[test]
    fn equalizer_boosts_only_its_band() {
        let boosted = |frequency: f32| {
            let mut samples = tone(frequency, 0.1, 48_000);
            Channel {
                bass: 12.0,
                ..Channel::default()
            }
            .apply(&mut samples);
            rms(&samples[48_000..]) / (0.1 / 2f32.sqrt())
        };
        assert!(boosted(60.0) > 3.5, "{}", boosted(60.0));
        assert!((boosted(5_000.0) - 1.0).abs() < 0.05);
    }

    #[test]
    fn level_narrows_loud_and_quiet() {
        let after = |level: f32| {
            let mut samples = tone(440.0, level, 48_000);
            compress(&mut samples, 1.0);
            rms(&samples[48_000..])
        };
        assert!(after(0.8) / after(0.08) < 5.0);
    }

    #[test]
    fn fader_follows_keyframes_and_pan() {
        let mut samples = vec![1.0; 48_000 * CHANNELS];
        let mut ramp = AnimatedValue::new();
        ramp.add_keyframe(Keyframe::new(0, 0.0, Easing::Linear));
        ramp.add_keyframe(Keyframe::new(1_000_000, 1.0, Easing::Linear));
        Channel {
            gain: Some(ramp),
            pan: Some(AnimatedValue::constant(-1.0)),
            ..Channel::default()
        }
        .apply(&mut samples);
        let middle = 24_000 * CHANNELS;
        assert!((samples[middle] - 0.5).abs() < 0.01);
        assert_eq!(samples[middle + 1], 0.0);
    }

    #[test]
    fn limiter_keeps_peaks_below_one() {
        let mut samples = [0.5, -0.5, 1.8, -3.0];
        limit(&mut samples);
        assert_eq!(&samples[..2], &[0.5, -0.5]);
        assert!(samples[2] <= 1.0 && samples[3] >= -1.0);
    }
}
