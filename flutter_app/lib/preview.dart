// Preview video: geser/cubit klip terpilih, pipet warna, dan lapisan gambar.
import 'dart:math';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import 'controller.dart';
import 'drawing.dart';
import 'panels/motion.dart';
import 'project.dart';

class Preview extends StatefulWidget {
  const Preview(this.editor, {super.key, this.drawing, this.onPick});

  final EditorController editor;
  final Drawing? drawing;

  /// Diisi selagi mode pipet.
  final ValueChanged<int>? onPick;

  @override
  State<Preview> createState() => _PreviewState();
}

class _PreviewState extends State<Preview> {
  Json? _start;
  Offset _focal = Offset.zero;
  int _gesture = 0;

  EditorController get _editor => widget.editor;

  ClipView? get _movable {
    final clip = _editor.clip;
    return clip != null && clip.visual && _editor.inside && !_editor.playing ? clip : null;
  }

  void _pick(Offset at, Size size) {
    final frame = _editor.frame;
    if (frame == null) return;
    final x = (at.dx / size.width * frame.width).floor().clamp(0, frame.width - 1);
    final y = (at.dy / size.height * frame.height).floor().clamp(0, frame.height - 1);
    final i = (y * frame.width + x) * 4;
    widget.onPick!(0xFF000000 | (frame.rgba[i] << 16) | (frame.rgba[i + 1] << 8) | frame.rgba[i + 2]);
  }

  /// Geser (pixel video), perbesar, dan putar dengan titik tengah tetap.
  void _transform(Json from, Offset delta, double factor, double turn, int gesture) {
    final clip = _movable;
    if (clip == null) return;
    double value(String key) => (from[key] as num).toDouble();
    final width = value('width'), height = value('height'), scale = value('scale');
    final next = max(0.02, scale * factor);
    // Geseran layar dibawa balik melewati induk/kamera yang memengaruhi klip.
    final over = from['over'] as Json?;
    double inherited(String key, double fallback) => (over?[key] as num?)?.toDouble() ?? fallback;
    Offset turned(Offset o, double degrees) {
      final a = degrees * pi / 180;
      return Offset(o.dx * cos(a) - o.dy * sin(a), o.dx * sin(a) + o.dy * cos(a));
    }

    var move = turned(delta, -inherited('rotation', 0)) / max(inherited('scale', 1), 0.001);
    var spin = turn * 180 / pi;
    // Kamera: menggeser gambar berarti kamera bergerak berlawanan arah.
    if (clip.kind == 'camera') {
      move = -turned(move, value('rotation')) / scale;
      spin = -spin;
    }
    setPose(_editor, clip, from, {
      'x': value('x') + move.dx - (next - scale) * width / 2,
      'y': value('y') + move.dy - (next - scale) * height / 2,
      'scale': next,
      'rotation': value('rotation') + spin,
    }, gesture);
  }

  @override
  Widget build(BuildContext context) {
    final project = _editor.project;
    final image = _editor.image;
    if (image == null && widget.drawing == null) {
      return const Center(child: Text('Tambahkan media, teks, atau bentuk untuk mulai'));
    }
    final pen = widget.drawing;
    if (pen != null && pen.pen) {
      // Layar hanya untuk memperbesar tampilan; titik diatur lewat touchpad.
      return InteractiveViewer(
        transformationController: pen.view,
        maxScale: 8,
        child: Center(
          child: AspectRatio(
            aspectRatio: project.width / project.height,
            child: Stack(fit: StackFit.expand, children: [
              if (image != null) RawImage(image: image, fit: BoxFit.fill),
              DrawingOverlay(pen),
            ]),
          ),
        ),
      );
    }
    return Center(
      child: AspectRatio(
        aspectRatio: project.width / project.height,
        child: LayoutBuilder(builder: (context, box) {
          final size = box.biggest;
          final toVideo = project.width / size.width;
          final picture = image == null ? const SizedBox.expand() : RawImage(image: image, fit: BoxFit.fill);
          final drawing = widget.drawing;
          if (drawing != null && !drawing.pen) {
            return Stack(fit: StackFit.expand, children: [picture, DrawingOverlay(drawing)]);
          }
          if (widget.onPick != null) {
            return GestureDetector(onTapDown: (d) => _pick(d.localPosition, size), child: picture);
          }
          return Listener(
            // Roda mouse mengubah ukuran klip terpilih.
            onPointerSignal: (event) {
              final clip = _movable;
              if (event is! PointerScrollEvent || clip == null) return;
              final pose = poseAt(_editor, clip);
              if (pose == null) return;
              _transform(pose, Offset.zero, event.scrollDelta.dy < 0 ? 1.05 : 1 / 1.05, 0, event.timeStamp.inMilliseconds ~/ 500);
            },
            child: GestureDetector(
              onScaleStart: (details) {
                final clip = _movable;
                _start = clip == null ? null : poseAt(_editor, clip);
                _focal = details.localFocalPoint;
                _gesture = DateTime.now().millisecondsSinceEpoch;
              },
              onScaleUpdate: (details) {
                final from = _start;
                if (from == null) return;
                _transform(from, (details.localFocalPoint - _focal) * toVideo, details.scale, details.rotation, _gesture);
              },
              child: picture,
            ),
          );
        }),
      ),
    );
  }
}
