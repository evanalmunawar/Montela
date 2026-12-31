// Path bentuk (perintah M L Q C Z, koordinat mutlak) seperti yang dipakai engine.
import 'dart:ui';

/// Tipe titik: gagang bebas, segaris, atau segaris sama panjang.
enum NodeType { cusp, smooth, symmetric }

/// Satu titik jangkar beserta pegangan kurva masuk dan keluarnya.
class Node {
  Node(this.at, [Offset? inHandle, Offset? outHandle])
      : inHandle = inHandle ?? at,
        outHandle = outHandle ?? at;

  Offset at;
  Offset inHandle;
  Offset outHandle;
  NodeType type = NodeType.cusp;

  /// Gagang masih dihitung otomatis dari titik tetangga.
  bool auto = false;

  bool get smooth => inHandle != at || outHandle != at;

  void move(Offset delta) {
    at += delta;
    inHandle += delta;
    outHandle += delta;
  }

  /// Pindahkan satu gagang; gagang seberang mengikuti sesuai `type`.
  void moveHandle(bool out, Offset to) {
    final other = out ? inHandle : outHandle;
    final arm = to - at;
    final length = arm.distance;
    final mirrored = type == NodeType.cusp || length < 0.01
        ? other
        : type == NodeType.symmetric
            ? at - arm
            : at - arm / length * (other - at).distance;
    if (out) {
      outHandle = to;
      inHandle = mirrored;
    } else {
      inHandle = to;
      outHandle = mirrored;
    }
    auto = false;
  }

  /// Gagang otomatis (Catmull-Rom) di antara titik sebelum dan sesudahnya.
  void smoothBetween(Offset? before, Offset? after) {
    final arm = ((after ?? at) - (before ?? at)) / 6;
    inHandle = at - arm;
    outHandle = at + arm;
    type = NodeType.smooth;
  }
}

NodeType _typeOf(Node node) {
  final a = node.inHandle - node.at, b = node.outHandle - node.at;
  final la = a.distance, lb = b.distance;
  if (la < 0.01 || lb < 0.01) return NodeType.cusp;
  final opposite = a.dx * b.dx + a.dy * b.dy < 0 && (a.dx * b.dy - a.dy * b.dx).abs() / (la * lb) < 0.03;
  if (!opposite) return NodeType.cusp;
  return (la - lb).abs() < 0.03 * (la + lb) ? NodeType.symmetric : NodeType.smooth;
}

List<(String, List<Offset>)> _commands(String data) {
  final tokens = RegExp(r'[MLQCZ]|-?\d+(\.\d+)?').allMatches(data).map((m) => m[0]!).toList();
  final result = <(String, List<Offset>)>[];
  var i = 0;
  var command = 'M';
  while (i < tokens.length) {
    if (RegExp('[MLQCZ]').hasMatch(tokens[i])) command = tokens[i++];
    final count = switch (command) { 'M' || 'L' => 1, 'Q' => 2, 'C' => 3, _ => 0 };
    if (count == 0) {
      result.add((command, const []));
      continue;
    }
    if (i + count * 2 > tokens.length) break;
    result.add((command, [for (var k = 0; k < count; k++) Offset(double.parse(tokens[i + k * 2]), double.parse(tokens[i + k * 2 + 1]))]));
    i += count * 2;
  }
  return result;
}

Path parsePath(String data, [Offset Function(Offset)? map]) {
  final m = map ?? (o) => o;
  final path = Path();
  for (final (command, points) in _commands(data)) {
    final p = [for (final o in points) m(o)];
    switch (command) {
      case 'M':
        path.moveTo(p[0].dx, p[0].dy);
      case 'L':
        path.lineTo(p[0].dx, p[0].dy);
      case 'Q':
        path.quadraticBezierTo(p[0].dx, p[0].dy, p[1].dx, p[1].dy);
      case 'C':
        path.cubicTo(p[0].dx, p[0].dy, p[1].dx, p[1].dy, p[2].dx, p[2].dy);
      case 'Z':
        path.close();
    }
  }
  return path;
}

/// Titik-titik untuk diedit; null kalau lebih dari satu garis (coretan).
(List<Node>, bool)? parseNodes(String data, Offset Function(Offset) map) {
  final nodes = <Node>[];
  var closed = false;
  for (final (command, points) in _commands(data)) {
    final p = [for (final o in points) map(o)];
    switch (command) {
      case 'M':
        if (nodes.isNotEmpty) return null;
        nodes.add(Node(p[0]));
      case 'L':
        nodes.add(Node(p[0]));
      case 'Q':
        final from = nodes.last.at;
        nodes.last.outHandle = from + (p[0] - from) * (2 / 3);
        nodes.add(Node(p[1], p[1] + (p[0] - p[1]) * (2 / 3)));
      case 'C':
        nodes.last.outHandle = p[0];
        nodes.add(Node(p[2], p[1]));
      case 'Z':
        closed = true;
    }
  }
  if (nodes.isEmpty || nodes.length > 60) return null;
  // Titik penutup yang menimpa titik awal digabung.
  if (closed && nodes.length > 1 && (nodes.last.at - nodes.first.at).distance < 0.5) {
    nodes.first.inHandle = nodes.removeLast().inHandle;
  }
  for (final node in nodes) {
    node.type = _typeOf(node);
  }
  return (nodes, closed);
}
