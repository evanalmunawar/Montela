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

# Build untuk target WASM (butuh wasm-pack, lihat docs/architecture.md)
wasm-pack build engine-core --target web
```

Catatan arsitektur dan keputusan teknis lebih detail ada di `/docs`.
