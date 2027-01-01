//! Color grading berbasis node. Semua node hanya memetakan warna ke warna, jadi
//! seluruh graf dihitung sekali per frame ke tabel 3D (LUT) lalu dipakai ke
//! pixel: biayanya hampir sama berapa pun banyak nodenya.

use std::collections::HashMap;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::compositor::blend_rgb;
use crate::keyframe::AnimatedValue;
use crate::media::source::Frame;
use crate::timeline::{BlendMode, TimeUs};

/// ID masukan yang berarti gambar asli klip.
pub const SOURCE: &str = "input";
/// Titik per sisi LUT.
const SIZE: usize = 33;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Correct,
    Curves,
    Mix,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradeNode {
    pub id: String,
    pub kind: NodeKind,
    #[serde(default)]
    pub inputs: Vec<String>,
    /// Dilewati: masukan pertama diteruskan apa adanya.
    #[serde(default)]
    pub off: bool,
    #[serde(default)]
    pub values: HashMap<String, AnimatedValue<f64>>,
    /// Titik kurva `[x, y]` 0..1 untuk "master", "r", "g", "b".
    #[serde(default)]
    pub curves: HashMap<String, Vec<[f64; 2]>>,
    /// Cara node gabung mencampur masukan kedua ke yang pertama.
    #[serde(default)]
    pub mode: BlendMode,
    /// Ditambahkan ke waktu saat membaca `values` (node global memakai waktu
    /// timeline, graf klip memakai waktu klip).
    #[serde(default)]
    pub shift: TimeUs,
    /// Efek node masuk bertahap: nol sebelum `[0]`, penuh mulai `[1]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp: Option<[TimeUs; 2]>,
}

impl GradeNode {
    fn arrival(&self, time: TimeUs) -> f64 {
        let Some([from, full]) = self.ramp else {
            return 1.0;
        };
        if time >= full {
            1.0
        } else if time <= from {
            0.0
        } else {
            let t = (time - from) as f64 / (full - from) as f64;
            t * t * (3.0 - 2.0 * t)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Grade {
    /// ID node yang menjadi hasil akhir.
    pub output: String,
    #[serde(default)]
    pub nodes: Vec<GradeNode>,
}

struct Correct {
    exposure: f32,
    temperature: f32,
    tint: f32,
    lift: [f32; 3],
    gamma: [f32; 3],
    gain: [f32; 3],
    contrast: f32,
    saturation: f32,
}

enum Op {
    Correct(Correct),
    Curves(Box<[[f32; 256]; 3]>),
    Mix(BlendMode),
}

/// Satu node siap hitung; `a`/`b` = nomor hasil yang dibaca (0 = gambar asli).
struct Step {
    a: usize,
    b: usize,
    amount: f32,
    op: Op,
}

/// Warna roda (x ke kanan, y ke atas) jadi geseran R, G, B berjumlah nol.
fn wheel(x: f64, y: f64) -> [f64; 3] {
    let strength = x.hypot(y).min(1.0);
    let hue = y.atan2(x);
    let third = std::f64::consts::TAU / 3.0;
    [0.0, third, 2.0 * third].map(|turn| (hue - turn).cos() * strength)
}

/// Kurva mulus lewat titik-titik tanpa melewati batas tetangganya
/// (Fritsch-Carlson). Di luar titik ujung nilainya datar.
fn curve_table(points: Option<&Vec<[f64; 2]>>) -> [f32; 256] {
    let mut p: Vec<[f64; 2]> = points.cloned().unwrap_or_default();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]));
    p.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6);
    if p.len() < 2 {
        return std::array::from_fn(|i| i as f32 / 255.0);
    }
    let n = p.len();
    let slope: Vec<f64> = p
        .windows(2)
        .map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]))
        .collect();
    let mut tangent: Vec<f64> = (0..n)
        .map(|i| match i {
            0 => slope[0],
            i if i == n - 1 => slope[n - 2],
            i if slope[i - 1] * slope[i] <= 0.0 => 0.0,
            i => (slope[i - 1] + slope[i]) / 2.0,
        })
        .collect();
    for (i, &s) in slope.iter().enumerate() {
        if s == 0.0 {
            tangent[i] = 0.0;
            tangent[i + 1] = 0.0;
            continue;
        }
        let (a, b) = (tangent[i] / s, tangent[i + 1] / s);
        let length = a.hypot(b);
        if length > 3.0 {
            tangent[i] = 3.0 * a / length * s;
            tangent[i + 1] = 3.0 * b / length * s;
        }
    }
    std::array::from_fn(|k| {
        let x = k as f64 / 255.0;
        let y = if x <= p[0][0] {
            p[0][1]
        } else if x >= p[n - 1][0] {
            p[n - 1][1]
        } else {
            let i = p.iter().rposition(|q| q[0] <= x).unwrap_or(0).min(n - 2);
            let h = p[i + 1][0] - p[i][0];
            let t = (x - p[i][0]) / h;
            let (t2, t3) = (t * t, t * t * t);
            (2.0 * t3 - 3.0 * t2 + 1.0) * p[i][1]
                + (t3 - 2.0 * t2 + t) * h * tangent[i]
                + (-2.0 * t3 + 3.0 * t2) * p[i + 1][1]
                + (t3 - t2) * h * tangent[i + 1]
        };
        y.clamp(0.0, 1.0) as f32
    })
}

fn prepare(node: &GradeNode, time: TimeUs) -> (f32, Op) {
    let get = |name: &str, default: f64| {
        node.values
            .get(name)
            .and_then(|v| v.value_at(time + node.shift))
            .unwrap_or(default)
    };
    let amount = get("amount", if node.kind == NodeKind::Mix { 0.5 } else { 1.0 });
    let op = match node.kind {
        NodeKind::Mix => Op::Mix(node.mode),
        NodeKind::Curves => {
            let master = curve_table(node.curves.get("master"));
            let tables = ["r", "g", "b"].map(|name| {
                let own = curve_table(node.curves.get(name));
                std::array::from_fn(|i| lookup(&own, master[i]))
            });
            Op::Curves(Box::new(tables))
        }
        NodeKind::Correct => {
            // Roda: warna dari (x, y), terang-gelap dari m.
            let band = |name: &str, color: f64, level: f64| -> [f32; 3] {
                let chroma = wheel(
                    get(&format!("{name}_x"), 0.0),
                    get(&format!("{name}_y"), 0.0),
                );
                let m = get(&format!("{name}_m"), 0.0);
                chroma.map(|c| (c * color + m * level) as f32)
            };
            Op::Correct(Correct {
                exposure: 2f64.powf(get("exposure", 0.0)) as f32,
                temperature: get("temperature", 0.0) as f32 * 0.12,
                tint: get("tint", 0.0) as f32 * 0.12,
                lift: band("lift", 0.2, 0.5),
                gamma: band("gamma", 0.6, 1.5).map(|g| 2f32.powf(-g)),
                gain: band("gain", 0.3, 1.0).map(|g| 1.0 + g),
                contrast: 1.0 + get("contrast", 0.0) as f32,
                saturation: 1.0 + get("saturation", 0.0) as f32,
            })
        }
    };
    ((amount.clamp(0.0, 1.0) * node.arrival(time)) as f32, op)
}

fn lookup(table: &[f32; 256], v: f32) -> f32 {
    let at = v.clamp(0.0, 1.0) * 255.0;
    let i = (at as usize).min(254);
    table[i] + (table[i + 1] - table[i]) * (at - i as f32)
}

impl Correct {
    fn apply(&self, color: [f32; 3]) -> [f32; 3] {
        let mut c = color.map(|v| v * self.exposure);
        c[0] += self.temperature;
        c[1] -= self.tint;
        c[2] -= self.temperature;
        for (i, v) in c.iter_mut().enumerate() {
            *v += self.lift[i] * (1.0 - *v);
            *v = (*v * self.gain[i]).max(0.0).powf(self.gamma[i]);
            *v = (*v - 0.5) * self.contrast + 0.5;
        }
        let luma = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        c.map(|v| (luma + (v - luma) * self.saturation).clamp(0.0, 1.0))
    }
}

/// Susun node yang dipakai hasil akhir secara berurutan; kembalikan nomor hasil.
/// Masukan yang tidak dikenal atau melingkar dianggap gambar asli.
fn visit<'a>(
    grade: &'a Grade,
    id: &'a str,
    time: TimeUs,
    steps: &mut Vec<Step>,
    done: &mut HashMap<&'a str, usize>,
) -> usize {
    if let Some(&slot) = done.get(id) {
        return slot;
    }
    let Some(node) = grade.nodes.iter().find(|n| n.id == id) else {
        return 0;
    };
    // Tandai dulu supaya lingkaran berhenti di sini.
    done.insert(id, 0);
    let mut input = |i: usize| {
        node.inputs
            .get(i)
            .map_or(0, |from| visit(grade, from, time, steps, done))
    };
    let a = input(0);
    let slot = if node.off {
        a
    } else {
        let b = if node.kind == NodeKind::Mix {
            input(1)
        } else {
            a
        };
        let (amount, op) = prepare(node, time);
        steps.push(Step { a, b, amount, op });
        steps.len()
    };
    done.insert(id, slot);
    slot
}

fn evaluate(
    steps: &[Step],
    last: usize,
    source: [f32; 3],
    results: &mut Vec<[f32; 3]>,
) -> [f32; 3] {
    results.clear();
    results.push(source);
    for step in &steps[..last] {
        let a = results[step.a];
        let out = match &step.op {
            Op::Correct(c) => c.apply(a),
            Op::Curves(t) => [
                lookup(&t[0], a[0]),
                lookup(&t[1], a[1]),
                lookup(&t[2], a[2]),
            ],
            Op::Mix(mode) => blend_rgb(*mode, results[step.b], a).map(|v| v.clamp(0.0, 1.0)),
        };
        results.push(std::array::from_fn(|i| {
            a[i] + (out[i] - a[i]) * step.amount
        }));
    }
    results[last]
}

/// Terapkan graf pada waktu `time` ke warna frame (alpha tidak berubah).
pub fn apply_grade(frame: &mut Frame, grade: &Grade, time: TimeUs) {
    let mut steps = Vec::new();
    let last = visit(grade, &grade.output, time, &mut steps, &mut HashMap::new());
    if last == 0 {
        return;
    }
    let step = 1.0 / (SIZE - 1) as f32;
    let mut lut = Vec::with_capacity(SIZE * SIZE * SIZE);
    let mut results = Vec::with_capacity(steps.len() + 1);
    for b in 0..SIZE {
        for g in 0..SIZE {
            for r in 0..SIZE {
                let source = [r as f32 * step, g as f32 * step, b as f32 * step];
                lut.push(evaluate(&steps, last, source, &mut results));
            }
        }
    }
    frame.rgba.par_chunks_mut(4).for_each(|pixel| {
        let at: [(usize, f32); 3] = std::array::from_fn(|i| {
            let v = pixel[i] as f32 * (SIZE - 1) as f32 / 255.0;
            let low = (v as usize).min(SIZE - 2);
            (low, v - low as f32)
        });
        let [(r, x), (g, y), (b, z)] = at;
        let base = r + SIZE * (g + SIZE * b);
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        for (i, out) in pixel.iter_mut().take(3).enumerate() {
            let corner = |offset: usize| lut[base + offset][i];
            let row = |offset: usize| mix(corner(offset), corner(offset + 1), x);
            let face = |offset: usize| mix(row(offset), row(offset + SIZE), y);
            *out = (mix(face(0), face(SIZE * SIZE), z) * 255.0 + 0.5) as u8;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::source::Dimensions;

    fn node(id: &str, kind: NodeKind, inputs: &[&str], values: &[(&str, f64)]) -> GradeNode {
        GradeNode {
            id: id.into(),
            kind,
            inputs: inputs.iter().map(|s| s.to_string()).collect(),
            off: false,
            values: values
                .iter()
                .map(|&(k, v)| (k.to_string(), AnimatedValue::constant(v)))
                .collect(),
            curves: HashMap::new(),
            mode: BlendMode::Normal,
            shift: 0,
            ramp: None,
        }
    }

    fn graded(grade: &Grade, rgb: [u8; 3]) -> [u8; 3] {
        let mut frame = Frame {
            dimensions: Dimensions {
                width: 1,
                height: 1,
            },
            rgba: vec![rgb[0], rgb[1], rgb[2], 200],
        };
        apply_grade(&mut frame, grade, 0);
        assert_eq!(frame.rgba[3], 200);
        [frame.rgba[0], frame.rgba[1], frame.rgba[2]]
    }

    #[test]
    fn netral_tidak_mengubah_warna() {
        let grade = Grade {
            output: "a".into(),
            nodes: vec![node("a", NodeKind::Correct, &[SOURCE], &[])],
        };
        assert_eq!(graded(&grade, [12, 128, 250]), [12, 128, 250]);
    }

    #[test]
    fn rantai_cabang_dan_gabung() {
        // Hitam-putih, lalu digabung separuh dengan aslinya.
        let grade = Grade {
            output: "m".into(),
            nodes: vec![
                node("bw", NodeKind::Correct, &[SOURCE], &[("saturation", -1.0)]),
                node("m", NodeKind::Mix, &[SOURCE, "bw"], &[("amount", 1.0)]),
            ],
        };
        let [r, g, b] = graded(&grade, [255, 0, 0]);
        assert!((53..=55).contains(&r) && r == g && g == b, "{r} {g} {b}");
        let mut half = grade.clone();
        half.nodes[1] = node("m", NodeKind::Mix, &[SOURCE, "bw"], &[]);
        assert_eq!(graded(&half, [255, 0, 0]), [155, 27, 27]);
    }

    #[test]
    fn kurva_dan_lingkaran_aman() {
        let mut invert = node("c", NodeKind::Curves, &[SOURCE], &[]);
        invert
            .curves
            .insert("master".into(), vec![[0.0, 1.0], [1.0, 0.0]]);
        let grade = Grade {
            output: "c".into(),
            nodes: vec![invert],
        };
        assert_eq!(graded(&grade, [0, 255, 51]), [255, 0, 204]);
        let loop_back = Grade {
            output: "a".into(),
            nodes: vec![
                node("a", NodeKind::Correct, &["b"], &[]),
                node("b", NodeKind::Correct, &["a"], &[]),
            ],
        };
        assert_eq!(graded(&loop_back, [9, 9, 9]), [9, 9, 9]);
    }
}
