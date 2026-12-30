use serde_json::json;

use crate::*;

const S: i64 = 1_000_000;

/// Tiga klip video 2 detik: a-b menempel, c berjarak 1 detik.
fn editor() -> Editor {
    let clip = |id: &str, start: i64| json!({"id": id, "source_id": "s", "start_at": start * S, "duration": 2 * S});
    let doc = json!({
        "name": "uji", "background": "Black",
        "tracks": [{"id": "v", "kind": "Video", "clips": [clip("a", 0), clip("b", 2), clip("c", 5)]}]
    });
    Editor::new(Document::from_json(&doc.to_string()).unwrap())
}

fn starts(editor: &Editor) -> Vec<i64> {
    editor.document().tracks[0]
        .clips
        .iter()
        .map(|c| c.start_at / S)
        .collect()
}

#[test]
fn delete_closes_only_touching_clips() {
    let mut e = editor();
    e.delete(&["a"]);
    assert_eq!(starts(&e), [0, 5]);
}

#[test]
fn split_resets_fades_shifts_keys_and_undoes() {
    let mut doc = editor().document().clone();
    let extra = &mut doc.tracks[0].clips[0].extra;
    extra.insert("ui_fade_in".into(), json!(500_000));
    extra.insert("ui_fade_out".into(), json!(500_000));
    extra.insert("ui_keys".into(), json!([{"at": 1_500_000}]));
    let mut e = Editor::new(doc.clone());
    let right = e.split("a", S).unwrap();
    let right = e.document().clip(&right).unwrap().clone();
    assert_eq!((right.start_at, right.duration, right.source_in), (S, S, S));
    assert_eq!(right.extra["ui_keys"][0]["at"], 500_000);
    assert_eq!(right.extra["ui_fade_in"], 0);
    assert_eq!(e.document().clip("a").unwrap().extra["ui_fade_out"], 0);
    assert!(e.undo());
    assert_eq!(e.document(), &doc);
    assert!(e.redo());
    assert_eq!(e.document().tracks[0].clips.len(), 4);
}

#[test]
fn cut_left_ripples() {
    let mut e = editor();
    e.cut_left("a", S).unwrap();
    assert_eq!(starts(&e), [0, 1, 5]);
    assert!(e.split("b", 0).is_none());

    // Memotong ujung tidak menghilangkan fade keluar.
    let mut doc = editor().document().clone();
    doc.tracks[0].clips[0]
        .extra
        .insert("ui_fade_out".into(), json!(500_000));
    let mut e = Editor::new(doc);
    e.cut_right("a", S).unwrap();
    assert_eq!(
        e.document().clip("a").unwrap().extra["ui_fade_out"],
        500_000
    );
}

#[test]
fn move_never_overlaps_and_drag_is_one_step() {
    let mut e = editor();
    e.move_clip("c", 3 * S, 0, 0, 0);
    assert_eq!(starts(&e), [0, 2, 4]);
    e.move_clip("c", 9 * S, 0, 0, 100);
    assert!(e.undo());
    assert_eq!(starts(&e), [0, 2, 5]);
    assert!(!e.can_undo());
}

#[test]
fn move_snaps_to_edge() {
    let mut e = editor();
    assert_eq!(e.move_clip("c", 4 * S + 50_000, 0, 100_000, 0), Some(4 * S));
    assert_eq!(starts(&e), [0, 2, 4]);
}

#[test]
fn trim_left_stops_at_source_start() {
    let mut e = editor();
    e.delete(&["a", "b"]);
    e.trim("c", true, 0, false, 0, 0, 0);
    assert_eq!(e.document().clip("c").unwrap().start_at, 5 * S);
    e.trim("c", true, 0, true, 0, 0, 1000);
    assert_eq!(e.document().clip("c").unwrap().start_at, 0);
}

#[test]
fn slower_speed_pushes_neighbours() {
    let mut e = editor();
    e.set_speed("a", 0.5);
    // b ikut mundur karena menempel; c hanya tergeser karena tertimpa.
    assert_eq!(starts(&e), [0, 4, 6]);
}

#[test]
fn move_to_row_and_back() {
    let mut e = editor();
    e.move_to_row("b", -1);
    assert_eq!(e.document().tracks.len(), 2);
    assert_eq!(e.document().tracks[1].clips[0].id, "b");
    e.move_to_row("b", 1);
    assert_eq!(e.document().tracks.len(), 1);
}

#[test]
fn paste_uses_new_row_when_busy() {
    let mut e = editor();
    let rows = e.copy(&["a"]);
    assert_eq!(e.paste(&rows, 0, false).len(), 1);
    assert_eq!(e.document().tracks.len(), 2);
    e.paste(&rows, 10 * S, false);
    assert_eq!(e.document().tracks.len(), 2);
}

#[test]
fn unknown_fields_survive_round_trip() {
    let doc = editor().document().clone();
    let again = Document::from_json(&doc.to_json()).unwrap();
    assert_eq!(doc, again);
    assert_eq!(again.extra["background"], "Black");
}

#[test]
fn engine_loads_baked_project() {
    let param = |value: f64| json!({"value": value, "keys": []});
    let marked = json!({"value": 0, "keys": [{"at": 0, "value": 0, "curve": "BOUNCE"}, {"at": S, "value": 8, "curve": "LINEAR"}]});
    let color = json!({"pos": param(0.0), "r": param(255.0), "g": param(0.0), "b": param(0.0), "a": param(255.0)});
    let doc = json!({"name": "uji", "background": "Black", "tracks": [
        {"id": "v", "kind": "Video", "name": "Video", "clips": [{
            "id": "a", "source_id": "s", "start_at": 0, "duration": 2 * S,
            "ui_x": 10.0, "ui_scale": 0.5, "ui_anim_in": {"type": "POP", "duration": S},
            "ui_keys": [{"at": 0, "x": 0, "y": 0, "scale": 1, "rotation": 0, "opacity": 1, "curve": "ELASTIC"},
                        {"at": S, "x": 90, "y": 0, "scale": 1, "rotation": 0, "opacity": 1, "curve": "SMOOTH"}],
            "ui_volume": 0.5, "ui_fade_in": 500_000,
            "ui_style": {"borders": [{"position": "Outside", "color": -1, "width": marked}]},
            "ui_fill": {"kind": "Linear", "stops": [color], "angle": param(0.0), "opacity": param(1.0)}
        }]},
        {"id": "t", "kind": "Text", "name": "Teks", "clips": [{
            "id": "b", "source_id": "text:b", "start_at": 0, "duration": 2 * S,
            "ui_text_anim": {"type": "TYPEWRITER", "duration": S, "keys": []},
            "text": {"content": "halo", "font_size": 40.0, "color": [255, 255, 255, 255], "align": "Center", "bold": true, "italic": false}
        }]}
    ]});
    let mut e = Editor::new(Document::from_json(&doc.to_string()).unwrap());
    let engine = |e: &Editor| {
        let text = e
            .document()
            .to_engine_json((1080.0, 1920.0), |_| (1280.0, 720.0), true);
        let project: montela_engine_core::timeline::Project =
            serde_json::from_str(&text).expect("engine harus bisa membaca");
        drop(project);
        serde_json::from_str::<serde_json::Value>(&text).unwrap()
    };
    let json = engine(&e);
    let clip = &json["tracks"][0]["clips"][0];
    assert_eq!(clip["volume"]["keyframes"][1]["value"], 0.5);
    assert_eq!(
        clip["style"]["borders"][0]["color"],
        json!([255, 255, 255, 255])
    );
    assert!(
        clip["transform"]["position_x"]["keyframes"]
            .as_array()
            .unwrap()
            .len()
            > 10
    );
    assert_eq!(
        json["tracks"][1]["clips"][0]["text"]["reveal"]["kind"],
        "Typewriter"
    );
    assert_eq!(json["tracks"].as_array().unwrap().len(), 3);

    // Potongan kanan: penanda digeser, teks tampil penuh, hasil tetap sah.
    let right = e.split("a", S / 2).unwrap();
    let right = e.document().clip(&right).unwrap();
    assert_eq!(
        right.extra["ui_style"]["borders"][0]["width"]["keys"][1]["at"],
        S / 2
    );
    let right = e.split("b", S / 2).unwrap();
    assert!(!e
        .document()
        .clip(&right)
        .unwrap()
        .extra
        .contains_key("ui_text_anim"));
    engine(&e);
}

#[test]
fn pose_keys_toggle() {
    let mut e = editor();
    e.toggle_key("a", 0);
    let pose = Pose {
        x: 100.0,
        ..pose_at(e.document().clip("a").unwrap(), S)
    };
    e.set_pose("a", S, pose, 0);
    assert_eq!(pose_at(e.document().clip("a").unwrap(), S).x, 100.0);
    assert_eq!(pose_at(e.document().clip("a").unwrap(), S / 2).x, 50.0);
    e.toggle_key("a", 0);
    e.toggle_key("a", S);
    assert_eq!(pose_at(e.document().clip("a").unwrap(), 0).x, 100.0);
}
