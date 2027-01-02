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

#[test]
fn null_and_camera() {
    let dir = folder("kamera");
    let mut app = App::default();
    call(
        &mut app,
        json!({"cmd": "create", "root": dir, "name": "K", "width": 1080, "height": 1080}),
    );
    let add = |app: &mut App, data: Value| {
        let reply = call(app, json!({"cmd": "add_layer", "at": 0, "data": data}));
        reply["selected"].as_str().unwrap().to_string()
    };
    let square = add(
        &mut app,
        json!({"shape": {"path": "M 0 0 L 100 0 L 100 100 L 0 100 Z", "size": 0.5,
            "stretch": 1.0, "fill": [255, 0, 0, 255]}}),
    );
    let anchor = add(&mut app, json!({"rig": "Null"}));
    let other = add(&mut app, json!({"rig": "Null"}));
    // Frame preview 270 px; persegi mengisi 67..202.
    let red = |app: &mut App, x: u32| {
        let frame = app.render(100_000, 270).unwrap();
        let at = ((frame.height / 2 * frame.width + x) * 4) as usize;
        frame.rgba[at] > 200
    };
    let pose = |app: &mut App, id: &str, x: f64, scale: f64, y: f64| {
        call(
            app,
            json!({"cmd": "set_pose", "id": id, "at": 100_000, "x": x, "y": y,
                "scale": scale, "rotation": 0.0, "opacity": 1.0, "now": 0}),
        )
    };

    // Menautkan tidak membuat klip melompat.
    let link = json!({"cmd": "parent", "ids": [square], "parent": anchor, "at": 100_000});
    let reply = call(&mut app, link.clone());
    assert_eq!(find(&reply, &square)["data"]["parent"], anchor.as_str());
    assert!(red(&mut app, 135) && !red(&mut app, 230));

    // Null digeser 400 px (100 px di preview): pengikut ikut.
    pose(&mut app, &anchor, 400.0, 1.0, 0.0);
    assert!(!red(&mut app, 135) && red(&mut app, 230));
    let world = call(
        &mut app,
        json!({"cmd": "pose_at", "id": square, "at": 100_000}),
    );
    let x = world["pose"]["x"].as_f64().unwrap();
    assert!((world["pose"]["world"]["x"].as_f64().unwrap() - x - 400.0).abs() < 1e-6);

    // Melepas tautan: klip tetap di tempatnya.
    let reply = call(
        &mut app,
        json!({"cmd": "parent", "ids": [square], "at": 100_000}),
    );
    assert!(find(&reply, &square)["data"]["parent"].is_null());
    assert!(!red(&mut app, 135) && red(&mut app, 230));

    // Tautan melingkar ditolak.
    call(
        &mut app,
        json!({"cmd": "parent", "ids": [anchor], "parent": other, "at": 0}),
    );
    let reply =
        app.call(&json!({"cmd": "parent", "ids": [other], "parent": anchor, "at": 0}).to_string());
    assert!(reply.contains("melingkar"), "{reply}");

    // Kamera zoom 2x di tengah: persegi memenuhi layar; klip terkunci tidak ikut.
    call(&mut app, json!({"cmd": "parent", "ids": [square], "at": 0}));
    pose(&mut app, &square, 0.0, 1.0, 0.0);
    let camera = add(&mut app, json!({"rig": "Camera"}));
    assert!(!red(&mut app, 20));
    pose(&mut app, &camera, -540.0, 2.0, -540.0);
    assert!(red(&mut app, 20));
    call(
        &mut app,
        json!({"cmd": "patch", "ids": [square], "set": {"ignore_camera": true}}),
    );
    assert!(!red(&mut app, 20) && red(&mut app, 135));
}

#[test]
fn grading_nodes() {
    let dir = folder("grading");
    let mut app = App::default();
    call(
        &mut app,
        json!({"cmd": "create", "root": dir, "name": "G", "width": 1080, "height": 1080}),
    );
    let shape = json!({"shape": {"path": "M 0 0 L 100 0 L 100 100 L 0 100 Z", "size": 0.5,
        "stretch": 1.0, "fill": [255, 0, 0, 255]}});
    let reply = call(
        &mut app,
        json!({"cmd": "add_layer", "at": 0, "data": shape}),
    );
    let square = reply["selected"].as_str().unwrap().to_string();

    // Saturasi turun dari 0 ke -1 selama 1 detik: warna berpindah mulus.
    let saturation = json!({"value": 0.0, "keys": [
        {"at": 0, "value": 0.0, "curve": "LINEAR"}, {"at": 1_000_000, "value": -1.0, "curve": "LINEAR"}]});
    let grade = json!({"output": "n1", "nodes": [{"id": "n1", "type": "x", "kind": "correct",
        "x": 1.0, "y": 2.0, "inputs": ["input"], "off": null, "p": {"saturation": saturation}}]});
    let reply = call(
        &mut app,
        json!({"cmd": "patch", "ids": [square], "set": {"ui_grade": grade}}),
    );
    assert!(find(&reply, &square)["data"]["ui_grade"].is_object());
    assert_eq!(middle(&mut app, 0), [255, 0, 0]);
    let half = middle(&mut app, 500_000);
    assert!(half[0] < 200 && half[1] > 10, "{half:?}");
    let [r, g, b] = middle(&mut app, 1_000_000);
    assert!(r == g && g == b, "{r} {g} {b}");

    let reply = call(
        &mut app,
        json!({"cmd": "patch", "ids": [square], "set": {"ui_grade": null}}),
    );
    assert!(find(&reply, &square)["data"]["grade"].is_null());
    assert_eq!(middle(&mut app, 1_000_000), [255, 0, 0]);
}

#[test]
fn global_node() {
    let dir = folder("global");
    let mut app = App::default();
    call(
        &mut app,
        json!({"cmd": "create", "root": dir, "name": "N", "width": 1080, "height": 1080}),
    );
    let shape = |color: [u8; 3]| {
        json!({"shape": {"path": "M 0 0 L 100 0 L 100 100 L 0 100 Z", "size": 0.5,
            "stretch": 1.0, "fill": [color[0], color[1], color[2], 255]}})
    };
    let add = |app: &mut App, at: i64, color| {
        let reply = call(
            app,
            json!({"cmd": "add_layer", "at": at, "data": shape(color)}),
        );
        reply["selected"].as_str().unwrap().to_string()
    };
    let red = add(&mut app, 0, [255, 0, 0]);
    let blue = add(&mut app, 10_000_000, [0, 0, 255]);

    // Satu node hitam-putih untuk dua klip; di klip kedua datangnya bertahap.
    let graph = json!({"nodes": [{"id": "g1", "kind": "correct", "x": 1.0, "y": 2.0,
        "p": {"saturation": {"value": -1.0, "keys": []}}}]});
    let reply = call(&mut app, json!({"cmd": "graph", "graph": graph}));
    assert_eq!(reply["state"]["graph"]["nodes"][0]["id"], "g1");
    assert_eq!(middle(&mut app, 0), [255, 0, 0], "belum tersambung");
    let link =
        |from: i64, full: i64| json!({"ui_links": [{"node": "g1", "from": from, "full": full}]});
    call(
        &mut app,
        json!({"cmd": "patch", "ids": [red], "set": link(0, 0)}),
    );
    call(
        &mut app,
        json!({"cmd": "patch", "ids": [blue], "set": link(500_000, 1_500_000)}),
    );
    let [r, g, b] = middle(&mut app, 0);
    assert!(r == g && g == b, "{r} {g} {b}");
    assert_eq!(middle(&mut app, 10_200_000), [0, 0, 255]);
    let half = middle(&mut app, 11_000_000);
    assert!(
        half[0] > 0 && half[2] < 255 && half[2] > half[0],
        "{half:?}"
    );
    let [r, g, b] = middle(&mut app, 11_600_000);
    assert!(r == g && g == b, "{r} {g} {b}");

    // Gambar kecil dan mode edit sendirian tidak memakai warna global kalau diminta.
    let thumb = app.render_clip(&red, 0, 96, false).unwrap();
    assert!(thumb.rgba.chunks(4).any(|p| p[..3] == [255, 0, 0]));
    call(&mut app, json!({"cmd": "solo", "id": red}));
    assert_eq!(middle(&mut app, 0), [255, 0, 0]);
    call(&mut app, json!({"cmd": "solo"}));
    assert_ne!(middle(&mut app, 0), [255, 0, 0]);

    // Dibuka ulang: hasil bake lama tidak menumpuk, dan hapus graf mengembalikan warna.
    let mut again = App::default();
    let folder = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap();
    call(&mut again, json!({"cmd": "open", "dir": folder.path()}));
    let [r, g, b] = middle(&mut again, 0);
    assert!(r == g && g == b, "{r} {g} {b}");
    call(&mut again, json!({"cmd": "graph"}));
    assert_eq!(middle(&mut again, 0), [255, 0, 0]);
    call(&mut again, json!({"cmd": "undo"}));
    let [r, g, b] = middle(&mut again, 0);
    assert!(r == g && g == b, "undo {r} {g} {b}");
}

#[test]
fn mixer_settings() {
    let dir = folder("mixer");
    let mut app = App::default();
    call(
        &mut app,
        json!({"cmd": "create", "root": dir, "name": "M", "width": 1080, "height": 1080}),
    );
    let shape = json!({"shape": {"path": "M 0 0 L 100 0 L 100 100 L 0 100 Z", "size": 0.5,
        "stretch": 1.0, "fill": [255, 0, 0, 255]}});
    let reply = call(
        &mut app,
        json!({"cmd": "add_layer", "at": 0, "data": shape}),
    );
    let row = reply["state"]["tracks"][0]["id"].clone();

    let fader = json!({"value": 1.0, "keys": [
        {"at": 0, "value": 0.0, "curve": "LINEAR"},
        {"at": 1_000_000, "value": 1.5, "curve": "LINEAR"}]});
    let reply = call(
        &mut app,
        json!({"cmd": "mix", "track": row, "set": {"gain": fader, "bass": 3.0, "muted": true}}),
    );
    let track = &reply["state"]["tracks"][0];
    assert_eq!(track["mix"]["bass"], 3.0);
    assert_eq!(track["muted"], true);
    let reply = call(&mut app, json!({"cmd": "mix", "set": {"level": 0.5}}));
    assert_eq!(reply["state"]["master"]["level"], 0.5);
    // Engine harus tetap bisa membaca proyeknya.
    assert_eq!(middle(&mut app, 0), [255, 0, 0]);

    let reply = call(&mut app, json!({"cmd": "undo"}));
    assert_eq!(reply["state"]["master"], Value::Null);
    let reply = call(&mut app, json!({"cmd": "undo"}));
    assert_eq!(reply["state"]["tracks"][0]["mix"], Value::Null);
    assert_eq!(reply["state"]["tracks"][0]["muted"], Value::Null);
    let reply = call(&mut app, json!({"cmd": "redo"}));
    assert_eq!(reply["state"]["tracks"][0]["mix"]["gain"]["value"], 1.0);

    // Tersimpan di proyek.
    let dir = call(&mut app, json!({"cmd": "state"}));
    assert_eq!(dir["state"]["tracks"][0]["muted"], true);
}
