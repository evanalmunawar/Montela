//! Alur yang dipakai UI: buka, impor, belah, render, buka lagi.

use montela_app::App;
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
