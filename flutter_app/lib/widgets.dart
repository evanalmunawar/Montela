// Potongan UI yang dipakai semua panel.
import 'package:flutter/material.dart';

/// Slider berlabel. `onChanged` menerima id tarikan supaya undo-nya satu langkah.
class PanelSlider extends StatefulWidget {
  const PanelSlider(this.label, this.value, this.min, this.max, this.onChanged,
      {super.key, this.shown, this.live = true, this.icon, this.onReset});

  /// Ikon pengganti teks label (label jadi tooltip).
  final IconData? icon;

  /// Ketuk dua kali ikonnya.
  final VoidCallback? onReset;

  final String label;
  final double value;
  final double min;
  final double max;
  final void Function(double value, int gesture) onChanged;
  final String Function(double value)? shown;

  /// false: baru diterapkan setelah slider dilepas (perubahan yang berat).
  final bool live;

  @override
  State<PanelSlider> createState() => _PanelSliderState();
}

class _PanelSliderState extends State<PanelSlider> {
  int _gesture = 0;
  double? _dragged;

  @override
  Widget build(BuildContext context) {
    final style = Theme.of(context).textTheme.labelSmall;
    final value = _dragged ?? widget.value;
    // Nilai di luar rentang (dari gestur) tetap bisa ditampilkan.
    final low = value < widget.min ? value : widget.min;
    final high = value > widget.max ? value : widget.max;
    return Row(children: [
      if (widget.icon == null)
        SizedBox(width: 84, child: Text(widget.label, style: style))
      else
        Tooltip(
          message: widget.label,
          child: InkWell(
            onDoubleTap: widget.onReset,
            child: SizedBox(width: 32, height: 32, child: Icon(widget.icon, size: 18)),
          ),
        ),
      Expanded(
        child: Slider(
          value: value,
          min: low,
          max: high > low ? high : low + 1,
          onChangeStart: (_) => _gesture = DateTime.now().millisecondsSinceEpoch,
          onChanged: (v) {
            setState(() => _dragged = v);
            if (widget.live) widget.onChanged(v, _gesture);
          },
          onChangeEnd: (v) {
            if (!widget.live) widget.onChanged(v, _gesture);
            setState(() => _dragged = null);
          },
        ),
      ),
      SizedBox(width: 48, child: Text(widget.shown?.call(value) ?? value.round().toString(), style: style)),
    ]);
  }
}

String percent(double v) => '${(v * 100).round()}%';
String degrees(double v) => '${v.round()}°';
String seconds(double v) => '${v.toStringAsFixed(1)} dtk';

/// Tombol tambah/hapus penanda, cukup ikon.
class MarkerButton extends StatelessWidget {
  const MarkerButton({super.key, required this.marked, required this.onPressed});

  final bool marked;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) => IconButton(
        visualDensity: VisualDensity.compact,
        tooltip: marked ? 'Hapus penanda' : 'Tambah penanda',
        isSelected: marked,
        icon: const Icon(Icons.diamond_outlined),
        selectedIcon: const Icon(Icons.diamond),
        onPressed: onPressed,
      );
}

/// Deretan pilihan yang bisa digeser ke samping.
class Chips extends StatelessWidget {
  const Chips(this.children, {super.key});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: Row(children: [for (final c in children) Padding(padding: const EdgeInsets.only(right: 8), child: c)]),
      );
}

/// Pilihan tunggal dari daftar `nilai: label`.
class Choices<T> extends StatelessWidget {
  const Choices(this.options, this.selected, this.onSelected, {super.key, this.title});

  final Map<T, String> options;
  final T? selected;
  final ValueChanged<T> onSelected;
  final String? title;

  @override
  Widget build(BuildContext context) => Chips([
        if (title != null) Text(title!),
        for (final option in options.entries)
          ChoiceChip(label: Text(option.value), selected: selected == option.key, onSelected: (_) => onSelected(option.key)),
      ]);
}

const _swatches = [
  0xFFFFFFFF, 0xFF000000, 0xFFEF4444, 0xFFF97316, 0xFFFFCC00, 0xFF22C55E,
  0xFF2DD4BF, 0xFF3B82F6, 0xFF7C5CFF, 0xFFFF2D92, 0xFF9CA3AF,
];

/// Baris warna siap pakai plus pemilih warna bebas. Warna = ARGB.
class ColorRow extends StatelessWidget {
  const ColorRow(this.label, this.color, this.onChanged, {super.key, this.allowNone = false, this.onPipette});

  final String label;
  final int? color;
  final ValueChanged<int?> onChanged;
  final bool allowNone;
  final VoidCallback? onPipette;

  Widget _dot(BuildContext context, int? value) => InkWell(
        onTap: () => onChanged(value),
        child: Container(
          width: 26,
          height: 26,
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: value == null ? null : Color(value),
            shape: BoxShape.circle,
            border: Border.all(
              color: color == value ? Theme.of(context).colorScheme.primary : Colors.white38,
              width: color == value ? 3 : 1,
            ),
          ),
          child: value == null ? const Icon(Icons.close, size: 14) : null,
        ),
      );

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Chips([
        SizedBox(width: 76, child: Text(label, style: Theme.of(context).textTheme.labelSmall)),
        if (allowNone) _dot(context, null),
        for (final swatch in _swatches) _dot(context, swatch),
        IconButton(
          tooltip: 'Warna lain',
          visualDensity: VisualDensity.compact,
          icon: const Icon(Icons.palette),
          onPressed: () async {
            final picked = await pickColor(context, color ?? 0xFFFFFFFF);
            if (picked != null) onChanged(picked);
          },
        ),
        if (onPipette != null)
          IconButton(
            tooltip: 'Pipet dari preview',
            visualDensity: VisualDensity.compact,
            icon: const Icon(Icons.colorize),
            onPressed: onPipette,
          ),
      ]),
    );
  }
}

Future<int?> pickColor(BuildContext context, int initial) =>
    showDialog<int>(context: context, builder: (_) => _ColorDialog(initial));

class _ColorDialog extends StatefulWidget {
  const _ColorDialog(this.initial);

  final int initial;

  @override
  State<_ColorDialog> createState() => _ColorDialogState();
}

class _ColorDialogState extends State<_ColorDialog> {
  late HSVColor _color = HSVColor.fromColor(Color(widget.initial));
  late final TextEditingController _hex = TextEditingController(text: _text);

  String get _text => _color.toColor().toARGB32().toRadixString(16).padLeft(8, '0').substring(2).toUpperCase();

  void _set(HSVColor color) => setState(() {
        _color = color;
        _hex.text = _text;
      });

  @override
  void dispose() {
    _hex.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Pilih warna'),
      content: SizedBox(
        width: 340,
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Container(height: 40, color: _color.toColor()),
          PanelSlider('Warna', _color.hue, 0, 360, (v, _) => _set(_color.withHue(v.clamp(0, 359.9))), shown: degrees),
          PanelSlider('Pekat', _color.saturation, 0, 1, (v, _) => _set(_color.withSaturation(v)), shown: percent),
          PanelSlider('Terang', _color.value, 0, 1, (v, _) => _set(_color.withValue(v)), shown: percent),
          PanelSlider('Alpha', _color.alpha, 0, 1, (v, _) => _set(_color.withAlpha(v)), shown: percent),
          TextField(
            controller: _hex,
            decoration: const InputDecoration(prefixText: '#'),
            onSubmitted: (text) {
              final value = int.tryParse(text, radix: 16);
              if (value != null && text.length == 6) _set(HSVColor.fromColor(Color(0xFF000000 | value)));
            },
          ),
        ]),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: const Text('Batal')),
        FilledButton(onPressed: () => Navigator.pop(context, _color.toColor().toARGB32()), child: const Text('Pilih')),
      ],
    );
  }
}

/// Warna engine `[r, g, b, a]` ke ARGB dan sebaliknya.
int? argbFrom(Object? list) {
  if (list is! List || list.length < 4) return null;
  final c = [for (final v in list) (v as num).toInt()];
  return (c[3] << 24) | (c[0] << 16) | (c[1] << 8) | c[2];
}

List<int> rgbaOf(int argb) => [(argb >> 16) & 255, (argb >> 8) & 255, argb & 255, (argb >> 24) & 255];

Future<String?> askText(BuildContext context, String title, [String initial = '']) =>
    showDialog<String>(context: context, builder: (_) => _TextDialog(title, initial));

class _TextDialog extends StatefulWidget {
  const _TextDialog(this.title, this.initial);

  final String title;
  final String initial;

  @override
  State<_TextDialog> createState() => _TextDialogState();
}

class _TextDialogState extends State<_TextDialog> {
  late final TextEditingController _text = TextEditingController(text: widget.initial);

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
        title: Text(widget.title),
        content: TextField(controller: _text, autofocus: true, minLines: 1, maxLines: 4),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context), child: const Text('Batal')),
          FilledButton(
            onPressed: () {
              final value = _text.text.trim();
              if (value.isNotEmpty) Navigator.pop(context, value);
            },
            child: const Text('OK'),
          ),
        ],
      );
}
