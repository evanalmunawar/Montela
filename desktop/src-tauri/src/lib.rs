//! Entry point library Tauri -- pola standar `tauri-apps/tauri` (`run()`
//! dipanggil dari `main.rs`, dipisah supaya testable & bisa dipakai juga
//! lewat binding mobile Tauri kalau suatu saat dibutuhkan, walau Montela
//! desktop saat ini cuma menyasar desktop lewat `main.rs`).

mod engine_commands;

use engine_commands::{
    engine_export, engine_free, engine_load_project_json, engine_new, engine_register_raw_rgba, engine_register_source, engine_render_at,
    engine_split_clip, EngineRegistry,
};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Plugin resmi Tauri untuk native save-file dialog -- dipakai
        // `ExportButtonTauri.tsx` (sisi JS) sebelum memanggil
        // `engine_export`, supaya user memilih sendiri lokasi & nama file
        // output (Fase 6). Command `engine_export` SENDIRI tidak membuka
        // dialog apa pun -- hanya menerima `output_path` yang sudah final.
        .plugin(tauri_plugin_dialog::init())
        .manage(EngineRegistry::default())
        .invoke_handler(tauri::generate_handler![
            engine_new,
            engine_load_project_json,
            engine_split_clip,
            engine_register_source,
            engine_register_raw_rgba,
            engine_render_at,
            engine_export,
            engine_free,
        ])
        .run(tauri::generate_context!())
        .expect("error saat menjalankan aplikasi Tauri Montela");
}
