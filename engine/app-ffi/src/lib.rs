//! C ABI untuk `dart:ffi`. Semua pemanggilan aman dari isolate mana pun karena
//! keadaan dikunci `Mutex`; panic ditahan supaya tidak mematikan aplikasi.

mod app;
mod export;
mod input;
mod output;
mod sound;

use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub use app::{App, Command, Rendered};
pub use export::{ExportRequest, Exporter};
pub use sound::{Snapshot, Sound};

/// Suara dikunci terpisah supaya mencampur tidak menahan editing dan render.
#[derive(Default)]
pub struct Handle {
    app: Mutex<App>,
    sound: Sound,
    exporter: Exporter,
    recording: Mutex<Option<input::Recording>>,
}

impl Handle {
    fn app(&self) -> MutexGuard<'_, App> {
        self.app.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[no_mangle]
pub extern "C" fn montela_new() -> *mut Handle {
    Box::into_raw(Box::default())
}

/// # Safety
/// `handle` dari [`montela_new`], `request` teks UTF-8 berakhiran nol.
/// Hasilnya dibebaskan dengan [`montela_free_string`].
#[no_mangle]
pub unsafe extern "C" fn montela_call(
    handle: *const Handle,
    request: *const c_char,
) -> *mut c_char {
    let response = catch_unwind(AssertUnwindSafe(|| {
        let request = CStr::from_ptr(request).to_string_lossy();
        (*handle).app().call(&request)
    }))
    .unwrap_or_else(|_| r#"{"ok":false,"error":"engine panic"}"#.into());
    CString::new(response).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// # Safety
/// `text` hasil [`montela_call`], dibebaskan sekali.
#[no_mangle]
pub unsafe extern "C" fn montela_free_string(text: *mut c_char) {
    if !text.is_null() {
        drop(CString::from_raw(text));
    }
}

/// Render satu frame RGBA; null kalau gagal. Panjangnya `width * height * 4`.
///
/// # Safety
/// `handle` dari [`montela_new`]; `width` dan `height` pointer yang sah.
/// Hasilnya dibebaskan dengan [`montela_free_frame`].
#[no_mangle]
pub unsafe extern "C" fn montela_render(
    handle: *const Handle,
    time_us: i64,
    max_side: u32,
    width: *mut u32,
    height: *mut u32,
) -> *mut u8 {
    let frame = catch_unwind(AssertUnwindSafe(|| {
        (*handle).app().render(time_us, max_side)
    }));
    hand_over(frame, width, height)
}

/// Seperti [`montela_render`] tapi hanya klip `id`, untuk gambar kecil node.
/// `globals` bukan nol = warna dari node global ikut diterapkan.
///
/// # Safety
/// Sama dengan [`montela_render`]; `id` teks UTF-8 berakhiran nol.
#[no_mangle]
pub unsafe extern "C" fn montela_render_clip(
    handle: *const Handle,
    id: *const c_char,
    time_us: i64,
    max_side: u32,
    globals: i32,
    width: *mut u32,
    height: *mut u32,
) -> *mut u8 {
    let frame = catch_unwind(AssertUnwindSafe(|| {
        let id = CStr::from_ptr(id).to_string_lossy();
        (*handle)
            .app()
            .render_clip(&id, time_us, max_side, globals != 0)
    }));
    hand_over(frame, width, height)
}

/// Serahkan hasil render ke pemanggil; null kalau gagal.
unsafe fn hand_over(
    frame: std::thread::Result<Result<Rendered, String>>,
    width: *mut u32,
    height: *mut u32,
) -> *mut u8 {
    let Ok(Ok(frame)) = frame else {
        return std::ptr::null_mut();
    };
    if frame.rgba.len() != frame.width as usize * frame.height as usize * 4 {
        return std::ptr::null_mut();
    }
    *width = frame.width;
    *height = frame.height;
    Box::into_raw(frame.rgba.into_boxed_slice()).cast()
}

/// # Safety
/// `data` hasil [`montela_render`] beserta ukurannya, dibebaskan sekali.
#[no_mangle]
pub unsafe extern "C" fn montela_free_frame(data: *mut u8, width: u32, height: u32) {
    if !data.is_null() {
        let length = width as usize * height as usize * 4;
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
            data, length,
        )));
    }
}

/// Campur lalu putar suara mulai `time_us` (memblokir selama mencampur).
/// 1 = terdengar, 0 = proyek tanpa suara atau dibatalkan, -1 = gagal.
///
/// # Safety
/// `handle` dari [`montela_new`].
#[no_mangle]
pub unsafe extern "C" fn montela_play(handle: *const Handle, time_us: i64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let handle = &*handle;
        let ticket = handle.sound.ticket();
        let snapshot = handle.app().snapshot();
        match snapshot.and_then(|s| handle.sound.play(&s, time_us, ticket)) {
            Ok(playing) => i32::from(playing),
            Err(_) => -1,
        }
    }))
    .unwrap_or(-1)
}

/// # Safety
/// `handle` dari [`montela_new`].
#[no_mangle]
pub unsafe extern "C" fn montela_stop(handle: *const Handle) {
    let _ = catch_unwind(AssertUnwindSafe(|| (*handle).sound.stop()));
}

/// Posisi suara dalam mikrodetik, atau -1 kalau tidak sedang memutar.
///
/// # Safety
/// `handle` dari [`montela_new`].
#[no_mangle]
pub unsafe extern "C" fn montela_position(handle: *const Handle) -> i64 {
    catch_unwind(AssertUnwindSafe(|| (*handle).sound.position_us())).unwrap_or(-1)
}

/// Level meter pada `time_us` dari suara yang sedang diputar, sebagai JSON.
///
/// # Safety
/// `handle` dari [`montela_new`]. Bebaskan hasilnya dengan `montela_free_string`.
#[no_mangle]
pub unsafe extern "C" fn montela_levels(handle: *const Handle, time_us: i64) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        CString::new((*handle).sound.levels_at(time_us))
            .map_or(std::ptr::null_mut(), CString::into_raw)
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Mulai merekam mikrofon ke `path` (WAV). 0 = jalan, -1 = gagal.
///
/// # Safety
/// `handle` dari [`montela_new`], `path` teks UTF-8 berakhiran nol.
#[no_mangle]
pub unsafe extern "C" fn montela_record_start(handle: *const Handle, path: *const c_char) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let path = CStr::from_ptr(path).to_string_lossy();
        let recording = input::Recording::start(std::path::Path::new(path.as_ref()));
        match recording {
            Ok(recording) => {
                let mut slot = (*handle)
                    .recording
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                *slot = Some(recording);
                0
            }
            Err(_) => -1,
        }
    }))
    .unwrap_or(-1)
}

/// Selesaikan rekaman. Mengembalikan panjangnya (mikrodetik) atau -1.
///
/// # Safety
/// `handle` dari [`montela_new`].
#[no_mangle]
pub unsafe extern "C" fn montela_record_stop(handle: *const Handle) -> i64 {
    catch_unwind(AssertUnwindSafe(|| {
        let recording = (*handle)
            .recording
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        recording.and_then(|r| r.finish().ok()).unwrap_or(-1)
    }))
    .unwrap_or(-1)
}

/// Panggil sebelum [`montela_export`] supaya batal dan progress mulai bersih.
///
/// # Safety
/// `handle` dari [`montela_new`].
#[no_mangle]
pub unsafe extern "C" fn montela_export_reset(handle: *const Handle) {
    let _ = catch_unwind(AssertUnwindSafe(|| (*handle).exporter.reset()));
}

/// Ekspor proyek yang terbuka (memblokir sampai selesai). Balasan JSON
/// `{ok, path}`, `{ok, cancelled}`, atau `{ok: false, error}`.
///
/// # Safety
/// `handle` dari [`montela_new`], `request` teks UTF-8 berakhiran nol.
/// Hasilnya dibebaskan dengan [`montela_free_string`].
#[no_mangle]
pub unsafe extern "C" fn montela_export(
    handle: *const Handle,
    request: *const c_char,
) -> *mut c_char {
    let response = catch_unwind(AssertUnwindSafe(|| {
        let handle = &*handle;
        let request = CStr::from_ptr(request).to_string_lossy();
        // Kunci utama dilepas sebelum render, supaya UI tidak tertahan.
        let snapshot = handle.app().snapshot();
        handle.exporter.call(snapshot, &request)
    }))
    .unwrap_or_else(|_| r#"{"ok":false,"error":"engine panic"}"#.into());
    CString::new(response).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// Progress ekspor 0-1000.
///
/// # Safety
/// `handle` dari [`montela_new`].
#[no_mangle]
pub unsafe extern "C" fn montela_export_progress(handle: *const Handle) -> u32 {
    catch_unwind(AssertUnwindSafe(|| (*handle).exporter.progress())).unwrap_or(0)
}

/// # Safety
/// `handle` dari [`montela_new`].
#[no_mangle]
pub unsafe extern "C" fn montela_export_cancel(handle: *const Handle) {
    let _ = catch_unwind(AssertUnwindSafe(|| (*handle).exporter.cancel()));
}
