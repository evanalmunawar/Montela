# Montela

Video editor profesional, gratis, dibangun dari nol — engine custom sendiri, bukan tiruan dari aplikasi lain.

## Struktur repo

| Folder | Isi | Status |
|---|---|---|
| `engine/` | Core engine video (Rust) — timeline, compositing, rendering | 🚧 Skeleton |
| `web/` | Aplikasi web (React + Vite) | 🚧 Skeleton |
| `mobile/` | Aplikasi Android | ⏳ Belum dimulai |
| `desktop/` | Aplikasi desktop | ⏳ Belum dimulai |
| `docs/` | Dokumentasi arsitektur, roadmap, dan catatan keputusan | 📖 |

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
