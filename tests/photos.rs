//! Real-world photos: every format, rotation tags, and large files.

use fisheye_processor::geometry::Projection;
use fisheye_processor::metadata::Metadata;
use fisheye_processor::render::Renderer;
use fisheye_processor::settings::{Mode, Settings};
use fisheye_processor::{export, import};
use image::{Rgba, RgbaImage};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn folder(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// Red on the left, blue on the right.
fn two_colours() -> RgbaImage {
    RgbaImage::from_fn(320, 160, |x, _| Rgba(if x < 160 { [230, 20, 20, 255] } else { [20, 20, 230, 255] }))
}

fn is_red(p: &Rgba<u8>) -> bool {
    p.0[0] > 180 && p.0[2] < 80
}

#[cfg(target_os = "macos")]
#[test]
fn every_format_loads() {
    let folder = folder("formats");
    let png = folder.join("photo.png");
    export::save(&two_colours(), export::Format::Png, None, &png).unwrap();
    for (format, extension) in [("jpeg", "jpg"), ("tiff", "tiff"), ("gif", "gif"), ("bmp", "bmp"), ("heic", "heic"), ("jp2", "jp2")] {
        let path = folder.join("photo").with_extension(extension);
        let done = std::process::Command::new("sips")
            .args(["-s", "format", format]).arg(&png).arg("--out").arg(&path).output().unwrap();
        assert!(done.status.success() && path.exists(), "sips could not make a {format}");
        let photo = import::load(&path).unwrap();
        assert_eq!(photo.dimensions(), (320, 160), "{format}");
        assert!(is_red(photo.get_pixel(40, 80)) && !is_red(photo.get_pixel(280, 80)), "{format}");
        assert!(import::EXTENSIONS.contains(&extension));
    }
}

/// These files were made from `two_colours` on a Mac.
#[test]
fn ready_made_photos_load() {
    for extension in ["jpg", "tiff", "gif", "bmp", "jp2"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/formats/photo");
        let photo = import::load(&path.with_extension(extension)).unwrap();
        assert_eq!(photo.dimensions(), (320, 160), "{extension}");
        assert!(is_red(photo.get_pixel(40, 80)) && !is_red(photo.get_pixel(280, 80)), "{extension}");
        assert!(import::EXTENSIONS.contains(&extension));
    }
}

#[cfg(not(target_os = "macos"))]
#[test]
fn heic_is_explained() {
    let path = folder("heic").join("photo.HEIC");
    std::fs::write(&path, "x").unwrap();
    assert!(import::load(&path).unwrap_err().contains("Convert it to JPEG"));
}

#[test]
fn rotation_tag_is_applied() {
    let mut jpeg = export::encode(&two_colours(), export::Format::Jpeg(95), None).unwrap();
    // Exif block holding only "orientation = 6": turn clockwise to display.
    let mut exif = b"\xFF\xE1\x00\x22Exif\0\0MM\0\x2A\0\0\0\x08\0\x01".to_vec();
    exif.extend(b"\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0");
    jpeg.splice(2..2, exif);
    let path = folder("rotation").join("photo.jpg");
    std::fs::write(&path, jpeg).unwrap();
    let photo = import::load(&path).unwrap();
    assert_eq!(photo.dimensions(), (160, 320));
    assert!(is_red(photo.get_pixel(80, 40)) && !is_red(photo.get_pixel(80, 280)));
}

#[test]
fn transparent_areas_become_black() {
    let path = folder("transparent").join("photo.png");
    RgbaImage::from_pixel(8, 8, Rgba([255, 255, 255, 0])).save(&path).unwrap();
    assert_eq!(import::load(&path).unwrap().get_pixel(4, 4), &Rgba([0, 0, 0, 255]));
}

#[test]
fn large_photo_exports_at_full_resolution() {
    let pixels = RgbaImage::from_fn(6000, 4000, |x, y| Rgba([(x / 24) as u8, (y / 16) as u8, 120, 255]));
    let renderer = Renderer::new().unwrap();
    let start = Instant::now();
    let photo = renderer.upload(&pixels);
    println!("upload: {:?}", start.elapsed());

    let straight = Settings { projection: Projection::Straight, roll: 5.0, ..Default::default() };
    let start = Instant::now();
    let image = straight.render_export(&renderer, &photo, None).unwrap();
    println!("straight camera {:?}: {:?}", image.dimensions(), start.elapsed());
    assert_eq!(image.dimensions(), (6000, 4500));

    let camera = Settings { correct: true, ..Default::default() };
    let start = Instant::now();
    let image = camera.render_export(&renderer, &photo, None).unwrap();
    println!("corrected camera {:?}: {:?}", image.dimensions(), start.elapsed());
    assert_eq!(image.dimensions(), (6000, 4500));

    for fov in [10.0, 30.0, 80.0] {
        let settings = Settings { mode: Mode::Panorama, panorama_fov: fov, ..Default::default() };
        let start = Instant::now();
        let image = settings.render_export(&renderer, &photo, None).unwrap();
        println!("panorama {fov} {:?}: {:?}", image.dimensions(), start.elapsed());
        assert!(image.height() > 2100 && image.width() <= 40_500);
        if fov == 10.0 {
            // The widest result still has to fit in a JPEG.
            let start = Instant::now();
            export::encode(&image, export::Format::Jpeg(90), None).unwrap();
            println!("jpeg: {:?}", start.elapsed());
        }
    }
}

/// A JPEG that says when, with what and where it was taken.
fn photo_with_details(path: &Path, size: (u32, u32)) {
    use exif::{Field, In, Rational, Tag, Value};
    let field = |tag, value| Field { tag, ifd_num: In::PRIMARY, value };
    let text = |t: &str| Value::Ascii(vec![t.as_bytes().to_vec()]);
    let degrees = |d| Value::Rational(vec![Rational { num: d, denom: 1 }; 3]);
    let fields = [
        field(Tag::Model, text("Test Camera")),
        field(Tag::DateTimeOriginal, text("2026:12:31 10:00:00")),
        field(Tag::Orientation, Value::Short(vec![1])),
        field(Tag::GPSLatitudeRef, text("N")),
        field(Tag::GPSLatitude, degrees(45)),
    ];
    let mut writer = exif::experimental::Writer::new();
    fields.iter().for_each(|f| writer.push_field(f));
    let mut block = std::io::Cursor::new(Vec::new());
    writer.write(&mut block, false).unwrap();
    let image = RgbaImage::from_pixel(size.0, size.1, Rgba([90, 120, 60, 255]));
    export::save(&image, export::Format::Jpeg(90), Some(block.into_inner()), path).unwrap();
}

fn tags(path: &Path) -> Vec<exif::Tag> {
    let file = std::fs::File::open(path).unwrap();
    let exif = exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file)).unwrap();
    exif.fields().map(|f| f.tag).collect()
}

#[test]
fn details_are_kept_and_location_is_optional() {
    use exif::Tag;
    let folder = folder("details");
    let original = folder.join("original.jpg");
    photo_with_details(&original, (64, 48));
    let details = Metadata::read(&original);
    assert!(details.has_location());
    let image = import::load(&original).unwrap();
    for (format, name) in [(export::Format::Jpeg(90), "out.jpg"), (export::Format::Png, "out.png")] {
        for location in [false, true] {
            let path = folder.join(name);
            export::save(&image, format, details.to_exif(location), &path).unwrap();
            let tags = tags(&path);
            assert!(tags.contains(&Tag::Model) && tags.contains(&Tag::DateTimeOriginal), "{tags:?}");
            assert!(!tags.contains(&Tag::Orientation));
            assert_eq!(tags.contains(&Tag::GPSLatitude), location, "{name}");
            assert_eq!(import::load(&path).unwrap().dimensions(), (64, 48));
        }
    }
    let png = folder.join("plain.png");
    export::save(&image, export::Format::Png, None, &png).unwrap();
    assert!(Metadata::read(&png).to_exif(true).is_none());
}

#[test]
fn shrinking_leaves_no_dots() {
    let renderer = Renderer::new().unwrap();
    for side in [900, 3000] {
        let photo = renderer.upload(&RgbaImage::from_pixel(side, side, Rgba([200, 200, 200, 255])));
        for (height, rotation) in [(50, [0.0; 2]), (50, [0.3, 0.3]), (120, [-0.2, 0.3]), (375, [0.3, -0.1])] {
            let settings = Settings { rotation, focal_length: 24.0, ..Default::default() };
            let picture = settings.render_camera(&renderer, &photo, (height * 4 / 3, height)).unwrap();
            let wrong = picture.pixels().filter(|p| p.0[0].abs_diff(200) > 2).count();
            assert_eq!(wrong, 0, "{side} shrunk to {height}, aimed at {rotation:?}");
        }
    }
}
