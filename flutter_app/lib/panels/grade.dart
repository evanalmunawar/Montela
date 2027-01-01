// Color grading: kanvas node di satu sisi, pengaturan node terpilih di sisi lain.
import 'dart:async';
import 'dart:math';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../controller.dart';
import '../grade_model.dart';
import '../params.dart';
import '../project.dart';
import '../widgets.dart';
import 'curve.dart';

const _nodeWidth = 92.0;
const _nodeHeight = 44.0;
const _sourceAt = Offset(12, 60);

class GradePanel extends StatefulWidget {
  const GradePanel(this.editor, this.clip, {super.key, required this.onClose});

  final EditorController editor;
  final ClipView clip;
  final VoidCallback onClose;

  @override
  State<GradePanel> createState() => _GradePanelState();
}

class _GradePanelState extends State<GradePanel> {
  String? _selected;

  /// Node yang keluarannya sedang mau disambungkan.
  String? _from;

  /// Posisi node selama digeser; baru disimpan setelah dilepas.
  String? _dragging;
  Offset _dragAt = Offset.zero;
  Offset _pan = Offset.zero;

  EditorController get _editor => widget.editor;
  Json get _grade => widget.clip.data['ui_grade'] as Json? ?? emptyGrade();

  void _save(Json grade, [int? gesture]) {
    final empty = nodesOf(grade).isEmpty;
    _editor.patch({'ui_grade': empty ? null : grade}, gesture: gesture, ids: [widget.clip.id]);
  }

  void _saveNode(Json node, [int? gesture]) => _save(updateNode(_grade, node['id'] as String, (_) => node), gesture);

  Offset _placeOf(Json node) => node['id'] == _dragging
      ? _dragAt
      : Offset((node['x'] as num?)?.toDouble() ?? 0, (node['y'] as num?)?.toDouble() ?? 0);

  Offset _resultAt(List<Json> nodes) =>
      Offset(nodes.fold(_sourceAt.dx, (x, n) => max(x, _placeOf(n).dx)) + _nodeWidth + 30, _sourceAt.dy);

  void _add(String type) {
    final grade = _grade;
    final after = nodeById(grade, _selected) != null ? _selected! : grade['output'] as String;
    final base = nodeById(grade, after);
    var at = base == null ? _sourceAt : _placeOf(base);
    at += type == 'mix' ? const Offset(120, 70) : const Offset(120, 0);
    // Jangan menumpuk node yang sudah ada di situ.
    while (nodesOf(grade).any((n) => (_placeOf(n) - at).distance < 40)) {
      at += const Offset(0, 56);
    }
    final (next, id) = addNode(grade, type, after, at.dx, at.dy);
    // Gabung menjadi hasil supaya efeknya langsung terlihat.
    _save(type == 'mix' ? {...next, 'output': id} : next);
    setState(() {
      _selected = id;
      _from = null;
    });
  }

  void _tapInput(String? to, int port) {
    final from = _from;
    if (from == null) return;
    setState(() => _from = null);
    final next = connect(_grade, from, to, port);
    if (next == null) {
      ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('Sambungan itu melingkar')));
    } else {
      _save(next);
    }
  }

  @override
  Widget build(BuildContext context) {
    final grade = _grade;
    final selected = nodeById(grade, _selected);
    final params = selected == null
        ? const Center(
            child: Padding(
              padding: EdgeInsets.all(16),
              child: Text(
                'Tambah atau ketuk node untuk mengaturnya.\nUntuk menyambung: ketuk titik keluar (kanan), lalu titik masuk (kiri).',
                textAlign: TextAlign.center,
              ),
            ),
          )
        : _NodeParams(_editor, selected, _saveNode, key: ValueKey(selected['id']));
    return Column(children: [
      _header(selected),
      _time(),
      Expanded(
        child: LayoutBuilder(builder: (context, box) {
          final wide = box.maxWidth > 700;
          final canvas = _canvas(grade);
          return Flex(
            direction: wide ? Axis.horizontal : Axis.vertical,
            children: [
              if (wide) Expanded(flex: 5, child: canvas) else SizedBox(height: min(170.0, box.maxHeight * 0.4), child: canvas),
              Expanded(flex: 4, child: params),
            ],
          );
        }),
      ),
    ]);
  }

  Widget _header(Json? selected) => Row(children: [
        IconButton(tooltip: 'Kembali', onPressed: widget.onClose, icon: const Icon(Icons.expand_more)),
        const Expanded(child: Text('Grading')),
        PopupMenuButton<String>(
          tooltip: 'Tambah node',
          icon: const Icon(Icons.add),
          onSelected: _add,
          itemBuilder: (_) => [for (final e in nodeNames.entries) PopupMenuItem(value: e.key, child: Text(e.value))],
        ),
        IconButton(
          tooltip: selected?['off'] == true ? 'Nyalakan node' : 'Matikan node',
          icon: Icon(selected?['off'] == true ? Icons.visibility_off : Icons.visibility),
          onPressed: selected == null ? null : () => _saveNode({...selected, 'off': selected['off'] != true}),
        ),
        IconButton(
          tooltip: 'Hapus node',
          icon: const Icon(Icons.delete),
          onPressed: selected == null ? null : () => _save(removeNode(_grade, selected['id'] as String)),
        ),
      ]);

  /// Penggeser waktu klip untuk memberi penanda.
  Widget _time() {
    final clip = widget.clip;
    return Row(children: [
      IconButton(
        visualDensity: VisualDensity.compact,
        icon: Icon(_editor.playing ? Icons.pause : Icons.play_arrow),
        onPressed: _editor.togglePlay,
      ),
      Expanded(
        child: Slider(
          value: (_editor.playhead - clip.start).clamp(0, clip.duration).toDouble(),
          max: max(1, clip.duration).toDouble(),
          onChanged: (v) => _editor.seek(clip.start + v.round()),
        ),
      ),
      Padding(
        padding: const EdgeInsets.only(right: 12),
        child: Text(seconds(_editor.local / 1e6), style: Theme.of(context).textTheme.labelSmall),
      ),
    ]);
  }

  Widget _canvas(Json grade) {
    final nodes = nodesOf(grade);
    final color = Theme.of(context).colorScheme;
    final result = _resultAt(nodes);
    Offset outOf(String id) {
      final node = nodeById(grade, id);
      final at = node == null ? _sourceAt : _placeOf(node);
      return at + const Offset(_nodeWidth, _nodeHeight / 2);
    }

    Offset into(Offset at, int port, int count) => at + Offset(0, _nodeHeight * (port + 1) / (count + 1));
    final lines = <(Offset, Offset)>[
      for (final n in nodes)
        for (var i = 0; i < (n['kind'] == 'mix' ? 2 : 1); i++)
          (
            outOf(i < inputsOf(n).length ? inputsOf(n)[i] : source),
            into(_placeOf(n), i, n['kind'] == 'mix' ? 2 : 1),
          ),
      (outOf(grade['output'] as String), into(result, 0, 1)),
    ];

    Widget port(Offset center, {required bool active, required VoidCallback onTap}) => Positioned(
          left: center.dx + _pan.dx - 14,
          top: center.dy + _pan.dy - 14,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: onTap,
            child: SizedBox(
              width: 28,
              height: 28,
              child: Center(
                child: Container(
                  width: 12,
                  height: 12,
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

    Widget card(Offset at, String title, {String? id, bool off = false}) => Positioned(
          left: at.dx + _pan.dx,
          top: at.dy + _pan.dy,
          width: _nodeWidth,
          height: _nodeHeight,
          child: GestureDetector(
            dragStartBehavior: DragStartBehavior.down,
            onTap: id == null ? null : () => setState(() => _selected = id),
            onPanStart: id == null
                ? null
                : (_) => setState(() {
                      _dragAt = _placeOf(nodeById(grade, id)!);
                      _dragging = id;
                      _selected = id;
                    }),
            onPanUpdate: id == null ? null : (d) => setState(() => _dragAt += d.delta),
            onPanEnd: id == null
                ? null
                : (_) {
                    final at = _dragAt;
                    setState(() => _dragging = null);
                    _save(updateNode(_grade, id, (n) => {...n, 'x': at.dx, 'y': at.dy}));
                  },
            child: Container(
              alignment: Alignment.center,
              decoration: BoxDecoration(
                color: color.surfaceContainerHighest.withValues(alpha: off ? 0.4 : 1),
                borderRadius: BorderRadius.circular(8),
                border: Border.all(
                  color: id != null && id == _selected ? color.primary : Colors.white24,
                  width: id != null && id == _selected ? 2 : 1,
                ),
              ),
              child: Text(title, style: Theme.of(context).textTheme.labelMedium),
            ),
          ),
        );

    return ClipRect(
      child: ColoredBox(
        color: Colors.black26,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () => setState(() {
            _selected = null;
            _from = null;
          }),
          onPanUpdate: (d) => setState(() => _pan += d.delta),
          child: Stack(children: [
            Positioned.fill(child: CustomPaint(painter: _Wires(lines, _pan, color.primary))),
            card(_sourceAt, 'Sumber'),
            port(outOf(source), active: _from == source, onTap: () => setState(() => _from = source)),
            for (final n in nodes) ...[
              card(_placeOf(n), nodeNames[n['kind']]!, id: n['id'] as String, off: n['off'] == true),
              for (var i = 0; i < (n['kind'] == 'mix' ? 2 : 1); i++)
                port(
                  into(_placeOf(n), i, n['kind'] == 'mix' ? 2 : 1),
                  active: false,
                  onTap: () => _tapInput(n['id'] as String, i),
                ),
              port(
                outOf(n['id'] as String),
                active: _from == n['id'],
                onTap: () => setState(() => _from = n['id'] as String),
              ),
            ],
            card(result, 'Hasil'),
            port(into(result, 0, 1), active: false, onTap: () => _tapInput(null, 0)),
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

class _NodeParams extends StatefulWidget {
  const _NodeParams(this.editor, this.node, this.save, {super.key});

  final EditorController editor;
  final Json node;
  final void Function(Json node, [int? gesture]) save;

  @override
  State<_NodeParams> createState() => _NodeParamsState();
}

class _NodeParamsState extends State<_NodeParams> {
  String _channel = 'master';
  int _gesture = 0;

  Json get node => widget.node;
  int get at => widget.editor.local;

  void _set(Map<String, double> values, int gesture) => widget.save(write(node, values, at), gesture);

  Widget _slider(String label, String name, double min, double max, {String Function(double)? shown}) => PanelSlider(
        label,
        read(node, name, at),
        min,
        max,
        (v, gesture) => _set({name: v}, gesture),
        shown: shown ?? (v) => (v * 100).round().toString(),
      );

  Widget _keys() {
    final params = (node['p'] as Map?)?.cast<String, dynamic>() ?? <String, dynamic>{};
    final keys = allKeys(params);
    final marked = keys.any((k) => ((k['at'] as num) - at).abs() <= keySnap);
    void saveAll(dynamic next) => widget.save({...node, 'p': next});
    // Menandai juga parameter "Kekuatan" supaya ada yang bisa dianimasikan sejak awal.
    Map<String, dynamic> withAmount() => {...params, 'amount': paramOf(node, 'amount')};
    return Chips([
      ActionChip(
        label: Text(marked ? '◆ Hapus penanda' : '◇ Tambah penanda'),
        onPressed: widget.editor.inside
            ? () => saveAll(mapParams(withAmount(), (p) => marked ? unmark(p, at) : mark(p, at)))
            : null,
      ),
      CurveChip(
        keys_: {for (final k in keys) (k['at'] as num).toInt(): k}.values.toList(),
        at: at,
        onChange: (time, curve) => saveAll(mapParams(params, (p) => withCurve(p, time, curve))),
      ),
    ]);
  }

  @override
  Widget build(BuildContext context) {
    final kind = node['kind'] as String;
    return ListView(padding: const EdgeInsets.symmetric(horizontal: 12), children: [
      _keys(),
      _slider('Kekuatan', 'amount', 0, 1, shown: percent),
      if (kind == 'mix')
        Choices<String>(mixNames, node['mode'] as String? ?? 'Normal', (m) => widget.save({...node, 'mode': m})),
      if (kind == 'curves') ..._curves(),
      if (kind == 'correct') ..._correct(),
    ]);
  }

  List<Widget> _correct() => [
        Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          for (final (name, label) in const [('lift', 'Gelap'), ('gamma', 'Tengah'), ('gain', 'Terang')])
            Expanded(
              child: Column(children: [
                Text(label, style: Theme.of(context).textTheme.labelSmall),
                _Wheel(
                  Offset(read(node, '${name}_x', at), read(node, '${name}_y', at)),
                  (v, gesture) => _set({'${name}_x': v.dx, '${name}_y': v.dy}, gesture),
                ),
                Slider(
                  value: read(node, '${name}_m', at).clamp(-0.5, 0.5),
                  min: -0.5,
                  max: 0.5,
                  onChangeStart: (_) => _gesture = DateTime.now().millisecondsSinceEpoch,
                  onChanged: (v) => _set({'${name}_m': v}, _gesture),
                ),
              ]),
            ),
        ]),
        _slider('Eksposur', 'exposure', -2, 2, shown: (v) => v.toStringAsFixed(2)),
        _slider('Kontras', 'contrast', -1, 1),
        _slider('Saturasi', 'saturation', -1, 1),
        _slider('Suhu', 'temperature', -1, 1),
        _slider('Rona', 'tint', -1, 1),
        TextButton(
          onPressed: () => widget.save({...node, 'p': <String, dynamic>{}}),
          child: const Text('Kembalikan ke netral'),
        ),
      ];

  List<Widget> _curves() {
    final curves = (node['curves'] as Map?)?.cast<String, dynamic>() ?? <String, dynamic>{};
    final saved = [
      for (final p in (curves[_channel] as List? ?? const []))
        Offset(((p as List)[0] as num).toDouble(), (p[1] as num).toDouble()),
    ];
    return [
      Choices<String>(const {'master': 'Semua', 'r': 'Merah', 'g': 'Hijau', 'b': 'Biru'}, _channel,
          (c) => setState(() => _channel = c)),
      Center(
        child: _CurveEditor(
          key: ValueKey(_channel),
          saved.length < 2 ? const [Offset.zero, Offset(1, 1)] : saved,
          color: const {'master': Colors.white, 'r': Colors.red, 'g': Colors.green, 'b': Colors.blue}[_channel]!,
          onChanged: (points, gesture) => widget.save({
            ...node,
            'curves': {
              ...curves,
              _channel: [
                for (final p in points) [p.dx, p.dy]
              ],
            },
          }, gesture),
        ),
      ),
      Text(
        'Ketuk untuk menambah titik, geser untuk mengubah, tekan lama untuk menghapus.',
        textAlign: TextAlign.center,
        style: Theme.of(context).textTheme.labelSmall,
      ),
    ];
  }
}

/// Roda warna: seret (relatif, setengah kepekaan) ke arah warna yang mau
/// ditambah, ketuk dua kali untuk netral.
class _Wheel extends StatefulWidget {
  const _Wheel(this.value, this.onChanged);

  /// x ke kanan, y ke atas, panjang paling besar 1.
  final Offset value;
  final void Function(Offset value, int gesture) onChanged;

  @override
  State<_Wheel> createState() => _WheelState();
}

class _WheelState extends State<_Wheel> {
  static const _size = 96.0;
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
    var next = _at + Offset(d.delta.dx, -d.delta.dy) / _size;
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
        child: CustomPaint(size: const Size.square(_size), painter: _WheelPainter(widget.value)),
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
class _CurveEditor extends StatefulWidget {
  const _CurveEditor(this.points, {super.key, required this.color, required this.onChanged});

  final List<Offset> points;
  final Color color;
  final void Function(List<Offset> points, int gesture) onChanged;

  @override
  State<_CurveEditor> createState() => _CurveEditorState();
}

class _CurveEditorState extends State<_CurveEditor> {
  static const _size = 200.0;
  int _gesture = 0;
  int? _held;

  List<Offset> get _points => [...widget.points]..sort((a, b) => a.dx.compareTo(b.dx));

  Offset _valueOf(Offset local) =>
      Offset((local.dx / _size).clamp(0.0, 1.0), (1 - local.dy / _size).clamp(0.0, 1.0));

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
            child: CustomPaint(size: const Size.square(_size), painter: _CurvePainter(_points, widget.color)),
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
