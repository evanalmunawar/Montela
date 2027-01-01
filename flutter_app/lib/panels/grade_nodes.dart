// Kanvas node: geser node, tarik garis dari titik keluar ke titik masuk.
import 'dart:math';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../grade_model.dart';
import '../params.dart';

const _nodeWidth = 68.0;
const _nodeHeight = 44.0;
const _sourceAt = Offset(12, 40);
const _hit = 32.0;

const nodeIcons = {'correct': Icons.color_lens, 'curves': Icons.show_chart, 'mix': Icons.call_merge};

Offset nodePlace(Json node) => Offset((node['x'] as num?)?.toDouble() ?? 0, (node['y'] as num?)?.toDouble() ?? 0);

/// Nomor node untuk label (`n3` -> `3`).
String nodeNumber(Json node) => (node['id'] as String).replaceFirst('n', '');

int _ports(Json node) => node['kind'] == 'mix' ? 2 : 1;

class NodeCanvas extends StatefulWidget {
  const NodeCanvas({
    super.key,
    required this.grade,
    required this.selected,
    required this.onSelect,
    required this.onOpen,
    required this.onMove,
    required this.onConnect,
  });

  final Json grade;
  final String? selected;
  final ValueChanged<String?> onSelect;

  /// Ketuk dua kali: buka pengaturan node.
  final ValueChanged<String> onOpen;
  final void Function(String id, Offset at) onMove;

  /// `to` null = node Hasil.
  final void Function(String from, String? to, int port) onConnect;

  @override
  State<NodeCanvas> createState() => _NodeCanvasState();
}

class _NodeCanvasState extends State<NodeCanvas> {
  /// Node asal sambungan (ditarik atau diketuk).
  String? _from;

  /// Ujung garis yang sedang ditarik.
  Offset? _wire;

  /// Posisi node selama digeser; baru disimpan setelah dilepas.
  String? _dragging;
  Offset _dragAt = Offset.zero;
  Offset _pan = Offset.zero;

  List<Json> get _nodes => nodesOf(widget.grade);

  Offset _placeOf(Json node) => node['id'] == _dragging ? _dragAt : nodePlace(node);

  Offset get _resultAt =>
      Offset(_nodes.fold(_sourceAt.dx, (x, n) => max(x, _placeOf(n).dx)) + _nodeWidth + 28, _sourceAt.dy);

  Offset _outOf(String id) {
    final node = nodeById(widget.grade, id);
    return (node == null ? _sourceAt : _placeOf(node)) + const Offset(_nodeWidth, _nodeHeight / 2);
  }

  Offset _into(Offset at, int port, int count) => at + Offset(0, _nodeHeight * (port + 1) / (count + 1));

  /// Lepas garis di titik masuk atau di atas node.
  void _drop() {
    final from = _from, end = _wire;
    setState(() {
      _wire = null;
      _from = null;
    });
    if (from == null || end == null) return;
    for (final n in _nodes) {
      final id = n['id'] as String;
      if (id == from) continue;
      final at = _placeOf(n);
      if (!(at & const Size(_nodeWidth, _nodeHeight)).inflate(_hit / 2).contains(end)) continue;
      final port = _ports(n) == 2 && end.dy > at.dy + _nodeHeight / 2 ? 1 : 0;
      return widget.onConnect(from, id, port);
    }
    if ((_resultAt & const Size(_nodeWidth, _nodeHeight)).inflate(_hit / 2).contains(end)) {
      widget.onConnect(from, null, 0);
    }
  }

  void _tapInput(String? to, int port) {
    final from = _from;
    if (from == null) return;
    setState(() => _from = null);
    widget.onConnect(from, to, port);
  }

  @override
  Widget build(BuildContext context) {
    final nodes = _nodes;
    final color = Theme.of(context).colorScheme;
    final result = _resultAt;
    final lines = <(Offset, Offset)>[
      for (final n in nodes)
        for (var i = 0; i < _ports(n); i++)
          (_outOf(i < inputsOf(n).length ? inputsOf(n)[i] : source), _into(_placeOf(n), i, _ports(n))),
      (_outOf(widget.grade['output'] as String), _into(result, 0, 1)),
      if (_from != null && _wire != null) (_outOf(_from!), _wire!),
    ];

    Widget port(Offset center, {bool active = false, VoidCallback? onTap, String? out}) => Positioned(
          left: center.dx + _pan.dx - _hit / 2,
          top: center.dy + _pan.dy - _hit / 2,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            dragStartBehavior: DragStartBehavior.down,
            onTap: onTap,
            onPanStart: out == null
                ? null
                : (_) => setState(() {
                      _from = out;
                      _wire = _outOf(out);
                    }),
            onPanUpdate: out == null ? null : (d) => setState(() => _wire = (_wire ?? _outOf(out)) + d.delta),
            onPanEnd: out == null ? null : (_) => _drop(),
            child: SizedBox(
              width: _hit,
              height: _hit,
              child: Center(
                child: Container(
                  width: 13,
                  height: 13,
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    color: active ? color.primary : color.surface,
                    border: Border.all(color: color.primary, width: 2),
                  ),
                ),
              ),
            ),
          ),
        );

    Widget card(Offset at, IconData icon, {String? number, String? id, bool off = false}) => Positioned(
          left: at.dx + _pan.dx,
          top: at.dy + _pan.dy,
          width: _nodeWidth,
          height: _nodeHeight,
          child: GestureDetector(
            dragStartBehavior: DragStartBehavior.down,
            onTap: id == null ? null : () => widget.onSelect(id),
            onLongPress: id == null ? null : () => widget.onOpen(id),
            onPanStart: id == null
                ? null
                : (_) {
                    setState(() {
                      _dragAt = _placeOf(nodeById(widget.grade, id)!);
                      _dragging = id;
                    });
                    widget.onSelect(id);
                  },
            onPanUpdate: id == null ? null : (d) => setState(() => _dragAt += d.delta),
            onPanEnd: id == null
                ? null
                : (_) {
                    final end = _dragAt;
                    setState(() => _dragging = null);
                    widget.onMove(id, end);
                  },
            child: Container(
              decoration: BoxDecoration(
                color: color.surfaceContainerHighest.withValues(alpha: off ? 0.4 : 1),
                borderRadius: BorderRadius.circular(8),
                border: Border.all(
                  color: id != null && id == widget.selected ? color.primary : Colors.white24,
                  width: id != null && id == widget.selected ? 2 : 1,
                ),
              ),
              child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
                Icon(off ? Icons.visibility_off : icon, size: 20),
                if (number != null) ...[const SizedBox(width: 4), Text(number)],
              ]),
            ),
          ),
        );

    return ClipRect(
      child: ColoredBox(
        color: Colors.black26,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () {
            setState(() => _from = null);
            widget.onSelect(null);
          },
          onPanUpdate: (d) => setState(() => _pan += d.delta),
          child: Stack(children: [
            Positioned.fill(child: CustomPaint(painter: _Wires(lines, _pan, color.primary))),
            card(_sourceAt, Icons.movie),
            port(_outOf(source), active: _from == source, out: source, onTap: () => setState(() => _from = source)),
            for (final n in nodes) ...[
              card(_placeOf(n), nodeIcons[n['kind']]!,
                  number: nodeNumber(n), id: n['id'] as String, off: n['off'] == true),
              for (var i = 0; i < _ports(n); i++)
                port(_into(_placeOf(n), i, _ports(n)), onTap: () => _tapInput(n['id'] as String, i)),
              port(
                _outOf(n['id'] as String),
                active: _from == n['id'],
                out: n['id'] as String,
                onTap: () => setState(() => _from = n['id'] as String),
              ),
            ],
            card(result, Icons.monitor),
            port(_into(result, 0, 1), onTap: () => _tapInput(null, 0)),
          ]),
        ),
      ),
    );
  }
}

class _Wires extends CustomPainter {
  _Wires(this.lines, this.pan, this.color);

  final List<(Offset, Offset)> lines;
  final Offset pan;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2
      ..color = color.withValues(alpha: 0.8);
    for (final (a, b) in lines) {
      final from = a + pan, to = b + pan;
      final bend = max(30.0, (to.dx - from.dx).abs() / 2);
      canvas.drawPath(
        Path()
          ..moveTo(from.dx, from.dy)
          ..cubicTo(from.dx + bend, from.dy, to.dx - bend, to.dy, to.dx, to.dy),
        paint,
      );
    }
  }

  @override
  bool shouldRepaint(_Wires old) => true;
}
