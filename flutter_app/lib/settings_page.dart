import 'package:flutter/material.dart';

import 'settings.dart';
import 'widgets.dart';

class SettingsPage extends StatefulWidget {
  const SettingsPage({super.key});

  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState extends State<SettingsPage> {
  final _settings = Settings.instance;

  void _set(VoidCallback change) {
    setState(change);
    _settings.save();
  }

  Widget _duration(String label, int value, ValueChanged<int> onChanged) => ListTile(
        title: Text(label),
        subtitle: Choices<int>(const {1: '1 dtk', 3: '3 dtk', 5: '5 dtk', 10: '10 dtk'}, value,
            (v) => _set(() => onChanged(v))),
      );

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('Pengaturan')),
      body: ListView(children: [
        SwitchListTile(
          title: const Text('Preview ringan'),
          subtitle: const Text('Preview 360p untuk perangkat pelan. Hasil ekspor tidak berubah.'),
          value: _settings.lightPreview,
          onChanged: (v) => _set(() => _settings.lightPreview = v),
        ),
        _duration('Durasi gambar', _settings.imageSeconds, (v) => _settings.imageSeconds = v),
        _duration('Durasi teks', _settings.textSeconds, (v) => _settings.textSeconds = v),
        const AboutListTile(applicationName: 'Montela', icon: Icon(Icons.info_outline)),
      ]),
    );
  }
}
