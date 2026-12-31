// Panel kecepatan, suara, efek, chroma, transisi, dan bingkai.
import 'dart:math';

import 'package:flutter/material.dart';

import '../controller.dart';
import '../project.dart';
import '../widgets.dart';

class SpeedPanel extends StatelessWidget {
  const SpeedPanel(this.editor, this.clip, {super.key});

  final EditorController editor;
  final ClipView clip;

  @override
  Widget build(BuildContext context) {
    final speed = ((clip.data['speed'] as Json?)?['keyframes'] as List?)?.firstOrNull;
    final current = speed == null ? 1.0 : ((speed as Json)['value'] as num).toDouble();
    void set(double value) => editor.run({'cmd': 'speed', 'id': clip.id, 'speed': value});
    return ListView(padding: const EdgeInsets.all(12), children: [
      Text('Durasi ${seconds(clip.duration / 1e6)}'),
      const SizedBox(height: 8),
      Choices<double>(
        const {0.25: '0.25x', 0.5: '0.5x', 0.75: '0.75x', 1: '1x', 1.5: '1.5x', 2: '2x', 3: '3x', 4: '4x'},
        current,
        set,
      ),
      PanelSlider('Kecepatan', current, 0.1, 8, (v, _) => set((v * 20).round() / 20),
          shown: (v) => '${v.toStringAsFixed(2)}x', live: false),
    ]);
  }
}

class VolumePanel extends StatelessWidget {
  const VolumePanel(this.editor, this.clip, {super.key});

  final EditorController editor;
  final ClipView clip;

  @override
  Widget build(BuildContext context) {
    final volume = clip.number('ui_volume', 1);
    final fadeIn = clip.number('ui_fade_in', 0) / 1e6;
    final fadeOut = clip.number('ui_fade_out', 0) / 1e6;
    final longest = min(clip.duration / 2e6, 10.0);
    void set(double v, double i, double o, int gesture) => editor.patch(
        {'ui_volume': v, 'ui_fade_in': (i * 1e6).round(), 'ui_fade_out': (o * 1e6).round()},
        gesture: gesture);
    return ListView(padding: const EdgeInsets.all(12), children: [
      PanelSlider('Volume', volume, 0, 2, (v, g) => set(v, fadeIn, fadeOut, g), shown: percent),
      PanelSlider('Fade masuk', fadeIn, 0, longest, (v, g) => set(volume, v, fadeOut, g), shown: seconds),
      PanelSlider('Fade keluar', fadeOut, 0, longest, (v, g) => set(volume, fadeIn, v, g), shown: seconds),
    ]);
  }
}

const Map<String, double> _plain = {
  'brightness': 0, 'contrast': 1, 'saturation': 1, 'grayscale': 0,
  'blur': 0, 'temperature': 0, 'fade': 0, 'vignette': 0,
};

const Map<String, Map<String, double>> _filters = {
  'Asli': {},
  'Sinematik': {'contrast': 1.15, 'saturation': 0.85, 'temperature': -0.2, 'vignette': 0.45},
  'Hangat': {'brightness': 0.02, 'saturation': 1.1, 'temperature': 0.5},
  'Dingin': {'contrast': 1.05, 'temperature': -0.5},
  'Vintage': {'contrast': 0.92, 'saturation': 0.7, 'temperature': 0.35, 'fade': 0.6, 'vignette': 0.35},
  'Senja': {'contrast': 1.1, 'saturation': 1.25, 'temperature': 0.75, 'vignette': 0.2},
  'Cerah': {'brightness': 0.08, 'contrast': 1.1, 'saturation': 1.15},
  'Tegas': {'contrast': 1.3, 'saturation': 1.1},
  'Pudar': {'brightness': 0.06, 'contrast': 0.85, 'saturation': 0.8},
  'Hitam Putih': {'contrast': 1.1, 'saturation': 0},
  'Noir': {'contrast': 1.35, 'saturation': 0, 'vignette': 0.6},
};

const _adjustments = [
  ('brightness', 'Kecerahan', -0.5, 0.5),
  ('contrast', 'Kontras', 0.5, 1.5),
  ('saturation', 'Saturasi', 0.0, 2.0),
  ('temperature', 'Suhu', -1.0, 1.0),
  ('fade', 'Angkat hitam', 0.0, 1.0),
  ('vignette', 'Vinyet', 0.0, 1.0),
  ('blur', 'Blur', 0.0, 40.0),
];

class EffectsPanel extends StatelessWidget {
  const EffectsPanel(this.editor, this.clip, {super.key});

  final EditorController editor;
  final ClipView clip;

  Map<String, double> get _current {
    final saved = clip.data['effects'] as Json?;
    return {
      for (final e in _plain.entries)
        e.key: ((((saved?[e.key] as Json?)?['keyframes'] as List?)?.firstOrNull as Json?)?['value'] as num?)
                ?.toDouble() ??
            e.value,
    };
  }

  void _save(Map<String, double> values, [int? gesture]) {
    final plain = values.entries.every((e) => e.value == _plain[e.key]);
    editor.patch({
      'effects': plain
          ? null
          : {
              for (final e in values.entries)
                e.key: {
                  'keyframes': [
                    {'at': 0, 'value': e.value, 'easing': 'Linear'}
                  ]
                }
            }
    }, gesture: gesture);
  }

  @override
  Widget build(BuildContext context) {
    final current = _current;
    return ListView(padding: const EdgeInsets.all(12), children: [
      Chips([
        for (final filter in _filters.entries)
          ActionChip(label: Text(filter.key), onPressed: () => _save({..._plain, ...filter.value})),
      ]),
      for (final (key, label, low, high) in _adjustments)
        PanelSlider(label, current[key]!, low, high, (v, g) => _save({...current, key: v}, g),
            shown: key == 'blur' ? null : percent),
      TextButton(onPressed: () => _save({..._plain}), child: const Text('Reset semua')),
    ]);
  }
}

class ChromaPanel extends StatelessWidget {
  const ChromaPanel(this.editor, this.clip, {super.key, required this.onPipette});

  final EditorController editor;
  final ClipView clip;
  final VoidCallback onPipette;

  @override
  Widget build(BuildContext context) {
    final saved = clip.data['chroma'] as Json?;
    final hue = (saved?['ui_hue'] as num?)?.toDouble() ?? 140;
    double value(String key, double fallback) => (saved?[key] as num?)?.toDouble() ?? fallback;
    final similarity = value('similarity', 0.18), smoothness = value('smoothness', 0.1), spill = value('spill', 0.8);

    void save(double h, double s, double m, double p, [int? gesture]) {
      editor.patch({'chroma': chromaJson(h, s, m, p)}, gesture: gesture);
    }

    return ListView(padding: const EdgeInsets.all(12), children: [
      Chips([
        ChoiceChip(label: const Text('Mati'), selected: saved == null, onSelected: (_) => editor.patch({'chroma': null})),
        ChoiceChip(
          label: const Text('Layar hijau'),
          selected: saved != null && hue == 140,
          onSelected: (_) => save(140, similarity, smoothness, spill),
        ),
        ChoiceChip(
          label: const Text('Layar biru'),
          selected: saved != null && hue == 220,
          onSelected: (_) => save(220, similarity, smoothness, spill),
        ),
        ActionChip(avatar: const Icon(Icons.colorize, size: 16), label: const Text('Pipet'), onPressed: onPipette),
      ]),
      if (saved != null) ...[
        Text('■ Warna yang dihapus', style: TextStyle(color: HSVColor.fromAHSV(1, hue, 1, 0.75).toColor())),
        PanelSlider('Warna', hue, 0, 359, (v, g) => save(v, similarity, smoothness, spill, g), shown: degrees),
        PanelSlider('Kekuatan', similarity, 0.02, 0.5, (v, g) => save(hue, v, smoothness, spill, g), shown: percent),
        PanelSlider('Halus tepi', smoothness, 0, 0.3, (v, g) => save(hue, similarity, v, spill, g), shown: percent),
        PanelSlider('Buang pantulan', spill, 0, 1, (v, g) => save(hue, similarity, smoothness, v, g), shown: percent),
      ],
    ]);
  }
}

Json chromaJson(double hue, double similarity, double smoothness, double spill) {
  final color = HSVColor.fromAHSV(1, hue.clamp(0, 359.9), 1, 0.75).toColor().toARGB32();
  return {
    'color': [(color >> 16) & 255, (color >> 8) & 255, color & 255],
    'similarity': similarity,
    'smoothness': smoothness,
    'spill': spill,
    'ui_hue': hue,
  };
}

const _transitions = {
  'Crossfade': 'Crossfade',
  'FadeFromBlack': 'Fade dari hitam',
  'SlideLeft': 'Geser kiri',
  'SlideRight': 'Geser kanan',
  'SlideUp': 'Geser atas',
  'Zoom': 'Zoom',
  'Wipe': 'Sapu',
  'Blur': 'Blur',
};

class TransitionPanel extends StatelessWidget {
  const TransitionPanel(this.editor, this.clip, {super.key});

  final EditorController editor;
  final ClipView clip;

  Widget _side(String key, String title, Map<String, String> types) {
    final saved = clip.data[key] as Json?;
    final type = saved?.keys.firstOrNull;
    final length = type == null ? 0.5 : ((saved![type] as Json)['duration'] as num) / 1e6;
    Json make(String type, double length) => {
          type: {'duration': (length * 1e6).round()}
        };
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Text(title),
      Choices<String>(
        {'': 'Tanpa', ...types},
        type ?? '',
        (next) => editor.patch({key: next.isEmpty ? null : make(next, length)}),
      ),
      if (type != null)
        PanelSlider('Durasi', length, 0.1, 2, (v, g) => editor.patch({key: make(type, v)}, gesture: g), shown: seconds),
    ]);
  }

  @override
  Widget build(BuildContext context) => ListView(padding: const EdgeInsets.all(12), children: [
        _side('transition_in', 'Transisi masuk', _transitions),
        const SizedBox(height: 8),
        _side('transition_out', 'Transisi keluar', const {'FadeToBlack': 'Fade ke hitam'}),
      ]);
}

class FramePanel extends StatelessWidget {
  const FramePanel(this.editor, this.clip, {super.key});

  final EditorController editor;
  final ClipView clip;

  @override
  Widget build(BuildContext context) {
    final saved = clip.data['framing'] as Json? ?? const {};
    final Json current = {
      'quarter_turns': 0, 'flip_horizontal': false, 'flip_vertical': false,
      'crop_left': 0.0, 'crop_top': 0.0, 'crop_right': 0.0, 'crop_bottom': 0.0,
      ...saved,
    };
    void save(Json change, [int? gesture]) => editor.patch({
          'framing': {...current, ...change}
        }, gesture: gesture);
    return ListView(padding: const EdgeInsets.all(12), children: [
      Chips([
        ActionChip(
          label: const Text('Putar 90°'),
          onPressed: () => save({'quarter_turns': ((current['quarter_turns'] as num).toInt() + 1) % 4}),
        ),
        FilterChip(
          label: const Text('Balik kiri-kanan'),
          selected: current['flip_horizontal'] as bool,
          onSelected: (v) => save({'flip_horizontal': v}),
        ),
        FilterChip(
          label: const Text('Balik atas-bawah'),
          selected: current['flip_vertical'] as bool,
          onSelected: (v) => save({'flip_vertical': v}),
        ),
        ActionChip(label: const Text('Reset'), onPressed: () => editor.patch({'framing': null})),
      ]),
      for (final (key, label) in const [
        ('crop_left', 'Potong kiri'),
        ('crop_right', 'Potong kanan'),
        ('crop_top', 'Potong atas'),
        ('crop_bottom', 'Potong bawah'),
      ])
        PanelSlider(label, (current[key] as num).toDouble(), 0, 0.45, (v, g) => save({key: v}, g), shown: percent),
    ]);
  }
}
