// Bentuk siap pakai (path di kotak 100x100).
import 'package:flutter/material.dart';

import 'project.dart';
import 'svg_path.dart';
import 'widgets.dart';

const _square = 'M 0 0 L 100 0 L 100 100 L 0 100 Z';

/// nama: (path, lebar, garis saja)
const _presets = <String, (String, double, bool)>{
  'Lingkaran': (
    'M 50 0 C 77.6 0 100 22.4 100 50 C 100 77.6 77.6 100 50 100 C 22.4 100 0 77.6 0 50 C 0 22.4 22.4 0 50 0 Z',
    1,
    false
  ),
  'Kotak': (_square, 1, false),
  'Kotak tumpul': (
    'M 18 0 L 82 0 Q 100 0 100 18 L 100 82 Q 100 100 82 100 L 18 100 Q 0 100 0 82 L 0 18 Q 0 0 18 0 Z',
    1,
    false
  ),
  'Segitiga': ('M 50 5 L 98 90 L 2 90 Z', 1, false),
  'Belah ketupat': ('M 50 0 L 95 50 L 50 100 L 5 50 Z', 1, false),
  'Segi lima': ('M 50 2 L 98 37 L 80 95 L 20 95 L 2 37 Z', 1, false),
  'Segi enam': ('M 50 0 L 93 25 L 93 75 L 50 100 L 7 75 L 7 25 Z', 1, false),
  'Bintang': ('M 50 2 L 61 36 L 98 36 L 68 58 L 79 93 L 50 72 L 21 93 L 32 58 L 2 36 L 39 36 Z', 1, false),
  'Hati': (
    'M 50 92 C 20 70 2 52 2 31 C 2 16 14 6 27 6 C 37 6 45 12 50 21 C 55 12 63 6 73 6 C 86 6 98 16 98 31 C 98 52 80 70 50 92 Z',
    1,
    false
  ),
  'Plus': ('M 35 0 L 65 0 L 65 35 L 100 35 L 100 65 L 65 65 L 65 100 L 35 100 L 35 65 L 0 65 L 0 35 L 35 35 Z', 1, false),
  'Panah': ('M 0 35 L 55 35 L 55 12 L 100 50 L 55 88 L 55 65 L 0 65 Z', 1, false),
  'Garis lurus': ('M 0 50 L 100 50', 3, true),
  'Garis lengkung': ('M 0 80 C 25 0 75 0 100 80', 2, true),
  'Garis': ('M 0 46 L 100 46 L 100 54 L 0 54 Z', 3, false),
  'Balon chat': (
    'M 12 5 L 88 5 Q 100 5 100 17 L 100 63 Q 100 75 88 75 L 45 75 L 22 96 L 26 75 L 12 75 Q 0 75 0 63 L 0 17 Q 0 5 12 5 Z',
    1,
    false
  ),
  'Petir': ('M 60 0 L 15 58 L 45 58 L 35 100 L 85 38 L 54 38 Z', 1, false),
  'Tetes': ('M 50 0 C 62 22 85 42 85 65 C 85 84 69 100 50 100 C 31 100 15 84 15 65 C 15 42 38 22 50 0 Z', 1, false),
  'Bulan': ('M 70 4 C 40 0 8 18 8 50 C 8 82 40 100 70 96 C 48 84 38 68 38 50 C 38 32 48 16 70 4 Z', 1, false),
  'Perisai': ('M 50 0 Q 70 10 95 10 L 95 50 Q 92 80 50 100 Q 8 80 5 50 L 5 10 Q 30 10 50 0 Z', 1, false),
  'Awan': ('M 24 80 C 0 80 0 47 24 46 C 24 18 62 10 72 36 C 104 34 108 80 78 80 Z', 1, false),
  'Pita': (_square, 3, false),
  'Kapsul': (
    'M 20 0 L 80 0 C 93 0 100 22 100 50 C 100 78 93 100 80 100 L 20 100 C 7 100 0 78 0 50 C 0 22 7 0 20 0 Z',
    2.5,
    false
  ),
};

/// Dialog pilih bentuk; mengembalikan data bentuk untuk engine.
Future<Json?> pickShape(BuildContext context) => showDialog<Json>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Pilih bentuk'),
        content: SizedBox(
          width: 360,
          height: 360,
          child: GridView.count(crossAxisCount: 4, children: [
            for (final preset in _presets.entries)
              InkWell(
                onTap: () {
                  final (path, stretch, line) = preset.value;
                  Navigator.pop<Json>(context, {
                    'path': path,
                    'size': 0.35,
                    'stretch': stretch,
                    'rotation': 0.0,
                    'fill': line ? null : rgbaOf(0xFFFFFFFF),
                    'stroke': line ? {'color': rgbaOf(0xFFFFFFFF), 'width': 0.04} : null,
                    'cap': 'Round',
                    'join': 'Round',
                    'start_end': 'None',
                    'end_end': 'None',
                  });
                },
                child: Tooltip(
                  message: preset.key,
                  child: Padding(padding: const EdgeInsets.all(14), child: CustomPaint(painter: _ShapePainter(preset.value.$1))),
                ),
              ),
          ]),
        ),
        actions: [TextButton(onPressed: () => Navigator.pop(context), child: const Text('Tutup'))],
      ),
    );

class _ShapePainter extends CustomPainter {
  _ShapePainter(this.data);

  final String data;

  @override
  void paint(Canvas canvas, Size size) {
    final path = parsePath(data, (p) => Offset(p.dx * size.width / 100, p.dy * size.height / 100));
    final paint = Paint()..color = Colors.white;
    if (!data.endsWith('Z')) {
      paint
        ..style = PaintingStyle.stroke
        ..strokeWidth = 4;
    }
    canvas.drawPath(path, paint);
  }

  @override
  bool shouldRepaint(_ShapePainter old) => old.data != data;
}
