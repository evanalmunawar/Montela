// Color grading: timeline penanda selalu tampil, alat dipilih lewat tab di bawah.
import 'dart:math';

import 'package:flutter/material.dart';

import '../controller.dart';
import '../grade_model.dart';
import '../params.dart';
import '../project.dart';
import '../widgets.dart';
import 'curve.dart';
import 'grade_controls.dart';
import 'grade_nodes.dart';
import 'grade_timeline.dart';

enum _Tab { wheels, curves, sliders, nodes }

const _tabs = {
  _Tab.wheels: ('Roda warna', Icons.trip_origin),
  _Tab.curves: ('Kurva', Icons.show_chart),
  _Tab.sliders: ('Pengaturan', Icons.tune),
  _Tab.nodes: ('Node', Icons.account_tree),
};

/// Asal data grading: graf milik satu klip, atau satu node global.
abstract class GradeSource {
  Json get grade;
  void save(Json grade, int? gesture);

  /// Waktu timeline untuk posisi nol di panel, dan panjangnya.
  int get start;
  int get duration;

  /// Hanya satu node: tidak ada tab Node.
  bool get single => false;
}

class ClipGrade extends GradeSource {
  ClipGrade(this.editor, this.clip);

  final EditorController editor;
  final ClipView clip;

  @override
  Json get grade => editor.project.find(clip.id)?.data['ui_grade'] as Json? ?? emptyGrade();

  @override
  void save(Json grade, int? gesture) {
    final empty = nodesOf(grade).isEmpty;
    editor.patch({'ui_grade': empty ? null : grade}, gesture: gesture, ids: [clip.id]);
  }

  @override
  int get start => clip.start;

  @override
  int get duration => clip.duration;
}

class GradePanel extends StatefulWidget {
  const GradePanel(this.editor, this.source, {super.key, required this.onClose});

  final EditorController editor;
  final GradeSource source;
  final VoidCallback onClose;

  @override
  State<GradePanel> createState() => _GradePanelState();
}

class _GradePanelState extends State<GradePanel> {
  _Tab _tab = _Tab.wheels;
  String? _selected;
  String _channel = 'master';

  /// Keadaan sebelum penanda digeser, supaya penanda yang dilewati tidak hilang.
  Json? _origin;
  String? _originRow;
  int _originTime = 0;
  int _gesture = 0;

  EditorController get _editor => widget.editor;

  /// Dibaca dari proyek terbaru: beberapa perubahan bisa datang sebelum digambar ulang.
  Json get _grade => widget.source.grade;
  int get _at => (_editor.playhead - widget.source.start).clamp(0, widget.source.duration);
  bool get _inside {
    final offset = _editor.playhead - widget.source.start;
    return offset >= 0 && offset <= widget.source.duration;
  }

  static int _stamp() => DateTime.now().millisecondsSinceEpoch;

  void _save(Json grade, [int? gesture]) => widget.source.save(grade, gesture);

  /// Tab yang cocok untuk satu-satunya node global.
  _Tab _fit(_Tab tab) {
    if (!widget.source.single) return tab;
    final curves = nodesOf(_grade).firstOrNull?['kind'] == 'curves';
    if (tab == _Tab.sliders) return tab;
    return curves ? _Tab.curves : _Tab.wheels;
  }

  /// Node yang diatur tab ini. Kalau belum ada, dikembalikan node netral tanpa
  /// id yang baru benar-benar dibuat saat ada yang diubah.
  Json? _active(_Tab tab) {
    final grade = _grade;
    final selected = nodeById(grade, _selected);
    final kind = switch (tab) { _Tab.wheels => 'correct', _Tab.curves => 'curves', _ => null };
    if (widget.source.single) return nodesOf(grade).firstOrNull;
    if (tab == _Tab.nodes) return selected;
    if (selected != null && (kind == null || selected['kind'] == kind)) return selected;
    final wanted = kind ?? 'correct';
    return nodesOf(grade).where((n) => n['kind'] == wanted).lastOrNull ??
        <String, dynamic>{'kind': wanted, 'inputs': <String>[], 'p': <String, dynamic>{}, 'curves': <String, dynamic>{}};
  }

  void _saveNode(Json node, [int? gesture]) {
    var grade = _grade;
    final selected = nodeById(grade, _selected);
    final String target;
    if (node['id'] != null) {
      target = node['id'] as String;
    } else if (selected != null && selected['kind'] == node['kind']) {
      target = selected['id'] as String;
    } else {
      final (next, made) = _insert(grade, node['kind'] as String);
      grade = next;
      target = made;
      _selected = made;
    }
    _save(
      updateNode(
        grade,
        target,
        (old) => {
          ...old,
          'p': node['p'],
          'curves': node['curves'],
          'mode': node['mode'] ?? old['mode'],
          'off': node['off'] ?? old['off'] ?? false,
        },
      ),
      gesture,
    );
  }

  /// Sisipkan node sesudah node terpilih (atau di ujung).
  (Json, String) _insert(Json grade, String kind) {
    final after = nodeById(grade, _selected) != null ? _selected! : grade['output'] as String;
    final base = nodeById(grade, after);
    var at = base == null ? const Offset(12, 40) : nodePlace(base);
    at += kind == 'mix' ? const Offset(84, 66) : const Offset(84, 0);
    // Jangan menumpuk node yang sudah ada di situ.
    while (nodesOf(grade).any((n) => (nodePlace(n) - at).distance < 40)) {
      at += const Offset(0, 60);
    }
    final (next, id) = addNode(grade, kind, after, at.dx, at.dy);
    // Gabung menjadi hasil supaya efeknya langsung terlihat.
    return (kind == 'mix' ? {...next, 'output': id} : next, id);
  }

  void _add(String kind) {
    final (next, id) = _insert(_grade, kind);
    _save(next);
    setState(() => _selected = id);
  }

  void _connect(String from, String? to, int port) {
    final next = connect(_grade, from, to, port);
    if (next == null) {
      ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('Sambungan itu melingkar')));
    } else {
      _save(next);
    }
  }

  void _open(String id) {
    final kind = nodeById(_grade, id)?['kind'];
    setState(() {
      _selected = id;
      _tab = switch (kind) { 'correct' => _Tab.wheels, 'curves' => _Tab.curves, _ => _Tab.sliders };
    });
  }

  void _seek(int time) => _editor.seek(widget.source.start + time.clamp(0, max(0, widget.source.duration - 1)));

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(builder: (context, box) {
      // Layar lebar: node selalu tampil di kiri.
      final wide = box.maxWidth > 700 && !widget.source.single;
      final tab = _fit(wide && _tab == _Tab.nodes ? _Tab.wheels : _tab);
      final node = _active(tab);
      final content = _content(tab, node);
      // Alat hanya setinggi yang dibutuhkan; sisanya untuk timeline.
      final wheel = (((wide ? box.maxWidth * 4 / 9 : box.maxWidth) - 24) / 3 - 8).clamp(72.0, 170.0);
      final wanted = tab == _Tab.curves ? 260.0 : max(220.0, wheel + 96);
      final tools = max(120.0, min(wanted, box.maxHeight - 96 - 120));
      return Column(children: [
        _transport(node),
        Expanded(child: _timeline(node, tab)),
        const Divider(height: 1),
        SizedBox(
          height: tools,
          child: wide
              ? Row(children: [
                  Expanded(flex: 5, child: _nodes()),
                  Expanded(flex: 4, child: content),
                ])
              : content,
        ),
        _tabBar(tab, wide),
      ]);
    });
  }

  Widget _transport(Json? node) {
    final times = keyTimes([for (final n in nodesOf(_grade)) paramsIn(n)]);
    final before = times.where((t) => t < _at - keySnap).lastOrNull;
    final after = times.where((t) => t > _at + keySnap).firstOrNull;
    final params = node == null ? <String, dynamic>{} : paramsIn(node);
    final marked = keyTimes(params).any((t) => (t - _at).abs() <= keySnap);
    Widget button(String tip, IconData icon, VoidCallback? onPressed) =>
        IconButton(tooltip: tip, visualDensity: VisualDensity.compact, icon: Icon(icon), onPressed: onPressed);
    return Row(children: [
      button('Tutup', Icons.expand_more, widget.onClose),
      button('Penanda sebelumnya', Icons.skip_previous, before == null ? null : () => _seek(before)),
      button('Putar', _editor.playing ? Icons.pause : Icons.play_arrow, _editor.togglePlay),
      button('Penanda berikutnya', Icons.skip_next, after == null ? null : () => _seek(after)),
      Expanded(
        child: Text(
          '${(_at / 1e6).toStringAsFixed(1)} / ${seconds(widget.source.duration / 1e6)}',
          textAlign: TextAlign.center,
          style: Theme.of(context).textTheme.labelSmall,
        ),
      ),
      CurveChip(
        keys_: {for (final k in allKeys(params)) (k['at'] as num).toInt(): k}.values.toList(),
        at: _at,
        onChange: (time, curve) => _saveNode({...node!, 'p': mapParams(params, (p) => withCurve(p, time, curve))}),
      ),
      MarkerButton(
        marked: marked,
        onPressed: node == null || !_inside ? null : () => _saveNode(toggleMark(node, _at)),
      ),
    ]);
  }

  Widget _timeline(Json? active, _Tab tab) {
    final nodes = nodesOf(_grade);
    final rows = <KeyRow>[
      if (!widget.source.single)
        (
          id: null,
          label: const Icon(Icons.diamond_outlined, size: 14),
          times: keyTimes([for (final n in nodes) paramsIn(n)]),
          active: false,
        ),
      for (final n in nodes)
        (
            id: n['id'] as String,
            label: Row(mainAxisSize: MainAxisSize.min, children: [
              Icon(nodeIcons[n['kind']], size: 13),
              if (!widget.source.single) Text(nodeNumber(n), style: Theme.of(context).textTheme.labelSmall),
            ]),
            times: keyTimes(paramsIn(n)),
            active: n['id'] == active?['id'],
          ),
    ];
    return KeyTimeline(
      duration: widget.source.duration,
      at: _at,
      rows: rows,
      onSeek: _seek,
      // Di tab pengaturan, memilih baris ikut membuka alat yang cocok.
      onRow: (id) => tab == _Tab.nodes ? setState(() => _selected = id) : _open(id),
      onDragStart: (id, time) {
        _origin = _grade;
        _originRow = id;
        _originTime = time;
        _gesture = _stamp();
      },
      onDrag: (to) {
        final origin = _origin;
        if (origin == null) return;
        _save(mapNodeParams(origin, _originRow, (p) => moveKey(p, _originTime, to)), _gesture);
        _seek(to);
      },
      onDelete: (id, time) => _save(mapNodeParams(_grade, id, (p) => unmark(p, time))),
    );
  }

  Widget _tabBar(_Tab current, bool wide) {
    final color = Theme.of(context).colorScheme;
    return Row(children: [
      for (final e in _tabs.entries)
        if (_shown(e.key, wide))
          Expanded(
            child: IconButton(
              tooltip: e.value.$1,
              icon: Icon(e.value.$2, color: e.key == current ? color.primary : null),
              onPressed: () => setState(() => _tab = e.key),
            ),
          ),
    ]);
  }

  bool _shown(_Tab tab, bool wide) {
    if (tab == _Tab.nodes) return !wide && !widget.source.single;
    return _fit(tab) == tab;
  }

  Widget _content(_Tab tab, Json? node) => switch (tab) {
        _Tab.nodes => _nodes(),
        _Tab.wheels => _wheels(node!),
        _Tab.curves => _curves(node!),
        _Tab.sliders => _sliders(node!),
      };

  Widget _nodes() {
    final selected = nodeById(_grade, _selected);
    return Stack(children: [
      Positioned.fill(
        child: NodeCanvas(
          grade: _grade,
          selected: _selected,
          onSelect: (id) => setState(() => _selected = id),
          onOpen: _open,
          onMove: (id, at) => _save(updateNode(_grade, id, (n) => {...n, 'x': at.dx, 'y': at.dy})),
          onConnect: _connect,
        ),
      ),
      Positioned(
        left: 0,
        right: 0,
        bottom: 0,
        child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
          PopupMenuButton<String>(
            tooltip: 'Tambah node',
            icon: const Icon(Icons.add_circle),
            onSelected: _add,
            itemBuilder: (_) => [
              for (final e in nodeNames.entries)
                PopupMenuItem(
                  value: e.key,
                  child: ListTile(leading: Icon(nodeIcons[e.key]), title: Text(e.value)),
                ),
            ],
          ),
          IconButton(
            tooltip: 'Atur node',
            icon: const Icon(Icons.edit),
            onPressed: selected == null ? null : () => _open(selected['id'] as String),
          ),
          IconButton(
            tooltip: selected?['off'] == true ? 'Nyalakan node' : 'Matikan node',
            icon: Icon(selected?['off'] == true ? Icons.visibility_off : Icons.visibility),
            onPressed: selected == null ? null : () => _saveNode({...selected, 'off': selected['off'] != true}),
          ),
          IconButton(
            tooltip: 'Rapikan',
            icon: const Icon(Icons.auto_awesome_mosaic),
            onPressed: nodesOf(_grade).isEmpty ? null : () => _save(arrange(_grade)),
          ),
          IconButton(
            tooltip: 'Hapus node',
            icon: const Icon(Icons.delete),
            onPressed: selected == null ? null : () => _save(removeNode(_grade, selected['id'] as String)),
          ),
        ]),
      ),
    ]);
  }

  Widget _wheels(Json node) => LayoutBuilder(builder: (context, box) {
        final size = max(72.0, min((box.maxWidth - 24) / 3 - 8, min(200.0, box.maxHeight - 84)));
        return SingleChildScrollView(
          child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
            for (final (name, tip, icon) in const [
              ('lift', 'Bagian gelap', Icons.brightness_low),
              ('gamma', 'Bagian tengah', Icons.brightness_medium),
              ('gain', 'Bagian terang', Icons.brightness_high),
            ])
              Expanded(
                child: Column(children: [
                  Row(mainAxisAlignment: MainAxisAlignment.center, children: [
                    Tooltip(message: tip, child: Icon(icon, size: 18)),
                    IconButton(
                      tooltip: 'Netral',
                      visualDensity: VisualDensity.compact,
                      icon: const Icon(Icons.restart_alt, size: 16),
                      onPressed: () => _saveNode(write(node, {'${name}_x': 0, '${name}_y': 0, '${name}_m': 0}, _at)),
                    ),
                  ]),
                  ColorWheel(
                    Offset(read(node, '${name}_x', _at), read(node, '${name}_y', _at)),
                    (v, gesture) => _saveNode(write(node, {'${name}_x': v.dx, '${name}_y': v.dy}, _at), gesture),
                    size: size,
                  ),
                  Slider(
                    value: read(node, '${name}_m', _at).clamp(-0.5, 0.5),
                    min: -0.5,
                    max: 0.5,
                    onChangeStart: (_) => _gesture = _stamp(),
                    onChanged: (v) => _saveNode(write(node, {'${name}_m': v}, _at), _gesture),
                  ),
                ]),
              ),
          ]),
        );
      });

  Widget _slider(Json node, String label, IconData icon, String name, double low, double high,
          {String Function(double)? shown}) =>
      // Dirapatkan supaya semua pengaturan muat tanpa digulir.
      SizedBox(
        height: 36,
        child: PanelSlider(
          label,
          read(node, name, _at),
          low,
          high,
          (v, gesture) => _saveNode(write(node, {name: v}, _at), gesture),
          icon: icon,
          onReset: () => _saveNode(write(node, {name: neutral(node, name)}, _at)),
          shown: shown ?? (v) => (v * 100).round().toString(),
        ),
      );

  Widget _sliders(Json node) => ListView(padding: const EdgeInsets.symmetric(horizontal: 12), children: [
        if (node['kind'] == 'correct') ...[
          _slider(node, 'Eksposur', Icons.exposure, 'exposure', -2, 2, shown: (v) => v.toStringAsFixed(2)),
          _slider(node, 'Kontras', Icons.contrast, 'contrast', -1, 1),
          _slider(node, 'Saturasi', Icons.water_drop, 'saturation', -1, 1),
          _slider(node, 'Suhu', Icons.thermostat, 'temperature', -1, 1),
          _slider(node, 'Rona', Icons.palette, 'tint', -1, 1),
        ],
        if (node['kind'] == 'mix')
          Choices<String>(mixNames, node['mode'] as String? ?? 'Normal', (m) => _saveNode({...node, 'mode': m})),
        _slider(node, 'Kekuatan', Icons.opacity, 'amount', 0, 1, shown: percent),
      ]);

  Widget _curves(Json node) {
    final curves = (node['curves'] as Map?)?.cast<String, dynamic>() ?? <String, dynamic>{};
    final saved = [
      for (final p in (curves[_channel] as List? ?? const []))
        Offset(((p as List)[0] as num).toDouble(), (p[1] as num).toDouble()),
    ];
    const colors = {'master': Colors.white, 'r': Colors.red, 'g': Colors.green, 'b': Colors.blue};
    const names = {'master': 'Semua', 'r': 'Merah', 'g': 'Hijau', 'b': 'Biru'};
    void store(List<Offset> points, int gesture) => _saveNode({
          ...node,
          'curves': {
            ...curves,
            _channel: [
              for (final p in points) [p.dx, p.dy]
            ],
          },
        }, gesture);
    return LayoutBuilder(builder: (context, box) {
      final size = max(120.0, min(box.maxWidth - 24, min(320.0, box.maxHeight - 60)));
      return SingleChildScrollView(
        child: Column(children: [
          Row(mainAxisAlignment: MainAxisAlignment.center, children: [
            for (final e in colors.entries)
              IconButton(
                tooltip: names[e.key],
                visualDensity: VisualDensity.compact,
                icon: Icon(e.key == _channel ? Icons.radio_button_checked : Icons.circle, color: e.value),
                onPressed: () => setState(() => _channel = e.key),
              ),
            IconButton(
              tooltip: 'Netral',
              visualDensity: VisualDensity.compact,
              icon: const Icon(Icons.restart_alt),
              onPressed: () => store(const [], _stamp()),
            ),
          ]),
          Padding(
            padding: const EdgeInsets.all(6),
            child: CurveEditor(
              key: ValueKey(_channel),
              saved.length < 2 ? const [Offset.zero, Offset(1, 1)] : saved,
              size: size,
              color: colors[_channel]!,
              onChanged: store,
            ),
          ),
        ]),
      );
    });
  }
}
