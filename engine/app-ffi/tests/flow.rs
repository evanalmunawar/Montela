//! Alur yang dipakai UI: buka, impor, belah, render, buka lagi.

use montela_app::App;
#[cfg(feature = "ffmpeg")]
use montela_app::{Exporter, Sound};
use serde_json::{json, Value};

fn call(app: &mut App, request: Value) -> Value {
    let reply: Value = serde_json::from_str(&app.call(&request.to_string())).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    reply
}

fn flow(media: &std::path::Path, dir: &std::path::Path) {
    let mut app = App::default();
    call(&mut app, json!({"cmd": "open", "dir": dir}));
    let name = media.file_name().unwrap().to_string_lossy();
    let reply = call(
        &mut app,
        json!({"cmd": "import", "path": media, "name": name}),
    );
    let id = reply["selected"].as_str().unwrap().to_string();
    assert!(reply["state"]["duration"].as_i64().unwrap() > 1_000_000);

    let frame = app.render(500_000, 360).unwrap();
    assert_eq!(frame.width, 360);
    assert_eq!(frame.rgba.len(), (frame.width * frame.height * 4) as usize);
    let middle = ((frame.height / 2 * frame.width + frame.width / 2) * 4) as usize;
    assert!(frame.rgba[middle] > 200, "media harus tampil di tengah");

    let reply = call(&mut app, json!({"cmd": "split", "id": id, "at": 500_000}));
    assert_eq!(
        reply["state"]["tracks"][0]["clips"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let mut again = App::default();
    let reply = call(&mut again, json!({"cmd": "open", "dir": dir}));
    assert_eq!(
        reply["state"]["tracks"][0]["clips"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    again.render(800_000, 360).unwrap();
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("montela-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn image_project() {
    let dir = folder("image");
    let file = dir.join("merah.png");
    image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 0, 0, 255]))
        .save(&file)
        .unwrap();
    flow(&file, &dir.join("proyek"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn project_list() {
    let root = folder("daftar");
    let mut app = App::default();
    let reply = call(
        &mut app,
        json!({"cmd": "create", "root": root, "name": "Satu", "width": 1920, "height": 1080}),
    );
    assert_eq!(reply["state"]["width"], 1920);
    let listed = call(&mut app, json!({"cmd": "list", "root": root}));
    let id = listed["projects"][0]["id"].as_str().unwrap().to_string();
    let renamed = call(
        &mut app,
        json!({"cmd": "rename", "root": root, "id": id, "name": "Dua"}),
    );
    assert_eq!(renamed["projects"][0]["name"], "Dua");

    // Id yang keluar dari folder proyek ditolak.
    let bad = app.call(
        &json!({"cmd": "remove", "root": root.join("x"), "id": format!("../{id}")}).to_string(),
    );
    assert!(bad.contains("tidak ditemukan"), "{bad}");

    let removed = call(&mut app, json!({"cmd": "remove", "root": root, "id": id}));
    assert_eq!(removed["projects"], json!([]));
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(feature = "ffmpeg")]
#[test]
fn mix_has_sound_from_video() {
    let dir = folder("suara");
    let file = dir.join("nada.mp4");
    let made = std::process::Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=320x240:d=2:r=30",
        ])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-pix_fmt",
            "yuv420p",
            "-shortest",
        ])
        .arg(&file)
        .status()
        .unwrap();
    assert!(made.success());
    let mut app = App::default();
    call(&mut app, json!({"cmd": "open", "dir": dir.join("proyek")}));
    call(
        &mut app,
        json!({"cmd": "import", "path": file, "name": "nada.mp4"}),
    );
    let sound = Sound::default();
    let mix = sound
        .mix(&app.snapshot().unwrap())
        .expect("harus ada suara");
    assert!(mix.len() > 48_000, "{}", mix.len());
    assert!(mix.iter().any(|s| s.abs() > 0.05));
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "ffmpeg")]
#[test]
fn export_and_cancel() {
    let dir = folder("ekspor");
    let file = dir.join("merah.png");
    image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 0, 0, 255]))
        .save(&file)
        .unwrap();
    let mut app = App::default();
    call(&mut app, json!({"cmd": "open", "dir": dir.join("proyek")}));
    call(
        &mut app,
        json!({"cmd": "import", "path": file, "name": "merah.png"}),
    );
    let exporter = Exporter::default();
    let request =
        json!({"dir": dir.join("hasil"), "name": "Uji: 1/2", "short_side": 270, "fps": 10})
            .to_string();
    let run =
        || -> Value { serde_json::from_str(&exporter.call(app.snapshot(), &request)).unwrap() };

    let first = run();
    let path = std::path::PathBuf::from(first["path"].as_str().expect("harus ada path"));
    assert_eq!(path.file_name().unwrap(), "Uji_ 1_2.mp4");
    assert!(std::fs::metadata(&path).unwrap().len() > 1000);
    assert_eq!(exporter.progress(), 1000);
    // Tidak menimpa hasil sebelumnya.
    assert!(run()["path"]
        .as_str()
        .unwrap()
        .ends_with("Uji_ 1_2 (2).mp4"));

    exporter.cancel();
    assert_eq!(run()["cancelled"], true);
    assert_eq!(
        std::fs::read_dir(dir.join("hasil")).unwrap().count(),
        2,
        "file setengah jadi harus dibuang"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// Butuh program `ffmpeg` untuk membuat video contoh.
#[cfg(feature = "ffmpeg")]
#[test]
fn video_project() {
    let dir = folder("video");
    let file = dir.join("merah.mp4");
    let made = std::process::Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=320x240:d=2:r=30",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&file)
        .status()
        .unwrap();
    assert!(made.success());
    flow(&file, &dir.join("proyek"));
    std::fs::remove_dir_all(dir).unwrap();
}
