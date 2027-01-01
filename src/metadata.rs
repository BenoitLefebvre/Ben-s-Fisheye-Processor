//! Photo details (EXIF) carried over to exported pictures.

use exif::{Context, Field, In, Reader, Tag, experimental::Writer};
use std::io::{BufReader, Cursor};
use std::path::Path;

/// Details that still hold for a picture made from the photo. Size, orientation
/// and focal length do not.
const KEPT: [Tag; 19] = [
    Tag::Make,
    Tag::Model,
    Tag::LensMake,
    Tag::LensModel,
    Tag::Artist,
    Tag::Copyright,
    Tag::ImageDescription,
    Tag::DateTime,
    Tag::DateTimeOriginal,
    Tag::DateTimeDigitized,
    Tag::OffsetTime,
    Tag::OffsetTimeOriginal,
    Tag::OffsetTimeDigitized,
    Tag::SubSecTimeOriginal,
    Tag::ExposureTime,
    Tag::FNumber,
    Tag::PhotographicSensitivity,
    Tag::ExposureBiasValue,
    Tag::Flash,
];

#[derive(Default)]
pub struct Metadata(Vec<Field>);

impl Metadata {
    /// Photos without readable details simply have none.
    pub fn read(path: &Path) -> Self {
        let read = || {
            let file = std::fs::File::open(path).ok()?;
            let exif = Reader::new().read_from_container(&mut BufReader::new(file)).ok()?;
            let useful = |f: &&Field| {
                f.ifd_num == In::PRIMARY && (KEPT.contains(&f.tag) || is_location(f))
            };
            Some(exif.fields().filter(useful).cloned().collect())
        };
        Self(read().unwrap_or_default())
    }

    pub fn has_location(&self) -> bool {
        self.0.iter().any(|f| f.tag == Tag::GPSLatitude)
    }

    /// The name of the lens that took the photo.
    pub fn lens(&self) -> Option<String> {
        let field = self.0.iter().find(|f| f.tag == Tag::LensModel)?;
        let exif::Value::Ascii(parts) = &field.value else { return None };
        let name = String::from_utf8_lossy(parts.first()?);
        // One line, as names are remembered one per line.
        let name = name.split(|c: char| c.is_control() || c.is_whitespace()).filter(|w| !w.is_empty());
        let name = name.collect::<Vec<_>>().join(" ");
        (!name.is_empty()).then_some(name)
    }

    /// The details to store in an exported picture.
    pub fn to_exif(&self, with_location: bool) -> Option<Vec<u8>> {
        let mut writer = Writer::new();
        let mut any = false;
        for field in self.0.iter().filter(|f| with_location || !is_location(f)) {
            writer.push_field(field);
            any = true;
        }
        let mut out = Cursor::new(Vec::new());
        (any && writer.write(&mut out, false).is_ok()).then(|| out.into_inner())
    }
}

fn is_location(field: &Field) -> bool {
    field.tag.context() == Context::Gps
}
