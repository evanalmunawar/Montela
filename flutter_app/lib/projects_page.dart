import 'package:flutter/material.dart';
import 'package:path_provider/path_provider.dart';

import 'core.dart';
import 'editor_page.dart';
import 'fonts.dart';
import 'settings.dart';
import 'settings_page.dart';
import 'widgets.dart';

const _ratios = {'16:9': (16, 9), '9:16': (9, 16), '4:5': (4, 5), '1:1': (1, 1), '4:3': (4, 3)};
const _resolutions = {720: '720p', 1080: '1080p', 1440: '1440p', 2160: '4K'};
const _backgrounds = {'Empty': 'Kosong', 'Black': 'Hitam', 'White': 'Putih', 'Blue': 'Biru', 'Green': 'Hijau'};

typedef _NewProject = ({String name, int width, int height});

/// Ukuran dari rasio dan sisi pendek; encoder butuh angka genap.
(int, int) _size(String ratio, int side) {
  final (w, h) = _ratios[ratio] ?? (9, 16);
  int even(double v) => (v / 2).round() * 2;
  return w < h ? (side, even(side * h / w)) : (even(side * w / h), side);
}

class ProjectInfo {
  ProjectInfo(Map<String, dynamic> json)
      : id = json['id'] as String,
        name = json['name'] as String,
        width = json['width'] as int,
        height = json['height'] as int,
        updated = DateTime.fromMillisecondsSinceEpoch(json['updatedAt'] as int);

  final String id;
  final String name;
  final int width;
  final int height;
  final DateTime updated;

  String get details {
    String two(int v) => v.toString().padLeft(2, '0');
    return '$width×$height · ${two(updated.day)}/${two(updated.month)}/${updated.year} ${two(updated.hour)}:${two(updated.minute)}';
  }
}

class ProjectsPage extends StatefulWidget {
  const ProjectsPage({super.key});

  @override
  State<ProjectsPage> createState() => _ProjectsPageState();
}

class _ProjectsPageState extends State<ProjectsPage> {
  Core? _core;
  String _root = '';
  List<ProjectInfo>? _projects;
  String? _fatal;

  @override
  void initState() {
    super.initState();
    _start();
  }

  Future<void> _start() async {
    try {
      final support = await getApplicationSupportDirectory();
      _root = '${support.path}/projects';
      await Settings.instance.load();
      _core = Core();
      await registerFonts(_core!);
      _run({'cmd': 'list', 'root': _root});
    } catch (error) {
      if (mounted) setState(() => _fatal = '$error');
    }
  }

  /// Jalankan perintah daftar proyek dan tampilkan hasilnya.
  void _run(Map<String, Object?> command) {
    if (!mounted) return;
    final reply = _core!.call(command);
    setState(() {
      _projects = [for (final p in reply['projects'] as List) ProjectInfo(p as Map<String, dynamic>)];
    });
  }

  void _guard(void Function() action) {
    try {
      action();
    } catch (error) {
      if (mounted) ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('$error')));
    }
  }

  Future<void> _edit(Map<String, Object?> command, {String? background}) async {
    Map<String, dynamic>? opened;
    _guard(() {
      opened = _core!.call(command);
      if (background != null && background != 'Empty') {
        opened = _core!.call({'cmd': 'background', 'value': background});
      }
    });
    if (opened == null) return;
    await Navigator.of(context).push(
      MaterialPageRoute<void>(builder: (_) => EditorPage(core: _core!, opened: opened!)),
    );
    _guard(() => _run({'cmd': 'list', 'root': _root}));
  }

  Future<void> _create() async {
    final result = await showDialog<_NewProject>(context: context, builder: (_) => const _NewDialog());
    if (result == null || !mounted) return;
    await _edit(
      {'cmd': 'create', 'root': _root, 'name': result.name, 'width': result.width, 'height': result.height},
      background: Settings.instance.background,
    );
  }

  Future<void> _rename(ProjectInfo project) async {
    final name = await askText(context, 'Ganti nama', project.name);
    if (name == null || !mounted) return;
    _guard(() => _run({'cmd': 'rename', 'root': _root, 'id': project.id, 'name': name}));
  }

  Future<void> _remove(ProjectInfo project) async {
    final sure = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Hapus proyek?'),
        content: Text('"${project.name}" dan medianya di aplikasi akan dihapus permanen.'),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Batal')),
          FilledButton(onPressed: () => Navigator.pop(context, true), child: const Text('Hapus')),
        ],
      ),
    );
    if (sure != true || !mounted) return;
    _guard(() => _run({'cmd': 'remove', 'root': _root, 'id': project.id}));
  }

  @override
  Widget build(BuildContext context) {
    final projects = _projects;
    return Scaffold(
      appBar: AppBar(title: const Text('Montela'), actions: [
        IconButton(
          tooltip: 'Pengaturan',
          icon: const Icon(Icons.settings),
          onPressed: () => Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => const SettingsPage())),
        ),
      ]),
      floatingActionButton: projects == null
          ? null
          : FloatingActionButton.extended(onPressed: _create, icon: const Icon(Icons.add), label: const Text('Proyek baru')),
      body: projects == null
          ? Center(child: _fatal == null ? const CircularProgressIndicator() : Text(_fatal!, textAlign: TextAlign.center))
          : projects.isEmpty
              ? const Center(child: Text('Belum ada proyek'))
              : ListView(
                  padding: const EdgeInsets.only(bottom: 88),
                  children: [
                    for (final project in projects)
                      ListTile(
                        leading: const Icon(Icons.movie),
                        title: Text(project.name),
                        subtitle: Text(project.details),
                        onTap: () => _edit({'cmd': 'open', 'dir': '$_root/${project.id}'}),
                        trailing: PopupMenuButton<String>(
                          onSelected: (choice) => choice == 'nama' ? _rename(project) : _remove(project),
                          itemBuilder: (_) => const [
                            PopupMenuItem(value: 'nama', child: Text('Ganti nama')),
                            PopupMenuItem(value: 'hapus', child: Text('Hapus')),
                          ],
                        ),
                      ),
                  ],
                ),
    );
  }
}

class _NewDialog extends StatefulWidget {
  const _NewDialog();

  @override
  State<_NewDialog> createState() => _NewDialogState();
}

class _NewDialogState extends State<_NewDialog> {
  final _settings = Settings.instance;
  final _name = TextEditingController(text: 'Proyek baru');
  final _width = TextEditingController(text: '1080');
  final _height = TextEditingController(text: '1920');

  @override
  void dispose() {
    _name.dispose();
    _width.dispose();
    _height.dispose();
    super.dispose();
  }

  void _done() {
    final name = _name.text.trim();
    if (name.isEmpty) return;
    // Batas aman supaya preview dan encoder tetap jalan.
    int side(TextEditingController field) => (int.tryParse(field.text) ?? 1080).clamp(64, 4096) ~/ 2 * 2;
    final (width, height) = _settings.ratio == 'custom'
        ? (side(_width), side(_height))
        : _size(_settings.ratio, _settings.resolution);
    _settings.save();
    Navigator.pop<_NewProject>(context, (name: name, width: width, height: height));
  }

  Widget _number(TextEditingController field, String label) => Expanded(
        child: TextField(
          controller: field,
          keyboardType: TextInputType.number,
          decoration: InputDecoration(labelText: label),
        ),
      );

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Proyek baru'),
      content: SizedBox(
        width: 380,
        child: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            TextField(
              controller: _name,
              autofocus: true,
              decoration: const InputDecoration(labelText: 'Nama'),
              onSubmitted: (_) => _done(),
            ),
            const SizedBox(height: 12),
            Choices<String>({for (final r in _ratios.keys) r: r, 'custom': 'Custom'}, _settings.ratio,
                (v) => setState(() => _settings.ratio = v),
                title: 'Rasio'),
            if (_settings.ratio == 'custom')
              Row(children: [_number(_width, 'Lebar'), const SizedBox(width: 12), _number(_height, 'Tinggi')])
            else
              Choices<int>(_resolutions, _settings.resolution, (v) => setState(() => _settings.resolution = v),
                  title: 'Resolusi'),
            Choices<String>(_backgrounds, _settings.background, (v) => setState(() => _settings.background = v),
                title: 'Latar'),
          ]),
        ),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: const Text('Batal')),
        FilledButton(onPressed: _done, child: const Text('Buat')),
      ],
    );
  }
}
