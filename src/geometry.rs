//! Fisheye projection maths.
//!
//! The photo is wrapped onto the inside of a unit hemisphere whose pole is +Y,
//! using the equidistant fisheye mapping (distance from the circle's centre is
//! proportional to the angle from the pole). Cameras then look at that dome.

use std::f32::consts::FRAC_PI_2;

pub type Vec3 = [f32; 3];

/// Distance of the outside camera from the dome's centre.
pub const CAMERA_DISTANCE: f32 = 0.99;
/// Vertical field of view of the 3D hemisphere view, in degrees.
pub const HEMISPHERE_VIEW_FOV: f32 = 60.0;

pub const FOCAL_MIN: f32 = 24.0;
pub const FOCAL_MAX: f32 = 200.0;
pub const PANORAMA_FOV_MIN: f32 = 10.0;
pub const PANORAMA_FOV_MAX: f32 = 80.0;
/// Furthest a panorama can look up or down, in degrees.
pub const PANORAMA_TILT_LIMIT: f32 = 60.0;

/// The bright disc of the fisheye photo, in pixels of the original photo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub center: [f32; 2],
    pub radius: f32,
}

impl Circle {
    /// The usual position when the real circle is unknown: centred, covering 95%
    /// of the short side.
    pub fn for_image(width: u32, height: u32) -> Self {
        let (w, h) = (width as f32, height as f32);
        Self { center: [w / 2.0, h / 2.0], radius: w.min(h) / 2.0 * 0.95 }
    }

    /// Smallest and largest radius offered for a photo.
    pub fn radius_range((width, height): (u32, u32)) -> (f32, f32) {
        let (short, long) = (width.min(height) as f32, width.max(height) as f32);
        (short * 0.1, long * 0.8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Landscape,
    Portrait,
}

impl Orientation {
    pub const ALL: [Self; 2] = [Self::Landscape, Self::Portrait];
    pub fn label(self) -> &'static str {
        match self {
            Self::Landscape => "Landscape",
            Self::Portrait => "Portrait",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AspectRatio {
    FourThree,
    ThreeTwo,
    SixteenNine,
}

impl AspectRatio {
    pub const ALL: [Self; 3] = [Self::FourThree, Self::ThreeTwo, Self::SixteenNine];
    pub fn label(self) -> &'static str {
        match self {
            Self::FourThree => "4:3",
            Self::ThreeTwo => "3:2",
            Self::SixteenNine => "16:9",
        }
    }
    fn ratio(self) -> f32 {
        match self {
            Self::FourThree => 4.0 / 3.0,
            Self::ThreeTwo => 3.0 / 2.0,
            Self::SixteenNine => 16.0 / 9.0,
        }
    }
    /// Width divided by height.
    pub fn oriented(self, orientation: Orientation) -> f32 {
        match orientation {
            Orientation::Landscape => self.ratio(),
            Orientation::Portrait => 1.0 / self.ratio(),
        }
    }
}

/// How the virtual camera draws the scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    /// Seen from the far side of the sphere: shapes stay natural towards the
    /// edges, straight lines bend.
    Natural,
    /// Seen from the centre of the sphere, like an ordinary lens: straight
    /// lines stay straight, shapes stretch towards the edges.
    Straight,
}

/// Furthest the camera can turn from the centre of the photo.
pub const AIM_LIMIT: f32 = FRAC_PI_2;

/// Angle of view in degrees for a focal length in mm, interpolated from a table.
pub fn angle_of_view(focal_length: f32) -> f32 {
    const TABLE: [(f32, f32); 7] = [
        (24.0, 73.7),
        (35.0, 54.4),
        (50.0, 39.6),
        (85.0, 23.9),
        (100.0, 20.4),
        (150.0, 13.7),
        (200.0, 10.3),
    ];
    let focal = focal_length.clamp(FOCAL_MIN, FOCAL_MAX);
    for pair in TABLE.windows(2) {
        let ((f0, a0), (f1, a1)) = (pair[0], pair[1]);
        if focal <= f1 {
            return a0 + (focal - f0) / (f1 - f0) * (a1 - a0);
        }
    }
    TABLE[TABLE.len() - 1].1
}

/// Largest `(width, height)` with the given aspect ratio that fits in a box.
pub fn fit(aspect: f32, max_width: f32, max_height: f32) -> (f32, f32) {
    if max_width / max_height > aspect {
        (max_height * aspect, max_height)
    } else {
        (max_width, max_width / aspect)
    }
}

/// Pixel size of a virtual camera export: its long side matches the photo's
/// long side. That is always at least the detail present in the photo.
pub fn full_resolution(aspect: f32, photo: (u32, u32), limit: u32) -> (u32, u32) {
    let long = photo.0.max(photo.1).min(limit) as f32;
    let (w, h) = fit(aspect, long, long);
    ((w.round() as u32).max(1), (h.round() as u32).max(1))
}

/// One view of the dome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub right: Vec3,
    pub up: Vec3,
    pub back: Vec3,
    pub position: Vec3,
    /// Vertical field of view in degrees.
    pub fov: f32,
    /// Columns of the dome's rotation matrix.
    pub dome: [Vec3; 3],
}

impl View {
    /// Camera below the dome looking up through its centre. `rotation` turns the
    /// dome around X and Z, in radians.
    fn from_below(rotation: [f32; 2], fov: f32) -> Self {
        let (sx, cx) = rotation[0].sin_cos();
        let (sz, cz) = rotation[1].sin_cos();
        Self {
            right: [0.0, 0.0, 1.0],
            up: [-1.0, 0.0, 0.0],
            back: [0.0, -1.0, 0.0],
            position: [0.0, -CAMERA_DISTANCE, 0.0],
            fov,
            // Rz * Rx
            dome: [
                [cz, sz, 0.0],
                [-sz * cx, cz * cx, sx],
                [sz * sx, -cz * sx, cx],
            ],
        }
    }

    pub fn hemisphere(rotation: [f32; 2]) -> Self {
        Self::from_below(rotation, HEMISPHERE_VIEW_FOV)
    }

    /// `roll` tilts the horizon, in degrees; positive turns the picture clockwise.
    pub fn virtual_camera(
        projection: Projection,
        rotation: [f32; 2],
        roll: f32,
        focal_length: f32,
    ) -> Self {
        let angle = angle_of_view(focal_length);
        let mut view = match projection {
            // From the opposite side of the sphere angles are halved, so half
            // the angle of view covers the full angle on the dome.
            Projection::Natural => Self::from_below(rotation, angle / 2.0),
            Projection::Straight => {
                Self { position: [0.0; 3], ..Self::from_below(rotation, angle) }
            }
        };
        let (s, c) = roll.to_radians().sin_cos();
        let (right, up) = (view.right, view.up);
        view.right = std::array::from_fn(|i| c * right[i] + s * up[i]);
        view.up = std::array::from_fn(|i| c * up[i] - s * right[i]);
        view
    }

    /// Camera at the dome's centre. `sweep` runs from 0 (left edge) to pi, and
    /// `tilt` moves the band up or down, in degrees.
    pub fn panorama_frame(sweep: f32, tilt: f32, fov: f32) -> Self {
        let (s, c) = (-sweep).sin_cos();
        let (sz, cz) = (-tilt).to_radians().sin_cos();
        Self {
            // Rz(90 degrees) * Ry(-sweep)
            right: [0.0, c, -s],
            up: [-1.0, 0.0, 0.0],
            back: [0.0, s, c],
            position: [0.0; 3],
            fov,
            dome: [[cz, sz, 0.0], [-sz, cz, 0.0], [0.0, 0.0, 1.0]],
        }
    }

    /// Where the line of sight through a screen point meets the sphere. Screen
    /// points are measured like in `project_dome_point`.
    fn hit(&self, [x, y]: [f32; 2]) -> Vec3 {
        let t = (self.fov.to_radians() / 2.0).tan();
        let dir: Vec3 =
            std::array::from_fn(|i| (self.right[i] * x + self.up[i] * y) * t - self.back[i]);
        let length = dot(dir, dir).sqrt();
        let dir = dir.map(|v| v / length);
        let b = dot(dir, self.position);
        let distance = (b * b - dot(self.position, self.position) + 1.0).max(0.0).sqrt() - b;
        std::array::from_fn(|i| self.position[i] + dir[i] * distance)
    }

    /// The point of the dome (turning with it) seen at a screen point.
    pub fn dome_point_at(&self, screen: [f32; 2]) -> Vec3 {
        let hit = self.hit(screen);
        self.dome.map(|column| dot(column, hit))
    }

    /// The rotation that brings a point of the dome to a screen point, starting
    /// from the current `rotation`.
    pub fn aim(&self, rotation: [f32; 2], point: Vec3, screen: [f32; 2]) -> [f32; 2] {
        let target = self.hit(screen);
        // Turning around X must give the target's Z, then turning around Z,
        // which leaves it alone, does the rest.
        let length = point[1].hypot(point[2]);
        if length < 1e-3 {
            return rotation;
        }
        let phase = point[2].atan2(point[1]);
        let angle = (target[2] / length).clamp(-1.0, 1.0).asin();
        let nearest = |angle: f32, to: f32| {
            use std::f32::consts::{PI, TAU};
            to + (angle - to + PI).rem_euclid(TAU) - PI
        };
        let options = [angle - phase, std::f32::consts::PI - angle - phase]
            .map(|a| nearest(a, rotation[0]));
        let x = if (options[0] - rotation[0]).abs() <= (options[1] - rotation[0]).abs() {
            options[0]
        } else {
            options[1]
        };
        let y = length * (x + phase).cos();
        let z = nearest(target[1].atan2(target[0]) - y.atan2(point[0]), rotation[1]);
        [x, z].map(|a| a.clamp(-AIM_LIMIT, AIM_LIMIT))
    }

    /// Projects a point fixed to the dome to normalised screen coordinates
    /// (-1..1 vertically, y up, x in the same unit). `None` if behind the camera.
    pub fn project_dome_point(&self, p: Vec3) -> Option<[f32; 2]> {
        let mut world = [0.0; 3];
        for (i, w) in world.iter_mut().enumerate() {
            *w = self.dome[0][i] * p[0] + self.dome[1][i] * p[1] + self.dome[2][i] * p[2]
                - self.position[i];
        }
        let depth = -dot(world, self.back);
        let t = (self.fov.to_radians() / 2.0).tan();
        (depth > 0.01).then(|| {
            [
                dot(world, self.right) / (depth * t),
                dot(world, self.up) / (depth * t),
            ]
        })
    }
}

/// Point on the dome at `theta` from the pole and `phi` around it.
pub fn dome_point(theta: f32, phi: f32) -> Vec3 {
    let theta = theta.min(FRAC_PI_2);
    [theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin()]
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angle_of_view_follows_the_table() {
        assert_eq!(angle_of_view(24.0), 73.7);
        assert_eq!(angle_of_view(200.0), 10.3);
        assert!((angle_of_view(42.5) - 47.0).abs() < 0.01);
        assert_eq!(angle_of_view(5.0), 73.7);
    }

    #[test]
    fn default_circle_is_centred() {
        let circle = Circle::for_image(900, 600);
        assert_eq!((circle.center, circle.radius), ([450.0, 300.0], 285.0));
    }

    #[test]
    fn export_keeps_the_photos_long_side() {
        let landscape = AspectRatio::FourThree.oriented(Orientation::Landscape);
        let portrait = AspectRatio::SixteenNine.oriented(Orientation::Portrait);
        assert_eq!(full_resolution(landscape, (6000, 4000), 16384), (6000, 4500));
        assert_eq!(full_resolution(portrait, (6000, 4000), 16384), (3375, 6000));
        assert_eq!(full_resolution(landscape, (20000, 9000), 16384), (16384, 12288));
    }

    #[test]
    fn dome_pole_projects_to_the_centre() {
        let p = View::hemisphere([0.0, 0.0]).project_dome_point([0.0, 1.0, 0.0]);
        assert_eq!(p, Some([0.0, 0.0]));
    }

    fn near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
    }

    #[test]
    fn aiming_keeps_the_grabbed_point_under_the_pointer() {
        for projection in [Projection::Natural, Projection::Straight] {
            for (rotation, roll) in [([0.0, 0.0], 0.0), ([0.4, -0.3], 0.0), ([-0.6, 0.5], 25.0)] {
                let view = View::virtual_camera(projection, rotation, roll, 35.0);
                let point = view.dome_point_at([0.3, -0.4]);
                assert!(near(view.project_dome_point(point).unwrap(), [0.3, -0.4]));
                assert!(near(view.aim(rotation, point, [0.3, -0.4]), rotation));

                let turned = view.aim(rotation, point, [-0.5, 0.2]);
                let view = View::virtual_camera(projection, turned, roll, 35.0);
                let now = view.project_dome_point(point).unwrap();
                assert!(near(now, [-0.5, 0.2]), "{projection:?} {rotation:?}: {now:?}");
            }
        }
    }

    #[test]
    fn straight_projection_keeps_lines_straight() {
        // Points along a straight line in the world, seen from the centre.
        let bend = |projection| {
            let view = View::virtual_camera(projection, [0.2, 0.1], 10.0, 24.0);
            let [a, b, c] = [-0.5f32, 0.1, 0.5].map(|x| {
                let p = [x, 1.0, 0.45];
                let n = dot(p, p).sqrt();
                view.project_dome_point(p.map(|v| v / n)).unwrap()
            });
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs()
        };
        assert!(bend(Projection::Straight) < 1e-5);
        assert!(bend(Projection::Natural) > 1e-2);
    }

    #[test]
    fn roll_turns_the_picture_clockwise() {
        let level = View::virtual_camera(Projection::Straight, [0.0; 2], 0.0, 24.0);
        let rolled = View::virtual_camera(Projection::Straight, [0.0; 2], 90.0, 24.0);
        let top = level.dome_point_at([0.0, 0.5]);
        assert!(near(rolled.project_dome_point(top).unwrap(), [0.5, 0.0]));
    }

    #[test]
    fn panorama_tilt_looks_up() {
        use std::f32::consts::FRAC_PI_2;
        let level = View::panorama_frame(FRAC_PI_2, 0.0, 30.0);
        let tilted = View::panorama_frame(FRAC_PI_2, 10.0, 30.0);
        let above = level.dome_point_at([0.0, 0.5]);
        assert!(tilted.project_dome_point(above).unwrap()[1] < 0.0);
    }
}
