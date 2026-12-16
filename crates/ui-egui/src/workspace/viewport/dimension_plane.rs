//! Projection and sizing for annotations attached to a sketch plane.

use egui::{Galley, Mesh, Pos2, Vec2, vec2};
use glam::{DMat4, DVec2};
use shapecraft_doc::SketchPlane;
use std::sync::Arc;

use crate::workspace::Workspace;

#[derive(Clone, Copy)]
pub(super) struct PlaneLabel {
    pub(super) anchor: DVec2,
    pub(super) along: DVec2,
}

#[derive(Clone, Copy)]
pub(super) struct LinearDim {
    pub(super) plane: SketchPlane,
    pub(super) ends: [Pos2; 2],
    pub(super) dim: [Pos2; 2],
    pub(super) model_dim: [DVec2; 2],
    /// Where its value sits in the sketch: the middle of the dimension line unless it was moved.
    pub(super) model_label: DVec2,
    pub(super) label: Pos2,
}

impl LinearDim {
    pub(super) fn plane_label(&self) -> PlaneLabel {
        let [a, b] = self.model_dim;
        PlaneLabel { anchor: self.model_label, along: (b - a).normalize_or_zero() }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum SpanStyle {
    Diameter,
    Radius,
    Leader,
    ArcLeader,
    Offset,
    /// Its value alone, in the middle.
    Bare,
    /// A polygon's radius: an arrow in from outside with "Type" and the value along it, and the circle it measures.
    Polygon,
    /// A radius whose value was moved: from the center, or from the value outside, to the arrow on the rim, broken for
    /// the value; its `arc` carries an arc's curve on to the arrow.
    Moved,
}

/// What a polygon's radius shows before its value.
pub(super) fn type_text() -> String {
    format!("{} ⌄", crate::i18n::tr("Type"))
}

/// How wide [`type_text`] is drawn, in points.
fn type_width() -> f32 {
    type_text().chars().map(|c| if c >= '\u{1100}' && c != '⌄' { 12.0 } else { 7.2 }).sum::<f32>() + 8.0
}

/// A straight measurement with its model and projected endpoints and its value position.
#[derive(Clone, Copy)]
pub(super) struct PlaneSpan {
    pub(super) plane: SketchPlane,
    pub(super) model: [DVec2; 2],
    pub(super) ends: [Pos2; 2],
    pub(super) text: PlaneLabel,
    pub(super) label: Pos2,
    pub(super) style: SpanStyle,
    pub(super) tail: DVec2,
    /// Where a polygon's "Type" sits.
    pub(super) badge: Option<PlaneLabel>,
    /// Points kept clear beyond a diameter's value, for its lock.
    pub(super) room: f32,
    /// A moved radius's thin continuation of its arc, from the arrow to the arc's nearer end.
    pub(super) arc: Option<PlaneArc>,
}

impl PlaneSpan {
    pub(super) fn new(ws: &Workspace, plane: SketchPlane, model: [DVec2; 2], style: SpanStyle, chars: usize) -> Option<Self> {
        let [a, b] = model;
        let along = (b - a).try_normalize()?;
        let mid = a.midpoint(b);
        let proj = PlaneProjection::new(ws, plane, mid)?;
        let step = proj.mm_per_point;
        let value = chars as f64 * 7.2 + 10.0;
        let lead = 72.0 + f64::from(type_width()) + 3.0;
        let tail = b + along
            * step
            * match style {
                SpanStyle::ArcLeader => 72.0,
                SpanStyle::Polygon => lead + value,
                _ => 48.0,
            };
        let beside = |points: f64| proj.lifted_label(PlaneLabel { anchor: b + along * step * points, along }, 12.0);
        let badge = if style == SpanStyle::Polygon { Some(beside(72.0 + f64::from(type_width()) / 2.0)?) } else { None };
        let (anchor, along) = match style {
            SpanStyle::Diameter => (a.lerp(b, 0.775), along),
            SpanStyle::Leader | SpanStyle::ArcLeader => (tail + along * (chars as f64 * 3.6 + 5.0) * step, along),
            SpanStyle::Offset => {
                let text = proj.lifted_label(PlaneLabel { anchor: mid, along }, 9.0)?;
                (text.anchor, along)
            }
            SpanStyle::Polygon => (beside(lead + value / 2.0)?.anchor, along),
            SpanStyle::Bare => (proj.lifted_label(PlaneLabel { anchor: mid, along }, 15.0)?.anchor, along),
            SpanStyle::Radius | SpanStyle::Moved => (mid, along),
        };
        let text = PlaneLabel { anchor, along };
        Some(Self {
            plane,
            model,
            ends: [proj.project(a)?, proj.project(b)?],
            text,
            label: proj.project(anchor)?,
            style,
            tail,
            badge,
            room: 0.0,
            arc: None,
        })
    }

    pub(super) fn plain_label(&self, projection: &PlaneProjection<'_>, live: bool) -> Option<PlaneLabel> {
        if !live && self.style == SpanStyle::Radius { projection.lifted_label(self.text, 9.0) } else { Some(self.text) }
    }
}

/// A circular measurement arc in sketch coordinates, with a signed sweep.
#[derive(Clone, Copy)]
pub(super) struct PlaneArc {
    pub(super) center: DVec2,
    pub(super) start: f64,
    pub(super) sweep: f64,
    pub(super) radius: f64,
}

impl PlaneArc {
    pub(super) fn at(self, t: f64) -> DVec2 {
        self.center + DVec2::from_angle(self.start + self.sweep * t) * self.radius
    }

    pub(super) fn label(self, lift: f64) -> PlaneLabel {
        let ray = DVec2::from_angle(self.start + self.sweep * 0.5);
        PlaneLabel { anchor: self.center + ray * (self.radius + lift), along: ray.perp() }
    }

    pub(super) fn project(self, projection: &PlaneProjection<'_>, segments: u32) -> Option<Vec<Pos2>> {
        (0..=segments).map(|i| projection.project(self.at(f64::from(i) / f64::from(segments)))).collect()
    }
}

pub(super) struct PlaneProjection<'a> {
    ws: &'a Workspace,
    pub(super) plane: SketchPlane,
    clip_from_world: DMat4,
    facing: f64,
    pub(super) mm_per_point: f64,
}

impl<'a> PlaneProjection<'a> {
    pub(super) fn new(ws: &'a Workspace, plane: SketchPlane, anchor: DVec2) -> Option<Self> {
        let size = ws.size();
        if !size.is_finite() || size.min_element() <= 0.0 {
            return None;
        }
        let camera = &ws.camera;
        let world = plane.to_world(anchor);
        let toward_eye = if camera.is_ortho() { camera.back() } else { (camera.eye() - world).try_normalize()? };
        let facing = plane.normal().dot(toward_eye);
        if !facing.is_finite() || facing.abs() < 1e-4 {
            return None;
        }
        let proj = camera.proj(size.x / size.y.max(1.0));
        let clip_from_world = proj * camera.view();
        let clip = clip_from_world * world.extend(1.0);
        // At constant depth, one logical point along the camera's up axis has this world length.
        let mm_per_point = 2.0 * clip.w / (proj.y_axis.y * size.y);
        if !mm_per_point.is_finite() || mm_per_point <= 0.0 {
            return None;
        }
        let projection = Self { ws, plane, clip_from_world, mm_per_point, facing };
        projection.project(anchor)?;
        Some(projection)
    }

    pub(super) fn project(&self, p: DVec2) -> Option<Pos2> {
        let clip = self.clip_from_world * self.plane.to_world(p).extend(1.0);
        if !clip.is_finite() || clip.w <= 1e-9 || clip.z < 0.0 || clip.z > clip.w {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        let pos =
            self.ws.view_rect.min + vec2(((ndc.x + 1.0) * 0.5 * self.ws.size().x) as f32, ((1.0 - ndc.y) * 0.5 * self.ws.size().y) as f32);
        pos.is_finite().then_some(pos)
    }

    pub(super) fn linear_ends(&self, ends: [DVec2; 2], offset: DVec2) -> Option<LinearDim> {
        self.linear(ends, ends.map(|p| p + offset))
    }

    pub(super) fn linear(&self, ends: [DVec2; 2], dim: [DVec2; 2]) -> Option<LinearDim> {
        if dim[0].distance_squared(dim[1]) <= 1e-18 {
            return None;
        }
        Some(LinearDim {
            plane: self.plane,
            ends: [self.project(ends[0])?, self.project(ends[1])?],
            dim: [self.project(dim[0])?, self.project(dim[1])?],
            model_dim: dim,
            model_label: dim[0].midpoint(dim[1]),
            label: self.project(dim[0].midpoint(dim[1]))?,
        })
    }

    /// [`Self::linear`] with its value at `label` (in the sketch) instead of the middle.
    pub(super) fn linear_at(&self, ends: [DVec2; 2], dim: [DVec2; 2], label: DVec2) -> Option<LinearDim> {
        Some(LinearDim { model_label: label, label: self.project(label)?, ..self.linear(ends, dim)? })
    }

    /// The way a value along `label` reads on screen, in the sketch: `label.along` or its reverse.
    pub(super) fn reading(&self, label: PlaneLabel) -> Option<DVec2> {
        self.label_axes(label).map(|(along, _)| along / self.mm_per_point)
    }

    fn label_axes(&self, label: PlaneLabel) -> Option<(DVec2, DVec2)> {
        let mut along = label.along.try_normalize()?;
        let d = self.project(label.anchor + along * self.mm_per_point)? - self.project(label.anchor)?;
        // Vertical labels read downwards. Elsewhere the baseline reads towards the right.
        if d.x < -0.01 * d.length() || (d.x.abs() <= 0.01 * d.length() && d.y < 0.0) {
            along = -along;
        }
        let down = -along.perp() * self.facing.signum();
        Some((along * self.mm_per_point, down * self.mm_per_point))
    }

    fn label_point(&self, anchor: DVec2, axes: (DVec2, DVec2), offset: Vec2) -> Option<Pos2> {
        self.project(anchor + axes.0 * f64::from(offset.x) + axes.1 * f64::from(offset.y))
    }

    pub(super) fn label_quad(&self, label: PlaneLabel, size: Vec2) -> Option<[Pos2; 4]> {
        let axes = self.label_axes(label)?;
        let half = size / 2.0;
        let point = |x, y| self.label_point(label.anchor, axes, vec2(x, y));
        Some([point(-half.x, -half.y)?, point(half.x, -half.y)?, point(half.x, half.y)?, point(-half.x, half.y)?])
    }

    pub(super) fn label_hit(&self, label: PlaneLabel, size: Vec2, cursor: Pos2, padding: f32) -> bool {
        let Some(quad) = self.label_quad(label, size) else { return false };
        let mut positive = false;
        let mut negative = false;
        let mut nearest_sq = f32::INFINITY;
        for (a, b) in quad.into_iter().zip(quad.into_iter().cycle().skip(1)) {
            let edge = b - a;
            let delta = cursor - a;
            let side = edge.rot90().dot(delta);
            positive |= side > 0.0;
            negative |= side < 0.0;
            let t = (delta.dot(edge) / edge.length_sq().max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
            nearest_sq = nearest_sq.min(cursor.distance_sq(a + edge * t));
        }
        (positive != negative) || nearest_sq <= padding * padding
    }

    pub(super) fn lifted_label(&self, mut label: PlaneLabel, points: f32) -> Option<PlaneLabel> {
        let (_, down) = self.label_axes(label)?;
        label.anchor -= down * f64::from(points);
        Some(label)
    }

    pub(super) fn project_label(&self, label: PlaneLabel, galley: &Arc<Galley>, atlas_size: [usize; 2]) -> Option<Mesh> {
        let axes = self.label_axes(label)?;
        let mut mesh = Mesh::default();
        let options = egui::epaint::TessellationOptions { round_text_to_pixels: false, ..Default::default() };
        egui::epaint::Tessellator::new(galley.pixels_per_point, options, atlas_size, Vec::new())
            .tessellate_text(&egui::epaint::TextShape::new(Pos2::ZERO, Arc::clone(galley), egui::Color32::WHITE), &mut mesh);
        let center = galley.rect.center();
        for vertex in &mut mesh.vertices {
            vertex.pos = self.label_point(label.anchor, axes, vertex.pos - center)?;
        }
        Some(mesh)
    }

    pub(super) fn arrowhead(&self, tip: DVec2, toward: DVec2) -> Option<[Pos2; 3]> {
        let u = toward.try_normalize()? * self.mm_per_point;
        let base = tip + u * 9.0;
        let side = u.perp() * 3.5;
        Some([self.project(tip)?, self.project(base + side)?, self.project(base - side)?])
    }

    /// Select a model perpendicular by its projected side, then size it at the camera's depth scale.
    pub(super) fn side(&self, [a, b]: [DVec2; 2], points: f64, up_or_right: bool) -> Option<DVec2> {
        let d = self.project(b)? - self.project(a)?;
        let reverse = up_or_right && (d.x < 0.0 || (d.x == 0.0 && d.y < 0.0));
        let sign = if reverse { -1.0 } else { 1.0 };
        // Facing determines the projected winding, even when one of the offset sides crosses the near clip.
        let n = (b - a).try_normalize()?.perp();
        Some(n * (points * self.mm_per_point * self.facing.signum() * sign))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use egui::{Rect, pos2};
    use glam::DVec3;
    use shapecraft_render::{Camera, StandardView};
    fn workspace() -> Workspace {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Dimensions");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        ws.view_rect = Rect::from_min_size(pos2(37.0, 22.0), vec2(1000.0, 800.0));
        ws.camera = Camera::default();
        ws
    }

    #[test]
    fn dimension_plane_rejects_singular_geometry_but_keeps_points_outside_viewport() {
        let mut ws = workspace();
        let pl = PlaneProjection::new(&ws, SketchPlane::XY, DVec2::ZERO).unwrap();
        assert!(pl.linear_ends([DVec2::ZERO; 2], DVec2::Y).is_none());
        assert!(pl.mm_per_point > 0.0 && pl.mm_per_point < 1.0);
        ws.camera = Camera::standard(StandardView::Top, DVec3::ZERO, 100.0);
        let pl = PlaneProjection::new(&ws, SketchPlane::XY, DVec2::ZERO).unwrap();
        assert!(!ws.view_rect.contains(pl.project(DVec2::new(200.0, 0.0)).unwrap()));
        assert!(PlaneProjection::new(&ws, SketchPlane::YZ, DVec2::ZERO).is_none());
        ws.camera.ortho = 0.0;
        let behind = SketchPlane { origin: DVec3::Z * 101.0, ..SketchPlane::XY };
        assert!(PlaneProjection::new(&ws, behind, DVec2::ZERO).is_none());
        ws.camera.distance = f64::NAN;
        assert!(PlaneProjection::new(&ws, SketchPlane::XY, DVec2::ZERO).is_none());
    }

    #[test]
    fn dimension_plane_selects_the_visible_side_at_the_near_clip() {
        let mut ws = workspace();
        let pitch: f64 = 0.2;
        let behind = 100.0 - 1.02;
        ws.camera = Camera { target: DVec3::new(0.0, 0.0, -behind * pitch.sin()), yaw: 0.0, pitch, distance: 100.0, ..Camera::default() };
        let c = DVec2::new(0.0, -behind * pitch.cos());
        let proj = PlaneProjection::new(&ws, SketchPlane::XY, c).unwrap();
        let ends = [c + DVec2::X * 0.04, c - DVec2::X * 0.04];
        assert!(proj.project(c - DVec2::Y * proj.mm_per_point * 60.0).is_none());
        let offset = proj.side(ends, 60.0, true).unwrap();
        assert!(offset.y > 0.0 && proj.linear_ends(ends, offset).is_some());
    }

    #[test]
    fn plane_label_vertices_follow_both_plane_axes() {
        let mut ws = workspace();
        let anchor = DVec2::new(3.0, 9.0);
        let label = PlaneLabel { anchor, along: DVec2::X };
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = ui.painter().layout_no_wrap("35 mm".into(), crate::theme::mono(12.0), egui::Color32::WHITE);
            for ortho in [0.0, 0.35, 0.8, 1.0] {
                ws.camera.ortho = ortho;
                let plane = PlaneProjection::new(&ws, SketchPlane::XY, anchor).unwrap();
                let mesh = plane.project_label(label, &galley, ui.ctx().fonts(|f| f.font_image_size())).unwrap();
                let [a, b, _, d] = plane.label_quad(label, galley.size()).unwrap();
                assert!((b - a).normalized().dot((d - a).normalized()).abs() > 0.08);
                let k = plane.mm_per_point;
                let project = |p| ws.to_screen(SketchPlane::XY.to_world(p)).unwrap();
                let row = &galley.rows[0];
                for (actual, local) in mesh.vertices.iter().zip(&row.visuals.mesh.vertices) {
                    let xy = local.pos + row.pos.to_vec2() - galley.size() * 0.5;
                    let expected = project(anchor + DVec2::new(f64::from(xy.x), -f64::from(xy.y)) * k);
                    assert!(actual.pos.distance(expected) < 0.01, "{ortho} {:?} {expected:?}", actual.pos);
                }
            }
        })
        .textures_delta
        .clear();
    }

    #[test]
    fn plane_label_stays_readable_from_either_side() {
        let mut ws = workspace();
        for view in [StandardView::Top, StandardView::Bottom] {
            ws.camera = Camera::standard(view, DVec3::ZERO, 100.0);
            let projection = PlaneProjection::new(&ws, SketchPlane::XY, DVec2::ZERO).unwrap();
            let label = PlaneLabel { anchor: DVec2::ZERO, along: DVec2::X };
            let [tl, tr, _, bl] = projection.label_quad(label, vec2(36.0, 12.0)).unwrap();
            assert!(tr.x > tl.x && bl.y > tl.y);
            for p in [tl, tr, bl] {
                let (eye, ray) = ws.camera.ray(ws.local(p), ws.size());
                let p = SketchPlane::XY.intersect_ray(eye, ray).unwrap();
                assert!((p.x.abs() - projection.mm_per_point * 18.0).abs() < 1e-5);
                assert!((p.y.abs() - projection.mm_per_point * 6.0).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn plane_label_draws_its_glyphs_from_the_first_frame() {
        use super::super::paint::{plain_dimension_galley, plane_label};
        let ws = workspace();
        let projection = PlaneProjection::new(&ws, SketchPlane::XY, DVec2::ZERO).unwrap();
        let label = PlaneLabel { anchor: DVec2::ZERO, along: DVec2::X };
        let ctx = egui::Context::default();
        for frame in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                plane_label(ui.painter(), &projection, label, plain_dimension_galley(ui.painter(), "35 mm"), false, false);
            });
            output.textures_delta.clear();
            let meshes: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Mesh(mesh) => Some(mesh),
                    _ => None,
                })
                .collect();
            let [mesh] = &meshes[..] else { panic!("frame {frame}: {} glyph meshes", meshes.len()) };
            assert!(!mesh.vertices.is_empty(), "frame {frame}: no glyphs");
            let in_atlas = |v: &egui::epaint::Vertex| (0.0..=1.0).contains(&v.uv.x) && (0.0..=1.0).contains(&v.uv.y);
            assert!(mesh.vertices.iter().all(in_atlas), "frame {frame}: glyph texture coordinates outside the font atlas");
            assert!(!output.shapes.iter().any(|s| matches!(s.shape, egui::Shape::Noop)), "frame {frame}: a placeholder was left");
        }
    }

    #[test]
    fn plane_label_scales_once_at_high_dpi() {
        let ws = workspace();
        let projection = PlaneProjection::new(&ws, SketchPlane::XY, DVec2::ZERO).unwrap();
        let label = PlaneLabel { anchor: DVec2::ZERO, along: DVec2::X };
        let render = |pixels_per_point| {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(pixels_per_point);
            let mut result = None;
            ctx.run_ui(egui::RawInput::default(), |ui| {
                let galley = ui.painter().layout_no_wrap("35 mm".into(), crate::theme::mono(12.0), egui::Color32::WHITE);
                assert_eq!(galley.pixels_per_point, pixels_per_point);
                let mesh = projection.project_label(label, &galley, ui.ctx().fonts(|f| f.font_image_size())).unwrap();
                let bounds = mesh.calc_bounds();
                result = Some(bounds);
            })
            .textures_delta
            .clear();
            result.unwrap()
        };
        let (one, two) = (render(1.0), render(2.0));
        assert!(one.min.distance(two.min) < 2.0 && one.max.distance(two.max) < 2.0, "{one:?} {two:?}");
    }
}
