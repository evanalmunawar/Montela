// Jembatan ke library Rust `montela_app` (engine/app-ffi).
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

typedef _New = Pointer<Void> Function();
typedef _Call = Pointer<Utf8> Function(Pointer<Void>, Pointer<Utf8>);
typedef _FreeStringC = Void Function(Pointer<Utf8>);
typedef _FreeString = void Function(Pointer<Utf8>);
typedef _RenderC = Pointer<Uint8> Function(Pointer<Void>, Int64, Uint32, Pointer<Uint32>, Pointer<Uint32>);
typedef _Render = Pointer<Uint8> Function(Pointer<Void>, int, int, Pointer<Uint32>, Pointer<Uint32>);
typedef _RenderClipC = Pointer<Uint8> Function(
    Pointer<Void>, Pointer<Utf8>, Int64, Uint32, Int32, Pointer<Uint32>, Pointer<Uint32>);
typedef _RenderClip = Pointer<Uint8> Function(
    Pointer<Void>, Pointer<Utf8>, int, int, int, Pointer<Uint32>, Pointer<Uint32>);
typedef _LevelsC = Pointer<Utf8> Function(Pointer<Void>, Int64);
typedef _Levels = Pointer<Utf8> Function(Pointer<Void>, int);
typedef _FreeFrameC = Void Function(Pointer<Uint8>, Uint32, Uint32);
typedef _FreeFrame = void Function(Pointer<Uint8>, int, int);
typedef _PlayC = Int32 Function(Pointer<Void>, Int64);
typedef _Play = int Function(Pointer<Void>, int);
typedef _StopC = Void Function(Pointer<Void>);
typedef _Stop = void Function(Pointer<Void>);
typedef _PositionC = Int64 Function(Pointer<Void>);
typedef _Position = int Function(Pointer<Void>);
typedef _ProgressC = Uint32 Function(Pointer<Void>);
typedef _RecordStartC = Int32 Function(Pointer<Void>, Pointer<Utf8>);
typedef _RecordStart = int Function(Pointer<Void>, Pointer<Utf8>);

// Dibuka sekali per isolate.
final DynamicLibrary _library = DynamicLibrary.open(Platform.isWindows ? 'montela_app.dll' : 'libmontela_app.so');
final _New _new = _library.lookupFunction<_New, _New>('montela_new');
final _Call _call = _library.lookupFunction<_Call, _Call>('montela_call');
final _FreeString _freeString = _library.lookupFunction<_FreeStringC, _FreeString>('montela_free_string');
final _Render _render = _library.lookupFunction<_RenderC, _Render>('montela_render');
final _RenderClip _renderClip = _library.lookupFunction<_RenderClipC, _RenderClip>('montela_render_clip');
final _Levels _levels = _library.lookupFunction<_LevelsC, _Levels>('montela_levels');
final _FreeFrame _freeFrame = _library.lookupFunction<_FreeFrameC, _FreeFrame>('montela_free_frame');
final _Play _play = _library.lookupFunction<_PlayC, _Play>('montela_play');
final _Stop _stop = _library.lookupFunction<_StopC, _Stop>('montela_stop');
final _Position _position = _library.lookupFunction<_PositionC, _Position>('montela_position');
final _Stop _exportReset = _library.lookupFunction<_StopC, _Stop>('montela_export_reset');
final _Call _export = _library.lookupFunction<_Call, _Call>('montela_export');
final _Position _exportProgress = _library.lookupFunction<_ProgressC, _Position>('montela_export_progress');
final _Stop _exportCancel = _library.lookupFunction<_StopC, _Stop>('montela_export_cancel');
final _RecordStart _recordStart = _library.lookupFunction<_RecordStartC, _RecordStart>('montela_record_start');
final _Position _recordStop = _library.lookupFunction<_PositionC, _Position>('montela_record_stop');

class CoreError implements Exception {
  CoreError(this.message);
  final String message;

  @override
  String toString() => message;
}

class Frame {
  Frame(this.width, this.height, this.rgba);
  final int width;
  final int height;
  final Uint8List rgba;
}

class Core {
  final int _address = _new().address;

  Map<String, dynamic> call(Map<String, Object?> request) => _callAt(_address, request);

  /// Untuk perintah lama (impor) supaya layar tidak membeku.
  Future<Map<String, dynamic>> callInBackground(Map<String, Object?> request) => _callIsolate(_address, request);

  Future<Frame?> render(int timeUs, int maxSide) => _renderIsolate(_address, timeUs, maxSide);

  /// Satu klip saja, untuk gambar kecil di kanvas node.
  Future<Frame?> renderClip(String id, int timeUs, int maxSide, {required bool globals}) =>
      _renderClipIsolate(_address, id, timeUs, maxSide, globals);

  /// Puncak suara campuran pada `timeUs`: `{master, rows: {id: puncak}}`.
  Map<String, dynamic> levels(int timeUs) {
    final text = _levels(Pointer<Void>.fromAddress(_address), timeUs);
    if (text == nullptr) return const {};
    final result = jsonDecode(text.toDartString()) as Map<String, dynamic>;
    _freeString(text);
    return result;
  }

  /// Putar suara proyek mulai `timeUs`: 1 terdengar, 0 tanpa suara, -1 gagal.
  Future<int> play(int timeUs) => _playIsolate(_address, timeUs);

  void stop() => _stop(Pointer<Void>.fromAddress(_address));

  /// Posisi suara dalam mikrodetik, atau -1 kalau tidak sedang memutar.
  int position() => _position(Pointer<Void>.fromAddress(_address));

  /// Ekspor proyek terbuka; balasan `{path}` atau `{cancelled: true}`.
  Future<Map<String, dynamic>> export(Map<String, Object?> request) {
    _exportReset(Pointer<Void>.fromAddress(_address));
    return _exportIsolate(_address, request);
  }

  /// Progress ekspor 0-1000.
  int exportProgress() => _exportProgress(Pointer<Void>.fromAddress(_address));

  void cancelExport() => _exportCancel(Pointer<Void>.fromAddress(_address));

  /// Mulai merekam mikrofon ke file WAV; false kalau mikrofon tidak bisa dibuka.
  bool recordStart(String path) {
    final input = path.toNativeUtf8();
    final result = _recordStart(Pointer<Void>.fromAddress(_address), input);
    malloc.free(input);
    return result == 0;
  }

  /// Panjang rekaman dalam mikrodetik, atau -1 kalau gagal.
  int recordStop() => _recordStop(Pointer<Void>.fromAddress(_address));
}

// Fungsi tingkat atas supaya closure isolate tidak ikut membawa objek lain.
Future<Map<String, dynamic>> _callIsolate(int address, Map<String, Object?> request) =>
    Isolate.run(() => _callAt(address, request));

Future<Frame?> _renderIsolate(int address, int timeUs, int maxSide) =>
    Isolate.run(() => _renderAt(address, timeUs, maxSide));

Future<int> _playIsolate(int address, int timeUs) =>
    Isolate.run(() => _play(Pointer<Void>.fromAddress(address), timeUs));

Future<Map<String, dynamic>> _exportIsolate(int address, Map<String, Object?> request) =>
    Isolate.run(() => _send(_export, address, request));

Map<String, dynamic> _callAt(int address, Map<String, Object?> request) => _send(_call, address, request);

/// Kirim JSON ke fungsi Rust `function` dan baca balasannya.
Map<String, dynamic> _send(_Call function, int address, Map<String, Object?> request) {
  final input = jsonEncode(request).toNativeUtf8();
  final output = function(Pointer<Void>.fromAddress(address), input);
  malloc.free(input);
  if (output == nullptr) throw CoreError('Engine tidak membalas');
  final reply = jsonDecode(output.toDartString()) as Map<String, dynamic>;
  _freeString(output);
  if (reply['ok'] != true) throw CoreError(reply['error'] as String);
  return reply;
}

Frame? _renderClipAt(int address, String id, int timeUs, int maxSide, bool globals) {
  final size = calloc<Uint32>(2);
  final name = id.toNativeUtf8();
  try {
    final data = _renderClip(
        Pointer<Void>.fromAddress(address), name, timeUs, maxSide, globals ? 1 : 0, size, size + 1);
    if (data == nullptr) return null;
    final width = size[0];
    final height = size[1];
    final rgba = Uint8List.fromList(data.asTypedList(width * height * 4));
    _freeFrame(data, width, height);
    return Frame(width, height, rgba);
  } finally {
    malloc.free(name);
    calloc.free(size);
  }
}

Future<Frame?> _renderClipIsolate(int address, String id, int timeUs, int maxSide, bool globals) =>
    Isolate.run(() => _renderClipAt(address, id, timeUs, maxSide, globals));

Frame? _renderAt(int address, int timeUs, int maxSide) {
  final size = calloc<Uint32>(2);
  try {
    final data = _render(Pointer<Void>.fromAddress(address), timeUs, maxSide, size, size + 1);
    if (data == nullptr) return null;
    final width = size[0];
    final height = size[1];
    final rgba = Uint8List.fromList(data.asTypedList(width * height * 4));
    _freeFrame(data, width, height);
    return Frame(width, height, rgba);
  } finally {
    calloc.free(size);
  }
}
