// Kurva dan parameter berpenanda `{value, keys}`, rumusnya sama dengan `curve.rs`.
import 'dart:math';

import 'project.dart';

export 'project.dart' show Json;

/// Penanda sedekat ini dianggap di posisi yang sama (mikrodetik).
const int keySnap = 50000;

const curveNames = {
  'LINEAR': 'Lurus',
  'EASE_IN': 'Pelan di awal',
  'EASE_OUT': 'Pelan di akhir',
  'SMOOTH': 'Halus',
  'BOUNCE': 'Memantul',
  'ELASTIC': 'Elastis',
  'STEPS_CURVE': 'Bertahap',
  'CUSTOM': 'Atur sendiri',
};

class KeyEase {
  const KeyEase(this.name, [this.handles = const [0.33, 0.33, 0.67, 0.67], this.reversed = false]);

  /// Format teks `NAMA[:x1,y1,x2,y2][!]`.
  factory KeyEase.parse(String text) {
    final reversed = text.endsWith('!');
    final parts = (reversed ? text.substring(0, text.length - 1) : text).split(':');
    final values = parts.length > 1 ? parts[1].split(',').map(double.tryParse).whereType<double>().toList() : <double>[];
    final name = curveNames.containsKey(parts[0]) ? parts[0] : 'LINEAR';
    return values.length == 4 ? KeyEase(name, values, reversed) : KeyEase(name, const [0.33, 0.33, 0.67, 0.67], reversed);
  }

  final String name;
  final List<double> handles;
  final bool reversed;

  @override
  String toString() {
    final points = name == 'CUSTOM' ? ':${handles.map((v) => v.toStringAsFixed(3)).join(',')}' : '';
    return '$name$points${reversed ? '!' : ''}';
  }

  double apply(double t) {
    if (t <= 0) return 0;
    if (t >= 1) return 1;
    return reversed ? 1 - _forward(1 - t) : _forward(t);
  }

  double _forward(double t) {
    switch (name) {
      case 'EASE_IN':
        return t * t;
      case 'EASE_OUT':
        return 1 - (1 - t) * (1 - t);
      case 'SMOOTH':
        return t < 0.5 ? 2 * t * t : 1 - pow(-2 * t + 2, 2) / 2;
      case 'BOUNCE':
        return _bounce(t);
      case 'ELASTIC':
        return pow(2, -10 * t) * sin((t * 10 - 0.75) * 2 * pi / 3) + 1;
      case 'STEPS_CURVE':
        return (t * 4).floor() / 4;
      case 'CUSTOM':
        return _bezier(t);
      default:
        return t;
    }
  }

  static double _bounce(double p) {
    final (offset, base) = p < 1 / 2.75
        ? (0.0, 0.0)
        : p < 2 / 2.75
            ? (1.5 / 2.75, 0.75)
            : p < 2.5 / 2.75
                ? (2.25 / 2.75, 0.9375)
                : (2.625 / 2.75, 0.984375);
    final t = p - offset;
    return 7.5625 * t * t + base;
  }

  double _bezier(double x) {
    double at(double u, double a, double b) {
      final rest = 1 - u;
      return 3 * rest * rest * u * a + 3 * rest * u * u * b + u * u * u;
    }

    var low = 0.0, high = 1.0;
    for (var i = 0; i < 24; i++) {
      final middle = (low + high) / 2;
      if (at(middle, handles[0], handles[2]) < x) {
        low = middle;
      } else {
        high = middle;
      }
    }
    return at((low + high) / 2, handles[1], handles[3]);
  }
}

// Tipe `Json` sama dengan milik project.dart supaya tidak bentrok saat diimpor berdua.

/// Parameter tanpa penanda.
Json param(num value) => {'value': value.toDouble(), 'keys': <Json>[]};

List<Json> _keys(Json p) => [for (final k in (p['keys'] as List? ?? const [])) Map<String, dynamic>.from(k as Map)];

int _at(Json key) => (key['at'] as num).toInt();
double _value(Json key) => (key['value'] as num).toDouble();

double valueAt(Json p, int at) {
  final keys = _keys(p);
  if (keys.isEmpty) return (p['value'] as num).toDouble();
  final next = keys.indexWhere((k) => _at(k) > at);
  if (next == 0) return _value(keys.first);
  if (next < 0) return _value(keys.last);
  final a = keys[next - 1], b = keys[next];
  final t = KeyEase.parse(a['curve'] as String? ?? '').apply((at - _at(a)) / (_at(b) - _at(a)));
  return _value(a) + (_value(b) - _value(a)) * t;
}

/// Ubah nilai pada `at`; parameter berpenanda otomatis mendapat penanda di situ.
Json setAt(Json p, int at, double value) {
  final keys = _keys(p);
  if (keys.isEmpty) return param(value);
  final near = keys.indexWhere((k) => (_at(k) - at).abs() <= keySnap);
  if (near >= 0) {
    keys[near]['value'] = value;
  } else {
    final next = keys.indexWhere((k) => _at(k) > at);
    keys.insert(next < 0 ? keys.length : next, {'at': at, 'value': value, 'curve': 'LINEAR'});
  }
  return {'value': p['value'], 'keys': keys};
}

Json mark(Json p, int at) {
  final keys = _keys(p);
  if (keys.any((k) => (_at(k) - at).abs() <= keySnap)) return p;
  final next = keys.indexWhere((k) => _at(k) > at);
  keys.insert(next < 0 ? keys.length : next, {'at': at, 'value': valueAt(p, at), 'curve': 'LINEAR'});
  return {'value': p['value'], 'keys': keys};
}

Json unmark(Json p, int at) {
  final keys = _keys(p);
  final near = keys.indexWhere((k) => (_at(k) - at).abs() <= keySnap);
  if (near < 0) return p;
  final removed = keys.removeAt(near);
  return {'value': keys.isEmpty ? _value(removed) : p['value'], 'keys': keys};
}

/// Pindahkan penanda di `from` ke `to`; penanda yang sudah ada di tujuan diganti.
Json moveKey(Json p, int from, int to) {
  final keys = _keys(p);
  final near = keys.indexWhere((k) => (_at(k) - from).abs() <= keySnap);
  if (near < 0) return p;
  final moved = keys.removeAt(near)..['at'] = to;
  keys.removeWhere((k) => (_at(k) - to).abs() <= keySnap);
  final next = keys.indexWhere((k) => _at(k) > to);
  keys.insert(next < 0 ? keys.length : next, moved);
  return {'value': p['value'], 'keys': keys};
}

Json withCurve(Json p, int? at, String curve) {
  final keys = _keys(p);
  for (final key in keys) {
    if (at == null || (_at(key) - at).abs() <= keySnap) key['curve'] = curve;
  }
  return {'value': p['value'], 'keys': keys};
}

bool _isParam(Object? v) => v is Map && v.containsKey('value') && v.containsKey('keys');

/// Ubah semua parameter di dalam gaya atau isi (bisa bersarang).
dynamic mapParams(dynamic node, Json Function(Json) change) {
  if (_isParam(node)) return change(Map<String, dynamic>.from(node as Map));
  if (node is Map) return {for (final e in node.entries) e.key as String: mapParams(e.value, change)};
  if (node is List) return [for (final v in node) mapParams(v, change)];
  return node;
}

/// Semua penanda di dalam gaya atau isi.
List<Json> allKeys(dynamic node) {
  if (_isParam(node)) return _keys(Map<String, dynamic>.from(node as Map));
  if (node is Map) return [for (final v in node.values) ...allKeys(v)];
  if (node is List) return [for (final v in node) ...allKeys(v)];
  return const [];
}
