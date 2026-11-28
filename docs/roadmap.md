# Roadmap Montela

Status per 2026-11-28.

## Fase 0 — Fondasi (sedang berjalan)

- [x] Nama & brand: Montela
- [x] Logo (konsep "overlapping clips", varian full color/monochrome/app icon)
- [x] Struktur monorepo
- [x] Skeleton engine Rust (`engine-core`, build ke native + rencana WASM)
- [x] Skeleton web (React + Vite)
- [ ] CI dasar (GitHub Actions: build check web & engine)
- [ ] Setup WASM build pipeline (`wasm-pack`)

## Fase 1 — Web MVP

- [ ] Timeline model dasar di engine (clip, track, durasi)
- [ ] Render preview sederhana (satu track video)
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
