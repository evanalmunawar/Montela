//! Entry point binary `uniffi-bindgen` (lihat `[[bin]]` di `Cargo.toml`).
//! Dipakai CI untuk generate binding Kotlin dari `.so` hasil build
//! `cargo-ndk` -- `cargo run --features=uniffi/cli --bin uniffi-bindgen
//! generate --library <path.so> --language kotlin --out-dir <dir>`.

fn main() {
    uniffi::uniffi_bindgen_main()
}
