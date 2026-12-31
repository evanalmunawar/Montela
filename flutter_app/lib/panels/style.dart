// Panel "Warna & Isi" serta "Border & Bayangan".
import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';

import '../controller.dart';
import '../params.dart';
import '../project.dart';
import '../widgets.dart';
import 'curve.dart';

/// Tombol penanda dan kurva untuk semua parameter di `node`.
Widget _keyRow(EditorController editor, Object node, void Function(dynamic next) save) {
  final offset = editor.local;
  final keys = allKeys(node);
  final marked = keys.any((k) => ((k['at'] as num) - offset).abs() <= keySnap);
  final times = {for (final k in keys) (k['at'] as num).toInt(): k};
  return Chips([
    ActionChip(
      label: Text(marked ? '◆ Hapus penanda' : '◇ Tambah penanda'),
      onPressed: editor.inside
          ? () => save(mapParams(node, (p) => marked ? unmark(p, offset) : mark(p, offset)))
          : null,
    ),
    CurveChip(
      keys_: times.values.toList(),
      at: offset,
      onChange: (at, curve) => save(mapParams(node, (p) => withCurve(p, at, curve))),
    ),
  ]);
}

Json _colorParams(int argb) => {
      'r': param((argb >> 16) & 255),
      'g': param((argb >> 8) & 255),
      'b': param(argb & 255),
      'a': param((argb >> 24) & 255),
    };

Json _stop(double pos, int argb) => {'pos': param(pos), ..._colorParams(argb)};

int _colorAt(Json stop, int at) {
  int channel(String key) => valueAt(stop[key] as Json, at).round().clamp(0, 255);
  return (channel('a') << 24) | (channel('r') << 16) | (channel('g') << 8) | channel('b');
}

class FillPanel extends StatefulWidget {
  const FillPanel(this.editor, this.clip, {super.key, required this.onPipette});

  final EditorController editor;
  final ClipView clip;

  /// Ambil warna dari preview, lalu panggil `apply`.
  final void Function(void Function(int color) apply) onPipette;

  @override
  State<FillPanel> createState() => _FillPanelState();
}

class _FillPanelState extends State<FillPanel> {
  int _selected = 0;

  Future<void> _pickMedia(Json fill, {required bool video}) async {
    final group = video
        ? const XTypeGroup(label: 'Video', extensions: ['mp4', 'mov', 'mkv', 'webm'], mimeTypes: ['video/*'])
        : const XTypeGroup(label: 'Gambar', extensions: ['png', 'jpg', 'jpeg', 'webp'], mimeTypes: ['image/*']);
    final file = await openFile(acceptedTypeGroups: [group]);
    if (file == null) return;
    final id = widget.clip.id;
    final reply =
        await widget.editor.runSlow({'cmd': 'import', 'path': file.path, 'name': file.name, 'place': false});
    final source = reply?['selected'] as String?;
    if (source == null) return;
    widget.editor.patch({
      'ui_fill': {
        ...fill,
        'kind': 'Media',
        'media': {'sourceId': source, 'startUs': 0, 'zoom': param(1), 'x': param(0.5), 'y': param(0.5)},
      }
    }, ids: [id]);
  }

  @override
  Widget build(BuildContext context) {
    final editor = widget.editor;
    final Json fill = widget.clip.data['ui_fill'] as Json? ??
        {'kind': 'None', 'stops': [_stop(0, 0xFF7C5CFF), _stop(1, 0xFF2DD4BF)], 'angle': param(0), 'opacity': param(1)};
    final offset = editor.local;
    final kind = fill['kind'] as String;
    final stops = [for (final s in fill['stops'] as List) s as Json];
    final selected = _selected.clamp(0, stops.length - 1);
    final gradient = const ['Linear', 'Radial', 'Sweep'].contains(kind);
    final media = fill['media'] as Json?;

    void save(Map<String, Object?> change, [int? gesture]) => editor.patch({
          'ui_fill': {...fill, ...change}
        }, gesture: gesture);
    void saveStop(int index, Json next, [int? gesture]) =>
        save({'stops': [for (final (i, s) in stops.indexed) i == index ? next : s]}, gesture);
    void recolor(int index, int color, [int? gesture]) {
      final next = {...stops[index]};
      for (final (key, value) in [
        ('r', (color >> 16) & 255),
        ('g', (color >> 8) & 255),
        ('b', color & 255),
        ('a', (color >> 24) & 255),
      ]) {
        next[key] = setAt(next[key] as Json, offset, value.toDouble());
      }
      saveStop(index, next, gesture);
    }

    Widget slider(String label, Json value, double low, double high, ValueChanged<Json> apply,
            [String Function(double)? shown]) =>
        PanelSlider(label, valueAt(value, offset), low, high, (v, g) => apply(setAt(value, offset, v)), shown: shown);

    final target = gradient ? selected : 0;
    return ListView(padding: const EdgeInsets.all(12), children: [
      Chips([
        for (final (value, label) in const [('None', 'Tanpa'), ('Solid', 'Warna'), ('Linear', 'Gradasi'), ('Media', 'Media')])
          ChoiceChip(
            label: Text(label),
            selected: kind == value || (value == 'Linear' && gradient),
            onSelected: (_) {
              if (value == 'None') {
                editor.patch({'ui_fill': null});
              } else if (!(value == 'Linear' && gradient)) {
                save({'kind': value});
              }
            },
          ),
      ]),
      if (kind != 'None') ...[
        if (widget.clip.media) Text('Lapisan warna di atas video/gambar.', style: Theme.of(context).textTheme.labelSmall),
        _keyRow(editor, fill, (next) => editor.patch({'ui_fill': next})),
        slider('Transparansi', fill['opacity'] as Json, 0, 1, (p) => editor.patch({'ui_fill': {...fill, 'opacity': p}}), percent),
      ],
      if (kind == 'Media') ...[
        Chips([
          ActionChip(label: const Text('Pilih foto'), onPressed: () => _pickMedia(fill, video: false)),
          ActionChip(label: const Text('Pilih video'), onPressed: () => _pickMedia(fill, video: true)),
        ]),
        if (media == null)
          const Text('Pilih foto atau video untuk mengisi klip ini.')
        else ...[
          slider('Zoom', media['zoom'] as Json, 1, 5, (p) => save({'media': {...media, 'zoom': p}}), percent),
          slider('Geser X', media['x'] as Json, 0, 1, (p) => save({'media': {...media, 'x': p}}), percent),
          slider('Geser Y', media['y'] as Json, 0, 1, (p) => save({'media': {...media, 'y': p}}), percent),
        ],
      ],
      if (gradient) ...[
        Choices<String>(const {'Linear': 'Lurus', 'Radial': 'Bulat', 'Sweep': 'Putar'}, kind, (v) => save({'kind': v})),
        const SizedBox(height: 8),
        Container(
          height: 22,
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(4),
            gradient: LinearGradient(
              colors: [for (final s in _sorted(stops, offset)) Color(_colorAt(s, offset))],
              stops: [for (final s in _sorted(stops, offset)) valueAt(s['pos'] as Json, offset).clamp(0.0, 1.0)],
            ),
          ),
        ),
        Chips([
          for (final (i, s) in stops.indexed)
            ChoiceChip(
              avatar: CircleAvatar(backgroundColor: Color(_colorAt(s, offset))),
              label: Text('Titik ${i + 1}'),
              selected: i == selected,
              onSelected: (_) => setState(() => _selected = i),
            ),
          ActionChip(
            label: const Text('+ Titik'),
            onPressed: stops.length >= 5
                ? null
                : () {
                    save({'stops': [...stops, _stop(0.5, _colorAt(stops[selected], offset))]});
                    setState(() => _selected = stops.length);
                  },
          ),
          ActionChip(
            label: const Text('Hapus titik'),
            onPressed: stops.length <= 2
                ? null
                : () => save({'stops': [for (final (i, s) in stops.indexed) if (i != selected) s]}),
          ),
        ]),
        slider('Posisi titik', stops[selected]['pos'] as Json, 0, 1, (p) => saveStop(selected, {...stops[selected], 'pos': p}),
            percent),
        if (kind != 'Radial')
          slider('Sudut', fill['angle'] as Json, 0, 360, (p) => save({'angle': p}), degrees),
      ],
      if (gradient || kind == 'Solid')
        ColorRow(
          'Warna',
          _colorAt(stops[target], offset),
          (c) => recolor(target, c!),
          onPipette: () => widget.onPipette((c) => recolor(target, c)),
        ),
    ]);
  }

  List<Json> _sorted(List<Json> stops, int at) =>
      [...stops]..sort((a, b) => valueAt(a['pos'] as Json, at).compareTo(valueAt(b['pos'] as Json, at)));
}

class LayerStylePanel extends StatefulWidget {
  const LayerStylePanel(this.editor, this.clip, {super.key});

  final EditorController editor;
  final ClipView clip;

  @override
  State<LayerStylePanel> createState() => _LayerStylePanelState();
}

class _LayerStylePanelState extends State<LayerStylePanel> {
  bool _shadowTab = false;

  @override
  Widget build(BuildContext context) {
    final editor = widget.editor;
    final Json style = widget.clip.data['ui_style'] as Json? ?? {'borders': <Json>[]};
    final borders = [for (final b in style['borders'] as List? ?? const []) b as Json];
    final shadow = style['shadow'] as Json?;
    final side = editor.project.shortSide.toDouble();
    final offset = editor.local;

    void save(List<Json> borders, Json? shadow, [int? gesture]) {
      final empty = borders.isEmpty && shadow == null;
      editor.patch({
        'ui_style': empty ? null : {'borders': borders, 'shadow': ?shadow}
      }, gesture: gesture);
    }

    Widget slider(String label, Json value, double low, double high, void Function(Json, int) apply,
            [String Function(double)? shown]) =>
        PanelSlider(label, valueAt(value, offset), low, high, (v, g) => apply(setAt(value, offset, v), g), shown: shown);

    return ListView(padding: const EdgeInsets.all(12), children: [
      Choices<bool>(const {false: 'Border', true: 'Bayangan'}, _shadowTab, (v) => setState(() => _shadowTab = v)),
      if (borders.isNotEmpty || shadow != null)
        _keyRow(editor, style, (next) => editor.patch({'ui_style': next})),
      if (!_shadowTab) ...[
        for (final (i, border) in borders.indexed) ...[
          Row(children: [
            Text('Border ${i + 1}'),
            TextButton(
              onPressed: () => save([for (final (k, b) in borders.indexed) if (k != i) b], shadow),
              child: const Text('Hapus'),
            ),
          ]),
          Choices<String>(
            const {'Inside': 'Dalam', 'Center': 'Tengah', 'Outside': 'Luar'},
            border['position'] as String? ?? 'Outside',
            (v) => save([for (final (k, b) in borders.indexed) k == i ? {...b, 'position': v} : b], shadow),
          ),
          ColorRow('Warna', border['color'] as int,
              (c) => save([for (final (k, b) in borders.indexed) k == i ? {...b, 'color': c} : b], shadow)),
          slider('Tebal', border['width'] as Json, 0, side * 0.05,
              (p, g) => save([for (final (k, b) in borders.indexed) k == i ? {...b, 'width': p} : b], shadow, g)),
        ],
        if (borders.length < 3)
          ActionChip(
            label: const Text('+ Tambah border'),
            onPressed: () => save([
              ...borders,
              {
                'position': 'Outside',
                'color': const [0xFFFFFFFF, 0xFF000000, 0xFF2DD4BF][borders.length],
                'width': param(side * 0.01),
              }
            ], shadow),
          ),
      ] else ...[
        SwitchListTile(
          title: const Text('Bayangan'),
          value: shadow != null,
          onChanged: (on) => save(
              borders,
              on
                  ? {
                      'color': 0xFF000000,
                      'blur': param(side * 0.015),
                      'alpha': param(0.7),
                      'x': param(side * 0.01),
                      'y': param(side * 0.01),
                    }
                  : null),
        ),
        if (shadow != null) ...[
          ColorRow('Warna', shadow['color'] as int, (c) => save(borders, {...shadow, 'color': c})),
          slider('Blur', shadow['blur'] as Json, 0, side * 0.08, (p, g) => save(borders, {...shadow, 'blur': p}, g)),
          slider('Alpha', shadow['alpha'] as Json, 0, 1, (p, g) => save(borders, {...shadow, 'alpha': p}, g), percent),
          slider('Posisi X', shadow['x'] as Json, -side * 0.08, side * 0.08,
              (p, g) => save(borders, {...shadow, 'x': p}, g)),
          slider('Posisi Y', shadow['y'] as Json, -side * 0.08, side * 0.08,
              (p, g) => save(borders, {...shadow, 'y': p}, g)),
        ],
      ],
    ]);
  }
}
