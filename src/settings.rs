//! Everything the user can set, how it turns into a picture, and undo.

use crate::correction::{self, Distortion};
use crate::geometry::{self, AspectRatio, Circle, Orientation, Projection, View};
use crate::panorama;
use crate::render::{Photo, Renderer};
use image::RgbaImage;

/// Longest side of the picture handed to the distortion analysis.
const ANALYSIS_SIZE: f32 = 1200.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    VirtualCamera,
    Panorama,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    /// Where the fisheye circle is; the usual place if unknown.
    pub circle: Option<Circle>,
    /// Turns the photo, in degrees.
    pub image_rotation: f32,
    /// Where the virtual camera points: rotation of the hemisphere around X
    /// and Z, in radians.
    pub rotation: [f32; 2],
    /// Levels the horizon, in degrees.
    pub roll: f32,
    pub projection: Projection,
    pub focal_length: f32,
    pub orientation: Orientation,
    pub aspect: AspectRatio,
    pub panorama_fov: f32,
    /// How far up the panorama looks, in degrees.
    pub panorama_tilt: f32,
    /// Distortion correction, for the natural projection only.
    pub correct: bool,
    pub strength: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::VirtualCamera,
            circle: None,
            image_rotation: 0.0,
            rotation: [0.0; 2],
            roll: 0.0,
            projection: Projection::Natural,
            focal_length: 24.0,
            orientation: Orientation::Landscape,
            aspect: AspectRatio::FourThree,
            panorama_fov: 30.0,
            panorama_tilt: 0.0,
            correct: false,
            strength: 1.0,
        }
    }
}

impl Settings {
    pub fn circle_for(&self, size: (u32, u32)) -> Circle {
        self.circle.unwrap_or_else(|| Circle::for_image(size.0, size.1))
    }

    /// Width divided by height of the virtual camera's picture.
    pub fn camera_aspect(&self) -> f32 {
        self.aspect.oriented(self.orientation)
    }

    pub fn camera_view(&self) -> View {
        View::virtual_camera(self.projection, self.rotation, self.roll, self.focal_length)
    }

    pub fn corrects(&self) -> bool {
        self.correct && self.projection == Projection::Natural
    }

    /// The virtual camera picture, before distortion correction.
    pub fn render_camera(
        &self,
        renderer: &Renderer,
        photo: &Photo,
        (width, height): (u32, u32),
    ) -> Result<RgbaImage, String> {
        let circle = self.circle_for(photo.size);
        renderer.render(photo, circle, self.image_rotation, &self.camera_view(), width, height)
    }

    pub fn render_panorama(
        &self,
        renderer: &Renderer,
        photo: &Photo,
        height: u32,
    ) -> Result<RgbaImage, String> {
        let circle = self.circle_for(photo.size);
        let (spin, tilt) = (self.image_rotation, self.panorama_tilt);
        panorama::render(renderer, photo, circle, spin, tilt, self.panorama_fov, height)
    }

    pub fn analyze(&self, renderer: &Renderer, photo: &Photo) -> Result<Distortion, String> {
        let (w, h) = geometry::fit(self.camera_aspect(), ANALYSIS_SIZE, ANALYSIS_SIZE);
        let picture = self.render_camera(renderer, photo, (w as u32, h as u32))?;
        Ok(correction::analyze(&picture, geometry::angle_of_view(self.focal_length)))
    }

    /// The picture to save, at full resolution.
    pub fn render_export(
        &self,
        renderer: &Renderer,
        photo: &Photo,
        distortion: Option<Distortion>,
    ) -> Result<RgbaImage, String> {
        let limit = renderer.max_size();
        if self.mode == Mode::Panorama {
            let height = panorama::full_height(photo.size.0, self.panorama_fov, limit);
            return self.render_panorama(renderer, photo, height);
        }
        let size = geometry::full_resolution(self.camera_aspect(), photo.size, limit);
        let picture = self.render_camera(renderer, photo, size)?;
        if !self.corrects() {
            return Ok(picture);
        }
        let distortion = match distortion {
            Some(d) => d,
            None => self.analyze(renderer, photo)?,
        };
        Ok(correction::apply(&picture, distortion, self.strength))
    }

    /// Default file name for a picture made from the photo called `name`.
    pub fn export_name(&self, name: &str) -> String {
        match self.mode {
            Mode::VirtualCamera => format!("{name}_extract"),
            Mode::Panorama => format!("{name}_panorama"),
        }
    }
}

/// Undo and redo. A step is recorded once a change has settled, so a whole drag
/// or scroll is a single step.
#[derive(Default)]
pub struct History {
    past: Vec<Settings>,
    future: Vec<Settings>,
    committed: Settings,
    latest: Settings,
    changed_at: f64,
}

impl History {
    const SETTLE_SECONDS: f64 = 0.4;

    /// Forgets everything, for a new photo.
    pub fn restart(&mut self, settings: Settings) {
        *self = Self { committed: settings, latest: settings, ..Default::default() };
    }

    /// Call every frame. `held` is true while the mouse button is down. Returns
    /// true while a change is waiting to be recorded.
    pub fn observe(&mut self, settings: Settings, held: bool, now: f64) -> bool {
        if settings != self.latest {
            self.latest = settings;
            self.changed_at = now;
        }
        if !self.pending() {
            return false;
        }
        if held || now - self.changed_at < Self::SETTLE_SECONDS {
            return true;
        }
        self.commit();
        false
    }

    /// Switching between camera and panorama alone is not a step.
    fn pending(&self) -> bool {
        Settings { mode: self.committed.mode, ..self.latest } != self.committed
    }

    fn commit(&mut self) {
        if self.pending() {
            self.past.push(self.committed);
            self.future.clear();
        }
        self.committed = self.latest;
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty() || self.pending()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty() && !self.pending()
    }

    pub fn undo(&mut self) -> Option<Settings> {
        self.commit();
        let previous = self.past.pop()?;
        self.future.push(self.committed);
        self.jump(previous)
    }

    pub fn redo(&mut self) -> Option<Settings> {
        self.commit();
        let next = self.future.pop()?;
        self.past.push(self.committed);
        self.jump(next)
    }

    fn jump(&mut self, to: Settings) -> Option<Settings> {
        self.committed = to;
        self.latest = to;
        Some(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roll(roll: f32) -> Settings {
        Settings { roll, ..Default::default() }
    }

    #[test]
    fn a_drag_is_one_step() {
        let mut history = History::default();
        history.restart(roll(0.0));
        for i in 1..=10 {
            assert!(history.observe(roll(i as f32), true, i as f64));
        }
        assert!(history.observe(roll(10.0), false, 10.1));
        assert!(!history.observe(roll(10.0), false, 11.0));
        assert_eq!(history.undo(), Some(roll(0.0)));
        assert!(!history.can_undo());
        assert_eq!(history.redo(), Some(roll(10.0)));
        assert_eq!(history.redo(), None);
    }

    #[test]
    fn undo_includes_a_change_still_settling() {
        let mut history = History::default();
        history.restart(roll(0.0));
        history.observe(roll(5.0), false, 1.0);
        assert!(history.can_undo());
        assert_eq!(history.undo(), Some(roll(0.0)));
    }

    #[test]
    fn a_new_change_clears_redo_but_switching_tabs_does_not() {
        let mut history = History::default();
        history.restart(roll(0.0));
        history.observe(roll(5.0), false, 1.0);
        history.undo();
        history.observe(Settings { mode: Mode::Panorama, ..roll(0.0) }, false, 9.0);
        assert!(history.can_redo() && !history.can_undo());
        history.observe(roll(7.0), false, 10.0);
        history.observe(roll(7.0), false, 11.0);
        assert!(!history.can_redo());
    }
}
