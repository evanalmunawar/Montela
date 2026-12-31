// Pengaturan aplikasi, disimpan sebagai JSON di folder data.
import 'dart:convert';
import 'dart:io';

import 'package:path_provider/path_provider.dart';

class Settings {
  /// Preview 360p supaya ringan di HP pelan.
  bool lightPreview = false;
  int imageSeconds = 5;
  int textSeconds = 3;

  /// Pilihan terakhir di dialog proyek baru.
  String ratio = '9:16';
  int resolution = 1080;
  String background = 'Empty';

  int get previewSide => lightPreview ? 360 : 540;

  static final Settings instance = Settings();

  static Future<File> _file() async => File('${(await getApplicationSupportDirectory()).path}/settings.json');

  Future<void> load() async {
    try {
      final json = jsonDecode(await (await _file()).readAsString()) as Map<String, dynamic>;
      lightPreview = json['lightPreview'] as bool? ?? lightPreview;
      imageSeconds = json['imageSeconds'] as int? ?? imageSeconds;
      textSeconds = json['textSeconds'] as int? ?? textSeconds;
      ratio = json['ratio'] as String? ?? ratio;
      resolution = json['resolution'] as int? ?? resolution;
      background = json['background'] as String? ?? background;
    } catch (_) {
      // Belum pernah disimpan atau rusak: pakai bawaan.
    }
  }

  Future<void> save() async {
    await (await _file()).writeAsString(jsonEncode({
      'lightPreview': lightPreview,
      'imageSeconds': imageSeconds,
      'textSeconds': textSeconds,
      'ratio': ratio,
      'resolution': resolution,
      'background': background,
    }));
  }
}
