// Ringkasan proyek yang dikirim engine setelah tiap perintah.

typedef Json = Map<String, dynamic>;

class ClipView {
  ClipView(Json json, this.track, this.row)
      : id = json['id'] as String,
        kind = json['kind'] as String,
        label = json['label'] as String,
        start = json['start'] as int,
        duration = json['duration'] as int,
        sourceId = json['sourceId'] as String,
        data = json['data'] as Json;

  final String id;

  /// "video", "image", "audio", "text", atau "shape".
  final String kind;
  final String label;
  final int start;
  final int duration;
  final String sourceId;

  /// Properti klip (`effects`, `ui_*`, dan seterusnya).
  final Json data;
  final TrackView track;
  final int row;

  int get end => start + duration;
  bool get audio => track.kind == 'Audio';
  bool get visual => !audio;
  Json? get text => data['text'] as Json?;
  Json? get shape => data['shape'] as Json?;

  /// Null object atau kamera: tidak digambar.
  bool get rig => kind == 'null' || kind == 'camera';

  /// Video atau gambar dari file (bisa dibingkai dan chroma key).
  bool get media => !audio && text == null && shape == null && !rig;

  /// Punya waktu sendiri (kecepatan dan suara berlaku).
  bool get timed => kind == 'video' || kind == 'audio';

  double number(String key, double fallback) => (data[key] as num?)?.toDouble() ?? fallback;
}

class TrackView {
  TrackView(Json json, int row)
      : id = json['id'] as String,
        kind = json['kind'] as String,
        mix = json['mix'] as Json?,
        muted = json['muted'] == true,
        solo = json['solo'] == true {
    clips = [for (final clip in json['clips'] as List) ClipView(clip as Json, this, row)];
  }

  final String id;
  final String kind;

  /// Pengaturan mixer baris ini.
  final Json? mix;
  final bool muted;
  final bool solo;
  late final List<ClipView> clips;
}

class ProjectView {
  ProjectView(Json json)
      : name = json['name'] as String,
        width = json['width'] as int,
        height = json['height'] as int,
        duration = json['duration'] as int,
        canUndo = json['canUndo'] as bool,
        canRedo = json['canRedo'] as bool,
        markers = [for (final m in json['markers'] as List) m as int],
        background = json['background'] as String,
        graph = json['graph'] as Json?,
        master = json['master'] as Json?,
        media = {for (final m in json['media'] as List) (m as Json)['sourceId'] as String: m},
        tracks = [
          for (final (row, track) in (json['tracks'] as List).indexed) TrackView(track as Json, row),
        ];

  final String name;
  final int width;
  final int height;
  final int duration;
  final bool canUndo;
  final bool canRedo;
  final List<int> markers;
  final String background;

  /// Node koreksi yang dipakai bersama banyak klip (`ui_graph`).
  final Json? graph;

  /// Jalur master mixer (`ui_master`).
  final Json? master;
  final Map<String, Json> media;
  final List<TrackView> tracks;

  Iterable<ClipView> get clips => tracks.expand((t) => t.clips);
  int get shortSide => width < height ? width : height;
  ClipView? find(String? id) => clips.where((c) => c.id == id).firstOrNull;
}
