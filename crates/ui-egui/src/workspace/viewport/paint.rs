//! Painter helpers for what is drawn over the view: dimension lines and labels, value fields, pills, arrows and
//! badges.

use egui::{Align2, Color32, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};
use glam::DVec2;

use super::dimension_plane::{LinearDim, PlaneArc, PlaneLabel, PlaneProjection, PlaneSpan, SpanStyle};
use super::dimensions::{AngleDim, OffsetLead, format_degrees};
use crate::theme::{self, Tokens, radius};
use crate::workspace::Workspace;

fn hex_text() -> Color32 {
    theme::c(0xd7d7d7)
}

pub(super) fn paint_span(ws: &Workspace, painter: &egui::Painter, span: PlaneSpan, text: &str, typed: Option<&str>, live: bool) {
    let [a, b] = span.ends;
    let [p, q] = span.model;
    let min = span_min_length(span.style);
    if !span_shows_label(span) {
        typed_at_start(painter, a, typed);
        return;
    }
    let Some(proj) = PlaneProjection::new(ws, span.plane, span.text.anchor) else { return };
    let stroke = Stroke::new(1.0, Color32::WHITE);
    let galley = span_galley(painter, span.style, text);
    let dashed = |a, b| painter.add(egui::Shape::dashed_line(&[a, b], stroke, 4.0, 3.0));
    match span.style {
        SpanStyle::Diameter => {
            let mm = proj.mm_per_point;
            let gap = f64::from(galley.size().x / 2.0 + 5.0) * mm;
            let (along, at) = (span.text.along, span.text.anchor);
            // With the value past the rim at `q`, the line runs on to it and both arrowheads point in from outside.
            let outside = (at - q).dot(along) > 0.0;
            if a.distance(b) >= min {
                if !live && typed.is_none() && (outside || gap * 2.0 < p.distance(q)) {
                    // Room for the lock on the side the value reads towards.
                    let reading = proj.reading(span.text).unwrap_or(along);
                    let room = f64::from(span.room) * mm;
                    let ahead = reading.dot(along) >= 0.0;
                    let low = at - along * (gap + if ahead { 0.0 } else { room });
                    let high = at + along * (gap + if ahead { room } else { 0.0 });
                    for (from, to) in [(p, low), (high, q)] {
                        if (to - from).dot(along) > 0.0
                            && let (Some(from), Some(to)) = (proj.project(from), proj.project(to))
                        {
                            dashed(from, to);
                        }
                    }
                    let half = f64::from(galley.size().x / 2.0) * mm;
                    if outside
                        && room > 0.0
                        && let (Some(from), Some(to)) =
                            (proj.project(at + reading * (half + 2.0 * mm)), proj.project(at + reading * (half + room)))
                    {
                        dashed(from, to);
                    }
                } else {
                    dashed(a, b);
                }
                let inward = if outside { -1.0 } else { 1.0 };
                paint_plane_arrow(painter, &proj, p, (q - p) * inward);
                paint_plane_arrow(painter, &proj, q, (p - q) * inward);
            }
        }
        SpanStyle::Radius => {
            if a.distance(b) >= min {
                painter.line_segment([a, b], stroke);
                paint_plane_arrow(painter, &proj, q, p - q);
            }
        }
        SpanStyle::Offset => {
            if a.distance(b) >= min {
                // Runs on under a value moved past either curve.
                let u = (q - p).normalize_or_zero();
                let under = line_under(
                    span.model,
                    p + u * (span.text.anchor - p).dot(u),
                    f64::from(galley.size().x / 2.0 + 5.0) * proj.mm_per_point,
                );
                if let (Some(from), Some(to)) = (proj.project(under[0]), proj.project(under[1])) {
                    painter.line_segment([from, to], stroke);
                }
                paint_plane_arrow(painter, &proj, q, p - q);
            }
        }
        SpanStyle::Bare => {}
        SpanStyle::Polygon => {
            let circle = PlaneArc { center: p, start: 0.0, sweep: std::f64::consts::TAU, radius: p.distance(q) };
            if let Some(points) = circle.project(&proj, 96) {
                painter.add(egui::Shape::line(points, Stroke::new(0.75, Color32::WHITE)));
            }
            if let Some(tail) = proj.project(span.tail) {
                painter.line_segment([b, tail], stroke);
                paint_plane_arrow(painter, &proj, q, q - p);
            }
            if let Some(badge) = span.badge {
                plane_label(painter, &proj, badge, plain_dimension_galley(painter, &super::dimension_plane::type_text()), false, false);
            }
        }
        SpanStyle::Leader | SpanStyle::ArcLeader => {
            if let Some(tail) = proj.project(span.tail) {
                painter.line_segment([b, tail], stroke);
                paint_plane_arrow(painter, &proj, q, q - p);
            }
        }
        SpanStyle::Moved => {
            // Broken for the value, unless it is being typed.
            let (at, along) = (span.text.anchor, span.text.along);
            let gap = if typed.is_none() { f64::from(galley.size().x / 2.0 + 5.0) * proj.mm_per_point } else { 0.0 };
            for (from, to) in [(p, at - along * gap), (at + along * gap, q)] {
                if (to - from).dot(along) > proj.mm_per_point
                    && let (Some(from), Some(to)) = (proj.project(from), proj.project(to))
                {
                    painter.line_segment([from, to], stroke);
                }
            }
            paint_plane_arrow(painter, &proj, q, p - q);
            if let Some(points) = span.arc.and_then(|arc| arc.project(&proj, 24)) {
                painter.add(egui::Shape::line(points, Stroke::new(0.6, Color32::WHITE.gamma_multiply(0.7))));
            }
        }
    }
    if let Some(t) = typed {
        value_field(painter, span.label, t);
    } else if let Some(label) = span.plain_label(&proj, live) {
        plane_label(painter, &proj, label, galley, live, false);
    }
}

/// A moved offset's leads from the curves' ends to its line: thin where they carry an arc on, plain where they run straight.
pub(super) fn paint_offset_leads(
    ws: &Workspace,
    painter: &egui::Painter,
    plane: shapecraft_doc::SketchPlane,
    leads: [Option<OffsetLead>; 2],
) {
    for lead in leads.into_iter().flatten() {
        let (points, stroke) = match lead {
            OffsetLead::Round(arc) => {
                let Some(projection) = PlaneProjection::new(ws, plane, arc.at(0.0)) else { continue };
                (arc.project(&projection, 24), Stroke::new(0.6, Color32::WHITE.gamma_multiply(0.7)))
            }
            OffsetLead::Straight(ends) => {
                let Some(projection) = PlaneProjection::new(ws, plane, ends[0]) else { continue };
                (ends.into_iter().map(|p| projection.project(p)).collect(), Stroke::new(1.0, Color32::WHITE))
            }
        };
        if let Some(points) = points {
            painter.add(egui::Shape::line(points, stroke));
        }
    }
}

/// Extension lines, dimension line and arrowheads for a length on its owning plane.
pub(super) fn sketch_dimension(ws: &Workspace, painter: &egui::Painter, line: LinearDim, text: &str, typed: Option<&str>, live: bool) {
    let [a, b] = line.dim;
    if a.distance(b) < 2.0 {
        typed_at_start(painter, line.ends[0], typed);
        return;
    }
    let label = line.plane_label();
    let Some(projection) = PlaneProjection::new(ws, line.plane, label.anchor) else { return };
    let [p, q] = line.model_dim;
    for (tip, toward) in [(p, q - p), (q, p - q)] {
        paint_plane_arrow(painter, &projection, tip, toward);
    }
    let stroke = Stroke::new(1.0, Color32::WHITE);
    for (end, tip) in line.ends.into_iter().zip(line.dim) {
        let out = (tip - end).normalized();
        painter.line_segment([end + out * 3.0, tip + out * 5.0], stroke);
    }
    let galley = plain_dimension_galley(painter, text);
    let half = f64::from(galley.size().x / 2.0 + 4.0) * projection.mm_per_point;
    let under = line_under(line.model_dim, line.model_label, half);
    match (projection.project(under[0]), projection.project(under[1])) {
        (Some(from), Some(to)) if under != line.model_dim => painter.line_segment([from, to], stroke),
        _ => painter.line_segment(line.dim, stroke),
    };
    if let Some(t) = typed {
        value_field(painter, line.label, t);
    } else {
        plane_label(painter, &projection, label, galley, live, true);
    }
}

/// The dimension line `dim` with its value at `mid`, `half` the value's length: it runs on under a value past its end.
pub(super) fn line_under(dim: [DVec2; 2], mid: DVec2, half: f64) -> [DVec2; 2] {
    let Some(u) = (dim[1] - dim[0]).try_normalize() else { return dim };
    let at = (mid - dim[0]).dot(u);
    if at < 0.0 {
        [mid - u * half, dim[1]]
    } else if at > dim[0].distance(dim[1]) {
        [dim[0], mid + u * half]
    } else {
        dim
    }
}

/// How far from a circle's center a value wanted at `at` goes so it covers neither arrowhead: `half` is half its length
/// with some room, and an arrowhead is 9 px long on either side of the rim.
pub(super) fn clear_of_rim(radius: f32, at: f32, half: f32) -> f32 {
    let (inside, outside) = (radius - 9.0 - half, radius + 9.0 + half);
    if at <= inside || at >= outside {
        at
    } else if inside >= 0.0 && at - inside <= outside - at {
        inside
    } else {
        outside
    }
}

/// Where a value `size` points big is drawn on screen, as its text's four corners in reading order (the first two along
/// its top): above its dimension line.
pub(super) fn linear_quad(ws: &Workspace, line: LinearDim, size: Vec2) -> Option<[Pos2; 4]> {
    let label = line.plane_label();
    let projection = PlaneProjection::new(ws, line.plane, label.anchor)?;
    projection.label_quad(projection.lifted_label(label, size.y * 0.5 + 2.0)?, size)
}

/// [`linear_quad`] for a span's value.
pub(super) fn span_quad(ws: &Workspace, span: PlaneSpan, size: Vec2) -> Option<[Pos2; 4]> {
    if !span_shows_label(span) {
        return None;
    }
    let projection = PlaneProjection::new(ws, span.plane, span.text.anchor)?;
    projection.label_quad(span.plain_label(&projection, false)?, size)
}

/// [`linear_quad`] for an angle's value.
pub(super) fn angle_quad(ws: &Workspace, angle: &AngleDim, size: Vec2) -> Option<[Pos2; 4]> {
    PlaneProjection::new(ws, angle.plane, angle.arc.center)?.label_quad(angle.text, size)
}

/// A value's corners as a box on screen: its middle, the way it reads, and half its length and height.
pub(super) fn quad_box(q: [Pos2; 4]) -> (Pos2, Vec2, Vec2) {
    let center = pos2((q[0].x + q[1].x + q[2].x + q[3].x) / 4.0, (q[0].y + q[1].y + q[2].y + q[3].y) / 4.0);
    let (x, y) = (((q[1] - q[0]) + (q[2] - q[3])) / 2.0, ((q[3] - q[0]) + (q[2] - q[1])) / 2.0);
    let along = x.normalized();
    (center, along, vec2(x.length() / 2.0, y.dot(along.rot90()).abs() / 2.0))
}

pub(super) fn paint_plane_arrow(painter: &egui::Painter, projection: &PlaneProjection<'_>, tip: glam::DVec2, toward: glam::DVec2) {
    if let Some(triangle) = projection.arrowhead(tip, toward) {
        painter.add(egui::Shape::convex_polygon(triangle.into(), Color32::WHITE, Stroke::NONE));
    }
}

pub(super) fn plain_dimension_galley(painter: &egui::Painter, text: &str) -> std::sync::Arc<egui::Galley> {
    painter.layout_no_wrap(text.to_string(), theme::mono(12.0), Color32::WHITE)
}

fn span_min_length(style: SpanStyle) -> f32 {
    if matches!(style, SpanStyle::Diameter | SpanStyle::Polygon | SpanStyle::Moved) { 4.0 } else { 2.0 }
}

fn span_shows_label(span: PlaneSpan) -> bool {
    matches!(span.style, SpanStyle::Radius | SpanStyle::Diameter | SpanStyle::Bare)
        || span.ends[0].distance(span.ends[1]) >= span_min_length(span.style)
}

fn span_galley(painter: &egui::Painter, style: SpanStyle, text: &str) -> std::sync::Arc<egui::Galley> {
    if matches!(style, SpanStyle::ArcLeader | SpanStyle::Bare) {
        plain_dimension_galley(painter, text)
    } else {
        sized_dimension_galley(painter, text)
    }
}

fn label_geometry(
    projection: &PlaneProjection<'_>,
    label: PlaneLabel,
    galley: &egui::Galley,
    live: bool,
    lift: bool,
) -> Option<(PlaneLabel, egui::Vec2)> {
    let size = galley.size();
    let label = if lift && !live { projection.lifted_label(label, size.y * 0.5 + 2.0)? } else { label };
    // Include glyph ink that extends beyond its layout, using the same center as tessellation.
    let center = galley.rect.center();
    let ink = (galley.mesh_bounds.min - center).abs().max((galley.mesh_bounds.max - center).abs());
    let size = if galley.mesh_bounds.is_finite() { size.max(ink * 2.0) } else { size };
    let size = if live { size + vec2(10.0, 4.0) } else { size };
    projection.label_quad(label, size)?;
    Some((label, size))
}

pub(super) fn hit_linear(ws: &Workspace, painter: &egui::Painter, line: LinearDim, text: &str, cursor: Pos2) -> bool {
    let label = line.plane_label();
    if line.dim[0].distance(line.dim[1]) < 2.0 {
        return false;
    }
    let Some(projection) = PlaneProjection::new(ws, line.plane, label.anchor) else { return false };
    let galley = plain_dimension_galley(painter, text);
    label_geometry(&projection, label, &galley, false, true).is_some_and(|(label, size)| projection.label_hit(label, size, cursor, 5.0))
}

pub(super) fn hit_span(ws: &Workspace, painter: &egui::Painter, span: PlaneSpan, text: &str, cursor: Pos2, live: bool) -> bool {
    if !span_shows_label(span) {
        return false;
    }
    let Some(projection) = PlaneProjection::new(ws, span.plane, span.text.anchor) else { return false };
    let Some(label) = span.plain_label(&projection, live) else { return false };
    let galley = span_galley(painter, span.style, text);
    label_geometry(&projection, label, &galley, live, false).is_some_and(|(label, size)| projection.label_hit(label, size, cursor, 4.0))
}

/// Whether the pointer is on a polygon's "Type".
pub(super) fn hit_type(ws: &Workspace, painter: &egui::Painter, span: PlaneSpan, cursor: Pos2) -> bool {
    let Some(badge) = span.badge.filter(|_| span_shows_label(span)) else { return false };
    let Some(projection) = PlaneProjection::new(ws, span.plane, badge.anchor) else { return false };
    let galley = plain_dimension_galley(painter, &super::dimension_plane::type_text());
    label_geometry(&projection, badge, &galley, false, false).is_some_and(|(label, size)| projection.label_hit(label, size, cursor, 3.0))
}

pub(super) fn hit_angle(ws: &Workspace, painter: &egui::Painter, angle: &AngleDim, cursor: Pos2) -> bool {
    let Some(projection) = PlaneProjection::new(ws, angle.plane, angle.arc.center) else { return false };
    let galley = plain_dimension_galley(painter, &format_degrees(angle.degrees));
    label_geometry(&projection, angle.text, &galley, false, false)
        .is_some_and(|(label, size)| projection.label_hit(label, size, cursor, 5.0))
}

pub(super) fn plane_label(
    painter: &egui::Painter,
    projection: &PlaneProjection<'_>,
    label: PlaneLabel,
    galley: std::sync::Arc<egui::Galley>,
    live: bool,
    lift: bool,
) {
    let Some((label, size)) = label_geometry(projection, label, &galley, live, lift) else { return };
    let Some(mesh) = projection.project_label(label, &galley, [1, 1]) else { return };
    if live {
        let Some(corners) = projection.label_quad(label, size) else { return };
        painter.add(egui::Shape::convex_polygon(corners.into(), Color32::BLACK, Stroke::new(1.5, theme::c(0x3d55e0))));
    }
    let glyphs = painter.ctx().plugin_or_default::<DimensionGlyphs>();
    let mut glyphs = glyphs.lock();
    if glyphs.in_pass {
        let idx = painter.add(egui::Shape::Noop);
        glyphs.queued.push((painter.layer_id(), painter.clip_rect(), idx, mesh));
    } else {
        // The pass that registers the plugin ends without running it, so these labels take the atlas size as it is
        // now. If later text grows the atlas in that one pass, they look wrong until the next frame.
        let mut mesh = mesh;
        to_atlas(&mut mesh, painter.ctx().fonts(|fonts| fonts.font_image_size()));
        painter.add(egui::Shape::mesh(mesh));
    }
}

fn to_atlas(mesh: &mut egui::Mesh, [w, h]: [usize; 2]) {
    for vertex in &mut mesh.vertices {
        vertex.uv.x /= w as f32;
        vertex.uv.y /= h as f32;
    }
}

// The atlas can grow when later widgets lay out text. Normalize its pixel UVs
// after the UI pass, at the same point in paint order where the label was drawn.
#[derive(Default)]
struct DimensionGlyphs {
    /// Whether this pass started with the plugin registered, so its end will place the queued glyphs.
    in_pass: bool,
    queued: Vec<(egui::LayerId, Rect, egui::layers::ShapeIdx, egui::Mesh)>,
}

impl egui::Plugin for DimensionGlyphs {
    fn debug_name(&self) -> &'static str {
        "Dimension glyphs"
    }

    fn on_begin_pass(&mut self, _ui: &mut egui::Ui) {
        self.in_pass = true;
        self.queued.clear();
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        self.in_pass = false;
        if self.queued.is_empty() {
            return;
        }
        let size = ui.ctx().fonts(|fonts| fonts.font_image_size());
        ui.ctx().graphics_mut(|layers| {
            for (layer, clip, idx, mut mesh) in self.queued.drain(..) {
                to_atlas(&mut mesh, size);
                if let Some(list) = layers.get_mut(layer) {
                    list.set(idx, clip, egui::Shape::mesh(mesh));
                }
            }
        });
    }
}

/// A small white padlock in a dark disc (a fixed value, s11-035).
pub(super) fn padlock(painter: &egui::Painter, at: Pos2, along: egui::Vec2, open: bool) {
    painter.circle_filled(at, 8.0, Color32::from_black_alpha(200));
    let down = -along.rot90();
    let point = |x: f32, y: f32| at + along * x + down * y;
    painter.add(egui::Shape::convex_polygon(
        vec![point(-3.5, -1.25), point(3.5, -1.25), point(3.5, 4.25), point(-3.5, 4.25)],
        Color32::WHITE,
        Stroke::NONE,
    ));
    painter.add(egui::Shape::line(
        (0..=8)
            .map(|i| {
                let t = std::f32::consts::PI * i as f32 / 8.0;
                point(-2.3 * t.cos(), -1.0 - 2.6 * t.sin() - if open { 2.0 } else { 0.0 })
            })
            .collect(),
        Stroke::new(1.3, Color32::WHITE),
    ));
    painter.line_segment([point(-2.3, -1.0), point(-2.3, if open { -3.0 } else { -1.0 })], Stroke::new(1.3, Color32::WHITE));
}

/// A dimension value measured exactly as its painter lays it out.
pub(super) fn value_size(ctx: &egui::Context, text: &str, small_unit: bool) -> egui::Vec2 {
    value_galley(ctx, text, small_unit).size()
}

/// A value's text as [`plain_dimension_galley`] lays it out, or with `small_unit` as [`sized_dimension_galley`] does.
fn value_galley(ctx: &egui::Context, text: &str, small_unit: bool) -> std::sync::Arc<egui::Galley> {
    if !small_unit {
        return ctx.fonts_mut(|f| f.layout_no_wrap(text.to_string(), theme::mono(12.0), Color32::WHITE));
    }
    match text.rsplit_once(' ') {
        Some((num, unit)) if !unit.is_empty() && unit.chars().all(|c| c.is_alphabetic() || c == '"' || c == '\'') => {
            let mut job = egui::text::LayoutJob::default();
            let fmt = |font: egui::FontId| egui::TextFormat { font_id: font, color: Color32::WHITE, ..Default::default() };
            job.append(num, 0.0, fmt(theme::mono(12.0)));
            job.append(unit, 2.0, fmt(theme::body(9.0)));
            ctx.fonts_mut(|f| f.layout_job(job))
        }
        _ => ctx.fonts_mut(|f| f.layout_no_wrap(text.to_string(), theme::mono(12.0), Color32::WHITE)),
    }
}

pub(super) fn sized_dimension_galley(painter: &egui::Painter, text: &str) -> std::sync::Arc<egui::Galley> {
    // The number, then its unit smaller and close after it ("6.3246 mm").
    match text.rsplit_once(' ') {
        Some((num, unit)) if !unit.is_empty() && unit.chars().all(|c| c.is_alphabetic() || c == '"' || c == '\'') => {
            let mut job = egui::text::LayoutJob::default();
            let fmt = |font: egui::FontId| egui::TextFormat { font_id: font, color: Color32::WHITE, ..Default::default() };
            job.append(num, 0.0, fmt(theme::mono(12.0)));
            job.append(unit, 2.0, fmt(theme::body(9.0)));
            painter.layout_job(job)
        }
        _ => painter.layout_no_wrap(text.to_string(), theme::mono(12.0), Color32::WHITE),
    }
}

/// The value field opened by typing: a dark rounded panel holding a blue-rimmed field with the
/// text, an "x+" variable glyph at its right end, and a "123" keypad key beside it.
/// A value typed before the pointer has moved off where the shape starts (a circle's center just placed): there is
/// no line yet to put it on, so the field shows beside that point instead of nowhere (#32).
pub(super) fn typed_at_start(painter: &egui::Painter, at: Pos2, typed: Option<&str>) {
    if let Some(t) = typed {
        value_field(painter, at + vec2(0.0, -40.0), t);
    }
}

pub(super) fn value_field_rect(ctx: &egui::Context, center: Pos2) -> Rect {
    let warning_width = if field_state(ctx).invalid { 24.0 } else { 0.0 };
    Rect::from_min_size(center + vec2(13.0 - 107.0, -17.0), vec2(214.0 + warning_width, 34.0))
}

pub(super) fn value_field(painter: &egui::Painter, center: Pos2, typed: &str) {
    // See-through, neutral grey (sampled over the dark view and over a face): the panel #28282a at 55 %, the
    // field #444448 at 60 % over it, so a face behind only just tints it.
    let alpha = |c: Color32, a: u8| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a);
    let state = field_state(painter.ctx());
    // Room for the warning sign between the field and the keypad key while the text doesn't work.
    let panel = value_field_rect(painter.ctx(), center);
    painter.rect_filled(panel, radius(9), alpha(theme::c(0x28282a), 140));
    note_field(painter, panel.expand(4.0));
    let field = Rect::from_min_size(panel.min + vec2(4.0, 4.0), vec2(176.0, 26.0));
    painter.rect_filled(field, radius(7), alpha(theme::c(0x444448), 153));
    painter.rect_stroke(field, radius(7), Stroke::new(2.0, theme::c(0x2f4793)), StrokeKind::Inside);
    field_text(painter, field, 8.0, typed, theme::body(14.0), &state);
    let ink = theme::c(0xd8d8d8);
    // Out of the way until the project has a variable to insert.
    if state.vars {
        var_button(painter, pos2(field.right() - 15.0, field.center().y), ink, theme::c(0x3a3c48));
    }
    let key = Rect::from_center_size(pos2(panel.right() - 16.0, panel.center().y), vec2(18.0, 13.0));
    painter.rect_stroke(key, radius(2), Stroke::new(1.0, ink), StrokeKind::Inside);
    painter.text(key.center(), Align2::CENTER_CENTER, "123", egui::FontId::new(6.5, egui::FontFamily::Proportional), ink);
    if state.invalid {
        warning_sign(painter, pos2(field.right() + 14.0, field.center().y), 15.0);
    }
    if let Some(e) = state.error.as_deref().filter(|_| state.invalid) {
        error_callout(painter, panel.left_bottom(), e, state.missing.as_deref());
    }
}

/// The text in an open value field with its caret or selection, `pad` in from the field's edge. Text too long for the
/// field scrolls to keep the caret in sight.
fn field_text(painter: &egui::Painter, field: Rect, pad: f32, typed: &str, font: egui::FontId, state: &FieldState) {
    let g = painter.layout_no_wrap(typed.to_string(), font, Tokens::text_strong());
    let x_of = |i: usize| g.pos_from_cursor(egui::text::CCursor::new(i)).min.x;
    let (from, caret) = (x_of(state.caret.0), x_of(state.caret.1));
    let mut inner = field.shrink2(vec2(pad, 0.0));
    if state.vars {
        inner.max.x -= 22.0;
    }
    let (id, room) = (egui::Id::unique(FIELD_SCROLL), inner.width() - 2.0);
    let over = (g.size().x - room).max(0.0);
    let was = painter.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    let scroll = if state.fresh { 0.0 } else { was.max(caret - room).min(caret).min(over).max(0.0) };
    let text_at = pos2(inner.left() - scroll, field.center().y - g.size().y / 2.0);
    painter.ctx().data_mut(|d| {
        d.insert_temp(id, scroll);
        d.insert_temp(egui::Id::unique(FIELD_TEXT), Some((field, text_at, g.clone())));
    });
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(inner.expand2(vec2(2.0, 0.0))));
    if from != caret {
        let sel = Rect::from_x_y_ranges(from.min(caret)..=from.max(caret), 0.0..=g.size().y).translate(text_at.to_vec2());
        painter.rect_filled(sel.expand(1.0), radius(2), Tokens::accent().gamma_multiply(0.55));
    }
    painter.galley(text_at, g, Tokens::text_strong());
    if from == caret {
        let x = text_at.x + caret + 1.0;
        painter.line_segment([pos2(x, field.top() + 5.0), pos2(x, field.bottom() - 5.0)], Stroke::new(1.5, Tokens::accent()));
    }
}

/// Where this frame's value pills were drawn, with their text: a click on one opens the value field with that
/// value in it (some people click rather than type).
pub(in crate::workspace) fn value_pills(ctx: &egui::Context) -> Vec<(Rect, String)> {
    ctx.data(|d| d.get_temp::<Vec<(Rect, String)>>(egui::Id::unique("sc-value-pills"))).unwrap_or_default()
}

/// The text of the value pill at `p`. A slanted pill's bounds reach over its neighbours: those keep their own clicks.
pub(super) fn value_pill_at(ctx: &egui::Context, p: Pos2) -> Option<String> {
    let capsules = ctx.data(|d| d.get_temp::<Vec<([Pos2; 2], Rect)>>(egui::Id::unique(CAPSULES))).unwrap_or_default();
    let on = |(ends, _): &([Pos2; 2], Rect)| seg_distance(p, *ends) <= PILL_H / 2.0 + 1.8;
    value_pills(ctx).into_iter().find_map(|(r, text)| {
        let mine = capsules.iter().find(|c| c.1 == r).is_none_or(on);
        let other = || capsules.iter().any(|c| c.1 != r && on(c));
        (r.expand(3.0).contains(p) && (mine || !other())).then_some(text)
    })
}

fn seg_distance(p: Pos2, [a, b]: [Pos2; 2]) -> f32 {
    let d = b - a;
    let t = if d.length_sq() > 1e-6 { ((p - a).dot(d) / d.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + d * t)
}

/// Where Pattern - Linear's pills were last drawn, by direction: its Distance Type, distance and quantity. `None`
/// for a direction that shows none.
pub(in crate::workspace) fn pattern_pills(ctx: &egui::Context) -> [Option<[Rect; 3]>; 3] {
    ctx.data(|d| d.get_temp(egui::Id::unique("sc-pattern-pills"))).unwrap_or_default()
}

pub(super) fn set_pattern_pills(ctx: &egui::Context, pills: [Option<[Rect; 3]>; 3]) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("sc-pattern-pills"), pills));
}

/// How the value box shows this frame.
#[derive(Clone, Debug, Default)]
pub(in crate::workspace) struct FieldState {
    /// Filled from a clicked pill: the text shows selected and the next key replaces it.
    pub fresh: bool,
    /// The selection's other end and the caret, in characters.
    pub caret: (usize, usize),
    /// The text doesn't make a value (yet): a yellow warning sign beside the box.
    pub invalid: bool,
    /// Return was pressed on it: why, in a callout under the box.
    pub error: Option<String>,
    /// The project has variables: the field shows its insert-variable button (#11).
    pub vars: bool,
    /// The name the text uses that isn't a variable yet: the callout offers to create it (#12).
    pub missing: Option<String>,
}

/// Where this frame's insert-variable button and the callout's Create were drawn (screen rects).
const VAR_BUTTON: &str = "sc-var-button";
const VAR_CREATE: &str = "sc-var-create";
/// The open value field with its buttons and callout: the pointer over it doesn't move what's being drawn.
const FIELD_RECT: &str = "sc-field-rect";
/// The field itself, where its text starts and the text as laid out; and how far that is scrolled.
const FIELD_TEXT: &str = "sc-field-text";
const FIELD_SCROLL: &str = "sc-field-scroll";
/// Every pill drawn along a handle: the middles of its two round ends, and its bounds.
const CAPSULES: &str = "sc-pill-capsules";
type FieldText = (Rect, Pos2, std::sync::Arc<egui::Galley>);

pub(super) fn field_text_at(ctx: &egui::Context) -> Option<FieldText> {
    ctx.data(|d| d.get_temp::<Option<FieldText>>(egui::Id::unique(FIELD_TEXT))).flatten()
}

pub(in crate::workspace) fn field_rect(ctx: &egui::Context) -> Option<Rect> {
    ctx.data(|d| d.get_temp::<Option<Rect>>(egui::Id::unique(FIELD_RECT))).flatten()
}

fn note_field(painter: &egui::Painter, r: Rect) {
    painter.ctx().data_mut(|d| {
        let all = d.get_temp_mut_or_default::<Option<Rect>>(egui::Id::unique(FIELD_RECT));
        *all = Some(all.map_or(r, |a| a.union(r)));
    });
}

pub(in crate::workspace) fn var_button_rect(ctx: &egui::Context) -> Option<Rect> {
    ctx.data(|d| d.get_temp::<Option<Rect>>(egui::Id::unique(VAR_BUTTON))).flatten()
}

pub(in crate::workspace) fn var_create_rect(ctx: &egui::Context) -> Option<Rect> {
    ctx.data(|d| d.get_temp::<Option<Rect>>(egui::Id::unique(VAR_CREATE))).flatten()
}

/// The insert-variable button: an "x" with a small ⊕, its hit area noted.
fn var_button(painter: &egui::Painter, x: Pos2, ink: Color32, back: Color32) {
    painter.text(x, Align2::CENTER_CENTER, "x", egui::FontId::new(15.0, egui::FontFamily::Proportional), ink);
    painter.circle_filled(x + vec2(5.0, 4.0), 4.0, ink);
    painter.line_segment([x + vec2(3.0, 4.0), x + vec2(7.0, 4.0)], Stroke::new(1.2, back));
    painter.line_segment([x + vec2(5.0, 2.0), x + vec2(5.0, 6.0)], Stroke::new(1.2, back));
    let r = Rect::from_center_size(x + vec2(2.0, 1.0), vec2(22.0, 22.0));
    painter.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(VAR_BUTTON), Some(r)));
}

pub(super) fn clear_value_pills(ctx: &egui::Context, state: Option<FieldState>) {
    let typing = state.is_some();
    let state = state.unwrap_or_default();
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique("sc-value-pills"), Vec::<(Rect, String)>::new());
        d.insert_temp(egui::Id::unique("sc-field-state"), state);
        d.insert_temp(egui::Id::unique(VAR_BUTTON), Option::<Rect>::None);
        d.insert_temp(egui::Id::unique(VAR_CREATE), Option::<Rect>::None);
        d.insert_temp(egui::Id::unique(FIELD_RECT), Option::<Rect>::None);
        d.insert_temp(egui::Id::unique(FIELD_TEXT), Option::<FieldText>::None);
        d.insert_temp(egui::Id::unique(CAPSULES), Vec::<([Pos2; 2], Rect)>::new());
        if !typing {
            d.insert_temp(egui::Id::unique(FIELD_SCROLL), 0.0f32);
        }
    });
}

fn field_state(ctx: &egui::Context) -> FieldState {
    ctx.data(|d| d.get_temp::<FieldState>(egui::Id::unique("sc-field-state"))).unwrap_or_default()
}

const WARN: Color32 = Color32::from_rgb(0xf5, 0xc5, 0x18);

/// The yellow warning triangle with its "!" (the value box's "this doesn't work").
fn warning_sign(painter: &egui::Painter, c: Pos2, size: f32) {
    let h = size * 0.9;
    let tri = vec![c + vec2(0.0, -h / 2.0), c + vec2(size / 2.0, h / 2.0), c + vec2(-size / 2.0, h / 2.0)];
    painter.add(egui::Shape::convex_polygon(tri, WARN, Stroke::new(1.5, WARN)));
    let ink = Stroke::new(1.6, theme::c(0x1b1b1b));
    painter.line_segment([c + vec2(0.0, -h * 0.16), c + vec2(0.0, h * 0.16)], ink);
    painter.circle_filled(c + vec2(0.0, h * 0.32), 0.95, theme::c(0x1b1b1b));
}

/// Why the typed value didn't work, in a yellow-tinted callout under the box (`below` is the box's bottom left).
/// A name that isn't a variable yet gets a "Create" line under the reason (#12).
fn error_callout(painter: &egui::Painter, below: Pos2, text: &str, missing: Option<&str>) {
    let mut chars = text.chars();
    let msg = chars.next().map(|f| f.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default();
    let g = painter.layout(crate::i18n::tr_s(msg), theme::body(12.0), Tokens::text_strong(), 200.0);
    let create =
        missing.map(|n| painter.layout_no_wrap(crate::i18n::tr_s(format!("Create {n}…")), theme::strong(12.0), Tokens::icon_blue()));
    let extra = create.as_ref().map_or(egui::Vec2::ZERO, |c| vec2((c.size().x - g.size().x).max(0.0), c.size().y + 8.0));
    let r = Rect::from_min_size(below + vec2(40.0, 8.0), g.size() + extra + vec2(42.0, 18.0));
    painter.rect_filled(r, radius(8), theme::c(0x4a4524));
    note_field(painter, r);
    warning_sign(painter, pos2(r.left() + 16.0, r.top() + 9.0 + 7.0), 13.0);
    let at = pos2(r.left() + 32.0, r.top() + 9.0);
    let line_h = g.size().y;
    painter.galley(at, g, Tokens::text_strong());
    if let Some(c) = create {
        let cr = Rect::from_min_size(at + vec2(0.0, line_h + 8.0), c.size());
        painter.galley(cr.min, c, Tokens::icon_blue());
        painter.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(VAR_CREATE), Some(cr.expand(4.0))));
    }
}

/// A blue-rimmed pill holding a number is a value the running tool takes.
fn note_value_pill(painter: &egui::Painter, r: Rect, text: &str) {
    if text.chars().any(|c| c.is_ascii_digit()) {
        painter
            .ctx()
            .data_mut(|d| d.get_temp_mut_or_default::<Vec<(Rect, String)>>(egui::Id::unique("sc-value-pills")).push((r, text.to_string())));
    }
}

/// The number in a pill's text ("R 2mm" → "2", "⌀10 mm" → "10", "-3.5 mm" → "-3.5").
pub(in crate::workspace) fn pill_number(text: &str) -> Option<String> {
    let start = text.find(|c: char| c.is_ascii_digit() || c == '-' || c == '.')?;
    let n: String = text[start..].chars().take_while(|c| c.is_ascii_digit() || *c == '-' || *c == '.').collect();
    n.parse::<f64>().ok().filter(|v| v.is_finite()).map(|_| n)
}

/// The value label. While typing it becomes the editable box with a blue border.
/// A white value pill whose text runs along `dir` (screen space), kept upright. Returns its bounds.
pub(super) fn axis_pill(painter: &egui::Painter, center: Pos2, dir: egui::Vec2, text: &str, blue_edge: bool) -> Rect {
    axis_pill_ex(painter, center, dir, text, blue_edge, blue_edge)
}

pub(super) fn axis_pill_half_width(painter: &egui::Painter, text: &str) -> f32 {
    axis_pill_galley(painter, text, PILL_INK).size().x / 2.0 + 6.0
}

fn axis_pill_galley(painter: &egui::Painter, text: &str, ink: Color32) -> std::sync::Arc<egui::Galley> {
    painter.layout_no_wrap(text.to_owned(), theme::strong(10.0), ink)
}

/// Half of an axis pill's length, as laid out in a row.
pub(super) fn pill_half(text: &str) -> f32 {
    // (Chinese, Japanese and Korean signs are about twice as wide as letters.)
    text.chars().map(|c| if c > '\u{2e80}' { 5.5 } else { 3.0 }).sum::<f32>() + 8.0
}

/// How far to shift a row of pills running from `a` to `b` so all of it is inside `area`. A row pushed back over the
/// arrow it belongs to (`tip`) also steps aside, so the arrow can still be taken hold of.
pub(super) fn keep_row_in(area: Rect, a: Pos2, b: Pos2, tip: Pos2) -> egui::Vec2 {
    let shift = |lo: f32, hi: f32, min: f32, max: f32| if lo < min { min - lo } else { (max - hi).min(0.0).max(min - lo) };
    let fit = |a: Pos2, b: Pos2| {
        vec2(shift(a.x.min(b.x), a.x.max(b.x), area.left(), area.right()), shift(a.y.min(b.y), a.y.max(b.y), area.top(), area.bottom()))
    };
    let s = fit(a, b);
    if s == egui::Vec2::ZERO {
        return s;
    }
    // How close the row comes to the arrow once shifted by `v`.
    let clear = |v: egui::Vec2| {
        let (p, d) = (a + v, b - a);
        let t = if d.length_sq() > 1e-6 { ((tip - p).dot(d) / d.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
        (p + d * t).distance(tip)
    };
    if clear(s) > 24.0 {
        return s;
    }
    let d = (b - a).normalized();
    let side = vec2(-d.y, d.x);
    let aside = [40.0, -40.0, 60.0, -60.0].map(|k| s + side * k + fit(a + s + side * k, b + s + side * k));
    aside.into_iter().fold(s, |best, v| if clear(best) <= 24.0 && clear(v) > clear(best) { v } else { best })
}

/// [`axis_pill`], saying whether a click on it opens the tool's value field (`value`) apart from its blue edge.
pub(super) fn axis_pill_ex(painter: &egui::Painter, center: Pos2, dir: egui::Vec2, text: &str, blue_edge: bool, value: bool) -> Rect {
    let from = crate::motion::pop_begin(painter);
    let r = axis_pill_drawn(painter, center, dir, text, blue_edge, value, false);
    crate::motion::pop_end(painter, "axis-pill", from, center);
    r
}

/// The "Copy" pill along a handle: white, or blue with white letters while on (as `copy_pill`).
pub(super) fn axis_copy_pill(painter: &egui::Painter, center: Pos2, dir: egui::Vec2, on: bool) -> Rect {
    let from = crate::motion::pop_begin(painter);
    let r = axis_pill_drawn(painter, center, dir, crate::i18n::tr("Copy"), false, false, on);
    crate::motion::pop_end(painter, "axis-pill", from, center);
    r
}

/// How thick a pill along a handle is.
const PILL_H: f32 = 17.0;

fn axis_pill_drawn(painter: &egui::Painter, center: Pos2, dir: egui::Vec2, text: &str, blue_edge: bool, value: bool, lit: bool) -> Rect {
    // Keep text upright; near-vertical text reads upwards, as in the reference.
    let mut angle = dir.y.atan2(dir.x);
    let q = std::f32::consts::FRAC_PI_2;
    if angle > q - 0.05 {
        angle -= std::f32::consts::PI;
    } else if angle < -q - 0.05 {
        angle += std::f32::consts::PI;
    }
    let ink = if lit { Color32::WHITE } else { PILL_INK };
    let galley = axis_pill_galley(painter, text, ink);
    let (w, h) = (galley.size().x + 12.0, PILL_H);
    let (ax, ay) = (vec2(angle.cos(), angle.sin()), vec2(-angle.sin(), angle.cos()));
    let corners: Vec<Pos2> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .map(|(x, y)| center + ax * (w / 2.0 * x) + ay * (h / 2.0 * y))
        .collect();
    // A capsule (round ends), with the blue edge drawn as a slightly bigger capsule behind it.
    let capsule = |r: f32, fill: Color32| {
        let half = (w / 2.0 - h / 2.0).max(0.0);
        let (a, b) = (center - ax * half, center + ax * half);
        painter.circle_filled(a, r, fill);
        painter.circle_filled(b, r, fill);
        painter.add(egui::Shape::convex_polygon(vec![a + ay * r, a - ay * r, b - ay * r, b + ay * r], fill, Stroke::NONE));
    };
    if blue_edge {
        capsule(h / 2.0 + 1.8, Tokens::accent());
    }
    capsule(h / 2.0, if lit { Tokens::accent() } else { Color32::WHITE });
    let size = galley.size();
    let top_left = center - ax * (size.x / 2.0) - ay * (size.y / 2.0);
    painter.add(egui::epaint::TextShape::new(top_left, galley, ink).with_angle(angle));
    let r = Rect::from_points(&corners);
    let half = ax * (w / 2.0 - h / 2.0).max(0.0);
    painter.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<([Pos2; 2], Rect)>>(egui::Id::unique(CAPSULES)).push(([center - half, center + half], r));
    });
    if value {
        note_value_pill(painter, r, text);
    }
    r
}

/// The "Copy" pill under the Move gizmo: white, or blue while on.
pub(super) fn copy_pill(painter: &egui::Painter, center: Pos2, on: bool) -> Rect {
    let r = Rect::from_center_size(center, vec2(40.0, 17.0));
    painter.rect_filled(r, radius(5), if on { Tokens::accent() } else { Color32::WHITE });
    painter.text(
        r.center(),
        Align2::CENTER_CENTER,
        crate::i18n::tr("Copy"),
        theme::strong(10.0),
        if on { Color32::WHITE } else { PILL_INK },
    );
    r
}

/// The Link badge right of a lit Copy pill (s29-019/022): a blue tile with a white chain while copies stay linked
/// (the default), white with a dark chain once unlinked.
pub(super) fn link_pill(painter: &egui::Painter, center: Pos2, linked: bool) -> Rect {
    let r = Rect::from_center_size(center, vec2(19.0, 17.0));
    painter.rect_filled(r, radius(5), if linked { Tokens::accent() } else { Color32::WHITE });
    let ink = if linked { Color32::WHITE } else { PILL_INK };
    // Two links on a diagonal, each a capsule outline.
    let d = vec2(1.0, -1.0).normalized();
    for (a, b) in [(-5.0f32, -0.6f32), (0.6, 5.0)] {
        let (p, q) = (center + d * a, center + d * b);
        let n = vec2(-d.y, d.x);
        let mut pts = Vec::new();
        for i in 0..=8 {
            let t = std::f32::consts::PI * i as f32 / 8.0;
            pts.push(q + (n * t.cos() + d * t.sin()) * 2.2);
        }
        for i in 0..=8 {
            let t = std::f32::consts::PI * i as f32 / 8.0;
            pts.push(p - (n * t.cos() + d * t.sin()) * 2.2);
        }
        painter.add(egui::Shape::closed_line(pts, Stroke::new(1.3, ink)));
    }
    r
}

/// A thick double-headed arrow centered on `c` along `dir` (unit, screen space), with a thin outline.
pub(super) fn double_arrow(painter: &egui::Painter, c: Pos2, dir: egui::Vec2, half: f32, fill: Color32, outline: Color32) {
    let perp = vec2(-dir.y, dir.x);
    paint_arrow(painter, arrow_outline(half).map(|v| c + dir * v.x + perp * v.y), fill, outline);
}

/// A single-headed arrow with the same extent and shaft as the double-headed handle.
pub(super) fn single_arrow(painter: &egui::Painter, center: Pos2, dir: egui::Vec2, half: f32, fill: Color32, outline: Color32) {
    let perp = vec2(-dir.y, dir.x);
    let [tip, wing, shoulder, _, _, _, _, _, other_shoulder, other_wing] = arrow_outline(half);
    let tail = [vec2(-half, shoulder.y), vec2(-half, other_shoulder.y)];
    let pts = [tip, wing, shoulder, tail[0], tail[1], other_shoulder, other_wing].map(|p| center + dir * p.x + perp * p.y);
    painter.add(egui::Shape::closed_line(pts.to_vec(), Stroke::new(2.0, outline)));
    painter.add(egui::Shape::convex_polygon(vec![pts[2], pts[3], pts[4], pts[5]], fill, Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(vec![pts[0], pts[1], pts[6]], fill, Stroke::NONE));
}

/// The double arrow's outline around its center, x along it and y across: a tip, its wing and round to the other tip.
pub(super) fn arrow_outline(half: f32) -> [egui::Vec2; 10] {
    let head = 7.0;
    let shaft = 2.2;
    let neck = half - head;
    [
        vec2(half, 0.0),
        vec2(neck, head),
        vec2(neck, shaft),
        vec2(-neck, shaft),
        vec2(-neck, head),
        vec2(-half, 0.0),
        vec2(-neck, -head),
        vec2(-neck, -shaft),
        vec2(neck, -shaft),
        vec2(neck, -head),
    ]
}

/// Paints an [`arrow_outline`] placed on screen.
pub(super) fn paint_arrow(painter: &egui::Painter, pts: [Pos2; 10], fill: Color32, outline: Color32) {
    painter.add(egui::Shape::closed_line(pts.to_vec(), Stroke::new(2.0, outline)));
    // Not convex: fill as a shaft and two heads.
    painter.add(egui::Shape::convex_polygon(vec![pts[2], pts[3], pts[7], pts[8]], fill, Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(vec![pts[0], pts[1], pts[9]], fill, Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(vec![pts[5], pts[6], pts[4]], fill, Stroke::NONE));
}

/// Offset Face's handle: a short, stubby double arrow with swept-back barbs, light blue with a grey
/// rim (deeper blue while it's pulled).
pub(super) fn face_arrow(painter: &egui::Painter, c: Pos2, dir: egui::Vec2, hot: bool) {
    let perp = vec2(-dir.y, dir.x);
    let (half, head, wing, barb, shaft) = (11.5, 6.5, 6.5, 1.6, 2.4);
    let fill = if hot { theme::c(0x416aff) } else { theme::c(0x6397ff) };
    let outline = theme::c(0x626265);
    // One head: tip, a wing tip swept back, the notch where it meets the shaft; the same on the other side.
    let head_pts = |s: f32| {
        let d = dir * s;
        let tip = c + d * half;
        let base = c + d * (half - head);
        [tip, base + perp * wing - d * barb, base + perp * shaft, base - perp * shaft, base - perp * wing - d * barb]
    };
    let (a, b) = (head_pts(1.0), head_pts(-1.0));
    // Round the outline: one side of both heads (+perp), then the other.
    let ring = vec![a[0], a[1], a[2], b[2], b[1], b[0], b[4], b[3], a[3], a[4]];
    painter.add(egui::Shape::closed_line(ring, Stroke::new(1.6, outline)));
    painter.add(egui::Shape::convex_polygon(vec![a[2], b[2], b[3], a[3]], fill, Stroke::NONE));
    for h in [a, b] {
        // The barbs make a head concave: three triangles from its tip.
        for tri in [[h[0], h[1], h[2]], [h[0], h[2], h[3]], [h[0], h[3], h[4]]] {
            painter.add(egui::Shape::convex_polygon(tri.to_vec(), fill, Stroke::NONE));
        }
    }
}

/// The rounded drop at the far end of a dashed lead: its point runs on along the line.
pub(super) fn lead_drop(painter: &egui::Painter, tip: Pos2, dir: egui::Vec2, ink: Color32) {
    let perp = vec2(-dir.y, dir.x);
    let c = tip - dir * 6.0;
    painter.circle_filled(c, 3.6, ink);
    painter.add(egui::Shape::convex_polygon(vec![tip, c + perp * 3.4 - dir * 0.6, c - perp * 3.4 - dir * 0.6], ink, Stroke::NONE));
}

/// The white cone where Offset Plane's dashed lead ends, 16 px long with a rounded base.
pub(super) fn lead_cone(painter: &egui::Painter, tip: Pos2, dir: egui::Vec2) {
    let perp = vec2(-dir.y, dir.x);
    let side = |along: f32, out: f32| tip - dir * along + perp * out;
    let outline = vec![tip, side(13.0, 4.3), side(14.8, 3.4), side(16.0, 0.0), side(14.8, -3.4), side(13.0, -4.3)];
    painter.add(egui::Shape::convex_polygon(outline, Color32::WHITE, Stroke::NONE));
}

/// The ink on the white pills and badges over the view. They're white in both themes (s25 light, s11-075 dark), so
/// their ink isn't themed either.
pub(in crate::workspace) const PILL_INK: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x1e);

/// A small white rounded label (blue-edged for angles), like the reference's handle values.
pub(super) fn pill(painter: &egui::Painter, center: Pos2, text: &str, blue_edge: bool) {
    let from = crate::motion::pop_begin(painter);
    pill_drawn(painter, center, text, blue_edge);
    crate::motion::pop_end(painter, "pill", from, center);
}

fn pill_drawn(painter: &egui::Painter, center: Pos2, text: &str, blue_edge: bool) {
    let galley = painter.layout_no_wrap(text.to_string(), theme::strong(10.5), PILL_INK);
    let r = Rect::from_center_size(center, vec2(galley.size().x + 12.0, 18.0));
    painter.rect_filled(r, radius(5), Color32::WHITE);
    if blue_edge {
        painter.rect_stroke(r, radius(5), Stroke::new(2.0, Tokens::accent()), StrokeKind::Inside);
        note_value_pill(painter, r, text);
    }
    painter.galley(r.center() - galley.size() / 2.0, galley, PILL_INK);
}

pub(super) fn value_box(painter: &egui::Painter, center: Pos2, text: &str, typed: Option<&str>) {
    let from = crate::motion::pop_begin(painter);
    value_box_drawn(painter, center, text, typed);
    // The typed field pops on its own when typing starts.
    crate::motion::pop_end(painter, if typed.is_some() { "value-field" } else { "value" }, from, center);
}

fn value_box_drawn(painter: &egui::Painter, center: Pos2, text: &str, typed: Option<&str>) {
    let (shown, editing) = match typed {
        Some(t) => (t.to_string(), true),
        None => (text.to_string(), false),
    };
    let galley = painter.layout_no_wrap(shown.clone(), theme::mono(11.5), Tokens::text_strong());
    let state = field_state(painter.ctx());
    let w = galley.size().x.max(if editing { 84.0 } else { 0.0 }) + 12.0;
    let r = Rect::from_center_size(center, vec2(w, 20.0));
    // Plain labels float on the view (no box), the live field gets the blue-bordered box.
    if !editing {
        painter.text(r.center(), Align2::CENTER_CENTER, shown, theme::mono(11.5), hex_text());
        return;
    }
    let r = Rect::from_min_size(r.min, vec2(r.width() + 18.0, r.height()));
    painter.rect_filled(r, radius(4), theme::c(0x1b1f2b));
    let border = Stroke::new(1.5, Tokens::accent());
    note_field(painter, r.expand2(vec2(4.0 + if state.invalid { 24.0 } else { 0.0 }, 4.0)));
    // The insert-variable button at the right end of the field, once there are variables.
    if state.vars {
        var_button(painter, pos2(r.right() - 12.0, r.center().y), Tokens::text_dim(), theme::c(0x1b1f2b));
    }
    painter.rect_stroke(r, radius(4), border, StrokeKind::Inside);
    field_text(painter, r, 6.0, &shown, theme::mono(11.5), &state);
    if state.invalid {
        warning_sign(painter, pos2(r.right() + 12.0, r.center().y), 14.0);
    }
    if let Some(e) = state.error.as_deref().filter(|_| state.invalid) {
        error_callout(painter, r.left_bottom() - vec2(40.0, 0.0), e, state.missing.as_deref());
    }
}

/// A tool's target badge (Replace Face, Project as Edge, Split Body): white, a purple ring, a crosshair.
pub(super) fn target_badge(painter: &egui::Painter, c: Pos2) {
    painter.circle_filled(c, 18.0, Color32::WHITE);
    painter.circle_stroke(c, 15.0, Stroke::new(1.6, theme::c(TARGET_RING)));
    crosshair(painter, c, 1.0);
}

/// The purple of a target badge's ring.
const TARGET_RING: u32 = 0xa162f8;

/// A target badge's crosshair, 20 px across at `scale` 1.
fn crosshair(painter: &egui::Painter, c: Pos2, scale: f32) {
    let ink = Stroke::new(1.6, PILL_INK);
    painter.circle_stroke(c, 6.5 * scale, ink);
    painter.circle_filled(c, 2.0 * scale, PILL_INK);
    for d in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] {
        painter.line_segment([c + d * 6.5 * scale, c + d * 10.0 * scale], ink);
    }
}

/// A white capsule with a ring in `ring`.
fn capsule(painter: &egui::Painter, c: Pos2, ring: Color32) {
    let r = Rect::from_center_size(c, vec2(34.0, 24.0));
    painter.rect_filled(r, radius(12), Color32::WHITE);
    painter.rect_stroke(r.shrink(2.5), radius(10), Stroke::new(1.6, ring), StrokeKind::Inside);
}

/// 3D Mirror's badge on its plane: a capsule as on what it mirrors, with a purple ring and a crosshair.
pub(super) fn plane_badge(painter: &egui::Painter, c: Pos2) {
    capsule(painter, c, theme::c(TARGET_RING));
    crosshair(painter, c, 0.68);
}

/// A white capsule with a blue ring around a tool's glyph.
pub(super) fn capsule_badge(painter: &egui::Painter, c: Pos2, icon: crate::icons::Icon) {
    capsule(painter, c, theme::c(0x1f9bff));
    crate::icons::paint_on(painter, Rect::from_center_size(c, vec2(16.0, 16.0)), icon, PILL_INK, Color32::WHITE);
}

/// Mirror's badge on what is mirrored.
pub(super) fn mirror_badge(painter: &egui::Painter, c: Pos2) {
    capsule_badge(painter, c, crate::icons::Icon::Mirror);
}

/// Rotate Around Axis's badge on what turns: white, a blue ring, a blue block with an arrow turning under it.
pub(super) fn body_badge(painter: &egui::Painter, c: Pos2) {
    painter.circle_filled(c, 18.0, Color32::WHITE);
    painter.circle_stroke(c, 15.0, Stroke::new(1.6, theme::c(0x1f9bff)));
    // The arrow: most of a flat ring under the block, its head on the left.
    let ring = |deg: f32| {
        let a = deg.to_radians();
        c + vec2(8.5 * a.cos(), 3.5 + 4.5 * a.sin())
    };
    let path: Vec<Pos2> = (0..=16).map(|i| ring(-10.0 + 200.0 * i as f32 / 16.0)).collect();
    painter.add(egui::Shape::line(path, Stroke::new(1.5, PILL_INK)));
    let (tip, back) = (ring(195.0), ring(175.0));
    let dir = (tip - back).normalized();
    let side = dir.rot90() * 2.6;
    painter.add(egui::Shape::convex_polygon(vec![tip + dir * 3.0, tip + side, tip - side], PILL_INK, Stroke::NONE));
    // The block, seen from above at an angle.
    let (b, r) = (c + vec2(0.0, -3.0), 5.5);
    let (w, h) = (r * 0.87, r * 0.5);
    let face = |pts: [Vec2; 4], color: u32| {
        painter.add(egui::Shape::convex_polygon(pts.iter().map(|v| b + *v).collect(), theme::c(color), Stroke::NONE));
    };
    face([vec2(0.0, -r), vec2(w, -h), vec2(0.0, 0.0), vec2(-w, -h)], 0x6cc8ff);
    face([vec2(-w, -h), vec2(0.0, 0.0), vec2(0.0, r), vec2(-w, h)], 0x1f9bff);
    face([vec2(0.0, 0.0), vec2(w, -h), vec2(w, h), vec2(0.0, r)], 0x1572c8);
}

pub(super) fn paint_plane_arc(painter: &egui::Painter, projection: &PlaneProjection<'_>, arc: PlaneArc, path: Vec<Pos2>) {
    painter.add(egui::Shape::line(path, Stroke::new(1.0, Color32::WHITE)));
    for (t, sign) in [(0.0, 1.0), (1.0, -1.0)] {
        let tip = arc.at(t);
        let tangent = (tip - arc.center).perp() * (arc.sweep.signum() * sign);
        paint_plane_arrow(painter, projection, tip, tangent);
    }
}

pub(super) fn angle_dim(ws: &Workspace, painter: &egui::Painter, angle: AngleDim, typed: Option<&str>) {
    let Some(projection) = PlaneProjection::new(ws, angle.plane, angle.arc.center) else { return };
    for lead in angle.leads.into_iter().flatten() {
        painter.line_segment(lead, Stroke::new(1.0, Color32::WHITE));
    }
    let white = Stroke::new(1.0, Color32::WHITE);
    // In the opposite angle the sides are carried on past the corner to reach its arc.
    if angle.opposite {
        let reach = angle.arc.radius + 6.0 * projection.mm_per_point;
        for side in angle.sides {
            if let (Some(c), Some(end)) =
                (projection.project(angle.arc.center), projection.project(angle.arc.center + DVec2::from_angle(side) * reach))
            {
                painter.line_segment([c, end], white);
            }
        }
    }
    painter.add(egui::Shape::line(angle.path, white));
    // The arrows stay on the sides, wherever the value went, pointing in towards each other.
    let turn = (angle.sides[1] - angle.sides[0]).signum();
    for (side, sign) in [(angle.sides[0], 1.0), (angle.sides[1], -1.0)] {
        let ray = DVec2::from_angle(side);
        paint_plane_arrow(painter, &projection, angle.arc.center + ray * angle.arc.radius, ray.perp() * (turn * sign));
    }
    if let Some(t) = typed {
        value_field(painter, angle.label, t);
    } else {
        plane_label(painter, &projection, angle.text, plain_dimension_galley(painter, &format_degrees(angle.degrees)), false, false);
    }
}

#[cfg(test)]
mod tests {
    /// A diameter's value past the rim, wearing its lock: the line runs on past the value to make room for the lock.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn an_outside_diameter_line_reaches_past_its_lock() {
        use super::super::dimension_plane::{PlaneProjection, PlaneSpan, SpanStyle};
        use super::super::in_app::{look_from, sketch_with};
        use glam::DVec2;

        let (mut ws, ctx) = sketch_with(&[serde_json::json!(["circle", {"center": [0, 0], "radius": 10}])]);
        look_from(&ctx, &mut ws, shapecraft_render::StandardView::Top);
        let plane = ws.sketch_plane().unwrap();
        let mut span = PlaneSpan::new(&ws, plane, [DVec2::new(-10.0, 0.0), DVec2::new(10.0, 0.0)], SpanStyle::Diameter, 0).unwrap();
        let at = DVec2::new(16.0, 0.0);
        (span.text.anchor, span.label, span.room) = (at, PlaneProjection::new(&ws, plane, at).unwrap().project(at).unwrap(), 20.0);
        let text = "Ø 20 mm";
        let end = span.label.x + super::value_size(&ctx, text, true).x / 2.0 + 20.0;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))),
                ..Default::default()
            },
            |ui| super::paint_span(&ws, ui.painter(), span, text, None, false),
        );
        output.textures_delta.clear();
        fn farthest(s: &egui::Shape) -> f32 {
            match s {
                egui::Shape::LineSegment { points, .. } => points[0].x.max(points[1].x),
                egui::Shape::Vec(shapes) => shapes.iter().map(farthest).fold(0.0_f32, f32::max),
                _ => 0.0,
            }
        }
        let farthest = output.shapes.iter().map(|s| farthest(&s.shape)).fold(0.0_f32, f32::max);
        assert!(farthest >= end - 0.5, "diameter ends at {farthest}, needs {end}");
    }

    /// #96: a pattern's pills stay inside the canvas, and off the arrow they were pushed back over.
    #[test]
    fn a_row_of_pills_stays_in_reach() {
        use super::keep_row_in;
        use egui::{Rect, pos2};
        let area = Rect::from_min_max(pos2(200.0, 70.0), pos2(1000.0, 700.0));
        let inside = keep_row_in(area, pos2(400.0, 300.0), pos2(600.0, 350.0), pos2(370.0, 290.0));
        assert_eq!(inside, egui::Vec2::ZERO, "a row with room isn't moved");
        for (a, b, tip) in [
            (pos2(950.0, 300.0), pos2(1150.0, 380.0), pos2(930.0, 290.0)),
            (pos2(300.0, 300.0), pos2(90.0, 320.0), pos2(330.0, 300.0)),
            (pos2(500.0, 680.0), pos2(520.0, 880.0), pos2(500.0, 640.0)),
            (pos2(990.0, 690.0), pos2(1200.0, 900.0), pos2(970.0, 670.0)),
        ] {
            let s = keep_row_in(area, a, b, tip);
            assert!(area.expand(0.5).contains(a + s) && area.expand(0.5).contains(b + s), "{a:?} {b:?} moved by {s:?}");
            let d = (b - a).normalized();
            let t = (tip - (a + s)).dot(d).clamp(0.0, (b - a).length());
            assert!((a + s + d * t).distance(tip) > 24.0, "the row covers its arrow: {s:?}");
        }
    }

    #[test]
    fn a_pill_gives_its_number() {
        use super::pill_number;
        assert_eq!(pill_number("19 mm").as_deref(), Some("19"));
        assert_eq!(pill_number("R 2mm").as_deref(), Some("2"));
        assert_eq!(pill_number("⌀10 mm").as_deref(), Some("10"));
        assert_eq!(pill_number("-3.5 mm").as_deref(), Some("-3.5"));
        assert_eq!(pill_number("1.50×").as_deref(), Some("1.50"));
        assert_eq!(pill_number("45°").as_deref(), Some("45"));
        assert_eq!(pill_number("Copy"), None);
    }
}
