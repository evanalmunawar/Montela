// Gambar bebas, pen, dan edit titik bentuk. Koordinat dalam pixel video.
import 'dart:math';

import 'package:flutter/material.dart';

import 'controller.dart';
import 'project.dart';
import 'svg_path.dart';
import 'widgets.dart';

class Drawing extends ChangeNotifier {
  Drawing({required this.pen, required this.width, required this.height, this.clip, this.pose})
      : lineWidth = min(width, height) * 0.01;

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
    final stroke = shape['stroke'] as Json?;
    drawing.filled = shape['fill'] != null;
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
  bool filled = false;
  int color = 0xFFFFFFFF;
  double lineWidth;
  int selected = -1;

  /// 0 titik, -1 pegangan masuk, 1 pegangan keluar, 2 titik baru.
  int _part = 0;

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

  /// `reach` = radius sentuh dalam pixel video.
  void down(Offset video, double reach) {
    final p = fromVideo(video);
    if (!pen) {
      strokes.add([p]);
    } else {
      bool hit(Offset o) => (toVideo(o) - video).distance <= reach;
      if (selected >= 0 && nodes[selected].smooth && hit(nodes[selected].outHandle)) {
        _part = 1;
      } else if (selected >= 0 && nodes[selected].smooth && hit(nodes[selected].inHandle)) {
        _part = -1;
      } else {
        final found = nodes.indexWhere((n) => hit(n.at));
        if (found >= 0) {
          selected = found;
          _part = 0;
        } else {
          nodes.add(Node(p));
          selected = nodes.length - 1;
          _part = 2;
        }
      }
    }
    notifyListeners();
  }

  void move(Offset video) {
    final p = fromVideo(video);
    if (!pen) {
      strokes.last.add(p);
    } else if (selected >= 0) {
      final node = nodes[selected];
      switch (_part) {
        case 0:
          node.move(p - node.at);
        case 1:
          node.outHandle = p;
        case -1:
          node.inHandle = p;
        default:
          // Titik baru yang ditarik menjadi titik lengkung.
          node.outHandle = p;
          node.inHandle = node.at * 2 - p;
      }
    }
    notifyListeners();
  }

  void toggleClosed() {
    closed = !closed;
    notifyListeners();
  }

  void toggleFilled() {
    filled = !filled;
    notifyListeners();
  }

  void toggleSmooth() {
    if (selected < 0) return;
    final node = nodes[selected];
    if (node.smooth) {
      node.inHandle = node.outHandle = node.at;
    } else {
      final before = nodes[(selected - 1 + nodes.length) % nodes.length].at;
      final after = nodes[(selected + 1) % nodes.length].at;
      final handle = (after - before) / 6;
      node.inHandle = node.at - handle;
      node.outHandle = node.at + handle;
    }
    notifyListeners();
  }

  /// Sisipkan titik di tengah segmen sesudah titik terpilih.
  void insert() {
    if (selected < 0 || nodes.length < 2) return;
    final a = nodes[selected], b = nodes[(selected + 1) % nodes.length];
    nodes.insert(selected + 1, Node((a.at + a.outHandle * 3 + b.inHandle * 3 + b.at) / 8));
    selected++;
    notifyListeners();
  }

  void removeLast() {
    if (!pen) {
      if (strokes.isNotEmpty) strokes.removeLast();
    } else if (nodes.isNotEmpty) {
      nodes.removeAt(selected >= 0 ? selected : nodes.length - 1);
      selected = nodes.length - 1;
    }
    notifyListeners();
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
    final filledNow = pen && filled;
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
      'fill': filledNow ? rgbaOf(color) : null,
      'stroke': filledNow && stroke == null
          ? null
          : {'color': filledNow ? stroke!['color'] : rgbaOf(color), 'width': lineWidth / h},
    };
    return (shape, middle - center);
  }
}

/// Lapisan di atas preview: menampilkan titik dan menangkap coretan.
class DrawingOverlay extends StatelessWidget {
  const DrawingOverlay(this.drawing, {super.key});

  final Drawing drawing;

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, box) {
        final scale = box.maxWidth / drawing.width;
        return Listener(
          behavior: HitTestBehavior.opaque,
          onPointerDown: (e) => drawing.down(e.localPosition / scale, 24 / scale),
          onPointerMove: (e) => drawing.move(e.localPosition / scale),
          child: CustomPaint(size: Size.infinite, painter: _DrawingPainter(drawing, scale)),
        );
      });
}

class _DrawingPainter extends CustomPainter {
  _DrawingPainter(this.drawing, this.scale) : super(repaint: drawing);

  final Drawing drawing;
  final double scale;

  @override
  void paint(Canvas canvas, Size size) {
    Offset screen(Offset o) => drawing.toVideo(o) * scale;
    final path = parsePath(drawing.pathData((o) => o), screen);
    final color = Color(drawing.color);
    if (drawing.pen && drawing.filled) canvas.drawPath(path, Paint()..color = color);
    canvas.drawPath(
      path,
      Paint()
        ..color = color
        ..style = PaintingStyle.stroke
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round
        ..strokeWidth = max(1, drawing.lineWidth * scale),
    );
    if (!drawing.pen) return;
    final line = Paint()
      ..color = const Color(0xFF7C5CFF)
      ..strokeWidth = 1.5;
    for (final (i, node) in drawing.nodes.indexed) {
      if (i == drawing.selected && node.smooth) {
        for (final handle in [node.inHandle, node.outHandle]) {
          canvas.drawLine(screen(node.at), screen(handle), line);
          canvas.drawCircle(screen(handle), 6, line);
        }
      }
      canvas.drawCircle(screen(node.at), 7, Paint()..color = i == drawing.selected ? Colors.amber : Colors.white);
      canvas.drawCircle(screen(node.at), 7, Paint()..style = PaintingStyle.stroke..color = Colors.black);
    }
  }

  @override
  bool shouldRepaint(_DrawingPainter old) => true;
}

class DrawingPanel extends StatelessWidget {
  const DrawingPanel(this.drawing, {super.key, required this.onDone});

  final Drawing drawing;

  /// false = dibatalkan.
  final ValueChanged<bool> onDone;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: drawing,
        builder: (context, _) => ListView(padding: const EdgeInsets.all(8), children: [
          Chips([
            FilledButton(onPressed: () => onDone(true), child: const Text('Selesai')),
            OutlinedButton(onPressed: () => onDone(false), child: const Text('Batal')),
            ActionChip(label: Text(drawing.pen ? 'Hapus titik' : 'Hapus coretan'), onPressed: drawing.removeLast),
            if (drawing.pen) ...[
              ActionChip(label: const Text('Sisipkan titik'), onPressed: drawing.insert),
              ActionChip(label: const Text('Lengkung/sudut'), onPressed: drawing.toggleSmooth),
              FilterChip(label: const Text('Tutup'), selected: drawing.closed, onSelected: (_) => drawing.toggleClosed()),
              FilterChip(label: const Text('Isi warna'), selected: drawing.filled, onSelected: (_) => drawing.toggleFilled()),
            ],
          ]),
          ColorRow('Warna', drawing.color, (c) => drawing.update(() => drawing.color = c!)),
          PanelSlider('Tebal', drawing.lineWidth, drawing.side * 0.002, drawing.side * 0.06,
              (v, _) => drawing.update(() => drawing.lineWidth = v)),
          Text(drawing.pen ? 'Ketuk untuk menambah titik, tarik untuk melengkungkan.' : 'Coret di atas preview.',
              style: Theme.of(context).textTheme.labelSmall),
        ]),
      );
}
