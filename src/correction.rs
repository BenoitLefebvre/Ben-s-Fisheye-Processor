//! "AI Rectilinear Processing": estimates lens distortion from the rectangles
//! Apple's Vision framework finds in the picture, then bends the picture back.

use image::RgbaImage;
use rayon::prelude::*;

pub const STRENGTH_MIN: f32 = -0.5;
pub const STRENGTH_MAX: f32 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Distortion {
    pub k1: f64,
    pub k2: f64,
}

type Corner = [f64; 2];

/// Estimates the distortion of a rendered view with this angle of view.
pub fn analyze(image: &RgbaImage, angle_of_view: f32) -> Distortion {
    estimate(&find_rectangles(image), image.dimensions(), angle_of_view as f64)
}

/// `rectangles` hold normalised corners: top left, top right, bottom left,
/// bottom right.
fn estimate(rectangles: &[[Corner; 4]], size: (u32, u32), angle_of_view: f64) -> Distortion {
    let fov_factor = angle_of_view / 60.0;
    if rectangles.is_empty() {
        let k1 = (0.04 * fov_factor).clamp(0.02, 0.12);
        return Distortion { k1, k2: k1 * 0.2 };
    }
    let total: f64 = rectangles.iter().map(|r| curvature(r, size)).sum();
    let average = total / rectangles.len() as f64;
    let multiplier = match average {
        a if a < 0.05 => 0.3,
        a if a < 0.15 => 0.6,
        a if a < 0.30 => 1.0,
        _ => 1.5,
    };
    let k1 = (average * multiplier * fov_factor).clamp(0.01, 0.20);
    Distortion { k1, k2: k1 * 0.25 }
}

/// How far a rectangle's opposite sides are from equal length, weighted by its
/// distance from the centre.
fn curvature(rectangle: &[Corner; 4], (width, height): (u32, u32)) -> f64 {
    let (w, h) = (width as f64, height as f64);
    let [tl, tr, bl, br] = rectangle.map(|[x, y]| [x * w, y * h]);
    let distance = |a: Corner, b: Corner| (a[0] - b[0]).hypot(a[1] - b[1]);
    let center = [w / 2.0, h / 2.0];
    let mean = [tl, tr, bl, br].iter().map(|&p| distance(p, center)).sum::<f64>() / 4.0;
    let uneven = |a: f64, b: f64| (a - b).abs() / a.max(b).max(1e-9);
    (uneven(distance(tl, tr), distance(bl, br)) + uneven(distance(tl, bl), distance(tr, br)))
        * mean
        / distance([0.0, 0.0], center)
}

#[cfg(target_os = "macos")]
fn find_rectangles(image: &RgbaImage) -> Vec<[Corner; 4]> {
    use objc2::{AnyThread as _, rc::autoreleasepool};
    use objc2_foundation::{NSArray, NSData, NSDictionary};
    use objc2_vision::{VNDetectRectanglesRequest, VNImageRequestHandler, VNRequest};

    let Ok(png) = crate::export::encode(image, crate::export::Format::Png, None) else {
        return Vec::new();
    };
    autoreleasepool(|_| unsafe {
        let request = VNDetectRectanglesRequest::new();
        request.setMaximumObservations(10);
        request.setMinimumConfidence(0.5);
        request.setMinimumAspectRatio(0.3);
        let handler = VNImageRequestHandler::initWithData_options(
            VNImageRequestHandler::alloc(),
            &NSData::with_bytes(&png),
            &NSDictionary::new(),
        );
        let requests: [&VNRequest; 1] = [&request];
        if handler.performRequests_error(&NSArray::from_slice(&requests)).is_err() {
            return Vec::new();
        }
        let Some(found) = request.results() else { return Vec::new() };
        found
            .iter()
            .map(|r| {
                [r.topLeft(), r.topRight(), r.bottomLeft(), r.bottomRight()].map(|p| [p.x, p.y])
            })
            .collect()
    })
}

/// Without Vision the estimate relies on the angle of view alone.
#[cfg(not(target_os = "macos"))]
fn find_rectangles(_image: &RgbaImage) -> Vec<[Corner; 4]> {
    Vec::new()
}

/// Bends the picture by `distortion` times `strength`.
pub fn apply(source: &RgbaImage, distortion: Distortion, strength: f32) -> RgbaImage {
    let k1 = distortion.k1 * strength as f64;
    let k2 = distortion.k2 * strength as f64;
    let (width, height) = source.dimensions();
    let (w, h) = (width as usize, height as usize);
    let (cx, cy) = (width as f64 / 2.0, height as f64 / 2.0);
    let input = source.as_raw();
    let mut out = RgbaImage::new(width, height);
    out.par_chunks_exact_mut(w * 4).enumerate().for_each(|(y, row)| {
        let ny = (y as f64 - cy) / cy;
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let nx = (x as f64 - cx) / cx;
            let r2 = nx * nx + ny * ny;
            let scale = 1.0 / (1.0 + k1 * r2 + k2 * r2 * r2).max(0.1);
            let (sx, sy) = (cx + nx * scale * cx, cy + ny * scale * cy);
            if sx < 0.0 || sy < 0.0 || sx >= (w - 1) as f64 || sy >= (h - 1) as f64 {
                // The last row and column have no neighbour to blend with, but
                // are still part of the picture.
                let inside = sx >= 0.0 && sy >= 0.0 && sx < w as f64 && sy < h as f64;
                let i = (sy.max(0.0) as usize * w + sx.max(0.0) as usize) * 4;
                pixel.copy_from_slice(if inside { &input[i..i + 4] } else { &[0, 0, 0, 255] });
                continue;
            }
            let (x0, y0) = (sx as usize, sy as usize);
            let (fx, fy) = (sx - x0 as f64, sy - y0 as f64);
            let i = (y0 * w + x0) * 4;
            for (c, value) in pixel.iter_mut().enumerate() {
                let at = |offset: usize| input[i + offset + c] as f64;
                *value = (at(0) * (1.0 - fx) * (1.0 - fy)
                    + at(4) * fx * (1.0 - fy)
                    + at(w * 4) * (1.0 - fx) * fy
                    + at(w * 4 + 4) * fx * fy)
                    .round() as u8;
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_rectangles_the_angle_of_view_decides() {
        let d = estimate(&[], (100, 100), 60.0);
        assert!((d.k1 - 0.04).abs() < 1e-12 && (d.k2 - 0.008).abs() < 1e-12);
        assert_eq!(estimate(&[], (100, 100), 10.0).k1, 0.02);
    }

    #[test]
    fn a_true_rectangle_needs_the_least_correction() {
        let square = [[0.2, 0.8], [0.8, 0.8], [0.2, 0.2], [0.8, 0.2]];
        assert_eq!(estimate(&[square], (100, 100), 60.0).k1, 0.01);
        let skewed = [[0.4, 0.8], [0.6, 0.8], [0.1, 0.2], [0.9, 0.2]];
        assert_eq!(estimate(&[skewed], (100, 100), 60.0).k1, 0.20);
    }

    #[test]
    fn zero_strength_changes_nothing() {
        let img = RgbaImage::from_fn(40, 30, |x, y| image::Rgba([x as u8 * 6, y as u8 * 8, 9, 255]));
        assert_eq!(apply(&img, Distortion { k1: 0.1, k2: 0.02 }, 0.0), img);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn vision_finds_a_plain_rectangle() {
        let img = RgbaImage::from_fn(640, 480, |x, y| {
            let inside = (160..480).contains(&x) && (120..360).contains(&y);
            image::Rgba(if inside { [255, 255, 255, 255] } else { [20, 20, 20, 255] })
        });
        let found = find_rectangles(&img);
        assert!(!found.is_empty());
        assert!((found[0][0][0] - 0.25).abs() < 0.03, "{found:?}");
    }
}
