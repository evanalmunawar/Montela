#!/usr/bin/env bash
# Dipanggil job mobile-android (ci.yml). Butuh ANDROID_NDK_ROOT.
# Isi file ini jadi kunci cache: ubah flag di sini = FFmpeg dibangun ulang.
#
# Build FFmpeg native (+x264 GPL untuk H.264 encode) untuk 3 ABI
# sekaligus lewat ffmpeg-kit (`android.sh`) -- dibutuhkan export
# native (Fase 6, lihat roadmap.md & docs/mobile-architecture.md).
# Jalur ini sudah divalidasi di job eksplorasi terpisah sebelum
# diintegrasikan ke sini. Catatan:
# - `--enable-gpl --enable-x264`: wajib untuk H.264 encode (lisensi
#   jadi GPL untuk komponen FFmpeg Android, dicatat di
#   docs/mobile-architecture.md).
# - Patch Android.mk: clang strict mode NDK r26c+ menolak 1
#   bit-field initializer di fftools FFmpeg tanpa ini.
# - android.sh gagal di tahap akhir (Gradle/AAR Kotlin, versi
#   Gradle yang dipakai ffmpeg-kit tidak cocok dengan JDK runner)
#   TAPI itu TIDAK relevan buat kita -- kita cuma butuh .so + header
#   C mentah di `prebuilt/android-*/ffmpeg/{include,lib}` yang sudah
#   lengkap SEBELUM tahap Gradle itu, makanya `|| echo` bukan `&&`.
# `nasm` dibutuhkan x264 KHUSUS untuk assembly x86/x86_64 (arm & arm64
# tidak butuh -- makanya ke-2 ABI arm sukses tanpa ini sebelumnya,
# baru ketahuan pas giliran x86_64: "(*) nasm command not found").
set -eo pipefail

git clone --depth 1 https://github.com/arthenica/ffmpeg-kit.git /tmp/ffmpeg-kit
sed -i 's/-Werror/-Werror -Wno-single-bit-bitfield-constant-conversion -Wno-unused-parameter/' \
  /tmp/ffmpeg-kit/android/jni/Android.mk
# Trim ukuran FFmpeg: `android.sh` tidak punya flag CLI
# --disable-<library> per-codec (cuma per-arsitektur), jadi
# satu-satunya cara mengecilkan build adalah menyisipkan flag
# `./configure` langsung ke variabel $CONFIGURE_POSTFIX di script
# internal `scripts/android/ffmpeg.sh` (sebelum baris flag
# --enable-gpl/--enable-libx264 milik android.sh sendiri
# ditambahkan di baris berikutnya, supaya tidak saling override).
# `--disable-everything` membuang SEMUA decoder/encoder/
# (de)muxer/parser/protocol/filter bawaan FFmpeg, lalu kita
# nyalakan manual HANYA yang Montela benar-benar pakai:
#   - decoder h264/hevc: baca video source user (H.264 paling
#     umum, HEVC ditambahkan karena banyak HP modern -- terutama
#     iPhone & flagship Android -- merekam H.265 by default)
#   - decoder aac: baca audio dari source video yang sama
#   - encoder libx264 + aac: satu-satunya target output Montela
#     (export.rs selalu H.264+AAC, lihat docs/decisions.md) --
#     WAJIB dideklarasikan terpisah dari decoder lewat
#     --enable-encoder (divalidasi lokal: tanpa ini, configure
#     tetap sukses tapi "Enabled encoders:" kosong sama sekali --
#     --enable-libx264/--enable-gpl TIDAK otomatis menyalakan
#     encoder-nya sendiri, cuma menyediakan library-nya)
#   - demuxer mov (mencakup mp4/mov/m4a/3gp sekaligus, 1 demuxer
#     FFmpeg menangani semua kontainer itu) + matroska (mkv) --
#     registry.rs cuma kenal ekstensi mp4/mov/mkv, jadi tidak ada
#     kontainer lain yang perlu didukung
#   - muxer mp4: satu-satunya format output export.rs
#   - parser h264/hevc/aac: wajib menyertai decoder yang sama
#     (FFmpeg memisahkan parsing bitstream dari decoding)
#   - protocol file: baca/tulis file lokal saja, TIDAK perlu
#     network (http/rtmp/dst) sama sekali untuk Montela
# Scaler (swscale, RGBA<->YUV420P) & resampler audio TIDAK kena
# --disable-everything (keduanya library terpisah, bukan bagian
# avcodec/avformat) -- tetap aktif seperti sebelumnya.
sed -i 's|CONFIGURE_POSTFIX+=" --enable-gpl"|CONFIGURE_POSTFIX+=" --disable-everything --enable-decoder=h264,hevc,aac,mp3,mp3float,flac,vorbis,opus,pcm_s16le,pcm_s24le,pcm_f32le,vp8,vp9,mpeg4,h263,mjpeg,msmpeg4v3,mp2,ac3,amrnb,amrwb,adpcm_ima_wav,adpcm_ms,pcm_u8 --enable-encoder=libx264,aac,libmp3lame --enable-parser=h264,hevc,aac,mpegaudio,flac,vorbis,opus,vp8,vp9,mpeg4video,h263,mjpeg,ac3 --enable-demuxer=avi,mov,matroska,mp3,wav,ogg,flac,aac --enable-muxer=mp4,mp3 --enable-protocol=file --enable-gpl"|' \
  /tmp/ffmpeg-kit/scripts/android/ffmpeg.sh
grep -n "disable-everything" /tmp/ffmpeg-kit/scripts/android/ffmpeg.sh
cd /tmp/ffmpeg-kit
# CMAKE_POLICY_VERSION_MINIMUM: runner GitHub Actions sudah ikut
# CMake versi baru yang MEMBUANG dukungan untuk
# `cmake_minimum_required` versi lama (< 3.5) -- salah satu
# dependency yang di-vendor ffmpeg-kit (mis. x264) masih pakai
# CMakeLists.txt lawas, jadi configure-nya gagal duluan sebelum
# sempat masuk ke FFmpeg sendiri. Env var ini dibaca CMake >= 3.31
# untuk tetap menerima project lama tanpa perlu tahu persis script
# internal mana yang memanggil cmake (ffmpeg-kit punya banyak
# layer shell script bawaan, lihat upstream repo).
export CMAKE_POLICY_VERSION_MINIMUM=3.5
./android.sh \
  --enable-gpl \
  --enable-x264 \
  --enable-lame \
  --disable-arm-v7a --disable-x86 \
|| echo "android.sh keluar non-zero (kemungkinan gagal di tahap Gradle/AAR yang tidak kita perlukan) -- lanjut cek apakah prebuilt FFmpeg-nya tetap lengkap"
echo "--- Validasi 3 direktori prebuilt FFmpeg ada ---"
for d in android-arm-neon android-arm64 android-x86_64; do
  ls "/tmp/ffmpeg-kit/prebuilt/$d/ffmpeg/lib"/*.so > /dev/null || {
    echo "FFmpeg prebuilt untuk $d tidak lengkap -- isi build.log:";
    cat /tmp/ffmpeg-kit/build.log;
    exit 1;
  }
done
# KHUSUS varian arm-v7a-neon: ffmpeg-kit menamai .so dengan akhiran
# "_neon" (libavcodec_neon.so, dst) untuk membedakan dari varian
# arm-v7a non-neon hipotetis -- ffmpeg-sys-next (lewat flag
# linker -lavcodec dkk) mengharapkan nama polos tanpa akhiran.
# Buat symlink nama polos di direktori yang sama supaya linker
# ketemu.
echo "--- Buat symlink nama polos untuk .so arm-neon (strip akhiran _neon) ---"
cd /tmp/ffmpeg-kit/prebuilt/android-arm-neon/ffmpeg/lib
for f in *_neon.so; do
  ln -sf "$f" "${f%_neon.so}.so"
done
ls -la
echo "--- Ukuran total prebuilt FFmpeg per ABI (setelah trim) ---"
du -sh /tmp/ffmpeg-kit/prebuilt/android-arm-neon/ffmpeg \
       /tmp/ffmpeg-kit/prebuilt/android-arm64/ffmpeg \
       /tmp/ffmpeg-kit/prebuilt/android-x86_64/ffmpeg
