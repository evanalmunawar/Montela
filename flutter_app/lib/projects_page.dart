import 'package:flutter/material.dart';
import 'package:path_provider/path_provider.dart';

import 'core.dart';
import 'editor_page.dart';

const _ratios = {'9:16': (1080, 1920), '16:9': (1920, 1080), '1:1': (1080, 1080)};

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
      _core = Core();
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

  Future<void> _edit(Map<String, Object?> command) async {
    Map<String, dynamic>? opened;
    _guard(() => opened = _core!.call(command));
    if (opened == null) return;
    await Navigator.of(context).push(
      MaterialPageRoute<void>(builder: (_) => EditorPage(core: _core!, opened: opened!)),
    );
    _guard(() => _run({'cmd': 'list', 'root': _root}));
  }

  Future<void> _create() async {
    final result = await showDialog<(String, String)>(
      context: context,
      builder: (_) => const _NameDialog(title: 'Proyek baru', initial: 'Proyek baru', chooseRatio: true),
    );
    if (result == null || !mounted) return;
    final (name, ratio) = result;
    final (width, height) = _ratios[ratio]!;
    await _edit({'cmd': 'create', 'root': _root, 'name': name, 'width': width, 'height': height});
  }

  Future<void> _rename(ProjectInfo project) async {
    final result = await showDialog<(String, String)>(
      context: context,
      builder: (_) => _NameDialog(title: 'Ganti nama', initial: project.name),
    );
    if (result == null || !mounted) return;
    _guard(() => _run({'cmd': 'rename', 'root': _root, 'id': project.id, 'name': result.$1}));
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
      appBar: AppBar(title: const Text('Montela')),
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

/// Mengembalikan (nama, rasio).
class _NameDialog extends StatefulWidget {
  const _NameDialog({required this.title, required this.initial, this.chooseRatio = false});

  final String title;
  final String initial;
  final bool chooseRatio;

  @override
  State<_NameDialog> createState() => _NameDialogState();
}

class _NameDialogState extends State<_NameDialog> {
  late final TextEditingController _name = TextEditingController(text: widget.initial);
  String _ratio = _ratios.keys.first;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _done() {
    final name = _name.text.trim();
    if (name.isNotEmpty) Navigator.pop(context, (name, _ratio));
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: Text(widget.title),
      content: Column(mainAxisSize: MainAxisSize.min, children: [
        TextField(
          controller: _name,
          autofocus: true,
          decoration: const InputDecoration(labelText: 'Nama'),
          onSubmitted: (_) => _done(),
        ),
        if (widget.chooseRatio)
          Padding(
            padding: const EdgeInsets.only(top: 16),
            child: SegmentedButton<String>(
              segments: [for (final ratio in _ratios.keys) ButtonSegment(value: ratio, label: Text(ratio))],
              selected: {_ratio},
              onSelectionChanged: (value) => setState(() => _ratio = value.first),
            ),
          ),
      ]),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: const Text('Batal')),
        FilledButton(onPressed: _done, child: const Text('Simpan')),
      ],
    );
  }
}
