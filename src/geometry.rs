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

/// How a fisheye lens spreads angles over its circle. The circle's edge is
/// taken to be 90 degrees from its centre.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lens {
    #[default]
    Equidistant,
    Equisolid,
    Stereographic,
    Orthographic,
}

impl Lens {
    pub const ALL: [Self; 4] =
        [Self::Equidistant, Self::Equisolid, Self::Stereographic, Self::Orthographic];
    pub fn label(self) -> &'static str {
        match self {
            Self::Equidistant => "Equidistant (usual)",
            Self::Equisolid => "Equisolid",
            Self::Stereographic => "Stereographic",
            Self::Orthographic => "Orthographic",
        }
    }
    /// Distance from the circle's centre (its edge being 1) of light arriving
    /// at this angle, in radians. The shader does the same.
    pub fn radius(self, angle: f32) -> f32 {
        match self {
            Self::Equidistant => angle / FRAC_PI_2,
            Self::Equisolid => (angle / 2.0).sin() * std::f32::consts::SQRT_2,
            Self::Stereographic => (angle / 2.0).tan(),
            Self::Orthographic => angle.sin(),
        }
    }
}

/// How to read the photo: where its circle is, its lens, and how far it is
/// turned, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fisheye {
    pub circle: Circle,
    pub lens: Lens,
    pub rotation: f32,
}

/// The side of the picture where the hemisphere's edge is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Bottom,
    Left,
    Right,
    Top,
}

/// Aim of a camera that slides its frame instead of tilting, like a shift
/// lens. It always faces the hemisphere's edge, so lines running towards the
/// pole stay parallel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeAim {
    pub side: Side,
    /// Position along the hemisphere's edge, in radians. Zero is the bottom of
    /// the photo, a quarter turn its right.
    pub azimuth: f32,
    /// How far the frame's middle is above the edge, as a tangent. `None` keeps
    /// the edge exactly on the picture's border, whatever the zoom.
    pub height: Option<f32>,
}

/// Tangent of the furthest angle from the edge that a sliding frame may show.
/// The picture is stretched more and more beyond.
const SLIDE_LIMIT: f32 = 3.73;

impl EdgeAim {
    /// The photo's edge on this side, with the photo upright.
    pub fn new(side: Side) -> Self {
        let azimuth = match side {
            Side::Bottom => 0.0,
            Side::Right => FRAC_PI_2,
            Side::Top => std::f32::consts::PI,
            Side::Left => -FRAC_PI_2,
        };
        Self { side, azimuth, height: None }
    }

    /// The nearest aim to a camera turned by `rotation`.
    pub fn from_rotation(rotation: [f32; 2]) -> Self {
        let [x, _, z] = View::from_below(rotation, 1.0).dome_point_at([0.0; 2]);
        if x.hypot(z) < 0.05 {
            return Self::new(Side::Bottom);
        }
        let side = match (x.abs() >= z.abs(), x > 0.0, z > 0.0) {
            (true, true, _) => Side::Bottom,
            (true, false, _) => Side::Top,
            (false, _, true) => Side::Right,
            (false, _, false) => Side::Left,
        };
        Self { side, azimuth: z.atan2(x), height: None }
    }

    /// The rotation that points an ordinary camera at the middle of the frame.
    pub fn to_rotation(self, half: f32) -> [f32; 2] {
        let (out, _) = self.directions();
        let height = self.slide(half);
        let [x, y, z] = normalize([out[0], height, out[2]]);
        [(-z).atan2(y), x.asin()].map(|a| a.clamp(-AIM_LIMIT, AIM_LIMIT))
    }

    /// Half the size of the frame across the edge, as a tangent.
    pub fn half(self, focal_length: f32, aspect: f32) -> f32 {
        let vertical = (angle_of_view(focal_length).to_radians() / 2.0).tan();
        match self.side {
            Side::Bottom | Side::Top => vertical,
            Side::Left | Side::Right => vertical * aspect,
        }
    }

    fn slide(self, half: f32) -> f32 {
        self.height.unwrap_or(half).clamp(0.0, (SLIDE_LIMIT - half).max(half))
    }

    /// Towards the edge, and along it.
    fn directions(self) -> (Vec3, Vec3) {
        let (s, c) = self.azimuth.sin_cos();
        ([c, 0.0, s], [-s, 0.0, c])
    }

    /// Right and up in the picture, given the directions along the edge and
    /// towards the pole.
    fn orient(self, along: Vec3, pole: Vec3) -> (Vec3, Vec3) {
        let minus = |v: Vec3| v.map(|x| -x);
        match self.side {
            Side::Bottom => (along, pole),
            Side::Left => (pole, minus(along)),
            Side::Right => (minus(pole), along),
            Side::Top => (minus(along), minus(pole)),
        }
    }

    /// Moves so that the point of the dome grabbed earlier is at a screen point
    /// of `view`. Close to the picture's border, the edge snaps to it.
    pub fn follow(self, view: &View, point: Vec3, [x, y]: [f32; 2], half: f32) -> Self {
        let t = (view.fov.to_radians() / 2.0).tan();
        let (_, along) = self.directions();
        let across: Vec3 = std::array::from_fn(|i| (view.right[i] * x + view.up[i] * y) * t);
        let (along, up) = (dot(across, along), across[1]);
        let steepness = point[1] / point[0].hypot(point[2]).max(1e-3);
        let height = steepness * (1.0 + along * along).sqrt() - up;
        Self { azimuth: point[2].atan2(point[0]) - along.atan(), ..self.at(height, half, t) }
    }

    /// The same for the hemisphere view, moving by the difference between the
    /// grabbed point and the one now under the pointer.
    pub fn nudge(self, grabbed: Vec3, now: Vec3, half: f32, t: f32) -> Self {
        let elevation = |p: Vec3| p[1].atan2(p[0].hypot(p[2]));
        let turn = grabbed[2].atan2(grabbed[0]) - now[2].atan2(now[0]);
        let turn = turn.sin().atan2(turn.cos());
        // Directions around the pole mean little close to it.
        let near_pole = elevation(grabbed).max(elevation(now)) > 1.3;
        let angle = self.slide(half).atan() + elevation(grabbed) - elevation(now);
        let height = angle.clamp(0.0, 1.5).tan();
        let azimuth = self.azimuth + if near_pole { 0.0 } else { turn };
        Self { azimuth, ..self.at(height, half, t) }
    }

    fn at(self, height: f32, half: f32, t: f32) -> Self {
        let snaps = (height - half).abs() < 0.04 * t;
        let height = Self { height: Some(height), ..self }.slide(half);
        Self { height: (!snaps).then_some(height), ..self }
    }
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

    /// A camera facing the hemisphere's edge with its frame moved towards the
    /// pole. Straight lines stay straight, and those towards the pole parallel.
    pub fn sliding(aim: EdgeAim, roll: f32, focal_length: f32, aspect: f32) -> Self {
        let (out, along) = aim.directions();
        let (right, up) = aim.orient(along, [0.0, 1.0, 0.0]);
        let height = aim.slide(aim.half(focal_length, aspect));
        Self {
            right,
            up,
            // Not at right angles to the frame: that is what a shift lens does.
            back: [-out[0], -height, -out[2]],
            position: [0.0; 3],
            fov: angle_of_view(focal_length),
            dome: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        }
        .rolled(roll)
    }

    /// The hemisphere seen with the middle of a sliding frame at the centre.
    pub fn hemisphere_sliding(aim: EdgeAim, half: f32) -> Self {
        let (out, along) = aim.directions();
        let height = aim.slide(half);
        let ahead = normalize([out[0], height, out[2]]);
        let pole = normalize([-height * out[0], 1.0, -height * out[2]]);
        let (right, up) = aim.orient(along, pole);
        let back = ahead.map(|v| -v);
        Self {
            right,
            up,
            back,
            position: back.map(|v| v * CAMERA_DISTANCE),
            fov: HEMISPHERE_VIEW_FOV,
            dome: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        }
    }

    /// `roll` tilts the horizon, in degrees; positive turns the picture clockwise.
    pub fn virtual_camera(
        projection: Projection,
        rotation: [f32; 2],
        roll: f32,
        focal_length: f32,
    ) -> Self {
        let angle = angle_of_view(focal_length);
        let view = match projection {
            // From the opposite side of the sphere angles are halved, so half
            // the angle of view covers the full angle on the dome.
            Projection::Natural => Self::from_below(rotation, angle / 2.0),
            Projection::Straight => {
                Self { position: [0.0; 3], ..Self::from_below(rotation, angle) }
            }
        };
        view.rolled(roll)
    }

    fn rolled(self, roll: f32) -> Self {
        let (s, c) = roll.to_radians().sin_cos();
        let (right, up) = (self.right, self.up);
        Self {
            right: std::array::from_fn(|i| c * right[i] + s * up[i]),
            up: std::array::from_fn(|i| c * up[i] - s * right[i]),
            ..self
        }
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
        // `back` may lean, for a sliding frame; depth is measured straight on.
        let depth = -dot(world, cross(self.right, self.up));
        let t = (self.fov.to_radians() / 2.0).tan();
        (depth > 0.01).then(|| {
            [
                (dot(world, self.right) / depth + dot(self.back, self.right)) / t,
                (dot(world, self.up) / depth + dot(self.back, self.up)) / t,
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

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalize(v: Vec3) -> Vec3 {
    let length = dot(v, v).sqrt();
    v.map(|x| x / length)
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

    const SIDES: [Side; 4] = [Side::Bottom, Side::Left, Side::Right, Side::Top];

    #[test]
    fn a_sliding_frame_puts_the_edge_on_its_border() {
        for side in SIDES {
            for focal in [24.0, 50.0, 200.0] {
                let aim = EdgeAim::new(side);
                let view = View::sliding(aim, 0.0, focal, 1.5);
                let expected = match side {
                    Side::Bottom => [0.0, -1.0],
                    Side::Top => [0.0, 1.0],
                    Side::Left => [-1.5, 0.0],
                    Side::Right => [1.5, 0.0],
                };
                let (edge, _) = aim.directions();
                assert!(near(view.project_dome_point(edge).unwrap(), expected), "{side:?}");
                // Upright: the photo's top is up in the picture.
                assert!(near(view.project_dome_point(view.dome_point_at([0.2, 0.3])).unwrap(), [0.2, 0.3]));
                assert!(side != Side::Right || view.up[0] < -0.99, "{:?}", view.up);
            }
        }
    }

    #[test]
    fn a_sliding_frame_keeps_lines_to_the_pole_upright() {
        for azimuth in [0.0, 0.7, 3.0] {
            for height in [None, Some(0.2), Some(1.5)] {
                let aim = EdgeAim { side: Side::Bottom, azimuth, height };
                let view = View::sliding(aim, 0.0, 24.0, 1.5);
                let (out, along) = aim.directions();
                // A vertical line in the world, off to the side.
                let x = [0.3, 0.9, 1.6].map(|h| {
                    let p = std::array::from_fn(|i| out[i] + 0.6 * along[i] + if i == 1 { h } else { 0.0 });
                    view.project_dome_point(normalize(p)).unwrap()[0]
                });
                assert!((x[0] - x[1]).abs() < 1e-5 && (x[1] - x[2]).abs() < 1e-5, "{x:?}");
            }
        }
    }

    #[test]
    fn a_sliding_frame_follows_the_pointer_and_snaps() {
        for side in SIDES {
            for roll in [0.0, 20.0] {
                let aim = EdgeAim { height: Some(1.2), ..EdgeAim::new(side) };
                let half = aim.half(35.0, 1.5);
                let view = View::sliding(aim, roll, 35.0, 1.5);
                let point = view.dome_point_at([0.1, 0.2]);
                let moved = aim.follow(&view, point, [0.25, 0.05], half);
                let now = View::sliding(moved, roll, 35.0, 1.5).project_dome_point(point).unwrap();
                assert!(near(now, [0.25, 0.05]), "{side:?} {now:?}");
            }
        }
        let aim = EdgeAim { height: Some(0.8), ..EdgeAim::new(Side::Bottom) };
        let half = aim.half(24.0, 1.5);
        let view = View::sliding(aim, 0.0, 24.0, 1.5);
        let (edge, _) = aim.directions();
        assert_eq!(aim.follow(&view, edge, [0.0, -0.98], half).height, None);
        assert!(aim.follow(&view, edge, [0.0, -0.8], half).height.is_some());
    }

    #[test]
    fn switching_to_a_sliding_frame_keeps_the_direction() {
        for side in SIDES {
            let aim = EdgeAim { azimuth: EdgeAim::new(side).azimuth + 0.2, ..EdgeAim::new(side) };
            let half = aim.half(35.0, 1.5);
            let back = EdgeAim::from_rotation(aim.to_rotation(half));
            assert_eq!(back.side, side);
            assert!((back.azimuth - aim.azimuth).sin().abs() < 1e-3);
        }
        assert_eq!(EdgeAim::from_rotation([0.0; 2]), EdgeAim::new(Side::Bottom));
    }

    #[test]
    fn every_lens_reaches_the_edge_at_90_degrees() {
        for lens in Lens::ALL {
            assert_eq!(lens.radius(0.0), 0.0);
            assert!((lens.radius(FRAC_PI_2) - 1.0).abs() < 1e-6, "{lens:?}");
        }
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
