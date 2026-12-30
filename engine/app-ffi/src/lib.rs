//! C ABI untuk `dart:ffi`. Semua pemanggilan aman dari isolate mana pun karena
//! keadaan dikunci `Mutex`; panic ditahan supaya tidak mematikan aplikasi.

mod app;

use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, PoisonError};

pub use app::{App, Command, Rendered};

pub struct Handle(Mutex<App>);

#[no_mangle]
pub extern "C" fn montela_new() -> *mut Handle {
    Box::into_raw(Box::new(Handle(Mutex::new(App::default()))))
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
        (*handle)
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .call(&request)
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
        (*handle)
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .render(time_us, max_side)
    }));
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
