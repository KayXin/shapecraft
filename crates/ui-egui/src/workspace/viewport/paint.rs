//! Painter helpers for what is drawn over the view: dimension lines and labels, value fields, pills, arrows and
//! badges.

use egui::{Align2, Color32, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};

use super::dimensions::{ANGLE_RADIUS, AngleDim, format_degrees};
use crate::theme::{self, Tokens, radius};

/// Where `dimension` puts its label for the edge a→b.
pub(super) fn dim_label_pos(a: Pos2, b: Pos2, offset: f32) -> Pos2 {
    let d = b - a;
    if d.length() < 1e-3 {
        return a;
    }
    let n = vec2(-d.y, d.x).normalized();
    let n = if n.y > 0.0 || (n.y == 0.0 && n.x < 0.0) { -n } else { n };
    a + d * 0.5 + n * offset
}

fn hex_text() -> Color32 {
    theme::c(0xd7d7d7)
}

/// `Dim::line` offset meaning "a radius from the first point to the second".
pub(super) const RADIAL: f32 = -1.0;
/// A value on a leader from outside: the arrow at `tip` (a corner), the line running on away from `from` (the
/// center) with the boxed value at its end, turned along it.
pub(super) fn leader_dim(painter: &egui::Painter, from: Pos2, tip: Pos2, text: &str, typed: Option<&str>, live: bool) {
    let d = tip - from;
    if d.length() < 2.0 {
        typed_at_start(painter, from, typed);
        return;
    }
    let u = d.normalized();
    let pp = vec2(-u.y, u.x);
    let white = Color32::WHITE;
    let tail = tip + u * 48.0;
    painter.line_segment([tip, tail], Stroke::new(1.0, white));
    painter.add(egui::Shape::convex_polygon(vec![tip, tip + u * 9.0 + pp * 3.5, tip + u * 9.0 - pp * 3.5], white, Stroke::NONE));
    match typed {
        Some(t) => value_field(painter, tail + u * 40.0, t),
        None => sketch_dimension_label(painter, leader_label(from, tip, text), u, text, live),
    }
}

/// The middle of the value on a radius leader.
pub(super) fn leader_label(from: Pos2, tip: Pos2, text: &str) -> Pos2 {
    tip + (tip - from).normalized() * (48.0 + text.chars().count() as f32 * 3.6 + 5.0)
}

/// A radius drawn dashed from the center to `b`, its value beside the middle (a placed polygon, s11-066).
pub(super) fn dashed_radius(painter: &egui::Painter, a: Pos2, b: Pos2, text: &str, typed: Option<&str>) {
    let d = b - a;
    if d.length() < 4.0 {
        typed_at_start(painter, a, typed);
        return;
    }
    painter.add(egui::Shape::dashed_line(&[a, b], Stroke::new(1.0, Color32::WHITE), 4.0, 3.0));
    let u = d.normalized();
    let pp = vec2(-u.y, u.x);
    let side = if pp.y > 0.0 { -pp } else { pp };
    match typed {
        Some(t) => value_field(painter, a + d * 0.5, t),
        None => sketch_dimension_label(painter, a + d * 0.5 + side * 9.0, u, text, false),
    }
}

/// `Dim::line` offset meaning "a dashed radius from the center (first) to a corner (second)".
pub(super) const DASHED_RADIUS: f32 = -3.0;

/// `Dim::line` offset meaning "a diameter across from the first point to the second".
pub(super) const DIAMETER: f32 = -2.0;
/// An arc's radius, drawn by its own leader with the angle (`paint_arc_dims`).
pub(super) const ARC_LEADER: f32 = -4.0;

/// A circle's diameter as 26.200 shows it (s11-060/061): a dashed line across, arrowheads at the rim, the value
/// turned along it at `at` (boxed while live). With the value past the rim at `b`, the line runs on to it and both
/// arrowheads point in from outside.
pub(super) fn diameter_dim(painter: &egui::Painter, a: Pos2, b: Pos2, at: Pos2, text: &str, typed: Option<&str>, live: bool, room: f32) {
    let d = b - a;
    if d.length() < 4.0 {
        typed_at_start(painter, a.lerp(b, 0.5), typed);
        return;
    }
    let u = d.normalized();
    let pp = vec2(-u.y, u.x);
    let white = Color32::WHITE;
    let outside = (at - b).dot(u) > 0.0;
    // The line stops for the value, or the dashes run through its digits.
    let gap = match typed {
        None if !live => value_size(painter.ctx(), text, true).x / 2.0 + 5.0,
        _ => 0.0,
    };
    let gap = if outside || gap * 2.0 < d.length() { gap } else { 0.0 };
    let along = Vec2::angled(upright(u));
    let low = at - u * (gap + if along.dot(u) < 0.0 { room } else { 0.0 });
    let high = at + u * (gap + if along.dot(u) >= 0.0 { room } else { 0.0 });
    for (from, to) in [(a, low), (high, b)] {
        if (to - from).dot(u) > 1.0 {
            painter.add(egui::Shape::dashed_line(&[from, to], Stroke::new(1.0, white), 4.0, 3.0));
        }
    }
    if outside && room > 0.0 {
        let half = value_size(painter.ctx(), text, true).x / 2.0;
        painter.add(egui::Shape::dashed_line(&[at + along * (half + 2.0), at + along * (half + room)], Stroke::new(1.0, white), 4.0, 3.0));
    }
    let inward = if outside { -1.0f32 } else { 1.0 };
    for (tip, s) in [(a, inward), (b, -inward)] {
        painter.add(egui::Shape::convex_polygon(
            vec![tip, tip + u * 9.0 * s + pp * 3.5, tip + u * 9.0 * s - pp * 3.5],
            white,
            Stroke::NONE,
        ));
    }
    match typed {
        Some(t) => value_field(painter, at, t),
        None => sketch_dimension_label(painter, at, u, text, live),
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

/// A radius as observed on ellipses: a thin line from the center `a` to the rim `b`, an arrowhead at the rim, and
/// the label running along the line beside its middle (the live one in the value box).
pub(super) fn radius_dim(painter: &egui::Painter, a: Pos2, b: Pos2, text: &str, typed: Option<&str>, live: bool) {
    let d = b - a;
    if d.length() < 2.0 {
        typed_at_start(painter, a, typed);
        return;
    }
    // 26.200 (s11-063): a white line center→rim with an arrowhead at the rim; the live value boxed on the line, a
    // settled one just beside it, both turned along it.
    let col = Color32::WHITE;
    let u = d.normalized();
    let perp = vec2(-u.y, u.x);
    painter.line_segment([a, b - u * 6.0], Stroke::new(1.0, col));
    painter.add(egui::Shape::convex_polygon(vec![b, b - u * 9.0 + perp * 3.5, b - u * 9.0 - perp * 3.5], col, Stroke::NONE));
    let mid = a + d * 0.5;
    if let Some(t) = typed {
        value_field(painter, mid, t);
        return;
    }
    let side = if perp.y > 0.0 { -perp } else { perp };
    sketch_dimension_label(painter, if live { mid } else { mid + side * 9.0 }, u, text, live);
}

/// The dimension line `dim` with its value at `mid`, `half` the value's length: it runs on under a value past its end.
pub(super) fn line_under(dim: [Pos2; 2], mid: Pos2, half: f32) -> [Pos2; 2] {
    let u = (dim[1] - dim[0]).normalized();
    let at = (mid - dim[0]).dot(u);
    if at < 0.0 {
        [mid - u * half, dim[1]]
    } else if at > dim[0].distance(dim[1]) {
        [dim[0], mid + u * half]
    } else {
        dim
    }
}

/// A sketch dimension as 26.200 draws it: extension lines from the ends `ends` out to `dim`, the dimension line
/// with arrowheads, and the value at `mid` along it, upright. `live` puts the value in a black box with a blue rim;
/// typing shows the value field instead.
pub(super) fn sketch_dimension(
    painter: &egui::Painter,
    ends: [Pos2; 2],
    dim: [Pos2; 2],
    mid: Pos2,
    text: &str,
    typed: Option<&str>,
    live: bool,
) {
    let d = dim[1] - dim[0];
    if d.length() < 2.0 {
        typed_at_start(painter, ends[0], typed);
        return;
    }
    let col = Color32::WHITE;
    let u = d.normalized();
    for i in 0..2 {
        let out = (dim[i] - ends[i]).normalized();
        painter.line_segment([ends[i] + out * 3.0, dim[i] + out * 5.0], Stroke::new(1.0, col));
    }
    let galley = painter.layout_no_wrap(text.to_string(), theme::mono(12.0), col);
    let size = galley.size();
    painter.line_segment(line_under(dim, mid, size.x / 2.0 + 4.0), Stroke::new(1.0, col));
    let perp = vec2(-u.y, u.x);
    for (p, s) in [(dim[0], 1.0f32), (dim[1], -1.0)] {
        painter.add(egui::Shape::convex_polygon(vec![p, p + u * 9.0 * s + perp * 3.5, p + u * 9.0 * s - perp * 3.5], col, Stroke::NONE));
    }
    if let Some(t) = typed {
        value_field(painter, mid, t);
        return;
    }
    let angle = upright(u);
    let (ax, ay) = (vec2(angle.cos(), angle.sin()), vec2(-angle.sin(), angle.cos()));
    if live {
        let (hw, hh) = (size.x / 2.0 + 5.0, size.y / 2.0 + 2.0);
        let corners = vec![mid - ax * hw - ay * hh, mid + ax * hw - ay * hh, mid + ax * hw + ay * hh, mid - ax * hw + ay * hh];
        painter.add(egui::Shape::convex_polygon(corners, Color32::BLACK, Stroke::new(1.5, theme::c(0x3d55e0))));
    }
    // Plain (a placed line's) labels sit just above the dimension line; the live one covers it.
    let lift = if live { 0.0 } else { size.y / 2.0 + 2.0 };
    let pos = mid - ax * (size.x / 2.0) - ay * (size.y / 2.0 + lift);
    painter.add(egui::epaint::TextShape::new(pos, galley, col).with_angle(angle));
}

/// An offset's dimension: a plain line from the curve to its copy with an arrowhead there, and the value (or the field
/// it's typed into) at `label`.
pub(super) fn offset_dimension(painter: &egui::Painter, ends: [Pos2; 2], label: Pos2, text: &str, typed: Option<&str>) {
    let [from, tip] = ends;
    let u = (tip - from).normalized();
    let side = u.rot90() * 3.5;
    painter.line_segment(ends, Stroke::new(1.0, Color32::WHITE));
    painter.add(egui::Shape::convex_polygon(vec![tip, tip - u * 9.0 + side, tip - u * 9.0 - side], Color32::WHITE, Stroke::NONE));
    match typed {
        Some(t) => value_field(painter, label, t),
        None => sketch_dimension_label(painter, label, u, text, false),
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

/// [`sketch_dimension`] for an edge a→b on screen, `offset` px out on the outside (up or right; negative: down or
/// left), like the old screen-space dimensions.
pub(super) fn screen_dim(painter: &egui::Painter, a: Pos2, b: Pos2, offset: f32, text: &str, typed: Option<&str>, live: bool) {
    if (b - a).length() < 2.0 {
        typed_at_start(painter, a, typed);
        return;
    }
    let n = vec2(-(b - a).y, (b - a).x).normalized();
    let n = if n.y > 0.0 || (n.y == 0.0 && n.x < 0.0) { -n } else { n };
    sketch_dimension(painter, [a, b], [a + n * offset, b + n * offset], a.lerp(b, 0.5) + n * offset, text, typed, live);
}

/// The angle a value running along `u` is drawn at, so it never stands on its head.
pub(super) fn upright(u: egui::Vec2) -> f32 {
    let mut angle = u.y.atan2(u.x);
    let q = std::f32::consts::FRAC_PI_2;
    if angle > q {
        angle -= std::f32::consts::PI;
    } else if angle < -q + 0.01 {
        // Vertical values read top to bottom (s11-053).
        angle += std::f32::consts::PI;
    }
    angle
}

/// How far above its dimension line the middle of a value sits (mono 12 px is 16 px high, with 2 px of room).
pub(super) const LABEL_LIFT: f32 = 10.0;

/// A dimension value measured exactly as its painter lays it out.
pub(super) fn value_size(ctx: &egui::Context, text: &str, small_unit: bool) -> egui::Vec2 {
    value_galley(ctx, text, small_unit).size()
}

fn value_galley(ctx: &egui::Context, text: &str, small_unit: bool) -> std::sync::Arc<egui::Galley> {
    if !small_unit {
        return ctx.fonts_mut(|f| f.layout_no_wrap(text.to_string(), theme::mono(12.0), Color32::WHITE));
    }
    // The number, then its unit smaller and close after it ("6.3246 mm").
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

/// A dimension's value at `mid`, turned along `u` and kept upright; `live` boxes it (black, blue rim).
pub(super) fn sketch_dimension_label(painter: &egui::Painter, mid: Pos2, u: egui::Vec2, text: &str, live: bool) {
    let angle = upright(u);
    let (ax, ay) = (vec2(angle.cos(), angle.sin()), vec2(-angle.sin(), angle.cos()));
    let galley = value_galley(painter.ctx(), text, true);
    let size = galley.size();
    if live {
        let (hw, hh) = (size.x / 2.0 + 5.0, size.y / 2.0 + 2.0);
        let corners = vec![mid - ax * hw - ay * hh, mid + ax * hw - ay * hh, mid + ax * hw + ay * hh, mid - ax * hw + ay * hh];
        painter.add(egui::Shape::convex_polygon(corners, Color32::BLACK, Stroke::new(1.5, theme::c(0x3d55e0))));
    }
    let pos = mid - ax * (size.x / 2.0) - ay * (size.y / 2.0);
    painter.add(egui::epaint::TextShape::new(pos, galley, Color32::WHITE).with_angle(angle));
}

/// The value field opened by typing: a dark rounded panel holding a blue-rimmed field with the
/// text, an "x+" variable glyph at its right end, and a "123" keypad key beside it.
/// A value typed before the pointer has moved off where the shape starts (a circle's center just placed): there is
/// no line yet to put it on, so the field shows beside that point instead of nowhere (#32).
fn typed_at_start(painter: &egui::Painter, at: Pos2, typed: Option<&str>) {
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
    let g = painter.layout_no_wrap(typed.to_string(), theme::body(14.0), Tokens::text_strong());
    let tw = g.size().x;
    let text_at = pos2(field.left() + 8.0, field.center().y - g.size().y / 2.0);
    // Filled from a clicked pill: the text shows selected (the next key replaces it), no caret.
    let fresh = state.fresh;
    if fresh && tw > 0.0 {
        let sel = Rect::from_min_size(text_at - vec2(1.0, 1.0), g.size() + vec2(2.0, 2.0));
        painter.rect_filled(sel, radius(2), Tokens::accent().gamma_multiply(0.55));
    }
    painter.galley(text_at, g, Tokens::text_strong());
    // The caret right after the text.
    let cx = field.left() + 9.0 + tw;
    if !fresh {
        painter.line_segment([pos2(cx, field.top() + 6.0), pos2(cx, field.bottom() - 6.0)], Stroke::new(1.5, Tokens::accent()));
    }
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

/// Where this frame's value pills were drawn, with their text: a click on one opens the value field with that
/// value in it (some people click rather than type).
pub(in crate::workspace) fn value_pills(ctx: &egui::Context) -> Vec<(Rect, String)> {
    ctx.data(|d| d.get_temp::<Vec<(Rect, String)>>(egui::Id::unique("sc-value-pills"))).unwrap_or_default()
}

/// How the value box shows this frame.
#[derive(Clone, Debug, Default)]
pub(in crate::workspace) struct FieldState {
    /// Filled from a clicked pill: the text shows selected and the next key replaces it.
    pub fresh: bool,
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

pub(super) fn clear_value_pills(ctx: &egui::Context, state: FieldState) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique("sc-value-pills"), Vec::<(Rect, String)>::new());
        d.insert_temp(egui::Id::unique("sc-field-state"), state);
        d.insert_temp(egui::Id::unique(VAR_BUTTON), Option::<Rect>::None);
        d.insert_temp(egui::Id::unique(VAR_CREATE), Option::<Rect>::None);
        d.insert_temp(egui::Id::unique(FIELD_RECT), Option::<Rect>::None);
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
    let (w, h) = (galley.size().x + 12.0, 17.0);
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
    let state = field_state(painter.ctx());
    note_field(painter, r.expand2(vec2(4.0 + if state.invalid { 24.0 } else { 0.0 }, 4.0)));
    // The insert-variable button at the right end of the field, once there are variables.
    if state.vars {
        var_button(painter, pos2(r.right() - 12.0, r.center().y), Tokens::text_dim(), theme::c(0x1b1f2b));
    }
    painter.rect_stroke(r, radius(4), border, StrokeKind::Inside);
    let anchor = if editing { Align2::LEFT_CENTER } else { Align2::CENTER_CENTER };
    let pos = if editing { pos2(r.left() + 6.0, r.center().y) } else { r.center() };
    painter.text(pos, anchor, shown, theme::mono(11.5), Tokens::text_strong());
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
    painter.circle_stroke(c, 15.0, Stroke::new(1.6, theme::c(0xa162f8)));
    let ink = Stroke::new(1.6, PILL_INK);
    painter.circle_stroke(c, 6.5, ink);
    painter.circle_filled(c, 2.0, PILL_INK);
    for d in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] {
        painter.line_segment([c + d * 6.5, c + d * 10.0], ink);
    }
}

/// An angle dimension as observed (s15-006): a thin white arc between the two lines with arrowheads pointing into
/// them, the value outside the arc's middle, turned along it (or the value field while it's typed).
pub(super) fn angle_dim(painter: &egui::Painter, a: &AngleDim, typed: Option<&str>) {
    let white = Color32::WHITE;
    let arc: Vec<Pos2> = (0..=32).map(|i| a.at(ANGLE_RADIUS, i as f32 / 32.0)).collect();
    painter.add(egui::Shape::line(arc.clone(), Stroke::new(1.0, white)));
    for (tip, prev) in [(arc[0], arc[1]), (arc[32], arc[31])] {
        let u = (prev - tip).normalized();
        let pp = vec2(-u.y, u.x);
        painter.add(egui::Shape::convex_polygon(vec![tip, tip + u * 9.0 + pp * 3.5, tip + u * 9.0 - pp * 3.5], white, Stroke::NONE));
    }
    if let Some(t) = typed {
        value_field(painter, a.label, t);
    } else {
        let u = a.along();
        sketch_dimension_label(painter, a.label, u, &format_degrees(a.degrees), false);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_outside_diameter_line_reaches_past_its_lock() {
        let ctx = egui::Context::default();
        let mut end = 0.0_f32;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(500.0, 400.0))),
                ..Default::default()
            },
            |ui| {
                let at = egui::pos2(300.0, 200.0);
                super::diameter_dim(ui.painter(), egui::pos2(40.0, 200.0), egui::pos2(240.0, 200.0), at, "Ø 12 mm", None, false, 20.0);
                end = at.x + super::value_size(&ctx, "Ø 12 mm", true).x / 2.0 + 20.0;
            },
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
