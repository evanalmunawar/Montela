// Roda warna dan editor kurva untuk panel grading.
import 'dart:async';
import 'dart:math';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../grade_model.dart';

/// Roda warna: seret (relatif, setengah kepekaan) ke arah warna yang mau
/// ditambah, ketuk dua kali untuk netral.
class ColorWheel extends StatefulWidget {
  const ColorWheel(this.value, this.onChanged, {super.key, required this.size});

  final double size;

  /// x ke kanan, y ke atas, panjang paling besar 1.
  final Offset value;
  final void Function(Offset value, int gesture) onChanged;

  @override
  State<ColorWheel> createState() => _ColorWheelState();
}

class _ColorWheelState extends State<ColorWheel> {
  int _gesture = 0;
  Offset _at = Offset.zero;

  DateTime? _lastDown;

  // Ketuk dua kali dideteksi di sini karena seretan langsung mengambil sentuhan.
  void _down(DragDownDetails d) {
    final now = DateTime.now();
    final again = _lastDown != null && now.difference(_lastDown!) < kDoubleTapTimeout;
    _lastDown = now;
    _gesture = now.millisecondsSinceEpoch;
    _at = again ? Offset.zero : widget.value;
    if (again) widget.onChanged(Offset.zero, _gesture);
  }

  void _move(DragUpdateDetails d) {
    var next = _at + Offset(d.delta.dx, -d.delta.dy) / widget.size;
    if (next.distance > 1) next = next / next.distance;
    _at = next;
    widget.onChanged(next, _gesture);
  }

  @override
  Widget build(BuildContext context) => RawGestureDetector(
        gestures: {
          _EagerPan: GestureRecognizerFactoryWithHandlers<_EagerPan>(
            _EagerPan.new,
            (r) => r
              ..onDown = _down
              ..onUpdate = _move,
          ),
        },
        child: CustomPaint(size: Size.square(widget.size), painter: _WheelPainter(widget.value)),
      );
}

/// Seretan yang langsung menang, supaya daftar di luarnya tidak ikut bergulir.
class _EagerPan extends PanGestureRecognizer {
  @override
  void addAllowedPointer(PointerDownEvent event) {
    super.addAllowedPointer(event);
    resolve(GestureDisposition.accepted);
  }
}

class _WheelPainter extends CustomPainter {
  _WheelPainter(this.value);

  final Offset value;

  @override
  void paint(Canvas canvas, Size size) {
    final center = size.center(Offset.zero);
    final radius = size.width / 2;
    final area = Rect.fromCircle(center: center, radius: radius);
    // Searah jarum jam di layar = hue berkurang (sumbu y layar ke bawah).
    canvas.drawCircle(
      center,
      radius,
      Paint()
        ..shader = const SweepGradient(colors: [
          Color(0xFFFF0000),
          Color(0xFFFF00FF),
          Color(0xFF0000FF),
          Color(0xFF00FFFF),
          Color(0xFF00FF00),
          Color(0xFFFFFF00),
          Color(0xFFFF0000),
        ]).createShader(area),
    );
    canvas.drawCircle(
      center,
      radius,
      Paint()..shader = const RadialGradient(colors: [Color(0xFF555555), Color(0x22555555)]).createShader(area),
    );
    final dot = center + Offset(value.dx, -value.dy) * radius;
    canvas.drawCircle(dot, 6, Paint()..color = Colors.white);
    canvas.drawCircle(
      dot,
      6,
      Paint()
        ..style = PaintingStyle.stroke
        ..color = Colors.black,
    );
  }

  @override
  bool shouldRepaint(_WheelPainter old) => old.value != value;
}

/// Kurva nada; titik disimpan 0..1 dengan y ke atas.
class CurveEditor extends StatefulWidget {
  const CurveEditor(this.points, {super.key, required this.size, required this.color, required this.onChanged});

  final double size;

  final List<Offset> points;
  final Color color;
  final void Function(List<Offset> points, int gesture) onChanged;

  @override
  State<CurveEditor> createState() => _CurveEditorState();
}

class _CurveEditorState extends State<CurveEditor> {
  int _gesture = 0;
  int? _held;

  List<Offset> get _points => [...widget.points]..sort((a, b) => a.dx.compareTo(b.dx));

  Offset _valueOf(Offset local) =>
      Offset((local.dx / widget.size).clamp(0.0, 1.0), (1 - local.dy / widget.size).clamp(0.0, 1.0));

  int? _near(Offset value) {
    final points = _points;
    for (var i = 0; i < points.length; i++) {
      if ((points[i] - value).distance < 0.09) return i;
    }
    return null;
  }

  /// Pegang titik terdekat, atau buat titik baru di situ.
  void _grab(Offset local) {
    _gesture = DateTime.now().millisecondsSinceEpoch;
    final value = _valueOf(local);
    _held = _near(value);
    if (_held == null) {
      final points = _points..add(value);
      points.sort((a, b) => a.dx.compareTo(b.dx));
      _held = points.indexOf(value);
      widget.onChanged(points, _gesture);
    }
  }

  void _drag(Offset local) {
    final points = _points;
    final i = _held;
    if (i == null || i >= points.length) return;
    final value = _valueOf(local);
    // Titik tidak boleh melewati tetangganya.
    final low = i == 0 ? 0.0 : points[i - 1].dx + 0.02;
    final high = i == points.length - 1 ? 1.0 : points[i + 1].dx - 0.02;
    points[i] = Offset(value.dx.clamp(low, max(low, high)), value.dy);
    widget.onChanged(points, _gesture);
  }

  void _remove(Offset local) {
    final i = _near(_valueOf(local));
    final points = _points;
    if (i == null || points.length <= 2) return;
    widget.onChanged(points..removeAt(i), DateTime.now().millisecondsSinceEpoch);
  }

  @override
  Widget build(BuildContext context) => RawGestureDetector(
        gestures: {
          _EagerPan: GestureRecognizerFactoryWithHandlers<_EagerPan>(
            _EagerPan.new,
            (r) => r
              ..onDown = ((d) => _grab(d.localPosition))
              ..onUpdate = ((d) => _drag(d.localPosition)),
          ),
        },
        child: GestureDetector(
          onSecondaryTapUp: (d) => _remove(d.localPosition),
          child: Listener(
            onPointerDown: (e) => _pressed(e.localPosition),
            onPointerMove: (e) => _moved(e.localPosition),
            onPointerUp: (_) => _pressed(null),
            onPointerCancel: (_) => _pressed(null),
            child: CustomPaint(size: Size.square(widget.size), painter: _CurvePainter(_points, widget.color)),
          ),
        ),
      );

  // Tekan lama dideteksi sendiri karena pengenal seret sudah mengambil sentuhan.
  Offset? _press;
  Timer? _timer;

  void _pressed(Offset? at) {
    _timer?.cancel();
    _press = at;
    if (at != null) {
      _timer = Timer(const Duration(milliseconds: 600), () {
        if (mounted) _remove(at);
        _held = null;
      });
    }
  }

  void _moved(Offset at) {
    if (_press != null && (at - _press!).distance > 8) _timer?.cancel();
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }
}

class _CurvePainter extends CustomPainter {
  _CurvePainter(this.points, this.color);

  final List<Offset> points;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    Offset screen(Offset p) => Offset(p.dx * size.width, (1 - p.dy) * size.height);
    canvas.drawRect(Offset.zero & size, Paint()..color = Colors.black45);
    final grid = Paint()..color = Colors.white12;
    for (var i = 1; i < 4; i++) {
      final v = size.width * i / 4;
      canvas.drawLine(Offset(v, 0), Offset(v, size.height), grid);
      canvas.drawLine(Offset(0, v), Offset(size.width, v), grid);
    }
    final table = curveSamples(points, 64);
    final path = Path();
    for (var i = 0; i < table.length; i++) {
      final at = screen(Offset(i / (table.length - 1), table[i]));
      i == 0 ? path.moveTo(at.dx, at.dy) : path.lineTo(at.dx, at.dy);
    }
    canvas.drawPath(
      path,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2
        ..color = color,
    );
    for (final p in points) {
      canvas.drawCircle(screen(p), 5, Paint()..color = color);
    }
  }

  @override
  bool shouldRepaint(_CurvePainter old) => true;
}
