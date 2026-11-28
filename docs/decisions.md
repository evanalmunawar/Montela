# Catatan Keputusan Teknis

Log keputusan penting dan alasannya, supaya tidak perlu dijelaskan ulang nanti.

## 2026-11-28 — Nama & brand

- **Nama**: Montela (dari "montase", istilah editing video)
- **Logo**: konsep "overlapping clips" — dua frame bertumpuk miring, gradient teal → ungu
- **Domain sementara**: `montela.evanalmunawar.my.id` (subdomain dari domain portofolio pribadi, belum beli domain sendiri)

## 2026-11-28 — Struktur repo

- **Monorepo**, bukan multi-repo — web, mobile, desktop, engine semua dalam satu repo `Montela`
- Catatan/log teknis disimpan di `/docs` per topik, README tetap ringkas untuk user-facing info

## 2026-11-28 — Stack engine

- **Rust → WASM** untuk engine core, dipakai ulang di web/desktop/mobile
- Alasan: performa, memory safety, portability lewat satu codebase
- Alternatif yang dipertimbangkan: C++ (lebih umum di industri tapi rawan memory bug), TypeScript murni (cepat buat prototype tapi susah reuse ke native platform)

## 2026-11-28 — Stack web

- **React + Vite** (bukan Next.js)
- Alasan: Montela adalah app-like tool (mirip Figma/CapCut web), tidak butuh SSR/SEO; Vite lebih ringan untuk build di CI

## 2026-11-28 — Build strategy

- Build mobile & desktop dilakukan via **GitHub Actions**, bukan lokal — keterbatasan resource komputer development
