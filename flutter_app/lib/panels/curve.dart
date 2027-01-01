// Pilihan kurva antar penanda.
import 'package:flutter/material.dart';

import '../params.dart';
import '../widgets.dart';

/// Tombol kurva; hanya muncul kalau sudah ada penanda.
class CurveChip extends StatelessWidget {
  const CurveChip({super.key, required this.keys_, required this.at, required this.onChange});

  final List<Json> keys_;
  final int at;

  /// `at` null = semua penanda.
  final void Function(int? at, String curve) onChange;

  @override
  Widget build(BuildContext context) {
    if (keys_.length < 2) return const SizedBox.shrink();
    final sorted = [...keys_]..sort((a, b) => (a['at'] as num).compareTo(b['at'] as num));
    // Kurva milik penanda terakhir sebelum playhead.
    final current = sorted.lastWhere((k) => (k['at'] as num) <= at + keySnap, orElse: () => sorted.first);
    final curve = KeyEase.parse(current['curve'] as String? ?? '');
    return IconButton(
      visualDensity: VisualDensity.compact,
      tooltip: 'Kurva: ${curveNames[curve.name]}',
      icon: const Icon(Icons.show_chart),
      onPressed: () => showDialog<void>(
        context: context,
        builder: (_) => _CurveDialog(
          curve,
          (next) => onChange((current['at'] as num).toInt(), next),
          (next) => onChange(null, next),
        ),
      ),
    );
  }
}

class _CurveDialog extends StatefulWidget {
  const _CurveDialog(this.initial, this.onOne, this.onAll);

  final KeyEase initial;
  final ValueChanged<String> onOne;
  final ValueChanged<String> onAll;

  @override
  State<_CurveDialog> createState() => _CurveDialogState();
}

class _CurveDialogState extends State<_CurveDialog> {
  late String _name = widget.initial.name;
  late final List<double> _handles = [...widget.initial.handles];
  late bool _reversed = widget.initial.reversed;

  KeyEase get _curve => KeyEase(_name, _handles, _reversed);

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Kurva gerak'),
      content: SizedBox(
        width: 340,
        child: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            SizedBox(height: 120, width: 200, child: CustomPaint(painter: _CurvePainter(_curve))),
            const SizedBox(height: 8),
            Wrap(spacing: 6, runSpacing: 4, children: [
              for (final entry in curveNames.entries)
                ChoiceChip(
                  label: Text(entry.value),
                  selected: _name == entry.key,
                  onSelected: (_) => setState(() => _name = entry.key),
                ),
              FilterChip(label: const Text('Balik'), selected: _reversed, onSelected: (v) => setState(() => _reversed = v)),
            ]),
            if (_name == 'CUSTOM')
              for (final (i, label) in const ['X1', 'Y1', 'X2', 'Y2'].indexed)
                PanelSlider(label, _handles[i], i.isEven ? 0 : -0.5, i.isEven ? 1 : 1.5,
                    (v, _) => setState(() => _handles[i] = v), shown: percent),
          ]),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () {
            widget.onAll(_curve.toString());
            Navigator.pop(context);
          },
          child: const Text('Semua penanda'),
        ),
        FilledButton(
          onPressed: () {
            widget.onOne(_curve.toString());
            Navigator.pop(context);
          },
          child: const Text('Terapkan'),
        ),
      ],
    );
  }
}

class _CurvePainter extends CustomPainter {
  _CurvePainter(this.curve);

  final KeyEase curve;

  @override
  void paint(Canvas canvas, Size size) {
    // Ruang di atas dan bawah untuk kurva yang melewati batas.
    Offset point(double t) => Offset(t * size.width, size.height * (0.8 - curve.apply(t) * 0.6));
    final grid = Paint()..color = Colors.white24;
    canvas.drawLine(Offset(0, size.height * 0.8), Offset(size.width, size.height * 0.8), grid);
    canvas.drawLine(Offset(0, size.height * 0.2), Offset(size.width, size.height * 0.2), grid);
    final path = Path()..moveTo(point(0).dx, point(0).dy);
    for (var i = 1; i <= 100; i++) {
      final p = point(i / 100);
      path.lineTo(p.dx, p.dy);
    }
    canvas.drawPath(
      path,
      Paint()
        ..color = const Color(0xFF7C5CFF)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2,
    );
  }

  @override
  bool shouldRepaint(_CurvePainter old) => true;
}
