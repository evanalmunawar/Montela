// Gambar layar editor sungguhan (engine Rust asli) untuk diperiksa sebelum rilis.
// Dijalankan oleh .github/workflows/ui-screenshot.yml; hasil di `shots/`.
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:montela_studio/core.dart';
import 'package:montela_studio/dock.dart';
import 'package:montela_studio/editor_page.dart';

Future<void> _font(String family, String file) async {
  final root = Platform.environment['FLUTTER_ROOT']!;
  final bytes = File('$root/bin/cache/artifacts/material_fonts/$file').readAsBytesSync();
  await (FontLoader(family)..addFont(Future.value(ByteData.view(bytes.buffer)))).load();
}

Json _key(double at, double value) => {'at': (at * 1e6).round(), 'value': value, 'curve': 'LINEAR'};

typedef Json = Map<String, dynamic>;

/// File WAV mono berisi nada, sebagai bahan mixer.
String _wav(String folder, int seconds) {
  const rate = 48000;
  final length = rate * seconds * 2;
  final data = ByteData(44 + length);
  void text(int at, String value) {
    for (var i = 0; i < value.length; i++) {
      data.setUint8(at + i, value.codeUnitAt(i));
    }
  }

  text(0, 'RIFF');
  data.setUint32(4, 36 + length, Endian.little);
  text(8, 'WAVEfmt ');
  data.setUint32(16, 16, Endian.little);
  data.setUint16(20, 1, Endian.little);
  data.setUint16(22, 1, Endian.little);
  data.setUint32(24, rate, Endian.little);
  data.setUint32(28, rate * 2, Endian.little);
  data.setUint16(32, 2, Endian.little);
  data.setUint16(34, 16, Endian.little);
  text(36, 'data');
  data.setUint32(40, length, Endian.little);
  for (var i = 0; i < rate * seconds; i++) {
    data.setInt16(44 + i * 2, (i % 100 < 50 ? 3000 : -3000), Endian.little);
  }
  final path = '$folder/musik.wav';
  File(path).writeAsBytesSync(data.buffer.asUint8List());
  return path;
}

void main() {
  testWidgets('layar grading', (tester) async {
    await tester.runAsync(() async {
      await _font('Roboto', 'Roboto-Regular.ttf');
      await _font('MaterialIcons', 'MaterialIcons-Regular.otf');
    });
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 3;

    final core = Core();
    final root = Directory.systemTemp.createTempSync('shots').path;
    core.call({'cmd': 'create', 'root': root, 'name': 'Contoh', 'width': 1080, 'height': 1080});
    final added = core.call({
      'cmd': 'add_layer',
      'at': 0,
      'data': {
        'shape': {'path': 'M 0 0 L 100 0 L 100 100 L 0 100 Z', 'size': 0.7, 'stretch': 1.0, 'fill': [220, 120, 60, 255]},
      },
    });
    final clip = added['selected'] as String;
    Json node(String id, String kind, String from, Json params) =>
        {'id': id, 'kind': kind, 'x': 12.0 + 84 * int.parse(id.substring(1)), 'y': 40.0, 'inputs': [from], 'mode': 'Normal', 'p': params, 'curves': {}};
    core.call({
      'cmd': 'patch',
      'ids': [clip],
      'set': {
        'ui_grade': {
          'output': 'n2',
          'nodes': [
            node('n1', 'correct', 'input', {
              'saturation': {'value': 0.0, 'keys': [_key(0.6, 0), _key(2.4, -0.6)]},
            }),
            node('n2', 'curves', 'n1', {
              'amount': {'value': 1.0, 'keys': [_key(1.5, 1), _key(2.4, 0.3)]},
            }),
          ],
        },
      },
    });

    // Klip kedua dan satu node koreksi global yang tersambung ke keduanya.
    final second = core.call({
      'cmd': 'add_layer',
      'at': 2000000,
      'data': {
        'shape': {'path': 'M 50 0 L 100 100 L 0 100 Z', 'size': 0.6, 'stretch': 1.0, 'fill': [70, 150, 230, 255]},
      },
    })['selected'] as String;
    core.call({
      'cmd': 'graph',
      'graph': {
        'nodes': [
          {
            'id': 'g1',
            'kind': 'correct',
            'p': {
              'temperature': {'value': 0.8, 'keys': []},
              'saturation': {'value': -0.4, 'keys': [_key(1.0, -0.4), _key(4.0, 0.5)]},
            },
            'curves': {},
          },
        ],
      },
    });
    for (final (id, from, full) in [(clip, 0.6, 2.6), (second, 1.4, 3.6)]) {
      core.call({
        'cmd': 'patch',
        'ids': [id],
        'set': {
          'ui_links': [
            {'node': 'g1', 'from': (from * 1e6).round(), 'full': (full * 1e6).round()},
          ],
        },
      });
    }

    // Satu baris audio dengan penanda volume.
    var mixed = core.call({'cmd': 'import', 'path': _wav(root, 4), 'name': 'musik.wav', 'at': 0});
    final audioRow = (mixed['state']['tracks'] as List).cast<Json>().firstWhere((t) => t['kind'] == 'Audio')['id'] as String;
    mixed = core.call({
      'cmd': 'mix',
      'track': audioRow,
      'set': {
        'gain': {'value': 1.0, 'keys': [_key(1.0, 1.0), _key(3.5, 0.4)]},
      },
    });

    final screen = GlobalKey();
    await tester.pumpWidget(RepaintBoundary(
      key: screen,
      child: MaterialApp(
        debugShowCheckedModeBanner: false,
        theme: ThemeData(
          fontFamily: 'Roboto',
          colorScheme: ColorScheme.fromSeed(seedColor: const Color(0xFF7C5CFF), brightness: Brightness.dark),
        ),
        home: EditorPage(core: core, opened: mixed),
      ),
    ));

    // Render preview berjalan di isolate: beri waktu sungguhan di sela frame.
    Future<void> settle() async {
      for (var i = 0; i < 8; i++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 150)));
        await tester.pump(const Duration(milliseconds: 150));
      }
    }

    Future<void> shoot(String name) async {
      await settle();
      await tester.runAsync(() async {
        final boundary = screen.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final image = await boundary.toImage(pixelRatio: 2);
        final png = await image.toByteData(format: ui.ImageByteFormat.png);
        Directory('shots').createSync();
        File('shots/$name.png').writeAsBytesSync(png!.buffer.asUint8List());
      });
    }

    await settle();
    await tester.tap(find.byKey(ValueKey(clip)));
    await tester.pump();
    await tester.scrollUntilVisible(
      find.byIcon(Icons.tonality),
      120,
      scrollable: find.descendant(of: find.byType(ToolStrip), matching: find.byType(Scrollable)),
    );
    await tester.ensureVisible(find.byIcon(Icons.tonality));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.tap(find.byIcon(Icons.tonality));
    await shoot('1-roda');
    for (final (tip, name) in const [('Kurva', '2-kurva'), ('Pengaturan', '3-pengaturan'), ('Node', '4-node')]) {
      await tester.tap(find.byTooltip(tip));
      await shoot(name);
    }
    // Kanvas node global: tutup panel, lalu tombol +node di preview.
    await tester.tap(find.byTooltip('Tutup'));
    await tester.pump(const Duration(milliseconds: 300));
    await shoot('5-tombol-node');
    await tester.tap(find.byTooltip('Node'));
    await shoot('6-kanvas-node');
    await tester.tap(find.byKey(const ValueKey('node-g1')));
    await shoot('7-koreksi-global');
    await tester.tap(find.byTooltip('Tutup'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.tap(find.byKey(ValueKey('video-$second')));
    await shoot('8-edit-video-sendiri');
    // Tombol kembali HP mundur bertingkat, tidak keluar dari editor.
    Future<void> back() async {
      // ignore: invalid_use_of_visible_for_testing_member, invalid_use_of_protected_member
      await tester.binding.handlePopRoute();
      await settle();
    }

    final videoBox = find.byKey(ValueKey('video-$second'));
    final nodeBox = find.byKey(const ValueKey('node-g1'));
    await back(); // edit video -> kanvas
    expect(nodeBox, findsOneWidget);

    // Gerakan di kanvas: geser titik, lepas sambungan, tarik garis baru.
    Json clipState(String id) {
      final tracks = (core.call({'cmd': 'solo'})['state'] as Json)['tracks'] as List;
      return [for (final t in tracks) ...(t as Json)['clips'] as List].cast<Json>().firstWhere((c) => c['id'] == id);
    }

    List<dynamic> links() => (clipState(second)['data'] as Json)['ui_links'] as List? ?? const [];
    Offset dot(int time) {
      final a = tester.getRect(videoBox).centerRight, b = tester.getRect(nodeBox).centerLeft;
      final bend = Offset(((b.dx - a.dx).abs() / 2).clamp(40.0, 4000.0), 0);
      final t = 0.14 + 0.68 * time / (clipState(second)['duration'] as int);
      final u = 1 - t;
      return a * (u * u * u) + (a + bend) * (3 * u * u * t) + (b - bend) * (3 * u * t * t) + b * (t * t * t);
    }

    final from = (links().single as Json)['from'] as int;
    await tester.dragFrom(dot(from), dot(0) - dot(from));
    await settle();
    expect((links().single as Json)['from'] as int, lessThan(150000), reason: 'titik pertama tergeser ke awal');

    await tester.longPressAt(dot((links().single as Json)['full'] as int));
    await settle();
    expect(links(), isEmpty, reason: 'tahan titik melepas sambungan');

    final port = tester.getRect(videoBox).centerRight;
    await tester.dragFrom(port, tester.getCenter(nodeBox) - port);
    await settle();
    expect(links(), hasLength(1), reason: 'tarik dari video ke node menyambung');

    await back(); // kanvas -> editor utama
    expect(nodeBox, findsNothing);
    expect(find.byTooltip('Node'), findsOneWidget);
    await tester.tap(find.byTooltip('Node'));
    await settle();
    await tester.tap(nodeBox);
    await settle();
    await back(); // editor node -> kanvas
    expect(nodeBox, findsOneWidget);
    await back();
    expect(find.byType(EditorPage), findsOneWidget);
    // Mixer: geser fader, bisukan, lalu tombol kembali menutupnya.
    Json row() => ((core.call({'cmd': 'solo'})['state'] as Json)['tracks'] as List)
        .cast<Json>()
        .firstWhere((t) => t['id'] == audioRow);

    await settle();
    await tester.tap(find.byTooltip('Mixer'));
    await shoot('9-mixer');
    final strip = find.byKey(ValueKey('strip-$audioRow'));
    await tester.drag(find.descendant(of: strip, matching: find.byType(Slider)), const Offset(0, 60));
    await settle();
    final gain = (row()['mix'] as Json)['gain'] as Json;
    expect(gain['keys'], hasLength(3), reason: 'fader menulis penanda di playhead');
    await tester.tap(find.descendant(of: strip, matching: find.byTooltip('Bisukan')));
    await settle();
    expect(row()['muted'], true);
    await shoot('10-mixer-fader');
    await tester.tap(find.byTooltip('Nada'));
    await shoot('11-mixer-nada');
    await tester.tap(find.byTooltip('Bersihkan'));
    await shoot('12-mixer-bersih');
    // Meter selagi diputar (mesin CI tanpa speaker, level tetap dihitung).
    await tester.tap(find.byTooltip('Fader'));
    await tester.pump();
    await tester.tap(find.descendant(of: strip, matching: find.byTooltip('Bisukan')));
    await settle();
    await tester.tap(find.byTooltip('Putar'));
    await shoot('13-mixer-meter');
    expect(core.levels(500000)['master'], greaterThan(0), reason: 'level master terbaca');
    await tester.tap(find.byTooltip('Putar'));
    await settle();
    await back();
    expect(find.byTooltip('Mixer'), findsOneWidget);
    // Lepas halaman supaya ticker pemutar ikut dibuang.
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
