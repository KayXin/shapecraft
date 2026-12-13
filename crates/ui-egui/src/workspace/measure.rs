//! Measure, as observed (L24): a card at the foot of the right-hand column listing what the selection measures
//! (each can be pinned), pinned measurements drawn in the view with a leader, and the Point-to-Point Distance and
//! 3-Point Angle modes picking points on the model.

use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::DVec3;
use serde_json::{Value, json};
use shapecraft_doc::Pick;

use super::Workspace;
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens, radius};

/// One measurement: its kind's icon, the value, what it is of, and where its label hangs in the view.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    pub icon: Icon,
    pub value: String,
    pub sub: String,
    pub anchor: DVec3,
}

impl Workspace {
    /// The point modes' placed points can be moved: a press on one (within reach on screen) picks it up, it follows
    /// the pointer over the model (snapping to notable points), and it stays where it's let go (#36). True while it
    /// has the drag, so the view doesn't turn under it.
    pub(super) fn measure_point_drag(&mut self, ui: &Ui, resp: &egui::Response) -> bool {
        if !(self.measuring && matches!(self.tool, super::Tool::Idle) && mode(self) > 0) {
            self.measure_drag = None;
            return false;
        }
        if resp.drag_started()
            && let Some(press) = ui.input(|i| i.pointer.press_origin())
        {
            self.measure_drag = self
                .measure_points
                .iter()
                .enumerate()
                .filter_map(|(i, q)| self.to_screen(*q).map(|s| (i, s.distance(press))))
                .filter(|(_, d)| *d <= MEASURE_GRAB)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i);
        }
        let Some(i) = self.measure_drag else { return false };
        if let Some(c) = self.cursor
            && let Some(at) = self.snap_point(c)
            && let Some(p) = self.measure_points.get_mut(i)
        {
            *p = at;
        }
        if resp.drag_stopped() || !resp.dragged() {
            self.measure_drag = None;
        }
        true
    }
}

/// How near (screen points) a press has to land to pick up a placed measure point.
const MEASURE_GRAB: f32 = 10.0;

/// The current mode: 0 objects, 1 point-to-point, 2 three-point angle.
fn mode(ws: &Workspace) -> usize {
    ws.variant("Measure mode")
}

fn vec3(v: &Value) -> Option<DVec3> {
    let a = v.as_array()?;
    Some(DVec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?))
}

/// A measured number as the Measure card shows it (as observed): up to four decimals with the trailing zeros
/// dropped and the thousands grouped ("1,696.0959 mm²", "514.8 mm²", "90°").
fn number(v: f64) -> String {
    let mut s = format!("{v:.4}");
    while s.contains('.') && (s.ends_with('0') || s.ends_with('.')) {
        s.pop();
    }
    if s == "-0" {
        s = "0".into();
    }
    grouped(&s)
}

/// Thousands grouped in a formatted value's leading number ("1696.5 mm" → "1,696.5 mm").
fn grouped(s: &str) -> String {
    let (sign, rest) = s.strip_prefix('-').map_or(("", s), |r| ("-", r));
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits <= 3 {
        return s.to_string();
    }
    let (int, tail) = rest.split_at(digits);
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (digits - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{sign}{out}{tail}")
}

fn length(mm: f64, units: shapecraft_doc::Units) -> String {
    grouped(&shapecraft_doc::format_length(mm, units))
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// What the selection (or the picked points) measures.
pub fn rows(ws: &mut Workspace) -> Vec<Measured> {
    let units = ws.session.doc.units;
    let k = units.scale();
    let suffix = units.suffix();
    let mut out = Vec::new();
    match mode(ws) {
        1 => {
            if let [a, b] = ws.measure_points[..] {
                out.push(Measured {
                    icon: Icon::MDistance,
                    value: length(a.distance(b), units),
                    sub: "Distance - 2 points".into(),
                    anchor: (a + b) / 2.0,
                });
                deltas(ws, a, b, &mut out);
            }
            return out;
        }
        2 => {
            if let [a, o, b] = ws.measure_points[..] {
                let (u, v) = ((a - o).normalize_or_zero(), (b - o).normalize_or_zero());
                let deg = u.dot(v).clamp(-1.0, 1.0).acos().to_degrees();
                out.push(Measured { icon: Icon::MAngle, value: format!("{}°", number(deg)), sub: "Angle - 3 points".into(), anchor: o });
            }
            return out;
        }
        _ => {}
    }
    let key = (ws.session.selection.clone(), ws.session.revision);
    let fresh = ws.measure_cache.as_ref().is_some_and(|(sel, h, _)| *sel == key.0 && *h == key.1);
    if !fresh {
        let result = ws.session.execute("measure", &json!({})).map(|o| o.value).map_err(|e| e.to_string());
        ws.measure_cache = Some((key.0, key.1, result));
    }
    let Some((_, _, Ok(value))) = ws.measure_cache.clone() else { return out };
    let items = value["items"].as_array().cloned().unwrap_or_default();
    // Faces and edges add up; bodies each give their surface area and volume.
    let (mut area, mut faces, mut length_mm, mut edges) = (0.0, 0usize, 0.0, 0usize);
    let (mut face_at, mut edge_at) = (None, None);
    let mut diameter: Vec<f64> = Vec::new();
    for item in &items {
        let center = vec3(&item["center"]).unwrap_or(DVec3::ZERO);
        let pick: Option<Pick> = serde_json::from_value(item["pick"].clone()).ok();
        match pick {
            Some(Pick::Body { body }) => {
                let name = ws.session.doc.item_name(body).unwrap_or("Body").to_string();
                if let Some(a) = item["area_mm2"].as_f64() {
                    out.push(Measured {
                        icon: Icon::MArea,
                        value: format!("{} {suffix}²", number(a / (k * k))),
                        sub: format!("Surface Area - {name}"),
                        anchor: center,
                    });
                }
                if let Some(v) = item["volume_mm3"].as_f64() {
                    // Measured from the triangles (exact would take minutes): shown as about that much.
                    let about = if item["approximate"].as_bool() == Some(true) { "≈ " } else { "" };
                    out.push(Measured {
                        icon: Icon::MVolume,
                        value: format!("{about}{} {suffix}³", number(v / (k * k * k))),
                        sub: format!("Volume - {name}"),
                        anchor: center,
                    });
                }
            }
            Some(Pick::Face { .. }) => {
                area += item["area_mm2"].as_f64().unwrap_or(0.0);
                faces += 1;
                face_at.get_or_insert(center);
            }
            Some(Pick::Edge { .. } | Pick::SketchEntity { .. }) => {
                length_mm += item["length_mm"].as_f64().unwrap_or(0.0);
                edges += 1;
                edge_at.get_or_insert(center);
                if let Some(d) = item["diameter_mm"].as_f64() {
                    diameter.push(d);
                }
            }
            _ => {}
        }
    }
    // Ours: where picked bodies overlap.
    if let Some(clashes) = value["interference"].as_array() {
        if clashes.is_empty() {
            let at = items.first().and_then(|i| vec3(&i["center"])).unwrap_or(DVec3::ZERO);
            out.push(Measured { icon: Icon::MVolume, value: "None".into(), sub: "Interference".into(), anchor: at });
        }
        for c in clashes {
            let name =
                |k: &str| c[k].as_u64().and_then(|i| ws.session.doc.item_name(shapecraft_doc::ItemId(i))).unwrap_or("Body").to_string();
            out.push(Measured {
                icon: Icon::MVolume,
                value: format!("{} {suffix}³", number(c["volume_mm3"].as_f64().unwrap_or(0.0) / (k * k * k))),
                sub: format!("Interference - {} / {}", name("a"), name("b")),
                anchor: vec3(&c["center"]).unwrap_or(DVec3::ZERO),
            });
        }
    }
    // What the picks are called after each value ("Angle - 2 faces"); a mix of kinds is "items".
    let picked = match (faces, edges) {
        (n, 0) if n > 0 => plural(n, "face"),
        (0, n) if n > 0 => plural(n, "edge"),
        _ => plural(items.len(), "item"),
    };
    let span = |key: &str| {
        let d = value[key].as_object()?;
        Some((d.get("mm").and_then(Value::as_f64)?, d.get("from").and_then(vec3)?, d.get("to").and_then(vec3)?))
    };
    // As observed (Object Measurements, two faces): Angle, Min distance, Max distance, Sum Surface Area; two parallel
    // faces give Parallel distance in place of the angle and the minimum.
    let parallel = span("parallel_distance");
    if parallel.is_none()
        && let Some(deg) = value["angle_deg"].as_f64()
    {
        let at = face_at.or(edge_at).unwrap_or(DVec3::ZERO);
        out.push(Measured { icon: Icon::MAngle, value: format!("{}°", number(deg)), sub: format!("Angle - {picked}"), anchor: at });
    }
    if let Some((mm, a, b)) = parallel {
        out.push(Measured {
            icon: Icon::MDistance,
            value: length(mm, units),
            sub: format!("Parallel distance - {picked}"),
            anchor: (a + b) / 2.0,
        });
        deltas(ws, a, b, &mut out);
    } else if let Some((mm, a, b)) = span("distance") {
        out.push(Measured {
            icon: Icon::MDistance,
            value: length(mm, units),
            sub: format!("Min distance - {picked}"),
            anchor: (a + b) / 2.0,
        });
        deltas(ws, a, b, &mut out);
    }
    if let Some((mm, a, b)) = span("central_distance") {
        out.push(Measured {
            icon: Icon::MDistance,
            value: length(mm, units),
            sub: format!("Central distance - {picked}"),
            anchor: (a + b) / 2.0,
        });
    }
    if let Some((mm, a, b)) = span("max_distance") {
        out.push(Measured {
            icon: Icon::MDistance,
            value: length(mm, units),
            sub: format!("Max distance - {picked}"),
            anchor: (a + b) / 2.0,
        });
    }
    if let Some(at) = face_at {
        let sum = if faces > 1 { "Sum Surface Area" } else { "Surface Area" };
        out.push(Measured {
            icon: Icon::MArea,
            value: format!("{} {suffix}²", number(area / (k * k))),
            sub: format!("{sum} - {}", plural(faces, "face")),
            anchor: at,
        });
    }
    if let Some(at) = edge_at {
        let sum = if edges > 1 { "Sum Length" } else { "Length" };
        out.push(Measured {
            icon: Icon::MLength,
            value: length(length_mm, units),
            sub: format!("{sum} - {}", plural(edges, "edge")),
            anchor: at,
        });
    }
    if let ([d], Some(at)) = (diameter.as_slice(), edge_at) {
        out.push(Measured { icon: Icon::MDiameter, value: length(*d, units), sub: format!("Diameter - {picked}"), anchor: at });
    }
    if let Some(deg) = value["arc_angle_deg"].as_f64() {
        let at = edge_at.unwrap_or(DVec3::ZERO);
        out.push(Measured { icon: Icon::MAngle, value: format!("{}°", number(deg)), sub: "Central Angle".into(), anchor: at });
    }
    out
}

/// The selection's measurement, as the Measure card has it (cached for the selection and the model), for the quick
/// measurements under the view: only for a couple of faces, edges or points, which measure in an instant.
pub(super) fn quick_value(ws: &mut Workspace) -> Option<Value> {
    let sel = &ws.session.selection;
    let light = !sel.is_empty() && sel.len() <= 2 && sel.iter().all(|p| matches!(p, Pick::Face { .. } | Pick::Edge { .. }));
    if !light {
        return None;
    }
    let key = (ws.session.selection.clone(), ws.session.revision);
    let fresh = ws.measure_cache.as_ref().is_some_and(|(sel, h, _)| *sel == key.0 && *h == key.1);
    if !fresh {
        let result = ws.session.execute("measure", &json!({})).map(|o| o.value).map_err(|e| e.to_string());
        ws.measure_cache = Some((key.0, key.1, result));
    }
    match &ws.measure_cache {
        Some((_, _, Ok(v))) => Some(v.clone()),
        _ => None,
    }
}

/// Include X, Y, Z Deltas: the gap along each axis too.
fn deltas(ws: &Workspace, a: DVec3, b: DVec3, out: &mut Vec<Measured>) {
    if !ws.measure_deltas {
        return;
    }
    let units = ws.session.doc.units;
    let d = b - a;
    for (axis, v) in [("X", d.x), ("Y", d.y), ("Z", d.z)] {
        out.push(Measured { icon: Icon::MDistance, value: length(v.abs(), units), sub: format!("{axis} Delta"), anchor: (a + b) / 2.0 });
    }
}

/// The Measure card at the foot of the right-hand column.
pub fn card(ws: &mut Workspace, ui: &mut Ui) {
    let view = ws.view_rect;
    let h = (view.height() - 120.0).clamp(240.0, 540.0);
    let r = Rect::from_min_max(pos2(view.right() - 8.0 - 300.0, view.bottom() - 8.0 - h), pos2(view.right() - 8.0, view.bottom() - 8.0));
    let _ = super::panels::panel(ui, r, ws.glass());
    let p = ui.painter().clone();
    // Close (x) at the top left.
    let close = pos2(r.left() + 14.0, r.top() + 13.0);
    let close_resp = ui.interact(Rect::from_center_size(close, vec2(16.0, 16.0)), ui.scope_id().with("measure-close"), Sense::click());
    p.circle_filled(close, 6.0, if close_resp.hovered() { Tokens::text() } else { Tokens::text_dim() });
    for d in [vec2(2.3, 2.3), vec2(2.3, -2.3)] {
        p.line_segment([close - d, close + d], Stroke::new(1.3, Tokens::panel()));
    }
    if close_resp.clicked() {
        ws.measuring = false;
    }
    p.text(
        pos2(r.left() + 16.0, r.top() + 46.0),
        Align2::LEFT_CENTER,
        crate::i18n::tr("Measure"),
        theme::strong(13.0),
        Tokens::text_strong(),
    );
    let line = |y: f32| p.line_segment([pos2(r.left() + 1.0, y), pos2(r.right() - 1.0, y)], Stroke::new(1.0, theme::c(0x3e3d3e)));
    line(r.top() + 64.5);
    p.text(
        pos2(r.left() + 16.0, r.top() + 95.0),
        Align2::LEFT_CENTER,
        crate::i18n::tr("Pin to Always Show"),
        theme::body(10.5),
        Tokens::text_faint(),
    );
    p.text(
        pos2(r.left() + 16.0, r.top() + 126.0),
        Align2::LEFT_CENTER,
        crate::i18n::tr("Include X, Y, Z Deltas"),
        theme::body(13.0),
        Tokens::text(),
    );
    let track = Rect::from_center_size(pos2(r.right() - 34.0, r.top() + 126.0), vec2(38.0, 22.0));
    if ui.interact(track, ui.scope_id().with("measure-deltas"), Sense::click()).clicked() {
        ws.measure_deltas = !ws.measure_deltas;
    }
    p.rect_filled(track, radius(11), if ws.measure_deltas { Tokens::accent() } else { theme::c(0x5a5a5e) });
    p.circle_filled(
        pos2(if ws.measure_deltas { track.right() - 11.0 } else { track.left() + 11.0 }, track.center().y),
        9.0,
        theme::c(0xd8d8da),
    );
    let found = rows(ws);
    let mut y = r.top() + 160.0;
    let unpinned: Vec<Measured> = found.iter().filter(|m| !ws.pinned.contains(m)).cloned().collect();
    if found.is_empty() {
        let hint = match mode(ws) {
            1 => "Pick two points on the model.",
            2 => "Pick three points: an end, the corner, the other end.",
            _ => "Select any item to measure.",
        };
        p.text(pos2(r.left() + 16.0, y), Align2::LEFT_CENTER, crate::i18n::tr_s(hint), theme::body(11.5), Tokens::text_dim());
        y += 30.0;
    } else if unpinned.is_empty() {
        let g = p.layout(
            crate::i18n::tr_s("Measurements for the selection are already pinned."),
            theme::body(12.5),
            Tokens::text_dim(),
            r.width() - 40.0,
        );
        let gh = g.size().y;
        p.galley(pos2(r.left() + 16.0, y - 8.0), g, Tokens::text_dim());
        y += gh + 14.0;
    }
    // Where the pin and bin buttons are this frame (tests click them).
    let mut pins = Vec::new();
    for (i, m) in unpinned.iter().enumerate() {
        measured_row(&p, r, y, m);
        let pin = Rect::from_center_size(pos2(r.right() - 26.0, y), vec2(26.0, 26.0));
        pins.push(pin);
        let resp = ui.interact(pin, ui.scope_id().with(("measure-pin", i)), Sense::click());
        icons::paint(&p, pin.shrink(3.0), Icon::Pin, if resp.hovered() { Tokens::text_strong() } else { Tokens::text_dim() });
        if resp.clicked() {
            ws.pinned.push(m.clone());
        }
        y += 46.0;
    }
    line(y + 2.5);
    p.text(pos2(r.left() + 16.0, y + 34.0), Align2::LEFT_CENTER, crate::i18n::tr("Pinned"), theme::body(10.5), Tokens::text_faint());
    y += 66.0;
    if ws.pinned.is_empty() {
        let g = p.layout(
            crate::i18n::tr_s("Pin measurements to have them always visible."),
            theme::body(12.5),
            Tokens::text_dim(),
            r.width() - 80.0,
        );
        p.galley(pos2(r.left() + 16.0, y - 8.0), g, Tokens::text_dim());
    }
    let mut remove = None;
    let mut bins = Vec::new();
    for (i, m) in ws.pinned.iter().enumerate() {
        if y > r.bottom() - 20.0 {
            break;
        }
        let row = Rect::from_min_max(pos2(r.left() + 8.0, y - 22.0), pos2(r.right() - 8.0, y + 22.0));
        // The bin is always there to click, and shows while the pointer is anywhere on the row: asking the row's
        // own hover lost it as soon as the pointer reached the bin on top of it, so its click never landed (#82).
        let bin = Rect::from_center_size(pos2(r.right() - 26.0, y), vec2(22.0, 22.0));
        let bin_resp = ui.interact(bin, ui.scope_id().with(("measure-unpin", i)), Sense::click());
        bins.push(bin);
        if ui.rect_contains_pointer(row) {
            p.rect_filled(row, radius(6), theme::c(0x343336));
            icons::paint(&p, bin.shrink(3.0), Icon::Delete, if bin_resp.hovered() { Tokens::text_strong() } else { Tokens::text_dim() });
        }
        if bin_resp.clicked() {
            remove = Some(i);
        }
        measured_row(&p, r, y, m);
        y += 46.0;
    }
    if let Some(i) = remove {
        ws.pinned.remove(i);
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(egui::Id::NULL.with("measure-pins"), pins);
        d.insert_temp(egui::Id::NULL.with("measure-bins"), bins);
    });
}

fn measured_row(p: &egui::Painter, r: Rect, y: f32, m: &Measured) {
    icons::paint(p, Rect::from_center_size(pos2(r.left() + 22.0, y), vec2(18.0, 18.0)), m.icon, Tokens::text_dim());
    p.text(pos2(r.left() + 40.0, y - 7.0), Align2::LEFT_CENTER, &m.value, theme::body(13.5), Tokens::text_strong());
    p.text(pos2(r.left() + 40.0, y + 9.0), Align2::LEFT_CENTER, &m.sub, theme::body(10.5), Tokens::text_dim());
}

/// Pinned measurements in the view: a dot on the model, a leader, the value in a dark box (as observed). Then the points
/// being measured, which show whether or not the pinned ones do.
pub fn pinned_labels(ws: &Workspace, ui: &Ui) {
    let p = ui.painter_at(ws.view_rect);
    for m in ws.pinned.iter().filter(|_| ws.settings.show_pinned) {
        let Some(at) = ws.to_screen(m.anchor) else { continue };
        label(&p, at, m);
    }
    // The points picked in the point modes, joined.
    let pts: Vec<Pos2> = ws.measure_points.iter().filter_map(|q| ws.to_screen(*q)).collect();
    if ws.measuring && !pts.is_empty() {
        let col = Color32::WHITE;
        for w in pts.windows(2) {
            p.add(egui::Shape::dashed_line(&[w[0], w[1]], Stroke::new(1.3, col), 6.0, 4.0));
        }
        for q in &pts {
            p.circle_filled(*q, 4.0, Tokens::accent());
            p.circle_stroke(*q, 4.0, Stroke::new(1.5, Color32::WHITE));
        }
    }
}

pub(super) fn label(p: &egui::Painter, at: Pos2, m: &Measured) {
    let tip = at + vec2(45.0, -40.0);
    p.line_segment([at, tip], Stroke::new(1.2, Color32::WHITE));
    p.circle_filled(at, 3.0, Color32::WHITE);
    let g = p.layout_no_wrap(m.value.clone(), theme::mono(11.0), Color32::WHITE);
    let r = Rect::from_min_size(tip - vec2(0.0, 10.0), vec2(g.size().x + 26.0, 20.0));
    p.rect_filled(r, radius(3), theme::c(0x1c1c1e));
    p.rect_stroke(r, radius(3), Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
    icons::paint(p, Rect::from_center_size(pos2(r.left() + 10.0, r.center().y), vec2(11.0, 11.0)), m.icon, Color32::WHITE);
    p.galley(pos2(r.left() + 19.0, r.center().y - g.size().y / 2.0), g, Color32::WHITE);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod point_tests {
    use super::*;
    use std::sync::Arc;

    fn frame(ctx: &egui::Context, ws: &mut Workspace, events: Vec<egui::Event>) -> Vec<egui::epaint::ClippedShape> {
        let input =
            egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
        out.shapes
    }

    fn button(at: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    /// Point-to-Point: a click a few pixels off a circle's center takes the center exactly (#33), and a placed point
    /// dragged onto a corner moves there (#36).
    #[test]
    fn points_snap_and_can_be_moved() {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "M");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.session.execute("circle", &json!({"center": [0, 0], "radius": 10})).unwrap();
        let k = ws.session.active_sketch.unwrap().0;
        ws.session.execute("extrude", &json!({"sketch": k, "region": 0, "distance": 8})).unwrap();
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.session.execute("rectangle", &json!({"corner": [30, 0], "opposite": [40, 10]})).unwrap();
        let k = ws.session.active_sketch.unwrap().0;
        ws.session.execute("extrude", &json!({"sketch": k, "region": 0, "distance": 5})).unwrap();
        ws.session.selection.clear();
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.ui_action(super::super::toolbar::UiAction::Measure);
        ws.variants.insert("Measure mode".into(), 1);
        ws.camera = shapecraft_render::Camera::standard(shapecraft_render::StandardView::Top, DVec3::new(20.0, 5.0, 0.0), 120.0);
        for _ in 0..3 {
            frame(&ctx, &mut ws, Vec::new());
        }
        let top = DVec3::new(0.0, 0.0, 8.0);
        let near = ws.to_screen(top).unwrap() + vec2(4.0, 3.0);
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(near)]);
        frame(&ctx, &mut ws, vec![button(near, true)]);
        frame(&ctx, &mut ws, vec![button(near, false)]);
        assert_eq!(ws.measure_points.len(), 1, "one point placed");
        assert!(ws.measure_points[0].distance(top) < 0.05, "snapped to the center: {:?}", ws.measure_points[0]);
        // Drag it onto the box's corner.
        let corner = DVec3::new(40.0, 10.0, 5.0);
        let from = ws.to_screen(ws.measure_points[0]).unwrap();
        let to = ws.to_screen(corner).unwrap() + vec2(2.0, -2.0);
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(from), button(from, true)]);
        for k in 1..=8 {
            let at = from + (to - from) * (k as f32 / 8.0);
            frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(at)]);
        }
        frame(&ctx, &mut ws, vec![button(to, false)]);
        frame(&ctx, &mut ws, Vec::new());
        assert_eq!(ws.measure_points.len(), 1, "moved, not a new point");
        assert!(ws.measure_points[0].distance(corner) < 0.05, "moved onto the corner: {:?}", ws.measure_points[0]);
    }

    /// Show Pinned Measurements, off for every project since it's remembered, hides the pinned ones only: the points
    /// being measured still show.
    #[test]
    fn picked_points_show_with_pinned_measurements_off() {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "M");
        let mut ws = Workspace::new(session, crate::settings::Settings { show_pinned: false, ..Default::default() });
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.ui_action(super::super::toolbar::UiAction::Measure);
        ws.variants.insert("Measure mode".into(), 1);
        ws.measure_points = vec![DVec3::new(5.0, 0.0, 0.0)];
        let shapes = frame(&ctx, &mut ws, Vec::new());
        let at = ws.to_screen(ws.measure_points[0]).unwrap();
        let dot = |s: &egui::Shape| matches!(s, egui::Shape::Circle(c) if c.center.distance(at) < 0.5 && c.fill == Tokens::accent());
        assert!(shapes.iter().any(|s| dot(&s.shape)), "the picked point is marked");
    }

    /// A pinned measurement comes off again with its bin (#82): the bin stays under the pointer once it's there.
    #[test]
    fn a_pinned_value_comes_off_with_its_bin() {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "M");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.session.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
        let k = ws.session.active_sketch.unwrap().0;
        let out = ws.session.execute("extrude", &json!({"sketch": k, "region": 0, "distance": 5})).unwrap();
        let body = out.value["body"].as_u64().unwrap();
        ws.session.execute("select", &json!({"picks": [{"kind": "body", "body": body}]})).unwrap();
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.ui_action(super::super::toolbar::UiAction::Measure);
        for _ in 0..3 {
            frame(&ctx, &mut ws, Vec::new());
        }
        let rects = |ctx: &egui::Context, key: &str| ctx.data(|d| d.get_temp::<Vec<Rect>>(egui::Id::NULL.with(key))).unwrap_or_default();
        let pin = rects(&ctx, "measure-pins").first().copied().expect("a value to pin").center();
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(pin)]);
        frame(&ctx, &mut ws, vec![button(pin, true)]);
        frame(&ctx, &mut ws, vec![button(pin, false)]);
        frame(&ctx, &mut ws, Vec::new());
        assert_eq!(ws.pinned.len(), 1, "pinned");
        let bin = rects(&ctx, "measure-bins").first().copied().expect("the pinned row's bin").center();
        // Onto the row first, then onto the bin, as a hand moves.
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(bin - vec2(120.0, 0.0))]);
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(bin)]);
        frame(&ctx, &mut ws, Vec::new());
        frame(&ctx, &mut ws, vec![button(bin, true)]);
        frame(&ctx, &mut ws, vec![button(bin, false)]);
        frame(&ctx, &mut ws, Vec::new());
        assert!(ws.pinned.is_empty(), "the bin took it off");
    }
}
