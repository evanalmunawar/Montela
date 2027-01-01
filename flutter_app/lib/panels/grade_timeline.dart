// Timeline penanda grading: satu baris gabungan dan satu baris per node.
import 'dart:math';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../params.dart';

const _gutter = 44.0;
const _pad = 12.0;
const _rulerHeight = 28.0;
const _minRow = 36.0;
const _maxRow = 52.0;

/// Baris penanda; `id` null = semua node.
typedef KeyRow = ({String? id, Widget label, List<int> times, bool active});

class KeyTimeline extends StatefulWidget {
  const KeyTimeline({
    super.key,
    required this.duration,
    required this.at,
    required this.rows,
    required this.onSeek,
    required this.onDragStart,
    required this.onDrag,
    required this.onDelete,
    required this.onRow,
  });

  /// Panjang klip dan posisi playhead di dalamnya (mikrodetik).
  final int duration;
  final int at;
  final List<KeyRow> rows;
  final ValueChanged<int> onSeek;

  /// Penanda di `time` pada baris `id` mulai digeser, lalu digeser ke `to`.
  final void Function(String? id, int time) onDragStart;
  final ValueChanged<int> onDrag;
  final void Function(String? id, int time) onDelete;
  final ValueChanged<String> onRow;

  @override
  State<KeyTimeline> createState() => _KeyTimelineState();
}

class _KeyTimelineState extends State<KeyTimeline> {
  /// Sedang menggeser penanda (bukan playhead).
  bool _moving = false;

  int _timeAt(double x, double width) =>
      (((x - _pad) / max(1.0, width - 2 * _pad)).clamp(0.0, 1.0) * widget.duration).round();

  int? _keyNear(KeyRow row, double x, double width) {
    int? best;
    var distance = 24.0;
    for (final t in row.times) {
      final d = (x - _pad - t / max(1, widget.duration) * (width - 2 * _pad)).abs();
      if (d < distance) {
        best = t;
        distance = d;
      }
    }
    return best;
  }

  Widget _track(KeyRow? row, double height, {bool ruler = false}) {
    final color = Theme.of(context).colorScheme;
    return LayoutBuilder(builder: (context, box) {
      final width = box.maxWidth;
      return GestureDetector(
        behavior: HitTestBehavior.opaque,
        dragStartBehavior: DragStartBehavior.down,
        onTapUp: (d) {
          final key = row == null ? null : _keyNear(row, d.localPosition.dx, width);
          final id = row?.id;
          if (id != null) widget.onRow(id);
          widget.onSeek(key ?? _timeAt(d.localPosition.dx, width));
        },
        onLongPressStart: (d) {
          final key = row == null ? null : _keyNear(row, d.localPosition.dx, width);
          if (key != null) widget.onDelete(row!.id, key);
        },
        onHorizontalDragStart: (d) {
          final key = row == null ? null : _keyNear(row, d.localPosition.dx, width);
          _moving = key != null;
          if (key != null) {
            widget.onDragStart(row!.id, key);
          } else {
            widget.onSeek(_timeAt(d.localPosition.dx, width));
          }
        },
        onHorizontalDragUpdate: (d) {
          final time = _timeAt(d.localPosition.dx, width);
          _moving ? widget.onDrag(time) : widget.onSeek(time);
        },
        child: CustomPaint(
          size: Size(width, height),
          painter: _TrackPainter(
            duration: widget.duration,
            at: widget.at,
            times: row?.times,
            ruler: ruler,
            label: Theme.of(context).textTheme.labelSmall!.copyWith(color: Colors.white60),
            key_: row?.active == true ? color.primary : Colors.white70,
          ),
        ),
      );
    });
  }

  Widget _row(KeyRow row, double height) {
    final color = Theme.of(context).colorScheme;
    return Container(
      key: ValueKey(row.id ?? ''),
      height: height,
      color: row.active ? color.primary.withValues(alpha: 0.12) : null,
      child: Row(children: [
        SizedBox(
          width: _gutter,
          height: height,
          child: InkWell(
            onTap: row.id == null ? null : () => widget.onRow(row.id!),
            child: Center(child: row.label),
          ),
        ),
        Expanded(child: _track(row, height)),
      ]),
    );
  }

  Widget _blank(double height, {bool ruler = false}) => Row(children: [
        const SizedBox(width: _gutter),
        Expanded(child: _track(null, height, ruler: ruler)),
      ]);

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, box) {
        final space = max(0.0, box.maxHeight - _rulerHeight);
        final height = (space / max(1, widget.rows.length)).clamp(_minRow, _maxRow);
        final fits = height * widget.rows.length <= space;
        return Stack(children: [
          Column(children: [
            _blank(_rulerHeight, ruler: true),
            if (fits) ...[
              for (final r in widget.rows) _row(r, height),
              // Ruang sisa tetap bisa dipakai menggeser playhead.
              Expanded(child: _blank(double.infinity)),
            ] else
              Expanded(
                child: ListView(padding: EdgeInsets.zero, children: [for (final r in widget.rows) _row(r, height)]),
              ),
          ]),
          Positioned.fill(
            left: _gutter,
            child: IgnorePointer(
              child: CustomPaint(painter: _HeadPainter(widget.duration, widget.at, Theme.of(context).colorScheme.error)),
            ),
          ),
        ]);
      });
}

double _xOf(num time, int duration, double width) => _pad + time / max(1, duration) * (width - 2 * _pad);

class _HeadPainter extends CustomPainter {
  _HeadPainter(this.duration, this.at, this.color);

  final int duration;
  final int at;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final x = _xOf(at, duration, size.width);
    final paint = Paint()
      ..color = color
      ..strokeWidth = 2;
    canvas.drawCircle(Offset(x, 8), 7, paint);
    canvas.drawLine(Offset(x, 8), Offset(x, size.height), paint);
  }

  @override
  bool shouldRepaint(_HeadPainter old) => true;
}

class _TrackPainter extends CustomPainter {
  _TrackPainter({required this.duration, required this.at, required this.times, required this.ruler, required this.label, required this.key_});

  final int duration;
  final int at;
  final List<int>? times;
  final bool ruler;
  final TextStyle label;
  final Color key_;

  @override
  void paint(Canvas canvas, Size size) {
    double x(num t) => _xOf(t, duration, size.width);
    final line = Paint()..color = Colors.white24;
    final middle = size.height / 2;
    if (ruler) {
      // Angka detik, dijarangkan supaya tidak bertumpuk.
      final seconds = duration / 1000000;
      final step = max(1, (seconds * 44 / max(1.0, size.width)).ceil());
      for (var s = 0; s <= seconds; s += step) {
        final at = x(s * 1000000);
        canvas.drawLine(Offset(at, size.height - 6), Offset(at, size.height), line);
        final text = TextPainter(
          text: TextSpan(text: '${s}s', style: label),
          textDirection: TextDirection.ltr,
        )..layout();
        text.paint(canvas, Offset((at - text.width / 2).clamp(0.0, max(0.0, size.width - text.width)), 6));
      }
      return;
    }
    final keys = times;
    if (keys == null) return;
    canvas.drawLine(Offset(_pad, middle), Offset(size.width - _pad, middle), line);
    for (final t in keys) {
      final r = (t - at).abs() <= keySnap ? 11.0 : 9.0;
      final c = Offset(x(t), middle);
      canvas.drawPath(
        Path()
          ..moveTo(c.dx, c.dy - r)
          ..lineTo(c.dx + r, c.dy)
          ..lineTo(c.dx, c.dy + r)
          ..lineTo(c.dx - r, c.dy)
          ..close(),
        Paint()..color = key_,
      );
    }
  }

  @override
  bool shouldRepaint(_TrackPainter old) => true;
}
