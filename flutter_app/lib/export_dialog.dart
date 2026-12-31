import 'dart:async';
import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';

import 'core.dart';
import 'project.dart';
import 'widgets.dart';

const _gallery = MethodChannel('montela/gallery');

typedef _Settings = ({Map<String, Object?> request, String folder});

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
Future<void> exportProject(BuildContext context, Core core, ProjectView project) async {
  final messenger = ScaffoldMessenger.of(context);
  void say(String text) => messenger.showSnackBar(SnackBar(content: Text(text), duration: const Duration(seconds: 8)));
  try {
    // Android: ekspor ke cache dulu, lalu dipindah ke galeri.
    final initial = Platform.isAndroid ? (await getTemporaryDirectory()).path : await _exportFolder(core);
    if (!context.mounted) return;
    final settings =
        await showDialog<_Settings>(context: context, builder: (_) => _SettingsDialog(initial, project));
    if (settings == null || !context.mounted) return;

    final reply = await showDialog<Map<String, dynamic>>(
      context: context,
      barrierDismissible: false,
      builder: (_) => _ProgressDialog(
        core: core,
        request: {'dir': settings.folder, 'name': project.name, ...settings.request},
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
  const _SettingsDialog(this.folder, this.project);

  final String folder;
  final ProjectView project;

  @override
  State<_SettingsDialog> createState() => _SettingsDialogState();
}

class _SettingsDialogState extends State<_SettingsDialog> {
  String _kind = 'video';
  late int _side = widget.project.shortSide >= 1080 ? 1080 : 720;
  int _fps = 30;
  int _kbps = 192;
  bool _png = false;

  /// Rentang gambar ZIP dalam detik.
  late RangeValues _range = RangeValues(0, _length);
  late String _folder = widget.folder;

  double get _length => widget.project.duration / 1000000;

  Future<void> _pickFolder() async {
    final picked = await getDirectoryPath();
    if (picked == null || !mounted) return;
    await (await _folderFile()).writeAsString(picked);
    if (mounted) setState(() => _folder = picked);
  }

  Widget _choice<T>(String label, Map<T, String> options, T current, ValueChanged<T> onChanged) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: Choices<T>(options, current, (v) => setState(() => onChanged(v)), title: label),
    );
  }

  void _done() {
    final request = <String, Object?>{
      'kind': _kind,
      'short_side': _side,
      'fps': _fps,
      'kbps': _kbps,
      'png': _png,
      if (_kind == 'frames') 'from': (_range.start * 1000000).round(),
      if (_kind == 'frames') 'to': (_range.end * 1000000).round(),
    };
    Navigator.pop<_Settings>(context, (request: request, folder: _folder));
  }

  @override
  Widget build(BuildContext context) {
    final large = widget.project.shortSide > 1080;
    final gallery = switch (_kind) { 'audio' => 'Music', 'frames' => 'Download', _ => 'Movies' };
    return AlertDialog(
      title: const Text('Ekspor'),
      content: SizedBox(
        width: 360,
        child: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            _choice('Jenis', const {'video': 'Video', 'frames': 'Gambar ZIP', 'audio': 'Audio MP3'}, _kind,
                (v) => _kind = v),
            if (_kind != 'audio') ...[
              _choice('Resolusi', {480: '480p', 720: '720p', 1080: '1080p', if (large) 1440: '1440p', if (large) 2160: '2160p'},
                  _side, (v) => _side = v),
              _choice('FPS', const {24: '24', 30: '30', 60: '60'}, _fps, (v) => _fps = v),
            ],
            if (_kind == 'audio')
              _choice('Bitrate', const {128: '128', 192: '192', 256: '256', 320: '320 kbps'}, _kbps, (v) => _kbps = v),
            if (_kind == 'frames') ...[
              _choice('Format', const {false: 'JPG', true: 'PNG'}, _png, (v) => _png = v),
              if (_length > 0)
                RangeSlider(
                  values: _range,
                  max: _length,
                  onChanged: (v) => setState(() => _range = v),
                ),
              Text('Rentang ${seconds(_range.start)} – ${seconds(_range.end)}'),
              const SizedBox(height: 8),
            ],
            if (Platform.isAndroid)
              Text('Disimpan ke folder $gallery/Montela')
            else ...[
              Text('Folder: $_folder'),
              TextButton(onPressed: _pickFolder, child: const Text('Ganti folder')),
            ],
          ]),
        ),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: const Text('Batal')),
        FilledButton(onPressed: _done, child: const Text('Ekspor')),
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
