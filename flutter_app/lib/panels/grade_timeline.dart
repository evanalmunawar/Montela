// Timeline penanda grading: satu baris gabungan dan satu baris per node.
import 'dart:math';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../params.dart';

const _gutter = 32.0;
const _pad = 10.0;
const _rowHeight = 24.0;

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
    var distance = 16.0;
    for (final t in row.times) {
      final d = (x - _pad - t / max(1, widget.duration) * (width - 2 * _pad)).abs();
      if (d < distance) {
        best = t;
        distance = d;
      }
    }
    return best;
  }

  Widget _track(KeyRow? row, double height) {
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
            key_: row?.active == true ? color.primary : Colors.white70,
            head: color.error,
          ),
        ),
      );
    });
  }

  Widget _row(KeyRow row) => SizedBox(
        key: ValueKey(row.id ?? ''),
        height: _rowHeight,
        child: Row(children: [
          SizedBox(
            width: _gutter,
            child: InkWell(
              onTap: row.id == null ? null : () => widget.onRow(row.id!),
              child: Center(child: row.label),
            ),
          ),
          Expanded(child: _track(row, _rowHeight)),
        ]),
      );

  @override
  Widget build(BuildContext context) => Column(children: [
        Row(children: [
          const SizedBox(width: _gutter),
          Expanded(child: _track(null, 20)),
        ]),
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: _rowHeight * 3),
          child: ListView(shrinkWrap: true, padding: EdgeInsets.zero, children: [for (final r in widget.rows) _row(r)]),
        ),
      ]);
}

/// `times` null = penggaris.
class _TrackPainter extends CustomPainter {
  _TrackPainter({required this.duration, required this.at, required this.times, required this.key_, required this.head});

  final int duration;
  final int at;
  final List<int>? times;
  final Color key_;
  final Color head;

  @override
  void paint(Canvas canvas, Size size) {
    double x(num t) => _pad + t / max(1, duration) * (size.width - 2 * _pad);
    final middle = size.height / 2;
    final line = Paint()..color = Colors.white24;
    final keys = times;
    if (keys == null) {
      // Garis tiap detik (dijarangkan untuk klip panjang).
      final step = (duration / 30000000).ceil().clamp(1, 1000000) * 1000000;
      for (var t = 0; t <= duration; t += step) {
        canvas.drawLine(Offset(x(t), middle - 4), Offset(x(t), middle + 4), line);
      }
      canvas.drawCircle(Offset(x(at), middle), 6, Paint()..color = head);
    } else {
      canvas.drawLine(Offset(_pad, middle), Offset(size.width - _pad, middle), line);
      for (final t in keys) {
        final near = (t - at).abs() <= keySnap;
        final r = near ? 7.0 : 5.5;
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
    canvas.drawLine(
      Offset(x(at), keys == null ? middle : 0),
      Offset(x(at), size.height),
      Paint()
        ..color = head
        ..strokeWidth = 1.5,
    );
  }

  @override
  bool shouldRepaint(_TrackPainter old) => true;
}
