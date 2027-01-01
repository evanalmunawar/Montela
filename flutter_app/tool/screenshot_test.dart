// Gambar layar editor sungguhan (engine Rust asli) untuk diperiksa sebelum rilis.
// Dijalankan oleh .github/workflows/ui-screenshot.yml; hasil di `shots/`.
import 'dart:io';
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
        {'id': id, 'kind': kind, 'x': 12.0 + 104 * int.parse(id.substring(1)), 'y': 40.0, 'inputs': [from], 'mode': 'Normal', 'p': params, 'curves': {}};
    final state = core.call({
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

    final screen = GlobalKey();
    await tester.pumpWidget(RepaintBoundary(
      key: screen,
      child: MaterialApp(
        debugShowCheckedModeBanner: false,
        theme: ThemeData(
          fontFamily: 'Roboto',
          colorScheme: ColorScheme.fromSeed(seedColor: const Color(0xFF7C5CFF), brightness: Brightness.dark),
        ),
        home: EditorPage(core: core, opened: state),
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
    // Lepas halaman supaya ticker pemutar ikut dibuang.
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
