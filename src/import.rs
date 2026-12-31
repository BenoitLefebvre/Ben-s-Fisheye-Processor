//! Loading photos.

use image::RgbaImage;
use std::path::Path;

#[cfg(target_os = "macos")]
pub const EXTENSIONS: &[&str] =
    &["jpg", "jpeg", "png", "tif", "tiff", "gif", "bmp", "jp2", "j2k", "heic", "heif"];
#[cfg(not(target_os = "macos"))]
pub const EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "tif", "tiff", "gif", "bmp", "jp2", "j2k"];

/// The formats, as shown to people.
pub const FORMATS: &str = if cfg!(target_os = "macos") {
    "JPEG, PNG, HEIC, TIFF, GIF, BMP, JPEG 2000"
} else {
    "JPEG, PNG, TIFF, GIF, BMP, JPEG 2000"
};

/// Reads a photo as upright, opaque sRGB pixels.
pub fn load(path: &Path) -> Result<RgbaImage, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    std::fs::File::open(path).map_err(|e| format!("Could not open “{name}”: {e}"))?;
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if !cfg!(target_os = "macos") && matches!(&*extension, "heic" | "heif") {
        return Err(format!(
            "“{name}” is a HEIC photo, which this app can only read on a Mac. Convert it to JPEG first."
        ));
    }
    decode(path).ok_or_else(|| format!("“{name}” is not an image this app can read."))
}

/// macOS decodes every supported format, applies the photo's rotation tag and
/// converts its colours to sRGB.
#[cfg(target_os = "macos")]
fn decode(path: &Path) -> Option<RgbaImage> {
    use objc2_core_foundation::{
        CFBoolean, CFDictionary, CFNumber, CFString, CFType, CFURL, CGPoint, CGRect, CGSize,
    };
    use objc2_core_graphics::{
        CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, kCGColorSpaceSRGB,
    };
    use objc2_image_io::{
        CGImageSource, kCGImageSourceCreateThumbnailFromImageAlways,
        kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize,
    };

    let url = CFURL::from_file_path(path)?;
    let source = unsafe { CGImageSource::with_url(&url, None) }?;
    // A "thumbnail" with a huge size limit is the full image, turned upright.
    let yes: &CFType = CFBoolean::new(true).as_ref();
    let size = CFNumber::new_i32(1 << 20);
    let keys: [&CFString; 3] = unsafe {
        [
            kCGImageSourceCreateThumbnailFromImageAlways,
            kCGImageSourceCreateThumbnailWithTransform,
            kCGImageSourceThumbnailMaxPixelSize,
        ]
    };
    let options = CFDictionary::<CFString, CFType>::from_slices(&keys, &[yes, yes, size.as_ref()]);
    let picture = unsafe { source.thumbnail_at_index(0, Some(options.as_opaque())) }?;

    let (width, height) = (CGImage::width(Some(&picture)), CGImage::height(Some(&picture)));
    // Opaque black, so transparent areas read as black.
    let mut pixels = image::Rgba([0u8, 0, 0, 255]).0.repeat(width * height);
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    // SAFETY: `pixels` is exactly height rows of width * 4 bytes, and outlives
    // the context, which is dropped at the end of this block.
    unsafe {
        let context = CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )?;
        let rect = CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: CGSize { width: width as f64, height: height as f64 },
        };
        CGContext::draw_image(Some(&context), rect, Some(&picture));
    }
    RgbaImage::from_raw(width as u32, height as u32, pixels)
}

#[cfg(not(target_os = "macos"))]
use portable::decode;

/// Does the same without help from the system. Also built for tests on macOS,
/// to compare the two.
#[cfg(any(test, not(target_os = "macos")))]
mod portable {
    use image::{DynamicImage, ImageDecoder as _, ImageReader, RgbaImage};
    use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
    use std::path::Path;

    pub fn decode(path: &Path) -> Option<RgbaImage> {
        let data = std::fs::read(path).ok()?;
        let (mut pixels, profile) =
            if data.starts_with(b"\0\0\0\x0CjP  ") || data.starts_with(b"\xFF\x4F\xFF\x51") {
                decode_jpeg_2000(&data)?
            } else {
                let mut reader =
                    ImageReader::new(std::io::Cursor::new(&data)).with_guessed_format().ok()?;
                reader.no_limits();
                let mut decoder = reader.into_decoder().ok()?;
                // A photo with damaged extras is still worth showing.
                let orientation = decoder.orientation().ok();
                let profile = decoder.icc_profile().ok().flatten();
                let mut picture = DynamicImage::from_decoder(decoder).ok()?;
                if let Some(orientation) = orientation {
                    picture.apply_orientation(orientation);
                }
                (picture.into_rgba8(), profile)
            };
        if let Some(profile) = profile {
            pixels = to_srgb(&pixels, &profile).unwrap_or(pixels);
        }
        // Transparent areas read as black.
        for pixel in pixels.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            let on_black = |c: u8| ((c as u16 * a as u16 + 127) / 255) as u8;
            pixel.0 = [on_black(r), on_black(g), on_black(b), 255];
        }
        Some(pixels)
    }

    fn decode_jpeg_2000(data: &[u8]) -> Option<(RgbaImage, Option<Vec<u8>>)> {
        use hayro_jpeg2000::{ColorSpace, DecodeSettings, DecoderContext, Image};
        let picture = Image::new(data, &DecodeSettings::default()).ok()?;
        let (width, height) = (picture.width(), picture.height());
        let colours = picture.color_space().num_channels() as usize;
        let channels = colours + picture.has_alpha() as usize;
        let mut context = DecoderContext::default();
        let samples = picture.decode(&mut context).ok()?.data_u8().ok()?;
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for p in samples.chunks_exact(channels) {
            let alpha = if channels > colours { p[colours] } else { 255 };
            pixels.extend(match colours {
                1 => [p[0], p[0], p[0], alpha],
                3 => [p[0], p[1], p[2], alpha],
                _ => return None,
            });
        }
        let profile = match picture.color_space() {
            ColorSpace::Icc { profile, .. } => Some(profile.clone()),
            _ => None,
        };
        Some((RgbaImage::from_raw(width, height, pixels)?, profile))
    }

    /// `None` if the profile is damaged or is not for RGB colours.
    fn to_srgb(pixels: &RgbaImage, profile: &[u8]) -> Option<RgbaImage> {
        let profile = ColorProfile::new_from_slice(profile).ok()?;
        if profile.color_space != DataColorSpace::Rgb {
            return None;
        }
        let srgb = ColorProfile::new_srgb();
        let options = TransformOptions::default();
        let transform =
            profile.create_transform_8bit(Layout::Rgba, &srgb, Layout::Rgba, options).ok()?;
        let mut out = RgbaImage::new(pixels.width(), pixels.height());
        let row = pixels.width() as usize * 4;
        for (from, to) in pixels.chunks_exact(row).zip(out.chunks_exact_mut(row)) {
            transform.transform(from, to).ok()?;
        }
        Some(out)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// Both ways of reading a photo must agree, including on its colours.
    #[test]
    fn portable_loading_matches_macos() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-output/portable");
        std::fs::create_dir_all(&folder).unwrap();
        let original = folder.join("original.png");
        RgbaImage::from_fn(256, 192, |x, y| image::Rgba([x as u8, y as u8, 255 - x as u8, 255]))
            .save(&original)
            .unwrap();
        let p3 = "/System/Library/ColorSync/Profiles/Display P3.icc";
        for (format, extension) in
            [("png", "png"), ("jpeg", "jpg"), ("tiff", "tiff"), ("bmp", "bmp"), ("jp2", "jp2")]
        {
            for wide in [false, true] {
                let path = folder.join(format!("wide-{wide}.{extension}"));
                let mut sips = std::process::Command::new("sips");
                sips.args(["-s", "format", format]);
                if wide {
                    // Gives the numbers a new meaning, so colours do change.
                    sips.args(["-e", p3]);
                }
                let done = sips.arg(&original).arg("--out").arg(&path).output().unwrap();
                assert!(done.status.success(), "{done:?}");
                let (a, b) = (decode(&path).unwrap(), portable::decode(&path).unwrap());
                assert_eq!(a.dimensions(), b.dimensions());
                let total: u64 = a.iter().zip(b.iter()).map(|(a, b)| a.abs_diff(*b) as u64).sum();
                let mean = total as f64 / a.len() as f64;
                println!("{extension} wide={wide}: mean difference {mean:.3}");
                assert!(mean < 1.0, "{extension} wide={wide}: {mean}");
            }
        }
    }
}
