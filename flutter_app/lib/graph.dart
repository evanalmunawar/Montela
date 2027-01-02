// Graf node global: satu node koreksi dipakai banyak video. Garisnya punya dua
// titik: kapan warna mulai datang dan kapan sampai penuh.
import 'dart:async';
import 'dart:convert';
import 'dart:math';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import 'controller.dart';
import 'core.dart';
import 'grade_model.dart';
import 'panels/grade.dart';
import 'panels/grade_nodes.dart';
import 'project.dart';
import 'widgets.dart';

typedef Link = ({String node, int from, int full});

List<Link> linksOf(ClipView clip) => [
      for (final l in (clip.data['ui_links'] as List? ?? const []))
        (
          node: (l as Map)['node'] as String,
          from: (l['from'] as num?)?.toInt() ?? 0,
          full: (l['full'] as num?)?.toInt() ?? 0,
        ),
    ];

bool isVideoNode(ClipView clip) => clip.visual && !clip.rig;

/// Klip yang tersambung ke node `id`, urut waktu.
List<(ClipView, Link)> linkedTo(ProjectView project, String id) => [
      for (final clip in project.clips)
        if (isVideoNode(clip))
          for (final link in linksOf(clip))
            if (link.node == id) (clip, link),
    ]..sort((a, b) => a.$1.start.compareTo(b.$1.start));

void _setLinks(EditorController editor, String clip, List<Link> links, [int? gesture]) => editor.patch({
      'ui_links': links.isEmpty
          ? null
          : [
              for (final l in links) {'node': l.node, 'from': l.from, 'full': l.full}
            ],
    }, gesture: gesture, ids: [clip]);

void _saveGraph(EditorController editor, Json graph, [int? gesture]) {
  final empty = nodesOf(graph).isEmpty && (graph['pos'] as Map? ?? const {}).isEmpty;
  editor.run({'cmd': 'graph', 'graph': empty ? null : graph, 'now': gesture});
}

/// Grading satu node global; penandanya memakai waktu timeline.
class NodeGrade extends GradeSource {
  NodeGrade(this.editor, this.id);

  final EditorController editor;
  final String id;

  @override
  Json get grade {
    final node = nodeById(editor.project.graph ?? const {}, id);
    if (node == null) return emptyGrade();
    return {
      'output': id,
      'nodes': <Json>[
        {
          ...node,
          'inputs': [source],
          'p': node['p'] ?? <String, dynamic>{},
          'curves': node['curves'] ?? <String, dynamic>{},
        },
      ],
    };
  }

  @override
  void save(Json grade, int? gesture) {
    final graph = editor.project.graph;
    final edited = nodesOf(grade).firstOrNull;
    if (graph == null || edited == null) return;
    _saveGraph(
      editor,
      updateNode(graph, id,
          (n) => {...n, 'p': edited['p'], 'curves': edited['curves'], 'off': edited['off'] ?? false}),
      gesture,
    );
  }

  @override
  int get start => 0;

  @override
  int get duration => editor.project.duration;

  @override
  bool get single => true;
}

/// Gambar kecil tiap node. Dirender satu per satu, hanya saat isinya berubah.
class Thumbs extends ChangeNotifier {
  Thumbs(this.core);

  final Core core;
  final Map<String, ui.Image> _images = {};
  final Map<String, String> _keys = {};
  final Map<String, ({String key, String clip, int time, bool globals})> _wanted = {};
  bool _busy = false;
  bool _disposed = false;

  /// Gambar milik `slot`; yang lama dipakai selagi yang baru dirender.
  ui.Image? get(String slot, String key, String clip, int time, {required bool globals}) {
    if (_keys[slot] != key) {
      _wanted[slot] = (key: key, clip: clip, time: time, globals: globals);
      _run();
    }
    return _images[slot];
  }

  Future<void> _run() async {
    if (_busy) return;
    _busy = true;
    while (_wanted.isNotEmpty && !_disposed) {
      final slot = _wanted.keys.first;
      final job = _wanted.remove(slot)!;
      final frame = await core.renderClip(job.clip, job.time, 192, globals: job.globals);
      ui.Image? image;
      if (frame != null) {
        final done = Completer<ui.Image>();
        ui.decodeImageFromPixels(frame.rgba, frame.width, frame.height, ui.PixelFormat.rgba8888, done.complete);
        image = await done.future;
      }
      if (_disposed) {
        image?.dispose();
        return;
      }
      _images.remove(slot)?.dispose();
      if (image != null) _images[slot] = image;
      _keys[slot] = job.key;
      notifyListeners();
    }
    _busy = false;
  }

  @override
  void dispose() {
    _disposed = true;
    for (final image in _images.values) {
      image.dispose();
    }
    super.dispose();
  }
}

const _node = Size(104, 80);
const _rowGap = 92.0;
const _port = 16.0;

/// Titik di garis tidak menempel ke port: 0..1 klip dipetakan ke bagian tengah.
const _low = 0.14;
const _high = 0.82;

class GraphView extends StatefulWidget {
  const GraphView(this.editor, this.thumbs, {super.key, required this.onOpenVideo, required this.onOpenNode});

  final EditorController editor;
  final Thumbs thumbs;
  final ValueChanged<ClipView> onOpenVideo;
  final ValueChanged<String> onOpenNode;

  @override
  State<GraphView> createState() => _GraphViewState();
}

/// Satu garis: klip, sambungan, dan ujung-ujungnya.
typedef _Wire = ({ClipView clip, Link link, Offset a, Offset b});

class _GraphViewState extends State<GraphView> {
  Offset _pan = Offset.zero;

  /// Node yang sedang digeser (kunci dan posisinya).
  String? _moving;
  Offset _movingAt = Offset.zero;

  /// Garis baru yang sedang ditarik dari video.
  String? _from;
  Offset _to = Offset.zero;

  /// Titik garis yang sedang digeser.
  ({String clip, String node, bool full})? _dot;
  Offset _finger = Offset.zero;
  int _gesture = 0;

  Map<String, Offset> _videos = {};
  Map<String, Offset> _nodes = {};
  List<_Wire> _wires = [];

  EditorController get _editor => widget.editor;
  Json get _graph => _editor.project.graph ?? <String, dynamic>{'nodes': <Json>[]};

  void _layout(double width) {
    final clips = _editor.project.clips.where(isVideoNode).toList()
      ..sort((a, b) => a.start != b.start ? a.start.compareTo(b.start) : a.row.compareTo(b.row));
    final saved = _graph['pos'] as Map? ?? const {};
    _videos = {
      for (final (i, clip) in clips.indexed)
        clip.id: switch (saved[clip.id]) {
          [final num x, final num y] => Offset(x.toDouble(), y.toDouble()),
          _ => Offset(12, 12 + i * _rowGap),
        },
    };
    _nodes = {
      for (final (i, node) in nodesOf(_graph).indexed)
        node['id'] as String: node['x'] == null
            ? Offset(max(150, width - _node.width - 12), 58 + i * _rowGap)
            : nodePlace(node),
    };
    final key = _moving;
    if (key != null) {
      if (_videos.containsKey(key)) _videos[key] = _movingAt;
      if (_nodes.containsKey(key)) _nodes[key] = _movingAt;
    }
    _wires = [
      for (final clip in clips)
        for (final link in linksOf(clip))
          if (_nodes[link.node] != null)
            (clip: clip, link: link, a: _out(_videos[clip.id]!), b: _into(_nodes[link.node]!)),
    ];
  }

  Offset _out(Offset node) => node + Offset(_node.width, _node.height / 2);
  Offset _into(Offset node) => node + Offset(0, _node.height / 2);

  static Offset _curve(Offset a, Offset b, double t) {
    final bend = max(40.0, (b.dx - a.dx).abs() / 2);
    final c = a + Offset(bend, 0), d = b - Offset(bend, 0);
    final u = 1 - t;
    return a * (u * u * u) + c * (3 * u * u * t) + d * (3 * u * t * t) + b * (t * t * t);
  }

  static double _place(_Wire wire, int time) =>
      _low + (_high - _low) * (time / max(1, wire.clip.duration)).clamp(0.0, 1.0);

  /// Titik garis di dekat `at` (koordinat kanvas).
  (_Wire, bool)? _dotNear(Offset at) {
    (_Wire, bool)? best;
    var distance = 22.0;
    for (final wire in _wires) {
      for (final full in const [true, false]) {
        final d = (_curve(wire.a, wire.b, _place(wire, full ? wire.link.full : wire.link.from)) - at).distance;
        if (d < distance) {
          distance = d;
          best = (wire, full);
        }
      }
    }
    return best;
  }

  void _panDown(Offset at) {
    final hit = _dotNear(at - _pan);
    _dot = hit == null ? null : (clip: hit.$1.clip.id, node: hit.$1.link.node, full: hit.$2);
    _finger = at - _pan;
    _gesture = DateTime.now().millisecondsSinceEpoch;
  }

  void _panUpdate(Offset delta) {
    final dot = _dot;
    if (dot == null) {
      setState(() => _pan += delta);
      return;
    }
    _finger += delta;
    final wire = _wires.where((w) => w.clip.id == dot.clip && w.link.node == dot.node).firstOrNull;
    if (wire == null) return;
    // Posisi di garis yang paling dekat dengan jari.
    var best = _low;
    for (var i = 0; i <= 60; i++) {
      final t = _low + (_high - _low) * i / 60;
      if ((_curve(wire.a, wire.b, t) - _finger).distance < (_curve(wire.a, wire.b, best) - _finger).distance) {
        best = t;
      }
    }
    final time = ((best - _low) / (_high - _low) * wire.clip.duration).round();
    final old = wire.link;
    // Kedua titik saling mendorong supaya urutannya tetap.
    final next = (
      node: old.node,
      from: dot.full ? min(old.from, time) : time,
      full: dot.full ? time : max(old.full, time),
    );
    _setLinks(_editor, dot.clip, [for (final l in linksOf(wire.clip)) l.node == old.node ? next : l], _gesture);
  }

  void _unlink(Offset at) {
    final hit = _dotNear(at - _pan);
    if (hit == null) return;
    final clip = hit.$1.clip;
    _setLinks(_editor, clip.id, [for (final l in linksOf(clip)) if (l.node != hit.$1.link.node) l]);
    ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('Sambungan dilepas')));
  }

  void _dropWire() {
    final clip = _editor.project.find(_from);
    final target = _nodes.entries.where((e) => (e.value & _node).inflate(20).contains(_to)).firstOrNull;
    setState(() => _from = null);
    if (clip == null || target == null) return;
    final links = linksOf(clip);
    if (links.any((l) => l.node == target.key)) return;
    _setLinks(_editor, clip.id, [...links, (node: target.key, from: 0, full: min(1000000, clip.duration ~/ 4))]);
  }

  void _moveEnd() {
    final key = _moving;
    if (key == null) return;
    final at = _movingAt;
    final graph = _graph;
    setState(() => _moving = null);
    _saveGraph(
      _editor,
      nodeById(graph, key) != null
          ? updateNode(graph, key, (n) => {...n, 'x': at.dx, 'y': at.dy})
          : {
              ...graph,
              'pos': {
                ...?(graph['pos'] as Map?)?.cast<String, dynamic>(),
                key: [at.dx, at.dy],
              },
            },
    );
  }

  void _add(String kind) {
    final graph = _graph;
    _saveGraph(_editor, {
      ...graph,
      'nodes': [
        ...nodesOf(graph),
        <String, dynamic>{
          'id': 'g${DateTime.now().millisecondsSinceEpoch}',
          'kind': kind,
          'p': <String, dynamic>{},
          'curves': <String, dynamic>{},
        },
      ],
    });
  }

  Future<void> _menu(Json node) async {
    final off = node['off'] == true;
    final choice = await showModalBottomSheet<String>(
      context: context,
      builder: (context) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          ListTile(
            leading: Icon(off ? Icons.visibility : Icons.visibility_off),
            title: Text(off ? 'Nyalakan' : 'Matikan'),
            onTap: () => Navigator.pop(context, 'off'),
          ),
          ListTile(
            leading: const Icon(Icons.delete),
            title: const Text('Hapus node'),
            onTap: () => Navigator.pop(context, 'delete'),
          ),
        ]),
      ),
    );
    if (choice == null || !mounted) return;
    final graph = _graph;
    final id = node['id'] as String;
    _saveGraph(
      _editor,
      choice == 'off'
          ? updateNode(graph, id, (n) => {...n, 'off': !off})
          : {
              ...graph,
              'nodes': [for (final n in nodesOf(graph)) if (n['id'] != id) n],
            },
    );
  }

  Widget _box({
    required Key key,
    required String id,
    required Offset at,
    required IconData icon,
    required String label,
    required ui.Image? image,
    required bool linked,
    required VoidCallback onTap,
    VoidCallback? onLongPress,
    bool off = false,
  }) {
    final color = Theme.of(context).colorScheme;
    return Positioned(
      left: at.dx + _pan.dx,
      top: at.dy + _pan.dy,
      width: _node.width,
      height: _node.height,
      child: GestureDetector(
        key: key,
        dragStartBehavior: DragStartBehavior.down,
        onTap: onTap,
        onLongPress: onLongPress,
        onPanStart: (_) => setState(() {
          _moving = id;
          _movingAt = at;
        }),
        onPanUpdate: (d) => setState(() => _movingAt += d.delta),
        onPanEnd: (_) => _moveEnd(),
        child: Opacity(
          opacity: off ? 0.4 : 1,
          child: Container(
            clipBehavior: Clip.antiAlias,
            decoration: BoxDecoration(
              color: color.surfaceContainerHigh,
              borderRadius: BorderRadius.circular(10),
              border: Border.all(color: linked ? color.primary : color.outlineVariant, width: 1.5),
            ),
            child: Column(children: [
              Expanded(
                child: ColoredBox(
                  color: Colors.black,
                  child: SizedBox.expand(
                    child: image == null
                        ? Icon(icon, color: Colors.white54)
                        : RawImage(image: image, fit: BoxFit.contain),
                  ),
                ),
              ),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
                child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
                  Icon(icon, size: 12),
                  const SizedBox(width: 3),
                  Flexible(
                    child: Text(label,
                        maxLines: 1, overflow: TextOverflow.ellipsis, style: Theme.of(context).textTheme.labelSmall),
                  ),
                ]),
              ),
            ]),
          ),
        ),
      ),
    );
  }

  Widget _videoBox(ClipView clip) {
    final time = clip.start + clip.duration ~/ 2;
    final data = {...clip.data}..remove('ui_links');
    return _box(
      key: ValueKey('video-${clip.id}'),
      id: clip.id,
      at: _videos[clip.id]!,
      icon: clip.text != null
          ? Icons.title
          : clip.shape != null
              ? Icons.category
              : clip.kind == 'image'
                  ? Icons.image
                  : Icons.movie,
      label: clip.label,
      image: widget.thumbs.get('v:${clip.id}', '${jsonEncode(data)} $time', clip.id, time, globals: false),
      linked: linksOf(clip).isNotEmpty,
      onTap: () => widget.onOpenVideo(clip),
    );
  }

  Widget _correctionBox(Json node, int number) {
    final id = node['id'] as String;
    final linked = linkedTo(_editor.project, id);
    ui.Image? image;
    if (linked.isNotEmpty) {
      // Contoh hasil: video pertama yang tersambung, setelah warnanya penuh.
      final (clip, link) = linked.first;
      final time = clip.start + min<int>(max<int>(link.full, clip.duration ~/ 2), max<int>(0, clip.duration - 1));
      final look = {...node}
        ..remove('x')
        ..remove('y');
      image = widget.thumbs
          .get('g:$id', '${jsonEncode(look)}${jsonEncode(clip.data)} $time', clip.id, time, globals: true);
    }
    return _box(
      key: ValueKey('node-$id'),
      id: id,
      at: _nodes[id]!,
      icon: nodeIcons[node['kind']] ?? Icons.color_lens,
      label: '${nodeNames[node['kind']]} $number',
      image: image,
      linked: linked.isNotEmpty,
      off: node['off'] == true,
      onTap: () => widget.onOpenNode(id),
      onLongPress: () => _menu(node),
    );
  }

  Widget _portAt(Offset at) {
    final color = Theme.of(context).colorScheme;
    return Positioned(
      left: at.dx + _pan.dx - _port / 2,
      top: at.dy + _pan.dy - _port / 2,
      width: _port,
      height: _port,
      child: IgnorePointer(
        child: DecoratedBox(
          decoration: BoxDecoration(
            shape: BoxShape.circle,
            color: color.primary,
            border: Border.all(color: color.surface, width: 2),
          ),
        ),
      ),
    );
  }

  /// Area tarik di port keluaran video.
  Widget _handle(String clip, Offset at) => Positioned(
        left: at.dx + _pan.dx - 18,
        top: at.dy + _pan.dy - 18,
        width: 36,
        height: 36,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          dragStartBehavior: DragStartBehavior.down,
          onPanStart: (_) => setState(() {
            _from = clip;
            _to = at;
          }),
          onPanUpdate: (d) => setState(() => _to += d.delta),
          onPanEnd: (_) => _dropWire(),
        ),
      );

  @override
  Widget build(BuildContext context) {
    final color = Theme.of(context).colorScheme;
    return ColoredBox(
      color: color.surface,
      child: ClipRect(
        child: ListenableBuilder(
          listenable: widget.thumbs,
          builder: (context, _) => LayoutBuilder(builder: (context, box) {
            _layout(box.maxWidth);
            final nodes = nodesOf(_graph);
            final dot = _dot;
            final from = _videos[_from];
            return Stack(children: [
              Positioned.fill(
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  dragStartBehavior: DragStartBehavior.down,
                  onPanDown: (d) => _panDown(d.localPosition),
                  onPanUpdate: (d) => _panUpdate(d.delta),
                  onPanEnd: (_) => setState(() => _dot = null),
                  onPanCancel: () => _dot = null,
                  onLongPressStart: (d) => _unlink(d.localPosition),
                ),
              ),
              Positioned.fill(
                child: IgnorePointer(
                  child: CustomPaint(
                    painter: _WirePainter(
                      _wires,
                      _pan,
                      from == null ? null : (_out(from), _to),
                      color.outline,
                      color.primary,
                    ),
                  ),
                ),
              ),
              for (final id in _videos.keys) _videoBox(_editor.project.find(id)!),
              for (final (i, node) in nodes.indexed) _correctionBox(node, i + 1),
              for (final p in _videos.values) _portAt(_out(p)),
              for (final p in _nodes.values) _portAt(_into(p)),
              for (final e in _videos.entries) _handle(e.key, _out(e.value)),
              // Waktu titik yang sedang digeser.
              if (dot != null)
                for (final w in _wires)
                  if (w.clip.id == dot.clip && w.link.node == dot.node)
                    _time(w, dot.full ? w.link.full : w.link.from),
              if (nodes.isEmpty || _wires.isEmpty)
                Positioned(
                  left: 12,
                  right: 72,
                  bottom: 16,
                  child: IgnorePointer(
                    child: Text(
                      nodes.isEmpty ? 'Tambah node koreksi' : 'Tarik titik di video ke node koreksi',
                      style: Theme.of(context).textTheme.labelMedium,
                    ),
                  ),
                ),
              Positioned(
                right: 8,
                bottom: 8,
                child: PopupMenuButton<String>(
                  tooltip: 'Tambah node',
                  icon: Icon(Icons.add_circle, size: 40, color: color.primary),
                  onSelected: _add,
                  itemBuilder: (_) => [
                    for (final kind in const ['correct', 'curves'])
                      PopupMenuItem(
                        value: kind,
                        child: ListTile(leading: Icon(nodeIcons[kind]), title: Text(nodeNames[kind]!)),
                      ),
                  ],
                ),
              ),
            ]);
          }),
        ),
      ),
    );
  }

  Widget _time(_Wire wire, int time) {
    final at = _curve(wire.a, wire.b, _place(wire, time)) + _pan;
    return Positioned(
      left: at.dx - 24,
      top: at.dy - 34,
      child: IgnorePointer(
        child: Card(
          margin: EdgeInsets.zero,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
            child: Text(seconds(time / 1e6), style: Theme.of(context).textTheme.labelSmall),
          ),
        ),
      ),
    );
  }
}

/// Garis abu sebelum titik pertama, berubah bertahap, penuh warna sesudah titik kedua.
class _WirePainter extends CustomPainter {
  _WirePainter(this.wires, this.pan, this.drawing, this.grey, this.tint);

  final List<_Wire> wires;
  final Offset pan;
  final (Offset, Offset)? drawing;
  final Color grey;
  final Color tint;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.translate(pan.dx, pan.dy);
    final line = Paint()
      ..strokeWidth = 3
      ..strokeCap = StrokeCap.round;
    for (final wire in wires) {
      final from = _GraphViewState._place(wire, wire.link.from);
      final full = _GraphViewState._place(wire, wire.link.full);
      var last = wire.a;
      for (var i = 1; i <= 48; i++) {
        final t = i / 48;
        final next = _GraphViewState._curve(wire.a, wire.b, t);
        final mix = full > from ? ((t - from) / (full - from)).clamp(0.0, 1.0) : (t < from ? 0.0 : 1.0);
        canvas.drawLine(last, next, line..color = Color.lerp(grey, tint, mix)!);
        last = next;
      }
      // Titik mulai berongga, titik penuh berisi.
      final a = _GraphViewState._curve(wire.a, wire.b, from);
      final b = _GraphViewState._curve(wire.a, wire.b, full);
      canvas.drawCircle(a, 7, Paint()..color = Colors.white);
      canvas.drawCircle(a, 4, Paint()..color = grey);
      canvas.drawCircle(b, 7, Paint()..color = Colors.white);
      canvas.drawCircle(b, 5, Paint()..color = tint);
    }
    final open = drawing;
    if (open != null) canvas.drawLine(open.$1, open.$2, line..color = tint);
  }

  @override
  bool shouldRepaint(_WirePainter old) => true;
}
