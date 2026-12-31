//! Panorama: sweep a narrow camera across the dome and blend the frames.

use crate::geometry::{Circle, View};
use crate::render::{Photo, Renderer};
use image::RgbaImage;
use rayon::prelude::*;
use std::sync::LazyLock;

/// Widest panorama produced. Very narrow fields of view on very large photos
/// are scaled down to this, which also keeps them within JPEG's limits.
const MAX_WIDTH: f32 = 40_000.0;
/// Columns darker than this at either end are cropped.
const BLACK: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    frame_width: u32,
    height: u32,
    /// Angle between frames, in radians.
    step: f32,
    frames: u32,
}

impl Layout {
    fn new(fov: f32, height: u32) -> Self {
        // Even width, so frames overlap by a whole number of pixels.
        let frame_width = ((height as f32 * 9.0 / 32.0) as u32 & !1).max(2);
        let half = (fov.to_radians() / 2.0).tan() * frame_width as f32 / height as f32;
        let step = half.atan(); // half of the frame's horizontal angle
        let frames = (std::f32::consts::PI / step + 1e-3) as u32 + 1;
        Self { frame_width, height, step, frames }
    }
    fn width(&self) -> u32 {
        self.frame_width / 2 * (self.frames + 1)
    }
}

/// Height of the full-resolution panorama of a photo this wide.
pub fn full_height(photo_width: u32, fov: f32, limit: u32) -> u32 {
    let height = ((photo_width as f32 / 65.0 * 24.0) as u32).clamp(16, limit);
    let width = Layout::new(fov, height).width() as f32;
    if width > MAX_WIDTH {
        ((height as f32 * MAX_WIDTH / width) as u32).max(16)
    } else {
        height
    }
}

/// Height at which the whole panorama fits in a box of this many pixels.
pub fn preview_height(fov: f32, max_width: f32, max_height: f32) -> u32 {
    let width_per_height = Layout::new(fov, 1000).width() as f32 / 1000.0;
    (max_width / width_per_height).min(max_height).max(16.0) as u32
}

/// Renders the panorama, `height` pixels tall.
pub fn render(
    renderer: &Renderer,
    photo: &Photo,
    circle: Circle,
    image_rotation: f32,
    tilt: f32,
    fov: f32,
    height: u32,
) -> Result<RgbaImage, String> {
    let layout = Layout::new(fov, height);
    let half = (layout.frame_width / 2) as usize;
    let stride = layout.width() as usize * 4;
    let mut out = vec![0u8; stride * height as usize];

    // Frames overlap by half, so each half-frame column of the result only
    // involves two neighbouring frames and they can be blended as they arrive.
    let mask: Vec<f32> = (0..half)
        .map(|x| {
            let t = ((x as f32 + 0.5) / (half as f32 * 0.6)).min(1.0);
            t * t * (3.0 - 2.0 * t)
        })
        .collect();
    let mut previous: Option<RgbaImage> = None;
    for i in 0..=layout.frames {
        let current = if i < layout.frames {
            let view = View::panorama_frame(i as f32 * layout.step, tilt, fov);
            Some(renderer.render(photo, circle, image_rotation, &view, layout.frame_width, height)?)
        } else {
            None
        };
        let row_bytes = layout.frame_width as usize * 4;
        out.par_chunks_exact_mut(stride).enumerate().for_each(|(y, row)| {
            let target = &mut row[i as usize * half * 4..][..half * 4];
            let left = previous.as_ref().map(|f| &f.as_raw()[y * row_bytes + half * 4..][..half * 4]);
            let right = current.as_ref().map(|f| &f.as_raw()[y * row_bytes..][..half * 4]);
            match (left, right) {
                (Some(a), Some(b)) => blend(target, a, b, &mask),
                (Some(a), None) | (None, Some(a)) => target.copy_from_slice(a),
                (None, None) => {}
            }
        });
        previous = current;
    }
    let image = RgbaImage::from_raw(layout.width(), height, out).ok_or("Incomplete panorama")?;
    Ok(crop_black_ends(image))
}

/// Cross-fades from `a` to `b` in linear light.
fn blend(target: &mut [u8], a: &[u8], b: &[u8], mask: &[f32]) {
    for (x, &m) in mask.iter().enumerate() {
        for c in x * 4..x * 4 + 3 {
            target[c] = to_srgb(TO_LINEAR[a[c] as usize] * (1.0 - m) + TO_LINEAR[b[c] as usize] * m);
        }
        target[x * 4 + 3] = 255;
    }
}

fn crop_black_ends(image: RgbaImage) -> RgbaImage {
    let (width, height) = image.dimensions();
    let bright = |x: u32| {
        let mut sum = [0.0f64; 3];
        for y in 0..height {
            let p = image.get_pixel(x, y);
            for (s, v) in sum.iter_mut().zip(p.0) {
                *s += TO_LINEAR[v as usize] as f64;
            }
        }
        let mean = sum.map(|s| to_srgb((s / height as f64) as f32) as f32 / 255.0);
        0.2126 * mean[0] + 0.7152 * mean[1] + 0.0722 * mean[2] > BLACK
    };
    let left = (0..width / 2).find(|&x| bright(x)).unwrap_or(0);
    let right = (width / 2..width).rev().find(|&x| bright(x)).map_or(width, |x| x + 1);
    if (left, right) == (0, width) || right - left < 100 {
        return image;
    }
    image::imageops::crop_imm(&image, left, 0, right - left, height).to_image()
}

static TO_LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let v = i as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    })
});

/// Linear light to an sRGB byte, through a table fine enough to be exact to
/// within one level.
fn to_srgb(v: f32) -> u8 {
    static TABLE: LazyLock<Vec<u8>> = LazyLock::new(|| {
        (0..=16384)
            .map(|i| {
                let v = i as f32 / 16384.0;
                let s = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
                (s * 255.0).round() as u8
            })
            .collect()
    });
    TABLE[(v.clamp(0.0, 1.0) * 16384.0).round() as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_bytes_survive_a_round_trip() {
        for i in 0..=255u8 {
            assert_eq!(to_srgb(TO_LINEAR[i as usize]), i);
        }
    }

    #[test]
    fn sweep_covers_the_whole_half_turn() {
        for fov in [10.0, 30.0, 45.0, 80.0] {
            let l = Layout::new(fov, 1000);
            let last = (l.frames - 1) as f32 * l.step;
            assert!(last <= std::f32::consts::PI + 1e-2 && last + l.step > std::f32::consts::PI);
        }
    }

    #[test]
    fn huge_panoramas_are_limited() {
        let h = full_height(16000, 10.0, 16384);
        assert!(Layout::new(10.0, h).width() as f32 <= MAX_WIDTH * 1.01);
        assert_eq!(full_height(900, 30.0, 16384), 332);
    }

    #[test]
    fn black_ends_are_cropped() {
        let img = RgbaImage::from_fn(400, 10, |x, _| {
            image::Rgba(if (50..300).contains(&x) { [200, 200, 200, 255] } else { [0, 0, 0, 255] })
        });
        assert_eq!(crop_black_ends(img).dimensions(), (250, 10));
        let black = RgbaImage::from_pixel(400, 10, image::Rgba([0, 0, 0, 255]));
        assert_eq!(crop_black_ends(black).dimensions(), (400, 10));
    }
}
