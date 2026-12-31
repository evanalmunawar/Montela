//! Perintah editing dari panel: lapisan, gaya, gerak, suara, dan ekspor lain.

use montela_app::{App, Exporter};
use serde_json::{json, Value};

fn call(app: &mut App, request: Value) -> Value {
    let reply: Value = serde_json::from_str(&app.call(&request.to_string())).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    reply
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("montela-edit-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn clips(reply: &Value) -> Vec<Value> {
    reply["state"]["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|t| t["clips"].as_array().unwrap().clone())
        .collect()
}

fn find(reply: &Value, id: &str) -> Value {
    clips(reply).into_iter().find(|c| c["id"] == id).unwrap()
}

fn middle(app: &mut App, time: i64) -> [u8; 3] {
    let frame = app.render(time, 270).unwrap();
    let at = ((frame.height / 2 * frame.width + frame.width / 2) * 4) as usize;
    [frame.rgba[at], frame.rgba[at + 1], frame.rgba[at + 2]]
}

#[test]
fn layers_and_edits() {
    let dir = folder("lapisan");
    let mut app = App::default();
    call(
        &mut app,
        json!({"cmd": "create", "root": dir, "name": "A", "width": 1080, "height": 1080}),
    );
    let text = json!({"text": {"content": "Halo", "font_size": 100.0, "color": [255, 255, 255, 255],
        "align": "Center", "bold": true, "italic": false, "block": true}});
    let reply = call(&mut app, json!({"cmd": "add_layer", "at": 0, "data": text}));
    let title = reply["selected"].as_str().unwrap().to_string();
    let shape = json!({"shape": {"path": "M 0 0 L 100 0 L 100 100 L 0 100 Z", "size": 0.5,
        "stretch": 1.0, "fill": [255, 0, 0, 255]}});
    let reply = call(
        &mut app,
        json!({"cmd": "add_layer", "at": 0, "data": shape}),
    );
    let square = reply["selected"].as_str().unwrap().to_string();
    assert_eq!(middle(&mut app, 100_000)[0], 255);

    // Warna isi lewat ui_fill lalu dibuang lagi.
    let number = |v: f64| json!({"value": v, "keys": []});
    let stop = |pos: f64| json!({"pos": number(pos), "r": number(0.0), "g": number(255.0), "b": number(0.0), "a": number(255.0)});
    let fill = json!({"kind": "Linear", "stops": [stop(0.0), stop(1.0)], "angle": number(0.0), "opacity": number(1.0)});
    let reply = call(
        &mut app,
        json!({"cmd": "patch", "ids": [square], "set": {"ui_fill": fill}}),
    );
    assert!(find(&reply, &square)["data"]["ui_fill"].is_object());
    assert_eq!(middle(&mut app, 100_000), [0, 255, 0]);
    let reply = call(
        &mut app,
        json!({"cmd": "patch", "ids": [square], "set": {"ui_fill": null}}),
    );
    assert!(find(&reply, &square)["data"]["fill"].is_null());
    assert_eq!(middle(&mut app, 100_000)[0], 255);

    // Sembunyikan dari preview.
    call(&mut app, json!({"cmd": "hide", "id": square}));
    assert_eq!(middle(&mut app, 100_000)[1], middle(&mut app, 100_000)[0]);
    call(&mut app, json!({"cmd": "hide"}));

    // Gerak dan penanda.
    let pose = call(&mut app, json!({"cmd": "pose_at", "id": square, "at": 0}));
    assert_eq!(pose["pose"]["scale"], 1.0);
    call(
        &mut app,
        json!({"cmd": "toggle_key", "id": square, "at": 0}),
    );
    let reply = call(
        &mut app,
        json!({"cmd": "set_pose", "id": square, "at": 1_000_000, "x": 100.0, "y": 0.0,
            "scale": 1.0, "rotation": 0.0, "opacity": 1.0, "now": 1}),
    );
    assert_eq!(
        find(&reply, &square)["data"]["ui_keys"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    call(
        &mut app,
        json!({"cmd": "key_curve", "id": square, "curve": "LINEAR"}),
    );
    let pose = call(
        &mut app,
        json!({"cmd": "pose_at", "id": square, "at": 500_000}),
    );
    assert_eq!(pose["pose"]["x"], 50.0);

    // Salin, tempel gaya, tempel klip, duplikat.
    let reply = call(&mut app, json!({"cmd": "copy", "ids": [title]}));
    assert_eq!(reply["clipboard"], 1);
    let reply = call(&mut app, json!({"cmd": "paste", "at": 4_000_000}));
    let pasted = reply["selected"].as_str().unwrap().to_string();
    assert_eq!(find(&reply, &pasted)["start"], 4_000_000);
    call(
        &mut app,
        json!({"cmd": "patch", "ids": [title], "set": {"blend": "Screen"}}),
    );
    call(&mut app, json!({"cmd": "copy", "ids": [title]}));
    let reply = call(
        &mut app,
        json!({"cmd": "paste_style", "ids": [pasted], "parts": ["blend", "text"]}),
    );
    assert_eq!(find(&reply, &pasted)["data"]["blend"], "Screen");
    let reply = call(&mut app, json!({"cmd": "duplicate", "ids": [title]}));
    assert_eq!(clips(&reply).len(), 4);

    let reply = call(&mut app, json!({"cmd": "marker", "at": 700_000}));
    assert_eq!(reply["state"]["markers"], json!([700_000]));
    let jump = call(
        &mut app,
        json!({"cmd": "jump_cut", "from": 0, "forward": true}),
    );
    assert_eq!(jump["time"], 3_000_000);
    let reply = call(
        &mut app,
        json!({"cmd": "cut_left", "id": title, "at": 1_000_000}),
    );
    assert_eq!(
        find(&reply, reply["selected"].as_str().unwrap())["duration"],
        2_000_000
    );
    let reply = call(&mut app, json!({"cmd": "background", "value": "Blue"}));
    assert_eq!(reply["state"]["background"], "Blue");
    let fonts = call(&mut app, json!({"cmd": "fonts", "dir": dir.join("font")}));
    assert_eq!(fonts["fonts"], json!({}));

    // Ekspor gambar berurutan.
    let exporter = Exporter::default();
    let request = json!({"dir": dir.join("hasil"), "name": "Gambar", "short_side": 270, "fps": 10,
        "kind": "frames", "to": 500_000})
    .to_string();
    let result: Value = serde_json::from_str(&exporter.call(app.snapshot(), &request)).unwrap();
    let zip = std::fs::read(result["path"].as_str().expect("harus ada path")).unwrap();
    assert_eq!(&zip[..2], b"PK");
    assert!(zip.windows(15).any(|w| w == b"frame_00005.jpg"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Butuh program `ffmpeg` untuk membuat video contoh.
#[cfg(feature = "ffmpeg")]
#[test]
fn sound_freeze_and_mp3() {
    let dir = folder("suara");
    let video = dir.join("nada.mp4");
    let tone = dir.join("nada.wav");
    let ffmpeg = |args: &[&str], out: &std::path::Path| {
        let made = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error"])
            .args(args)
            .arg(out)
            .status()
            .unwrap();
        assert!(made.success());
    };
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=320x240:d=2:r=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-pix_fmt",
            "yuv420p",
            "-shortest",
        ],
        &video,
    );
    ffmpeg(
        &["-f", "lavfi", "-i", "sine=frequency=220:duration=1"],
        &tone,
    );
    let mut app = App::default();
    call(&mut app, json!({"cmd": "open", "dir": dir.join("proyek")}));
    let reply = call(
        &mut app,
        json!({"cmd": "import", "path": video, "name": "nada.mp4"}),
    );
    let id = reply["selected"].as_str().unwrap().to_string();
    let reply = call(&mut app, json!({"cmd": "detach_audio", "id": id}));
    let sound = reply["selected"].as_str().unwrap().to_string();
    assert_eq!(find(&reply, &sound)["kind"], "audio");
    assert_eq!(find(&reply, &id)["data"]["ui_volume"], 0);
    let reply = call(
        &mut app,
        json!({"cmd": "import", "path": tone, "name": "nada.wav", "at": 500_000}),
    );
    let music = reply["selected"].as_str().unwrap().to_string();
    assert_eq!(find(&reply, &music)["start"], 500_000);

    let reply = call(
        &mut app,
        json!({"cmd": "freeze", "id": id, "at": 1_000_000}),
    );
    let still = reply["selected"].as_str().unwrap().to_string();
    assert_eq!(find(&reply, &still)["kind"], "image");
    assert_eq!(find(&reply, &still)["start"], 1_000_000);
    assert!(middle(&mut app, 1_500_000)[0] > 200);

    let exporter = Exporter::default();
    let request = json!({"dir": dir.join("hasil"), "name": "Suara", "short_side": 270, "fps": 10, "kind": "audio"}).to_string();
    let result: Value = serde_json::from_str(&exporter.call(app.snapshot(), &request)).unwrap();
    let path = result["path"].as_str().expect("harus ada path");
    assert!(path.ends_with("Suara.mp3"), "{path}");
    assert!(std::fs::metadata(path).unwrap().len() > 1000);
    std::fs::remove_dir_all(dir).unwrap();
}
