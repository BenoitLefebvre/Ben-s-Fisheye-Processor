//! Applies the same settings to a whole folder of photos.

use crate::correction::Distortion;
use crate::export::{self, Format};
use crate::geometry::Circle;
use crate::metadata::Metadata;
use crate::render::Renderer;
use crate::settings::Settings;
use crate::{detect, import};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub format: Format,
    pub location: bool,
}

pub struct Batch {
    pub settings: Settings,
    /// Size and circle of the photo the settings were made with. Photos of the
    /// same size share its circle; others get their own.
    pub reference: ((u32, u32), Circle),
    pub distortion: Option<Distortion>,
    pub options: Options,
    pub photos: Vec<PathBuf>,
    pub destination: PathBuf,
}

#[derive(Debug, Default)]
pub struct Report {
    pub saved: usize,
    pub problems: Vec<String>,
    pub cancelled: bool,
}

/// The photos directly inside a folder, by name.
pub fn photos_in(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(folder).map_err(|e| format!("Could not open the folder: {e}"))?;
    let mut photos: Vec<PathBuf> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            let hidden = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
            let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            !hidden && path.is_file() && import::EXTENSIONS.contains(&extension.as_str())
        })
        .collect();
    photos.sort();
    Ok(photos)
}

/// `folder/name.ext`, or `folder/name 2.ext` and so on if that is taken.
pub fn free_path(folder: &Path, name: &str, extension: &str) -> PathBuf {
    let mut path = folder.join(format!("{name}.{extension}"));
    let mut number = 2;
    while path.exists() {
        path = folder.join(format!("{name} {number}.{extension}"));
        number += 1;
    }
    path
}

impl Batch {
    /// Works through the photos one at a time. A photo that fails is reported
    /// and does not stop the others. Existing files are never replaced.
    pub fn run(&self, renderer: &Renderer, cancel: &AtomicBool, progress: impl Fn(usize)) -> Report {
        let mut report = Report::default();
        for (i, path) in self.photos.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                report.cancelled = true;
                break;
            }
            progress(i);
            match self.export(renderer, path) {
                Ok(()) => report.saved += 1,
                Err(error) => report.problems.push(error),
            }
        }
        report
    }

    fn export(&self, renderer: &Renderer, path: &Path) -> Result<(), String> {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let pixels = import::load(path)?;
        let (size, circle) = self.reference;
        let circle = if pixels.dimensions() == size { Some(circle) } else { detect::find_circle(&pixels) };
        let settings = Settings { circle, ..self.settings };
        let image = settings
            .render_export(renderer, &renderer.upload(&pixels), self.distortion)
            .map_err(|e| format!("{name}: {e}"))?;
        let Options { format, location } = self.options;
        let exif = Metadata::read(path).to_exif(location);
        let target = free_path(&self.destination, &settings.export_name(&name), format.extension());
        export::save(&image, format, exif, &target).map_err(|e| format!("{name}: {e}"))
    }
}
