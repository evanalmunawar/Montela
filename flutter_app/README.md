# Montela (Flutter)

UI baru untuk Android, Linux, dan Windows. Logika editing dan render ada di
Rust (`engine/editor-core`, `engine/engine-core`), dipanggil lewat
`engine/app-ffi` dengan `dart:ffi`.

Folder platform (`android/`, `linux/`, `windows/`) tidak di-commit; CI
membuatnya dengan `flutter create` lalu menyalin library Rust dan FFmpeg (job
`flutter-*` di `.github/workflows/ci.yml`). Android minimal versi 8 (API 26).

Sudah ada: daftar proyek, impor video/gambar, timeline (geser, pilih, pindah,
pangkas, potong, hapus, undo), preview dan putar dengan suara, ekspor MP4
(desktop: `Videos/Montela`, Android: galeri `Movies/Montela`). Paket yang
menyertakan x264 mengikuti lisensi GPL.

## Susunan `lib/`

- `controller.dart`: keadaan editor (proyek, pilihan, playhead, putar, rekam).
- `editor_page.dart`, `dock.dart`, `timeline.dart`, `preview.dart`: layar editor.
- `panels/`: panel per alat. Panel menulis properti klip lewat perintah `patch`.
- `core.dart`: jembatan FFI ke engine Rust (`engine/app-ffi`).
- `panels/rig.dart`: induk (null object) dan "abaikan kamera".
- `panels/grade*.dart`, `grade_model.dart`: color grading (timeline penanda, roda, kurva, kanvas node).
