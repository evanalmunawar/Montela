# Montela (Flutter)

UI baru untuk Android, Linux, dan Windows. Logika editing dan render ada di
Rust (`engine/editor-core`, `engine/engine-core`), dipanggil lewat
`engine/app-ffi` dengan `dart:ffi`.

Folder platform (`android/`, `linux/`) tidak di-commit; CI membuatnya dengan
`flutter create` lalu menyalin library Rust dan FFmpeg (job `flutter-android`
dan `flutter-linux` di `.github/workflows/ci.yml`).

Sudah ada: impor video/gambar, timeline (geser, pilih, pindah, pangkas, potong,
hapus, undo), preview dan putar tanpa suara.
