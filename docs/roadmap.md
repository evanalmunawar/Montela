# Roadmap Montela

Status per 2026-11-28.

## Fase 0 — Fondasi (sedang berjalan)

- [x] Nama & brand: Montela
- [x] Logo (konsep "overlapping clips", varian full color/monochrome/app icon)
- [x] Struktur monorepo
- [x] Skeleton engine Rust (`engine-core`, build ke native + rencana WASM)
- [x] Skeleton web (React + Vite)
- [x] CI dasar (GitHub Actions: build check web & engine)
- [x] Timeline data model (Project/Track/Clip, unit microseconds, validasi overlap)
- [x] Modul media: struktur modular + trait `FrameDecoder` abstrak
- [x] Image decoder (JPEG/PNG/WebP/GIF/BMP, pure Rust, siap WASM)
- [x] Vector decoder (SVG, rasterisasi via resvg, pure Rust, siap WASM)
- [x] Compositor dasar (alpha blending antar track, posisi-berbasis-waktu)
- [ ] Video decoder via FFmpeg (placeholder ada, implementasi nyata masih tertunda — butuh FFmpeg dev libs di environment build, lihat decisions.md)
- [ ] Setup WASM build pipeline (`wasm-pack`)

## Fase 1 — Web MVP

- [ ] Render preview sederhana ke canvas/UI (pakai compositor yang sudah ada)
- [ ] UI timeline dasar (drag-drop clip)
- [ ] Export video sederhana (satu format output)
- [ ] Deploy ke `montela.evanalmunawar.my.id` (Cloudflare Pages)

## Fase 2 — Web fitur lanjutan

- [ ] Multi-track (video + audio + teks)
- [ ] Transisi & efek dasar
- [ ] Import/baca format template dari aplikasi lain (riset format dulu)
- [ ] Export berbagai format/resolusi

## Fase 3 — Mobile (Android)

- [ ] Riset binding Rust engine ke Android (FFI/uniffi)
- [ ] UI mobile dasar
- [ ] Build pipeline via GitHub Actions

## Fase 4 — Desktop

- [ ] Integrasi engine ke Tauri
- [ ] UI desktop (reuse sebagian komponen web bila memungkinkan)
- [ ] Build pipeline via GitHub Actions

---

Catatan: roadmap ini akan berubah seiring progress. Keputusan teknis detail dicatat terpisah di `/docs/decisions.md`.
