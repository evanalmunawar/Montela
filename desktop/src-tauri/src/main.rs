// Mencegah console window tambahan muncul di Windows rilis, lihat
// https://tauri.app -- pola boilerplate standar generator Tauri.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    montela_desktop::run();
}
