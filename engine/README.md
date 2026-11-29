# Montela Engine

Engine video core, ditulis di Rust, dirancang untuk dipakai ulang di web (WASM), desktop, dan mobile.

## Struktur

- `engine-core/` — crate utama: timeline model, compositing, rendering

## Development

```bash
# Build native (untuk test/dev cepat)
cargo build

# Jalankan test
cargo test

# Build untuk target WASM (butuh rustup target add wasm32-unknown-unknown + wasm-pack)
wasm-pack build engine-core --target web
```

Catatan arsitektur dan keputusan teknis lebih detail ada di `/docs`.

## Build WASM

CI (`engine-wasm` job) selalu memvalidasi bahwa `engine-core` bisa dikompilasi ke `wasm32-unknown-unknown` setiap push. Untuk build lokal, pastikan target wasm32 sudah terinstall:

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-pack   # sekali saja
wasm-pack build engine-core --target web
```
