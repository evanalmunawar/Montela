#!/usr/bin/env bash
# Build script khusus untuk Cloudflare Pages.
#
# Environment build Cloudflare Pages tidak punya Rust/wasm-pack terpasang
# secara default, padahal `npm run build` (lihat package.json) menjalankan
# `build:wasm` lebih dulu (wasm-pack build engine Rust -> WASM) sebelum
# `vite build`. Script ini install rustup + target wasm32 + wasm-pack dulu,
# baru menjalankan `npm run build` seperti biasa.
#
# Dipakai sebagai Build command di dashboard Cloudflare Pages:
#   bash scripts/cf-build.sh
# (Root directory tetap `web`, jadi path di sini relatif terhadap `web/`.)
#
# Catatan: tidak bisa divalidasi lokal di sesi dev ini karena network
# restriction (curl ke rustup.rs/crates.io diblokir) -- divalidasi langsung
# lewat deploy pertama di Cloudflare Pages. Pola instalasi wasm-pack sama
# persis dengan yang sudah terbukti jalan di CI (.github/workflows/ci.yml).

set -euo pipefail

if ! command -v rustup >/dev/null 2>&1; then
  echo "Rust tidak ditemukan, menginstall rustup..."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable
  # shellcheck disable=SC1090
  source "$HOME/.cargo/env"
fi

rustup target add wasm32-unknown-unknown

if ! command -v wasm-pack >/dev/null 2>&1; then
  echo "wasm-pack tidak ditemukan, menginstall..."
  curl https://rustwasm.github.io/wasm-pack/installer/init.sh -sSf | sh
fi

npm run build
