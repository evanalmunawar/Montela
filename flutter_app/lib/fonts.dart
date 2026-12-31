// Katalog Google Fonts: diunduh sekali, lalu didaftarkan ke engine.
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';

import 'core.dart';

class FontEntry {
  FontEntry(List<String> fields)
      : name = fields[0],
        dir = fields[1],
        regular = fields[2],
        bold = fields[3];

  final String name;
  final String dir;
  final String regular;
  final String bold;

  String get folder => name.replaceAll(RegExp('[^A-Za-z0-9]'), '_');
}

/// Nama folder font yang sudah ada -> nama keluarga di engine.
Map<String, String> _families = {};

Future<Directory> _root() async => Directory('${(await getApplicationSupportDirectory()).path}/fonts');

/// Daftarkan semua font yang sudah diunduh.
Future<void> registerFonts(Core core) async {
  final reply = core.call({'cmd': 'fonts', 'dir': (await _root()).path});
  _families = {for (final e in (reply['fonts'] as Map).entries) e.key as String: e.value as String};
}

Future<void> _download(Core core, FontEntry entry) async {
  final folder = Directory('${(await _root()).path}/${entry.folder}');
  await folder.create(recursive: true);
  final client = HttpClient()..connectionTimeout = const Duration(seconds: 15);
  try {
    for (final (local, remote) in [('regular.ttf', entry.regular), ('bold.ttf', entry.bold)]) {
      if (remote.isEmpty) continue;
      final url = 'https://raw.githubusercontent.com/google/fonts/main/${entry.dir}/${Uri.encodeComponent(remote)}';
      final response = await (await client.getUrl(Uri.parse(url))).close();
      if (response.statusCode != 200) throw HttpException('HTTP ${response.statusCode}');
      await response.pipe(File('${folder.path}/$local').openWrite());
    }
  } catch (_) {
    // Jangan tinggalkan font setengah jadi.
    await folder.delete(recursive: true);
    rethrow;
  } finally {
    client.close();
  }
  await registerFonts(core);
}

/// Mengembalikan nama keluarga; string kosong = font bawaan; null = batal.
Future<String?> pickFont(BuildContext context, Core core) async {
  final lines = (await rootBundle.loadString('assets/fonts.txt')).split('\n');
  final catalog = [
    for (final line in lines)
      if (line.trim().split('|').length == 4) FontEntry(line.trim().split('|'))
  ];
  if (!context.mounted) return null;
  return showDialog<String>(context: context, builder: (_) => _FontDialog(core, catalog));
}

class _FontDialog extends StatefulWidget {
  const _FontDialog(this.core, this.catalog);

  final Core core;
  final List<FontEntry> catalog;

  @override
  State<_FontDialog> createState() => _FontDialogState();
}

class _FontDialogState extends State<_FontDialog> {
  String _query = '';
  String? _loading;
  String? _error;

  Future<void> _pick(FontEntry entry) async {
    if (_loading != null) return;
    var family = _families[entry.folder];
    if (family == null) {
      setState(() {
        _loading = entry.name;
        _error = null;
      });
      try {
        await _download(widget.core, entry);
        family = _families[entry.folder];
      } catch (error) {
        _error = 'Gagal mengunduh: $error';
      }
      if (!mounted) return;
      setState(() => _loading = null);
    }
    if (family != null && mounted) Navigator.pop(context, family);
  }

  @override
  Widget build(BuildContext context) {
    final found = widget.catalog.where((f) => f.name.toLowerCase().contains(_query.toLowerCase())).toList();
    return AlertDialog(
      title: const Text('Pilih font'),
      content: SizedBox(
        width: 360,
        height: 420,
        child: Column(children: [
          TextField(
            decoration: const InputDecoration(labelText: 'Cari'),
            onChanged: (value) => setState(() => _query = value),
          ),
          if (_error != null) Text(_error!, style: TextStyle(color: Theme.of(context).colorScheme.error)),
          ListTile(title: const Text('Bawaan (Inter)'), onTap: () => Navigator.pop(context, '')),
          Expanded(
            child: ListView.builder(
              itemCount: found.length,
              itemBuilder: (_, i) {
                final entry = found[i];
                return ListTile(
                  title: Text(entry.name),
                  trailing: Text(_loading == entry.name
                      ? 'Mengunduh…'
                      : _families.containsKey(entry.folder)
                          ? 'Tersimpan'
                          : 'Unduh'),
                  onTap: () => _pick(entry),
                );
              },
            ),
          ),
        ]),
      ),
      actions: [TextButton(onPressed: () => Navigator.pop(context), child: const Text('Tutup'))],
    );
  }
}
