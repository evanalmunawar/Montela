//! Gerak klip: penanda posisi dan animasi sekali ketuk (dari `Motion.kt`).

use std::collections::BTreeSet;
use std::f64::consts::PI;

use serde_json::{json, Value};

use crate::curve::{bounce_out, constant, elastic_out, frame, Curve};
use crate::model::Clip;

/// Penanda yang jaraknya sedekat ini dianggap di posisi yang sama.
const KEY_SNAP_US: i64 = 50_000;

/// `x`, `y`: pojok kiri-atas frame (sebelum diputar) dalam pixel output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
    pub opacity: f64,
}

/// Ukuran frame klip (skala 1) dan ukuran video hasil.
#[derive(Debug, Clone, Copy)]
pub struct Canvas {
    pub frame: (f64, f64),
    pub output: (f64, f64),
}

#[derive(Debug, Clone)]
struct MotionKey {
    at: i64,
    pose: Pose,
    curve: Curve,
}

fn base_pose(clip: &Clip) -> Pose {
    let get = |key: &str, default: f64| {
        clip.extra
            .get(key)
            .and_then(Value::as_f64)
            .unwrap_or(default)
    };
    Pose {
        x: get("ui_x", 0.0),
        y: get("ui_y", 0.0),
        scale: get("ui_scale", 1.0),
        rotation: get("ui_rotation", 0.0),
        opacity: get("ui_opacity", 1.0),
    }
}

fn set_base(clip: &mut Clip, pose: Pose) {
    for (key, value) in [
        ("ui_x", pose.x),
        ("ui_y", pose.y),
        ("ui_scale", pose.scale),
        ("ui_rotation", pose.rotation),
        ("ui_opacity", pose.opacity),
    ] {
        clip.extra.insert(key.into(), value.into());
    }
}

fn keys(clip: &Clip) -> Vec<MotionKey> {
    clip.extra
        .get("ui_keys")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|k| {
            let number = |name: &str| k[name].as_f64();
            let curve = match k["curve"].as_str() {
                Some(text) => Curve::parse(text),
                // Proyek lama hanya menyimpan "halus" atau tidak.
                None if k["smooth"].as_bool() == Some(true) => Curve::SMOOTH,
                None => Curve::LINEAR,
            };
            let pose = Pose {
                x: number("x")?,
                y: number("y")?,
                scale: number("scale")?,
                rotation: number("rotation")?,
                opacity: number("opacity")?,
            };
            Some(MotionKey {
                at: k["at"].as_i64()?,
                pose,
                curve,
            })
        })
        .collect()
}

fn key_json(at: i64, p: Pose, curve: &str) -> Value {
    json!({"at": at, "x": p.x, "y": p.y, "scale": p.scale, "rotation": p.rotation, "opacity": p.opacity, "curve": curve})
}

fn interpolate(keys: &[MotionKey], base: Pose, at: i64) -> Pose {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return base;
    };
    match keys.iter().position(|k| k.at > at) {
        Some(0) => first.pose,
        None => last.pose,
        Some(i) => {
            let (a, b) = (&keys[i - 1], &keys[i]);
            let t = a.curve.apply((at - a.at) as f64 / (b.at - a.at) as f64);
            let mix = |a: f64, b: f64| a + (b - a) * t;
            Pose {
                x: mix(a.pose.x, b.pose.x),
                y: mix(a.pose.y, b.pose.y),
                scale: mix(a.pose.scale, b.pose.scale).max(0.0),
                rotation: mix(a.pose.rotation, b.pose.rotation),
                opacity: mix(a.pose.opacity, b.pose.opacity).clamp(0.0, 1.0),
            }
        }
    }
}

/// Ubah posisi dasar dan semua penanda lewat `map`.
pub fn map_poses(clip: &mut Clip, map: impl Fn(Pose) -> Pose) {
    let keyed = keys(clip);
    set_base(clip, map(base_pose(clip)));
    let Some(list) = clip.extra.get_mut("ui_keys").and_then(Value::as_array_mut) else {
        return;
    };
    for (entry, key) in list.iter_mut().zip(keyed) {
        let pose = map(key.pose);
        for (name, value) in [
            ("x", pose.x),
            ("y", pose.y),
            ("scale", pose.scale),
            ("rotation", pose.rotation),
        ] {
            entry[name] = value.into();
        }
    }
}

/// Posisi klip pada `offset` dari awalnya.
pub fn pose_at(clip: &Clip, offset: i64) -> Pose {
    interpolate(&keys(clip), base_pose(clip), offset)
}

fn key_index(clip: &Clip, offset: i64) -> Option<usize> {
    clip.extra.get("ui_keys")?.as_array()?.iter().position(|k| {
        k["at"]
            .as_i64()
            .is_some_and(|at| (at - offset).abs() <= KEY_SNAP_US)
    })
}

/// Ubah posisi; klip yang sudah beranimasi otomatis mendapat penanda di situ.
pub(crate) fn set_pose(clip: &mut Clip, offset: i64, pose: Pose) {
    if keys(clip).is_empty() {
        set_base(clip, pose);
        return;
    }
    let index = key_index(clip, offset);
    let Some(list) = clip.extra.get_mut("ui_keys").and_then(Value::as_array_mut) else {
        return;
    };
    match index {
        Some(i) => {
            for (name, value) in [
                ("x", pose.x),
                ("y", pose.y),
                ("scale", pose.scale),
                ("rotation", pose.rotation),
                ("opacity", pose.opacity),
            ] {
                list[i][name] = value.into();
            }
        }
        None => {
            let at = list
                .iter()
                .position(|k| k["at"].as_i64().is_some_and(|at| at > offset))
                .unwrap_or(list.len());
            list.insert(at, key_json(offset, pose, "SMOOTH"));
        }
    }
}

/// Pasang atau buang penanda di `offset`.
pub(crate) fn toggle_key(clip: &mut Clip, offset: i64) {
    let pose = pose_at(clip, offset);
    let Some(index) = key_index(clip, offset) else {
        if keys(clip).is_empty() {
            clip.extra
                .insert("ui_keys".into(), json!([key_json(offset, pose, "SMOOTH")]));
            // Posisi dasar tetap dicatat supaya transform ikut ditulis.
            set_base(clip, pose);
        } else {
            set_pose(clip, offset, pose);
        }
        return;
    };
    let removed = keys(clip)[index].pose;
    let Some(list) = clip.extra.get_mut("ui_keys").and_then(Value::as_array_mut) else {
        return;
    };
    list.remove(index);
    // Penanda terakhir dihapus: klip tetap di posisi itu.
    if list.is_empty() {
        set_base(clip, removed);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Anim {
    Fade,
    Left,
    Right,
    Top,
    Bottom,
    ZoomIn,
    ZoomOut,
    Spin,
    Bounce,
    Pop,
    Drop,
    Slide,
    Pulse,
    Shake,
    Float,
}

fn anim(clip: &Clip, slot: &str) -> Option<(Anim, i64)> {
    let value = clip.extra.get(slot)?;
    let kind = match value["type"].as_str()? {
        "FADE" => Anim::Fade,
        "LEFT" => Anim::Left,
        "RIGHT" => Anim::Right,
        "TOP" => Anim::Top,
        "BOTTOM" => Anim::Bottom,
        "ZOOM_IN" => Anim::ZoomIn,
        "ZOOM_OUT" => Anim::ZoomOut,
        "SPIN" => Anim::Spin,
        "BOUNCE" => Anim::Bounce,
        "POP" => Anim::Pop,
        "DROP" => Anim::Drop,
        "SLIDE" => Anim::Slide,
        "PULSE" => Anim::Pulse,
        "SHAKE" => Anim::Shake,
        "FLOAT" => Anim::Float,
        _ => return None,
    };
    Some((kind, value["duration"].as_i64()?))
}

/// Ganti ukuran dengan pusat tetap.
fn resized(p: Pose, to: f64, (width, height): (f64, f64)) -> Pose {
    Pose {
        x: p.x - (to - p.scale) * width / 2.0,
        y: p.y - (to - p.scale) * height / 2.0,
        scale: to,
        ..p
    }
}

fn looped(p: Pose, kind: Anim, at: i64, period: i64, canvas: Canvas) -> Pose {
    let wave = (2.0 * PI * at as f64 / period as f64).sin();
    match kind {
        Anim::Pulse => resized(p, p.scale * (1.0 + 0.08 * wave), canvas.frame),
        Anim::Shake => Pose {
            rotation: p.rotation + 5.0 * wave,
            ..p
        },
        Anim::Float => Pose {
            y: p.y + 0.02 * canvas.output.1 * wave,
            ..p
        },
        _ => p,
    }
}

/// `t`: 0 = tersembunyi, 1 = posisi asli klip.
fn entering(p: Pose, kind: Anim, t: f64, canvas: Canvas) -> Pose {
    if t >= 1.0 {
        return p;
    }
    let rest = (1.0 - t).powi(3);
    let e = 1.0 - rest;
    let (out_w, out_h) = canvas.output;
    let shown = |p: Pose, factor: f64| Pose {
        opacity: p.opacity * factor.clamp(0.0, 1.0),
        ..p
    };
    let sized = |factor: f64| resized(p, p.scale * factor.max(0.01), canvas.frame);
    match kind {
        Anim::Fade => shown(p, t),
        Anim::Left => Pose {
            x: p.x - rest * out_w,
            ..p
        },
        Anim::Right => Pose {
            x: p.x + rest * out_w,
            ..p
        },
        Anim::Top => Pose {
            y: p.y - rest * out_h,
            ..p
        },
        Anim::Bottom => Pose {
            y: p.y + rest * out_h,
            ..p
        },
        Anim::ZoomIn => shown(sized(0.3 + 0.7 * e), t * 2.0),
        Anim::ZoomOut => shown(sized(1.7 - 0.7 * e), t * 2.0),
        Anim::Spin => shown(
            Pose {
                rotation: p.rotation - rest * 180.0,
                ..sized(0.5 + 0.5 * e)
            },
            t * 2.0,
        ),
        Anim::Pop => shown(sized(if t <= 0.0 { 0.0 } else { elastic_out(t) }), t * 4.0),
        Anim::Drop => shown(
            Pose {
                y: p.y - (1.0 - bounce_out(t)) * out_h * 0.6,
                ..p
            },
            t * 4.0,
        ),
        Anim::Slide => shown(
            Pose {
                x: p.x - rest * out_w * 0.15,
                ..p
            },
            t,
        ),
        Anim::Bounce => {
            let u = t - 1.0;
            shown(sized(1.0 + 2.70158 * u * u * u + 1.70158 * u * u), t * 3.0)
        }
        Anim::Pulse | Anim::Shake | Anim::Float => p,
    }
}

/// Penanda hasil peleburan animasi ke atas penanda buatan pengguna.
fn baked_keys(clip: &Clip, canvas: Canvas) -> Vec<MotionKey> {
    let own = keys(clip);
    let base = base_pose(clip);
    // Masuk dan keluar masing-masing paling lama setengah klip.
    let limit = |(kind, length): (Anim, i64)| (kind, length.clamp(1, (clip.duration / 2).max(1)));
    let enter = anim(clip, "ui_anim_in").map(limit);
    let exit = anim(clip, "ui_anim_out").map(limit);
    let repeat = anim(clip, "ui_anim_loop");
    if enter.is_none() && exit.is_none() && repeat.is_none() {
        return own;
    }
    let mut times = BTreeSet::new();
    let mut sample = |from: i64, to: i64| times.extend(Curve::LINEAR.sample_times(from, to));
    if repeat.is_some() {
        sample(0, clip.duration);
    }
    if let Some((_, length)) = enter {
        sample(0, length);
    }
    if let Some((_, length)) = exit {
        sample(clip.duration - length, clip.duration);
    }
    // Penanda halus dicuplik rapat supaya lengkung geraknya tidak berubah.
    for pair in own.windows(2) {
        if !pair[0].curve.is_linear() && pair[0].pose != pair[1].pose {
            times.extend(pair[0].curve.sample_times(pair[0].at, pair[1].at));
        }
    }
    times.extend(own.iter().map(|k| k.at));
    times
        .into_iter()
        .map(|t| {
            let mut pose = interpolate(&own, base, t);
            if let Some((kind, period)) = repeat {
                pose = looped(pose, kind, t, period.max(1), canvas);
            }
            if let Some((kind, length)) = enter.filter(|&(_, length)| t < length) {
                pose = entering(pose, kind, t.max(0) as f64 / length as f64, canvas);
            }
            let left = clip.duration - t;
            if let Some((kind, length)) = exit.filter(|&(_, length)| left < length) {
                pose = entering(pose, kind, left.max(0) as f64 / length as f64, canvas);
            }
            MotionKey {
                at: t,
                pose,
                curve: Curve::LINEAR,
            }
        })
        .collect()
}

/// Field `transform` engine: satu kurva per properti dari penanda yang sama.
pub(crate) fn transform_json(clip: &Clip, canvas: Canvas) -> Value {
    let mut source = baked_keys(clip, canvas);
    if source.is_empty() {
        source.push(MotionKey {
            at: 0,
            pose: base_pose(clip),
            curve: Curve::LINEAR,
        });
    }
    // Kurva yang tidak dikenal engine dipecah jadi penanda lurus yang rapat.
    let mut keys = Vec::new();
    for (i, key) in source.iter().enumerate() {
        match source.get(i + 1) {
            Some(next) if key.curve.easing().is_none() && key.pose != next.pose => {
                let times = key.curve.sample_times(key.at, next.at);
                keys.extend(times[..times.len() - 1].iter().map(|&t| MotionKey {
                    at: t,
                    pose: interpolate(&source, key.pose, t),
                    curve: Curve::LINEAR,
                }));
            }
            _ => keys.push(key.clone()),
        }
    }
    let curve = |value: fn(&Pose) -> f64| {
        let frames: Vec<Value> = keys
            .iter()
            .map(|k| frame(k.at, value(&k.pose), k.curve.easing().unwrap_or("Linear")))
            .collect();
        json!({ "keyframes": frames })
    };
    json!({
        "position_x": curve(|p| p.x),
        "position_y": curve(|p| p.y),
        "scale": curve(|p| p.scale),
        "rotation": curve(|p| p.rotation),
        "opacity": curve(|p| p.opacity),
        "anchor_x": constant(0.0),
        "anchor_y": constant(0.0),
        "center_pivot": true,
    })
}
