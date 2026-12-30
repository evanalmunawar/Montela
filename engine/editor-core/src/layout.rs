//! Aturan susunan klip: rapat otomatis, magnet, dan pindah baris.

use crate::model::{Clip, Track};

/// Selisih yang masih dianggap menempel (pembulatan).
const TOUCH_TOLERANCE_US: i64 = 1;

/// Ganti `old_id` dengan `replacement` (kosong = hapus). Hanya rantai klip yang
/// menempel tepat di belakangnya yang ikut maju; sesudah ada celah, posisi
/// klip dibiarkan sesuai pengaturan user.
pub fn replace_and_close(clips: &[Clip], old_id: &str, replacement: Vec<Clip>) -> Vec<Clip> {
    let Some(old) = clips.iter().find(|c| c.id == old_id) else {
        return clips.to_vec();
    };
    let removed = old.duration - replacement.iter().map(|c| c.duration).sum::<i64>();
    let mut chain_end = old.end();
    let mut behind: Vec<&Clip> = clips
        .iter()
        .filter(|c| c.id != old_id && c.start_at >= chain_end)
        .collect();
    behind.sort_by_key(|c| c.start_at);
    let mut moved = Vec::new();
    for clip in behind {
        if clip.start_at - chain_end > TOUCH_TOLERANCE_US {
            break;
        }
        moved.push(clip.id.as_str());
        chain_end = clip.end();
    }
    let mut result = Vec::with_capacity(clips.len() + replacement.len());
    let mut replacement = Some(replacement);
    for clip in clips {
        if clip.id == old_id {
            result.extend(replacement.take().into_iter().flatten());
        } else {
            let mut clip = clip.clone();
            if moved.contains(&clip.id.as_str()) {
                clip.start_at -= removed;
            }
            result.push(clip);
        }
    }
    result
}

/// Geser ke belakang klip yang tertimpa klip sebelumnya (mis. sesudah diperlambat).
pub fn push_overlaps(clips: &mut [Clip]) {
    let mut order: Vec<usize> = (0..clips.len()).collect();
    order.sort_by_key(|&i| clips[i].start_at);
    let mut free = 0;
    for i in order {
        clips[i].start_at = clips[i].start_at.max(free);
        free = clips[i].end();
    }
}

/// Posisi mulai terdekat dengan `desired` yang tidak menimpa `others`, lalu
/// ditempelkan ke tepi klip (atau titik 0) kalau jaraknya dalam `snap_us`.
pub fn place_clip(others: &[Clip], desired: i64, duration: i64, snap_us: i64) -> i64 {
    let mut sorted: Vec<&Clip> = others.iter().collect();
    sorted.sort_by_key(|c| c.start_at);
    let mut slots = Vec::new();
    let mut free = 0;
    for clip in sorted {
        if clip.start_at - free >= duration {
            slots.push((free, clip.start_at - duration));
        }
        free = free.max(clip.end());
    }
    slots.push((free, i64::MAX));
    let (position, (first, last)) = slots
        .into_iter()
        .map(|slot| (desired.clamp(slot.0, slot.1), slot))
        .min_by_key(|(position, _)| position.abs_diff(desired))
        .expect("selalu ada slot terakhir");
    if position - first <= snap_us {
        first
    } else if last - position <= snap_us {
        last
    } else {
        position
    }
}

/// Jarak geser supaya salah satu `points` pas di tepi terdekat: `(geser, tepi)`.
pub fn snap_delta(points: &[i64], edges: &[i64], snap_us: i64) -> Option<(i64, i64)> {
    edges
        .iter()
        .flat_map(|&edge| points.iter().map(move |&point| (edge - point, edge)))
        .filter(|(delta, _)| delta.abs() <= snap_us)
        .min_by_key(|(delta, _)| delta.abs())
}

/// Indeks baris satu kelompok (audio atau visual), urut seperti tampil di layar.
fn group_indices(tracks: &[Track], audio: bool) -> Vec<usize> {
    let mut group: Vec<usize> = (0..tracks.len())
        .filter(|&i| tracks[i].is_audio() == audio)
        .collect();
    if !audio {
        group.reverse();
    }
    group
}

/// Baris dari atas ke bawah: visual terdepan dulu, audio di bawah.
pub fn display_tracks(tracks: &[Track]) -> Vec<&Track> {
    group_indices(tracks, false)
        .into_iter()
        .chain(group_indices(tracks, true))
        .map(|i| &tracks[i])
        .collect()
}

/// Gabungkan lagi kelompok yang diubah (urutan layar) dengan kelompok lainnya.
fn merge(tracks: &[Track], mut group: Vec<Track>, audio: bool) -> Vec<Track> {
    let others = tracks.iter().filter(|t| t.is_audio() != audio).cloned();
    if audio {
        others.chain(group).collect()
    } else {
        group.reverse();
        group.into_iter().chain(others).collect()
    }
}

/// Pindahkan klip `rows` baris ke bawah (negatif = ke atas). Masuk ke baris
/// tujuan kalau sejenis dan kosong di waktu itu, selain itu dibuat baris baru.
pub fn move_to_row(tracks: &[Track], clip_id: &str, rows: i64, new_track_id: &str) -> Vec<Track> {
    let Some(source) = tracks
        .iter()
        .find(|t| t.clips.iter().any(|c| c.id == clip_id))
    else {
        return tracks.to_vec();
    };
    let audio = source.is_audio();
    // Audio dan visual punya kelompok sendiri, tidak bisa saling tukar.
    let mut group: Vec<Track> = group_indices(tracks, audio)
        .into_iter()
        .map(|i| tracks[i].clone())
        .collect();
    let from = group
        .iter()
        .position(|t| t.id == source.id)
        .expect("baris ada di kelompoknya") as i64;
    let to = (from + rows).clamp(-1, group.len() as i64);
    if to == from {
        return tracks.to_vec();
    }
    let at = group[from as usize]
        .clips
        .iter()
        .position(|c| c.id == clip_id)
        .expect("klip ada");
    let clip = group[from as usize].clips.remove(at);
    let fits = usize::try_from(to)
        .ok()
        .and_then(|i| group.get(i))
        .is_some_and(|target| {
            target.row_kind() == source.row_kind() && target.is_free(clip.start_at, clip.duration)
        });
    if fits {
        group[to as usize].clips.push(clip);
    } else {
        let row = Track {
            id: new_track_id.into(),
            clips: vec![clip],
            ..source.clone()
        };
        let index = if to > from { to + 1 } else { to };
        group.insert(index.clamp(0, group.len() as i64) as usize, row);
    }
    group.retain(|t| !t.clips.is_empty());
    merge(tracks, group, audio)
}

/// Pindahkan satu baris utuh, tetap di kelompoknya.
pub fn move_track(tracks: &[Track], track_id: &str, rows: i64) -> Vec<Track> {
    let Some(audio) = tracks
        .iter()
        .find(|t| t.id == track_id)
        .map(Track::is_audio)
    else {
        return tracks.to_vec();
    };
    let mut group: Vec<Track> = group_indices(tracks, audio)
        .into_iter()
        .map(|i| tracks[i].clone())
        .collect();
    let from = group
        .iter()
        .position(|t| t.id == track_id)
        .expect("baris ada") as i64;
    let to = (from + rows).clamp(0, group.len() as i64 - 1);
    if to == from {
        return tracks.to_vec();
    }
    let row = group.remove(from as usize);
    group.insert(to as usize, row);
    merge(tracks, group, audio)
}
