//! Undo/redo. Perubahan beruntun pada klip yang sama (drag/pinch) digabung.

use crate::model::Track;

const MERGE_MS: u64 = 500;
const LIMIT: usize = 100;

#[derive(Debug, Default)]
pub(crate) struct History {
    undo: Vec<Vec<Track>>,
    redo: Vec<Vec<Track>>,
    last_edit_ms: Option<u64>,
}

fn clip_ids(tracks: &[Track]) -> impl Iterator<Item = &str> {
    tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(|c| c.id.as_str()))
}

impl History {
    /// Catat perubahan dari `before` ke `after`. `now_ms` = None berarti
    /// aksi tunggal yang tidak pernah digabung.
    pub fn record(&mut self, before: Vec<Track>, after: &[Track], now_ms: Option<u64>) {
        if before == after {
            return;
        }
        let gesture = matches!((now_ms, self.last_edit_ms), (Some(now), Some(last)) if now.saturating_sub(last) < MERGE_MS)
            && !self.undo.is_empty()
            && clip_ids(&before).eq(clip_ids(after));
        if !gesture {
            self.undo.push(before);
            if self.undo.len() > LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_edit_ms = now_ms;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Tukar `tracks` dengan langkah sebelumnya (`redo` = false) atau berikutnya.
    pub fn step(&mut self, tracks: &mut Vec<Track>, redo: bool) -> bool {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some(previous) = from.pop() else {
            return false;
        };
        to.push(std::mem::replace(tracks, previous));
        self.last_edit_ms = None;
        true
    }
}
