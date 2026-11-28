# Arsitektur Montela

## Gambaran umum

Montela adalah video editor profesional gratis, dibangun dari nol dengan engine custom. Monorepo ini berisi semua platform: web, mobile, dan desktop.

```
montela/
├── engine/     # Core engine (Rust) — timeline, compositing, rendering
├── web/        # Aplikasi web (React + Vite)
├── mobile/     # Aplikasi Android (belum dimulai)
├── desktop/    # Aplikasi desktop (belum dimulai, rencana: Tauri)
├── docs/       # Dokumentasi & catatan teknis
└── .github/    # CI/CD workflows
```

## Urutan pengembangan

1. **Web** — platform pertama, fokus awal
2. **Mobile (Android)** — setelah web stabil
3. **Desktop** — terakhir, dibangun via GitHub Actions (bukan build lokal, karena keterbatasan hardware dev)

## Prinsip inti

- **Engine custom dari nol.** Tidak meniru aplikasi lain (CapCut, Alight Motion, Filmora). Dukungan membaca format template dari aplikasi lain (interoperabilitas) diperbolehkan selama tidak menyalin kode/aset berhak cipta mereka.
- **Library sendiri dulu, pihak ketiga kalau terpaksa.** Prioritas membangun komponen sendiri; baru pakai library eksternal kalau memang tidak feasible dibangun sendiri dalam waktu wajar.

## Engine (Rust)

- Satu codebase Rust (`/engine/engine-core`) dipakai di semua platform:
  - **Web**: dikompilasi ke WASM (`wasm-bindgen`)
  - **Desktop**: native binary, diintegrasikan lewat Tauri
  - **Mobile**: via FFI (rencana: `uniffi` atau binding manual)
- Alasan pilih Rust: performa mendekati native, memory-safe (penting untuk project solo jangka panjang), ekosistem graphics/video sudah cukup matang (`wgpu`, `symphonia`, dll) untuk dipakai sebagai fondasi tanpa menulis semuanya dari nol-nol.

## Web (React + Vite)

- Vite dipilih (bukan Next.js) karena Montela adalah aplikasi app-like (seperti Figma/CapCut web), bukan situs yang butuh SSR/SEO.
- React untuk ekosistem UI kompleks (timeline drag-drop, virtualized list, state management berat).

## Build & deployment

- Build web dan dokumentasi ke-host di `montela.evanalmunawar.my.id` (subdomain, bukan domain terpisah untuk saat ini).
- Build mobile/desktop dijalankan lewat **GitHub Actions**, bukan lokal, karena keterbatasan resource komputer development.

## Status saat ini

Lihat `/docs/roadmap.md` untuk progress detail per platform.
