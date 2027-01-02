import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'controller.dart';
import 'core.dart';
import 'dock.dart';
import 'drawing.dart';
import 'export_dialog.dart';
import 'grade_model.dart';
import 'graph.dart';
import 'panels/clip.dart';
import 'panels/grade.dart';
import 'panels/mixer.dart';
import 'panels/motion.dart';
import 'panels/rig.dart';
import 'panels/style.dart';
import 'panels/text.dart';
import 'preview.dart';
import 'project.dart';
import 'settings.dart';
import 'timeline.dart';
import 'widgets.dart';

class EditorPage extends StatefulWidget {
  const EditorPage({super.key, required this.core, required this.opened});

  final Core core;

  /// Balasan engine saat proyek dibuka atau dibuat.
  final Map<String, dynamic> opened;

  @override
  State<EditorPage> createState() => _EditorPageState();
}

class _EditorPageState extends State<EditorPage> {
  late final EditorController _editor = EditorController(widget.core, widget.opened);
  late final AppLifecycleListener _lifecycle = AppLifecycleListener(onHide: _hidden);
  double _zoom = 60;

  /// Panel yang terbuka untuk klip `_panelClip`.
  String? _panel;
  String? _panelClip;
  Drawing? _drawing;

  /// Posisi lokal klip yang titiknya sedang diedit (tanpa induk dan kamera).
  Json? _local;
  ValueChanged<int>? _pick;

  /// Kanvas node global tampil menggantikan preview.
  bool _nodes = false;

  /// Mixer audio terbuka di bawah preview.
  bool _mixer = false;

  /// Video yang sedang diedit sendirian, atau node global yang sedang diatur.
  String? _nodeVideo;
  String? _nodeGlobal;
  late final Thumbs _thumbs = Thumbs(widget.core);

  @override
  void initState() {
    super.initState();
    _editor.onError = _showError;
    _editor.addListener(_follow);
    _lifecycle;
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    _drawing?.dispose();
    _thumbs.dispose();
    _editor.dispose();
    super.dispose();
  }

  void _hidden() {
    if (_editor.recording) {
      _editor.stopRecording();
    } else {
      _editor.stop();
    }
  }

  void _showError(Object error) {
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('$error')));
  }

  bool get _panelOpen => _panel != null && _panelClip == _editor.selected && _editor.clip != null;

  void _closePanel() => setState(() {
        _panel = null;
        _pick = null;
      });

  /// Di dalam node: ikuti klip yang dipilih, dan keluar kalau isinya hilang.
  void _follow() {
    final video = _nodeVideo;
    final node = _nodeGlobal;
    if (node != null && nodeById(_editor.project.graph ?? const {}, node) == null) {
      _leaveNode();
    } else if (video != null) {
      final clip = _editor.clip;
      if (clip != null && isVideoNode(clip) && clip.id != video) {
        _nodeVideo = clip.id;
        _editor.run({'cmd': 'solo', 'id': clip.id});
      } else if (_editor.project.find(video) == null) {
        _leaveNode();
      }
    }
  }

  void _openCanvas() {
    _editor.stop();
    setState(() {
      _panel = null;
      _pick = null;
      _nodes = true;
    });
  }

  void _openMixer() => setState(() {
        _panel = null;
        _pick = null;
        _mixer = true;
      });

  void _openVideo(ClipView clip) {
    setState(() {
      _nodes = false;
      _nodeVideo = clip.id;
    });
    _editor.select(clip.id);
    _editor.run({'cmd': 'solo', 'id': clip.id});
    if (!_editor.inside) _editor.seek(clip.start);
  }

  void _openNode(String id) {
    final linked = linkedTo(_editor.project, id);
    setState(() {
      _nodes = false;
      _nodeGlobal = id;
    });
    // Tampilkan saat yang efeknya kelihatan.
    final playhead = _editor.playhead;
    if (linked.isEmpty) {
      _showError('Node ini belum tersambung ke video');
    } else if (!linked.any((l) => playhead >= l.$1.start + l.$2.full && playhead < l.$1.end)) {
      final (clip, link) = linked.first;
      _editor.seek(clip.start + link.full.clamp(0, clip.duration - 1));
    }
  }

  /// Kembali dari editor node ke kanvas.
  void _leaveNode() {
    final solo = _nodeVideo != null;
    setState(() {
      _nodeVideo = null;
      _nodeGlobal = null;
      _panel = null;
      _pick = null;
      _nodes = true;
    });
    if (solo) _editor.run({'cmd': 'solo'});
  }

  /// Tombol kembali menutup alat yang terbuka, bukan keluar dari editor.
  void _back() {
    if (_editor.recording) {
      _editor.stopRecording();
    } else if (_drawing != null) {
      _finishDrawing(false);
    } else if (_editor.multiMode) {
      _editor.endMulti();
    } else if (_mixer) {
      setState(() => _mixer = false);
    } else if (_panelOpen) {
      _closePanel();
    } else if (_nodeVideo != null || _nodeGlobal != null) {
      _leaveNode();
    } else if (_nodes) {
      setState(() => _nodes = false);
    }
  }

  void _pipette(void Function(int color) apply) {
    _editor.stop();
    ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('Ketuk warna di preview')));
    setState(() => _pick = (color) {
          setState(() => _pick = null);
          apply(color);
        });
  }

  void _startDrawing(Drawing drawing) {
    _editor.stop();
    setState(() {
      _panel = null;
      _drawing = drawing;
    });
  }

  void _finishDrawing(bool keep) {
    final drawing = _drawing!;
    final built = keep ? drawing.build() : null;
    final clip = drawing.clip;
    if (clip != null) _editor.run({'cmd': 'hide'});
    if (built != null) {
      final (shape, offset) = built;
      if (clip == null) {
        _editor.run({
          'cmd': 'add_layer',
          'at': _editor.playhead,
          'data': {'shape': shape, 'ui_x': offset.dx, 'ui_y': offset.dy, 'ui_scale': 1.0},
        });
      } else {
        _editor.patch({'shape': shape, ..._moved(clip, _local!, offset)}, ids: [clip.id]);
      }
    }
    setState(() => _drawing = null);
    WidgetsBinding.instance.addPostFrameCallback((_) => drawing.dispose());
  }

  /// Geser posisi (dan semua penandanya) mengikuti pusat bentuk yang baru.
  Map<String, Object?> _moved(ClipView clip, Json pose, Offset offset) {
    Offset shift(Json from) {
      final scale = (from['scale'] as num?)?.toDouble() ?? 1;
      final angle = ((from['rotation'] as num?)?.toDouble() ?? 0) * 3.141592653589793 / 180;
      return Offset.fromDirection(offset.direction + angle, offset.distance * scale);
    }

    final base = shift(pose);
    final keys = clip.data['ui_keys'] as List?;
    return {
      'ui_x': clip.number('ui_x', 0) + base.dx,
      'ui_y': clip.number('ui_y', 0) + base.dy,
      if (keys != null)
        'ui_keys': [
          for (final k in keys.cast<Json>())
            {
              ...k,
              'x': (k['x'] as num) + shift(k).dx,
              'y': (k['y'] as num) + shift(k).dy,
            }
        ],
    };
  }

  Future<void> _tool(String tool) async {
    final clip = _editor.clip;
    switch (tool) {
      case 'media':
        await importFiles(_editor, audio: false);
      case 'audio':
        await importFiles(_editor, audio: true);
      case 'record':
        await record(_editor);
      case 'addtext':
        await addText(context, _editor);
      case 'addshape':
        await addShape(context, _editor);
      case 'freehand' || 'pen':
        _startDrawing(Drawing(
            pen: tool == 'pen', width: _editor.project.width.toDouble(), height: _editor.project.height.toDouble()));
      case 'paste':
        if (_editor.clipboard == 0) return _showError('Belum ada yang disalin');
        _editor.run({'cmd': 'paste', 'at': _editor.playhead});
      case 'null':
        addRig(_editor, 'Null');
      case 'camera':
        addRig(_editor, 'Camera');
      case 'background':
        chooseBackground(context, _editor);
      case 'more':
        showClipMenu(context, _editor);
      default:
        if (clip != null) await _clipTool(tool, clip);
    }
  }

  Future<void> _clipTool(String tool, ClipView clip) async {
    final at = _editor.playhead;
    switch (tool) {
      case 'split' || 'cut_left' || 'cut_right':
        _editor.run({'cmd': tool, 'id': clip.id, 'at': at});
      case 'detach':
        _editor.run({'cmd': 'detach_audio', 'id': clip.id});
      case 'freeze':
        await _editor.runSlow(
            {'cmd': 'freeze', 'id': clip.id, 'at': at, 'image_us': Settings.instance.imageSeconds * 1000000});
      case 'duplicate':
        _editor.run({'cmd': 'duplicate', 'ids': _editor.targets});
      case 'delete':
        _editor.run({'cmd': 'delete', 'ids': _editor.targets});
      case 'points':
        if (!_editor.inside) return _showError('Geser playhead ke dalam klip dulu');
        final pose = poseAt(_editor, clip);
        final drawing = pose == null ? null : Drawing.edit(_editor, clip, pose['world'] as Json);
        _local = pose;
        if (drawing == null) return _showError('Titik bentuk ini tidak bisa diedit');
        _editor.run({'cmd': 'hide', 'id': clip.id});
        _startDrawing(drawing);
      default:
        // Panel butuh frame di dalam klip supaya perubahannya kelihatan.
        if (!_editor.inside) _editor.seek(clip.start);
        setState(() {
          _panel = tool;
          _panelClip = clip.id;
        });
    }
  }

  Widget _panelBody(ClipView clip) => switch (_panel) {
        'speed' => SpeedPanel(_editor, clip),
        'volume' => VolumePanel(_editor, clip),
        'effects' => EffectsPanel(_editor, clip),
        'chroma' => ChromaPanel(_editor, clip, onPipette: () {
            _pipette((color) {
              final hue = HSVColor.fromColor(Color(color)).hue;
              _editor.patch({'chroma': chromaJson(hue, 0.18, 0.1, 0.8)});
            });
          }),
        'transition' => TransitionPanel(_editor, clip),
        'frame' => FramePanel(_editor, clip),
        'motion' => MotionPanel(_editor, clip),
        'parent' => ParentPanel(_editor),
        'blend' => BlendPanel(_editor, clip),
        'anim' => AnimPanel(_editor, clip),
        'text' when clip.text != null => TextPanel(_editor, clip),
        'shape' when clip.shape != null => ShapePanel(_editor, clip),
        'stroke' when clip.shape != null => StrokePanel(_editor, clip),
        'fill' => FillPanel(_editor, clip, onPipette: _pipette),
        'style' => LayerStylePanel(_editor, clip),
        _ => const SizedBox.shrink(),
      };

  /// Grading butuh tempat luas: menggantikan timeline dan baris alat.
  bool get _grading => _panel == 'grade' && _panelOpen && !_editor.multiMode;

  Widget _dock(double height) {
    if (_editor.multiMode) {
      final ids = _editor.targets;
      return Row(children: [
        IconButton(onPressed: _editor.endMulti, icon: const Icon(Icons.close)),
        Expanded(child: Text('${ids.length} dipilih')),
        IconButton(
          tooltip: 'Induk',
          icon: const Icon(Icons.account_tree),
          onPressed: ids.isEmpty
              ? null
              : () => showModalBottomSheet<void>(context: context, builder: (_) => SafeArea(child: ParentPanel(_editor))),
        ),
        for (final (tool, icon, label) in const [
          ('more', Icons.more_horiz, 'Menu'),
          ('duplicate', Icons.control_point_duplicate, 'Duplikat'),
          ('delete', Icons.delete, 'Hapus'),
        ])
          IconButton(
            tooltip: label,
            icon: Icon(icon),
            onPressed: ids.isEmpty
                ? null
                : () => tool == 'more' ? showClipMenu(context, _editor) : _editor.run({'cmd': tool, 'ids': ids}),
          ),
      ]);
    }
    final clip = _editor.clip;
    if (clip == null) return ToolStrip(addTools, _tool);
    if (_panel != null && _panelClip == clip.id) {
      return SizedBox(
        height: height,
        child: Column(children: [
          Row(children: [
            IconButton(tooltip: 'Kembali', onPressed: _closePanel, icon: const Icon(Icons.expand_more)),
            Expanded(child: Text(tools[_panel]!.$1)),
          ]),
          // Kunci per klip supaya keadaan panel tidak terbawa ke klip lain.
          Expanded(child: KeyedSubtree(key: ValueKey('$_panel-${clip.id}'), child: _panelBody(clip))),
        ]),
      );
    }
    return ToolStrip({for (final t in toolsFor(clip, _editor.playhead)) t: tools[t]!}, _tool);
  }

  String _clock(int us) {
    final time = Duration(microseconds: us);
    String two(int v) => v.toString().padLeft(2, '0');
    return '${two(time.inMinutes)}:${two(time.inSeconds % 60)}.${time.inMilliseconds % 1000 ~/ 100}';
  }

  Widget _button(String tip, IconData icon, VoidCallback? onPressed) =>
      IconButton(tooltip: tip, visualDensity: VisualDensity.compact, onPressed: onPressed, icon: Icon(icon));

  Widget _transport() {
    final project = _editor.project;
    final empty = project.duration == 0;
    return Chips([
      const BackButton(),
      _button('Putar', _editor.playing ? Icons.pause : Icons.play_arrow, _editor.togglePlay),
      Text('${_clock(_editor.playhead)} / ${_clock(project.duration)}'),
      _button('Potongan sebelumnya', Icons.skip_previous, () => _editor.jump(false)),
      _button('Potongan berikutnya', Icons.skip_next, () => _editor.jump(true)),
      _button('Penanda', Icons.bookmark_add, empty
          ? null
          : () => _editor.run({'cmd': 'marker', 'at': _editor.playhead, 'playing': _editor.playing})),
      _button('Undo', Icons.undo, project.canUndo ? () => _editor.run({'cmd': 'undo'}) : null),
      _button('Redo', Icons.redo, project.canRedo ? () => _editor.run({'cmd': 'redo'}) : null),
      _button('Perkecil timeline', Icons.zoom_out, () => setState(() => _zoom = (_zoom / 1.5).clamp(8, 480))),
      _button('Perbesar timeline', Icons.zoom_in, () => setState(() => _zoom = (_zoom * 1.5).clamp(8, 480))),
      _button(
        'Ekspor',
        Icons.ios_share,
        empty
            ? null
            : () {
                _editor.stop();
                exportProject(context, widget.core, project);
              },
      ),
    ]);
  }

  Widget _timeline() => Timeline(
        project: _editor.project,
        playhead: _editor.playhead,
        selected: _editor.selected,
        multi: _editor.multi,
        pixelsPerSecond: _zoom,
        onSeek: _editor.seek,
        onSelect: (id) {
          if (_drawing == null) _editor.select(id);
        },
        onRow: (id, rows) => _editor.run({'cmd': 'move_row', 'id': id, 'rows': rows}),
        onMove: (id, start, snap, gesture) => _editor.run(_editor.multi.length > 1 && _editor.multi.contains(id)
            ? {
                'cmd': 'move_many',
                'ids': _editor.multi.toList(),
                'anchor': id,
                'start': start,
                'playhead': _editor.playhead,
                'snap': snap,
                'now': gesture,
              }
            : {'cmd': 'move', 'id': id, 'start': start, 'playhead': _editor.playhead, 'snap': snap, 'now': gesture}),
        onTrim: (id, left, to, snap, gesture) => _editor.run({
          'cmd': 'trim',
          'id': id,
          'left': left,
          'to': to,
          'playhead': _editor.playhead,
          'snap': snap,
          'now': gesture,
        }),
      );

  /// Preview dengan tombol node, atau penanda sedang di dalam node mana.
  Widget _preview() {
    final preview = ColoredBox(color: Colors.black, child: Preview(_editor, drawing: _drawing, onPick: _pick));
    if (_drawing != null || _editor.multiMode) return preview;
    final video = _editor.project.find(_nodeVideo);
    final inNode = _nodeVideo != null || _nodeGlobal != null;
    return Stack(children: [
      Positioned.fill(child: preview),
      if (inNode)
        Positioned(
          left: 4,
          top: 4,
          child: ActionChip(
            avatar: const Icon(Icons.arrow_back, size: 18),
            label: Icon(video != null ? Icons.movie : Icons.color_lens, size: 18),
            tooltip: 'Kembali ke node',
            onPressed: _leaveNode,
          ),
        )
      else if (!_panelOpen && !_mixer)
        Positioned(
          right: 4,
          top: 4,
          child: Row(children: [
            if (_editor.project.tracks.any(hasSound))
              IconButton.filledTonal(tooltip: 'Mixer', icon: const Icon(Icons.tune), onPressed: _openMixer),
            if (_editor.project.clips.any(isVideoNode))
              IconButton.filledTonal(tooltip: 'Node', icon: const Icon(Icons.hub), onPressed: _openCanvas),
          ]),
        ),
    ]);
  }

  Widget _canvas() => Stack(children: [
        Positioned.fill(
          child: GraphView(_editor, _thumbs, onOpenVideo: _openVideo, onOpenNode: _openNode),
        ),
        Positioned(
          right: 4,
          top: 4,
          child: IconButton.filledTonal(
            tooltip: 'Tutup node',
            icon: const Icon(Icons.close),
            onPressed: () => setState(() => _nodes = false),
          ),
        ),
      ]);

  /// Pintasan keyboard desktop; tidak berlaku selagi mengetik.
  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent || !node.hasPrimaryFocus || _drawing != null) return KeyEventResult.ignored;
    final ctrl = HardwareKeyboard.instance.isControlPressed;
    final clip = _editor.clip;
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.space) {
      _editor.togglePlay();
    } else if (ctrl && key == LogicalKeyboardKey.keyZ) {
      _editor.run({'cmd': 'undo'});
    } else if (ctrl && key == LogicalKeyboardKey.keyY) {
      _editor.run({'cmd': 'redo'});
    } else if (ctrl && key == LogicalKeyboardKey.keyC && clip != null) {
      _editor.run({'cmd': 'copy', 'ids': _editor.targets});
    } else if (ctrl && key == LogicalKeyboardKey.keyV && _editor.clipboard > 0) {
      _editor.run({'cmd': 'paste', 'at': _editor.playhead});
    } else if (key == LogicalKeyboardKey.delete && _editor.targets.isNotEmpty) {
      _editor.run({'cmd': 'delete', 'ids': _editor.targets});
    } else if (!ctrl && key == LogicalKeyboardKey.keyS && clip != null) {
      _editor.run({'cmd': 'split', 'id': clip.id, 'at': _editor.playhead});
    } else {
      return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: Focus(
        autofocus: true,
        onKeyEvent: _key,
        child: SafeArea(
          child: ListenableBuilder(
            listenable: _editor,
            builder: (context, _) => PopScope(
              canPop: _drawing == null &&
                  !_panelOpen &&
                  !_editor.multiMode &&
                  !_editor.recording &&
                  !_nodes &&
                  !_mixer &&
                  _nodeVideo == null &&
                  _nodeGlobal == null,
              onPopInvokedWithResult: (didPop, _) {
                if (!didPop) _back();
              },
              child: AbsorbPointer(
                absorbing: _editor.busy,
                child: LayoutBuilder(builder: (context, box) {
                  final dockHeight = (box.maxHeight * 0.36).clamp(150.0, 320.0);
                  return Column(children: [
                    if (_editor.busy || _editor.preparing) const LinearProgressIndicator(),
                    if (_nodes) ...[
                      Expanded(child: _canvas()),
                      _transport(),
                      SizedBox(height: 120, child: _timeline()),
                    ] else
                      Expanded(flex: 3, child: _preview()),
                    if (_nodes)
                      const SizedBox.shrink()
                    else if (_nodeGlobal != null)
                      Expanded(
                        flex: 5,
                        child: GradePanel(_editor, NodeGrade(_editor, _nodeGlobal!),
                            key: ValueKey('node-$_nodeGlobal-panel'), onClose: _leaveNode),
                      )
                    else if (_mixer && _drawing == null && !_editor.multiMode)
                      Expanded(
                        flex: 5,
                        child: MixerPanel(_editor, onClose: () => setState(() => _mixer = false)),
                      )
                    else if (_drawing != null)
                      Expanded(flex: 3, child: DrawingPanel(_drawing!, onDone: _finishDrawing))
                    else if (_grading)
                      Expanded(
                        flex: 5,
                        child: GradePanel(_editor, ClipGrade(_editor, _editor.clip!),
                            key: ValueKey('grade-$_panelClip'), onClose: _closePanel),
                      )
                    else ...[
                      _transport(),
                      if (_editor.recording)
                        TextButton.icon(
                          onPressed: _editor.stopRecording,
                          icon: const Icon(Icons.stop_circle, color: Colors.red),
                          label: const Text('Sedang merekam, ketuk untuk selesai'),
                        ),
                      Expanded(flex: 2, child: _timeline()),
                      _dock(dockHeight),
                    ],
                  ]);
                }),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
