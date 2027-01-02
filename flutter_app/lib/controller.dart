// Keadaan editor: proyek, pilihan, playhead, preview, dan pemutaran.
import 'dart:async';
import 'dart:io';
import 'dart:math';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';
import 'package:path_provider/path_provider.dart';

import 'core.dart';
import 'project.dart';
import 'settings.dart';

class EditorController extends ChangeNotifier {
  EditorController(this.core, Map<String, dynamic> opened) : project = ProjectView(opened['state'] as Json) {
    clipboard = opened['clipboard'] as int? ?? 0;
    _ticker = Ticker(_tick);
    refresh();
  }

  final Core core;
  ProjectView project;
  String? selected;

  /// Pilih banyak; kosong = mode biasa (satu klip).
  Set<String> multi = {};
  bool multiMode = false;
  int clipboard = 0;
  int playhead = 0;

  ui.Image? image;
  Frame? frame;

  bool busy = false;
  bool playing = false;
  bool preparing = false;
  bool recording = false;

  void Function(Object error)? onError;

  late final Ticker _ticker;
  bool _rendering = false;
  bool _stale = false;
  bool _disposed = false;
  int _playStart = 0;
  bool _hasSound = false;
  int _playToken = 0;
  String _recordPath = '';
  int _recordAt = 0;

  ClipView? get clip => project.find(selected);
  List<String> get targets => multi.isNotEmpty ? multi.toList() : [if (selected != null) selected!];

  /// Posisi playhead di dalam klip terpilih.
  int get local {
    final current = clip;
    return current == null ? 0 : (playhead - current.start).clamp(0, current.duration);
  }

  bool get inside {
    final current = clip;
    return current != null && playhead >= current.start && playhead <= current.end;
  }

  void _changed() {
    if (!_disposed) notifyListeners();
  }

  void _apply(Map<String, dynamic> reply) {
    if (_disposed) return;
    final state = reply['state'] as Json?;
    if (state == null) return;
    project = ProjectView(state);
    clipboard = reply['clipboard'] as int? ?? clipboard;
    // Balasan bisa berisi id media (impor tanpa menaruh); itu diabaikan.
    final next = reply['selected'] as String?;
    if (project.find(next) != null) selected = next;
    if (project.find(selected) == null) selected = null;
    multi.removeWhere((id) => project.find(id) == null);
    if (multiMode) selected = null;
    playhead = min(playhead, project.duration);
    _changed();
    refresh();
  }

  /// Jalankan perintah engine; balasannya null kalau gagal.
  Map<String, dynamic>? run(Map<String, Object?> command, {bool keepPlaying = false}) {
    // Campuran suara jadi basi begitu proyek berubah.
    if (!recording && !keepPlaying) stop();
    try {
      final reply = core.call(command);
      _apply(reply);
      return reply;
    } catch (error) {
      onError?.call(error);
      return null;
    }
  }

  /// Untuk perintah lama (impor, bekukan) supaya layar tidak membeku.
  Future<Map<String, dynamic>?> runSlow(Map<String, Object?> command) async {
    stop();
    busy = true;
    _changed();
    try {
      final reply = await core.callInBackground(command);
      _apply(reply);
      return reply;
    } catch (error) {
      onError?.call(error);
      return null;
    } finally {
      busy = false;
      _changed();
    }
  }

  /// Ubah properti klip; `gesture` sama sepanjang satu tarikan slider.
  void patch(Map<String, Object?> set, {int? gesture, List<String>? ids}) {
    final to = ids ?? [if (selected != null) selected!];
    if (to.isEmpty) return;
    run({'cmd': 'patch', 'ids': to, 'set': set, 'now': gesture});
  }

  void select(String? id) {
    if (multiMode) {
      if (id == null) {
        multiMode = false;
        multi = {};
      } else if (!multi.remove(id)) {
        multi.add(id);
      }
      selected = null;
    } else {
      selected = id;
    }
    _changed();
  }

  void startMulti({bool all = false}) {
    multiMode = true;
    multi = all ? {for (final c in project.clips) c.id} : {...targets};
    selected = null;
    _changed();
  }

  void endMulti() {
    multiMode = false;
    multi = {};
    _changed();
  }

  /// Render frame di playhead; permintaan yang menumpuk digabung.
  Future<void> refresh() async {
    _stale = true;
    if (_rendering) return;
    _rendering = true;
    try {
      while (_stale && !_disposed) {
        _stale = false;
        final next = project.duration == 0 ? null : await core.render(playhead, Settings.instance.previewSide);
        final decoded = next == null ? null : await _decode(next);
        if (_disposed) {
          decoded?.dispose();
          return;
        }
        final old = image;
        image = decoded;
        frame = next;
        _changed();
        old?.dispose();
      }
    } finally {
      _rendering = false;
    }
  }

  Future<ui.Image> _decode(Frame source) {
    final done = Completer<ui.Image>();
    ui.decodeImageFromPixels(source.rgba, source.width, source.height, ui.PixelFormat.rgba8888, done.complete);
    return done.future;
  }

  void seek(int time) {
    if (recording) return;
    stop();
    playhead = time.clamp(0, project.duration);
    _changed();
    refresh();
  }

  void jump(bool forward) {
    try {
      seek(core.call({'cmd': 'jump_cut', 'from': playhead, 'forward': forward})['time'] as int);
    } catch (error) {
      onError?.call(error);
    }
  }

  void _tick(Duration elapsed) {
    final end = project.duration;
    // Selama ada suara, jamnya ikut posisi suara supaya gambar sinkron.
    final sound = _hasSound ? core.position() : -1;
    final time = sound >= 0 ? sound : _playStart + elapsed.inMicroseconds;
    // Saat merekam, playhead boleh lewat ujung video.
    playhead = recording ? time : min(time, end);
    if (!recording && time >= end) stop();
    _changed();
    refresh();
  }

  void stop() {
    if (!playing) return;
    _playToken++;
    _ticker.stop();
    core.stop();
    playing = false;
    preparing = false;
    playhead = min(playhead, project.duration);
    _changed();
  }

  /// Campur ulang suara tanpa memindahkan posisi (setelah mixer diubah).
  Future<void> remix() async {
    if (_disposed || recording || !playing) return;
    stop();
    await _play(playhead);
  }

  Future<void> togglePlay() async {
    if (recording) {
      await stopRecording();
      return;
    }
    if (playing) return stop();
    final end = project.duration;
    if (end == 0) return;
    await _play(playhead >= end ? 0 : playhead);
  }

  Future<void> _play(int from) async {
    final token = ++_playToken;
    playing = true;
    preparing = true;
    _changed();
    final result = project.duration == 0 ? 0 : await core.play(from);
    if (_disposed) return;
    if (token != _playToken) {
      // Sudah dibatalkan saat suara masih disiapkan.
      if (!playing) core.stop();
      return;
    }
    if (result < 0) onError?.call('Suara tidak bisa diputar');
    preparing = false;
    _hasSound = result == 1;
    _playStart = from;
    playhead = from;
    _changed();
    _ticker.start();
  }

  /// Rekam voice over mulai dari playhead sambil timeline diputar.
  Future<void> startRecording() async {
    stop();
    final temp = await getTemporaryDirectory();
    _recordPath = '${temp.path}${Platform.pathSeparator}rekaman-${DateTime.now().millisecondsSinceEpoch}.wav';
    _recordAt = playhead;
    if (!core.recordStart(_recordPath)) {
      onError?.call('Mikrofon tidak bisa dibuka');
      return;
    }
    recording = true;
    await _play(_recordAt);
  }

  Future<void> stopRecording() async {
    if (!recording) return;
    stop();
    recording = false;
    final length = core.recordStop();
    _changed();
    if (length <= 0) {
      onError?.call('Rekaman gagal');
      return;
    }
    await runSlow({'cmd': 'import', 'path': _recordPath, 'name': 'Rekaman.wav', 'at': _recordAt});
    try {
      await File(_recordPath).delete();
    } catch (_) {
      // Folder sementara, dibersihkan sistem.
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _playToken++;
    core.stop();
    if (recording) core.recordStop();
    _ticker.dispose();
    image?.dispose();
    super.dispose();
  }
}
