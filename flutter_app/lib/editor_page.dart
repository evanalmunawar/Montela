import 'dart:async';
import 'dart:math';
import 'dart:ui' as ui;

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';

import 'core.dart';
import 'export_dialog.dart';
import 'project.dart';
import 'timeline.dart';

/// Sisi pendek preview dalam pixel.
const int _previewSide = 540;

class EditorPage extends StatefulWidget {
  const EditorPage({super.key, required this.core, required this.opened});

  final Core core;

  /// Balasan engine saat proyek dibuka atau dibuat.
  final Map<String, dynamic> opened;

  @override
  State<EditorPage> createState() => _EditorPageState();
}

class _EditorPageState extends State<EditorPage> with SingleTickerProviderStateMixin {
  late ProjectView _project;
  String? _selected;
  int _playhead = 0;
  double _zoom = 60;
  bool _importing = false;

  ui.Image? _image;
  bool _rendering = false;
  bool _stale = false;

  late final Ticker _ticker;
  late final AppLifecycleListener _lifecycle;
  int _playStart = 0;
  bool _playing = false;
  bool _preparing = false;
  bool _hasSound = false;
  int _playToken = 0;

  Core get _core => widget.core;

  @override
  void initState() {
    super.initState();
    _ticker = createTicker(_tick);
    _lifecycle = AppLifecycleListener(onHide: _stop);
    _project = ProjectView(widget.opened['state'] as Map<String, dynamic>);
    _refresh();
  }

  @override
  void dispose() {
    _playToken++;
    _core.stop();
    _lifecycle.dispose();
    _ticker.dispose();
    _image?.dispose();
    super.dispose();
  }

  void _apply(Map<String, dynamic> reply) {
    if (!mounted) return;
    setState(() {
      _project = ProjectView(reply['state'] as Map<String, dynamic>);
      _selected = reply['selected'] as String? ?? _selected;
      if (!_project.clips.any((c) => c.id == _selected)) _selected = null;
      _playhead = min(_playhead, _project.duration);
    });
    _refresh();
  }

  void _run(Map<String, Object?> command) {
    // Campuran suara jadi basi begitu proyek berubah.
    _stop();
    try {
      _apply(_core.call(command));
    } catch (error) {
      _showError(error);
    }
  }

  void _showError(Object error) {
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('$error')));
  }

  /// Render frame di playhead; permintaan yang menumpuk digabung.
  Future<void> _refresh() async {
    _stale = true;
    if (_rendering) return;
    _rendering = true;
    try {
      while (_stale && mounted) {
        _stale = false;
        final frame = _project.duration == 0 ? null : await _core.render(_playhead, _previewSide);
        final image = frame == null ? null : await _decode(frame);
        if (!mounted) {
          image?.dispose();
          return;
        }
        final old = _image;
        setState(() => _image = image);
        old?.dispose();
      }
    } finally {
      _rendering = false;
    }
  }

  Future<ui.Image> _decode(Frame frame) {
    final done = Completer<ui.Image>();
    ui.decodeImageFromPixels(frame.rgba, frame.width, frame.height, ui.PixelFormat.rgba8888, done.complete);
    return done.future;
  }

  void _seek(int time) {
    _stop();
    setState(() => _playhead = time.clamp(0, _project.duration));
    _refresh();
  }

  void _tick(Duration elapsed) {
    final end = _project.duration;
    // Selama ada suara, jamnya ikut posisi suara supaya gambar sinkron.
    final sound = _hasSound ? _core.position() : -1;
    final time = sound >= 0 ? sound : _playStart + elapsed.inMicroseconds;
    setState(() => _playhead = min(time, end));
    if (time >= end) _stop();
    _refresh();
  }

  void _stop() {
    if (!_playing) return;
    _playToken++;
    _ticker.stop();
    _core.stop();
    setState(() {
      _playing = false;
      _preparing = false;
    });
  }

  Future<void> _togglePlay() async {
    if (_playing) return _stop();
    final end = _project.duration;
    if (end == 0) return;
    final from = _playhead >= end ? 0 : _playhead;
    final token = ++_playToken;
    setState(() {
      _playing = true;
      _preparing = true;
    });
    final result = await _core.play(from);
    if (!mounted) return;
    if (token != _playToken) {
      // Sudah dibatalkan saat suara masih disiapkan.
      if (!_playing) _core.stop();
      return;
    }
    if (result < 0) _showError('Suara tidak bisa diputar');
    setState(() {
      _preparing = false;
      _hasSound = result == 1;
      _playStart = from;
      _playhead = from;
    });
    _ticker.start();
  }

  Future<void> _export() async {
    _stop();
    await exportProject(context, _core, _project.name);
  }

  Future<void> _import() async {
    _stop();
    const media = XTypeGroup(
      label: 'Video dan gambar',
      extensions: ['mp4', 'mov', 'mkv', 'webm', 'avi', '3gp', 'png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp'],
      mimeTypes: ['video/*', 'image/*'],
    );
    try {
      final file = await openFile(acceptedTypeGroups: [media]);
      if (file == null || !mounted) return;
      setState(() => _importing = true);
      _apply(await _core.callInBackground({'cmd': 'import', 'path': file.path, 'name': file.name}));
    } catch (error) {
      _showError(error);
    } finally {
      if (mounted) setState(() => _importing = false);
    }
  }

  /// Klip terpilih, atau klip pertama di bawah playhead.
  ClipView? get _target {
    final clips = _project.clips;
    bool under(ClipView c) => c.start < _playhead && _playhead < c.end;
    return clips.where((c) => c.id == _selected && under(c)).firstOrNull ?? clips.where(under).firstOrNull;
  }

  void _split() {
    final clip = _target;
    if (clip == null) return;
    _stop();
    _run({'cmd': 'split', 'id': clip.id, 'at': _playhead});
  }

  String _clock(int us) {
    final time = Duration(microseconds: us);
    String two(int v) => v.toString().padLeft(2, '0');
    return '${two(time.inMinutes)}:${two(time.inSeconds % 60)}.${time.inMilliseconds % 1000 ~/ 100}';
  }

  @override
  Widget build(BuildContext context) {
    final project = _project;
    final tools = [
      IconButton(tooltip: 'Impor', onPressed: _import, icon: const Icon(Icons.add_photo_alternate)),
      IconButton(tooltip: 'Potong', onPressed: _target == null ? null : _split, icon: const Icon(Icons.content_cut)),
      IconButton(
        tooltip: 'Hapus',
        onPressed: _selected == null
            ? null
            : () => _run({
                  'cmd': 'delete',
                  'ids': [_selected]
                }),
        icon: const Icon(Icons.delete),
      ),
      IconButton(
        tooltip: 'Undo',
        onPressed: project.canUndo ? () => _run({'cmd': 'undo'}) : null,
        icon: const Icon(Icons.undo),
      ),
      IconButton(
        tooltip: 'Redo',
        onPressed: project.canRedo ? () => _run({'cmd': 'redo'}) : null,
        icon: const Icon(Icons.redo),
      ),
      IconButton(tooltip: 'Perkecil', onPressed: () => setState(() => _zoom = max(8, _zoom / 1.5)), icon: const Icon(Icons.zoom_out)),
      IconButton(tooltip: 'Perbesar', onPressed: () => setState(() => _zoom = min(480, _zoom * 1.5)), icon: const Icon(Icons.zoom_in)),
    ];

    return Scaffold(
      body: SafeArea(
        child: AbsorbPointer(
          absorbing: _importing,
          child: Column(children: [
            if (_importing || _preparing) const LinearProgressIndicator(),
            Expanded(
              flex: 3,
              child: ColoredBox(
                color: Colors.black,
                child: Center(
                  child: _image == null
                      ? const Text('Impor video atau gambar untuk mulai')
                      : AspectRatio(
                          aspectRatio: project.width / project.height,
                          child: RawImage(image: _image, fit: BoxFit.contain),
                        ),
                ),
              ),
            ),
            Row(children: [
              const BackButton(),
              IconButton(
                tooltip: 'Putar',
                onPressed: _togglePlay,
                icon: Icon(_playing ? Icons.pause : Icons.play_arrow),
              ),
              Text('${_clock(_playhead)} / ${_clock(project.duration)}'),
              const SizedBox(width: 12),
              Expanded(child: Text(project.name, maxLines: 1, overflow: TextOverflow.ellipsis, textAlign: TextAlign.end)),
              IconButton(
                tooltip: 'Ekspor',
                onPressed: project.duration == 0 ? null : _export,
                icon: const Icon(Icons.ios_share),
              ),
            ]),
            Expanded(
              flex: 2,
              child: Timeline(
                project: project,
                playhead: _playhead,
                selected: _selected,
                pixelsPerSecond: _zoom,
                onSeek: _seek,
                onSelect: (id) => setState(() => _selected = id),
                onMove: (id, start, snap, gesture) =>
                    _run({'cmd': 'move', 'id': id, 'start': start, 'playhead': _playhead, 'snap': snap, 'now': gesture}),
                onTrim: (id, left, to, snap, gesture) => _run({
                  'cmd': 'trim',
                  'id': id,
                  'left': left,
                  'to': to,
                  'playhead': _playhead,
                  'snap': snap,
                  'now': gesture,
                }),
              ),
            ),
            SingleChildScrollView(scrollDirection: Axis.horizontal, child: Row(children: tools)),
          ]),
        ),
      ),
    );
  }
}
