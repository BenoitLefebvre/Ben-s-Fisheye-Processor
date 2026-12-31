//! Compares pictures of a known scene with what an ideal camera would see.

use fisheye_processor::geometry::*;
use fisheye_processor::render::Renderer;
use image::RgbaImage;
use rayon::prelude::*;

type V = [f32; 3];
const PHOTO: u32 = 2000;

/// A house front seen from the street, in dome directions: +Y is the sky and
/// +X the bottom of the photo.
fn scene([x, y, z]: V) -> [f32; 3] {
    if x <= 1e-6 {
        return [150.0, 190.0, 235.0];
    }
    let (along, high) = (z / x * 7.0, y / x * 7.0 + 1.6);
    if high > 13.0 {
        return [150.0, 190.0, 235.0];
    }
    let (a, b) = (along.rem_euclid(2.0), high.rem_euclid(3.0));
    if (0.5..1.5).contains(&a) && (0.8..2.3).contains(&b) {
        [40.0, 50.0, 70.0]
    } else if a < 0.15 || b < 0.15 {
        [250.0, 250.0, 240.0]
    } else {
        [200.0, 120.0, 90.0]
    }
}

/// Averages 4 x 4 samples in each pixel, in linear light.
fn draw(width: u32, height: u32, colour: impl Fn(f32, f32) -> [f32; 3] + Sync) -> RgbaImage {
    let mut out = RgbaImage::new(width, height);
    out.par_chunks_exact_mut(width as usize * 4).enumerate().for_each(|(y, row)| {
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let mut sum = [0.0f32; 3];
            for i in 0..16 {
                let at = |v: usize, i: usize| v as f32 + (i as f32 + 0.5) / 4.0;
                let c = colour(at(x, i % 4), at(y, i / 4));
                (0..3).for_each(|k| sum[k] += (c[k] / 255.0).powf(2.2) / 16.0);
            }
            let [r, g, b] = sum.map(|v| (v.powf(1.0 / 2.2) * 255.0).round() as u8);
            pixel.copy_from_slice(&[r, g, b, 255]);
        }
    });
    out
}

fn photo(lens: Lens) -> RgbaImage {
    let middle = PHOTO as f32 / 2.0;
    draw(PHOTO, PHOTO, |x, y| {
        let (u, v) = ((x - middle) / middle, (y - middle) / middle);
        let r = u.hypot(v);
        if r > 1.0 {
            return [0.0; 3];
        }
        // Undo the lens by bisection, independent of the shader's formulas.
        let (mut low, mut high) = (0.0, std::f32::consts::FRAC_PI_2);
        for _ in 0..24 {
            let angle = (low + high) / 2.0;
            if lens.radius(angle) < r { low = angle } else { high = angle }
        }
        let (s, c) = low.sin_cos();
        scene([v / r.max(1e-6) * s, c, u / r.max(1e-6) * s])
    })
}

/// Mean difference in levels, away from the photo's very edge.
fn error(a: &RgbaImage, b: &RgbaImage) -> f64 {
    let rows = a.height() * 97 / 100;
    let mut sum = 0u64;
    for (x, y, p) in a.enumerate_pixels().filter(|p| p.1 < rows) {
        sum += (0..3).map(|c| p.0[c].abs_diff(b.get_pixel(x, y).0[c]) as u64).sum::<u64>();
    }
    sum as f64 / (a.width() * rows * 3) as f64
}

#[test]
fn the_edge_on_the_border_looks_like_an_ideal_shift_lens() {
    let (width, height) = (1200, 900);
    let renderer = Renderer::new().unwrap();
    let circle = Circle { center: [PHOTO as f32 / 2.0; 2], radius: PHOTO as f32 / 2.0 };
    let view = View::sliding(EdgeAim::new(Side::Bottom), 0.0, 24.0, 4.0 / 3.0);
    // Facing the house squarely, with the horizon on the lower border.
    let t = (angle_of_view(24.0).to_radians() / 2.0).tan();
    let ideal = draw(width, height, |x, y| {
        let across = (x / width as f32 * 2.0 - 1.0) * t * 4.0 / 3.0;
        scene([1.0, (2.0 - 2.0 * y / height as f32) * t, across])
    });
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-output/edges");
    std::fs::create_dir_all(&folder).unwrap();
    ideal.save(folder.join("ideal.png")).unwrap();
    for lens in Lens::ALL {
        let photo = photo(lens);
        photo.save(folder.join(format!("photo-{lens:?}.png"))).unwrap();
        let photo = renderer.upload(&photo);
        let render = |lens| {
            let fisheye = Fisheye { circle, lens, rotation: 0.0 };
            renderer.render(&photo, fisheye, &view, width, height).unwrap()
        };
        let right = render(lens);
        right.save(folder.join(format!("{lens:?}.png"))).unwrap();
        let wrong = if lens == Lens::Equidistant { Lens::Equisolid } else { Lens::Equidistant };
        let (right, wrong) = (error(&right, &ideal), error(&render(wrong), &ideal));
        println!("{lens:?}: {right:.2}, with the wrong lens {wrong:.2}");
        assert!(right < 3.0 && wrong > right * 5.0, "{lens:?}: {right:.2} and {wrong:.2}");
    }
}
