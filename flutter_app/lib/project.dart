// Ringkasan proyek yang dikirim engine setelah tiap perintah.

class ClipView {
  ClipView(Map<String, dynamic> json)
      : id = json['id'] as String,
        kind = json['kind'] as String,
        label = json['label'] as String,
        start = json['start'] as int,
        duration = json['duration'] as int;

  final String id;
  final String kind;
  final String label;
  final int start;
  final int duration;

  int get end => start + duration;
}

class TrackView {
  TrackView(Map<String, dynamic> json)
      : clips = [for (final clip in json['clips'] as List) ClipView(clip as Map<String, dynamic>)];

  final List<ClipView> clips;
}

class ProjectView {
  ProjectView(Map<String, dynamic> json)
      : name = json['name'] as String,
        width = json['width'] as int,
        height = json['height'] as int,
        duration = json['duration'] as int,
        canUndo = json['canUndo'] as bool,
        canRedo = json['canRedo'] as bool,
        tracks = [for (final track in json['tracks'] as List) TrackView(track as Map<String, dynamic>)];

  final String name;
  final int width;
  final int height;
  final int duration;
  final bool canUndo;
  final bool canRedo;
  final List<TrackView> tracks;

  Iterable<ClipView> get clips => tracks.expand((t) => t.clips);
}
