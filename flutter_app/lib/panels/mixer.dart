// Mixer audio: satu jalur per baris bersuara plus master. Fader dan pan bisa
// diberi penanda (waktu timeline); timeline penandanya selalu tampil.
import 'dart:async';
import 'dart:math';

import 'package:flutter/material.dart';

import '../controller.dart';
import '../grade_model.dart' show keyTimes;
import '../params.dart';
import '../project.dart';
import '../widgets.dart';
import 'curve.dart';
import 'grade_timeline.dart';

const _master = 'master';

/// Baris yang punya suara.
bool hasSound(TrackView track) => track.clips.any((c) => c.kind == 'audio' || c.kind == 'video');

class MixerPanel extends StatefulWidget {
  const MixerPanel(this.editor, {super.key, required this.onClose});

  final EditorController editor;
  final VoidCallback onClose;

  @override
  State<MixerPanel> createState() => _MixerPanelState();
}

class _MixerPanelState extends State<MixerPanel> {
  int _tab = 0;
  /// Kosong = jalur pertama.
  String _selected = '';
  int _gesture = 0;
  Timer? _remix;

  /// Keadaan sebelum penanda digeser.
  Json _origin = {};
  String _originRow = _master;
  int _originTime = 0;

  EditorController get _editor => widget.editor;
  int get _at => _editor.playhead;

  static int _stamp() => DateTime.now().millisecondsSinceEpoch;

  List<TrackView> get _tracks => _editor.project.tracks.where(hasSound).toList();
  TrackView? _track(String id) => _editor.project.tracks.where((t) => t.id == id).firstOrNull;
  Json _mix(String id) => (id == _master ? _editor.project.master : _track(id)?.mix) ?? <String, dynamic>{};

  Json _param(String id, String name) {
    final value = _mix(id)[name];
    return value == null ? param(name == 'gain' ? 1 : 0) : Map<String, dynamic>.from(value as Map);
  }

  double _number(String id, String name) => (_mix(id)[name] as num?)?.toDouble() ?? 0;

  List<int> _times(String id) => keyTimes([_mix(id)['gain'], _mix(id)['pan']]);

  /// Playback tetap jalan selagi diatur, lalu suaranya dicampur ulang.
  void _send(String id, Map<String, Object?> set, [int? gesture]) {
    _editor.run({'cmd': 'mix', if (id != _master) 'track': id, 'set': set, 'now': gesture}, keepPlaying: true);
    _remix?.cancel();
    _remix = Timer(const Duration(milliseconds: 300), _editor.remix);
  }

  void _write(String id, String name, double value, [int? gesture]) {
    var p = _param(id, name);
    // Kalau jalur sudah dianimasikan, parameter lain ikut diberi penanda.
    if ((p['keys'] as List).isEmpty) p = _times(id).fold(p, mark);
    _send(id, {name: setAt(p, _at, value)}, gesture);
  }

  void _keys(String id, Json Function(Json) change, [int? gesture]) =>
      _send(id, {'gain': change(_param(id, 'gain')), 'pan': change(_param(id, 'pan'))}, gesture);

  @override
  void dispose() {
    if (_remix?.isActive ?? false) {
      _remix!.cancel();
      _editor.remix();
    }
    super.dispose();
  }

  Widget _label(String id, {double size = 16}) {
    if (id == _master) return Icon(Icons.speaker, size: size);
    final tracks = _tracks;
    final index = tracks.indexWhere((t) => t.id == id);
    return Row(mainAxisSize: MainAxisSize.min, children: [
      Icon(index >= 0 && tracks[index].kind == 'Audio' ? Icons.music_note : Icons.movie, size: size),
      Text('${index + 1}', style: Theme.of(context).textTheme.labelSmall),
    ]);
  }

  @override
  Widget build(BuildContext context) {
    final tracks = _tracks;
    final ids = [for (final t in tracks) t.id, _master];
    if (!ids.contains(_selected)) _selected = ids.first;
    return LayoutBuilder(builder: (context, box) {
      final tools = max(150.0, min(box.maxHeight * 0.52, 300.0));
      return Column(children: [
        _transport(),
        Expanded(child: _timeline(ids)),
        const Divider(height: 1),
        SizedBox(
          height: tools,
          child: _tab == 0 ? _faders(tracks) : _sliders(ids),
        ),
        _tabBar(),
      ]);
    });
  }

  Widget _transport() {
    final times = _times(_selected);
    final before = times.where((t) => t < _at - keySnap).lastOrNull;
    final after = times.where((t) => t > _at + keySnap).firstOrNull;
    final marked = times.any((t) => (t - _at).abs() <= keySnap);
    final keys = allKeys([_mix(_selected)['gain'], _mix(_selected)['pan']]);
    Widget button(String tip, IconData icon, VoidCallback? onPressed) =>
        IconButton(tooltip: tip, visualDensity: VisualDensity.compact, icon: Icon(icon), onPressed: onPressed);
    return Row(children: [
      button('Tutup', Icons.expand_more, widget.onClose),
      button('Penanda sebelumnya', Icons.skip_previous, before == null ? null : () => _editor.seek(before)),
      button('Putar', _editor.playing ? Icons.pause : Icons.play_arrow, _editor.togglePlay),
      button('Penanda berikutnya', Icons.skip_next, after == null ? null : () => _editor.seek(after)),
      Expanded(
        child: Text(
          '${(_at / 1e6).toStringAsFixed(1)} / ${seconds(_editor.project.duration / 1e6)}',
          textAlign: TextAlign.center,
          style: Theme.of(context).textTheme.labelSmall,
        ),
      ),
      CurveChip(
        keys_: {for (final k in keys) (k['at'] as num).toInt(): k}.values.toList(),
        at: _at,
        onChange: (time, curve) => _keys(_selected, (p) => withCurve(p, time, curve)),
      ),
      MarkerButton(
        marked: marked,
        onPressed: () => _keys(_selected, (p) => marked ? unmark(p, _at) : mark(p, _at)),
      ),
    ]);
  }

  Widget _timeline(List<String> ids) => KeyTimeline(
        duration: _editor.project.duration,
        at: _at,
        rows: [
          for (final id in ids) (id: id, label: _label(id, size: 14), times: _times(id), active: id == _selected),
        ],
        onSeek: _editor.seek,
        onRow: (id) => setState(() => _selected = id),
        onDragStart: (id, time) {
          _originRow = id!;
          _origin = {'gain': _param(id, 'gain'), 'pan': _param(id, 'pan')};
          _originTime = time;
          _gesture = _stamp();
        },
        onDrag: (to) {
          _send(_originRow, {
            for (final e in _origin.entries) e.key: moveKey(e.value as Json, _originTime, to),
          }, _gesture);
          _editor.seek(to);
        },
        onDelete: (id, time) => _keys(id!, (p) => unmark(p, time)),
      );

  Widget _faders(List<TrackView> tracks) {
    final levels = _editor.playing && !_editor.preparing ? _editor.core.levels(_at) : const <String, dynamic>{};
    final rows = levels['rows'] as Map? ?? const {};
    double peak(Object? v) => (v as num?)?.toDouble() ?? 0;
    return Row(children: [
      Expanded(
        child: ListView(scrollDirection: Axis.horizontal, children: [
          for (final t in tracks) _strip(t.id, peak(rows[t.id]), t),
        ]),
      ),
      const VerticalDivider(width: 1),
      _strip(_master, peak(levels['master']), null),
    ]);
  }

  Widget _strip(String id, double peak, TrackView? track) {
    final color = Theme.of(context).colorScheme;
    final value = valueAt(_param(id, 'gain'), _at).clamp(0.0, 2.0);
    Widget toggle(String tip, IconData icon, bool on, String key) => IconButton(
          tooltip: tip,
          visualDensity: VisualDensity.compact,
          constraints: const BoxConstraints(),
          padding: const EdgeInsets.all(6),
          isSelected: on,
          icon: Icon(icon, size: 18, color: on ? color.error : null),
          onPressed: () => _send(id, {key: !on}),
        );
    return GestureDetector(
      key: ValueKey('strip-$id'),
      behavior: HitTestBehavior.opaque,
      onTap: () => setState(() => _selected = id),
      child: Container(
        width: 84,
        color: id == _selected ? color.primary.withValues(alpha: 0.12) : null,
        padding: const EdgeInsets.symmetric(vertical: 4),
        child: Column(children: [
          _label(id),
          Expanded(
            child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
              _Meter(peak),
              SizedBox(
                width: 40,
                child: RotatedBox(
                  quarterTurns: 3,
                  child: Slider(
                    value: value,
                    max: 2,
                    onChangeStart: (_) {
                      _gesture = _stamp();
                      setState(() => _selected = id);
                    },
                    onChanged: (v) => _write(id, 'gain', v, _gesture),
                  ),
                ),
              ),
            ]),
          ),
          Text(percent(value), style: Theme.of(context).textTheme.labelSmall),
          SizedBox(
            height: 32,
            child: track == null
                ? null
                : Row(mainAxisAlignment: MainAxisAlignment.center, children: [
                    toggle('Bisukan', Icons.volume_off, track.muted, 'muted'),
                    toggle('Solo', Icons.headphones, track.solo, 'solo'),
                  ]),
          ),
        ]),
      ),
    );
  }

  Widget _sliders(List<String> ids) {
    final id = _selected;
    Widget slider(String label, String name, double low, double high, String Function(double) shown) => PanelSlider(
          label,
          name == 'pan' ? valueAt(_param(id, name), _at) : _number(id, name),
          low,
          high,
          (v, gesture) => name == 'pan' ? _write(id, name, v, gesture) : _send(id, {name: v}, gesture),
          shown: shown,
        );
    String db(double v) => '${v >= 0.05 ? '+' : ''}${v.toStringAsFixed(1)} dB';
    String side(double v) => v.abs() < 0.01 ? 'Tengah' : '${v < 0 ? 'Kiri' : 'Kanan'} ${percent(v.abs())}';
    return Column(children: [
      SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        padding: const EdgeInsets.symmetric(horizontal: 8),
        child: Row(children: [
          for (final each in ids)
            Padding(
              padding: const EdgeInsets.all(4),
              child: ChoiceChip(
                label: _label(each),
                showCheckmark: false,
                selected: each == id,
                onSelected: (_) => setState(() => _selected = each),
              ),
            ),
        ]),
      ),
      Expanded(
        child: ListView(
          key: ValueKey('$_tab-$id'),
          padding: const EdgeInsets.symmetric(horizontal: 12),
          children: _tab == 1
              ? [
                  slider('Kiri/kanan', 'pan', -1, 1, side),
                  slider('Bass', 'bass', -12, 12, db),
                  slider('Tengah', 'mid', -12, 12, db),
                  slider('Treble', 'treble', -12, 12, db),
                ]
              : [
                  slider('Kurangi desis', 'denoise', 0, 1, percent),
                  slider('Ratakan suara', 'level', 0, 1, percent),
                ],
        ),
      ),
    ]);
  }

  Widget _tabBar() {
    final color = Theme.of(context).colorScheme;
    return Row(children: [
      for (final (i, tip, icon) in const [
        (0, 'Fader', Icons.tune),
        (1, 'Nada', Icons.equalizer),
        (2, 'Bersihkan', Icons.auto_fix_high),
      ])
        Expanded(
          child: IconButton(
            tooltip: tip,
            icon: Icon(icon, color: i == _tab ? color.primary : null),
            onPressed: () => setState(() => _tab = i),
          ),
        ),
    ]);
  }
}

/// Meter puncak: skala desibel -48..0, merah kalau mendekati pecah.
class _Meter extends StatelessWidget {
  const _Meter(this.peak);

  final double peak;

  @override
  Widget build(BuildContext context) {
    final db = peak <= 0 ? -48.0 : 20 * log(peak) / ln10;
    return Container(
      width: 6,
      height: double.infinity,
      margin: const EdgeInsets.symmetric(vertical: 12),
      child: ColoredBox(
        color: Colors.white12,
        child: FractionallySizedBox(
          alignment: Alignment.bottomCenter,
          heightFactor: ((db + 48) / 48).clamp(0.0, 1.0),
          child: ColoredBox(
            color: db > -1
                ? Colors.red
                : db > -12
                    ? Colors.amber
                    : Colors.green,
          ),
        ),
      ),
    );
  }
}
