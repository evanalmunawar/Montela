import 'dart:async';
import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';

import 'core.dart';

const _gallery = MethodChannel('montela/gallery');

typedef _Settings = ({int side, int fps, String folder});

/// Tempat menyimpan pilihan folder ekspor (desktop).
Future<File> _folderFile() async => File('${(await getApplicationSupportDirectory()).path}/export_dir.txt');

/// Folder pilihan pengguna, atau `Videos/Montela`.
Future<String> _exportFolder(Core core) async {
  final saved = await _folderFile();
  if (await saved.exists()) {
    final folder = (await saved.readAsString()).trim();
    if (folder.isNotEmpty) return folder;
  }
  final videos = core.call({'cmd': 'videos_dir'})['path'] as String;
  return '$videos${Platform.pathSeparator}Montela';
}

/// Tanya pengaturan, ekspor dengan progress, lalu laporkan hasilnya.
Future<void> exportProject(BuildContext context, Core core, String name) async {
  final messenger = ScaffoldMessenger.of(context);
  void say(String text) => messenger.showSnackBar(SnackBar(content: Text(text), duration: const Duration(seconds: 8)));
  try {
    // Android: ekspor ke cache dulu, lalu dipindah ke galeri.
    final initial = Platform.isAndroid ? (await getTemporaryDirectory()).path : await _exportFolder(core);
    if (!context.mounted) return;
    final settings = await showDialog<_Settings>(context: context, builder: (_) => _SettingsDialog(folder: initial));
    if (settings == null || !context.mounted) return;

    final reply = await showDialog<Map<String, dynamic>>(
      context: context,
      barrierDismissible: false,
      builder: (_) => _ProgressDialog(
        core: core,
        request: {'dir': settings.folder, 'name': name, 'short_side': settings.side, 'fps': settings.fps},
      ),
    );
    if (reply == null) return;
    if (reply['error'] != null) return say('${reply['error']}');
    if (reply['cancelled'] == true) return say('Ekspor dibatalkan');
    var saved = reply['path'] as String;
    if (Platform.isAndroid) saved = await _gallery.invokeMethod<String>('save', {'path': saved}) ?? saved;
    say('Tersimpan di $saved');
  } catch (error) {
    say('Ekspor gagal: $error');
  }
}

class _SettingsDialog extends StatefulWidget {
  const _SettingsDialog({required this.folder});

  final String folder;

  @override
  State<_SettingsDialog> createState() => _SettingsDialogState();
}

class _SettingsDialogState extends State<_SettingsDialog> {
  int _side = 1080;
  int _fps = 30;
  late String _folder = widget.folder;

  Future<void> _pickFolder() async {
    final picked = await getDirectoryPath();
    if (picked == null || !mounted) return;
    await (await _folderFile()).writeAsString(picked);
    if (mounted) setState(() => _folder = picked);
  }

  Widget _choice(String label, List<int> values, int current, String suffix, ValueChanged<int> onChanged) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text(label),
        const SizedBox(height: 6),
        SegmentedButton<int>(
          segments: [for (final v in values) ButtonSegment(value: v, label: Text('$v$suffix'))],
          selected: {current},
          onSelectionChanged: (s) => setState(() => onChanged(s.first)),
        ),
      ]),
    );
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Ekspor video'),
      content: SingleChildScrollView(
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          _choice('Resolusi', const [720, 1080], _side, 'p', (v) => _side = v),
          _choice('Frame per detik', const [24, 30, 60], _fps, '', (v) => _fps = v),
          if (Platform.isAndroid)
            const Text('Disimpan ke galeri, folder Movies/Montela')
          else ...[
            Text('Folder: $_folder'),
            TextButton(onPressed: _pickFolder, child: const Text('Ganti folder')),
          ],
        ]),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: const Text('Batal')),
        FilledButton(
          onPressed: () => Navigator.pop<_Settings>(context, (side: _side, fps: _fps, folder: _folder)),
          child: const Text('Ekspor'),
        ),
      ],
    );
  }
}

/// Menjalankan ekspor dan menutup diri dengan balasannya.
class _ProgressDialog extends StatefulWidget {
  const _ProgressDialog({required this.core, required this.request});

  final Core core;
  final Map<String, Object?> request;

  @override
  State<_ProgressDialog> createState() => _ProgressDialogState();
}

class _ProgressDialogState extends State<_ProgressDialog> {
  late final Timer _timer;
  int _progress = 0;
  bool _cancelling = false;

  @override
  void initState() {
    super.initState();
    _timer = Timer.periodic(const Duration(milliseconds: 250), (_) {
      setState(() => _progress = widget.core.exportProgress());
    });
    _start();
  }

  Future<void> _start() async {
    Map<String, dynamic> reply;
    try {
      reply = await widget.core.export(widget.request);
    } catch (error) {
      reply = {'error': '$error'};
    }
    if (mounted) Navigator.pop(context, reply);
  }

  @override
  void dispose() {
    _timer.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return PopScope(
      // Tombol kembali tidak boleh menutup dialog selagi ekspor jalan.
      canPop: false,
      child: AlertDialog(
        title: Text(_cancelling ? 'Membatalkan…' : 'Mengekspor ${_progress ~/ 10}%'),
        content: Column(mainAxisSize: MainAxisSize.min, children: [
          LinearProgressIndicator(value: _progress / 1000),
          const SizedBox(height: 12),
          const Text('Jangan tutup aplikasi sampai selesai.'),
        ]),
        actions: [
          TextButton(
            onPressed: _cancelling
                ? null
                : () {
                    widget.core.cancelExport();
                    setState(() => _cancelling = true);
                  },
            child: const Text('Batal'),
          ),
        ],
      ),
    );
  }
}
