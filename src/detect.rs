//! Finds the fisheye circle: the bright disc on a dark background.

use crate::geometry::{Circle, fit};
use image::RgbaImage;

/// The search runs on a copy this big at most.
const SIZE: u32 = 1000;
/// Corners brighter than this mean the photo has no dark surround.
const DARK: u8 = 48;

type Point = [f32; 2];

/// Returns `None` when no convincing circle is visible, for example when the
/// scene fills the whole photo.
pub fn find_circle(photo: &RgbaImage) -> Option<Circle> {
    let (width, height) = photo.dimensions();
    if width.min(height) < 32 {
        return None;
    }
    let long = width.max(height).min(SIZE) as f32;
    let (w, h) = fit(width as f32 / height as f32, long, long);
    let small = image::imageops::thumbnail(photo, (w as u32).max(1), (h as u32).max(1));
    let circle = find_in(&small)?;
    let scale = width as f32 / small.width() as f32;
    Some(Circle {
        center: circle.center.map(|v| v * scale),
        // Stay just inside the soft edge.
        radius: circle.radius * scale * 0.995,
    })
}

fn find_in(image: &RgbaImage) -> Option<Circle> {
    let (w, h) = image.dimensions();
    let brightness = |x: u32, y: u32| {
        let p = image.get_pixel(x, y).0;
        p[0].max(p[1]).max(p[2])
    };

    // The surround's own brightness, from the darkest two corners: the others
    // may contain a caption or flare.
    let patch = (w.min(h) / 25).max(2);
    let mut corners = [(0, 0), (w - patch, 0), (0, h - patch), (w - patch, h - patch)].map(|(x0, y0)| {
        let mut values: Vec<u8> = (0..patch * patch)
            .map(|i| brightness(x0 + i % patch, y0 + i / patch))
            .collect();
        values.sort_unstable();
        values[values.len() * 9 / 10]
    });
    corners.sort_unstable();
    if corners[1] > DARK {
        return None;
    }
    let threshold = corners[1].saturating_add(14);

    let points = edge_points(w, h, |x, y| brightness(x, y) > threshold);
    let tolerance = (w.min(h) as f32 * 0.005).max(1.5);
    let short = w.min(h) as f32;
    let plausible = |c: &Circle| {
        (short * 0.2..=w.max(h) as f32).contains(&c.radius)
            && (0.0..=w as f32).contains(&c.center[0])
            && (0.0..=h as f32).contains(&c.center[1])
    };
    let near = |c: &Circle, p: &Point| {
        ((p[0] - c.center[0]).hypot(p[1] - c.center[1]) - c.radius).abs() < tolerance
    };

    // Try circles through three random edge points and keep the one most edge
    // points agree with, so flares and dark parts of the scene don't matter.
    if points.len() < 60 {
        return None;
    }
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut pick = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        points[(seed % points.len() as u64) as usize]
    };
    let mut best: Option<(usize, Circle)> = None;
    for _ in 0..600 {
        let Some(circle) = fit_circle(&[pick(), pick(), pick()]).filter(plausible) else { continue };
        let votes = points.iter().filter(|p| near(&circle, p)).count();
        if best.is_none_or(|(most, _)| votes > most) {
            best = Some((votes, circle));
        }
    }
    let (_, mut circle) = best?;
    for _ in 0..4 {
        let agreeing: Vec<Point> = points.iter().filter(|p| near(&circle, p)).copied().collect();
        circle = fit_circle(&agreeing).filter(plausible)?;
    }

    // Convincing only if enough of the edge, all around, agrees.
    let mut directions = [false; 36];
    let mut votes = 0;
    for p in points.iter().filter(|p| near(&circle, p)) {
        let angle = (p[1] - circle.center[1]).atan2(p[0] - circle.center[0]);
        directions[((angle.to_degrees() + 180.0) / 10.0) as usize % 36] = true;
        votes += 1;
    }
    let covered = directions.iter().filter(|&&d| d).count();
    (votes >= 60 && votes * 4 >= points.len() && covered >= 12).then_some(circle)
}

/// The first bright pixel met coming from each side, on every row and column.
fn edge_points(w: u32, h: u32, bright: impl Fn(u32, u32) -> bool) -> Vec<Point> {
    let mut points = Vec::new();
    let mut scan = |length: u32, at: &dyn Fn(u32) -> (u32, u32)| {
        let lit = |i: u32| {
            let (x, y) = at(i);
            bright(x, y)
        };
        // A few lit pixels in a row, to skip noise. Bright at the very border
        // means the circle is cut off there, which says nothing about its edge.
        let first = (0..length.saturating_sub(3)).find(|&i| (i..i + 3).all(&lit));
        if let Some(i) = first.filter(|&i| i > 1) {
            let (x, y) = at(i);
            points.push([x as f32 + 0.5, y as f32 + 0.5]);
        }
    };
    for y in 0..h {
        scan(w, &|i| (i, y));
        scan(w, &|i| (w - 1 - i, y));
    }
    for x in 0..w {
        scan(h, &|i| (x, i));
        scan(h, &|i| (x, h - 1 - i));
    }
    points
}

/// Least-squares circle through three or more points.
fn fit_circle(points: &[Point]) -> Option<Circle> {
    let n = points.len() as f64;
    let mean = |k: usize| points.iter().map(|p| p[k] as f64).sum::<f64>() / n;
    let (mx, my) = (mean(0), mean(1));
    let (mut xx, mut yy, mut xy, mut xz, mut yz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in points {
        let (x, y) = (p[0] as f64 - mx, p[1] as f64 - my);
        let z = x * x + y * y;
        xx += x * x;
        yy += y * y;
        xy += x * y;
        xz += x * z;
        yz += y * z;
    }
    let determinant = 2.0 * (xx * yy - xy * xy);
    if determinant.abs() < 1e-6 {
        return None;
    }
    let cx = (xz * yy - yz * xy) / determinant;
    let cy = (yz * xx - xz * xy) / determinant;
    Some(Circle {
        center: [(cx + mx) as f32, (cy + my) as f32],
        radius: (cx * cx + cy * cy + (xx + yy) / n).sqrt() as f32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// A noisy scene inside a circle on a nearly black surround.
    fn fisheye(size: (u32, u32), circle: Circle, scene: impl Fn(u32, u32) -> u8) -> RgbaImage {
        RgbaImage::from_fn(size.0, size.1, |x, y| {
            let d = (x as f32 - circle.center[0]).hypot(y as f32 - circle.center[1]);
            let noise = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)) % 9;
            let v = if d < circle.radius { scene(x, y) } else { 4 };
            Rgba([v.saturating_add(noise as u8), v, v / 2, 255])
        })
    }

    fn assert_close(found: Option<Circle>, real: Circle) {
        let c = found.expect("no circle found");
        let limit = real.radius * 0.012;
        assert!(
            (c.center[0] - real.center[0]).abs() < limit
                && (c.center[1] - real.center[1]).abs() < limit
                && (c.radius - real.radius).abs() < limit,
            "{c:?} instead of {real:?}"
        );
    }

    #[test]
    fn finds_an_off_centre_circle() {
        let real = Circle { center: [1650.0, 940.0], radius: 820.0 };
        assert_close(find_circle(&fisheye((3000, 2000), real, |x, _| 90 + (x / 40) as u8)), real);
    }

    #[test]
    fn finds_a_circle_cut_off_by_the_photo() {
        let real = Circle { center: [1500.0, 1000.0], radius: 1200.0 };
        assert_close(find_circle(&fisheye((3000, 2000), real, |_, y| 60 + (y / 20) as u8)), real);
    }

    #[test]
    fn ignores_flare_and_dark_ground() {
        let real = Circle { center: [1500.0, 1000.0], radius: 900.0 };
        let mut photo = fisheye((3000, 2000), real, |_, y| if y > 1400 { 5 } else { 140 });
        for (x, y) in (100..400).flat_map(|x| (300..500).map(move |y| (x, y))) {
            photo.put_pixel(x, y, Rgba([200, 180, 160, 255]));
        }
        assert_close(find_circle(&photo), real);
    }

    #[test]
    fn does_not_invent_a_circle() {
        let full = RgbaImage::from_fn(900, 600, |x, y| Rgba([(x / 4) as u8, 120, (y / 3) as u8, 255]));
        assert_eq!(find_circle(&full), None);
        assert_eq!(find_circle(&RgbaImage::from_pixel(900, 600, Rgba([0, 0, 0, 255]))), None);
        // A bright rectangle on black.
        let slide = RgbaImage::from_fn(900, 600, |x, y| {
            let inside = (100..800).contains(&x) && (80..520).contains(&y);
            Rgba(if inside { [180, 180, 180, 255] } else { [0, 0, 0, 255] })
        });
        assert_eq!(find_circle(&slide), None);
    }
}
