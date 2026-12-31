// Panel teks, bentuk, dan garis tepi bentuk.
import 'package:flutter/material.dart';

import '../controller.dart';
import '../fonts.dart';
import '../params.dart';
import '../project.dart';
import '../widgets.dart';
import 'curve.dart';

const _plain = {'color': [255, 255, 255, 255], 'outline': null, 'shadow': null, 'background': null};

const _presets = <String, Map<String, Object?>>{
  'Polos': {},
  'Judul tebal': {
    'bold': true,
    'outline': {'color': [0, 0, 0, 255], 'width': 0.08},
  },
  'Subtitle': {
    'bold': false,
    'background': [0, 0, 0, 153],
  },
  'Neon': {
    'shadow': {'color': [45, 212, 191, 255], 'dx': 0.0, 'dy': 0.0, 'blur': 0.18},
  },
  'Pop': {
    'color': [255, 204, 0, 255],
    'bold': true,
    'outline': {'color': [0, 0, 0, 255], 'width': 0.06},
    'shadow': {'color': [255, 45, 146, 255], 'dx': 0.1, 'dy': 0.1, 'blur': 0.0},
  },
};

class TextPanel extends StatelessWidget {
  const TextPanel(this.editor, this.clip, {super.key});

  final EditorController editor;
  final ClipView clip;

  @override
  Widget build(BuildContext context) {
    final text = clip.text!;
    final side = editor.project.shortSide.toDouble();
    void save(Map<String, Object?> change, [int? gesture]) => editor.patch({
          'text': {...text, ...change}
        }, gesture: gesture);
    double value(Object? v, double fallback) => (v as num?)?.toDouble() ?? fallback;
    final outline = text['outline'] as Json?;
    final shadow = text['shadow'] as Json?;

    return ListView(padding: const EdgeInsets.all(12), children: [
      Chips([
        ActionChip(
          avatar: const Icon(Icons.edit, size: 16),
          label: const Text('Ubah teks'),
          onPressed: () async {
            final next = await askText(context, 'Teks', text['content'] as String);
            if (next != null) save({'content': next});
          },
        ),
        ActionChip(
          label: Text(text['font'] as String? ?? 'Font'),
          onPressed: () async {
            final family = await pickFont(context, editor.core);
            if (family != null) save({'font': family.isEmpty ? null : family});
          },
        ),
        FilterChip(label: const Text('Tebal'), selected: text['bold'] == true, onSelected: (v) => save({'bold': v})),
        FilterChip(label: const Text('Miring'), selected: text['italic'] == true, onSelected: (v) => save({'italic': v})),
      ]),
      const SizedBox(height: 6),
      Chips([
        for (final preset in _presets.entries)
          ActionChip(label: Text(preset.key), onPressed: () => save({..._plain, ...preset.value})),
      ]),
      const SizedBox(height: 6),
      Choices<String>(const {'Left': 'Kiri', 'Center': 'Tengah', 'Right': 'Kanan'}, text['align'] as String? ?? 'Center',
          (v) => save({'align': v})),
      PanelSlider('Ukuran', value(text['font_size'], side * 0.09), side * 0.02, side * 0.4,
          (v, g) => save({'font_size': v}, g)),
      PanelSlider('Jarak huruf', value(text['letter_spacing'], 0), -0.05, 0.4,
          (v, g) => save({'letter_spacing': v}, g), shown: percent),
      ColorRow('Warna', argbFrom(text['color']), (c) => save({'color': rgbaOf(c!)})),
      ColorRow('Latar', argbFrom(text['background']), (c) => save({'background': c == null ? null : rgbaOf(c)}),
          allowNone: true),
      ColorRow(
        'Garis',
        argbFrom(outline?['color']),
        (c) => save({'outline': c == null ? null : {'color': rgbaOf(c), 'width': value(outline?['width'], 0.06)}}),
        allowNone: true,
      ),
      if (outline != null)
        PanelSlider('Tebal garis', value(outline['width'], 0.06), 0.01, 0.2,
            (v, g) => save({'outline': {...outline, 'width': v}}, g), shown: percent),
      ColorRow(
        'Bayangan',
        argbFrom(shadow?['color']),
        (c) => save({
          'shadow': c == null
              ? null
              : {'dx': 0.06, 'dy': 0.06, 'blur': 0.04, ...?shadow, 'color': rgbaOf(c)}
        }),
        allowNone: true,
      ),
      if (shadow != null) ...[
        PanelSlider('Jarak', value(shadow['dx'], 0.06), 0, 0.3,
            (v, g) => save({'shadow': {...shadow, 'dx': v, 'dy': v}}, g), shown: percent),
        PanelSlider('Kabur', value(shadow['blur'], 0.04), 0, 0.3, (v, g) => save({'shadow': {...shadow, 'blur': v}}, g),
            shown: percent),
      ],
    ]);
  }
}

class ShapePanel extends StatelessWidget {
  const ShapePanel(this.editor, this.clip, {super.key});

  final EditorController editor;
  final ClipView clip;

  @override
  Widget build(BuildContext context) {
    final shape = clip.shape!;
    double value(String key, double fallback) => (shape[key] as num?)?.toDouble() ?? fallback;
    void save(Map<String, Object?> change, [int? gesture]) => editor.patch({
          'shape': {...shape, ...change}
        }, gesture: gesture);
    return ListView(padding: const EdgeInsets.all(12), children: [
      ColorRow('Isi', argbFrom(shape['fill']), (c) => save({'fill': c == null ? null : rgbaOf(c)}), allowNone: true),
      PanelSlider('Ukuran', value('size', 0.35), 0.03, 1.5, (v, g) => save({'size': v}, g), shown: percent),
      PanelSlider('Lebar', value('stretch', 1), 0.2, 6, (v, g) => save({'stretch': v}, g), shown: percent),
      PanelSlider('Putar', value('rotation', 0), -180, 180, (v, g) => save({'rotation': v}, g), shown: degrees),
    ]);
  }
}

const _ends = {
  'None': 'Tanpa',
  'Arrow': '▶ Panah',
  'Circle': '● Bulatan',
  'Square': '■ Kotak',
  'Diamond': '◆ Belah',
  'Bar': '| Palang',
};

class StrokePanel extends StatelessWidget {
  const StrokePanel(this.editor, this.clip, {super.key});

  final EditorController editor;
  final ClipView clip;

  @override
  Widget build(BuildContext context) {
    final shape = clip.shape!;
    final stroke = shape['stroke'] as Json?;
    final side = editor.project.shortSide.toDouble();
    // Tebal disimpan relatif terhadap tinggi bentuk; slider memakai pixel.
    final unit = ((shape['size'] as num?)?.toDouble() ?? 0.35) * side;
    final width = <String, dynamic>{
      'value': (stroke?['width'] as num?)?.toDouble() ?? 0.04,
      'keys': shape['ui_width_keys'] ?? const <Json>[],
    };
    final offset = editor.local;

    void save(Map<String, Object?> change, [int? gesture]) => editor.patch({
          'shape': {...shape, ...change}
        }, gesture: gesture);
    void saveWidth(Json next, [int? gesture]) {
      final keys = next['keys'] as List;
      final changed = {
        ...shape,
        'stroke': {...?stroke, 'width': next['value']},
        'ui_width_keys': keys,
      };
      if (keys.isEmpty) {
        changed.remove('ui_width_keys');
        changed.remove('stroke_width');
      }
      editor.patch({'shape': changed}, gesture: gesture);
    }

    final keys = allKeys(width);
    final marked = keys.any((k) => ((k['at'] as num) - offset).abs() <= keySnap);
    final path = shape['path'] as String;
    final open = path.split('M').any((part) => part.trim().isNotEmpty && !part.contains('Z'));

    return ListView(padding: const EdgeInsets.all(12), children: [
      SwitchListTile(
        title: const Text('Garis tepi'),
        value: stroke != null,
        onChanged: (on) => save({'stroke': on ? {'color': [0, 0, 0, 255], 'width': width['value']} : null}),
      ),
      if (stroke != null) ...[
        Chips([
          ActionChip(
            label: Text(marked ? '◆ Hapus penanda' : '◇ Tambah penanda'),
            onPressed: editor.inside ? () => saveWidth(marked ? unmark(width, offset) : mark(width, offset)) : null,
          ),
          CurveChip(keys_: keys, at: offset, onChange: (at, curve) => saveWidth(withCurve(width, at, curve))),
        ]),
        ColorRow('Warna', argbFrom(stroke['color']), (c) => save({'stroke': {...stroke, 'color': rgbaOf(c!)}})),
        PanelSlider('Tebal', valueAt(width, offset) * unit, 0, side * 0.08,
            (v, g) => saveWidth(setAt(width, offset, v / unit), g)),
        Choices<String>(const {'Butt': 'Rata', 'Round': 'Bulat', 'Square': 'Kotak'}, shape['cap'] as String? ?? 'Round',
            (v) => save({'cap': v}), title: 'Ujung'),
        Choices<String>(const {'Bevel': 'Miring', 'Round': 'Bulat', 'Miter': 'Lancip'}, shape['join'] as String? ?? 'Round',
            (v) => save({'join': v}), title: 'Sudut'),
        if (open) ...[
          Choices<String>(_ends, shape['start_end'] as String? ?? 'None', (v) => save({'start_end': v}), title: 'Awal'),
          Choices<String>(_ends, shape['end_end'] as String? ?? 'None', (v) => save({'end_end': v}), title: 'Akhir'),
        ] else
          const Text('Hiasan awal/akhir hanya untuk garis terbuka.'),
      ],
    ]);
  }
}
