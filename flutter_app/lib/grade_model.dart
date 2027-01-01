// Data graf color grading (`ui_grade`) dan operasi-operasinya.
import 'dart:math';
import 'dart:ui' show Offset;

import 'params.dart';

/// ID masukan yang berarti gambar asli klip.
const source = 'input';

const nodeNames = {'correct': 'Koreksi', 'curves': 'Kurva', 'mix': 'Gabung'};

const mixNames = {
  'Normal': 'Campur',
  'Multiply': 'Kali',
  'Screen': 'Layar',
  'Overlay': 'Overlay',
  'SoftLight': 'Lembut',
};

List<Json> nodesOf(Json grade) => [for (final n in (grade['nodes'] as List? ?? const [])) n as Json];

Json? nodeById(Json grade, String? id) {
  for (final n in nodesOf(grade)) {
    if (n['id'] == id) return n;
  }
  return null;
}

List<String> inputsOf(Json node) => [for (final v in (node['inputs'] as List? ?? const [])) v as String];

Json emptyGrade() => {'output': source, 'nodes': <Json>[]};

/// Apakah `from` sudah memakai hasil `target` (langsung atau lewat node lain).
bool dependsOn(Json grade, String from, String target, [Set<String>? seen]) {
  if (from == target) return true;
  final visited = seen ?? <String>{};
  if (!visited.add(from)) return false;
  final node = nodeById(grade, from);
  return node != null && inputsOf(node).any((i) => dependsOn(grade, i, target, visited));
}

Json updateNode(Json grade, String id, Json Function(Json node) change) => {
      ...grade,
      'nodes': [for (final n in nodesOf(grade)) n['id'] == id ? change(n) : n],
    };

/// Sambungkan keluaran `from` ke masukan ke-`port` milik `to`; null kalau melingkar.
/// `to` null = node Hasil.
Json? connect(Json grade, String from, String? to, int port) {
  if (to == null) return {...grade, 'output': from};
  if (dependsOn(grade, from, to)) return null;
  return updateNode(grade, to, (n) {
    final inputs = inputsOf(n);
    while (inputs.length <= port) {
      inputs.add(source);
    }
    inputs[port] = from;
    return {...n, 'inputs': inputs};
  });
}

/// Tambah node sesudah `after`; yang tadinya membaca `after` sekarang membaca node baru.
(Json, String) addNode(Json grade, String type, String after, double x, double y) {
  final used = {for (final n in nodesOf(grade)) n['id'] as String};
  var number = 1;
  while (used.contains('n$number')) {
    number++;
  }
  final id = 'n$number';
  final node = <String, dynamic>{
    'id': id,
    'kind': type,
    'x': x,
    'y': y,
    'inputs': type == 'mix' ? [source, after] : [after],
    'mode': 'Normal',
    'p': <String, dynamic>{},
    'curves': <String, dynamic>{},
  };
  // Node gabung baru tidak menyisip: cabangnya dipilih sendiri oleh pengguna.
  final insert = type != 'mix';
  String move(String from) => insert && from == after && after != source ? id : from;
  return (
    {
      'output': grade['output'] == after ? id : grade['output'],
      'nodes': [
        for (final n in nodesOf(grade)) {...n, 'inputs': inputsOf(n).map(move).toList()},
        node,
      ],
    },
    id,
  );
}

/// Buang node; pembacanya diteruskan ke masukan pertama node itu.
Json removeNode(Json grade, String id) {
  final node = nodeById(grade, id);
  if (node == null) return grade;
  final inputs = inputsOf(node);
  final next = inputs.isEmpty ? source : inputs.first;
  String move(String from) => from == id ? next : from;
  return {
    'output': move(grade['output'] as String),
    'nodes': [
      for (final n in nodesOf(grade))
        if (n['id'] != id) {...n, 'inputs': inputsOf(n).map(move).toList()},
    ],
  };
}

double neutral(Json node, String name) => name == 'amount' ? (node['kind'] == 'mix' ? 0.5 : 1) : 0;

Json paramOf(Json node, String name) {
  final value = (node['p'] as Map?)?[name];
  return value == null ? param(neutral(node, name)) : Map<String, dynamic>.from(value as Map);
}

double read(Json node, String name, int at) => valueAt(paramOf(node, name), at);

Map<String, dynamic> paramsIn(Json node) => (node['p'] as Map?)?.cast<String, dynamic>() ?? <String, dynamic>{};

/// Semua parameter yang bisa dianimasikan untuk jenis node ini.
List<String> paramNames(String kind) => [
      'amount',
      if (kind == 'correct') ...[
        'exposure',
        'contrast',
        'saturation',
        'temperature',
        'tint',
        for (final band in const ['lift', 'gamma', 'gain']) ...['${band}_x', '${band}_y', '${band}_m'],
      ],
    ];

/// Waktu penanda (urut, tanpa yang berdempetan).
List<int> keyTimes(dynamic params) {
  final all = [for (final k in allKeys(params)) (k['at'] as num).toInt()]..sort();
  final times = <int>[];
  for (final t in all) {
    if (times.isEmpty || t - times.last > keySnap) times.add(t);
  }
  return times;
}

/// Ubah nilai pada `at`. Kalau node sudah dianimasikan, parameter yang belum
/// punya penanda ikut diberi penanda supaya perubahannya tidak jadi konstan.
Json write(Json node, Map<String, double> values, int at) {
  final all = paramsIn(node);
  final times = keyTimes(all);
  return {
    ...node,
    'p': <String, dynamic>{
      ...all,
      for (final e in values.entries) e.key: setAt(_animated(paramOf(node, e.key), times), at, e.value),
    },
  };
}

Json _animated(Json p, List<int> times) => (p['keys'] as List).isEmpty ? times.fold(p, mark) : p;

/// Tambah atau hapus penanda seluruh parameter node di `at`.
Json toggleMark(Json node, int at) {
  final marked = keyTimes(paramsIn(node)).any((t) => (t - at).abs() <= keySnap);
  return {
    ...node,
    'p': <String, dynamic>{
      ...paramsIn(node),
      for (final name in paramNames(node['kind'] as String))
        name: marked ? unmark(paramOf(node, name), at) : mark(paramOf(node, name), at),
    },
  };
}

/// Ubah parameter satu node (atau semua node kalau `id` null).
Json mapNodeParams(Json grade, String? id, Json Function(Json) change) => {
      ...grade,
      'nodes': [
        for (final n in nodesOf(grade))
          id == null || n['id'] == id ? {...n, 'p': mapParams(paramsIn(n), change)} : n,
      ],
    };

/// Rapikan posisi node: kolom menurut jarak dari sumber.
Json arrange(Json grade) {
  final depth = <String, int>{};
  int depthOf(String id) {
    final node = nodeById(grade, id);
    if (node == null) return 0;
    final known = depth[id];
    if (known != null) return known;
    depth[id] = 1;
    return depth[id] = 1 + inputsOf(node).map(depthOf).fold<int>(0, max);
  }

  final rows = <int, int>{};
  return {
    ...grade,
    'nodes': [
      for (final n in nodesOf(grade))
        () {
          final column = depthOf(n['id'] as String);
          final row = rows[column] = (rows[column] ?? -1) + 1;
          return <String, dynamic>{...n, 'x': 12.0 + column * 104, 'y': 40.0 + row * 60};
        }(),
    ],
  };
}

/// Kurva mulus lewat titik-titik (rumusnya sama dengan `grade.rs`), untuk digambar.
List<double> curveSamples(List<Offset> points, int count) {
  final n = points.length;
  if (n < 2) return [for (var k = 0; k < count; k++) k / (count - 1)];
  final slope = [for (var i = 0; i < n - 1; i++) (points[i + 1].dy - points[i].dy) / max(1e-6, points[i + 1].dx - points[i].dx)];
  final tangent = [
    for (var i = 0; i < n; i++)
      i == 0
          ? slope[0]
          : i == n - 1
              ? slope[n - 2]
              : slope[i - 1] * slope[i] <= 0
                  ? 0.0
                  : (slope[i - 1] + slope[i]) / 2
  ];
  for (var i = 0; i < n - 1; i++) {
    final s = slope[i];
    if (s == 0) {
      tangent[i] = 0;
      tangent[i + 1] = 0;
      continue;
    }
    final a = tangent[i] / s, b = tangent[i + 1] / s;
    final length = sqrt(a * a + b * b);
    if (length > 3) {
      tangent[i] = 3 * a / length * s;
      tangent[i + 1] = 3 * b / length * s;
    }
  }
  double at(double x) {
    if (x <= points.first.dx) return points.first.dy;
    if (x >= points.last.dx) return points.last.dy;
    final i = points.lastIndexWhere((p) => p.dx <= x).clamp(0, n - 2);
    final h = points[i + 1].dx - points[i].dx;
    final t = (x - points[i].dx) / h;
    final t2 = t * t, t3 = t2 * t;
    return (2 * t3 - 3 * t2 + 1) * points[i].dy +
        (t3 - 2 * t2 + t) * h * tangent[i] +
        (-2 * t3 + 3 * t2) * points[i + 1].dy +
        (t3 - t2) * h * tangent[i + 1];
  }

  return [for (var k = 0; k < count; k++) at(k / (count - 1)).clamp(0.0, 1.0)];
}
