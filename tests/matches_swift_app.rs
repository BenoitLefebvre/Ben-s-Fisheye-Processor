//! Compares the renderer with images produced by the original Swift app's code
//! from `fixtures/source.png`. The panorama references were made with the Swift
//! scene's directional light off, because it brightened one side of the photo.

use fisheye_processor::correction::{self, Distortion};
use fisheye_processor::geometry::{Circle, Fisheye, Lens, Projection, View};
use fisheye_processor::render::{Photo, Renderer};
use fisheye_processor::{import, panorama};
use image::{RgbaImage, imageops};
use std::path::PathBuf;

fn fixture(name: &str) -> RgbaImage {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    import::load(&path).unwrap()
}

fn setup() -> (Renderer, Photo, Circle) {
    let renderer = Renderer::new().unwrap();
    let photo = renderer.upload(&fixture("source.png"));
    (renderer, photo, Circle::for_image(900, 600))
}

fn fisheye(circle: Circle, rotation: f32) -> Fisheye {
    Fisheye { circle, lens: Lens::Equidistant, rotation }
}

/// Mean difference per channel, in levels out of 255.
fn difference(a: &RgbaImage, b: &RgbaImage) -> f64 {
    assert_eq!(a.dimensions(), b.dimensions());
    let sum: u64 = a.pixels().zip(b.pixels())
        .map(|(p, q)| (0..3).map(|c| p.0[c].abs_diff(q.0[c]) as u64).sum::<u64>())
        .sum();
    sum as f64 / (a.width() * a.height() * 3) as f64
}

fn check(name: &str, ours: &RgbaImage, limit: f64) {
    let mut reference = fixture(name);
    if reference.dimensions() != ours.dimensions() {
        reference = imageops::resize(&reference, ours.width(), ours.height(), imageops::FilterType::Triangle);
    }
    let diff = difference(ours, &reference);
    let mirrored = difference(&imageops::flip_horizontal(ours), &reference);
    println!("{name}: {diff:.2} (mirrored: {mirrored:.2})");
    assert!(diff < limit, "{name} differs by {diff:.2}");
    assert!(mirrored > diff * 3.0, "the comparison would not notice a mirrored image");
}

#[test]
fn virtual_camera() {
    let (renderer, photo, circle) = setup();
    for (name, rotation, focal, spin, w, h) in [
        ("vc_a.png", [0.0, 0.0], 24.0, 0.0, 1280, 960),
        ("vc_b.png", [0.5, 0.3], 24.0, 0.0, 1280, 960),
        ("vc_c.png", [-0.3, 0.6], 35.0, 30.0, 960, 1280),
    ] {
        let view = View::virtual_camera(Projection::Natural, rotation, 0.0, focal);
        check(name, &renderer.render(&photo, fisheye(circle, spin), &view, w, h).unwrap(), 2.0);
    }
}

#[test]
fn hemisphere_view() {
    let (renderer, photo, circle) = setup();
    let view = View::hemisphere([0.5, 0.3]);
    check("hemi_b.png", &renderer.render(&photo, fisheye(circle, 30.0), &view, 368, 300).unwrap(), 2.0);
}

#[test]
fn panorama_frames() {
    let (renderer, photo, circle) = setup();
    for (name, index, fov, spin) in [("frame_a_20.png", 20.0, 30.0f32, 0.0), ("frame_b_5.png", 5.0, 60.0, 20.0)] {
        let step = ((fov.to_radians() / 2.0).tan() * 93.0 / 332.0).atan();
        let view = View::panorama_frame(index * step, 0.0, fov);
        check(name, &renderer.render(&photo, fisheye(circle, spin), &view, 93, 332).unwrap(), 2.0);
    }
}

#[test]
fn stitched_panorama() {
    let (renderer, photo, circle) = setup();
    for (name, fov, spin) in [("pano_a.png", 30.0, 0.0), ("pano_b.png", 60.0, 20.0)] {
        let height = panorama::full_height(900, fov, renderer.max_size());
        let ours = panorama::render(&renderer, &photo, fisheye(circle, spin), 0.0, fov, height).unwrap();
        println!("{name}: {:?} vs {:?}", ours.dimensions(), fixture(name).dimensions());
        assert_eq!(ours.height(), 332);
        check(name, &ours, 5.0);
    }
}

#[test]
fn rectilinear_correction() {
    let ours = correction::apply(&fixture("source.png"), Distortion { k1: 0.1, k2: 0.02 }, 1.0);
    check("rect.png", &ours, 1.0);
}
