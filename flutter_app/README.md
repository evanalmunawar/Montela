# Montela (Flutter)

UI baru untuk Android, Linux, dan Windows. Logika editing dan render ada di
Rust (`engine/editor-core`, `engine/engine-core`), dipanggil lewat
`engine/app-ffi` dengan `dart:ffi`.

Folder platform (`android/`, `linux/`, `windows/`) tidak di-commit; CI
membuatnya dengan `flutter create` lalu menyalin library Rust dan FFmpeg (job
`flutter-*` di `.github/workflows/ci.yml`). Android minimal versi 8 (API 26).

Sudah ada: daftar proyek, impor video/gambar, timeline (geser, pilih, pindah,
pangkas, potong, hapus, undo), preview dan putar dengan suara. Belum ada:
ekspor.
