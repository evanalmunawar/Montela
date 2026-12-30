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
    editor.document().tracks[0].clips.iter().map(|c| c.start_at / S).collect()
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
    doc.tracks[0].clips[0].extra.insert("ui_fade_out".into(), json!(500_000));
    let mut e = Editor::new(doc);
    e.cut_right("a", S).unwrap();
    assert_eq!(e.document().clip("a").unwrap().extra["ui_fade_out"], 500_000);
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
