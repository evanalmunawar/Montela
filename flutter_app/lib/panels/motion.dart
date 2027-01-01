// Panel gerak (penanda), animasi sekali ketuk, animasi teks, dan blending.
import 'package:flutter/material.dart';

import '../controller.dart';
import '../params.dart';
import '../project.dart';
import '../widgets.dart';
import 'curve.dart';

/// Posisi klip di playhead: x, y, scale, rotation, opacity, width, height.
Json? poseAt(EditorController editor, ClipView clip) {
  try {
    return editor.core.call({'cmd': 'pose_at', 'id': clip.id, 'at': editor.playhead})['pose'] as Json;
  } catch (error) {
    editor.onError?.call(error);
    return null;
  }
}

void setPose(EditorController editor, ClipView clip, Json pose, Map<String, double> change, int gesture) {
  double value(String key) => change[key] ?? (pose[key] as num).toDouble();
  editor.run({
    'cmd': 'set_pose',
    'id': clip.id,
    'at': editor.playhead,
    'x': value('x'),
    'y': value('y'),
    'scale': value('scale'),
    'rotation': value('rotation'),
    'opacity': value('opacity'),
    'now': gesture,
  });
}

/// Tombol penanda posisi dan kurvanya, dipakai panel Gerak dan Blend.
class _KeyRow extends StatelessWidget {
  const _KeyRow(this.editor, this.clip, {this.extra = const []});

  final EditorController editor;
  final ClipView clip;
  final List<Widget> extra;

  @override
  Widget build(BuildContext context) {
    final keys = [for (final k in clip.data['ui_keys'] as List? ?? const []) k as Json];
    final offset = editor.local;
    int at(Json k) => (k['at'] as num).toInt();
    final marked = keys.any((k) => (at(k) - offset).abs() <= keySnap);
    final before = keys.where((k) => at(k) < offset - keySnap).lastOrNull;
    final after = keys.where((k) => at(k) > offset + keySnap).firstOrNull;
    return Chips([
      MarkerButton(
        marked: marked,
        onPressed: editor.inside ? () => editor.run({'cmd': 'toggle_key', 'id': clip.id, 'at': editor.playhead}) : null,
      ),
      if (keys.isNotEmpty) ...[
        IconButton(
          visualDensity: VisualDensity.compact,
          tooltip: 'Penanda sebelumnya',
          icon: const Icon(Icons.skip_previous),
          onPressed: before == null ? null : () => editor.seek(clip.start + at(before)),
        ),
        IconButton(
          visualDensity: VisualDensity.compact,
          tooltip: 'Penanda berikutnya',
          icon: const Icon(Icons.skip_next),
          onPressed: after == null ? null : () => editor.seek(clip.start + at(after)),
        ),
      ],
      CurveChip(
        keys_: keys,
        at: offset,
        onChange: (at, curve) => editor.run({'cmd': 'key_curve', 'id': clip.id, 'offset': at, 'curve': curve}),
      ),
      ...extra,
    ]);
  }
}

class MotionPanel extends StatelessWidget {
  const MotionPanel(this.editor, this.clip, {super.key});

  final EditorController editor;
  final ClipView clip;

  @override
  Widget build(BuildContext context) {
    final pose = poseAt(editor, clip);
    if (pose == null) return const SizedBox.shrink();
    double value(String key) => (pose[key] as num).toDouble();
    final width = value('width'), height = value('height');
    final scale = value('scale');
    final outW = editor.project.width.toDouble(), outH = editor.project.height.toDouble();
    // Slider posisi memakai titik tengah klip relatif tengah video.
    final centerX = value('x') + width * scale / 2 - outW / 2;
    final centerY = value('y') + height * scale / 2 - outH / 2;
    void set(Map<String, double> change, int gesture) => setPose(editor, clip, pose, change, gesture);

    return ListView(padding: const EdgeInsets.all(12), children: [
      _KeyRow(editor, clip, extra: [
        ActionChip(
          label: const Text('Reset'),
          onPressed: () => editor.patch({
            'ui_x': (outW - width) / 2,
            'ui_y': (outH - height) / 2,
            'ui_scale': 1.0,
            'ui_rotation': 0.0,
            'ui_opacity': 1.0,
            'ui_keys': null,
          }),
        ),
      ]),
      if (!editor.inside) const Text('Geser playhead ke dalam klip untuk menaruh penanda.'),
      PanelSlider('Kiri-kanan', centerX, -outW, outW, (v, g) => set({'x': v + outW / 2 - width * scale / 2}, g)),
      PanelSlider('Atas-bawah', centerY, -outH, outH, (v, g) => set({'y': v + outH / 2 - height * scale / 2}, g)),
      PanelSlider(
        clip.kind == 'camera' ? 'Zoom' : 'Ukuran',
        scale,
        0.02,
        4,
        (v, g) => set({'scale': v, 'x': value('x') - (v - scale) * width / 2, 'y': value('y') - (v - scale) * height / 2}, g),
        shown: percent,
      ),
      PanelSlider('Putar', value('rotation'), -360, 360, (v, g) => set({'rotation': v}, g), shown: degrees),
    ]);
  }
}

const _blendModes = [
  'Normal', 'Multiply', 'Screen', 'Overlay', 'Add', 'Darken', 'Lighten', 'SoftLight', 'Difference',
  'DarkerColor', 'ColorBurn', 'LinearBurn', 'LighterColor', 'ColorDodge', 'HardLight', 'SoftOverlay',
  'VividLight', 'LinearLight', 'PinLight', 'Exclusion', 'Subtract', 'Divide', 'Hue', 'Saturation',
  'Color', 'Luminosity', 'Mask', 'Exclude',
];

class BlendPanel extends StatelessWidget {
  const BlendPanel(this.editor, this.clip, {super.key});

  final EditorController editor;
  final ClipView clip;

  @override
  Widget build(BuildContext context) {
    final pose = poseAt(editor, clip);
    if (pose == null) return const SizedBox.shrink();
    final blend = clip.data['blend'] as String? ?? 'Normal';
    return ListView(padding: const EdgeInsets.all(12), children: [
      PanelSlider('Opacity', (pose['opacity'] as num).toDouble(), 0, 1,
          (v, g) => setPose(editor, clip, pose, {'opacity': v}, g), shown: percent),
      _KeyRow(editor, clip),
      const SizedBox(height: 8),
      Wrap(spacing: 6, runSpacing: 4, children: [
        for (final mode in _blendModes)
          ChoiceChip(
            label: Text(mode),
            selected: blend == mode,
            onSelected: (_) => editor.patch({'blend': mode == 'Normal' ? null : mode}),
          ),
      ]),
    ]);
  }
}

/// nama: (label, durasi bawaan)
const _entrances = {
  'FADE': ('Pudar', 500000),
  'LEFT': ('Geser kiri', 500000),
  'RIGHT': ('Geser kanan', 500000),
  'TOP': ('Geser atas', 500000),
  'BOTTOM': ('Geser bawah', 500000),
  'ZOOM_IN': ('Zoom besar', 500000),
  'ZOOM_OUT': ('Zoom kecil', 500000),
  'SPIN': ('Putar', 500000),
  'BOUNCE': ('Pantul', 500000),
  'POP': ('Pop', 800000),
  'DROP': ('Jatuh pantul', 1000000),
  'SLIDE': ('Geser halus', 500000),
};

const _loops = {
  'PULSE': ('Denyut', 1000000),
  'SHAKE': ('Goyang', 300000),
  'FLOAT': ('Melayang', 2000000),
};

const _letters = {
  'TYPEWRITER': ('Mesin ketik', 1500000),
  'RISE': ('Huruf naik', 1200000),
  'WAVE': ('Gelombang', 1000000),
  'WORDS': ('Kata per kata', 1500000),
};

class AnimPanel extends StatefulWidget {
  const AnimPanel(this.editor, this.clip, {super.key});

  final EditorController editor;
  final ClipView clip;

  @override
  State<AnimPanel> createState() => _AnimPanelState();
}

class _AnimPanelState extends State<AnimPanel> {
  String _slot = 'ui_anim_in';

  @override
  Widget build(BuildContext context) {
    final editor = widget.editor;
    final clip = widget.clip;
    final slot = clip.text == null && _slot == 'ui_text_anim' ? 'ui_anim_in' : _slot;
    final types = switch (slot) { 'ui_anim_loop' => _loops, 'ui_text_anim' => _letters, _ => _entrances };
    final saved = clip.data[slot] as Json?;
    final type = saved?['type'] as String?;
    Json make(String type, int duration) => {
          'type': type,
          'duration': duration,
          if (slot == 'ui_text_anim') 'keys': const <Json>[],
        };

    void choose(String? next) {
      final set = <String, Object?>{slot: next == null ? null : make(next, types[next]!.$2)};
      // Posisi dasar ikut dicatat supaya animasi berangkat dari tempat klip sekarang.
      if (next != null && slot != 'ui_text_anim' && !clip.data.containsKey('ui_x')) {
        final pose = poseAt(editor, clip);
        if (pose != null) {
          set.addAll({'ui_x': pose['x'], 'ui_y': pose['y'], 'ui_scale': pose['scale']});
        }
      }
      editor.patch(set);
      // Putar sebentar dari awal bagian yang dianimasikan.
      if (next != null) {
        editor.seek(slot == 'ui_anim_out' ? clip.end - types[next]!.$2 : clip.start);
      }
    }

    return ListView(padding: const EdgeInsets.all(12), children: [
      Choices<String>(
        {
          'ui_anim_in': 'Masuk',
          'ui_anim_out': 'Keluar',
          'ui_anim_loop': 'Berulang',
          if (clip.text != null) 'ui_text_anim': 'Huruf',
        },
        slot,
        (v) => setState(() => _slot = v),
      ),
      const SizedBox(height: 8),
      Wrap(spacing: 6, runSpacing: 4, children: [
        ChoiceChip(label: const Text('Tanpa'), selected: type == null, onSelected: (_) => choose(null)),
        for (final option in types.entries)
          ChoiceChip(label: Text(option.value.$1), selected: type == option.key, onSelected: (_) => choose(option.key)),
      ]),
      if (type != null)
        PanelSlider(
          slot == 'ui_anim_loop' || type == 'WAVE' ? 'Tiap' : 'Durasi',
          (saved!['duration'] as num) / 1e6,
          slot == 'ui_anim_loop' ? 0.2 : 0.1,
          5,
          (v, g) => editor.patch({slot: make(type, (v * 1e6).round())}, gesture: g),
          shown: seconds,
        ),
    ]);
  }
}
