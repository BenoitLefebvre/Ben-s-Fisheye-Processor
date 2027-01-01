//! Compares pictures of a known scene with what an ideal camera would see.

use fisheye_processor::geometry::*;
use fisheye_processor::level::{self, Pointed};
use fisheye_processor::render::Renderer;
use fisheye_processor::settings::Settings;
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

/// What a fisheye lens covering this many degrees sees.
fn photo(lens: Lens, covers: f32, scene: impl Fn(V) -> [f32; 3] + Sync) -> RgbaImage {
    let half = lens.half_angle(covers);
    // Undo the lens by bisection, independent of the shader's formulas.
    const STEPS: usize = 20_000;
    let angles: Vec<f32> = (0..=STEPS)
        .map(|i| {
            let (mut low, mut high) = (0.0, half);
            for _ in 0..24 {
                let angle = (low + high) / 2.0;
                if lens.radius(angle, half) < i as f32 / STEPS as f32 { low = angle } else { high = angle }
            }
            low
        })
        .collect();
    let middle = PHOTO as f32 / 2.0;
    draw(PHOTO, PHOTO, |x, y| {
        let (u, v) = ((x - middle) / middle, (y - middle) / middle);
        let r = u.hypot(v);
        if r > 1.0 {
            return [0.0; 3];
        }
        let at = r * STEPS as f32;
        let i = (at as usize).min(STEPS - 1);
        let (s, c) = (angles[i] + (angles[i + 1] - angles[i]) * (at - i as f32)).sin_cos();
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
    let view = View::sliding(EdgeAim::new(Side::Bottom), 0.0, 73.7, 4.0 / 3.0);
    // Facing the house squarely, with the horizon on the lower border.
    let t = (73.7f32.to_radians() / 2.0).tan();
    let ideal = draw(width, height, |x, y| {
        let across = (x / width as f32 * 2.0 - 1.0) * t * 4.0 / 3.0;
        scene([1.0, (2.0 - 2.0 * y / height as f32) * t, across])
    });
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-output/edges");
    std::fs::create_dir_all(&folder).unwrap();
    ideal.save(folder.join("ideal.png")).unwrap();
    let wide = [Lens::Equidistant, Lens::Equisolid, Lens::Stereographic].map(|lens| (lens, 220.0));
    for (lens, covers) in Lens::ALL.map(|lens| (lens, 180.0)).into_iter().chain(wide) {
        let photo = photo(lens, covers, scene);
        photo.save(folder.join(format!("photo-{lens:?}-{covers}.png"))).unwrap();
        let photo = renderer.upload(&photo);
        let render = |lens, covers| {
            let fisheye = Fisheye { circle, lens, covers, rotation: 0.0 };
            renderer.render(&photo, fisheye, &view, width, height).unwrap()
        };
        let right = render(lens, covers);
        right.save(folder.join(format!("{lens:?}-{covers}.png"))).unwrap();
        let wrong = if covers != 180.0 {
            render(lens, 180.0)
        } else if lens == Lens::Equidistant {
            render(Lens::Equisolid, covers)
        } else {
            render(Lens::Equidistant, covers)
        };
        let (right, wrong) = (error(&right, &ideal), error(&wrong, &ideal));
        println!("{lens:?} {covers}: {right:.2}, with the wrong lens {wrong:.2}");
        assert!(right < 3.0 && wrong > right * 5.0, "{lens:?} {covers}: {right:.2} and {wrong:.2}");
    }
}

/// Turns a direction around the axis from one direction to another, by an angle
/// in degrees.
fn tilt(v: V, from: V, to: V, degrees: f32) -> V {
    let (s, c) = degrees.to_radians().sin_cos();
    let (a, b) = (dot(v, from), dot(v, to));
    std::array::from_fn(|i| v[i] + from[i] * (a * c - b * s - a) + to[i] * (a * s + b * c - b))
}

#[test]
fn finds_which_way_is_up() {
    let (x, y, z) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    // The scene has the sky at +Y, as when pointing up; turned, it is ahead.
    for (pointed, held) in [(Pointed::Up, 0.0), (Pointed::Ahead, 90.0)] {
        for (lean, turn) in [(0.0, 0.0), (12.0, 7.0), (-20.0, 15.0)] {
            for (lens, covers) in [(Lens::Equisolid, 180.0), (Lens::Equidistant, 210.0)] {
                // From the photo's directions to the scene's.
                let to_scene = |v: V| tilt(tilt(v, y, z, turn), x, y, lean - held);
                let photo = photo(lens, covers, |v| scene(to_scene(v)));
                let circle = Circle { center: [PHOTO as f32 / 2.0; 2], radius: PHOTO as f32 / 2.0 };
                let fisheye = Fisheye { circle, lens, covers, rotation: 0.0 };
                let found = level::find(&level::prepare(&photo), PHOTO, fisheye, pointed);
                let found = found.unwrap_or_else(|| panic!("{pointed:?} {lean} {turn} {lens:?}: nothing found"));
                let off = dot(normalize(to_scene(found)), y).clamp(-1.0, 1.0).acos().to_degrees();
                println!("{pointed:?} {lean} {turn} {lens:?}: {off:.2} degrees off");
                assert!(off < 0.3, "{pointed:?} {lean} {turn} {lens:?}: {off}");
            }
        }
    }
    let noise = RgbaImage::from_fn(PHOTO, PHOTO, |x, y| {
        let v = (x.wrapping_mul(2654435761) ^ y.wrapping_mul(974711)).wrapping_mul(1597334677) >> 24;
        image::Rgba([v as u8, v as u8, v as u8, 255])
    });
    let circle = Circle::for_image(PHOTO, PHOTO);
    let fisheye = Fisheye { circle, lens: Lens::Equisolid, covers: 180.0, rotation: 0.0 };
    for pointed in Pointed::ALL {
        assert_eq!(level::find(&level::prepare(&noise), PHOTO, fisheye, pointed), None);
    }
}

/// Shows what is found in real photos, given in PHOTOS separated by colons:
/// `PHOTOS=a.jpg:b.jpg cargo test --test straight_edges -- --ignored --nocapture`
#[test]
#[ignore = "needs photos"]
fn level_in_real_photos() {
    let renderer = Renderer::new().unwrap();
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-output/level");
    std::fs::create_dir_all(&folder).unwrap();
    for path in std::env::var("PHOTOS").unwrap_or_default().split(':') {
        let path = std::path::Path::new(path);
        let photo = fisheye_processor::import::load(path).unwrap();
        let circle = fisheye_processor::detect::find_circle(&photo).unwrap();
        let fisheye = Fisheye { circle, lens: Lens::Equisolid, covers: 180.0, rotation: 0.0 };
        let (gray, uploaded) = (level::prepare(&photo), renderer.upload(&photo));
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        for pointed in [Pointed::Ahead, Pointed::Up] {
            let start = std::time::Instant::now();
            let found = level::find(&gray, photo.width(), fisheye, pointed);
            let off = found.map(|v| dot(v, pointed.zenith()).acos().to_degrees());
            println!("{name} {pointed:?}: {found:.2?}, {off:.1?} from expected, {:?}", start.elapsed());
            let Some(zenith) = found else { continue };
            for (i, rotation) in [[0.0, 0.0], [-0.7, 0.3], [0.7, -0.3], [0.0, 0.8]].into_iter().enumerate() {
                let settings = Settings { circle: Some(circle), lens: Lens::Equisolid, rotation, zenith, level: true, ..Default::default() };
                let picture = settings.render_camera(&renderer, &uploaded, (640, 480)).unwrap();
                picture.save(folder.join(format!("{name}-{pointed:?}-{i}.png"))).unwrap();
            }
        }
    }
}
