//! Loading photos.

use image::RgbaImage;
use std::path::Path;

pub const EXTENSIONS: [&str; 11] = [
    "jpg", "jpeg", "png", "tif", "tiff", "gif", "bmp", "heic", "heif", "jp2", "j2k",
];

/// Reads a photo as upright, opaque sRGB pixels.
pub fn load(path: &Path) -> Result<RgbaImage, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    std::fs::File::open(path).map_err(|e| format!("Could not open “{name}”: {e}"))?;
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
fn decode(path: &Path) -> Option<RgbaImage> {
    use image::{DynamicImage, ImageDecoder as _, ImageReader};
    let mut decoder = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    let mut pixels = picture.into_rgba8();
    for p in pixels.pixels_mut() {
        let a = p.0[3] as u16;
        p.0 = [0, 1, 2].map(|c| (p.0[c] as u16 * a / 255) as u8).into_iter().chain([255])
            .collect::<Vec<_>>().try_into().ok()?;
    }
    Some(pixels)
}
