use glam::{DMat3, DMat4, DQuat, DVec2, DVec3, Mat4};

/// An orbit camera around `target`. Z is up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub target: DVec3,
    /// Rotation about Z, radians. 0 looks along +Y (the Front view).
    pub yaw: f64,
    /// Elevation, radians. Positive looks down.
    pub pitch: f64,
    pub distance: f64,
    pub fov_y: f64,
    /// 0 = perspective, 1 = orthographic; in between while a view animation blends them. Standard views and
    /// views square to a sketch plane are orthographic, orbiting goes back to perspective (as observed).
    pub ortho: f64,
    /// Orthographic whatever the view (the View popover's field of view set to 0°).
    pub always_ortho: bool,
    /// Turn about the view direction, radians (the orientation cube's 90° buttons). Positive turns the picture
    /// counter-clockwise.
    pub roll: f64,
    /// How far from `target` the farthest thing drawn lies (0 = not known). The clipping range reaches it, so
    /// zooming in close to a small detail doesn't cut away the rest of a large project (#186).
    pub reach: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandardView {
    Default,
    Front,
    Back,
    Top,
    Bottom,
    Right,
    Left,
}

const HALF_PI: f64 = std::f64::consts::FRAC_PI_2;

impl Default for Camera {
    fn default() -> Self {
        // 26.202 at 1600×1000: a 13 mm square at the origin spans 306 px across (s36); 89.4 (matched to 26.200)
        // drew it 1.19× bigger.
        Self::standard(StandardView::Default, DVec3::ZERO, 106.1)
    }
}

impl Camera {
    pub fn standard(view: StandardView, target: DVec3, distance: f64) -> Self {
        let (yaw, pitch) = match view {
            // Observed: X runs to the lower right, Y to the upper right, Z up, both at the same slope (26.202:
            // a square at the origin is a symmetric diamond, s36).
            StandardView::Default => (-std::f64::consts::FRAC_PI_4, 0.52),
            StandardView::Front => (0.0, 0.0),
            StandardView::Back => (std::f64::consts::PI, 0.0),
            // Right looks from +X (+Y runs to the right), Left from -X (+Y to the left).
            StandardView::Right => (-HALF_PI, 0.0),
            StandardView::Left => (HALF_PI, 0.0),
            StandardView::Top => (0.0, HALF_PI),
            // Y up the screen, so X runs to the left (observed, whichever view came before).
            StandardView::Bottom => (std::f64::consts::PI, -HALF_PI),
        };
        let ortho = if view == StandardView::Default { 0.0 } else { 1.0 };
        Self { target, yaw, pitch, distance, fov_y: 30f64.to_radians(), ortho, always_ortho: false, roll: 0.0, reach: 0.0 }
    }

    /// How orthographic the projection is right now (0..1).
    pub fn ortho_amount(&self) -> f64 {
        if self.always_ortho { 1.0 } else { self.ortho.clamp(0.0, 1.0) }
    }

    pub fn is_ortho(&self) -> bool {
        self.ortho_amount() > 1.0 - 1e-6
    }

    /// Half the visible height at the target's depth; the same whatever the projection, so switching keeps the scale.
    fn half_height(&self) -> f64 {
        self.distance * (self.fov_y / 2.0).tan()
    }

    /// Another field of view (radians), the eye moving in or out so what's around the target keeps its size on screen and only
    /// the perspective changes.
    pub fn set_fov(&mut self, fov_y: f64) {
        if !fov_y.is_finite() || fov_y == self.fov_y {
            return;
        }
        let half = self.half_height();
        self.fov_y = fov_y.clamp(1f64.to_radians(), 150f64.to_radians());
        self.distance = (half / (self.fov_y / 2.0).tan()).clamp(1e-3, 1e7);
    }

    /// The field of view and eye distance actually used: blending towards orthographic narrows the view and
    /// backs the eye off (a dolly zoom), so the target plane keeps its size.
    fn effective(&self) -> (f64, f64) {
        let fov = (self.fov_y * (1.0 - self.ortho_amount())).max(self.fov_y * 0.01);
        (fov, self.half_height() / (fov / 2.0).tan())
    }

    /// Unit vector from the target towards the eye.
    pub fn back(&self) -> DVec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        DVec3::new(-sy * cp, -cy * cp, sp)
    }

    /// The eye position. For an orthographic view it's only a reference point at `distance` (rays are parallel).
    pub fn eye(&self) -> DVec3 {
        let d = if self.is_ortho() { self.distance } else { self.effective().1 };
        self.target + self.back() * d
    }

    /// Screen-right and screen-up directions in world space.
    pub fn basis(&self) -> (DVec3, DVec3) {
        let (sy, cy) = self.yaw.sin_cos();
        let right = DVec3::new(cy, -sy, 0.0);
        let up = self.back().cross(right).normalize_or(DVec3::Z);
        if self.roll == 0.0 {
            return (right, up);
        }
        let (sr, cr) = self.roll.sin_cos();
        (right * cr - up * sr, up * cr + right * sr)
    }

    pub fn view(&self) -> DMat4 {
        let (_, up) = self.basis();
        DMat4::look_at_rh(self.eye(), self.target, up)
    }

    pub fn proj(&self, aspect: f64) -> DMat4 {
        let aspect = aspect.max(1e-6);
        if self.is_ortho() {
            let (h, depth) = (self.half_height(), (self.distance * 100.0).max(self.distance + self.reach_beyond()));
            return DMat4::orthographic_rh(-h * aspect, h * aspect, -h, h, -depth, depth);
        }
        let (fov, d) = self.effective();
        let near = (d - self.distance * 50.0).max(d * 0.01).max(1e-4);
        let far = (d + self.distance * 100.0).max(d + self.reach_beyond());
        DMat4::perspective_rh(fov, aspect, near, far)
    }

    /// `reach` with a little room, and nothing for a value that isn't a sane length.
    fn reach_beyond(&self) -> f64 {
        if self.reach.is_finite() && self.reach > 0.0 { self.reach.min(1e9) * 1.02 } else { 0.0 }
    }

    /// This camera with `reach` set to the farthest of `boxes` (corners low, high) from the target.
    pub fn reaching(&self, boxes: impl IntoIterator<Item = ([f32; 3], [f32; 3])>) -> Camera {
        let t = self.target;
        let reach = boxes
            .into_iter()
            .map(|(lo, hi)| {
                let far = |axis: usize| (f64::from(lo[axis]) - t[axis]).abs().max((f64::from(hi[axis]) - t[axis]).abs());
                DVec3::new(far(0), far(1), far(2)).length()
            })
            .filter(|r| r.is_finite())
            .fold(0.0, f64::max);
        Camera { reach, ..*self }
    }

    pub fn view_proj(&self, size: DVec2) -> Mat4 {
        (self.proj(size.x / size.y.max(1.0)) * self.view()).as_mat4()
    }

    /// World point → pixel position (top-left origin) and depth; `None` behind the camera.
    pub fn project(&self, p: DVec3, size: DVec2) -> Option<(DVec2, f64)> {
        let clip = self.proj(size.x / size.y.max(1.0)) * self.view() * p.extend(1.0);
        if clip.w <= 1e-9 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        let depth = (p - self.eye()).dot(-self.back());
        Some((DVec2::new((ndc.x + 1.0) * 0.5 * size.x, (1.0 - ndc.y) * 0.5 * size.y), depth))
    }

    /// The ray through a pixel: origin and unit direction.
    pub fn ray(&self, px: DVec2, size: DVec2) -> (DVec3, DVec3) {
        let ndc = DVec2::new(px.x / size.x * 2.0 - 1.0, 1.0 - px.y / size.y * 2.0);
        let inv = (self.proj(size.x / size.y.max(1.0)) * self.view()).inverse();
        let near = inv.project_point3(ndc.extend(0.0));
        let far = inv.project_point3(ndc.extend(1.0));
        if self.is_ortho() {
            // Parallel rays, starting behind everything in view.
            return (near, -self.back());
        }
        (self.eye(), (far - near).normalize_or(-self.back()))
    }

    /// World units per pixel at the target's depth.
    pub fn world_per_pixel(&self, viewport_height: f64) -> f64 {
        2.0 * self.distance * (self.fov_y / 2.0).tan() / viewport_height.max(1.0)
    }

    pub fn orbit(&mut self, dx_px: f64, dy_px: f64) {
        self.ortho = 0.0;
        self.roll = 0.0;
        self.yaw += dx_px * 0.008;
        self.pitch = (self.pitch + dy_px * 0.008).clamp(-HALF_PI, HALF_PI);
    }

    /// Orbits about the screen's own axes, so the view turns over the top and underneath without a fixed up.
    pub fn orbit_free(&mut self, dx_px: f64, dy_px: f64) {
        self.ortho = 0.0;
        let (right, up) = self.basis();
        let turn = DQuat::from_axis_angle(up, -dx_px * 0.008) * DQuat::from_axis_angle(right, -dy_px * 0.008);
        self.set_orientation(turn * self.orientation());
    }

    /// Turns the model in front of the camera about the target: `turn` is an angle about the screen's right, its up
    /// and towards the person, right-handed. The camera goes round the other way.
    pub fn turn_model(&mut self, turn: DVec3) {
        if !turn.is_finite() {
            return;
        }
        self.ortho = 0.0;
        let q = self.orientation();
        self.set_orientation(q * DQuat::from_scaled_axis(-turn));
    }

    /// The view's frame (right, up, towards the eye) as a rotation.
    fn orientation(&self) -> DQuat {
        let (right, up) = self.basis();
        DQuat::from_mat3(&DMat3::from_cols(right, up, right.cross(up)))
    }

    /// The yaw, pitch and roll of a view's frame. Straight up or down the roll goes into the yaw.
    fn set_orientation(&mut self, q: DQuat) {
        let q = q.normalize();
        let (right, back) = (q * DVec3::X, q * DVec3::Z);
        let flat = back.x.hypot(back.y);
        self.pitch = back.z.atan2(flat);
        if flat < 1e-9 {
            self.yaw = (-right.y).atan2(right.x);
            self.roll = 0.0;
            return;
        }
        self.yaw = (-back.x).atan2(-back.y);
        self.roll = 0.0;
        let (r0, u0) = self.basis();
        let roll = (-right.dot(u0)).atan2(right.dot(r0));
        self.roll = if roll.abs() < 1e-9 { 0.0 } else { roll };
    }

    pub fn pan(&mut self, dx_px: f64, dy_px: f64, viewport_height: f64) {
        let (right, up) = self.basis();
        let k = self.world_per_pixel(viewport_height);
        self.target += (-right * dx_px + up * dy_px) * k;
    }

    /// Zooms by `factor` (<1 moves in), keeping the world point under the cursor fixed.
    /// Slides the target along the line of sight to the depth of `p` (a point of the model under the pointer), the eye
    /// and the picture staying put, so the next zoom closes in on that surface and slows down as it nears it, rather
    /// than flying through it towards a target behind (as observed). Not for orthographic views, where the distance
    /// is the scale.
    pub fn aim_at_depth(&mut self, p: DVec3) {
        if self.is_ortho() || !p.is_finite() {
            return;
        }
        let eye = self.eye();
        let forward = -self.back();
        let depth = (p - eye).dot(forward);
        let k = self.effective().1 / self.distance.max(1e-12);
        if depth.is_nan() || depth <= 1e-6 || !k.is_finite() || k <= 0.0 {
            return;
        }
        self.distance = (depth / k).clamp(1e-3, 1e7);
        self.target = eye + forward * (self.distance * k);
    }

    pub fn zoom_at(&mut self, factor: f64, cursor: DVec2, size: DVec2) {
        let factor = factor.clamp(0.2, 5.0);
        let (o, d) = self.ray(cursor, size);
        // Point under the cursor on the plane through the target facing the camera.
        let n = self.back();
        let denom = d.dot(n);
        let anchor = if denom.abs() > 1e-9 { o + d * ((self.target - o).dot(n) / denom) } else { self.target };
        self.target = anchor + (self.target - anchor) * factor;
        self.distance = (self.distance * factor).clamp(1e-3, 1e7);
    }

    /// Frames a bounding box.
    pub fn fit(&mut self, min: DVec3, max: DVec3) {
        let center = (min + max) / 2.0;
        let radius = ((max - min).length() / 2.0).max(1.0);
        self.target = center;
        self.distance = radius / (self.fov_y / 2.0).sin() * 1.15;
    }

    /// Smooth step between two cameras for view animations, taking the short way round in yaw.
    pub fn lerp(a: &Camera, b: &Camera, t: f64) -> Camera {
        let t = t.clamp(0.0, 1.0);
        Camera::blend(a, b, t * t * (3.0 - 2.0 * t))
    }

    /// The camera `s` of the way from `a` to `b`, already eased; `s` may run a little past 1 (a move that overshoots
    /// and settles). Never past straight up or down, and never more than fully flat.
    pub fn blend(a: &Camera, b: &Camera, s: f64) -> Camera {
        if s == 1.0 {
            return *b;
        }
        let dyaw = short_turn(b.yaw - a.yaw);
        let mut out = Camera {
            target: a.target.lerp(b.target, s),
            yaw: a.yaw + dyaw * s,
            pitch: (a.pitch + (b.pitch - a.pitch) * s).clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2),
            distance: a.distance * (b.distance / a.distance).powf(s),
            fov_y: a.fov_y + (b.fov_y - a.fov_y) * s,
            ortho: (a.ortho_amount() + (b.ortho_amount() - a.ortho_amount()) * s).clamp(0.0, 1.0),
            always_ortho: b.always_ortho,
            roll: 0.0,
            reach: a.reach.max(b.reach),
        };
        // A turned picture has no yaw and pitch worth following: the short way between the two frames.
        if a.roll != 0.0 || b.roll != 0.0 {
            out.set_orientation(a.orientation().slerp(b.orientation(), s));
        }
        out
    }

    /// A camera looking straight at a plane (the sketch-plane animation target).
    pub fn facing(normal: DVec3, up_hint: DVec3, target: DVec3, distance: f64) -> Camera {
        let n = normal.normalize_or(DVec3::Z);
        let pitch = n.z.clamp(-1.0, 1.0).asin();
        let yaw = if n.z.abs() > 0.999 {
            // Looking straight down/up: keep the plane's y axis pointing up the screen.
            if n.z > 0.0 { up_hint.x.atan2(up_hint.y) } else { (-up_hint.x).atan2(-up_hint.y) }
        } else {
            (-n.x).atan2(-n.y)
        };
        Camera { target, yaw, pitch, distance, fov_y: 30f64.to_radians(), ortho: 1.0, always_ortho: false, roll: 0.0, reach: 0.0 }
    }
}

/// An angle difference taken the short way round (−π..π).
fn short_turn(d: f64) -> f64 {
    let mut d = d % std::f64::consts::TAU;
    if d > std::f64::consts::PI {
        d -= std::f64::consts::TAU;
    } else if d < -std::f64::consts::PI {
        d += std::f64::consts::TAU;
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Zooming in over a surface nearer than the target slows down on it instead of flying through it.
    /// Another field of view changes the perspective, not the size (#229).
    #[test]
    fn a_field_of_view_keeps_the_size() {
        let size = DVec2::new(800.0, 600.0);
        for ortho in [0.0, 1.0] {
            let c = Camera { ortho, ..Camera::standard(StandardView::Default, DVec3::new(3.0, 4.0, 5.0), 90.0) };
            let (right, _) = c.basis();
            let at = |c: &Camera, p| c.project(p, size).map(|(s, _)| s).unwrap_or(DVec2::NAN);
            let (mid, side, back) = (c.target, c.target + right * 10.0, c.target + right * 10.0 - c.back() * 40.0);
            for fov in [15f64, 30.0, 60.0, 90.0] {
                let mut other = c;
                other.set_fov(fov.to_radians());
                assert!(at(&other, mid).distance(at(&c, mid)) < 1e-6 && at(&other, side).distance(at(&c, side)) < 1e-6, "{fov}");
                if ortho == 0.0 && fov != 30.0 {
                    assert!(at(&other, back).distance(at(&c, back)) > 2.0, "{fov}: the perspective changes");
                }
            }
        }
        let mut c = Camera::default();
        c.set_fov(f64::NAN);
        assert_eq!(c, Camera::default());
    }

    #[test]
    fn zooming_at_a_surface_never_passes_it() {
        let size = DVec2::new(800.0, 600.0);
        let mut c = Camera::default();
        let cursor = DVec2::new(500.0, 250.0);
        let (o, d) = c.ray(cursor, size);
        // A surface point halfway to the target's depth, under the pointer.
        let depth = (c.target - o).dot(-c.back()) / 2.0;
        let p = o + d * (depth / d.dot(-c.back()));
        let seen = c.project(p, size).unwrap();
        c.aim_at_depth(p);
        let again = c.project(p, size).unwrap();
        assert!(seen.0.distance(again.0) < 1e-6, "the picture stays put");
        for _ in 0..200 {
            c.aim_at_depth(p);
            c.zoom_at(0.88, cursor, size);
            assert!((p - c.eye()).dot(-c.back()) > 0.0, "still in front of the surface");
        }
    }

    #[test]
    fn ray_hits_the_target_through_the_centre() {
        let c = Camera::default();
        let size = DVec2::new(800.0, 600.0);
        let (o, d) = c.ray(size / 2.0, size);
        let to_target = (c.target - o).normalize();
        assert!(d.dot(to_target) > 0.9999);
        let (px, _) = c.project(c.target, size).unwrap_or_default();
        assert!((px - size / 2.0).length() < 1e-6);
    }

    #[test]
    fn top_view_looks_down() {
        let c = Camera::standard(StandardView::Top, DVec3::ZERO, 10.0);
        assert!((c.eye() - DVec3::new(0.0, 0.0, 10.0)).length() < 1e-6);
        let size = DVec2::new(100.0, 100.0);
        let (x, _) = c.project(DVec3::X, size).unwrap_or_default();
        let (y, _) = c.project(DVec3::Y, size).unwrap_or_default();
        assert!(x.x > 50.0 && (x.y - 50.0).abs() < 1e-6, "X goes right");
        assert!(y.y < 50.0 && (y.x - 50.0).abs() < 1e-6, "Y goes up");
    }

    #[test]
    fn front_view_has_z_up() {
        let c = Camera::standard(StandardView::Front, DVec3::ZERO, 10.0);
        let size = DVec2::new(100.0, 100.0);
        let (z, _) = c.project(DVec3::Z, size).unwrap_or_default();
        let (x, _) = c.project(DVec3::X, size).unwrap_or_default();
        assert!(z.y < 50.0 && x.x > 50.0);
    }

    #[test]
    fn side_views_look_from_their_own_side() {
        let back = |v| Camera::standard(v, DVec3::ZERO, 1.0).back();
        assert!(back(StandardView::Right).distance(DVec3::X) < 1e-9);
        assert!(back(StandardView::Left).distance(-DVec3::X) < 1e-9);
        assert!(back(StandardView::Front).distance(-DVec3::Y) < 1e-9);
        assert!(back(StandardView::Back).distance(DVec3::Y) < 1e-9);
        assert!(back(StandardView::Top).distance(DVec3::Z) < 1e-9);
    }

    #[test]
    fn standard_views_are_orthographic() {
        let size = DVec2::new(100.0, 100.0);
        let mut c = Camera::standard(StandardView::Front, DVec3::ZERO, 10.0);
        assert!(c.is_ortho());
        // A point in front of the target and one behind it land on the same pixel: no perspective.
        let (a, _) = c.project(DVec3::new(1.0, -3.0, 1.0), size).unwrap_or_default();
        let (b, _) = c.project(DVec3::new(1.0, 3.0, 1.0), size).unwrap_or_default();
        assert!((a - b).length() < 1e-6);
        // Rays are parallel to the view direction and start in front of the scene.
        let (o, d) = c.ray(DVec2::new(20.0, 70.0), size);
        assert!((d - DVec3::Y).length() < 1e-9 && o.y < -10.0);
        // The scale at the target is what the perspective view had.
        let p = Camera { ortho: 0.0, ..c };
        let (x_o, _) = c.project(DVec3::X, size).unwrap_or_default();
        let (x_p, _) = p.project(DVec3::X, size).unwrap_or_default();
        assert!((x_o - x_p).length() < 1e-6);
        c.orbit(5.0, 0.0);
        assert!(!c.is_ortho());
        assert!(!Camera::default().is_ortho());
    }

    #[test]
    fn free_orbit_turns_about_the_screen() {
        let frame = |c: &Camera| {
            let (r, u) = c.basis();
            (r, u, c.back())
        };
        // Like the fixed orbit from a level view, whichever way it's dragged.
        for (dx, dy) in [(40.0, 0.0), (-25.0, 0.0), (0.0, 30.0), (0.0, -30.0)] {
            let mut a = Camera::standard(StandardView::Front, DVec3::ZERO, 10.0);
            let mut b = a;
            a.orbit(dx, dy);
            b.orbit_free(dx, dy);
            let (f, g) = (frame(&a), frame(&b));
            assert!(f.0.distance(g.0) < 1e-9 && f.1.distance(g.1) < 1e-9 && f.2.distance(g.2) < 1e-9, "{dx} {dy}: {f:?} {g:?}");
        }
        // From the top, a sideways drag turns about the screen's up (Y), not about Z.
        let mut c = Camera::standard(StandardView::Top, DVec3::ZERO, 10.0);
        c.orbit_free(50.0, 0.0);
        let (_, up, back) = frame(&c);
        assert!(up.distance(DVec3::Y) < 1e-9 && back.x < -0.3, "{up:?} {back:?}");
        // Over the top, all the way round and back where it began.
        let mut c = Camera::standard(StandardView::Front, DVec3::ZERO, 10.0);
        let start = frame(&c);
        for k in 0..100 {
            c.orbit_free(0.0, std::f64::consts::TAU / 0.008 / 100.0);
            let (r, u, b) = frame(&c);
            assert!(r.distance(DVec3::X) < 1e-6, "step {k}: {r:?}");
            assert!((r.cross(u)).distance(b) < 1e-9 && c.yaw.is_finite() && c.roll.is_finite());
        }
        let end = frame(&c);
        assert!(start.1.distance(end.1) < 1e-6 && start.2.distance(end.2) < 1e-6);
    }

    /// The model turns with the hand: its near side goes right for a turn about up, down for one about right, and the
    /// picture counter-clockwise for one towards the person.
    #[test]
    fn turning_the_model() {
        let size = DVec2::new(100.0, 100.0);
        let near = |c: &Camera| c.target + c.back() * 2.0;
        let start = Camera { roll: 0.4, ..Camera::default() };
        let seen = |turn: DVec3, p: DVec3| {
            let mut c = start;
            c.turn_model(turn);
            assert!((c.eye().distance(c.target) - start.eye().distance(start.target)).abs() < 1e-6 && c.target == start.target);
            c.project(p, size).unwrap_or_default().0 - size / 2.0
        };
        let up = seen(DVec3::new(0.0, 0.2, 0.0), near(&start));
        assert!(up.x > 0.1 && up.y.abs() < 1e-6, "{up:?}");
        let right = seen(DVec3::new(0.2, 0.0, 0.0), near(&start));
        assert!(right.y > 0.1 && right.x.abs() < 1e-6, "{right:?}");
        let lean = seen(DVec3::new(0.0, 0.0, 0.2), start.target + start.basis().0 * 2.0);
        assert!(lean.x > 0.1 && lean.y < -0.1, "{lean:?}");
        let mut c = start;
        c.turn_model(DVec3::NAN);
        assert_eq!(c, start);
    }

    /// From a turned view back to a standard one: steadily, and exactly there at the end.
    #[test]
    fn a_turned_view_goes_back_the_short_way() {
        let mut a = Camera::standard(StandardView::Top, DVec3::ZERO, 10.0);
        for _ in 0..20 {
            a.orbit_free(31.0, 17.0);
        }
        let b = Camera::standard(StandardView::Default, DVec3::ZERO, 20.0);
        let whole = a.orientation().angle_between(b.orientation());
        for k in 1..10 {
            let c = Camera::blend(&a, &b, k as f64 / 10.0);
            let d = a.orientation().angle_between(c.orientation());
            assert!((d - whole * k as f64 / 10.0).abs() < 1e-6, "{k}: {d} of {whole}");
        }
        assert_eq!(Camera::blend(&a, &b, 1.0), b);
    }

    #[test]
    fn roll_turns_the_picture() {
        let size = DVec2::new(100.0, 100.0);
        let mut c = Camera::standard(StandardView::Front, DVec3::ZERO, 10.0);
        c.roll = std::f64::consts::FRAC_PI_2;
        // A quarter turn counter-clockwise: X, which pointed right, now points up the screen.
        let (x, _) = c.project(DVec3::X, size).unwrap_or_default();
        assert!(x.y < 50.0 - 1.0 && (x.x - 50.0).abs() < 1e-6, "{x:?}");
    }

    #[test]
    fn facing_matches_standard_views() {
        let f = Camera::facing(DVec3::new(0.0, -1.0, 0.0), DVec3::Z, DVec3::ZERO, 10.0);
        assert!((f.eye() - DVec3::new(0.0, -10.0, 0.0)).length() < 1e-6);
        let t = Camera::facing(DVec3::Z, DVec3::Y, DVec3::ZERO, 10.0);
        let s = Camera::standard(StandardView::Top, DVec3::ZERO, 10.0);
        assert!((t.yaw - s.yaw).abs() < 1e-9);
    }

    /// Zoomed in to a few millimetres on one corner of a 3 m project, the far end stays inside the clipping range (#186).
    #[test]
    fn a_close_zoom_keeps_the_far_end_of_a_big_project() {
        let size = DVec2::new(800.0, 600.0);
        let far_end = DVec3::new(3000.0, 0.0, 0.0);
        for ortho in [0.0, 1.0] {
            let close = Camera { ortho, distance: 2.0, ..Camera::standard(StandardView::Front, DVec3::ZERO, 2.0) };
            let depth = |c: &Camera| {
                let clip = c.proj(size.x / size.y) * c.view() * DVec3::new(0.0, 2500.0, 0.0).extend(1.0);
                clip.z / clip.w
            };
            // Without knowing the project, 2500 mm behind the target is past the far plane...
            assert!(depth(&close) > 1.0, "ortho {ortho}");
            // ...knowing it, it's drawn.
            let known = close.reaching([([-10.0, -10.0, -10.0], [far_end.x as f32, 2500.0, 10.0])]);
            assert!(known.reach > 3000.0);
            let z = depth(&known);
            assert!((0.0..1.0).contains(&z), "ortho {ortho}: {z}");
            // The picture itself doesn't change.
            let p = DVec3::new(1.0, 0.0, 0.5);
            assert_eq!(close.project(p, size).map(|(s, _)| s), known.project(p, size).map(|(s, _)| s));
        }
    }
}
