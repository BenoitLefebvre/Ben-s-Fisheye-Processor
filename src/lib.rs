//! Ben's Fisheye Processor.
//!
//! `app` is the interface. The other modules do the image work and know nothing
//! about it.

pub mod app;
pub mod correction;
pub mod detect;
pub mod export;
pub mod geometry;
pub mod import;
pub mod level;
pub mod metadata;
pub mod panorama;
pub mod preferences;
pub mod render;
pub mod settings;
#[cfg(target_os = "macos")]
pub mod title_bar;
pub mod turns;
pub mod updates;
