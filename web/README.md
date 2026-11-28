# Montela Web

Aplikasi web Montela — dibangun dengan React, TypeScript, dan Vite.

## Development

```bash
npm install
npm run dev
```

## Build

```bash
npm run build
```

Engine video (compositing, timeline, rendering) berada di `/engine`, ditulis di Rust dan dikompilasi ke WASM untuk dipakai di sini. Lihat `/docs/architecture.md` untuk gambaran integrasinya.
