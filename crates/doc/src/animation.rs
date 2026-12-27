//! Non-destructive camera paths and object/assembly animation saved with the project.
//! CAD geometry and History are never mutated during animation playback or scrubbing.

use glam::{DMat4, DQuat, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::{Document, ItemId};

pub const ANIM_DURATION: (f64, f64) = (0.5, 300.0);
pub const MAX_CAMERA_KEYS: usize = 256;
pub const MAX_OBJECT_TRACKS: usize = 512;
pub const MAX_KEYS_PER_TRACK: usize = 256;

/// Interpolation curve between two adjacent keyframes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    /// Smooth ease-in and ease-out (cubic smoothstep / Catmull-Rom spline for camera paths).
    #[default]
    Smooth,
    Linear,
    EaseIn,
    EaseOut,
    /// Holds the previous value until the next keyframe.
    Step,
}

impl Easing {
    pub fn label(self) -> &'static str {
        match self {
            Easing::Smooth => "Smooth",
            Easing::Linear => "Linear",
            Easing::EaseIn => "Ease In",
            Easing::EaseOut => "Ease Out",
            Easing::Step => "Step",
        }
    }

    pub fn apply(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Smooth => t * t * (3.0 - 2.0 * t),
            Easing::Linear => t,
            Easing::EaseIn => t * t,
            Easing::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            Easing::Step => {
                if t >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// Optional camera aim lock for a camera keyframe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum LookAt {
    /// Aim follows the keyframe's own target.
    #[default]
    Free,
    /// Aim stays locked onto a fixed world point.
    Point { point: [f64; 3] },
    /// Aim tracks a body's or folder's center (including its animated offset).
    Body { body: ItemId },
}

/// One keyframed camera shot along the timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameraKey {
    pub id: ItemId,
    pub name: String,
    /// Time in seconds from the start of the timeline.
    pub time: f64,
    pub target: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub distance: f64,
    /// Vertical field of view in radians.
    #[serde(default = "default_fov")]
    pub fov_y: f64,
    #[serde(default)]
    pub roll: f64,
    #[serde(default)]
    pub ortho: f64,
    #[serde(default)]
    pub easing: Easing,
    #[serde(default)]
    pub look_at: LookAt,
}

fn default_fov() -> f64 {
    30.0f64.to_radians()
}

impl CameraKey {
    /// Unit vector from `target` toward the eye.
    pub fn back(&self) -> DVec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        DVec3::new(-sy * cp, -cy * cp, sp)
    }

    /// World eye position of this shot.
    pub fn eye(&self) -> DVec3 {
        DVec3::from_array(self.target) + self.back() * self.distance
    }

    pub fn sanitized(mut self) -> Option<Self> {
        let ok = self.time.is_finite()
            && self.target.iter().all(|v| v.is_finite())
            && self.yaw.is_finite()
            && self.pitch.is_finite()
            && self.distance.is_finite()
            && self.fov_y.is_finite()
            && self.roll.is_finite()
            && self.ortho.is_finite();
        if !ok {
            return None;
        }
        self.name = self.name.trim().chars().take(100).collect();
        if self.name.is_empty() {
            self.name = "Shot".into();
        }
        self.time = self.time.clamp(0.0, ANIM_DURATION.1);
        self.pitch = self.pitch.clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
        self.distance = self.distance.clamp(1e-3, 1e7);
        self.fov_y = self.fov_y.clamp(1f64.to_radians(), 150f64.to_radians());
        self.ortho = self.ortho.clamp(0.0, 1.0);
        if let LookAt::Point { point } = self.look_at
            && !point.iter().all(|v| v.is_finite())
        {
            self.look_at = LookAt::Free;
        }
        Some(self)
    }
}

/// Evaluated camera state at a point in time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPose {
    pub target: DVec3,
    pub yaw: f64,
    pub pitch: f64,
    pub distance: f64,
    pub fov_y: f64,
    pub roll: f64,
    pub ortho: f64,
}

impl CameraPose {
    pub fn from_key(k: &CameraKey) -> Self {
        Self {
            target: DVec3::from_array(k.target),
            yaw: k.yaw,
            pitch: k.pitch,
            distance: k.distance,
            fov_y: k.fov_y,
            roll: k.roll,
            ortho: k.ortho,
        }
    }

    /// Re-aims this pose from `eye` toward `target`, keeping `fov_y`, `roll`, and `ortho`.
    pub fn from_eye_target(eye: DVec3, target: DVec3, fov_y: f64, roll: f64, ortho: f64) -> Self {
        let rel = eye - target;
        let distance = rel.length().clamp(1e-3, 1e7);
        let back = rel / distance;
        let flat = back.x.hypot(back.y);
        let pitch = back.z.atan2(flat).clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
        let yaw = if flat < 1e-9 { 0.0 } else { (-back.x).atan2(-back.y) };
        Self { target, yaw, pitch, distance, fov_y, roll, ortho }
    }
}

/// One transform/visibility keyframe for a body or folder (relative to its resting CAD pose).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectKey {
    /// Time in seconds.
    pub time: f64,
    /// World offset in mm from the resting CAD position.
    #[serde(default)]
    pub translation: [f64; 3],
    /// Euler XYZ rotation in degrees about the resting pivot.
    #[serde(default)]
    pub rotation: [f64; 3],
    /// Scale multiplier about the resting pivot (default `[1, 1, 1]`).
    #[serde(default = "unit_scale")]
    pub scale: [f64; 3],
    /// Opacity multiplier (0..1, default 1).
    #[serde(default = "one_f32")]
    pub opacity: f32,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub easing: Easing,
}

fn unit_scale() -> [f64; 3] {
    [1.0; 3]
}

fn one_f32() -> f32 {
    1.0
}

fn yes() -> bool {
    true
}

impl Default for ObjectKey {
    fn default() -> Self {
        Self { time: 0.0, translation: [0.0; 3], rotation: [0.0; 3], scale: [1.0; 3], opacity: 1.0, visible: true, easing: Easing::Smooth }
    }
}

impl ObjectKey {
    pub fn sanitized(mut self) -> Option<Self> {
        let ok = self.time.is_finite()
            && self.translation.iter().all(|v| v.is_finite())
            && self.rotation.iter().all(|v| v.is_finite())
            && self.scale.iter().all(|v| v.is_finite())
            && self.opacity.is_finite();
        if !ok {
            return None;
        }
        self.time = self.time.clamp(0.0, ANIM_DURATION.1);
        for v in &mut self.translation {
            *v = v.clamp(-1e7, 1e7);
        }
        for v in &mut self.rotation {
            *v = v.clamp(-36_000.0, 36_000.0);
        }
        for v in &mut self.scale {
            *v = v.clamp(1e-3, 1e4);
        }
        self.opacity = self.opacity.clamp(0.0, 1.0);
        Some(self)
    }

    pub fn is_identity(&self) -> bool {
        self.translation == [0.0; 3]
            && self.rotation == [0.0; 3]
            && self.scale == [1.0; 3]
            && (self.opacity - 1.0).abs() < 1e-6
            && self.visible
    }
}

/// Keyframes animating a single body or folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectTrack {
    pub item: ItemId,
    /// Optional custom pivot point in world mm; `None` uses the item's resting bounding-box center.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot: Option<[f64; 3]>,
    pub keys: Vec<ObjectKey>,
}

/// Evaluated world-space transform and visibility for a body at a given animation time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimatedPose {
    /// World model matrix applied to the body's resting geometry.
    pub matrix: DMat4,
    /// Opacity multiplier (0..1).
    pub opacity: f32,
    pub visible: bool,
}

impl Default for AnimatedPose {
    fn default() -> Self {
        Self { matrix: DMat4::IDENTITY, opacity: 1.0, visible: true }
    }
}

/// Project-level animation state (camera path + object/assembly tracks), kept completely separate from CAD History.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Animation {
    pub duration: f64,
    pub fps: u32,
    pub looping: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub camera: Vec<CameraKey>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<ObjectTrack>,
}

impl Default for Animation {
    fn default() -> Self {
        Self { duration: 6.0, fps: 30, looping: true, camera: Vec::new(), tracks: Vec::new() }
    }
}

impl Animation {
    pub fn is_empty(&self) -> bool {
        self.camera.is_empty() && self.tracks.is_empty()
    }

    pub fn has_objects(&self) -> bool {
        self.tracks.iter().any(|t| !t.keys.is_empty())
    }

    /// Cleans hostile values, sorts keyframes chronologically, and drops tracks pointing to deleted items.
    pub fn sanitized(mut self, item_exists: impl Fn(ItemId) -> bool) -> Self {
        self.duration = if self.duration.is_finite() { self.duration.clamp(ANIM_DURATION.0, ANIM_DURATION.1) } else { 6.0 };
        self.fps = match self.fps {
            24 | 30 | 60 => self.fps,
            f if f < 27 => 24,
            f if f < 45 => 30,
            _ => 60,
        };
        self.camera = self.camera.into_iter().filter_map(CameraKey::sanitized).take(MAX_CAMERA_KEYS).collect();
        self.camera.sort_by(|a, b| a.time.total_cmp(&b.time));
        self.tracks = self
            .tracks
            .into_iter()
            .filter(|t| item_exists(t.item))
            .take(MAX_OBJECT_TRACKS)
            .filter_map(|mut t| {
                t.pivot = t.pivot.filter(|p| p.iter().all(|v| v.is_finite()));
                t.keys = t.keys.into_iter().filter_map(ObjectKey::sanitized).take(MAX_KEYS_PER_TRACK).collect();
                t.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
                (!t.keys.is_empty()).then_some(t)
            })
            .collect();
        self
    }

    /// Evaluates a single track's raw `(translation, rotation_deg, scale, opacity, visible)` at `time`.
    pub fn eval_track(track: &ObjectTrack, time: f64) -> Option<ObjectKey> {
        let first = track.keys.first()?;
        if track.keys.len() == 1 || time <= first.time {
            return Some(first.clone());
        }
        let last = track.keys.last()?;
        if time >= last.time {
            return Some(last.clone());
        }
        let idx = track.keys.partition_point(|k| k.time <= time).saturating_sub(1);
        let a = &track.keys[idx];
        let b = &track.keys[(idx + 1).min(track.keys.len() - 1)];
        let span = (b.time - a.time).max(1e-9);
        let s = a.easing.apply((time - a.time) / span);
        let lerp3 = |u: [f64; 3], v: [f64; 3]| [u[0] + (v[0] - u[0]) * s, u[1] + (v[1] - u[1]) * s, u[2] + (v[2] - u[2]) * s];
        Some(ObjectKey {
            time,
            translation: lerp3(a.translation, b.translation),
            rotation: lerp3(a.rotation, b.rotation),
            scale: lerp3(a.scale, b.scale),
            opacity: a.opacity + (b.opacity - a.opacity) * s as f32,
            visible: if s < 1.0 { a.visible } else { b.visible },
            easing: a.easing,
        })
    }

    /// Pivot in world mm for `item`: custom track pivot, else item's resting bounding-box center.
    pub fn pivot_of(&self, doc: &Document, item: ItemId) -> DVec3 {
        if let Some(p) = self.tracks.iter().find(|t| t.item == item).and_then(|t| t.pivot) {
            return DVec3::from_array(p);
        }
        doc.item_bounds(item).map_or(DVec3::ZERO, |(lo, hi)| (lo + hi) * 0.5)
    }

    /// Composes a matrix for one evaluated key about `pivot`.
    pub fn matrix_for(key: &ObjectKey, pivot: DVec3) -> DMat4 {
        let rot =
            DQuat::from_euler(EulerRot::XYZ, key.rotation[0].to_radians(), key.rotation[1].to_radians(), key.rotation[2].to_radians());
        let t_pos = DMat4::from_translation(DVec3::from_array(key.translation));
        let to_p = DMat4::from_translation(pivot);
        let from_p = DMat4::from_translation(-pivot);
        let rs = DMat4::from_scale_rotation_translation(DVec3::from_array(key.scale), rot, DVec3::ZERO);
        t_pos * to_p * rs * from_p
    }

    /// Evaluates the full animated pose for a body at `time`, composing any parent folder tracks from outermost in.
    pub fn eval_body(&self, doc: &Document, body: ItemId, time: f64) -> Option<AnimatedPose> {
        // Collect chain: [body, parent_folder, grandparent_folder, ...]
        let mut chain = vec![body];
        let mut cur = doc.folder_of(body);
        for _ in 0..64 {
            let Some(f) = cur else { break };
            chain.push(f);
            cur = doc.folder_of(f);
        }
        let mut any = false;
        let mut matrix = DMat4::IDENTITY;
        let mut opacity = 1.0f32;
        let mut visible = true;
        // Apply from outermost folder down to the body itself.
        for item in chain.into_iter().rev() {
            if let Some(track) = self.tracks.iter().find(|t| t.item == item)
                && let Some(k) = Self::eval_track(track, time)
            {
                any = true;
                let pivot = self.pivot_of(doc, item);
                matrix *= Self::matrix_for(&k, pivot);
                opacity *= k.opacity;
                visible &= k.visible;
            }
        }
        any.then_some(AnimatedPose { matrix, opacity: opacity.clamp(0.0, 1.0), visible })
    }

    /// Evaluates all animated visible bodies at `time`, ready to pass to the renderer.
    pub fn eval_bodies(&self, doc: &Document, time: f64) -> Vec<(ItemId, glam::Mat4, f32, bool)> {
        if self.tracks.is_empty() {
            return Vec::new();
        }
        doc.bodies
            .iter()
            .filter_map(|b| self.eval_body(doc, b.id, time).map(|p| (b.id, p.matrix.as_mat4(), p.opacity, p.visible)))
            .collect()
    }

    /// Evaluates the camera along the keyframed camera path at `time`.
    /// Uses Catmull-Rom spline interpolation for smooth 3+ shot paths and respects LookAt locks.
    pub fn eval_camera(&self, doc: &Document, time: f64) -> Option<CameraPose> {
        let first = self.camera.first()?;
        let resolve_target = |k: &CameraKey, base: DVec3| -> DVec3 {
            match k.look_at {
                LookAt::Free => base,
                LookAt::Point { point } => DVec3::from_array(point),
                LookAt::Body { body } => {
                    let center = doc.item_bounds(body).map_or(base, |(lo, hi)| (lo + hi) * 0.5);
                    if let Some(pose) = self.eval_body(doc, body, time) { pose.matrix.transform_point3(center) } else { center }
                }
            }
        };
        if self.camera.len() == 1 || time <= first.time {
            let mut p = CameraPose::from_key(first);
            let t = resolve_target(first, p.target);
            if t != p.target {
                p = CameraPose::from_eye_target(first.eye(), t, p.fov_y, p.roll, p.ortho);
            }
            return Some(p);
        }
        let last = self.camera.last()?;
        if time >= last.time {
            let mut p = CameraPose::from_key(last);
            let t = resolve_target(last, p.target);
            if t != p.target {
                p = CameraPose::from_eye_target(last.eye(), t, p.fov_y, p.roll, p.ortho);
            }
            return Some(p);
        }
        let idx = self.camera.partition_point(|k| k.time <= time).saturating_sub(1);
        let a = &self.camera[idx];
        let b = &self.camera[(idx + 1).min(self.camera.len() - 1)];
        let span = (b.time - a.time).max(1e-9);
        let raw_t = ((time - a.time) / span).clamp(0.0, 1.0);
        let s = a.easing.apply(raw_t);
        let fov = a.fov_y + (b.fov_y - a.fov_y) * s;
        let roll = a.roll + short_turn(b.roll - a.roll) * s;
        let ortho = (a.ortho + (b.ortho - a.ortho) * s).clamp(0.0, 1.0);

        // When 3+ shots and Smooth easing, trace a Catmull-Rom spline through eye & target positions!
        if self.camera.len() >= 3 && a.easing == Easing::Smooth {
            let k0 = &self.camera[idx.saturating_sub(1)];
            let k3 = &self.camera[(idx + 2).min(self.camera.len() - 1)];
            let eye = catmull_rom(k0.eye(), a.eye(), b.eye(), k3.eye(), raw_t);
            let base_target = catmull_rom(
                DVec3::from_array(k0.target),
                DVec3::from_array(a.target),
                DVec3::from_array(b.target),
                DVec3::from_array(k3.target),
                raw_t,
            );
            let target = match (a.look_at, b.look_at) {
                (LookAt::Free, LookAt::Free) => base_target,
                _ => resolve_target(a, DVec3::from_array(a.target)).lerp(resolve_target(b, DVec3::from_array(b.target)), s),
            };
            return Some(CameraPose::from_eye_target(eye, target, fov, roll, ortho));
        }

        // Standard orbit blend between two keyframes (keeps turntable arcs circular!).
        let ta = resolve_target(a, DVec3::from_array(a.target));
        let tb = resolve_target(b, DVec3::from_array(b.target));
        let target = ta.lerp(tb, s);
        if !matches!((a.look_at, b.look_at), (LookAt::Free, LookAt::Free)) {
            let eye = a.eye().lerp(b.eye(), s);
            return Some(CameraPose::from_eye_target(eye, target, fov, roll, ortho));
        }
        let dyaw = short_turn(b.yaw - a.yaw);
        let yaw = a.yaw + dyaw * s;
        let pitch = (a.pitch + (b.pitch - a.pitch) * s).clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
        let distance = (a.distance * (b.distance / a.distance).powf(s)).clamp(1e-3, 1e7);
        Some(CameraPose { target, yaw, pitch, distance, fov_y: fov, roll, ortho })
    }

    /// Samples world eye positions along the camera path for drawing the 3D path spline in the viewport.
    pub fn sample_path(&self, doc: &Document, per_segment: usize) -> Vec<DVec3> {
        if self.camera.len() < 2 {
            return self.camera.iter().map(CameraKey::eye).collect();
        }
        let steps = per_segment.clamp(2, 64);
        let mut pts = Vec::with_capacity((self.camera.len() - 1) * steps + 1);
        for w in self.camera.windows(2) {
            let (t0, t1) = (w[0].time, w[1].time);
            for i in 0..steps {
                let t = t0 + (t1 - t0) * (i as f64 / steps as f64);
                if let Some(p) = self.eval_camera(doc, t) {
                    let (sy, cy) = p.yaw.sin_cos();
                    let (sp, cp) = p.pitch.sin_cos();
                    let back = DVec3::new(-sy * cp, -cy * cp, sp);
                    pts.push(p.target + back * p.distance);
                }
            }
        }
        if let Some(last) = self.camera.last() {
            pts.push(last.eye());
        }
        pts
    }
}

/// Centripetal/uniform Catmull-Rom interpolation between `p1` and `p2`.
fn catmull_rom(p0: DVec3, p1: DVec3, p2: DVec3, p3: DVec3, t: f64) -> DVec3 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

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

    #[test]
    fn camera_path_interpolates_smoothly_and_tracks_look_at_point() {
        let doc = Document::new("anim");
        let mut anim = Animation::default();
        anim.camera.push(CameraKey {
            id: ItemId(1),
            name: "Shot 1".into(),
            time: 0.0,
            target: [0.0, 0.0, 0.0],
            yaw: 0.0,
            pitch: 0.3,
            distance: 100.0,
            fov_y: 30f64.to_radians(),
            roll: 0.0,
            ortho: 0.0,
            easing: Easing::Smooth,
            look_at: LookAt::Free,
        });
        anim.camera.push(CameraKey {
            id: ItemId(2),
            name: "Shot 2".into(),
            time: 2.0,
            target: [20.0, 0.0, 0.0],
            yaw: 1.0,
            pitch: 0.5,
            distance: 80.0,
            fov_y: 45f64.to_radians(),
            roll: 0.0,
            ortho: 0.0,
            easing: Easing::Smooth,
            look_at: LookAt::Free,
        });
        anim.camera.push(CameraKey {
            id: ItemId(3),
            name: "Shot 3".into(),
            time: 4.0,
            target: [40.0, 20.0, 0.0],
            yaw: 2.0,
            pitch: 0.4,
            distance: 60.0,
            fov_y: 35f64.to_radians(),
            roll: 0.0,
            ortho: 0.0,
            easing: Easing::Smooth,
            look_at: LookAt::Free,
        });
        let p0 = anim.eval_camera(&doc, 0.0).unwrap_or_else(|| unreachable!());
        assert!((p0.distance - 100.0).abs() < 1e-6);
        let p_mid = anim.eval_camera(&doc, 2.0).unwrap_or_else(|| unreachable!());
        assert!((p_mid.target - DVec3::new(20.0, 0.0, 0.0)).length() < 1e-6);
        assert!((p_mid.fov_y - 45f64.to_radians()).abs() < 1e-6);
        let path = anim.sample_path(&doc, 8);
        assert_eq!(path.len(), 17);
    }

    #[test]
    fn object_track_evaluates_translation_rotation_and_opacity() {
        let doc = Document::new("anim");
        let mut anim = Animation::default();
        anim.tracks.push(ObjectTrack {
            item: ItemId(10),
            pivot: Some([0.0, 0.0, 0.0]),
            keys: vec![
                ObjectKey {
                    time: 0.0,
                    translation: [0.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.0],
                    scale: [1.0; 3],
                    opacity: 1.0,
                    visible: true,
                    easing: Easing::Linear,
                },
                ObjectKey {
                    time: 2.0,
                    translation: [0.0, 0.0, 40.0],
                    rotation: [0.0, 0.0, 90.0],
                    scale: [1.0; 3],
                    opacity: 0.2,
                    visible: true,
                    easing: Easing::Linear,
                },
            ],
        });
        let mid = anim.eval_body(&doc, ItemId(10), 1.0).unwrap_or_else(|| unreachable!());
        let moved = mid.matrix.transform_point3(DVec3::new(10.0, 0.0, 0.0));
        // Rotated 45 deg around Z + translated +20 in Z:
        assert!((moved.x - 10.0 * std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        assert!((moved.y - 10.0 * std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        assert!((moved.z - 20.0).abs() < 1e-6);
        assert!((mid.opacity - 0.6).abs() < 1e-5);
    }
}
