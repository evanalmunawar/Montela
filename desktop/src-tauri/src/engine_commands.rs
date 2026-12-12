//! `#[tauri::command]` yang mengekspos engine ke webview lewat IPC Tauri --
//! padanan native untuk desktop dari `wasm_api.rs` (web) dan `mobile/rust`
//! (Android uniffi). Lihat `docs/desktop-architecture.md` untuk rasional
//! "native Rust via Tauri command, bukan reuse WASM di webview".
//!
//! Beda arsitektur dari `mobile/rust::MontelaEngine` (satu `#[uniffi::Object]`
//! yang mengelola idenity-nya sendiri lewat referensi Kotlin): Tauri command
//! adalah fungsi BEBAS, tidak terikat objek -- jadi tiap sesi editing
//! (`EngineSession`) disimpan di sebuah REGISTRY bersama (`State<EngineRegistry>`),
//! dirujuk dari sisi JS (`engineClientTauri.ts`) lewat `handle: u32` yang
//! dikembalikan `engine_new`. Pola ini (registry + handle) lazim untuk
//! binding command-based yang tidak punya referensi objek lintas-boundary
//! asli -- mirip pola file descriptor OS.
//!
//! Semua command sinkron secara internal (tidak ada `.await` di dalam body),
//! TAPI tetap `async fn` di signature-nya -- Tauri menjalankan command async
//! di thread pool terpisah dari thread UI webview, supaya render/encode yang
//! berat (`engine_render_at`) tidak memblok event loop aplikasi.
//!
//! `engine_render_at` mengembalikan `tauri::ipc::Response` (bytes mentah),
//! BUKAN `Vec<u8>` biasa -- serde akan men-serialize `Vec<u8>` jadi JSON
//! array of numbers kalau dikembalikan langsung dari command (verbose/lambat
//! untuk frame RGBA yang bisa beberapa MB, mis. 1920x1080x4 ~ 8MB). Command
//! lain (`engine_register_source`/`engine_register_raw_rgba`) MASIH menerima
//! bytes sebagai `Vec<u8>` biasa di parameter (arah sebaliknya, request bukan
//! response) -- serde di arah ini juga tidak optimal untuk file besar, tapi
//! dibiarkan dulu sampai terbukti jadi bottleneck nyata (prinsip yang sama
//! dipakai untuk keputusan ABI armeabi-v7a di Android: tunggu data nyata).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use montela_engine_core::compositor::Compositor;
use montela_engine_core::media::{Dimensions, SourceRegistry};
use montela_engine_core::timeline::Project;
use tauri::ipc::Response;
use tauri::State;

struct EngineSession {
    project: Project,
    registry: SourceRegistry,
    output_size: Dimensions,
}

/// Registry semua sesi engine yang sedang aktif, dikelola Tauri sebagai
/// managed state (`app.manage(EngineRegistry::default())` di `lib.rs`).
/// `next_handle` memastikan tiap `engine_new` dapat id unik walau sesi lama
/// sudah dihapus (`engine_free`) -- tidak reuse id bekas, menghindari
/// kebingungan kalau sisi JS masih pegang handle basi karena bug.
#[derive(Default)]
pub struct EngineRegistry {
    sessions: Mutex<HashMap<u32, EngineSession>>,
    next_handle: AtomicU32,
}

/// Error diserialize jadi `String` biasa di boundary IPC (paling sederhana,
/// konsisten dengan `wasm_api.rs` yang juga `Result<T, String>` -- BEDA dari
/// `mobile/rust` yang pakai enum error bertipe karena uniffi mendukungnya
/// secara native; Tauri command BISA pakai error bertipe juga, tapi tidak
/// perlu untuk cakupan saat ini, lihat catatan `message`/`detail` di
/// `mobile/rust/src/lib.rs` kalau nanti ditambah).
type CmdResult<T> = Result<T, String>;

#[tauri::command]
pub async fn engine_new(registry: State<'_, EngineRegistry>, name: String, output_width: u32, output_height: u32) -> CmdResult<u32> {
    let output_size = Dimensions {
        width: output_width,
        height: output_height,
    };
    let session = EngineSession {
        project: Project::new(&name),
        registry: SourceRegistry::new(output_size),
        output_size,
    };

    let handle = registry.next_handle.fetch_add(1, Ordering::SeqCst);
    registry.sessions.lock().unwrap().insert(handle, session);
    Ok(handle)
}

#[tauri::command]
pub async fn engine_load_project_json(registry: State<'_, EngineRegistry>, handle: u32, project_json: String) -> CmdResult<()> {
    let mut project: Project = serde_json::from_str(&project_json).map_err(|e| format!("JSON project tidak valid: {e}"))?;
    project.rebuild_index();

    let mut sessions = registry.sessions.lock().unwrap();
    let session = session_mut(&mut sessions, handle)?;
    session.project = project;
    Ok(())
}

/// Potong clip, lihat `wasm_api.rs::split_clip`/`timeline.rs::Project::split_clip`
/// untuk aturan lengkapnya (SATU implementasi di Rust, tidak diduplikasi).
/// Murni manipulasi metadata timeline -- tidak menyentuh `registry`/
/// `output_size` milik sesi ini sama sekali.
#[tauri::command]
pub async fn engine_split_clip(
    registry: State<'_, EngineRegistry>,
    handle: u32,
    track_id: String,
    clip_id: String,
    split_at_absolute_us: i64,
    new_right_clip_id: String,
) -> CmdResult<String> {
    let mut sessions = registry.sessions.lock().unwrap();
    let session = session_mut(&mut sessions, handle)?;
    session
        .project
        .split_clip(&track_id, &clip_id, split_at_absolute_us, &new_right_clip_id)
        .map_err(|e| format!("{e:?}"))?;
    serde_json::to_string(&session.project).map_err(|e| format!("gagal serialize project: {e}"))
}

#[tauri::command]
pub async fn engine_register_source(
    registry: State<'_, EngineRegistry>,
    handle: u32,
    source_id: String,
    extension: String,
    bytes: Vec<u8>,
) -> CmdResult<()> {
    let mut sessions = registry.sessions.lock().unwrap();
    let session = session_mut(&mut sessions, handle)?;
    session.registry.register_bytes(&source_id, &extension, bytes);
    Ok(())
}

#[tauri::command]
pub async fn engine_register_raw_rgba(
    registry: State<'_, EngineRegistry>,
    handle: u32,
    source_id: String,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
) -> CmdResult<()> {
    let mut sessions = registry.sessions.lock().unwrap();
    let session = session_mut(&mut sessions, handle)?;
    session.registry.register_raw_rgba(&source_id, width, height, rgba);
    Ok(())
}

/// Render satu frame; lihat catatan modul di atas soal kenapa return type-nya
/// `Response` (bytes mentah lewat `InvokeResponseBody::Raw`), bukan `Vec<u8>`.
#[tauri::command]
pub async fn engine_render_at(registry: State<'_, EngineRegistry>, handle: u32, position_us: i64) -> CmdResult<Response> {
    let mut sessions = registry.sessions.lock().unwrap();
    let session = session_mut(&mut sessions, handle)?;

    let compositor = Compositor::new(session.output_size);
    let frame = compositor
        .render_at(&session.project, position_us, &mut session.registry)
        .map_err(|e| format!("render gagal: {e:?}"))?;

    Ok(Response::new(frame.rgba))
}

/// Buang sesi dari registry -- WAJIB dipanggil sisi JS lewat
/// `EngineClient.free()` setelah selesai pakai, supaya tidak bocor memori di
/// proses backend (berbeda dari WASM: WASM linear memory ikut dibuang
/// otomatis saat `Engine` JS di-garbage-collect lewat `.free()` eksplisit
/// yang sama, tapi di sini sesi hidup selamanya di registry kalau tidak
/// dihapus manual -- registry adalah `HashMap` biasa, bukan sesuatu yang
/// auto-expire).
#[tauri::command]
pub async fn engine_free(registry: State<'_, EngineRegistry>, handle: u32) -> CmdResult<()> {
    registry.sessions.lock().unwrap().remove(&handle);
    Ok(())
}

fn session_mut(sessions: &mut HashMap<u32, EngineSession>, handle: u32) -> CmdResult<&mut EngineSession> {
    sessions.get_mut(&handle).ok_or_else(|| format!("handle engine tidak ditemukan: {handle} (sudah di-free, atau belum pernah dibuat)"))
}
