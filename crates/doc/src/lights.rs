//! Placeable scene lights (Panel, Spotlight, Tubelight, Bulb) and volumetric fog settings for Visualization.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::ItemId;

/// Maximum simultaneous placeable lights stored in a project (the GPU evaluates up to 16 active lights).
pub const MAX_LIGHTS: usize = 64;
/// Maximum lights evaluated simultaneously in real-time shaders.
pub const MAX_GPU_LIGHTS: usize = 16;

pub const LIGHT_LUMENS: (f64, f64) = (0.0, 50_000.0);
pub const LIGHT_SPREAD: (f64, f64) = (2.0, 180.0);
pub const LIGHT_KELVIN: (f64, f64) = (1800.0, 15_000.0);
pub const LIGHT_SIZE_MM: (f64, f64) = (1.0, 100_000.0);
pub const FOG_DENSITY: (f64, f64) = (0.0, 1.0);
pub const FOG_BOX_SIZE: (f64, f64) = (0.5, 5.0);
pub const FOG_ANISOTROPY: (f64, f64) = (0.0, 0.9);
pub const BLOOM: (f64, f64) = (0.0, 1.0);

/// The emitter geometry of a placeable scene light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightKind {
    /// Rectangle area softbox emitter (`width` × `height`), aimed from `position` toward `target`.
    #[default]
    Panel,
    /// Circular cone spotlight (`width` = diameter), aimed from `position` toward `target`.
    Spot,
    /// Cylindrical / capsule tube emitter (`width` = length along its local X axis, `height` = diameter).
    Tube,
    /// Spherical omnidirectional bulb (`width` = diameter).
    Bulb,
}

impl LightKind {
    pub fn label(self) -> &'static str {
        match self {
            LightKind::Panel => "Panel Light",
            LightKind::Spot => "Spotlight",
            LightKind::Tube => "Tubelight",
            LightKind::Bulb => "Bulb",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            LightKind::Panel => "Panel",
            LightKind::Spot => "Spot",
            LightKind::Tube => "Tube",
            LightKind::Bulb => "Bulb",
        }
    }

    pub fn directional(self) -> bool {
        !matches!(self, LightKind::Bulb)
    }

    pub fn gpu_code(self) -> u32 {
        match self {
            LightKind::Panel => 0,
            LightKind::Spot => 1,
            LightKind::Tube => 2,
            LightKind::Bulb => 3,
        }
    }
}

/// A placeable film / architectural light in the scene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneLight {
    pub id: ItemId,
    pub name: String,
    #[serde(default)]
    pub kind: LightKind,
    /// Show/Hide acts as On/Off.
    #[serde(default = "yes")]
    pub visible: bool,
    /// Emitter center in world millimetres.
    pub position: DVec3,
    /// Aim target point in world millimetres (`direction = (target - position).normalize()`).
    pub target: DVec3,
    /// Roll around the aim direction in degrees (rotates Panel rectangle or Tube axis).
    #[serde(default)]
    pub roll: f64,
    /// Primary dimension in mm: Panel width, Tube length, Spot or Bulb diameter.
    pub width: f64,
    /// Secondary dimension in mm: Panel height, Tube diameter (unused for Spot/Bulb).
    pub height: f64,
    /// Luminous output in lumens (0..50000).
    pub intensity: f64,
    /// Light color in sRGB 0..1.
    pub color: [f32; 3],
    /// Optional color temperature in Kelvin (1800..15000 K); when set, `color` matches it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kelvin: Option<f64>,
    /// Diffusion / edge softness (0 = crisp, 1 = very soft).
    #[serde(default = "default_softness")]
    pub softness: f64,
    /// Beam spread angle in degrees (2..180, where 180 covers the full hemisphere).
    #[serde(default = "default_spread")]
    pub spread: f64,
    /// Maximum reach in mm (0 = automatic based on scene scale).
    #[serde(default)]
    pub max_distance: f64,
    /// Whether this light casts shadows (applies to Spot and Panel lights).
    #[serde(default = "yes")]
    pub cast_shadows: bool,
}

fn yes() -> bool {
    true
}

fn default_softness() -> f64 {
    0.35
}

fn default_spread() -> f64 {
    70.0
}

impl SceneLight {
    /// Creates a sensible default light of `kind` positioned at `position` aimed at `target`, scaled to `scene_size`.
    pub fn new(id: ItemId, name: String, kind: LightKind, position: DVec3, target: DVec3, scene_size: f64) -> Self {
        let s = scene_size.clamp(20.0, 20_000.0);
        let (width, height, spread, softness, intensity, cast_shadows) = match kind {
            LightKind::Panel => (s * 0.85, s * 0.55, 110.0, 0.55, 1800.0, true),
            LightKind::Spot => (s * 0.22, s * 0.22, 48.0, 0.30, 2400.0, true),
            LightKind::Tube => (s * 1.10, s * 0.08, 160.0, 0.65, 1400.0, false),
            LightKind::Bulb => (s * 0.16, s * 0.16, 180.0, 0.45, 1200.0, false),
        };
        let kelvin = Some(5600.0);
        Self {
            id,
            name,
            kind,
            visible: true,
            position,
            target,
            roll: 0.0,
            width,
            height,
            intensity,
            color: kelvin_to_srgb(5600.0),
            kelvin,
            softness,
            spread,
            max_distance: 0.0,
            cast_shadows,
        }
    }

    /// Unit aim direction from `position` toward `target`.
    pub fn direction(&self) -> DVec3 {
        let d = self.target - self.position;
        if d.length_squared() > 1e-12 { d.normalize() } else { -DVec3::Z }
    }

    /// Distance from emitter to aim target (clamped positive for gizmos).
    pub fn target_distance(&self) -> f64 {
        (self.target - self.position).length().max(1.0)
    }

    /// Orthonormal emitter basis `(right, up, forward)` where `forward` points along `direction()`,
    /// turned by `roll` degrees.
    pub fn frame(&self) -> (DVec3, DVec3, DVec3) {
        let fwd = self.direction();
        let ref_up = if fwd.z.abs() > 0.98 { DVec3::Y } else { DVec3::Z };
        let right0 = fwd.cross(ref_up).normalize_or(DVec3::X);
        let up0 = right0.cross(fwd).normalize_or(DVec3::Y);
        if self.roll.abs() < 1e-9 {
            return (right0, up0, fwd);
        }
        let (s, c) = self.roll.to_radians().sin_cos();
        (right0 * c + up0 * s, up0 * c - right0 * s, fwd)
    }

    /// Linear RGB color (0..1) of the light, from `color`.
    pub fn linear_color(&self) -> [f32; 3] {
        self.color.map(|v| {
            let v = v.clamp(0.0, 1.0);
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        })
    }

    /// Whether all numeric fields are finite and within sane bounds.
    pub fn valid(&self) -> bool {
        self.position.is_finite()
            && self.target.is_finite()
            && self.roll.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.intensity.is_finite()
            && self.softness.is_finite()
            && self.spread.is_finite()
            && self.max_distance.is_finite()
            && self.color.iter().all(|v| v.is_finite())
            && self.kelvin.is_none_or(f64::is_finite)
    }

    /// Clamps every field into valid bounds (hostile files and commands).
    pub fn sanitized(mut self) -> Option<Self> {
        if !self.position.is_finite() || !self.target.is_finite() {
            return None;
        }
        let fix = |v: f64, (lo, hi): (f64, f64), d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.name = self.name.trim().chars().take(100).collect();
        if self.name.is_empty() {
            self.name = self.kind.label().to_string();
        }
        self.roll = fix(self.roll, (-180.0, 180.0), 0.0);
        self.width = fix(self.width, LIGHT_SIZE_MM, 50.0);
        self.height = fix(self.height, LIGHT_SIZE_MM, 30.0);
        self.intensity = fix(self.intensity, LIGHT_LUMENS, 1500.0);
        self.softness = fix(self.softness, (0.0, 1.0), default_softness());
        self.spread = fix(self.spread, LIGHT_SPREAD, default_spread());
        self.max_distance = if self.max_distance.is_finite() { self.max_distance.clamp(0.0, 1e7) } else { 0.0 };
        self.kelvin = self.kelvin.filter(|k| k.is_finite()).map(|k| k.clamp(LIGHT_KELVIN.0, LIGHT_KELVIN.1));
        for c in &mut self.color {
            *c = if c.is_finite() { c.clamp(0.0, 1.0) } else { 1.0 };
        }
        // Keep target distinct from position.
        if (self.target - self.position).length_squared() < 1e-8 {
            self.target = self.position - DVec3::Z * 10.0;
        }
        Some(self)
    }
}

/// Converts a color temperature in Kelvin (1800..15000 K) to a peak-normalized sRGB color (0..1).
pub fn kelvin_to_srgb(kelvin: f64) -> [f32; 3] {
    let lin = crate::visual::blackbody_rgb(kelvin);
    let peak = lin[0].max(lin[1]).max(lin[2]).max(1e-6);
    lin.map(|v| {
        let x = (v / peak).clamp(0.0, 1.0) as f32;
        if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
    })
}

/// Where volumetric fog fills the scene.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FogMode {
    /// Lightweight atmosphere across the whole visible scene.
    #[default]
    Global,
    /// Localized fog volume bounding the visible bodies (expanded by `box_size`).
    Zone,
}

/// GPU-safe volumetric fog settings saved in `VisualSettings`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FogSettings {
    pub enabled: bool,
    pub mode: FogMode,
    /// Effect strength (0..1).
    pub density: f64,
    /// Zone mode: box scale multiplier around visible bodies' bounds (0.5..5.0).
    pub box_size: f64,
    /// Fog tint color in sRGB 0..1.
    pub color: [f32; 3],
    /// Forward-scattering glow around lights and sun (0..0.9).
    pub anisotropy: f64,
}

impl Default for FogSettings {
    fn default() -> Self {
        Self { enabled: false, mode: FogMode::Global, density: 0.28, box_size: 1.8, color: [0.84, 0.88, 0.94], anisotropy: 0.55 }
    }
}

impl FogSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn sanitized(mut self) -> Self {
        let d = Self::default();
        let fix = |v: f64, (lo, hi): (f64, f64), def: f64| if v.is_finite() { v.clamp(lo, hi) } else { def };
        self.density = fix(self.density, FOG_DENSITY, d.density);
        self.box_size = fix(self.box_size, FOG_BOX_SIZE, d.box_size);
        self.anisotropy = fix(self.anisotropy, FOG_ANISOTROPY, d.anisotropy);
        for (c, dc) in self.color.iter_mut().zip(d.color) {
            *c = if c.is_finite() { c.clamp(0.0, 1.0) } else { dc };
        }
        self
    }

    pub fn linear_color(&self) -> [f32; 3] {
        self.color.map(|v| {
            let v = v.clamp(0.0, 1.0);
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kelvin_warm_and_cool_colors_behave_physically() {
        let warm = kelvin_to_srgb(2400.0);
        let white = kelvin_to_srgb(6500.0);
        let cool = kelvin_to_srgb(11000.0);
        assert!(warm[0] > warm[2] + 0.35, "2400 K should be warm orange: {warm:?}");
        assert!((white[0] - white[2]).abs() < 0.08, "6500 K should be near white: {white:?}");
        assert!(cool[2] > cool[0] + 0.1, "11000 K should be cool blue: {cool:?}");
    }

    #[test]
    fn light_frame_is_orthonormal_even_vertical() {
        for (pos, tgt, roll) in [
            (DVec3::new(0.0, 0.0, 100.0), DVec3::ZERO, 0.0),
            (DVec3::new(40.0, -60.0, 80.0), DVec3::new(10.0, 5.0, 0.0), 37.0),
            (DVec3::new(0.0, 0.0, -50.0), DVec3::ZERO, -90.0),
        ] {
            let mut l = SceneLight::new(ItemId(1), "Key".into(), LightKind::Panel, pos, tgt, 50.0);
            l.roll = roll;
            let (r, u, f) = l.frame();
            assert!((r.length() - 1.0).abs() < 1e-9);
            assert!((u.length() - 1.0).abs() < 1e-9);
            assert!((f.length() - 1.0).abs() < 1e-9);
            assert!(r.dot(u).abs() < 1e-9 && r.dot(f).abs() < 1e-9 && u.dot(f).abs() < 1e-9);
        }
    }

    #[test]
    fn hostile_light_and_fog_values_are_sanitized() {
        let mut l = SceneLight::new(ItemId(2), "   ".into(), LightKind::Spot, DVec3::ZERO, DVec3::ZERO, 50.0);
        l.intensity = f64::NAN;
        l.spread = -99.0;
        l.color = [f32::INFINITY, -1.0, 2.0];
        let clean = l.sanitized().unwrap_or_else(|| unreachable!());
        assert_eq!(clean.name, "Spotlight");
        assert!(clean.intensity.is_finite() && clean.spread == LIGHT_SPREAD.0);
        assert_eq!(clean.color, [1.0, 0.0, 1.0]);
        assert!((clean.target - clean.position).length() > 1.0);

        let fog = FogSettings { enabled: true, density: f64::NAN, box_size: 999.0, anisotropy: 2.0, ..Default::default() }.sanitized();
        assert!(fog.density.is_finite() && fog.box_size == FOG_BOX_SIZE.1 && fog.anisotropy == FOG_ANISOTROPY.1);
    }
}
