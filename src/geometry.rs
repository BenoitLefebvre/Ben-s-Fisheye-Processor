//! Fisheye projection maths.
//!
//! The photo is wrapped onto the inside of a unit hemisphere whose pole is +Y,
//! using the equidistant fisheye mapping (distance from the circle's centre is
//! proportional to the angle from the pole). Cameras then look at that dome.

use std::f32::consts::FRAC_PI_2;

pub type Vec3 = [f32; 3];

/// Distance of the outside camera from the dome's centre.
pub const CAMERA_DISTANCE: f32 = 0.99;

/// Focal lengths are those of a full-frame camera, whose picture is 36 mm long.
const FRAME_LENGTH: f32 = 36.0;
pub const FOCAL_MIN: f32 = 12.0;
pub const FOCAL_MAX: f32 = 200.0;
/// What fisheye lenses cover from edge to edge, in degrees.
pub const COVERS_MIN: f32 = 140.0;
pub const COVERS_MAX: f32 = 280.0;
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

/// How a fisheye lens spreads angles over its circle.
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
    /// How far from the centre light arriving at this angle lands, in units of
    /// its own. The shader does the same.
    pub fn spread(self, angle: f32) -> f32 {
        match self {
            Self::Equidistant => angle,
            Self::Equisolid => (angle / 2.0).sin(),
            Self::Stereographic => (angle / 2.0).tan(),
            Self::Orthographic => angle.sin(),
        }
    }
    /// Half of what a lens covers from edge to edge, given in degrees.
    pub fn half_angle(self, covers: f32) -> f32 {
        covers.clamp(COVERS_MIN, self.covers_max()).to_radians() / 2.0
    }
    /// The widest view a lens of this kind can have, in degrees.
    pub fn covers_max(self) -> f32 {
        if self == Self::Orthographic { 180.0 } else { COVERS_MAX }
    }
    /// Distance from the circle's centre (its edge being 1) of light arriving
    /// at this angle, for a lens whose edge is at `half`. In radians.
    pub fn radius(self, angle: f32, half: f32) -> f32 {
        self.spread(angle) / self.spread(half)
    }
    /// The angle of light arriving at this distance: the opposite of `radius`.
    fn angle(self, radius: f32, half: f32) -> f32 {
        let spread = radius * self.spread(half);
        match self {
            Self::Equidistant => spread,
            Self::Equisolid => 2.0 * spread.min(1.0).asin(),
            Self::Stereographic => 2.0 * spread.atan(),
            Self::Orthographic => spread.min(1.0).asin(),
        }
    }
    /// Where a direction is in the round photo: from its centre, x to the right
    /// and y down, the circle's edge being 1. Directions beyond the edge are
    /// put on it.
    pub fn place(self, [x, y, z]: Vec3, half: f32) -> [f32; 2] {
        let n = x.hypot(z);
        let radius = self.radius(n.atan2(y).min(half), half);
        [z, x].map(|v| v / n.max(1e-9) * radius)
    }
    /// The direction at a place in the round photo.
    pub fn direction(self, [right, down]: [f32; 2], half: f32) -> Vec3 {
        let radius = right.hypot(down);
        let (s, c) = self.angle(radius.min(1.0), half).sin_cos();
        [down / radius.max(1e-9) * s, c, right / radius.max(1e-9) * s]
    }
    /// The projection of a lens known by the name cameras store in photos.
    /// Only lenses whose makers or reviewers agree are listed.
    pub fn known(name: &str) -> Option<Self> {
        let name = name.to_lowercase().replace(' ', "").replace(".0", "");
        let has = |part: &str| name.contains(part);
        // Canon EF 8-15mm f/4L, Nikon 8-15mm f/3.5-4.5E.
        let zoom = has("8-15mm") && (has("fisheye") || has("f/3.5-4.5"));
        // Sigma 4.5mm f/2.8 and 8mm f/4. Sources disagree about its 8mm f/3.5.
        let sigma = has("4.5mmf2.8") || has("4.5mmf/2.8") || has("sigma8mmf4") || has("sigma8mmf/4");
        (zoom || sigma).then_some(Self::Equisolid)
    }
}

/// How to read the photo: where its circle is, its lens, what the circle
/// covers from edge to edge and how far it is turned, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fisheye {
    pub circle: Circle,
    pub lens: Lens,
    pub covers: f32,
    pub rotation: f32,
}

impl Fisheye {
    pub fn half_angle(&self) -> f32 {
        self.lens.half_angle(self.covers)
    }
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
        rotation_towards([out[0], self.slide(half), out[2]])
    }

    /// Half the size of the frame across the edge, as a tangent. `fov` is its
    /// vertical field of view in degrees.
    pub fn half(self, fov: f32, aspect: f32) -> f32 {
        let vertical = (fov.to_radians() / 2.0).tan();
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

    /// Puts the middle of the frame in this direction, as far as possible. `t`
    /// is half the picture's height, as a tangent.
    pub fn towards(self, [x, y, z]: Vec3, half: f32, t: f32) -> Self {
        let out = x.hypot(z);
        // Directions around the pole mean little close to it.
        let azimuth = if out < 0.05 { self.azimuth } else { z.atan2(x) };
        Self { azimuth, ..self.at(y / out.max(1e-3), half, t) }
    }

    /// Moves by a small step across the screen of `view`, without snapping.
    pub fn step(self, view: &View, [x, y]: [f32; 2], half: f32) -> Self {
        let t = (view.fov.to_radians() / 2.0).tan();
        let (_, along) = self.directions();
        let across: Vec3 = std::array::from_fn(|i| (view.right[i] * x + view.up[i] * y) * t);
        let height = Self { height: Some(self.slide(half) + across[1]), ..self }.slide(half);
        let unmoved = across[1].abs() < 1e-6;
        Self {
            azimuth: self.azimuth + dot(across, along),
            height: if unmoved { self.height } else { Some(height) },
            ..self
        }
    }

    fn at(self, height: f32, half: f32, t: f32) -> Self {
        let snaps = (height - half).abs() < 0.04 * t;
        let height = Self { height: Some(height), ..self }.slide(half);
        Self { height: (!snaps).then_some(height), ..self }
    }
}

/// The rotation that points a camera in this direction.
pub fn rotation_towards(direction: Vec3) -> [f32; 2] {
    use std::f32::consts::PI;
    let [x, y, z] = normalize(direction);
    let (a, b) = ((-z).atan2(y), x.clamp(-1.0, 1.0).asin());
    // The same direction, reached the other way around.
    let other = (a - PI.copysign(a), PI.copysign(b) - b);
    let size = |(a, b): (f32, f32)| a.abs().max(b.abs());
    let (a, b) = if size(other) < size((a, b)) { other } else { (a, b) };
    [a, b]
}

/// Vertical field of view in degrees of a picture of this shape taken with a
/// full-frame camera. The picture's long side is the camera's.
pub fn vertical_fov(focal_length: f32, aspect: f32) -> f32 {
    (FRAME_LENGTH / 2.0 / focal_length / aspect.max(1.0)).atan().to_degrees() * 2.0
}

/// The angles covered by a picture across and down its middle, in degrees.
pub fn coverage(projection: Projection, fov: f32, aspect: f32) -> [f32; 2] {
    // See `View::virtual_camera` for why angles are halved.
    let part = if projection == Projection::Natural { 4.0 } else { 2.0 };
    let across = ((fov.to_radians() / part).tan() * aspect).atan() * part;
    [across.to_degrees(), fov]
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

    /// A camera facing the hemisphere's edge with its frame moved towards the
    /// pole. Straight lines stay straight, and those towards the pole parallel.
    pub fn sliding(aim: EdgeAim, roll: f32, fov: f32, aspect: f32) -> Self {
        let (out, along) = aim.directions();
        let (right, up) = aim.orient(along, [0.0, 1.0, 0.0]);
        let height = aim.slide(aim.half(fov, aspect));
        Self {
            right,
            up,
            // Not at right angles to the frame: that is what a shift lens does.
            back: [-out[0], -height, -out[2]],
            position: [0.0; 3],
            fov,
            dome: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        }
        .rolled(roll)
    }

    /// `roll` tilts the horizon; positive turns the picture clockwise. `fov` is
    /// the vertical field of view. Both are in degrees.
    pub fn virtual_camera(
        projection: Projection,
        rotation: [f32; 2],
        roll: f32,
        fov: f32,
    ) -> Self {
        let view = match projection {
            // From the opposite side of the sphere angles are halved, so half
            // the angle of view covers the full angle on the dome.
            Projection::Natural => Self::from_below(rotation, fov / 2.0),
            Projection::Straight => {
                Self { position: [0.0; 3], ..Self::from_below(rotation, fov) }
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

    /// The roll, in degrees, that puts a direction straight above the middle of
    /// the picture. It fades out where the camera looks almost along it, and
    /// any roll is as good as another.
    pub fn roll_for(&self, up: Vec3) -> f32 {
        let world: Vec3 = std::array::from_fn(|i| {
            self.dome[0][i] * up[0] + self.dome[1][i] * up[1] + self.dome[2][i] * up[2]
        });
        let (x, y) = (dot(world, self.right), dot(world, self.up));
        let t = ((x.hypot(y) - 0.1) / 0.3).clamp(0.0, 1.0);
        (-x).atan2(y).to_degrees() * t * t * (3.0 - 2.0 * t)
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
    /// from the current `rotation` and turning up to `limit` from the photo's
    /// centre.
    pub fn aim(&self, rotation: [f32; 2], point: Vec3, screen: [f32; 2], limit: f32) -> [f32; 2] {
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
        [x, z].map(|a| a.clamp(-limit, limit))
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

pub fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn normalize(v: Vec3) -> Vec3 {
    let length = dot(v, v).sqrt();
    v.map(|x| x / length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focal_lengths_are_those_of_a_full_frame_camera() {
        // A 24 mm lens covers 73.7 x 53.1 degrees, and the same when turned.
        for (aspect, expected) in [(1.5, [73.7, 53.1]), (1.0 / 1.5, [53.1, 73.7])] {
            let [across, down] = coverage(Projection::Straight, vertical_fov(24.0, aspect), aspect);
            assert!((across - expected[0]).abs() < 0.1 && (down - expected[1]).abs() < 0.1, "{across} {down}");
        }
        // The first picture is as wide as it was when 18 mm was called 24 mm.
        assert!((vertical_fov(18.0, 4.0 / 3.0) - 73.74).abs() < 0.01);
    }

    #[test]
    fn coverage_is_what_the_picture_shows() {
        for projection in [Projection::Natural, Projection::Straight] {
            let view = View::virtual_camera(projection, [0.0; 2], 0.0, 60.0);
            let [across, down] = coverage(projection, 60.0, 1.5);
            for (screen, angle) in [([1.5, 0.0], across), ([0.0, 1.0], down)] {
                let shown = view.dome_point_at(screen)[1].acos().to_degrees() * 2.0;
                assert!((shown - angle).abs() < 0.5, "{projection:?}: {shown} {angle}");
            }
        }
    }

    #[test]
    fn places_in_the_photo_and_directions_match() {
        for lens in Lens::ALL {
            for covers in [150.0, 180.0, 220.0, 280.0] {
                let half = lens.half_angle(covers);
                assert!((lens.radius(half, half) - 1.0).abs() < 1e-5);
                for place in [[0.0, 0.0], [0.3, -0.5], [-0.7, 0.1], [0.6, 0.799]] {
                    let back = lens.place(lens.direction(place, half), half);
                    assert!(near(back, place), "{lens:?} {covers} {place:?} {back:?}");
                }
            }
            // The bottom of the photo is +X, its right +Z.
            assert!(near(lens.place([1.0, 0.0, 0.0], FRAC_PI_2), [0.0, 1.0]));
            assert!(near(lens.place([0.0, -0.5, 0.5], FRAC_PI_2), [1.0, 0.0]));
        }
    }

    #[test]
    fn roll_puts_up_above_the_middle() {
        for up in [[-1.0, 0.1, 0.1], [0.0, 1.0, 0.0], [0.2, -1.0, 0.3]].map(normalize) {
            for rotation in [[0.6, 0.9], [-0.9, -0.7], [1.2, 0.1]] {
                let roll = View::virtual_camera(Projection::Straight, rotation, 0.0, 60.0).roll_for(up);
                let view = View::virtual_camera(Projection::Straight, rotation, roll, 60.0);
                // A step from the middle towards up goes up the screen.
                let middle = view.dome_point_at([0.0; 2]);
                let step = normalize(std::array::from_fn(|i| middle[i] + 0.05 * up[i]));
                let [x, y] = view.project_dome_point(step).unwrap();
                assert!(x.abs() < 1e-3 && y > 0.01, "{up:?} {rotation:?}: {x} {y}");
            }
        }
    }

    #[test]
    fn a_camera_points_where_asked() {
        for direction in [[0.0, 1.0, 0.0], [0.5, 0.7, -0.5], [-0.9, 0.1, 0.3], [-0.9, -0.3, 0.2], [0.2, -0.3, 0.9]].map(normalize) {
            let view = View::virtual_camera(Projection::Straight, rotation_towards(direction), 0.0, 50.0);
            assert!(near(view.project_dome_point(direction).unwrap(), [0.0, 0.0]), "{direction:?}");
            for side in SIDES {
                let aim = EdgeAim::new(side);
                let half = aim.half(20.0, 1.5);
                let aim = aim.towards(direction, half, 0.17);
                let view = View::sliding(aim, 0.0, 20.0, 1.5);
                // It reaches neither past the edge nor up to the pole.
                if direction[1] > half && direction[1] < 0.9 {
                    let middle = view.project_dome_point(direction).unwrap();
                    assert!(near(middle, [0.0, 0.0]), "{side:?} {direction:?} {middle:?}");
                }
            }
        }
    }

    #[test]
    fn known_lenses_are_recognised() {
        for name in [
            "EF8-15mm f/4L FISHEYE USM",
            "AF-S Fisheye Nikkor 8-15mm f/3.5-4.5E ED",
            "8.0-15.0 mm f/3.5-4.5",
            "4.5mm F2.8 EX DC HSM Circular Fisheye",
            "Sigma 8mm F4 EX Circular Fisheye",
        ] {
            assert_eq!(Lens::known(name), Some(Lens::Equisolid), "{name}");
        }
        for name in ["", "EF24-70mm f/2.8L II USM", "Sigma 8mm F3.5 EX DG Circular Fisheye", "18.0-55.0 mm f/3.5-5.6"] {
            assert_eq!(Lens::known(name), None, "{name}");
        }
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
        let p = View::virtual_camera(Projection::Natural, [0.0; 2], 0.0, 60.0).project_dome_point([0.0, 1.0, 0.0]);
        assert_eq!(p, Some([0.0, 0.0]));
    }

    fn near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
    }

    #[test]
    fn aiming_keeps_the_grabbed_point_under_the_pointer() {
        for projection in [Projection::Natural, Projection::Straight] {
            for (rotation, roll) in [([0.0, 0.0], 0.0), ([0.4, -0.3], 0.0), ([-0.6, 0.5], 25.0)] {
                let view = View::virtual_camera(projection, rotation, roll, 54.4);
                let point = view.dome_point_at([0.3, -0.4]);
                assert!(near(view.project_dome_point(point).unwrap(), [0.3, -0.4]));
                assert!(near(view.aim(rotation, point, [0.3, -0.4], FRAC_PI_2), rotation));

                let turned = view.aim(rotation, point, [-0.5, 0.2], FRAC_PI_2);
                let view = View::virtual_camera(projection, turned, roll, 54.4);
                let now = view.project_dome_point(point).unwrap();
                assert!(near(now, [-0.5, 0.2]), "{projection:?} {rotation:?}: {now:?}");
            }
        }
    }

    #[test]
    fn straight_projection_keeps_lines_straight() {
        // Points along a straight line in the world, seen from the centre.
        let bend = |projection| {
            let view = View::virtual_camera(projection, [0.2, 0.1], 10.0, 73.7);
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
            for fov in [73.7, 39.6, 10.3] {
                let aim = EdgeAim::new(side);
                let view = View::sliding(aim, 0.0, fov, 1.5);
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
                let view = View::sliding(aim, 0.0, 73.7, 1.5);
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
                let half = aim.half(54.4, 1.5);
                let view = View::sliding(aim, roll, 54.4, 1.5);
                let point = view.dome_point_at([0.1, 0.2]);
                let moved = aim.follow(&view, point, [0.25, 0.05], half);
                let now = View::sliding(moved, roll, 54.4, 1.5).project_dome_point(point).unwrap();
                assert!(near(now, [0.25, 0.05]), "{side:?} {now:?}");
            }
        }
        let aim = EdgeAim { height: Some(0.8), ..EdgeAim::new(Side::Bottom) };
        let half = aim.half(73.7, 1.5);
        let view = View::sliding(aim, 0.0, 73.7, 1.5);
        let (edge, _) = aim.directions();
        assert_eq!(aim.follow(&view, edge, [0.0, -0.98], half).height, None);
        assert!(aim.follow(&view, edge, [0.0, -0.8], half).height.is_some());
    }

    #[test]
    fn switching_to_a_sliding_frame_keeps_the_direction() {
        for side in SIDES {
            let aim = EdgeAim { azimuth: EdgeAim::new(side).azimuth + 0.2, ..EdgeAim::new(side) };
            let half = aim.half(54.4, 1.5);
            let back = EdgeAim::from_rotation(aim.to_rotation(half));
            assert_eq!(back.side, side);
            assert!((back.azimuth - aim.azimuth).sin().abs() < 1e-3);
        }
        assert_eq!(EdgeAim::from_rotation([0.0; 2]), EdgeAim::new(Side::Bottom));
    }

    #[test]
    fn every_lens_reaches_the_edge_at_90_degrees() {
        for lens in Lens::ALL {
            assert_eq!(lens.radius(0.0, FRAC_PI_2), 0.0);
            assert!((lens.radius(FRAC_PI_2, FRAC_PI_2) - 1.0).abs() < 1e-6, "{lens:?}");
        }
    }

    #[test]
    fn roll_turns_the_picture_clockwise() {
        let level = View::virtual_camera(Projection::Straight, [0.0; 2], 0.0, 73.7);
        let rolled = View::virtual_camera(Projection::Straight, [0.0; 2], 90.0, 73.7);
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
