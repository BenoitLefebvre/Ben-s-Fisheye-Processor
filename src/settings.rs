//! Everything the user can set, how it turns into a picture, and undo.

use crate::correction::{self, Distortion};
use crate::geometry::{
    self, AspectRatio, Circle, EdgeAim, Fisheye, Lens, Orientation, Projection, Side, Vec3, View,
};
use crate::level::Pointed;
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
    /// The kind of lens that took the photo.
    pub lens: Lens,
    /// What the circle covers from edge to edge, in degrees.
    pub covers: f32,
    /// Turns the photo, in degrees.
    pub image_rotation: f32,
    /// How the camera was held.
    pub pointed: Pointed,
    /// Straight up on the dome. Found from the photo, not chosen.
    pub zenith: Vec3,
    /// Where the virtual camera points: rotation of the hemisphere around X
    /// and Z, in radians.
    pub rotation: [f32; 2],
    /// Keeps straight up above the middle of the picture.
    pub level: bool,
    /// Tilts the picture, in degrees.
    pub roll: f32,
    pub projection: Projection,
    /// Slides the frame instead of tilting the camera, for the straight
    /// projection only. `edge` then replaces `rotation`.
    pub upright: bool,
    pub edge: EdgeAim,
    /// In mm, as on a full-frame camera.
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
            lens: Lens::default(),
            covers: 180.0,
            image_rotation: 0.0,
            pointed: Pointed::Ahead,
            zenith: Pointed::Ahead.zenith(),
            rotation: [0.0; 2],
            level: false,
            roll: 0.0,
            projection: Projection::Straight,
            upright: false,
            edge: EdgeAim::new(Side::Bottom),
            focal_length: 18.0,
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

    pub fn fisheye(&self, size: (u32, u32)) -> Fisheye {
        Fisheye {
            circle: self.circle_for(size),
            lens: self.lens,
            covers: self.covers,
            rotation: self.image_rotation,
        }
    }

    /// These settings, for the photo as set up in `other`.
    pub fn with_photo_of(self, other: &Self) -> Self {
        Self {
            circle: other.circle,
            lens: other.lens,
            covers: other.covers,
            image_rotation: other.image_rotation,
            pointed: other.pointed,
            zenith: other.zenith,
            ..self
        }
    }

    /// Where a direction is on the round photo, as in `Lens::place`.
    pub fn place(&self, direction: Vec3) -> [f32; 2] {
        self.lens.place(direction, self.lens.half_angle(self.covers))
    }

    /// The direction at a place on the round photo.
    pub fn direction(&self, place: [f32; 2]) -> Vec3 {
        self.lens.direction(place, self.lens.half_angle(self.covers))
    }

    /// Width divided by height of the virtual camera's picture.
    pub fn camera_aspect(&self) -> f32 {
        self.aspect.oriented(self.orientation)
    }

    /// Vertical field of view of the virtual camera, in degrees.
    pub fn camera_fov(&self) -> f32 {
        geometry::vertical_fov(self.focal_length, self.camera_aspect())
    }

    /// Whether the camera slides its frame along the hemisphere's edge.
    pub fn slides(&self) -> bool {
        self.upright && self.projection == Projection::Straight
    }

    /// Half the size of a sliding frame across the edge.
    pub fn edge_half(&self) -> f32 {
        self.edge.half(self.camera_fov(), self.camera_aspect())
    }

    /// Switches between turning and sliding, pointing the same way.
    pub fn set_upright(&mut self, upright: bool) {
        if upright && !self.upright {
            self.edge = EdgeAim::from_rotation(self.rotation);
        } else if !upright && self.upright {
            self.rotation = self.edge.to_rotation(self.edge_half());
        }
        self.upright = upright;
    }

    pub fn camera_view(&self) -> View {
        if self.slides() {
            return View::sliding(self.edge, self.roll, self.camera_fov(), self.camera_aspect());
        }
        let view = |roll| View::virtual_camera(self.projection, self.rotation, roll, self.camera_fov());
        view(if self.level { view(0.0).roll_for(self.zenith) + self.roll } else { self.roll })
    }

    /// Points the camera in this direction.
    pub fn look_at(&mut self, direction: Vec3) {
        if self.slides() {
            let t = (self.camera_fov().to_radians() / 2.0).tan();
            self.edge = self.edge.towards(direction, self.edge_half(), t);
        } else {
            self.rotation = geometry::rotation_towards(direction);
        }
    }

    /// Turns the camera so that a point of the dome, seen now by `view`, gets to
    /// a screen point.
    pub fn bring(&mut self, view: &View, point: Vec3, screen: [f32; 2]) {
        if self.slides() {
            self.edge = self.edge.follow(view, point, screen, self.edge_half());
            return;
        }
        let limit = self.lens.half_angle(self.covers);
        self.rotation = view.aim(self.rotation, point, screen, limit);
        if self.level {
            // Turning also changes the roll, so this takes a few tries.
            for _ in 0..6 {
                self.rotation = self.camera_view().aim(self.rotation, point, screen, limit);
            }
        }
    }

    /// Moves the camera by a small step across the picture, in half heights.
    pub fn nudge(&mut self, step: [f32; 2]) {
        let view = self.camera_view();
        if self.slides() {
            self.edge = self.edge.step(&view, step, self.edge_half());
        } else {
            let direction = self.direction(self.place(view.dome_point_at(step)));
            self.rotation = geometry::rotation_towards(direction);
        }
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
        renderer.render(photo, self.fisheye(photo.size), &self.camera_view(), width, height)
    }

    pub fn render_panorama(
        &self,
        renderer: &Renderer,
        photo: &Photo,
        height: u32,
    ) -> Result<RgbaImage, String> {
        let fisheye = self.fisheye(photo.size);
        panorama::render(renderer, photo, fisheye, self.panorama_tilt, self.panorama_fov, height)
    }

    pub fn analyze(&self, renderer: &Renderer, photo: &Photo) -> Result<Distortion, String> {
        let (w, h) = geometry::fit(self.camera_aspect(), ANALYSIS_SIZE, ANALYSIS_SIZE);
        let picture = self.render_camera(renderer, photo, (w as u32, h as u32))?;
        Ok(correction::analyze(&picture, self.camera_fov()))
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

/// One of the pictures made from a photo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub id: u32,
    pub settings: Settings,
    /// Found for the "AI" correction, if it is on.
    pub distortion: Option<Distortion>,
}

/// All the pictures made from a photo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Work {
    pub pictures: Vec<Picture>,
    pub current: usize,
}

impl Work {
    /// Whether nothing worth undoing differs: not what was merely looked at, nor
    /// what the app found out by itself.
    fn same(&self, other: &Self) -> bool {
        let same = |a: &Picture, b: &Picture| {
            let (x, y) = (a.settings, b.settings);
            a.id == b.id && Settings { mode: y.mode, zenith: y.zenith, ..x } == y
        };
        self.pictures.len() == other.pictures.len()
            && self.pictures.iter().zip(&other.pictures).all(|(a, b)| same(a, b))
    }
}

/// Undo and redo. A step is recorded once a change has settled, so a whole drag
/// or scroll is a single step.
#[derive(Default)]
pub struct History {
    past: Vec<Work>,
    future: Vec<Work>,
    committed: Work,
    latest: Work,
    changed_at: f64,
}

impl History {
    const SETTLE_SECONDS: f64 = 0.4;

    /// Forgets everything, for a new photo.
    pub fn restart(&mut self, work: Work) {
        *self = Self { committed: work.clone(), latest: work, ..Default::default() };
    }

    /// Call every frame. `held` is true while the mouse button is down. Returns
    /// true while a change is waiting to be recorded.
    pub fn observe(&mut self, work: Work, held: bool, now: f64) -> bool {
        if !work.same(&self.latest) {
            self.changed_at = now;
        }
        self.latest = work;
        if !self.pending() {
            return false;
        }
        if held || now - self.changed_at < Self::SETTLE_SECONDS {
            return true;
        }
        self.commit();
        false
    }

    fn pending(&self) -> bool {
        !self.latest.same(&self.committed)
    }

    fn commit(&mut self) {
        let latest = self.latest.clone();
        if self.pending() {
            self.past.push(std::mem::replace(&mut self.committed, latest));
            self.future.clear();
        } else {
            self.committed = latest;
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty() || self.pending()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty() && !self.pending()
    }

    pub fn undo(&mut self) -> Option<Work> {
        self.commit();
        let previous = self.past.pop()?;
        self.future.push(self.committed.clone());
        self.jump(previous)
    }

    pub fn redo(&mut self) -> Option<Work> {
        self.commit();
        let next = self.future.pop()?;
        self.past.push(self.committed.clone());
        self.jump(next)
    }

    fn jump(&mut self, to: Work) -> Option<Work> {
        self.committed = to.clone();
        self.latest = to.clone();
        Some(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(settings: Settings) -> Work {
        Work { pictures: vec![Picture { id: 0, settings, distortion: None }], current: 0 }
    }

    fn roll(roll: f32) -> Work {
        work(Settings { roll, ..Default::default() })
    }

    #[test]
    fn a_grabbed_point_stays_under_the_pointer_when_level() {
        for pointed in Pointed::ALL {
            for rotation in [[0.5, 0.5], [-0.8, 0.3], [0.2, -0.9]] {
                let level = Settings { level: true, zenith: pointed.zenith(), rotation, ..Default::default() };
                let mut s = level;
                let view = s.camera_view();
                let point = view.dome_point_at([0.2, 0.1]);
                s.bring(&view, point, [0.1, 0.18]);
                let [x, y] = s.camera_view().project_dome_point(point).unwrap();
                assert!((x - 0.1).abs() < 0.01 && (y - 0.18).abs() < 0.01, "{pointed:?} {rotation:?}: {x} {y}");

                // A step to the right shows what was there.
                let mut s = level;
                let right = s.camera_view().dome_point_at([0.05, 0.0]);
                s.nudge([0.05, 0.0]);
                let [x, y] = s.camera_view().project_dome_point(right).unwrap();
                assert!(x.hypot(y) < 0.01, "{pointed:?} {rotation:?}: {x} {y}");
            }
        }
    }

    #[test]
    fn steps_slide_a_frame_off_the_edge() {
        let mut s = Settings { upright: true, ..Default::default() };
        assert!(s.slides() && s.edge.height.is_none());
        s.nudge([0.02, 0.0]);
        assert!(s.edge.height.is_none() && s.edge.azimuth > 0.0);
        s.nudge([0.0, 0.02]);
        assert!(s.edge.height.unwrap() > s.edge_half());
    }

    #[test]
    fn undo_covers_all_pictures_but_not_choosing_one() {
        let two = |roll: f32, current| {
            let mut two = work(Settings::default());
            let settings = Settings { roll, ..Default::default() };
            two.pictures.push(Picture { id: 1, settings, distortion: None });
            Work { current, ..two }
        };
        let mut history = History::default();
        history.restart(roll(0.0));
        history.observe(two(0.0, 1), false, 1.0);
        history.observe(two(0.0, 1), false, 2.0);
        history.observe(two(8.0, 1), false, 3.0);
        history.observe(two(8.0, 1), false, 4.0);
        history.observe(two(8.0, 0), false, 5.0);
        history.observe(two(8.0, 0), false, 6.0);
        assert_eq!(history.undo(), Some(two(0.0, 1)));
        assert_eq!(history.undo(), Some(roll(0.0)));
        assert!(!history.can_undo());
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
        history.observe(work(Settings { mode: Mode::Panorama, ..Default::default() }), false, 9.0);
        assert!(history.can_redo() && !history.can_undo());
        history.observe(roll(7.0), false, 10.0);
        history.observe(roll(7.0), false, 11.0);
        assert!(!history.can_redo());
    }
}
