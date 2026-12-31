// Gambar bebas, pen, dan edit titik bentuk. Koordinat dalam pixel video.
import 'dart:math';

import 'package:flutter/material.dart';

import 'controller.dart';
import 'project.dart';
import 'svg_path.dart';
import 'widgets.dart';

class Drawing extends ChangeNotifier {
  Drawing({required this.pen, required this.width, required this.height, this.clip, this.pose})
      : lineWidth = min(width, height) * 0.012,
        cursor = Offset(width / 2, height / 2);

  /// Siapkan edit titik klip bentuk; null kalau bentuknya coretan.
  static Drawing? edit(EditorController editor, ClipView clip, Json pose) {
    final shape = clip.shape;
    if (shape == null) return null;
    final drawing = Drawing(
        pen: true, width: editor.project.width.toDouble(), height: editor.project.height.toDouble(), clip: clip, pose: pose);
    double value(String key, double fallback) => (shape[key] as num?)?.toDouble() ?? fallback;
    final box = value('size', 0.35) * drawing.side;
    final stretch = value('stretch', 1);
    final angle = value('rotation', 0) * pi / 180;
    final parsed = parseNodes(shape['path'] as String, (p) {
      final x = (p.dx - 50) * box * stretch / 100, y = (p.dy - 50) * box / 100;
      return drawing.center + Offset(x * cos(angle) - y * sin(angle), x * sin(angle) + y * cos(angle));
    });
    if (parsed == null) return null;
    drawing.nodes.addAll(parsed.$1);
    drawing.closed = parsed.$2;
    drawing.adding = false;
    final stroke = shape['stroke'] as Json?;
    drawing.color = argbFrom(shape['fill']) ?? argbFrom(stroke?['color']) ?? drawing.color;
    drawing.lineWidth = ((stroke?['width'] as num?)?.toDouble() ?? 0.04) * box;
    return drawing;
  }

  final bool pen;
  final double width;
  final double height;

  /// Klip yang sedang diedit; null = bentuk baru.
  final ClipView? clip;

  /// Posisi klip itu di video.
  final Json? pose;

  final List<Node> nodes = [];
  final List<List<Offset>> strokes = [];
  bool closed = false;
  int color = 0xFFFFFFFF;
  double lineWidth;

  /// Bidikan pen, digerakkan lewat touchpad.
  Offset cursor;
  bool curved = false;

  /// true: touchpad menaruh titik; false: menggeser yang dipilih di strip.
  bool adding = true;

  /// Yang dipilih di strip: titik ke-`selected`, gagangnya (-1 masuk, 1 keluar) atau titiknya (0).
  int selected = 0;
  int part = 0;

  /// Dinaikkan kalau strip perlu digulir ke pilihan.
  int jumps = 0;

  /// Perbesaran tampilan preview saat memakai pen (tidak mengubah klip).
  final view = TransformationController();
  double get zoom => view.value.getMaxScaleOnAxis();

  bool get filled => clip != null ? clip!.shape?['fill'] != null : pen && closed && nodes.length > 2;
  bool get stroked => clip != null ? clip!.shape?['stroke'] != null : !filled;

  double get side => min(width, height);
  Offset get center => Offset(width / 2, height / 2);
  bool get isEmpty => pen ? nodes.length < 2 : strokes.isEmpty;

  double _number(String key, double fallback) => (pose?[key] as num?)?.toDouble() ?? fallback;

  /// Titik di ruang bentuk ke titik di video.
  Offset toVideo(Offset p) {
    if (pose == null) return p;
    final s = _number('scale', 1), a = _number('rotation', 0) * pi / 180;
    final d = (p - center) * s;
    return Offset(_number('x', 0), _number('y', 0)) +
        center * s +
        Offset(d.dx * cos(a) - d.dy * sin(a), d.dx * sin(a) + d.dy * cos(a));
  }

  Offset fromVideo(Offset p) {
    if (pose == null) return p;
    final s = _number('scale', 1), a = -_number('rotation', 0) * pi / 180;
    final d = p - Offset(_number('x', 0), _number('y', 0)) - center * s;
    return center + Offset(d.dx * cos(a) - d.dy * sin(a), d.dx * sin(a) + d.dy * cos(a)) / max(s, 0.001);
  }

  /// Coretan bebas: `video` = posisi jari dalam pixel video.
  void down(Offset video) {
    strokes.add([fromVideo(video)]);
    notifyListeners();
  }

  void move(Offset video) {
    strokes.last.add(fromVideo(video));
    notifyListeners();
  }

  void removeStroke() {
    if (strokes.isNotEmpty) strokes.removeLast();
    notifyListeners();
  }

  /// Daftar titik dan gagang, berurutan sepanjang path.
  List<(int, int)> get parts => [
        for (var i = 0; i < nodes.length; i++) ...[
          if (closed || i > 0) (i, -1),
          (i, 0),
          if (closed || i < nodes.length - 1) (i, 1),
        ],
      ];

  void select(int node, int kind) {
    selected = node;
    part = kind;
    jumps++;
    notifyListeners();
  }

  Offset? _neighbour(int i) {
    if (closed && nodes.length > 2) return nodes[i % nodes.length].at;
    return i < 0 || i >= nodes.length ? null : nodes[i].at;
  }

  void _refreshAuto() {
    for (var i = 0; i < nodes.length; i++) {
      if (nodes[i].auto) nodes[i].smoothBetween(_neighbour(i - 1), _neighbour(i + 1));
    }
  }

  void moveCursor(Offset delta) {
    final next = cursor + delta;
    cursor = Offset(next.dx.clamp(0, width), next.dy.clamp(0, height));
    notifyListeners();
  }

  void addAtCursor() {
    if (closed) return;
    nodes.add(Node(fromVideo(cursor))
      ..type = curved ? NodeType.smooth : NodeType.cusp
      ..auto = curved);
    _refreshAuto();
    notifyListeners();
  }

  /// Geser titik atau gagang terpilih sejauh `delta` pixel video.
  void drag(Offset delta) {
    if (selected < 0 || selected >= nodes.length) return;
    // Geseran dibawa ke koordinat bentuk (balik putaran dan ukuran klip).
    final angle = -_number('rotation', 0) * pi / 180;
    final d = Offset(delta.dx * cos(angle) - delta.dy * sin(angle), delta.dx * sin(angle) + delta.dy * cos(angle)) /
        max(_number('scale', 1), 0.001);
    final node = nodes[selected];
    if (part == 0) {
      node.move(d);
      _refreshAuto();
    } else {
      node.moveHandle(part == 1, (part == 1 ? node.outHandle : node.inHandle) + d);
    }
    notifyListeners();
  }

  void toggleClosed() {
    closed = !closed;
    _refreshAuto();
    select(selected, 0);
  }

  void setType(NodeType type) {
    if (selected >= nodes.length) return;
    final node = nodes[selected];
    if (type != NodeType.cusp) {
      if (node.inHandle == node.at && node.outHandle == node.at) {
        node.smoothBetween(_neighbour(selected - 1), _neighbour(selected + 1));
      } else {
        // Sejajarkan kedua gagang mengikuti arah gagang keluar.
        final arm = node.outHandle != node.at ? node.outHandle - node.at : node.at - node.inHandle;
        final unit = arm / arm.distance;
        var before = (node.inHandle - node.at).distance;
        var after = (node.outHandle - node.at).distance;
        if (type == NodeType.symmetric) before = after = (before + after) / 2;
        node.inHandle = node.at - unit * before;
        node.outHandle = node.at + unit * after;
      }
    }
    node.type = type;
    node.auto = false;
    notifyListeners();
  }

  /// Luruskan garis di kedua sisi titik terpilih.
  void straighten() {
    if (selected >= nodes.length) return;
    void fold(int i, {bool before = false, bool after = false}) {
      if (closed) i %= nodes.length;
      if (i < 0 || i >= nodes.length) return;
      final node = nodes[i];
      if (before) node.inHandle = node.at;
      if (after) node.outHandle = node.at;
      node.type = NodeType.cusp;
      node.auto = false;
    }

    fold(selected, before: true, after: true);
    // Gagang tetangga yang menghadap titik ini ikut dilipat.
    fold(selected - 1, after: true);
    fold(selected + 1, before: true);
    notifyListeners();
  }

  /// Titik baru di tengah garis sesudah titik terpilih, tanpa mengubah bentuk (de Casteljau).
  void insert() {
    if (nodes.length < 2) return;
    var i = selected.clamp(0, nodes.length - 1);
    if (!closed && i == nodes.length - 1) i--;
    final a = nodes[i], b = nodes[(i + 1) % nodes.length];
    final Node middle;
    if (a.outHandle == a.at && b.inHandle == b.at) {
      middle = Node((a.at + b.at) / 2);
    } else {
      final p01 = (a.at + a.outHandle) / 2, p12 = (a.outHandle + b.inHandle) / 2, p23 = (b.inHandle + b.at) / 2;
      final left = (p01 + p12) / 2, right = (p12 + p23) / 2;
      middle = Node((left + right) / 2, left, right)..type = NodeType.smooth;
      a.outHandle = p01;
      b.inHandle = p23;
      a.auto = b.auto = false;
    }
    nodes.insert(i + 1, middle);
    select(i + 1, 0);
  }

  void remove(int i) {
    if (i < 0 || i >= nodes.length) return;
    nodes.removeAt(i);
    if (nodes.length < 3) closed = false;
    _refreshAuto();
    select(max(0, min(i, nodes.length - 1)), 0);
  }

  @override
  void dispose() {
    view.dispose();
    super.dispose();
  }

  void update(VoidCallback change) {
    change();
    notifyListeners();
  }

  /// Data path (`M L C Q Z`), tiap titik dipetakan lewat `map`.
  String pathData(Offset Function(Offset) map) {
    String p(Offset o) {
      final q = map(o);
      return '${q.dx.toStringAsFixed(2)} ${q.dy.toStringAsFixed(2)}';
    }

    final out = StringBuffer();
    if (pen) {
      if (nodes.isEmpty) return '';
      out.write('M ${p(nodes.first.at)}');
      final segments = [
        for (var i = 0; i + 1 < nodes.length; i++) (nodes[i], nodes[i + 1]),
        if (closed && nodes.length > 2) (nodes.last, nodes.first),
      ];
      for (final (a, b) in segments) {
        out.write(a.outHandle == a.at && b.inHandle == b.at
            ? ' L ${p(b.at)}'
            : ' C ${p(a.outHandle)} ${p(b.inHandle)} ${p(b.at)}');
      }
      if (closed && nodes.length > 2) out.write(' Z');
    } else {
      // Coretan dihaluskan: kurva lewat titik tengah antar sampel jari.
      for (final stroke in strokes) {
        out.write(' M ${p(stroke.first)}');
        for (var k = 1; k < stroke.length - 1; k++) {
          out.write(' Q ${p(stroke[k])} ${p((stroke[k] + stroke[k + 1]) / 2)}');
        }
        // Ketukan tanpa geser tetap jadi titik.
        out.write(' L ${p(stroke.length == 1 ? stroke.first + const Offset(1, 0) : stroke.last)}');
      }
    }
    return out.toString().trim();
  }

  /// Bentuk jadi (path di kotak 100x100) dan geseran pusatnya dari tengah video.
  (Json, Offset)? build() {
    if (isEmpty) return null;
    final all = pen ? [for (final n in nodes) ...[n.at, n.inHandle, n.outHandle]] : [for (final s in strokes) ...s];
    var low = all.first, high = all.first;
    for (final o in all) {
      low = Offset(min(low.dx, o.dx), min(low.dy, o.dy));
      high = Offset(max(high.dx, o.dx), max(high.dy, o.dy));
    }
    // Garis lurus tidak punya tinggi/lebar; beri ukuran minimal.
    final w = max(high.dx - low.dx, side * 0.03), h = max(high.dy - low.dy, side * 0.03);
    final middle = (low + high) / 2;
    final data = pathData((o) => Offset((o.dx - middle.dx) / w * 100 + 50, (o.dy - middle.dy) / h * 100 + 50));
    final old = clip?.shape;
    final stroke = old?['stroke'] as Json?;
    final Json shape = {
      'cap': 'Round',
      'join': 'Round',
      'start_end': 'None',
      'end_end': 'None',
      ...?old,
      'path': data,
      'size': h / side,
      'stretch': w / h,
      'rotation': 0.0,
      // Bentuk lama mempertahankan warnanya; diatur lewat panel Bentuk.
      'fill': old != null ? old['fill'] : (filled ? rgbaOf(color) : null),
      'stroke': old != null
          ? (stroke == null ? null : {...stroke, 'width': lineWidth / h})
          : (filled ? null : {'color': rgbaOf(color), 'width': lineWidth / h}),
    };
    return (shape, middle - center);
  }
}

/// Lapisan di atas preview. Coretan bebas digambar langsung dengan jari; pen
/// hanya ditampilkan (diatur lewat touchpad) supaya layar bebas untuk zoom.
class DrawingOverlay extends StatelessWidget {
  const DrawingOverlay(this.drawing, {super.key});

  final Drawing drawing;

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, box) {
        final scale = box.maxWidth / drawing.width;
        final paint = CustomPaint(size: Size.infinite, painter: _DrawingPainter(drawing, scale));
        if (drawing.pen) return paint;
        return Listener(
          behavior: HitTestBehavior.opaque,
          onPointerDown: (e) => drawing.down(e.localPosition / scale),
          onPointerMove: (e) => drawing.move(e.localPosition / scale),
          child: paint,
        );
      });
}

class _DrawingPainter extends CustomPainter {
  _DrawingPainter(this.drawing, this.scale) : super(repaint: Listenable.merge([drawing, drawing.view]));

  final Drawing drawing;
  final double scale;

  static const _accent = Color(0xFF7C5CFF);
  static const _teal = Color(0xFF2DD4BF);

  @override
  void paint(Canvas canvas, Size size) {
    Offset screen(Offset o) => drawing.toVideo(o) * scale;
    final path = parsePath(drawing.pathData((o) => o), screen);
    final old = drawing.clip?.shape;
    final stroke = old?['stroke'] as Json?;
    if (drawing.filled) canvas.drawPath(path, Paint()..color = Color(argbFrom(old?['fill']) ?? drawing.color));
    if (drawing.stroked) {
      canvas.drawPath(
        path,
        Paint()
          ..color = Color(argbFrom(stroke?['color']) ?? drawing.color)
          ..style = PaintingStyle.stroke
          ..strokeCap = StrokeCap.round
          ..strokeJoin = StrokeJoin.round
          ..strokeWidth = max(1, drawing.lineWidth * scale),
      );
    }
    if (!drawing.pen) return;
    // Ukuran penanda tetap di layar walau tampilan diperbesar.
    final dot = 4 / drawing.zoom;
    final accent = Paint()
      ..color = _accent
      ..strokeWidth = 1.5 / drawing.zoom;
    final teal = Paint()
      ..color = _teal
      ..strokeWidth = 1.5 / drawing.zoom;
    for (final node in drawing.nodes) {
      canvas.drawCircle(screen(node.at), dot, accent);
    }
    if (!drawing.adding) {
      if (drawing.selected >= drawing.nodes.length) return;
      final node = drawing.nodes[drawing.selected];
      for (final (handle, kind) in [(node.inHandle, -1), (node.outHandle, 1)]) {
        canvas.drawLine(screen(node.at), screen(handle), teal);
        final half = drawing.part == kind ? dot * 1.6 : dot;
        canvas.drawRect(Rect.fromCircle(center: screen(handle), radius: half), teal);
      }
      if (drawing.part == 0) canvas.drawCircle(screen(node.at), dot * 1.8, teal);
    } else if (!drawing.closed) {
      final c = drawing.cursor * scale;
      if (drawing.nodes.isNotEmpty) canvas.drawLine(screen(drawing.nodes.last.at), c, accent);
      canvas.drawLine(c - Offset(dot * 3, 0), c + Offset(dot * 3, 0), accent);
      canvas.drawLine(c - Offset(0, dot * 3), c + Offset(0, dot * 3), accent);
    }
  }

  @override
  bool shouldRepaint(_DrawingPainter old) => true;
}

/// Alat gambar / pen di bawah preview.
class DrawingPanel extends StatelessWidget {
  const DrawingPanel(this.drawing, {super.key, required this.onDone});

  final Drawing drawing;

  /// false = dibatalkan.
  final ValueChanged<bool> onDone;

  List<Widget> _options() {
    final editing = drawing.clip != null;
    final count = drawing.nodes.length;
    return [
      // Warna dan tebal hanya saat membuat; bentuk lama diatur lewat panel Bentuk.
      if (!editing && drawing.adding) ...[
        ColorRow('Warna', drawing.color, (c) => drawing.update(() => drawing.color = c!)),
        PanelSlider('Tebal', drawing.lineWidth, drawing.side * 0.003, drawing.side * 0.08,
            (v, _) => drawing.update(() => drawing.lineWidth = v),
            shown: (v) => (v / drawing.side * 1000).round().toString()),
      ],
      if (!drawing.pen)
        Chips([ActionChip(label: const Text('Urungkan coretan'), onPressed: drawing.strokes.isEmpty ? null : drawing.removeStroke)])
      else ...[
        Chips([
          if (!editing) ...[
            ChoiceChip(
              label: const Text('Taruh titik'),
              selected: drawing.adding,
              onSelected: (_) => drawing.update(() => drawing.adding = true),
            ),
            ChoiceChip(
              label: const Text('Atur titik'),
              selected: !drawing.adding,
              onSelected: count == 0
                  ? null
                  : (_) {
                      drawing.adding = false;
                      drawing.select(count - 1, 0);
                    },
            ),
          ],
          FilterChip(
            label: Text(editing ? 'Tutup' : 'Tutup & isi'),
            selected: drawing.closed,
            onSelected: count > 2 ? (_) => drawing.toggleClosed() : null,
          ),
        ]),
        if (drawing.adding)
          Chips([
            ChoiceChip(
              label: const Text('Tajam'),
              selected: !drawing.curved,
              onSelected: (_) => drawing.update(() => drawing.curved = false),
            ),
            ChoiceChip(
              label: const Text('Lengkung'),
              selected: drawing.curved,
              onSelected: (_) => drawing.update(() => drawing.curved = true),
            ),
            ActionChip(label: const Text('Hapus titik'), onPressed: count == 0 ? null : () => drawing.remove(count - 1)),
          ])
        else
          Chips([
            for (final (type, label) in const [
              (NodeType.cusp, 'Tajam'),
              (NodeType.smooth, 'Halus'),
              (NodeType.symmetric, 'Simetris'),
            ])
              ChoiceChip(
                label: Text(label),
                selected: drawing.selected < count && drawing.nodes[drawing.selected].type == type,
                onSelected: (_) => drawing.setType(type),
              ),
            ActionChip(label: const Text('Lurus'), onPressed: drawing.straighten),
            ActionChip(label: const Text('+ Titik'), onPressed: count > 1 ? drawing.insert : null),
            ActionChip(label: const Text('− Titik'), onPressed: count > 2 ? () => drawing.remove(drawing.selected) : null),
          ]),
      ],
    ];
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: drawing,
        builder: (context, _) => LayoutBuilder(
          builder: (context, box) => Padding(
            padding: const EdgeInsets.fromLTRB(12, 0, 12, 8),
            child: Column(children: [
              Row(children: [
                TextButton(onPressed: () => onDone(false), child: const Text('Batal')),
                Expanded(
                  child: Text(
                    drawing.clip != null ? 'Edit titik' : (drawing.pen ? 'Pen' : 'Gambar di preview'),
                    textAlign: TextAlign.center,
                  ),
                ),
                FilledButton(onPressed: drawing.isEmpty ? null : () => onDone(true), child: const Text('Selesai')),
              ]),
              // Touchpad sengaja di luar area gulir supaya geserannya tidak ikut menggulir.
              Expanded(child: SingleChildScrollView(child: Column(children: _options()))),
              if (drawing.pen)
                SizedBox(
                  height: max(90, box.maxHeight * 0.45),
                  child: Row(children: [
                    Expanded(child: _Touchpad(drawing)),
                    if (!drawing.adding) ...[const SizedBox(width: 8), SizedBox(width: 76, child: _PartStrip(drawing))],
                  ]),
                ),
            ]),
          ),
        ),
      );
}

/// Geser untuk menggerakkan bidikan atau pilihan, ketuk untuk menaruh titik.
class _Touchpad extends StatefulWidget {
  const _Touchpad(this.drawing);

  final Drawing drawing;

  @override
  State<_Touchpad> createState() => _TouchpadState();
}

class _TouchpadState extends State<_Touchpad> {
  int? _pointer;
  Offset _moved = Offset.zero;
  bool _dragging = false;

  void _move(Offset delta, double padWidth) {
    final drawing = widget.drawing;
    // Selebar touchpad = selebar kanvas; makin diperbesar makin halus.
    final video = delta * (drawing.width / padWidth / drawing.zoom);
    if (drawing.adding) {
      drawing.moveCursor(video);
    } else {
      drawing.drag(video);
    }
  }

  @override
  Widget build(BuildContext context) {
    final drawing = widget.drawing;
    final theme = Theme.of(context);
    return LayoutBuilder(
      builder: (context, box) => Listener(
        behavior: HitTestBehavior.opaque,
        onPointerDown: (e) {
          if (_pointer != null) return;
          _pointer = e.pointer;
          _moved = Offset.zero;
          _dragging = false;
        },
        onPointerMove: (e) {
          if (e.pointer != _pointer) return;
          _moved += e.delta;
          if (_dragging) {
            _move(e.delta, box.maxWidth);
          } else if (_moved.distance > 6) {
            _dragging = true;
            _move(_moved, box.maxWidth);
          }
        },
        onPointerUp: (e) {
          if (e.pointer != _pointer) return;
          _pointer = null;
          if (!_dragging && drawing.adding) drawing.addAtCursor();
        },
        onPointerCancel: (e) {
          if (e.pointer == _pointer) _pointer = null;
        },
        child: Container(
          alignment: Alignment.center,
          padding: const EdgeInsets.all(12),
          decoration: BoxDecoration(
            color: theme.colorScheme.surfaceContainerHighest,
            borderRadius: BorderRadius.circular(16),
          ),
          child: Text(
            drawing.adding ? 'Geser untuk membidik, ketuk untuk menaruh titik' : 'Geser untuk memindahkan yang dipilih',
            textAlign: TextAlign.center,
            style: theme.textTheme.labelSmall,
          ),
        ),
      ),
    );
  }
}

/// Daftar titik dan gagang; yang berada di tengah strip = yang dipilih.
class _PartStrip extends StatefulWidget {
  const _PartStrip(this.drawing);

  final Drawing drawing;

  @override
  State<_PartStrip> createState() => _PartStripState();
}

class _PartStripState extends State<_PartStrip> {
  late final FixedExtentScrollController _scroll = FixedExtentScrollController(initialItem: _index);
  late int _jumps = widget.drawing.jumps;

  int get _index => max(0, widget.drawing.parts.indexOf((widget.drawing.selected, widget.drawing.part)));

  @override
  void didUpdateWidget(_PartStrip old) {
    super.didUpdateWidget(old);
    if (_jumps == widget.drawing.jumps) return;
    _jumps = widget.drawing.jumps;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _scroll.hasClients) _scroll.jumpToItem(_index);
    });
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final drawing = widget.drawing;
    final colors = Theme.of(context).colorScheme;
    final parts = drawing.parts;
    return DecoratedBox(
      decoration: BoxDecoration(color: colors.surfaceContainerHighest, borderRadius: BorderRadius.circular(16)),
      child: ListWheelScrollView(
        controller: _scroll,
        itemExtent: 36,
        diameterRatio: 8,
        physics: const FixedExtentScrollPhysics(),
        onSelectedItemChanged: (i) {
          final now = drawing.parts;
          if (i < 0 || i >= now.length) return;
          drawing.update(() {
            drawing.selected = now[i].$1;
            drawing.part = now[i].$2;
          });
        },
        children: [
          for (final (i, (node, kind)) in parts.indexed)
            GestureDetector(
              onTap: () => _scroll.animateToItem(i, duration: const Duration(milliseconds: 200), curve: Curves.easeOut),
              child: Container(
                alignment: Alignment.center,
                margin: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                decoration: BoxDecoration(
                  color: node == drawing.selected && kind == drawing.part ? const Color(0xFF2DD4BF) : null,
                  borderRadius: BorderRadius.circular(16),
                ),
                child: Text(switch (kind) { -1 => '◁ □', 1 => '□ ▷', _ => '● ${node + 1}' }),
              ),
            ),
        ],
      ),
    );
  }
}
