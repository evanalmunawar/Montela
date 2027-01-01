// Baris alat di bawah timeline dan panel yang sedang dibuka.
import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'controller.dart';
import 'project.dart';
import 'settings.dart';
import 'shapes.dart';
import 'widgets.dart';

/// Panel dan aksi klip; `key` dipakai halaman editor untuk membuka panelnya.
const Map<String, (String, IconData)> tools = {
  'split': ('Potong', Icons.content_cut),
  'cut_left': ('Buang kiri', Icons.first_page),
  'cut_right': ('Buang kanan', Icons.last_page),
  'text': ('Teks', Icons.title),
  'shape': ('Bentuk', Icons.category),
  'stroke': ('Garis tepi', Icons.border_outer),
  'points': ('Edit titik', Icons.polyline),
  'speed': ('Kecepatan', Icons.speed),
  'volume': ('Suara', Icons.volume_up),
  'motion': ('Gerak', Icons.open_with),
  'anim': ('Animasi', Icons.animation),
  'grade': ('Grading', Icons.tonality),
  'fill': ('Warna & isi', Icons.format_color_fill),
  'style': ('Border', Icons.filter_frames),
  'effects': ('Efek', Icons.auto_fix_high),
  'blend': ('Blend', Icons.layers),
  'transition': ('Transisi', Icons.compare),
  'frame': ('Bingkai', Icons.crop_rotate),
  'chroma': ('Chroma', Icons.colorize),
  'parent': ('Induk', Icons.account_tree),
  'detach': ('Lepas suara', Icons.call_split),
  'freeze': ('Bekukan', Icons.ac_unit),
  'duplicate': ('Duplikat', Icons.control_point_duplicate),
  'more': ('Lainnya', Icons.more_horiz),
  'delete': ('Hapus', Icons.delete),
};

List<String> toolsFor(ClipView clip, int playhead) {
  final video = clip.kind == 'video' && clip.visual;
  final under = clip.start < playhead && playhead < clip.end;
  return [
    if (under && !clip.rig) ...['split', 'cut_left', 'cut_right'],
    if (clip.text != null) 'text',
    if (clip.shape != null) ...['shape', 'stroke', 'points'],
    if (clip.timed) ...['speed', 'volume'],
    if (clip.visual) ...['motion', 'parent'],
    if (clip.visual && !clip.rig) ...['anim', 'grade', 'fill', 'style', 'effects', 'blend', 'transition'],
    if (clip.media) ...['frame', 'chroma'],
    if (video) ...['detach', 'freeze'],
    'duplicate',
    'delete',
    'more',
  ];
}

class ToolStrip extends StatelessWidget {
  const ToolStrip(this.items, this.onTap, {super.key});

  /// key: (label, ikon)
  final Map<String, (String, IconData)> items;
  final ValueChanged<String> onTap;

  @override
  Widget build(BuildContext context) => SizedBox(
        height: 62,
        child: ListView(scrollDirection: Axis.horizontal, children: [
          for (final item in items.entries)
            InkWell(
              onTap: () => onTap(item.key),
              child: SizedBox(
                width: 72,
                child: Column(mainAxisAlignment: MainAxisAlignment.center, children: [
                  Icon(item.value.$2, size: 22),
                  const SizedBox(height: 4),
                  Text(item.value.$1, maxLines: 1, style: Theme.of(context).textTheme.labelSmall),
                ]),
              ),
            ),
        ]),
      );
}

const Map<String, (String, IconData)> addTools = {
  'media': ('Media', Icons.add_photo_alternate),
  'audio': ('Musik', Icons.library_music),
  'record': ('Rekam', Icons.mic),
  'addtext': ('Teks', Icons.title),
  'addshape': ('Bentuk', Icons.category),
  'freehand': ('Gambar', Icons.brush),
  'pen': ('Pen', Icons.gesture),
  'null': ('Null', Icons.control_camera),
  'camera': ('Kamera', Icons.videocam),
  'paste': ('Tempel', Icons.content_paste),
  'background': ('Latar', Icons.wallpaper),
  'more': ('Lainnya', Icons.more_horiz),
};

const _video = XTypeGroup(
  label: 'Video dan gambar',
  extensions: ['mp4', 'mov', 'mkv', 'webm', 'avi', '3gp', 'png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp'],
  mimeTypes: ['video/*', 'image/*'],
);
const _sound = XTypeGroup(
  label: 'Suara',
  extensions: ['mp3', 'wav', 'aac', 'm4a', 'ogg', 'flac'],
  mimeTypes: ['audio/*'],
);

Future<void> importFiles(EditorController editor, {required bool audio}) async {
  editor.stop();
  try {
    for (final file in await openFiles(acceptedTypeGroups: [audio ? _sound : _video])) {
      final reply = await editor.runSlow({
        'cmd': 'import',
        'path': file.path,
        'name': file.name,
        'image_us': Settings.instance.imageSeconds * 1000000,
      });
      if (reply == null) return;
    }
  } catch (error) {
    editor.onError?.call(error);
  }
}

Future<void> addText(BuildContext context, EditorController editor) async {
  final content = await askText(context, 'Tulis teks');
  if (content == null) return;
  editor.run({
    'cmd': 'add_layer',
    'at': editor.playhead,
    'duration': Settings.instance.textSeconds * 1000000,
    'data': {
      'text': {
        'content': content,
        'font_size': editor.project.shortSide * 0.09,
        'color': [255, 255, 255, 255],
        'align': 'Center',
        'bold': true,
        'italic': false,
        'block': true,
      }
    },
  });
}

Future<void> addShape(BuildContext context, EditorController editor) async {
  final shape = await pickShape(context);
  if (shape == null) return;
  editor.run({'cmd': 'add_layer', 'at': editor.playhead, 'data': {'shape': shape}});
}

/// Null atau kamera dari awal sepanjang proyek (minimal 5 detik).
void addRig(EditorController editor, String rig) {
  final length = editor.project.duration;
  editor.run({
    'cmd': 'add_layer',
    'at': 0,
    'duration': length > 5000000 ? length : 5000000,
    'data': {'rig': rig},
  });
}

Future<void> record(EditorController editor) async {
  if (editor.recording) return editor.stopRecording();
  if (Platform.isAndroid) {
    final granted = await const MethodChannel('montela/gallery').invokeMethod<bool>('microphone');
    if (granted != true) {
      editor.onError?.call('Izin mikrofon ditolak');
      return;
    }
  }
  await editor.startRecording();
}

const _backgrounds = {'Empty': 'Kosong', 'Black': 'Hitam', 'White': 'Putih', 'Blue': 'Biru', 'Green': 'Hijau'};

void chooseBackground(BuildContext context, EditorController editor) {
  showModalBottomSheet<void>(
    context: context,
    builder: (context) => SafeArea(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Choices<String>(_backgrounds, editor.project.background, (value) {
          Navigator.pop(context);
          editor.run({'cmd': 'background', 'value': value});
        }, title: 'Latar'),
      ),
    ),
  );
}

const _parts = {
  'transform': 'Posisi & ukuran',
  'animation': 'Animasi',
  'effects': 'Efek',
  'layer': 'Border & bayangan',
  'fill': 'Warna & isi',
  'grade': 'Grading',
  'blend': 'Blend',
  'chroma': 'Chroma',
  'text': 'Gaya teks',
};

Future<void> _pasteStyle(BuildContext context, EditorController editor) async {
  final chosen = <String>{..._parts.keys};
  final ok = await showDialog<bool>(
    context: context,
    builder: (context) => StatefulBuilder(
      builder: (context, setState) => AlertDialog(
        title: const Text('Tempel gaya'),
        content: SizedBox(
          width: 320,
          child: ListView(shrinkWrap: true, children: [
            for (final part in _parts.entries)
              CheckboxListTile(
                dense: true,
                title: Text(part.value),
                value: chosen.contains(part.key),
                onChanged: (on) => setState(() => on! ? chosen.add(part.key) : chosen.remove(part.key)),
              ),
          ]),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Batal')),
          FilledButton(onPressed: () => Navigator.pop(context, true), child: const Text('Tempel')),
        ],
      ),
    ),
  );
  if (ok == true) editor.run({'cmd': 'paste_style', 'ids': editor.targets, 'parts': chosen.toList()});
}

/// Menu klip: salin, tempel, pilih banyak, dan urutan baris.
void showClipMenu(BuildContext context, EditorController editor) {
  final ids = editor.targets;
  final id = editor.selected;
  final copied = editor.clipboard > 0;

  showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (sheet) {
      Widget item(String label, IconData icon, VoidCallback? action) => ListTile(
            dense: true,
            enabled: action != null,
            leading: Icon(icon),
            title: Text(label),
            onTap: () {
              Navigator.pop(sheet);
              action!();
            },
          );
      void row(int rows) => editor.run({'cmd': 'move_row', 'id': id, 'rows': rows});
      void track(int rows) => editor.run({'cmd': 'move_track', 'id': editor.clip?.track.id, 'rows': rows});
      return SafeArea(
        child: ListView(shrinkWrap: true, children: [
          item('Salin', Icons.copy, ids.isEmpty ? null : () => editor.run({'cmd': 'copy', 'ids': ids})),
          item('Tempel di playhead', Icons.content_paste,
              copied ? () => editor.run({'cmd': 'paste', 'at': editor.playhead}) : null),
          item('Tempel gaya', Icons.format_paint, copied && ids.isNotEmpty ? () => _pasteStyle(context, editor) : null),
          item('Pilih banyak', Icons.checklist, () => editor.startMulti()),
          item('Pilih semua', Icons.select_all, () => editor.startMulti(all: true)),
          item('Naikkan baris', Icons.arrow_upward, id == null ? null : () => row(-1)),
          item('Turunkan baris', Icons.arrow_downward, id == null ? null : () => row(1)),
          item('Seluruh baris ke atas', Icons.keyboard_double_arrow_up, id == null ? null : () => track(-1)),
          item('Seluruh baris ke bawah', Icons.keyboard_double_arrow_down, id == null ? null : () => track(1)),
        ]),
      );
    },
  );
}
