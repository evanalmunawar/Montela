# Montela

Video editor profesional, gratis, dibangun dari nol — engine custom sendiri, bukan tiruan dari aplikasi lain.

## Struktur repo

| Folder | Isi | Status |
|---|---|---|
| `engine/` | Core engine video (Rust) — timeline, compositing, rendering | ✅ Fitur inti selesai (image/vector/video, audio, text, mask, transform, speed ramp, transisi, efek — semua keyframeable) |
| `web/` | Aplikasi web (React + Vite) | ✅ MVP lengkap — timeline multi-track, preview, export |
| `mobile/` | Aplikasi Android | ⏳ Belum dimulai |
| `desktop/` | Aplikasi desktop | ⏳ Belum dimulai |
| `docs/` | Dokumentasi arsitektur, roadmap, dan catatan keputusan | 📖 |

Lihat [`docs/roadmap.md`](docs/roadmap.md) untuk detail fitur yang sudah selesai per fase.

## Development

**Web:**
```bash
cd web
npm install
npm run dev
```

**Engine:**
```bash
cd engine
cargo build
cargo test
```

## Dokumentasi lebih lanjut

- [`docs/architecture.md`](docs/architecture.md) — gambaran arsitektur & prinsip teknis
- [`docs/roadmap.md`](docs/roadmap.md) — rencana & progress pengembangan
- [`docs/decisions.md`](docs/decisions.md) — catatan keputusan teknis

## Lisensi

Apache License 2.0 — lihat [`LICENSE`](LICENSE).
