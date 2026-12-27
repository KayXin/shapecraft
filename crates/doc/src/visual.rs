//! Visualization state saved with the project: decals on bodies and the environment, light and camera settings.

use std::sync::Arc;

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::{ItemId, Pixels};

/// A picture in the project's decal library (Visualization ▸ Material ▸ Decal), saved as images/<id>.<ext>.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DecalImage {
    pub id: ItemId,
    pub name: String,
    pub ext: String,
    /// A custom material's picture (Material ▸ Custom) rather than a decal.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub material: bool,
    /// A picture placed on a drawing sheet rather than a decal.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sheet: bool,
    /// A custom material's settings, when its file gave any (GLB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<crate::Appearance>,
    #[serde(skip)]
    pub file: Arc<Vec<u8>>,
    #[serde(skip)]
    pub pixels: Arc<Pixels>,
}

impl PartialEq for DecalImage {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id && self.name == o.name && self.material == o.material && self.sheet == o.sheet && Arc::ptr_eq(&self.file, &o.file)
    }
}

impl DecalImage {
    /// One of the decal library's pictures (not a custom material's or a drawing's).
    pub fn is_decal(&self) -> bool {
        !self.material && !self.sheet
    }

    /// Width over height (1 for an empty picture).
    pub fn aspect(&self) -> f64 {
        let (w, h, _) = *self.pixels;
        if w == 0 || h == 0 { 1.0 } else { w as f64 / h as f64 }
    }
}

/// How a decal reaches the surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    /// Straight along the normal of the face it was dropped on.
    #[default]
    Planar,
    /// Wrapped around an axis (a cylinder's, or the decal's up direction).
    Cylindrical,
}

/// A picture projected onto a body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decal {
    pub id: ItemId,
    /// The library picture.
    pub image: ItemId,
    pub body: ItemId,
    /// The face it was dropped on; only that face shows it unless `extend` is set.
    pub face: u32,
    pub center: DVec3,
    /// Out of the surface at the centre.
    pub normal: DVec3,
    /// The picture's up direction, perpendicular to `normal`.
    pub up: DVec3,
    /// Width at 1.0x, in mm (the body's size when it was placed).
    pub size: f64,
    pub scale: f64,
    /// Degrees, counter-clockwise looking at the face.
    pub rotate: f64,
    pub opacity: f32,
    #[serde(default)]
    pub projection: Projection,
    /// Cylindrical: a point on the axis (the axis runs along `up`) and the radius.
    #[serde(default)]
    pub axis: Option<(DVec3, f64)>,
    #[serde(default)]
    pub extend: bool,
}

pub const DECAL_SCALE: (f64, f64) = (0.3, 10.0);

impl Decal {
    /// Finite values and a proper frame (hostile project files).
    pub fn valid(&self) -> bool {
        let finite = self.center.is_finite()
            && self.normal.is_finite()
            && self.up.is_finite()
            && self.size.is_finite()
            && self.scale.is_finite()
            && self.rotate.is_finite()
            && self.opacity.is_finite();
        finite
            && self.normal.length() > 1e-9
            && self.up.cross(self.normal).length() > 1e-9
            && self.size > 0.0
            && self.size < 1e7
            && self.axis.is_none_or(|(o, r)| o.is_finite() && r.is_finite() && r > 0.0)
    }

    /// The frame: right, up, out (unit, right-handed), before the rotation.
    pub fn frame(&self) -> (DVec3, DVec3, DVec3) {
        let n = self.normal.normalize_or(DVec3::Z);
        let up = (self.up - n * self.up.dot(n)).normalize_or(DVec3::Y);
        (up.cross(n), up, n)
    }

    /// Width and height in mm for a picture of this aspect.
    pub fn extent(&self, aspect: f64) -> (f64, f64) {
        let w = self.size * self.scale;
        (w, w / aspect.max(1e-6))
    }

    /// The axis a cylindrical projection wraps around: the round face's, else one behind the centre as far as half
    /// the picture's width.
    pub fn wrap_axis(&self, aspect: f64) -> (DVec3, f64) {
        let (_, _, out) = self.frame();
        let w = self.extent(aspect).0;
        self.axis.unwrap_or((self.center - out * (w / 2.0), w / 2.0))
    }

    /// Where a point of the body falls in the picture (0..1 from the top left), as the shader works it out; `None`
    /// off the picture or on a face it doesn't show on.
    pub fn uv_at(&self, p: DVec3, face: u32, aspect: f64) -> Option<(f64, f64)> {
        if !self.extend && face != self.face {
            return None;
        }
        let (right, up, out) = self.frame();
        let (w, h) = self.extent(aspect);
        let rel = p - self.center;
        let (mut s, t) = (rel.dot(right), rel.dot(up));
        let reach;
        if self.projection == Projection::Cylindrical {
            let (o, r) = self.wrap_axis(aspect);
            let q = p - o;
            let radial = q - up * q.dot(up);
            s = radial.dot(right).atan2(radial.dot(out)) * r;
            reach = (radial.length() - r).abs();
        } else {
            reach = rel.dot(out).abs();
        }
        let (sin, cos) = self.rotate.to_radians().sin_cos();
        let (rs, rt) = (cos * s + sin * t, -sin * s + cos * t);
        let uv = (rs / w + 0.5, 0.5 - rt / h);
        ((0.0..=1.0).contains(&uv.0) && (0.0..=1.0).contains(&uv.1) && reach <= w.max(h) * 0.5).then_some(uv)
    }
}

/// Where the floor that takes the shadow lies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ground {
    /// Under the lowest point of the visible bodies.
    #[default]
    Model,
    /// The XY plane.
    Xy,
    Off,
}

/// The Environment and Camera tabs of Visualization.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualSettings {
    /// Index into the environment list.
    pub environment: usize,
    /// Degrees around the vertical, −180..180.
    pub light_rotation: f64,
    /// Degrees above the floor, 5..90.
    pub sun_elevation: f64,
    /// 0.1..5.
    pub light_intensity: f64,
    /// How strong the sun shines on the bodies themselves, 0 (it only casts their shadow) to 3.
    #[serde(skip_serializing_if = "no_sun")]
    pub sunlight: f64,
    /// The light's colour in kelvin, 2000 (candle) to 12000 (blue sky); 6500 is white.
    pub light_temperature: f64,
    /// 0 (a small hard lamp) to 1 (an overcast sky).
    pub light_softness: f64,
    pub ground: Ground,
    pub object_shadow: bool,
    /// Backdrop colours of the environments that let you pick one (Colored and Gradient Mood), sRGB 0..1.
    pub backgrounds: Vec<(usize, [f32; 3])>,
    /// ƒ-number, 1.4..32.
    pub aperture: f64,
    /// 0.5..2.
    pub blur: f64,
    /// Depth of field focuses here; none until a point is picked.
    pub focus: Option<DVec3>,
    /// The user's own panoramas, listed after the built-in environments: `environment` =
    /// [`BUILTIN_ENVIRONMENTS`] + k picks the k-th. Each file is saved as images/<id>.<ext>.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub panoramas: Vec<Panorama>,
    /// How many built-in environments there were when this was saved (files from before 0.13.27 had 9), so a custom
    /// environment's or a backdrop's index still points at the same one after more built-ins are added.
    #[serde(default = "legacy_builtins")]
    pub builtins: usize,
    /// Volumetric fog (Global or Zone) in Visualization.
    #[serde(default, skip_serializing_if = "crate::FogSettings::is_default")]
    pub fog: crate::FogSettings,
    /// Soft glow on bright highlights and emissive surfaces (0..1).
    #[serde(default, skip_serializing_if = "no_sun")]
    pub bloom: f64,
}

fn no_sun(v: &f64) -> bool {
    *v == 0.0
}

fn legacy_builtins() -> usize {
    9
}

impl Default for VisualSettings {
    fn default() -> Self {
        Self {
            environment: 0,
            light_rotation: 0.0,
            sun_elevation: 56.5,
            light_intensity: 1.0,
            sunlight: 0.0,
            light_temperature: 6500.0,
            light_softness: 0.0,
            ground: Ground::Model,
            object_shadow: true,
            backgrounds: Vec::new(),
            aperture: 4.0,
            blur: 1.0,
            focus: None,
            panoramas: Vec::new(),
            builtins: BUILTIN_ENVIRONMENTS,
            fog: crate::FogSettings::default(),
            bloom: 0.0,
        }
    }
}

pub const LIGHT_ROTATION: (f64, f64) = (-180.0, 180.0);
pub const SUN_ELEVATION: (f64, f64) = (5.0, 90.0);
pub const LIGHT_INTENSITY: (f64, f64) = (0.1, 5.0);
pub const SUNLIGHT: (f64, f64) = (0.0, 3.0);
pub const LIGHT_TEMPERATURE: (f64, f64) = (2000.0, 12000.0);
pub const LIGHT_SOFTNESS: (f64, f64) = (0.0, 1.0);
pub const APERTURE: (f64, f64) = (1.4, 32.0);
pub const BLUR: (f64, f64) = (0.5, 2.0);

/// The colour a black body glows with (linear sRGB, unscaled): the CIE daylight-to-candle curve in the fit by Kim et al.
pub(crate) fn blackbody_rgb(kelvin: f64) -> [f64; 3] {
    blackbody(kelvin)
}

fn blackbody(kelvin: f64) -> [f64; 3] {
    let t = kelvin.clamp(1667.0, 25000.0);
    let (a, b, c) = (1e9 / t.powi(3), 1e6 / t.powi(2), 1e3 / t);
    let x = if t <= 4000.0 {
        -0.2661239 * a - 0.2343589 * b + 0.8776956 * c + 0.179910
    } else {
        -3.0258469 * a + 2.1070379 * b + 0.2226347 * c + 0.240390
    };
    let y = if t <= 2222.0 {
        -1.1063814 * x.powi(3) - 1.34811020 * x.powi(2) + 2.18555832 * x - 0.20219683
    } else if t <= 4000.0 {
        -0.9549476 * x.powi(3) - 1.37418593 * x.powi(2) + 2.09137015 * x - 0.16748867
    } else {
        3.0817580 * x.powi(3) - 5.87338670 * x.powi(2) + 3.75112997 * x - 0.37001483
    };
    let (cx, cz) = (x / y, (1.0 - x - y) / y);
    [3.2406 * cx - 1.5372 - 0.4986 * cz, -0.9689 * cx + 1.8758 + 0.0415 * cz, 0.0557 * cx - 0.2040 + 1.0570 * cz].map(|v| v.max(0.0))
}

impl VisualSettings {
    /// Every value clamped into its range (hostile project files and commands).
    /// Read from a file saved with fewer built-in environments: indexes past them move up by the new ones.
    pub fn migrated(mut self) -> Self {
        let was = self.builtins.min(BUILTIN_ENVIRONMENTS);
        let shift = |e: usize| if e >= was { e + (BUILTIN_ENVIRONMENTS - was) } else { e };
        self.environment = shift(self.environment);
        for (e, _) in &mut self.backgrounds {
            *e = shift(*e);
        }
        self.builtins = BUILTIN_ENVIRONMENTS;
        self
    }

    pub fn sanitized(self) -> Self {
        self.migrated().checked()
    }

    fn checked(mut self) -> Self {
        let fix = |v: f64, (lo, hi): (f64, f64), d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
        let d = Self::default();
        self.panoramas.truncate(MAX_PANORAMAS);
        // A custom environment that isn't there (deleted, or its file lost) falls back to Default.
        if self.environment >= BUILTIN_ENVIRONMENTS + self.panoramas.len() {
            self.environment = 0;
        }
        self.light_rotation = fix(self.light_rotation, LIGHT_ROTATION, d.light_rotation);
        self.sun_elevation = fix(self.sun_elevation, SUN_ELEVATION, d.sun_elevation);
        self.light_intensity = fix(self.light_intensity, LIGHT_INTENSITY, d.light_intensity);
        self.sunlight = fix(self.sunlight, SUNLIGHT, d.sunlight);
        self.light_temperature = fix(self.light_temperature, LIGHT_TEMPERATURE, d.light_temperature);
        self.light_softness = fix(self.light_softness, LIGHT_SOFTNESS, d.light_softness);
        self.aperture = fix(self.aperture, APERTURE, d.aperture);
        self.blur = fix(self.blur, BLUR, d.blur);
        self.bloom = fix(self.bloom, crate::BLOOM, d.bloom);
        self.fog = self.fog.sanitized();
        self.focus = self.focus.filter(|f| f.is_finite());
        self.backgrounds.retain(|(_, c)| c.iter().all(|v| v.is_finite()));
        self.backgrounds.truncate(64);
        for (_, c) in &mut self.backgrounds {
            *c = c.map(|v| v.clamp(0.0, 1.0));
        }
        self
    }

    /// The direction the sun comes from (unit, z up): it casts the shadow. At 0° it stands over −X, so the shadow falls
    /// towards +X; turning it 90° puts it in front (−Y), as observed (s13-003, s13-021).
    pub fn light_dir(&self) -> DVec3 {
        let az = (180.0 + self.light_rotation).to_radians();
        let el = self.sun_elevation.to_radians();
        DVec3::new(el.cos() * az.cos(), el.cos() * az.sin(), el.sin())
    }

    /// The light's colour (linear RGB, as bright as white is): exactly white at 6500 K.
    pub fn light_tint(&self) -> [f32; 3] {
        let [r, g, b] = blackbody(self.light_temperature);
        let [wr, wg, wb] = blackbody(6500.0);
        let c = [r / wr, g / wg, b / wb];
        let bright = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        c.map(|v| (v / bright) as f32)
    }

    /// The selected environment's panorama, when it's one of the user's.
    pub fn panorama(&self) -> Option<&Panorama> {
        self.environment.checked_sub(BUILTIN_ENVIRONMENTS).and_then(|k| self.panoramas.get(k))
    }

    pub fn background(&self, env: usize) -> Option<[f32; 3]> {
        self.backgrounds.iter().find(|(e, _)| *e == env).map(|(_, c)| *c)
    }
}

/// The built-in environments (Default, Transparent, the moods, stages, exhibition spaces, carousels); custom
/// panoramas follow them in the list.
pub const BUILTIN_ENVIRONMENTS: usize = 13;
/// Custom panoramas a project holds at most.
pub const MAX_PANORAMAS: usize = 32;
/// The largest panorama accepted, width × height (8K equirectangular).
pub const PANORAMA_MAX: (u32, u32) = (8192, 4096);
/// Panoramas are kept at most this size (width × height) once read: plenty for the backdrop and the reflections.
pub const PANORAMA_WORK: (u32, u32) = (2048, 1024);

/// A panorama's pixels: linear RGB, rows top (straight up) to bottom (straight down), columns once around.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HdrPixels {
    pub width: u32,
    pub height: u32,
    /// `width * height` linear RGB values, finite, 0..=[`HdrPixels::MAX`].
    pub rgb: Vec<[f32; 3]>,
    /// Read from a high dynamic range file (.hdr, .exr): its brightness is normalized for display.
    pub hdr: bool,
}

impl HdrPixels {
    /// The brightest value kept (half-float textures stop at 65504; a sun brighter than this changes nothing).
    pub const MAX: f32 = 60000.0;

    /// The average color, linear (black for an empty picture); from a sample of the pixels, cheap enough per frame.
    pub fn average(&self) -> [f32; 3] {
        let step = (self.rgb.len() / 20_000).max(1);
        let (mut sum, mut n) = ([0f64; 3], 0f64);
        for c in self.rgb.iter().step_by(step) {
            for k in 0..3 {
                sum[k] += c[k] as f64;
            }
            n += 1.0;
        }
        sum.map(|v| (v / n.max(1.0)) as f32)
    }

    /// What a high dynamic range panorama's values are multiplied by to show: its log-average brightness brought to
    /// a mid grey, so a photograph shot at any exposure looks right. 1 for PNG and JPEG (shown as they are).
    pub fn exposure(&self) -> f32 {
        if !self.hdr || self.rgb.is_empty() {
            return 1.0;
        }
        let step = (self.rgb.len() / 20_000).max(1);
        let (mut sum, mut n) = (0f64, 0f64);
        for c in self.rgb.iter().step_by(step) {
            let l = 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64;
            sum += (l + 1e-4).ln();
            n += 1.0;
        }
        let avg = (sum / n.max(1.0)).exp();
        let e = (0.3 / avg) as f32;
        if e.is_finite() { e.clamp(1.0 / 1024.0, 1024.0) } else { 1.0 }
    }
}

/// An environment made from the user's own panorama (an equirectangular picture: .hdr, .exr, .png or .jpg).
#[derive(Clone, Serialize, Deserialize)]
pub struct Panorama {
    pub id: ItemId,
    pub name: String,
    /// "hdr", "exr", "png" or "jpg": the file kept with the project.
    pub ext: String,
    #[serde(skip)]
    pub file: Arc<Vec<u8>>,
    #[serde(skip)]
    pub pixels: Arc<HdrPixels>,
}

impl PartialEq for Panorama {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id && self.name == o.name && self.ext == o.ext && (Arc::ptr_eq(&self.file, &o.file) || self.file == o.file)
    }
}

impl std::fmt::Debug for Panorama {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Panorama")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("ext", &self.ext)
            .field("bytes", &self.file.len())
            .field("size", &(self.pixels.width, self.pixels.height))
            .finish()
    }
}

impl Panorama {
    /// Reads a panorama file: Radiance .hdr, OpenEXR, PNG or JPEG. Pictures over [`PANORAMA_MAX`] are refused, and
    /// what's kept is scaled down to at most [`PANORAMA_WORK`]. Any aspect is taken (an equirectangular panorama is
    /// 2:1; other shapes are stretched around the sphere). NaN, infinite and negative values become 0, huge ones
    /// [`HdrPixels::MAX`]. Returns the file's extension and the pixels.
    pub fn decode(file: &[u8]) -> Result<(String, HdrPixels), String> {
        // A decoder bug on a hostile file must not take the app down.
        std::panic::catch_unwind(|| Self::decode_inner(file)).unwrap_or_else(|_| Err("that panorama file is damaged".into()))
    }

    fn decode_inner(file: &[u8]) -> Result<(String, HdrPixels), String> {
        use image::ImageFormat;
        let format = image::guess_format(file).map_err(|_| "not a panorama picture (use .hdr, .exr, .png or .jpg)".to_string())?;
        let (ext, hdr) = match format {
            ImageFormat::Hdr => ("hdr", true),
            ImageFormat::OpenExr => ("exr", true),
            ImageFormat::Png => ("png", false),
            ImageFormat::Jpeg => ("jpg", false),
            _ => return Err("only .hdr, .exr, .png and .jpg panoramas can be imported".into()),
        };
        let mut reader = image::ImageReader::with_format(std::io::Cursor::new(file), format);
        reader.limits(limits_for_decode());
        let (w, h) = reader.into_dimensions().map_err(|e| format!("couldn't read the panorama: {e}"))?;
        if w == 0 || h == 0 {
            return Err("the panorama is empty".into());
        }
        if w > PANORAMA_MAX.0 || h > PANORAMA_MAX.1 {
            return Err(format!("the panorama is {w}×{h}; {}×{} at most", PANORAMA_MAX.0, PANORAMA_MAX.1));
        }
        let mut reader = image::ImageReader::with_format(std::io::Cursor::new(file), format);
        reader.limits(limits_for_decode());
        let img = reader.decode().map_err(|e| format!("couldn't read the panorama: {e}"))?;
        // Scaled to fit the working size, keeping the aspect.
        let scale = (PANORAMA_WORK.0 as f64 / w as f64).min(PANORAMA_WORK.1 as f64 / h as f64).min(1.0);
        let (tw, th) = (((w as f64 * scale).round() as u32).max(1), ((h as f64 * scale).round() as u32).max(1));
        let img = if (tw, th) != (w, h) { img.resize_exact(tw, th, image::imageops::FilterType::Triangle) } else { img };
        let rgb = img.to_rgb32f();
        let (width, height) = rgb.dimensions();
        let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let clean = |v: f32| if v.is_finite() { v.clamp(0.0, HdrPixels::MAX) } else { 0.0 };
        let rgb = rgb.as_raw().as_chunks::<3>().0.iter().map(|c| c.map(|v| if hdr { clean(v) } else { lin(clean(v).min(1.0)) })).collect();
        Ok((ext.into(), HdrPixels { width, height, rgb, hdr }))
    }
}

/// Writes a linear RGBA32F buffer as an OpenEXR image file.
pub fn write_exr_rgba32f(path: &std::path::Path, width: u32, height: u32, rgba: &[f32]) -> Result<(), String> {
    let img = image::Rgba32FImage::from_raw(width, height, rgba.to_vec()).ok_or_else(|| "invalid EXR image dimensions".to_string())?;
    img.save_with_format(path, image::ImageFormat::OpenExr).map_err(|e| format!("couldn't write EXR: {e}"))
}

/// Writes an animated GIF from RGBA8 frames (downscaled if over 640px wide to keep file size reasonable).
pub fn write_animated_gif(path: &std::path::Path, width: u32, height: u32, fps: u32, frames: &[Vec<u8>]) -> Result<(), String> {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, RgbaImage};
    if frames.is_empty() {
        return Err("no frames to encode".into());
    }
    let file = std::fs::File::create(path).map_err(|e| format!("couldn't create GIF: {e}"))?;
    let mut enc = GifEncoder::new_with_speed(file, 10);
    enc.set_repeat(Repeat::Infinite).map_err(|e| format!("gif header: {e}"))?;
    let delay_ms = (1000 / fps.clamp(1, 60)).max(16);
    let scale = if width > 640 { 640.0 / f64::from(width) } else { 1.0 };
    let tw = ((f64::from(width) * scale).round() as u32).max(16);
    let th = ((f64::from(height) * scale).round() as u32).max(16);
    for raw in frames {
        let img = RgbaImage::from_raw(width, height, raw.clone()).ok_or_else(|| "invalid frame buffer".to_string())?;
        let resized =
            if (tw, th) != (width, height) { image::imageops::resize(&img, tw, th, image::imageops::FilterType::Triangle) } else { img };
        enc.encode_frame(Frame::from_parts(resized, 0, 0, Delay::from_numer_denom_ms(delay_ms, 1)))
            .map_err(|e| format!("gif frame: {e}"))?;
    }
    Ok(())
}

fn limits_for_decode() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(PANORAMA_MAX.0);
    limits.max_image_height = Some(PANORAMA_MAX.0);
    // An 8192×4096 float panorama is 400 MB decoded.
    limits.max_alloc = Some(1 << 30);
    limits
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file from before the last four built-in environments: its custom environment and a backdrop colour keep
    /// pointing at the same ones, and a built-in stays the built-in it was.
    #[test]
    fn older_files_keep_their_environment() {
        let old = r#"{"environment": 10, "backgrounds": [[2, [1.0, 0.0, 0.0]], [9, [0.0, 1.0, 0.0]]]}"#;
        let v: VisualSettings = serde_json::from_str(old).unwrap();
        assert_eq!(v.builtins, 9);
        let v = v.migrated();
        assert_eq!(v.environment, BUILTIN_ENVIRONMENTS + 1);
        assert_eq!(v.background(2), Some([1.0, 0.0, 0.0]));
        assert_eq!(v.background(BUILTIN_ENVIRONMENTS), Some([0.0, 1.0, 0.0]));
        // Saved again it says how many there are, and reads back unchanged.
        let again: VisualSettings = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
        assert_eq!(again.migrated(), v);
        let builtin: VisualSettings = serde_json::from_str(r#"{"environment": 7}"#).unwrap();
        assert_eq!(builtin.migrated().environment, 7);
    }

    #[test]
    fn the_light_goes_from_orange_to_blue() {
        let tint = |k: f64| VisualSettings { light_temperature: k, ..Default::default() }.light_tint();
        assert!(tint(6500.0).iter().all(|v| (v - 1.0).abs() < 1e-6), "daylight leaves colours alone");
        let (warm, cool) = (tint(2700.0), tint(12000.0));
        assert!(warm[0] > 1.2 && warm[0] > warm[1] && warm[1] > warm[2], "{warm:?}");
        assert!(cool[2] > 1.2 && cool[2] > cool[1] && cool[1] > cool[0], "{cool:?}");
        for k in (2000..=12000).step_by(250) {
            let c = tint(f64::from(k));
            let bright = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            assert!((bright - 1.0).abs() < 1e-5 && c.iter().all(|v| *v >= 0.0), "{k} K: {c:?}");
        }
        // Files and commands can't put them out of range; files from before have the white, hard light they had.
        let odd: VisualSettings = serde_json::from_str(r#"{"light_temperature": 1e9, "light_softness": -3.0}"#).unwrap();
        let odd = odd.sanitized();
        assert_eq!((odd.light_temperature, odd.light_softness), (12000.0, 0.0));
        let old: VisualSettings = serde_json::from_str("{}").unwrap();
        assert_eq!((old.light_temperature, old.light_softness), (6500.0, 0.0));
    }

    /// The sun shines on the bodies only when asked to, and a file without it is written as before.
    #[test]
    fn sunlight_is_off_until_asked_for() {
        let v = VisualSettings::default();
        assert_eq!(v.sunlight, 0.0);
        assert!(!serde_json::to_string(&v).unwrap().contains("sunlight"));
        let on: VisualSettings = serde_json::from_str(r#"{"sunlight": 99.0, "light_intensity": 4.0}"#).unwrap();
        let on = on.sanitized();
        assert_eq!((on.sunlight, on.light_intensity), (SUNLIGHT.1, 4.0));
    }
}
