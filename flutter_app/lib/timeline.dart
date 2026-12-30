import 'package:flutter/material.dart';

import 'project.dart';

const double _rowHeight = 52;
const double _handleWidth = 18;

/// Timeline dengan playhead tetap di tengah; isinya yang digeser.
class Timeline extends StatefulWidget {
  const Timeline({
    super.key,
    required this.project,
    required this.playhead,
    required this.selected,
    required this.pixelsPerSecond,
    required this.onSeek,
    required this.onSelect,
    required this.onMove,
    required this.onTrim,
  });

  final ProjectView project;
  final int playhead;
  final String? selected;
  final double pixelsPerSecond;
  final ValueChanged<int> onSeek;
  final ValueChanged<String?> onSelect;

  /// `gesture` sama sepanjang satu tarikan supaya undo-nya satu langkah.
  final void Function(String id, int start, int snap, int gesture) onMove;
  final void Function(String id, bool left, int to, int snap, int gesture) onTrim;

  @override
  State<Timeline> createState() => _TimelineState();
}

class _TimelineState extends State<Timeline> {
  int _origin = 0;
  int _gesture = 0;
  double _dragged = 0;

  double _toPixels(int us) => us / 1e6 * widget.pixelsPerSecond;
  int _toUs(double pixels) => (pixels / widget.pixelsPerSecond * 1e6).round();
  int get _snap => _toUs(8);

  void _begin(int origin) {
    _origin = origin;
    _dragged = 0;
    _gesture = DateTime.now().millisecondsSinceEpoch;
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(builder: (context, constraints) {
      final center = constraints.maxWidth / 2;
      double left(int us) => center + _toPixels(us - widget.playhead);
      final rows = widget.project.tracks.length;
      final clips = <Widget>[];
      // Pegangan pangkas digambar terakhir supaya tidak tertutup klip sebelahnya.
      final handles = <Widget>[];
      for (var row = 0; row < rows; row++) {
        for (final clip in widget.project.tracks[row].clips) {
          // Klip di luar layar tidak perlu digambar.
          if (left(clip.end) <= -_handleWidth || left(clip.start) >= constraints.maxWidth + _handleWidth) continue;
          clips.add(_body(context, clip, row, left(clip.start)));
          if (clip.id == widget.selected) handles.addAll(_handles(context, clip, row, left(clip.start)));
        }
      }

      return GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () => widget.onSelect(null),
        onHorizontalDragStart: (_) => _begin(widget.playhead),
        onHorizontalDragUpdate: (details) {
          _dragged += details.delta.dx;
          widget.onSeek(_origin - _toUs(_dragged));
        },
        child: Stack(children: [
          Positioned.fill(
            child: SingleChildScrollView(
              child: SizedBox(
                height: rows * _rowHeight,
                width: constraints.maxWidth,
                child: Stack(children: [...clips, ...handles]),
              ),
            ),
          ),
          Positioned(
            left: center - 1,
            top: 0,
            bottom: 0,
            child: const IgnorePointer(child: ColoredBox(color: Colors.white, child: SizedBox(width: 2))),
          ),
        ]),
      );
    });
  }

  List<Widget> _handles(BuildContext context, ClipView clip, int row, double x) {
    final colors = Theme.of(context).colorScheme;

    Widget handle(bool atLeft) => Positioned(
          key: ValueKey('${clip.id}-${atLeft ? 'kiri' : 'kanan'}'),
          left: atLeft ? x - _handleWidth : x + _toPixels(clip.duration),
          top: row * _rowHeight + 4,
          width: _handleWidth,
          height: _rowHeight - 8,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onHorizontalDragStart: (_) => _begin(atLeft ? clip.start : clip.end),
            onHorizontalDragUpdate: (details) {
              _dragged += details.delta.dx;
              widget.onTrim(clip.id, atLeft, _origin + _toUs(_dragged), _snap, _gesture);
            },
            child: ColoredBox(color: colors.primary, child: Icon(Icons.drag_indicator, size: 14, color: colors.onPrimary)),
          ),
        );

    return [handle(true), handle(false)];
  }

  Widget _body(BuildContext context, ClipView clip, int row, double x) {
    final colors = Theme.of(context).colorScheme;
    final selected = clip.id == widget.selected;
    final width = _toPixels(clip.duration);
    final color = switch (clip.kind) {
      'image' => colors.tertiaryContainer,
      'text' => colors.secondaryContainer,
      'audio' => Colors.teal.shade900,
      'shape' => Colors.brown.shade700,
      _ => colors.primaryContainer,
    };
    return Positioned(
        key: ValueKey(clip.id),
        left: x,
        top: row * _rowHeight + 4,
        width: width,
        height: _rowHeight - 8,
        child: GestureDetector(
          onTap: () => widget.onSelect(clip.id),
          onLongPressStart: (_) {
            widget.onSelect(clip.id);
            _begin(clip.start);
          },
          onLongPressMoveUpdate: (details) {
            widget.onMove(clip.id, _origin + _toUs(details.offsetFromOrigin.dx), _snap, _gesture);
          },
          child: Container(
            padding: const EdgeInsets.symmetric(horizontal: 6),
            alignment: Alignment.centerLeft,
            decoration: BoxDecoration(
              color: color,
              border: Border.all(color: selected ? colors.primary : Colors.black, width: selected ? 2 : 1),
              borderRadius: BorderRadius.circular(4),
            ),
            child: Text(clip.label, maxLines: 1, overflow: TextOverflow.clip, softWrap: false),
          ),
        ),
      );
  }
}
