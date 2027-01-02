//! Turunkan field engine dari field `ui_*`. Dipanggil saat render, simpan, dan
//! ekspor, jadi aksi editing cukup mengubah `ui_*`.

use serde_json::{json, Map, Value};

use crate::curve::{animated_keys, frame, parse_keys, shift_keys, value_at, Curve, Key};
use crate::model::{Clip, Document, Track, AUDIO};
use crate::motion::{transform_json, Canvas};

/// `{value, keys}` jadi `AnimatedValue` engine.
fn param(p: &Value) -> Value {
    let mut keys = parse_keys(&p["keys"]);
    if keys.is_empty() {
        keys.push(Key {
            at: 0,
            value: p["value"].as_f64().unwrap_or(0.0),
            curve: Curve::LINEAR,
        });
    }
    animated_keys(&keys)
}

/// Warna ARGB (Int Android) jadi `[r, g, b, a]`.
fn color(argb: &Value) -> Value {
    let c = argb.as_i64().unwrap_or(0) as u32;
    json!([(c >> 16) & 255, (c >> 8) & 255, c & 255, c >> 24])
}

fn params(source: &Value, names: &[&str]) -> Map<String, Value> {
    names
        .iter()
        .map(|&name| (name.to_string(), param(&source[name])))
        .collect()
}

fn style(ui: &Value) -> Value {
    let borders: Vec<Value> = ui["borders"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| json!({"position": b["position"], "color": color(&b["color"]), "width": param(&b["width"])}))
        .collect();
    let shadow = ui.get("shadow").filter(|s| s.is_object()).map(|s| {
        let mut out = params(s, &["blur", "alpha", "x", "y"]);
        out.insert("color".into(), color(&s["color"]));
        Value::Object(out)
    });
    json!({"borders": borders, "shadow": shadow})
}

fn fill(ui: &Value) -> Value {
    let stops: Vec<Value> = ui["stops"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| Value::Object(params(s, &["pos", "r", "g", "b", "a"])))
        .collect();
    let mut out = json!({"kind": ui["kind"], "stops": stops, "angle": param(&ui["angle"]), "opacity": param(&ui["opacity"])});
    if let Some(media) = ui.get("media").filter(|m| m.is_object()) {
        let mut m = params(media, &["zoom", "x", "y"]);
        m.insert("source_id".into(), media["sourceId"].clone());
        m.insert("start_at".into(), media["startUs"].clone());
        out["media"] = Value::Object(m);
    }
    out
}

/// Graf grading: parameter `p` tiap node jadi `AnimatedValue` engine.
fn grade(ui: &Value) -> Value {
    let nodes: Vec<Value> = ui["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|node| {
            let mut out = node.as_object()?.clone();
            // Nilai null berarti "bawaan"; engine tidak menerimanya apa adanya.
            out.retain(|_, value| !value.is_null());
            let values: Map<String, Value> = out
                .remove("p")
                .and_then(|p| p.as_object().cloned())
                .unwrap_or_default()
                .into_iter()
                .map(|(name, value)| (name, param(&value)))
                .collect();
            out.insert("values".into(), values.into());
            Some(out.into())
        })
        .collect();
    json!({"output": ui["output"], "nodes": nodes})
}

/// `ui_mix`/`ui_master` jadi jalur mixer engine.
fn channel(ui: &Value) -> Value {
    let mut out = ui.as_object().cloned().unwrap_or_default();
    out.retain(|_, value| !value.is_null());
    for (name, value) in out.iter_mut() {
        if name == "gain" || name == "pan" {
            *value = param(value);
        }
    }
    out.into()
}

/// Sambungkan node global (`graph`) yang tertaut ke klip di ujung grafnya.
/// Tautan ada di klip (`ui_links`) supaya ikut saat dipotong atau disalin.
fn link_global(clip: &mut Clip, graph: &Value) {
    let Some(links) = clip.extra.get("ui_links").and_then(Value::as_array) else {
        return;
    };
    let own = clip.extra.get("grade");
    let mut nodes: Vec<Value> = own
        .and_then(|g| g["nodes"].as_array().cloned())
        .unwrap_or_default();
    let mut output = own
        .and_then(|g| g["output"].as_str())
        .unwrap_or("input")
        .to_string();
    let before = nodes.len();
    for node in graph["nodes"].as_array().into_iter().flatten() {
        let Some(link) = links.iter().find(|l| l["node"] == node["id"]) else {
            continue;
        };
        let mut engine = grade(&json!({ "nodes": [node] }))["nodes"][0].take();
        let id = format!("global:{}", node["id"].as_str().unwrap_or_default());
        engine["id"] = id.clone().into();
        engine["inputs"] = json!([output]);
        engine["shift"] = clip.start_at.into();
        engine["ramp"] = json!([
            link["from"].as_i64().unwrap_or(0),
            link["full"].as_i64().unwrap_or(0)
        ]);
        nodes.push(engine);
        output = id;
    }
    if nodes.len() > before {
        clip.extra
            .insert("grade".into(), json!({"output": output, "nodes": nodes}));
    }
}

/// Kurva `volume` dari `ui_volume` dan fade.
fn volume(clip: &Clip) -> Value {
    let number = |key: &str, default: f64| {
        clip.extra
            .get(key)
            .and_then(Value::as_f64)
            .unwrap_or(default)
    };
    let volume = number("ui_volume", 1.0);
    let half = clip.duration / 2;
    let fade_in = (number("ui_fade_in", 0.0) as i64).min(half);
    let fade_out = (number("ui_fade_out", 0.0) as i64).min(half);
    let mut points = vec![(0, if fade_in > 0 { 0.0 } else { volume })];
    if fade_in > 0 {
        points.push((fade_in, volume));
    }
    if fade_out > 0 {
        let start = clip.duration - fade_out;
        if points.last().map(|p| p.0) != Some(start) {
            points.push((start, volume));
        }
        points.push((clip.duration, 0.0));
    }
    let frames: Vec<Value> = points
        .into_iter()
        .map(|(at, v)| frame(at, v, "Linear"))
        .collect();
    json!({ "keyframes": frames })
}

/// Progres teks `ui_text_anim` pada klip sepanjang `duration`.
fn reveal_keys(anim: &Value, duration: i64) -> Vec<Key> {
    let keys = parse_keys(&anim["keys"]);
    if !keys.is_empty() {
        return keys;
    }
    let length = anim["duration"]
        .as_i64()
        .unwrap_or(1_000_000)
        .min(duration)
        .max(1);
    vec![
        Key {
            at: 0,
            value: 0.0,
            curve: Curve::LINEAR,
        },
        Key {
            at: length,
            value: 1.0,
            curve: Curve::LINEAR,
        },
    ]
}

fn reveal(anim: &Value, duration: i64) -> Option<Value> {
    let kind = match anim["type"].as_str()? {
        "TYPEWRITER" => "Typewriter",
        "RISE" => "Rise",
        "WAVE" => "Wave",
        "WORDS" => "Words",
        _ => return None,
    };
    Some(
        json!({"kind": kind, "progress": animated_keys(&reveal_keys(anim, duration)), "period": anim["duration"]}),
    )
}

/// Isi field engine satu klip.
pub(crate) fn bake(clip: &mut Clip, canvas: Canvas) {
    let has = |clip: &Clip, keys: &[&str]| keys.iter().any(|k| clip.extra.contains_key(*k));
    if has(
        clip,
        &[
            "ui_x",
            "ui_keys",
            "ui_anim_in",
            "ui_anim_out",
            "ui_anim_loop",
        ],
    ) {
        let transform = transform_json(clip, canvas);
        clip.extra.insert("transform".into(), transform);
    }
    if has(clip, &["ui_volume", "ui_fade_in", "ui_fade_out"]) {
        let curve = volume(clip);
        clip.extra.insert("volume".into(), curve);
    }
    if let Some(value) = clip.extra.get("ui_style").map(style) {
        clip.extra.insert("style".into(), value);
    }
    if let Some(value) = clip.extra.get("ui_fill").map(fill) {
        clip.extra.insert("fill".into(), value);
    }
    // Selalu dibangun ulang: proyek tersimpan memuat hasil bake sebelumnya.
    clip.extra.remove("grade");
    if let Some(value) = clip.extra.get("ui_grade").map(grade) {
        clip.extra.insert("grade".into(), value);
    }
    let duration = clip.duration;
    let text_reveal = clip
        .extra
        .get("ui_text_anim")
        .and_then(|a| reveal(a, duration));
    if let (Some(value), Some(text)) = (text_reveal, clip.extra.get_mut("text")) {
        text["reveal"] = value;
    }
    if let Some(shape) = clip.extra.get_mut("shape") {
        let keys = parse_keys(&shape["ui_width_keys"]);
        if !keys.is_empty() {
            shape["stroke_width"] = animated_keys(&keys);
        }
    }
}

/// Geser penanda teks, gaya, isi, dan bentuk untuk potongan kanan.
pub(crate) fn shift_right_part(clip: &mut Clip, offset: i64, old_duration: i64) {
    fn shift_params(value: &mut Value, offset: i64) {
        match value {
            Value::Object(map) if map.contains_key("value") && map.contains_key("keys") => {
                shift_keys(map.get_mut("keys").expect("ada"), offset)
            }
            Value::Object(map) => map.values_mut().for_each(|v| shift_params(v, offset)),
            Value::Array(list) => list.iter_mut().for_each(|v| shift_params(v, offset)),
            _ => {}
        }
    }
    for key in ["ui_style", "ui_fill", "ui_grade"] {
        if let Some(value) = clip.extra.get_mut(key) {
            shift_params(value, offset);
        }
    }
    // Datangnya warna global ikut bergeser.
    if let Some(links) = clip.extra.get_mut("ui_links").and_then(Value::as_array_mut) {
        for link in links {
            for key in ["from", "full"] {
                if let Some(at) = link[key].as_i64() {
                    link[key] = (at - offset).into();
                }
            }
        }
    }
    // Video pengisi ikut lanjut.
    if let Some(start) = clip
        .extra
        .get_mut("ui_fill")
        .and_then(|f| f.get_mut("media"))
        .and_then(|m| m.get_mut("startUs"))
    {
        *start = (start.as_i64().unwrap_or(0) + offset).into();
    }
    if let Some(keys) = clip
        .extra
        .get_mut("shape")
        .and_then(|s| s.get_mut("ui_width_keys"))
    {
        shift_keys(keys, offset);
    }
    let Some(anim) = clip.extra.get_mut("ui_text_anim") else {
        return;
    };
    // Gelombang berulang terus, tidak perlu digeser.
    if anim["type"] == "WAVE" {
        return;
    }
    let keys = parse_keys(&anim["keys"]);
    if keys.is_empty() {
        // Teks sudah tampil penuh di potongan kanan.
        clip.extra.remove("ui_text_anim");
        if let Some(text) = clip.extra.get_mut("text").and_then(Value::as_object_mut) {
            text.remove("reveal");
        }
    } else {
        let start = value_at(&parse_keys(&anim["keys"]), offset.min(old_duration))
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        shift_keys(&mut anim["keys"], offset);
        anim["keys"][0]["value"] = start.into();
    }
}

impl Document {
    /// JSON siap render/ekspor/simpan. `frame_of` memberi ukuran frame klip pada
    /// skala 1; `video_audio` menyalin baris video jadi baris suara (ekspor).
    pub fn to_engine_json(
        &self,
        output: (f64, f64),
        frame_of: impl Fn(&Clip) -> (f64, f64),
        video_audio: bool,
    ) -> String {
        let mut doc = self.clone();
        for clip in doc.tracks.iter_mut().flat_map(|t| &mut t.clips) {
            let frame = frame_of(clip);
            bake(clip, Canvas { frame, output });
            if let Some(graph) = self.extra.get("ui_graph") {
                link_global(clip, graph);
            }
        }
        for track in &mut doc.tracks {
            track.extra.remove("mix");
            if let Some(mix) = track.extra.get("ui_mix").map(channel) {
                track.extra.insert("mix".into(), mix);
            }
        }
        doc.extra.remove("master");
        if let Some(master) = doc.extra.get("ui_master").map(channel) {
            doc.extra.insert("master".into(), master);
        }
        if video_audio {
            let mirrored: Vec<Track> = doc
                .tracks
                .iter()
                .filter(|t| t.kind == "Video")
                .map(|t| Track {
                    id: format!("{}-suara", t.id),
                    kind: AUDIO.into(),
                    clips: t
                        .clips
                        .iter()
                        .filter(|c| !c.extra.contains_key("rig"))
                        .cloned()
                        .collect(),
                    ..t.clone()
                })
                .collect();
            doc.tracks.extend(mirrored);
        }
        doc.to_json()
    }
}
