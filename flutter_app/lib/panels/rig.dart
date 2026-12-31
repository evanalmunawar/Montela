// Induk (null object) dan kamera.
import 'package:flutter/material.dart';

import '../controller.dart';
import '../project.dart';
import '../widgets.dart';

/// Pilih null yang diikuti klip terpilih.
class ParentPanel extends StatelessWidget {
  const ParentPanel(this.editor, {super.key});

  final EditorController editor;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: editor,
        builder: (context, _) {
          final ids = editor.targets;
          final chosen = [for (final id in ids) editor.project.find(id)].nonNulls.toList();
          if (chosen.isEmpty) return const SizedBox.shrink();
          final all = editor.project.clips.toList();
          final nulls = all.where((c) => c.kind == 'null').toList();
          final parents = {for (final c in chosen) c.data['parent'] as String?};
          final current = parents.length == 1 ? parents.first ?? '' : null;
          final fixed = chosen.every((c) => c.data['ignore_camera'] == true);
          return ListView(padding: const EdgeInsets.all(12), children: [
            Choices<String?>(
              {
                '': 'Tidak ada',
                for (final c in nulls)
                  if (!ids.contains(c.id)) c.id: c.label,
              },
              current,
              (value) => editor.run({
                'cmd': 'parent',
                'ids': ids,
                'parent': value == '' ? null : value,
                'at': editor.playhead,
              }),
              title: 'Ikuti',
            ),
            if (nulls.isEmpty) const Text('Belum ada null. Tambahkan lewat menu saat tidak ada klip dipilih.'),
            if (all.any((c) => c.kind == 'camera') && chosen.every((c) => c.kind != 'camera'))
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: const Text('Abaikan kamera'),
                subtitle: const Text('Tetap di layar, misalnya judul atau watermark'),
                value: fixed,
                onChanged: (on) => editor.patch({'ignore_camera': on ? true : null}, ids: ids),
              ),
          ]);
        },
      );
}
