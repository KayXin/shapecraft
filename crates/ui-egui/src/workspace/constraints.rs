//! Sketch constraints in the UI: which constraint chips apply to the selection, their ⇧ shortcuts, and the small
//! badges drawn at constrained elements (click one to select it, Delete removes it).

use std::collections::HashMap;

use egui::{Color32, Pos2, Rect, Shape, Stroke, pos2, vec2};
use glam::DVec2;
use serde_json::json;
use shapecraft_doc::constraints::{self, Constraint, Element};
use shapecraft_doc::{EdgeShape, ItemId, Pick, SketchEntity};

use super::Workspace;
use crate::theme::{self, Tokens, radius};

/// The buttons under a picked point (link, padlock): their size, how far below the point their centers sit, and how
/// far to either side each of a pair sits, so the two almost touch.
pub(super) const POINT_BUTTON: f32 = 18.0;
pub(super) const POINT_BUTTON_BELOW: f32 = 42.0;
pub(super) const POINT_BUTTON_PAIR: f32 = 9.5;

/// The column's constraint chips: label, shortcut, and the `constrain` kind (or another command).
pub const CHIPS: [(&str, &str, &str); 12] = [
    ("Parallel", "⇧A", "parallel"),
    ("Perpendicular", "⇧P", "perpendicular"),
    ("Tangent", "⇧T", "tangent"),
    ("Coincident", "⇧N", "coincident"),
    ("Midpoint", "⇧M", "midpoint"),
    ("Concentric", "⇧C", "concentric"),
    ("Horizontal/Vertical", "⇧V", "horizontal_vertical"),
    ("Equal", "⇧E", "equal"),
    ("Symmetry", "⇧S", "symmetry"),
    ("Disconnect", "", "disconnect"),
    ("Lock", "⇧L", "lock"),
    ("Make Construction", "", "make_construction"),
];

impl Workspace {
    /// The selected elements of the active sketch, in selection order.
    fn picked_elements(&self) -> Vec<(u32, SketchEntity)> {
        let Some(sk) = self.session.active_sketch() else { return Vec::new() };
        self.session
            .selection
            .iter()
            .filter_map(|p| match *p {
                Pick::SketchEntity { sketch, entity } if sketch == sk.id => sk.entities.get(entity as usize).map(|e| (entity, e.clone())),
                _ => None,
            })
            .collect()
    }

    /// How many points of the active sketch are picked.
    fn picked_sketch_points(&self) -> usize {
        let Some(id) = self.session.active_sketch else { return 0 };
        self.session
            .selection
            .iter()
            .filter(|p| {
                matches!(p, Pick::SketchPoint { sketch, .. } | Pick::SketchOrigin { sketch } | Pick::SketchCenter { sketch, .. } if *sketch == id)
            })
            .count()
    }

    /// The picked curves and points of the active sketch that Lock and Unlock act on.
    pub(super) fn picked_lock_items(&self) -> (Vec<u32>, Vec<Element>) {
        let curves = self.picked_elements().into_iter().map(|(e, _)| e).collect();
        let Some(sk) = self.session.active_sketch() else { return (Vec::new(), Vec::new()) };
        // The origin is fixed already, so it is never locked.
        let points =
            self.session.selection.iter().filter_map(|p| p.point_element(sk)).filter(|el| !matches!(el, Element::Origin { .. })).collect();
        (curves, points)
    }

    /// Something is picked and every picked curve and point is locked (Lock then reads Unlock).
    pub(super) fn picked_all_locked(&self) -> bool {
        let (curves, points) = self.picked_lock_items();
        let Some(sk) = self.session.active_sketch() else { return false };
        (!curves.is_empty() || !points.is_empty())
            && curves.iter().all(|e| sk.constraints.contains(&Constraint::Lock { entity: *e }))
            && points.iter().all(|el| constraints::locked_at(&sk.entities, &sk.constraints, *el).is_some())
    }

    fn point_is_held(&self, pick: &Pick) -> bool {
        let Pick::SketchPoint { sketch, entity, index } = *pick else { return false };
        self.session
            .active_sketch()
            .filter(|sk| sk.id == sketch)
            .is_some_and(|sk| !constraints::holds_at(&sk.entities, &sk.constraints, entity, index).is_empty())
    }

    /// The link button under the picked point, when a constraint holds it.
    pub(super) fn link_button(&self) -> Option<(Rect, ItemId, u32, u32)> {
        if !matches!(self.tool, super::tools::Tool::Idle) || self.dragging_handle() || self.sketch_drag.is_some() || self.area.is_some() {
            return None;
        }
        let [pick @ Pick::SketchPoint { sketch, entity, index }] = self.session.selection.as_slice() else { return None };
        if !self.point_is_held(pick) {
            return None;
        }
        let sk = self.session.active_sketch()?;
        let point = constraints::point_of(&sk.entities, Element::Point { entity: *entity, index: *index })?;
        let at = self.to_screen(sk.plane.to_world(point))?;
        // Beside the padlock, which is shown for every point.
        Some((point_button(at + vec2(-POINT_BUTTON_PAIR, POINT_BUTTON_BELOW)), *sketch, *entity, *index))
    }

    /// The padlock button under the one picked point or rectangle center: its rect, the sketch, the point, and
    /// whether the point is locked. Shown under the same conditions as the link button.
    pub(super) fn lock_button(&self) -> Option<(Rect, ItemId, Element, bool)> {
        if !matches!(self.tool, super::tools::Tool::Idle) || self.dragging_handle() || self.sketch_drag.is_some() || self.area.is_some() {
            return None;
        }
        let [pick @ (Pick::SketchPoint { sketch, .. } | Pick::SketchCenter { sketch, .. })] = self.session.selection.as_slice() else {
            return None;
        };
        let sk = self.session.active_sketch()?;
        let el = pick.point_element(sk)?;
        let at = self.to_screen(sk.plane.to_world(constraints::point_of(&sk.entities, el)?))?;
        let dx = if self.link_button().is_some() { POINT_BUTTON_PAIR } else { 0.0 };
        let locked = constraints::locked_at(&sk.entities, &sk.constraints, el).is_some();
        Some((point_button(at + vec2(dx, POINT_BUTTON_BELOW)), *sketch, el, locked))
    }

    /// Whether a chip applies to what's selected (the reference greys the rest out).
    pub(super) fn constraint_applies(&self, kind: &str) -> bool {
        let picked = self.picked_elements();
        let n = picked.len();
        let seg = |e: &SketchEntity| !constraints::segments(e).is_empty();
        let curve = |e: &SketchEntity| matches!(e, SketchEntity::Circle { .. } | SketchEntity::Arc { .. });
        // A body edge on the sketch's plane holds still while one element of the sketch meets it.
        if let Some(Element::BodyEdge { shape, .. }) = self.picked_body_edge() {
            let round = matches!(shape, EdgeShape::Circle(_) | EdgeShape::Arc(_));
            let one = picked.first().map(|(_, e)| e).filter(|_| n == 1);
            let is_line = one.is_some_and(|e| matches!(e, SketchEntity::Line { .. }));
            let is_curve = one.is_some_and(curve);
            return match kind {
                "concentric" => is_curve && round,
                "tangent" => is_curve || (is_line && round),
                "equal" => (is_curve && round) || (is_line && !round),
                "parallel" | "perpendicular" => is_line && !round,
                "coincident" => n == 0 && self.picked_sketch_points() == 1,
                _ => false,
            };
        }
        match kind {
            "disconnect" => n >= 1 || self.session.selection.iter().any(|p| self.point_is_held(p)),
            "lock" => {
                let (curves, points) = self.picked_lock_items();
                !curves.is_empty() || !points.is_empty()
            }
            "make_construction" => n >= 1,
            "horizontal_vertical" => {
                (n >= 1 && picked.iter().all(|(_, e)| matches!(e, SketchEntity::Line { .. })))
                    || (n == 0 && self.picked_sketch_points() == 2)
            }
            "parallel" | "perpendicular" => n == 2 && picked.iter().all(|(_, e)| seg(e)),
            "equal" => n == 2 && (picked.iter().all(|(_, e)| seg(e)) || picked.iter().all(|(_, e)| curve(e))),
            "concentric" => n == 2 && picked.iter().all(|(_, e)| curve(e)),
            "tangent" => n == 2 && picked.iter().any(|(_, e)| curve(e)) && picked.iter().all(|(_, e)| curve(e) || seg(e)),
            // Points count too: two points, or a point and a line or curve.
            "coincident" => {
                let pts = self.picked_sketch_points();
                n == 2 && pts == 0
                    || n == 0 && pts == 2
                    || pts == 1 && n == 1 && (curve(&picked[0].1) || matches!(picked[0].1, SketchEntity::Line { .. }))
            }
            "midpoint" => {
                let pts = self.picked_sketch_points();
                n == 2 && pts == 0 && seg(&picked[1].1) || pts == 1 && n == 1 && matches!(picked[0].1, SketchEntity::Line { .. })
            }
            "symmetry" => n == 3 && matches!(picked[2].1, SketchEntity::Line { .. }),
            _ => false,
        }
    }

    /// Runs a chip (or its shortcut). Horizontal/Vertical applies to each selected line.
    pub(super) fn apply_constraint(&mut self, kind: &str) {
        if !self.constraint_applies(kind) {
            self.toast("Select the sketch elements to constrain first");
            return;
        }
        match kind {
            "disconnect" => {
                let _ = self.run("disconnect", json!({}));
            }
            "make_construction" => {
                let _ = self.run("make_construction", json!({}));
            }
            "lock" => {
                let (entities, elements) = self.picked_lock_items();
                let command = if self.picked_all_locked() { "unlock" } else { "constrain" };
                let params = if command == "unlock" {
                    json!({ "entities": entities, "elements": elements })
                } else {
                    json!({ "kind": "lock", "entities": entities, "elements": elements })
                };
                let _ = self.run(command, params);
            }
            // Two points: they line up.
            "horizontal_vertical" if self.picked_elements().is_empty() => {
                let _ = self.run("constrain", json!({ "kind": kind }));
            }
            // With a body edge picked, the command reads the picks itself: the edge isn't a sketch element.
            _ if self.picked_body_edge().is_some() => {
                let _ = self.run("constrain", json!({ "kind": kind }));
            }
            "coincident" | "midpoint" if self.picked_sketch_points() > 0 => {
                let _ = self.run("constrain", json!({ "kind": kind }));
            }
            "horizontal_vertical" => {
                for (e, _) in self.picked_elements() {
                    let _ = self.run("constrain", json!({ "kind": kind, "entities": [e] }));
                }
            }
            _ => {
                // Constraint Settings ▸ Anchored Sketch Entity: the anchor goes first (a symmetry's axis stays last).
                let mut order: Vec<u32> = self.picked_elements().into_iter().map(|(e, _)| e).collect();
                if self.settings.anchor_last {
                    let n = if kind == "symmetry" { order.len().saturating_sub(1) } else { order.len() };
                    order[..n].reverse();
                }
                let _ = self.run("constrain", json!({ "kind": kind, "entities": order }));
            }
        }
    }

    /// Where each constraint's badge sits on screen: (rect, sketch, index, constraint).
    pub(super) fn constraint_badges(&self) -> Vec<(Rect, ItemId, usize, Constraint)> {
        let Some(sk) = self.session.active_sketch() else { return Vec::new() };
        let to_screen = |p: DVec2| self.to_screen(sk.plane.to_world(p));
        let mut used: HashMap<(i32, i32), u32> = HashMap::new();
        let mut out = Vec::new();
        // Body edge marks show as soon as a point links. Other marks follow Always Show Constraints.
        let picked: Vec<u32> = self.picked_elements().into_iter().map(|(e, _)| e).collect();
        let all = self.settings.always_show_constraints;
        // A drawn rectangle's corner joins and right angles make it what it is and show no badges, for as long as
        // its four lines still close up.
        let rectangles: Vec<[u32; 4]> =
            sk.starts.iter().filter_map(|start| shapecraft_doc::rectangle_loop(&sk.entities, start.entity())).collect();
        let own = |c: &Constraint| {
            matches!(c, Constraint::Perpendicular { .. } | Constraint::Coincident { a: Element::Point { .. }, b: Element::Point { .. } })
                && rectangles.iter().any(|lines| c.elements().iter().all(|el| lines.contains(&el.entity())))
        };
        // Driving dimensions show as dimensions, not badges. A locked point shows by its green, and its padlock unlocks it.
        for (i, c) in sk.constraints.iter().enumerate().filter(|(_, c)| {
            !own(c)
                && !matches!(
                    c,
                    Constraint::Distance { .. }
                        | Constraint::Radius { .. }
                        | Constraint::Angle { .. }
                        | Constraint::PointDistance { .. }
                        | Constraint::LockPoint { .. }
                        | Constraint::Coincident { b: Element::BodyCorner { .. }, .. }
                )
        }) {
            if !all
                && !c.on_body()
                && self.selected_constraint != Some((sk.id, i))
                && !c.elements().iter().any(|el| picked.contains(&el.entity()))
            {
                continue;
            }
            // The badge goes by the element that moved to meet the constraint (the last one; the origin never moves), a
            // coincident one by its point.
            // An offset has one by a curve and one by its copy.
            let mut els = c.elements();
            if !matches!(c, Constraint::Coincident { .. }) {
                els.reverse();
            }
            let count = if matches!(c, Constraint::Offset { .. }) { 2 } else { 1 };
            for el in els.into_iter().filter(|el| !el.is_fixed()).take(count) {
                let Some(e) = sk.entities.get(el.entity() as usize) else { continue };
                let anchor = match el {
                    Element::Point { index, .. } => constraints::points(e).get(index as usize).copied(),
                    Element::Segment { index, .. } => constraints::segments(e).get(index as usize).map(|s| (s.0 + s.1) / 2.0),
                    Element::Curve { .. } => constraints::curve(e).map(|(c, r)| c + DVec2::new(0.0, r)),
                    Element::Origin { .. } | Element::BodyEdge { .. } | Element::BodyCorner { .. } => None,
                    Element::Center { .. } => constraints::point_of(&sk.entities, el),
                };
                let Some(at) = anchor.and_then(to_screen) else { continue };
                let key = ((at.x / 12.0) as i32, (at.y / 12.0) as i32);
                let slot = used.entry(key).or_insert(0);
                let r = Rect::from_center_size(at + vec2(12.0 + *slot as f32 * 19.0, 16.0), vec2(17.0, 17.0));
                *slot += 1;
                out.push((r, sk.id, i, c.clone()));
            }
        }
        out
    }

    /// Whether an offset's badge was clicked and is still selected.
    pub(super) fn offset_selected(&self) -> bool {
        self.selected_constraint.is_some_and(|(sketch, i)| {
            let sk = self.session.active_sketch().filter(|sk| sk.id == sketch);
            matches!(sk.and_then(|sk| sk.constraints.get(i)), Some(Constraint::Offset { .. }))
        })
    }

    pub(super) fn paint_constraint_badges(&self, painter: &egui::Painter, hover: Option<Pos2>) {
        for (r, sketch, i, c) in self.constraint_badges() {
            let selected = self.selected_constraint == Some((sketch, i));
            let hot = hover.is_some_and(|h| r.contains(h));
            let fill = if selected && matches!(c, Constraint::Offset { .. }) {
                // As picked curves are.
                theme::c(0xfaa84b)
            } else if selected {
                Tokens::accent()
            } else if hot {
                theme::c(0x4a4a4e)
            } else {
                theme::c(0x2c2c2f)
            };
            painter.rect_filled(r, radius(4), fill);
            painter.rect_stroke(r, radius(4), Stroke::new(1.0, theme::c(0x5a5a5e)), egui::StrokeKind::Inside);
            glyph(painter, r.shrink(4.0), &c);
        }
        if let Some((r, ..)) = self.link_button()
            && !painter.ctx().input(|i| i.pointer.any_down() && i.pointer.is_decidedly_dragging())
        {
            let fill = if hover.is_some_and(|p| r.contains(p)) { theme::c(0x4a4a4e) } else { theme::c(0x2c2c2f) };
            painter.rect_filled(r, radius(4), fill);
            crate::icons::paint(painter, r.shrink(2.0), crate::icons::Icon::Disconnect, Color32::WHITE);
        }
        if let Some((r, _, _, locked)) = self.lock_button()
            && !painter.ctx().input(|i| i.pointer.any_down() && i.pointer.is_decidedly_dragging())
        {
            let hot = hover.is_some_and(|p| r.contains(p));
            // Under the pointer the padlock darkens, almost to the canvas (the link button lightens instead).
            painter.rect_filled(r, radius(4), if hot { theme::c(0x1e1e20) } else { theme::c(0x2c2c2f) });
            crate::icons::paint(painter, r.shrink(2.0), padlock_icon(locked, hot), Color32::WHITE);
        }
    }
}

/// A button under a picked point, centered at `c`: a small borderless dark square.
fn point_button(c: Pos2) -> Rect {
    Rect::from_center_size(c, vec2(POINT_BUTTON, POINT_BUTTON))
}

/// The padlock's glyph: its state, or while the pointer is over it what a click will make it.
pub(super) fn padlock_icon(locked: bool, hovered: bool) -> crate::icons::Icon {
    use crate::icons::Icon;
    if locked != hovered { Icon::Lock } else { Icon::Unlock }
}

/// A small drawing of the constraint's kind.
fn glyph(p: &egui::Painter, r: Rect, c: &Constraint) {
    let s = Stroke::new(1.3, Color32::WHITE);
    let (l, t, rt, b, cx, cy) = (r.left(), r.top(), r.right(), r.bottom(), r.center().x, r.center().y);
    match c {
        Constraint::Distance { .. } | Constraint::Radius { .. } | Constraint::Angle { .. } | Constraint::PointDistance { .. } => {}
        Constraint::Parallel { .. } => {
            p.line_segment([pos2(l + 2.0, b), pos2(cx, t)], s);
            p.line_segment([pos2(cx, b), pos2(rt - 2.0, t)], s);
        }
        Constraint::Perpendicular { .. } => {
            p.line_segment([pos2(l, b), pos2(rt, b)], s);
            p.line_segment([pos2(cx, b), pos2(cx, t)], s);
        }
        Constraint::Horizontal { .. } | Constraint::HorizontalPoints { .. } => {
            p.line_segment([pos2(l, cy), pos2(rt, cy)], s);
        }
        Constraint::Vertical { .. } | Constraint::VerticalPoints { .. } => {
            p.line_segment([pos2(cx, t), pos2(cx, b)], s);
        }
        Constraint::Equal { .. } => {
            p.line_segment([pos2(l, cy - 2.5), pos2(rt, cy - 2.5)], s);
            p.line_segment([pos2(l, cy + 2.5), pos2(rt, cy + 2.5)], s);
        }
        Constraint::Offset { .. } => crate::icons::paint(p, r.expand(2.0), crate::icons::Icon::OffsetEdge, Color32::WHITE),
        Constraint::Coincident { .. } => {
            p.circle_filled(r.center(), 3.0, Color32::WHITE);
        }
        Constraint::Midpoint { b: Element::BodyEdge { .. }, .. } => {
            p.line_segment([pos2(l, t), pos2(rt, b)], s);
            p.line_segment([pos2(rt, t), pos2(l, b)], s);
        }
        Constraint::Midpoint { .. } => {
            p.line_segment([pos2(l, cy), pos2(rt, cy)], s);
            p.add(Shape::convex_polygon(
                vec![pos2(cx, cy - 4.0), pos2(cx + 3.5, cy + 1.0), pos2(cx - 3.5, cy + 1.0)],
                Color32::WHITE,
                Stroke::NONE,
            ));
        }
        Constraint::Concentric { .. } => {
            p.circle_stroke(r.center(), 4.5, s);
            p.circle_stroke(r.center(), 2.0, s);
        }
        Constraint::Tangent { .. } => {
            p.circle_stroke(pos2(cx, cy + 1.5), 3.5, s);
            p.line_segment([pos2(l, cy - 2.0), pos2(rt, cy - 2.0)], s);
        }
        Constraint::Symmetric { .. } => {
            p.line_segment([pos2(cx, t), pos2(cx, b)], Stroke::new(1.0, Tokens::text_dim()));
            p.add(Shape::convex_polygon(
                vec![pos2(l, cy), pos2(cx - 1.5, cy - 3.5), pos2(cx - 1.5, cy + 3.5)],
                Color32::WHITE,
                Stroke::NONE,
            ));
            p.add(Shape::convex_polygon(
                vec![pos2(rt, cy), pos2(cx + 1.5, cy - 3.5), pos2(cx + 1.5, cy + 3.5)],
                Color32::WHITE,
                Stroke::NONE,
            ));
        }
        Constraint::Lock { .. } | Constraint::LockPoint { .. } => {
            let body = Rect::from_min_max(pos2(l + 1.0, cy - 0.5), pos2(rt - 1.0, b));
            p.rect_filled(body, radius(1), Color32::WHITE);
            p.add(Shape::line(
                (0..=8)
                    .map(|k| {
                        let a = std::f32::consts::PI * k as f32 / 8.0;
                        pos2(cx + 2.8 * a.cos(), cy - 0.5 - 3.5 * a.sin())
                    })
                    .collect(),
                s,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn shown(ws: &Workspace) -> Vec<Constraint> {
        ws.constraint_badges().into_iter().map(|b| b.3).collect()
    }

    fn workspace(draw: impl FnOnce(&mut shapecraft_engine::Session)) -> Workspace {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Badges");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        draw(&mut s);
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.settings.always_show_constraints = true;
        ws
    }

    /// The joins and right angles that make a drawn rectangle show no badges, and its anchor on the origin still does.
    #[test]
    fn a_drawn_rectangle_hides_what_makes_it_a_rectangle() {
        for params in [json!({"corner": [5, 5], "opposite": [25, 15]}), json!({"center": [0, 0], "size": [20, 10]})] {
            let ws = workspace(|s| {
                s.execute("rectangle", &params).unwrap();
            });
            let left = shown(&ws);
            assert!(
                !left.iter().any(|c| matches!(
                    c,
                    Constraint::Perpendicular { .. } | Constraint::Coincident { a: Element::Point { .. }, b: Element::Point { .. } }
                )),
                "{params}: {left:?}"
            );
            let anchored = left.iter().any(|c| matches!(c, Constraint::Coincident { a: Element::Center { .. }, .. }));
            assert_eq!(anchored, params.get("center").is_some(), "{params}: {left:?}");
        }
    }

    /// Four lines drawn one by one keep the right angles given to them.
    #[test]
    fn right_angles_given_to_loose_lines_show() {
        let ws = workspace(|s| {
            for (a, b) in [([0, 0], [20, 0]), ([20, 0], [20, 10]), ([20, 10], [0, 10]), ([0, 10], [0, 0])] {
                s.execute("line", &json!({"a": a, "b": b})).unwrap();
            }
            s.execute("constrain", &json!({"kind": "perpendicular", "entities": [0, 1]})).unwrap();
        });
        assert!(shown(&ws).iter().any(|c| matches!(c, Constraint::Perpendicular { .. })), "{:?}", shown(&ws));
    }

    /// A rectangle that loses a side isn't one any more: what's left of its constraints shows.
    #[test]
    fn a_rectangle_without_a_side_shows_its_constraints() {
        let mut ws = workspace(|s| {
            s.execute("rectangle", &json!({"corner": [5, 5], "opposite": [25, 15]})).unwrap();
        });
        let sketch = ws.session.active_sketch.unwrap();
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 1 }];
        ws.session.execute("delete", &json!({})).unwrap();
        assert!(shown(&ws).iter().any(|c| matches!(c, Constraint::Perpendicular { .. })), "{:?}", shown(&ws));
    }
}
