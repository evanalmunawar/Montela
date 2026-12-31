//! Null object (induk) dan kamera: transform turunan yang dipasang di atas
//! transform klip itu sendiri saat render.
//!
//! Semuanya transform "similarity" (geser, skala seragam, putar) dalam pixel
//! video hasil, jadi bisa disusun tanpa kehilangan ketelitian.

use serde::{Deserialize, Serialize};

use crate::timeline::{Clip, Project, TimeUs};

/// Batas zoom kamera supaya lapisan hasil pembesaran tidak menghabiskan memori.
const ZOOM: (f64, f64) = (0.1, 5.0);
/// Rantai induk terpanjang; sekaligus pengaman kalau datanya melingkar.
const MAX_DEPTH: usize = 16;

/// Klip pembantu yang tidak digambar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rig {
    Null,
    Camera,
}

/// `p' = (x, y) + R(rotation) * scale * p`
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
}

impl Default for Place {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Place {
    pub const IDENTITY: Place = Place {
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        rotation: 0.0,
    };

    pub fn apply(&self, (px, py): (f64, f64)) -> (f64, f64) {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        (
            self.x + (px * cos - py * sin) * self.scale,
            self.y + (px * sin + py * cos) * self.scale,
        )
    }

    /// `self` dulu, baru `outer`.
    pub fn then(&self, outer: &Place) -> Place {
        let (x, y) = outer.apply((self.x, self.y));
        Place {
            x,
            y,
            scale: outer.scale * self.scale,
            rotation: outer.rotation + self.rotation,
        }
    }

    pub fn inverse(&self) -> Place {
        let turned = Place {
            x: 0.0,
            y: 0.0,
            scale: 1.0 / self.scale.max(1e-6),
            rotation: -self.rotation,
        };
        let (x, y) = turned.apply((-self.x, -self.y));
        Place { x, y, ..turned }
    }

    /// Skala dan putar di sekitar `center`, lalu geser sejauh `offset`.
    pub fn about(center: (f64, f64), offset: (f64, f64), scale: f64, rotation: f64) -> Place {
        let turned = Place {
            x: 0.0,
            y: 0.0,
            scale,
            rotation,
        };
        let (cx, cy) = turned.apply(center);
        Place {
            x: center.0 + offset.0 - cx,
            y: center.1 + offset.1 - cy,
            ..turned
        }
    }
}

fn find<'a>(project: &'a Project, id: &str) -> Option<&'a Clip> {
    project
        .tracks()
        .iter()
        .flat_map(|t| t.clips())
        .find(|c| c.id == id)
}

/// Gerak klip pembantu sendiri: pusatnya relatif tengah video, skala, putaran.
/// Di luar rentang klipnya, pose ujung yang dipakai.
fn local(clip: &Clip, time: TimeUs, canvas: (f64, f64)) -> (f64, f64, f64, f64) {
    let at = (time - clip.start_at).clamp(0, clip.duration);
    let t = &clip.transform;
    let value = |v: &crate::keyframe::AnimatedValue<f64>, or: f64| v.value_at(at).unwrap_or(or);
    let scale = value(&t.scale, 1.0);
    // `position` = pojok kiri-atas frame seukuran video.
    let x = value(&t.position_x, 0.0) + canvas.0 * (scale - 1.0) / 2.0;
    let y = value(&t.position_y, 0.0) + canvas.1 * (scale - 1.0) / 2.0;
    (x, y, scale, value(&t.rotation, 0.0))
}

/// Posisi mutlak klip pembantu (termasuk induk-induknya).
pub fn world(project: &Project, id: &str, time: TimeUs, canvas: (f64, f64)) -> Option<Place> {
    let clip = find(project, id)?;
    Some(world_of(project, clip, time, canvas, 0))
}

fn world_of(
    project: &Project,
    clip: &Clip,
    time: TimeUs,
    canvas: (f64, f64),
    depth: usize,
) -> Place {
    let (x, y, scale, rotation) = local(clip, time, canvas);
    let center = (canvas.0 / 2.0, canvas.1 / 2.0);
    Place::about(center, (x, y), scale, rotation).then(&follow(project, clip, time, canvas, depth))
}

/// Perubahan yang diwarisi dari induk sejak klip ditautkan.
fn follow(project: &Project, clip: &Clip, time: TimeUs, canvas: (f64, f64), depth: usize) -> Place {
    if depth >= MAX_DEPTH {
        return Place::IDENTITY;
    }
    let Some(parent) = clip
        .parent
        .as_deref()
        .and_then(|id| find(project, id))
        .filter(|p| p.rig == Some(Rig::Null))
    else {
        return Place::IDENTITY;
    };
    let now = world_of(project, parent, time, canvas, depth + 1);
    clip.parent_bind.unwrap_or_default().inverse().then(&now)
}

/// Transform pandangan kamera paling atas yang aktif pada `time`.
fn view(project: &Project, time: TimeUs, canvas: (f64, f64)) -> Option<Place> {
    let camera = project
        .tracks()
        .iter()
        .rev()
        .filter(|t| !t.hidden)
        .flat_map(|t| t.clips())
        .find(|c| c.rig == Some(Rig::Camera) && time >= c.start_at && time < c.end_at())?;
    let center = (canvas.0 / 2.0, canvas.1 / 2.0);
    let placed = world_of(project, camera, time, canvas, 0);
    let (x, y) = placed.apply(center);
    let zoom = placed.scale.clamp(ZOOM.0, ZOOM.1);
    // Kamera membesar/berputar = isinya diperbesar dan berputar berlawanan.
    let turned = Place {
        x: 0.0,
        y: 0.0,
        scale: zoom,
        rotation: -placed.rotation,
    };
    let (vx, vy) = turned.apply((x, y));
    Some(Place {
        x: center.0 - vx,
        y: center.1 - vy,
        ..turned
    })
}

/// Perubahan yang diwarisi klip `id` dari induknya saja.
pub fn followed(project: &Project, id: &str, time: TimeUs, canvas: (f64, f64)) -> Place {
    find(project, id).map_or(Place::IDENTITY, |clip| {
        follow(project, clip, time, canvas, 0)
    })
}

/// Seluruh transform turunan untuk sebuah klip: induk lalu kamera.
pub fn inherited(project: &Project, clip: &Clip, time: TimeUs, canvas: (f64, f64)) -> Place {
    let parent = follow(project, clip, time, canvas, 0);
    // Kamera tidak memandang dirinya sendiri.
    let sees = !clip.ignore_camera && clip.rig != Some(Rig::Camera);
    match view(project, time, canvas).filter(|_| sees) {
        Some(camera) => parent.then(&camera),
        None => parent,
    }
}
