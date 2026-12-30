//! Kurva antar penanda, sama rumusnya dengan `Curve.kt`.

use std::f64::consts::PI;

use serde_json::{json, Value};

const STEPS: i64 = 4;
const SAMPLE_US: i64 = 33_333;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Linear,
    EaseIn,
    EaseOut,
    Smooth,
    Bounce,
    Elastic,
    Steps,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Curve {
    kind: Kind,
    handles: [f64; 4],
    reversed: bool,
}

pub(crate) fn bounce_out(p: f64) -> f64 {
    let (offset, base) = if p < 1.0 / 2.75 {
        (0.0, 0.0)
    } else if p < 2.0 / 2.75 {
        (1.5 / 2.75, 0.75)
    } else if p < 2.5 / 2.75 {
        (2.25 / 2.75, 0.9375)
    } else {
        (2.625 / 2.75, 0.984375)
    };
    let t = p - offset;
    7.5625 * t * t + base
}

pub(crate) fn elastic_out(p: f64) -> f64 {
    2f64.powf(-10.0 * p) * ((p * 10.0 - 0.75) * 2.0 * PI / 3.0).sin() + 1.0
}

/// Sama seperti `cubic-bezier()` CSS.
fn bezier(x: f64, [x1, y1, x2, y2]: [f64; 4]) -> f64 {
    let at = |u: f64, a: f64, b: f64| {
        let rest = 1.0 - u;
        3.0 * rest * rest * u * a + 3.0 * rest * u * u * b + u * u * u
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let middle = (low + high) / 2.0;
        if at(middle, x1, x2) < x {
            low = middle;
        } else {
            high = middle;
        }
    }
    at((low + high) / 2.0, y1, y2)
}

impl Curve {
    pub const LINEAR: Curve = Curve {
        kind: Kind::Linear,
        handles: [0.33, 0.33, 0.67, 0.67],
        reversed: false,
    };
    pub const SMOOTH: Curve = Curve {
        kind: Kind::Smooth,
        ..Curve::LINEAR
    };

    /// Format teks `NAMA[:x1,y1,x2,y2][!]`.
    pub fn parse(text: &str) -> Curve {
        let body = text.strip_suffix('!').unwrap_or(text);
        let (name, points) = body.split_once(':').unwrap_or((body, ""));
        let kind = match name {
            "LINEAR" => Kind::Linear,
            "EASE_IN" => Kind::EaseIn,
            "EASE_OUT" => Kind::EaseOut,
            "SMOOTH" => Kind::Smooth,
            "BOUNCE" => Kind::Bounce,
            "ELASTIC" => Kind::Elastic,
            "STEPS_CURVE" => Kind::Steps,
            "CUSTOM" => Kind::Custom,
            _ => return Curve::LINEAR,
        };
        let values: Vec<f64> = points.split(',').filter_map(|v| v.parse().ok()).collect();
        Curve {
            kind,
            handles: values.try_into().unwrap_or(Curve::LINEAR.handles),
            reversed: text.ends_with('!'),
        }
    }

    pub fn apply(&self, t: f64) -> f64 {
        if t <= 0.0 {
            0.0
        } else if t >= 1.0 {
            1.0
        } else if self.reversed {
            1.0 - self.forward(1.0 - t)
        } else {
            self.forward(t)
        }
    }

    fn forward(&self, t: f64) -> f64 {
        match self.kind {
            Kind::Linear => t,
            Kind::EaseIn => t * t,
            Kind::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            Kind::Smooth if t < 0.5 => 2.0 * t * t,
            Kind::Smooth => 1.0 - (-2.0 * t + 2.0).powi(2) / 2.0,
            Kind::Bounce => bounce_out(t),
            Kind::Elastic => elastic_out(t),
            Kind::Steps => (t * STEPS as f64).floor() / STEPS as f64,
            Kind::Custom => bezier(t, self.handles),
        }
    }

    /// Nama easing engine; None = harus dicuplik jadi penanda lurus.
    pub fn easing(&self) -> Option<&'static str> {
        if self.reversed {
            return None;
        }
        match self.kind {
            Kind::Linear => Some("Linear"),
            Kind::EaseIn => Some("EaseIn"),
            Kind::EaseOut => Some("EaseOut"),
            Kind::Smooth => Some("EaseInOut"),
            _ => None,
        }
    }

    pub fn is_linear(&self) -> bool {
        *self == Curve::LINEAR
    }

    /// Waktu cuplikan dari `from` sampai `to` (keduanya ikut).
    pub fn sample_times(&self, from: i64, to: i64) -> Vec<i64> {
        let mut times: Vec<i64> = (from..to).step_by(SAMPLE_US as usize).chain([to]).collect();
        // Loncatan kurva bertahap harus tetap tajam.
        if self.kind == Kind::Steps {
            for step in 1..STEPS {
                let edge = from + (to - from) * step / STEPS;
                times.extend([edge - 1, edge, edge + 1]);
            }
        }
        times.sort_unstable();
        times.dedup();
        times
    }
}

pub(crate) fn frame(at: i64, value: f64, easing: &str) -> Value {
    json!({"at": at, "value": value, "easing": easing})
}

/// Penanda angka `{at, value, curve}`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Key {
    pub at: i64,
    pub value: f64,
    pub curve: Curve,
}

pub(crate) fn parse_keys(value: &Value) -> Vec<Key> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|k| {
            Some(Key {
                at: k["at"].as_i64()?,
                value: k["value"].as_f64()?,
                curve: Curve::parse(k["curve"].as_str().unwrap_or("")),
            })
        })
        .collect()
}

pub(crate) fn value_at(keys: &[Key], at: i64) -> Option<f64> {
    let next = keys.iter().position(|k| k.at > at);
    match next {
        Some(0) => keys.first().map(|k| k.value),
        None => keys.last().map(|k| k.value),
        Some(i) => {
            let (a, b) = (keys[i - 1], keys[i]);
            let t = a.curve.apply((at - a.at) as f64 / (b.at - a.at) as f64);
            Some(a.value + (b.value - a.value) * t)
        }
    }
}

/// Penanda jadi `AnimatedValue` engine.
pub(crate) fn animated_keys(keys: &[Key]) -> Value {
    let mut frames = Vec::new();
    for (i, key) in keys.iter().enumerate() {
        match (keys.get(i + 1), key.curve.easing()) {
            (None, _) => frames.push(frame(key.at, key.value, "Linear")),
            (Some(_), Some(easing)) => frames.push(frame(key.at, key.value, easing)),
            (Some(next), None) => {
                let times = key.curve.sample_times(key.at, next.at);
                for &t in &times[..times.len() - 1] {
                    let x = (t - key.at) as f64 / (next.at - key.at) as f64;
                    frames.push(frame(
                        t,
                        key.value + (next.value - key.value) * key.curve.apply(x),
                        "Linear",
                    ));
                }
            }
        }
    }
    json!({ "keyframes": frames })
}

pub(crate) fn constant(value: f64) -> Value {
    json!({ "keyframes": [frame(0, value, "Linear")] })
}

/// Penanda baru di awal potongan kanan, sisanya digeser.
pub(crate) fn shift_keys(keys: &mut Value, offset: i64) {
    let parsed = parse_keys(keys);
    let (Some(start), Some(list)) = (value_at(&parsed, offset), keys.as_array()) else {
        return;
    };
    let before = list
        .iter()
        .rfind(|k| k["at"].as_i64().is_some_and(|at| at <= offset));
    let curve = before.map_or_else(|| "LINEAR".into(), |k| k["curve"].clone());
    let mut shifted = vec![json!({"at": 0, "value": start, "curve": curve})];
    for key in list {
        if let Some(at) = key["at"].as_i64().filter(|&at| at > offset) {
            let mut key = key.clone();
            key["at"] = (at - offset).into();
            shifted.push(key);
        }
    }
    *keys = Value::Array(shifted);
}
