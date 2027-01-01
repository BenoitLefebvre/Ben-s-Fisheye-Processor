//! Finds which way is up in a photo, from the straight vertical lines in it.
//!
//! A straight line in the world is part of a great circle on the dome. The
//! circles of parallel lines all pass through the two points the lines run
//! towards, which for vertical lines are straight up and straight down.

use crate::geometry::{Fisheye, Vec3, cross, dot, normalize};
use image::{GrayImage, RgbaImage, imageops};
use rayon::prelude::*;

/// The search runs on a copy this big at most.
const SIZE: u32 = 1000;
/// How far from the expected direction to look, in degrees.
const REACH: f32 = 35.0;

/// How the camera was held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pointed {
    #[default]
    Ahead,
    Up,
    Down,
}

impl Pointed {
    pub const ALL: [Self; 3] = [Self::Ahead, Self::Up, Self::Down];
    pub fn label(self) -> &'static str {
        match self {
            Self::Ahead => "Ahead",
            Self::Up => "Up",
            Self::Down => "Down",
        }
    }
    /// Straight up, if the camera was held perfectly.
    pub fn zenith(self) -> Vec3 {
        match self {
            Self::Ahead => [-1.0, 0.0, 0.0],
            Self::Up => [0.0, 1.0, 0.0],
            Self::Down => [0.0, -1.0, 0.0],
        }
    }
}

/// A copy of the photo for `find`.
pub fn prepare(photo: &RgbaImage) -> GrayImage {
    let (w, h) = photo.dimensions();
    let scale = (SIZE as f32 / w.max(h) as f32).min(1.0);
    let size = |v: u32| ((v as f32 * scale).round() as u32).max(1);
    let small = imageops::thumbnail(photo, size(w), size(h));
    imageops::blur(&imageops::grayscale(&small), 1.0)
}

/// A short piece of an edge: where it is, and the axis of its great circle.
struct Piece {
    at: Vec3,
    axis: Vec3,
}

/// The direction straight up, on the dome. `None` if there are too few
/// vertical lines to tell.
pub fn find(photo: &GrayImage, width: u32, fisheye: Fisheye, pointed: Pointed) -> Option<Vec3> {
    let pieces = pieces(photo, photo.width() as f32 / width as f32, fisheye);
    let expected = pointed.zenith();
    let some: Vec<&Piece> = pieces.iter().step_by(pieces.len() / 5000 + 1).collect();
    let all: Vec<&Piece> = pieces.iter().collect();

    let candidates = around(expected);
    let scores: Vec<f32> =
        candidates.par_iter().map(|&v| agreement(&some, v, 2.5) * (0.6 + 0.4 * dot(v, expected))).collect();
    let best = (0..scores.len()).max_by(|&a, &b| scores[a].total_cmp(&scores[b]))?;

    let mut up = candidates[best];
    for tolerance in [3.0, 2.5, 2.0, 1.5, 1.0, 1.0] {
        up = refine(&all, up, tolerance);
    }
    if dot(up, expected) < REACH.to_radians().cos() {
        return None;
    }
    // Lines in every direction would agree a little with any candidate.
    let usual = candidates.par_iter().step_by(7).map(|&v| agreement(&some, v, 1.5)).sum::<f32>()
        / candidates.len().div_ceil(7) as f32;
    let here = agreement(&all, up, 1.5);
    (pieces.len() > 300 && here > 0.06 && here > usual * 2.0).then_some(up)
}

/// Directions spread evenly around one, up to `REACH` from it.
fn around(middle: Vec3) -> Vec<Vec3> {
    const STEP: f32 = 1.25;
    let side = if middle[0].abs() > 0.5 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let a = normalize(cross(middle, side));
    let b = cross(middle, a);
    let rings = (REACH / STEP) as u32;
    let mut all = vec![middle];
    for ring in 1..rings {
        let (sin, cos) = (ring as f32 * STEP).to_radians().sin_cos();
        let count = (std::f32::consts::TAU * sin / STEP.to_radians()).ceil() as u32;
        for i in 0..count {
            let (s, c) = (i as f32 / count as f32 * std::f32::consts::TAU).sin_cos();
            all.push(std::array::from_fn(|k| middle[k] * cos + (a[k] * c + b[k] * s) * sin));
        }
    }
    all
}

/// Share of the pieces that run towards a direction, within a tolerance in
/// degrees. Pieces close to it run towards it by chance, so they don't count.
fn agreement(pieces: &[&Piece], up: Vec3, tolerance: f32) -> f32 {
    let limit = tolerance.to_radians().sin();
    let (mut sum, mut count) = (0.0, 0u32);
    for piece in pieces.iter().filter(|p| dot(p.at, up).abs() < 0.94) {
        let off = dot(piece.axis, up) / limit;
        sum += (1.0 - off * off).max(0.0);
        count += 1;
    }
    sum / count.max(1) as f32
}

/// The direction that best fits the pieces that already run towards `up`.
fn refine(pieces: &[&Piece], up: Vec3, tolerance: f32) -> Vec3 {
    let limit = tolerance.to_radians().sin();
    let mut m = [[0.0f32; 3]; 3];
    let mut trace = 0.0;
    for piece in pieces.iter().filter(|p| dot(p.at, up).abs() < 0.94) {
        let off = dot(piece.axis, up) / limit;
        let weight = (1.0 - off * off).max(0.0);
        for (i, row) in m.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell += weight * piece.axis[i] * piece.axis[j];
            }
        }
        trace += weight;
    }
    // At right angles to every axis: the eigenvector of the smallest
    // eigenvalue, by repeated multiplication.
    let mut v = up;
    for _ in 0..40 {
        let next = std::array::from_fn(|i| trace * v[i] - dot(m[i], v));
        if dot(next, next) == 0.0 {
            return up;
        }
        v = normalize(next);
    }
    v
}

fn pieces(photo: &GrayImage, scale: f32, fisheye: Fisheye) -> Vec<Piece> {
    let (w, h) = (photo.width() as usize, photo.height() as usize);
    if w < 16 || h < 16 {
        return Vec::new();
    }
    let level = |x: usize, y: usize| photo.as_raw()[y * w + x] as f32;
    // How brightness changes around each pixel: [xx, yy, xy], summed over 5 x 5.
    let mut change = vec![[0.0f32; 3]; w * h];
    change.par_chunks_exact_mut(w).enumerate().skip(1).take(h - 2).for_each(|(y, row)| {
        for (x, out) in row.iter_mut().enumerate().skip(1).take(w - 2) {
            // Scharr's weights, which measure every direction equally well.
            let across = |y: usize| level(x + 1, y) - level(x - 1, y);
            let down = |x: usize| level(x, y + 1) - level(x, y - 1);
            let gx = (3.0 * (across(y - 1) + across(y + 1)) + 10.0 * across(y)) / 16.0;
            let gy = (3.0 * (down(x - 1) + down(x + 1)) + 10.0 * down(x)) / 16.0;
            *out = [gx * gx, gy * gy, gx * gy];
        }
    });
    let summed = |x: usize, y: usize| {
        let mut sum = [0.0f32; 3];
        for row in change.chunks_exact(w).skip(y - 2).take(5) {
            for c in &row[x - 2..x + 3] {
                (0..3).for_each(|k| sum[k] += c[k]);
            }
        }
        sum
    };
    let strength = |x: usize, y: usize| {
        let c = change[y * w + x];
        c[0] + c[1]
    };

    let center = fisheye.circle.center.map(|c| c * scale);
    let radius = fisheye.circle.radius * scale;
    let half = fisheye.half_angle();
    let (sin, cos) = fisheye.rotation.to_radians().sin_cos();
    let direction = |x: f32, y: f32| {
        let (u, v) = ((x - center[0]) / radius, (y - center[1]) / radius);
        // The opposite of the turn in the shader.
        fisheye.lens.direction([cos * u + sin * v, cos * v - sin * u], half)
    };
    (4..h - 4)
        .into_par_iter()
        .flat_map_iter(|y| {
            let (change, strength, summed, direction) = (&change, &strength, &summed, &direction);
            (4..w - 4).filter_map(move |x| {
                let here = strength(x, y);
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                if here < 150.0 || (fx - center[0]).hypot(fy - center[1]) > radius * 0.96 {
                    return None;
                }
                // Only the crest of an edge.
                let [xx, yy, _] = change[y * w + x];
                let (before, after) = if xx > yy {
                    (strength(x - 1, y), strength(x + 1, y))
                } else {
                    (strength(x, y - 1), strength(x, y + 1))
                };
                if here < before || here <= after {
                    return None;
                }
                let [xx, yy, xy] = summed(x, y);
                // Only where the edge is straight.
                if (xx - yy).hypot(2.0 * xy) < 0.92 * (xx + yy) {
                    return None;
                }
                let across = 0.5 * (2.0 * xy).atan2(xx - yy);
                let (ty, tx) = (across.cos() * 3.0, -across.sin() * 3.0);
                let (a, b) = (direction(fx - tx, fy - ty), direction(fx + tx, fy + ty));
                let axis = cross(a, b);
                (dot(axis, axis) > 1e-12)
                    .then(|| Piece { at: direction(fx, fy), axis: normalize(axis) })
            })
        })
        .collect()
}
