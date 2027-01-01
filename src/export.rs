//! Writing images to disk.

use image::{DynamicImage, ExtendedColorType, ImageEncoder, RgbaImage, codecs};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Format {
    /// Quality from 10 to 100.
    Jpeg(u8),
    Png,
}

/// How to save a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub format: Format,
    /// Keep where the photo was taken.
    pub location: bool,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg(_) => "jpg",
            Self::Png => "png",
        }
    }

    /// Makes sure the file name matches the format.
    pub fn fix_extension(self, path: &Path) -> PathBuf {
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        match (self, ext.as_str()) {
            (Self::Jpeg(_), "jpg" | "jpeg") | (Self::Png, "png") => path.to_owned(),
            (_, "jpg" | "jpeg" | "png") => path.with_extension(self.extension()),
            // Anything else after a dot is part of the name.
            _ => {
                let mut name = path.as_os_str().to_owned();
                name.push(".");
                name.push(self.extension());
                name.into()
            }
        }
    }
}

/// A path in this folder that no file has yet.
pub fn free_path(folder: &Path, name: &str, format: Format) -> PathBuf {
    let extension = format.extension();
    let mut path = folder.join(format!("{name}.{extension}"));
    let mut copy = 2;
    while path.exists() {
        path = folder.join(format!("{name} ({copy}).{extension}"));
        copy += 1;
    }
    path
}

/// `exif` is an optional metadata block from `Metadata::to_exif`.
pub fn encode(image: &RgbaImage, format: Format, exif: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let rgb = DynamicImage::ImageRgba8(image.clone()).into_rgb8();
    let (w, h) = rgb.dimensions();
    fn write(
        mut encoder: impl ImageEncoder,
        exif: Option<Vec<u8>>,
        rgb: &[u8],
        w: u32,
        h: u32,
    ) -> image::ImageResult<()> {
        if let Some(exif) = exif {
            encoder.set_exif_metadata(exif).map_err(image::ImageError::Unsupported)?;
        }
        encoder.write_image(rgb, w, h, ExtendedColorType::Rgb8)
    }
    match format {
        Format::Jpeg(quality) => {
            let encoder = codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality);
            write(encoder, exif, &rgb, w, h)
        }
        Format::Png => write(codecs::png::PngEncoder::new(&mut bytes), exif, &rgb, w, h),
    }
    .map_err(|e| format!("Could not encode the image: {e}"))?;
    Ok(bytes)
}

pub fn save(
    image: &RgbaImage,
    format: Format,
    exif: Option<Vec<u8>>,
    path: &Path,
) -> Result<(), String> {
    let bytes = encode(image, format, exif)?;
    std::fs::write(path, bytes).map_err(|e| format!("Could not save the file: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_follows_the_format() {
        let fix = |f: Format, p: &str| f.fix_extension(Path::new(p)).to_string_lossy().into_owned();
        assert_eq!(fix(Format::Png, "/a/b.jpg"), "/a/b.png");
        assert_eq!(fix(Format::Jpeg(90), "/a/b.JPEG"), "/a/b.JPEG");
        assert_eq!(fix(Format::Jpeg(90), "/a/shot 1.5"), "/a/shot 1.5.jpg");
    }
}
