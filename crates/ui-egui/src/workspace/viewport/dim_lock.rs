//! A kept dimension's hover lock, shared by painting, hover and clicks.

use egui::{Pos2, Ui, Vec2};
use serde_json::json;
use shapecraft_doc::{Constraint, ItemId, format_length};

use super::dimensions::{DimEdit, DimKind, format_degrees};
use super::paint::{angle_quad, quad_box, value_size};
use crate::workspace::{Workspace, tools::Tool};

const SHOW_AFTER: f64 = 0.2;
const HIDE_AFTER: f64 = 2.0;
const LOCK_ROOM: f32 = 20.0;

#[derive(Clone, Debug, Default)]
pub(crate) struct DimLock {
    shown: Option<Worn>,
    waiting: Option<(ItemId, Constraint, f64)>,
    pressed: Option<Pressed>,
    /// The value hit before the click hid its lock and shifted its text back.
    clicked: Option<DimEdit>,
    /// The next click of this double-click belongs to the deleted lock too.
    unlocked: Option<(Pos2, f64)>,
}

/// A press keeps its intent even if the text shifts or the pointer slips a little.
#[derive(Clone, Debug)]
enum Pressed {
    Lock(ItemId, Constraint),
    Value(ItemId, Constraint),
}

#[derive(Clone, Debug)]
struct Worn {
    sketch: ItemId,
    dimension: Constraint,
    last_on: f64,
    /// The lock cannot take a click until the pointer moves at least 3 px.
    from: Option<Pos2>,
}

pub(super) struct KeptLabel {
    pub sketch: ItemId,
    pub dimension: Constraint,
    pub center: Pos2,
    pub along: Vec2,
    pub half: Vec2,
    pub lock: Option<Pos2>,
}

impl KeptLabel {
    pub fn holds(&self, p: Pos2) -> bool {
        let d = p - self.center;
        let end = self.half.x + if self.lock.is_some() { LOCK_ROOM } else { 4.0 };
        d.dot(self.along) >= -self.half.x - 4.0 && d.dot(self.along) <= end && d.dot(self.along.rot90()).abs() <= self.half.y + 4.0
    }

    fn is(&self, sketch: ItemId, dimension: &Constraint) -> bool {
        self.sketch == sketch && self.dimension.same_dimension(dimension)
    }
}

impl Workspace {
    /// The open sketch's kept values in click order, at their painted places.
    pub(super) fn kept_labels(&self, ctx: &egui::Context) -> Vec<KeptLabel> {
        let Some(sketch) = self.session.active_sketch() else { return Vec::new() };
        let units = self.session.doc.units;
        let mut labels = Vec::new();
        for l in self.movable_labels().into_iter().filter(|l| l.kept) {
            let text = match l.dimension {
                Constraint::Distance { value, .. } | Constraint::PointDistance { value, .. } | Constraint::Offset { value, .. } => {
                    format_length(value, units)
                }
                Constraint::Radius { value, .. } if l.opens.kind == DimKind::Diameter => format!("Ø {}", format_length(value * 2.0, units)),
                _ => continue,
            };
            let small_unit = matches!(l.dimension, Constraint::Radius { .. });
            // A length's value steps back along its line for its lock, as it is drawn.
            let Some(mut line) = l.line else { continue };
            if !small_unit && self.wears_lock(l.sketch, |c| c.same_dimension(&l.dimension)) {
                self.room_for_lock(&mut line);
            }
            let Some(quad) = self.value_quad(&line, value_size(ctx, &text, small_unit)) else { continue };
            let (center, along, half) = quad_box(quad);
            labels.push(KeptLabel { sketch: l.sketch, dimension: l.dimension, center, along, half, lock: None });
        }
        // Arc radii use a leader; angles use the tangent at the arc's middle.
        for d in self.driving_dims().0.into_iter().filter(|d| d.kind == DimKind::Radius) {
            let text = format!("R {}", format_length(d.value, units));
            if let Some(dimension) = d.dimension
                && let Some(quad) = self.value_quad(&d.line, value_size(ctx, &text, true))
            {
                let (center, along, half) = quad_box(quad);
                labels.push(KeptLabel { sketch: d.sketch, dimension, center, along, half, lock: None });
            }
        }
        for a in self.angle_dims() {
            let dimension = sketch
                .constraints
                .iter()
                .find(|c| matches!(c, Constraint::Angle { a: x, b: y, .. } if (x.entity(), y.entity()) == (a.first, a.second)));
            if let Some(dimension) = dimension
                && let Some(quad) = angle_quad(self, &a, value_size(ctx, &format_degrees(a.degrees), true))
            {
                let (center, along, half) = quad_box(quad);
                labels.push(KeptLabel { sketch: a.sketch, dimension: dimension.clone(), center, along, half, lock: None });
            }
        }
        labels.sort_by_key(|l| match l.dimension {
            Constraint::Distance { .. } => 0,
            Constraint::Radius { .. } => 1,
            Constraint::PointDistance { .. } => 2,
            _ => 3,
        });
        for l in &mut labels {
            if self.wears_lock(l.sketch, |c| c.same_dimension(&l.dimension)) {
                l.lock = Some(l.center + l.along * (l.half.x + 12.0));
            }
        }
        labels
    }

    pub(super) fn wears_lock(&self, sketch: ItemId, is: impl Fn(&Constraint) -> bool) -> bool {
        self.dim_lock.shown.as_ref().is_some_and(|w| w.sketch == sketch && is(&w.dimension))
    }

    /// The disc wins over geometry beneath it even before it is armed for a click.
    pub(super) fn over_lock(&self, ctx: &egui::Context) -> bool {
        let Some(p) = self.cursor else { return false };
        self.kept_labels(ctx).iter().any(|l| l.lock.is_some_and(|at| p.distance(at) <= 8.0))
    }

    pub(super) fn on_lock(&self, ctx: &egui::Context) -> bool {
        self.dim_lock.shown.as_ref().is_some_and(|w| w.from.is_none()) && self.over_lock(ctx)
    }

    /// Only a press that started on this armed lock can delete it on release.
    pub(super) fn lock_click(&self, ctx: &egui::Context) -> bool {
        self.on_lock(ctx)
            && matches!((&self.dim_lock.pressed, &self.dim_lock.shown),
            (Some(Pressed::Lock(sketch, dimension)), Some(w)) if *sketch == w.sketch && dimension.same_dimension(&w.dimension))
    }

    /// A value pressed where its text was shifted, retained until the drag picks it up.
    pub(super) fn pressed_dimension(&self) -> Option<(ItemId, &Constraint)> {
        match &self.dim_lock.pressed {
            Some(Pressed::Value(sketch, dimension)) => Some((*sketch, dimension)),
            _ => None,
        }
    }

    /// The lock goes over every sketch annotation, including badges and picked points.
    pub(super) fn paint_dimension_lock(&self, painter: &egui::Painter) {
        for l in self.kept_labels(painter.ctx()) {
            if let Some(lock) = l.lock {
                super::paint::padlock(painter, lock, l.along, self.on_lock(painter.ctx()));
            }
        }
        if let Some((at, ..)) = self.keep_button(painter.ctx()) {
            let over = self.cursor.is_some_and(|p| p.distance(at) <= 11.0);
            super::paint::padlock(painter, at, Vec2::X, !over);
        }
    }

    /// The value at the pointer, including its place just before this click hid the lock.
    pub(super) fn kept_value_at(&self, ctx: &egui::Context, p: Pos2) -> Option<DimEdit> {
        self.dim_lock.clicked.or_else(|| {
            let labels = self.kept_labels(ctx);
            let label = labels.iter().find(|l| l.lock.is_some() && l.holds(p)).or_else(|| labels.iter().find(|l| l.holds(p)))?;
            self.edit_kept(label)
        })
    }

    fn edit_kept(&self, l: &KeptLabel) -> Option<DimEdit> {
        let (entity, kind, other, pair) = match l.dimension {
            Constraint::Distance { a, .. } => (a.entity(), DimKind::Length, None, None),
            Constraint::Radius { a, .. } => {
                let circle = self
                    .session
                    .doc
                    .sketch(l.sketch)?
                    .entities
                    .get(a.entity() as usize)
                    .is_some_and(|e| matches!(e, shapecraft_doc::SketchEntity::Circle { .. }));
                (a.entity(), if circle { DimKind::Diameter } else { DimKind::Radius }, None, None)
            }
            Constraint::PointDistance { a, b, .. } => (u32::MAX, DimKind::PointDistance, None, Some((a, b))),
            Constraint::Angle { a, b, .. } => (a.entity(), DimKind::Angle, Some(b.entity()), None),
            Constraint::Offset { ref pairs, at, .. } => {
                let p = pairs.get(at.pair as usize)?;
                (u32::MAX, DimKind::Offset, None, Some((p.source, p.copy)))
            }
            _ => return None,
        };
        Some(DimEdit { sketch: l.sketch, entity, kind, other, pair })
    }

    pub(super) fn track_lock(&mut self, ui: &Ui, resp: &egui::Response) {
        self.dim_lock.clicked = None;
        if self.session.active_sketch.is_none()
            || !matches!(self.tool, Tool::Idle)
            || self.numeric.is_some()
            || self.dim_edit.is_some()
            || self.touch_drag
            || self.finger_moves_only()
            || self.visualizing
            || self.measuring
            || self.section_pick.is_some()
            || self.section.is_some_and(|s| s.editing)
            || self.drawings.is_some()
        {
            self.dim_lock = DimLock::default();
            return;
        }
        let ctx = ui.ctx();
        let labels = self.kept_labels(ctx);
        if self.dim_lock.shown.as_ref().is_some_and(|w| !labels.iter().any(|l| l.is(w.sketch, &w.dimension))) {
            self.dim_lock.shown = None;
        }
        if resp.dragged() || self.dragging_handle() {
            self.dim_lock.waiting = None;
            self.dim_lock.pressed = self.dim_lock.pressed.take().filter(|p| matches!(p, Pressed::Value(..)));
            if let Some(w) = &mut self.dim_lock.shown {
                w.last_on = self.now;
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(HIDE_AFTER));
            }
            return;
        }
        if let (Some(w), Some(p)) = (&mut self.dim_lock.shown, self.cursor)
            && w.from.is_some_and(|from| p.distance(from) >= 3.0)
        {
            w.from = None;
        }
        if ui.input(|i| i.pointer.primary_pressed()) {
            self.dim_lock.pressed = if self.on_lock(ctx) {
                self.dim_lock.shown.as_ref().map(|w| Pressed::Lock(w.sketch, w.dimension.clone()))
            } else {
                self.cursor
                    .and_then(|p| labels.iter().find(|l| l.lock.is_some() && l.holds(p)))
                    .map(|l| Pressed::Value(l.sketch, l.dimension.clone()))
            };
        } else if !ui.input(|i| i.pointer.primary_down() || i.pointer.primary_released()) {
            self.dim_lock.pressed = None;
        }
        if resp.clicked() && !self.lock_click(ctx) {
            self.dim_lock.clicked = self.cursor.and_then(|p| self.kept_value_at(ctx, p));
            self.dim_lock.shown = None;
            self.dim_lock.waiting = None;
            return;
        }
        let on =
            self.cursor.and_then(|p| labels.iter().find(|l| l.lock.is_some() && l.holds(p)).or_else(|| labels.iter().find(|l| l.holds(p))));
        match on {
            Some(l) if self.wears_lock(l.sketch, |c| c.same_dimension(&l.dimension)) => {
                if let Some(w) = &mut self.dim_lock.shown {
                    w.last_on = self.now;
                }
                self.dim_lock.waiting = None;
            }
            Some(l) => {
                let waiting = &mut self.dim_lock.waiting;
                if !waiting.as_ref().is_some_and(|(sk, c, _)| l.is(*sk, c)) {
                    *waiting = Some((l.sketch, l.dimension.clone(), self.now));
                }
                if let Some((_, _, since)) = waiting {
                    let left = SHOW_AFTER - (self.now - *since);
                    if left <= 0.0 {
                        self.dim_lock.shown =
                            Some(Worn { sketch: l.sketch, dimension: l.dimension.clone(), last_on: self.now, from: self.cursor });
                        self.dim_lock.waiting = None;
                    } else {
                        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
                    }
                }
            }
            None => {
                self.dim_lock.waiting = None;
            }
        }
        if let Some(w) = &self.dim_lock.shown {
            let left = HIDE_AFTER - (self.now - w.last_on);
            if left < 0.0 {
                self.dim_lock.shown = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left.max(0.001)));
            }
        }
    }

    pub(super) fn unlock_dimension(&mut self) {
        let Some(w) = self.dim_lock.shown.take() else { return };
        self.dim_lock.waiting = None;
        self.dim_lock.unlocked = self.cursor.map(|p| (p, self.now));
        let (kind, along) = match w.dimension {
            Constraint::Distance { along, .. } => ("distance", Some(along)),
            Constraint::PointDistance { .. } => ("point_distance", None),
            Constraint::Radius { .. } => ("radius", None),
            Constraint::Angle { .. } => ("angle", None),
            Constraint::Offset { .. } => ("offset", None),
            _ => return,
        };
        // An offset is named by the pair its value is shown on.
        let elements = match &w.dimension {
            Constraint::Offset { pairs, at, .. } => pairs.get(at.pair as usize).map_or_else(Vec::new, |p| vec![p.source, p.copy]),
            d => d.elements(),
        };
        let mut p = json!({"sketch": w.sketch.0, "kind": kind, "elements": elements});
        if let Some(along) = along {
            p["type"] = json!(along);
        }
        self.dim_lock.pressed = None;
        if self.run("delete_constraint", p).is_some() {
            self.selected_constraint = None;
        }
    }

    /// The open padlock beside a value's empty field, for a size that isn't kept yet: a click on it keeps the size as it
    /// is. Its place, and the value it keeps.
    pub(super) fn keep_button(&self, ctx: &egui::Context) -> Option<(Pos2, DimEdit, f64)> {
        let edit = self.dim_edit.filter(|_| self.numeric.as_deref() == Some(""))?;
        let sk = self.session.active_sketch().filter(|sk| sk.id == edit.sketch)?;
        let value = match edit.kind {
            DimKind::PointDistance => self.point_dims().into_iter().find(|d| d.live && edit.pair == Some((d.a, d.b)))?.value,
            DimKind::Angle => {
                let pair = (edit.entity, edit.other?);
                let kept = |c: &Constraint| matches!(c, Constraint::Angle { a, b, .. } if (a.entity(), b.entity()) == pair);
                if sk.constraints.iter().any(kept) {
                    return None;
                }
                self.angle_dims().into_iter().find(|a| (a.first, a.second) == pair)?.degrees
            }
            DimKind::Length | DimKind::Width | DimKind::Height | DimKind::Radius | DimKind::Diameter => {
                if self.driving_dims().1.contains(&(edit.sketch, edit.entity)) {
                    return None;
                }
                self.entity_dims().into_iter().find(|d| d.entity == edit.entity && d.kind == edit.kind)?.value
            }
            _ => return None,
        };
        let field = super::paint::field_rect(ctx)?;
        Some((field.right_center() + egui::vec2(13.0, 0.0), edit, value))
    }

    /// A click at `p` on that padlock.
    pub(super) fn keep_click(&mut self, ctx: &egui::Context, p: Pos2) -> bool {
        let Some((_, edit, value)) = self.keep_button(ctx).filter(|(at, ..)| p.distance(*at) <= 11.0) else { return false };
        (self.dim_edit, self.numeric) = (None, None);
        self.apply_dim(edit, value);
        true
    }

    /// A double-click's second release belongs to the lock its first release deleted.
    pub(super) fn unlocked_here(&self, ctx: &egui::Context, p: Pos2) -> bool {
        let delay = ctx.options(|o| o.input_options.max_double_click_delay);
        self.dim_lock.unlocked.is_some_and(|(at, when)| self.now - when < delay && at.distance(p) <= 8.0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::in_app::{
        button, frame, frame_after, look_from, middle, painted, painted_values, pass, screen, sketch_with, tap, tilt,
    };
    use super::*;
    use glam::DVec2;
    use serde_json::json;
    use shapecraft_doc::{Element, Pick};

    fn segment(entity: u32) -> Element {
        Element::Segment { entity, index: 0 }
    }

    fn setup(case: usize) -> (Workspace, egui::Context, Constraint) {
        let mut shapes = vec![
            json!(["line", {"a": [1,1], "b": [31,1]}]),
            json!(["line", {"a": [1,30], "b": [31,30]}]),
            json!(["constrain", {"kind": "distance", "entities": [1], "value": 30}]),
            json!(["constrain", {"kind": "parallel", "entities": [0,1]}]),
        ];
        let target = match case {
            0 => json!({"kind": "distance", "entities": [0], "value": 30}),
            1 => {
                shapes
                    .extend([json!(["rectangle", {"corner": [40,1], "opposite": [60,21]}]), json!(["line", {"a": [75,1], "b": [75,21]}])]);
                json!({"kind": "point_distance", "elements": [segment(3), segment(6)], "value": 15})
            }
            2 => json!({"kind": "point_distance", "elements": [Element::Point { entity: 0, index: 0 }, segment(1)], "value": 29}),
            3 => {
                shapes.push(json!(["circle", {"center": [50,50], "radius": 6}]));
                json!({"kind": "radius", "entities": [2], "value": 6})
            }
            4 => {
                shapes.push(json!(["arc", {"a": [50,50], "mid": [56,56], "b": [62,50]}]));
                json!({"kind": "radius", "entities": [2], "value": 6})
            }
            _ => {
                shapes.push(json!(["line", {"a": [31,1], "b": [31,21]}]));
                json!({"kind": "angle", "entities": [0,2], "value": 90})
            }
        };
        shapes.push(json!(["constrain", target]));
        let (mut ws, ctx) = sketch_with(&shapes);
        ws.camera.fit(glam::DVec3::new(-10.0, -10.0, 0.0), glam::DVec3::new(90.0, 75.0, 0.0));
        look_from(&ctx, &mut ws, shapecraft_render::StandardView::Top);
        let dimension = ws.session.active_sketch().unwrap().constraints.last().unwrap().clone();
        (ws, ctx, dimension)
    }

    fn label(ws: &Workspace, ctx: &egui::Context, dimension: &Constraint) -> KeptLabel {
        ws.kept_labels(ctx).into_iter().find(|l| l.dimension.same_dimension(dimension)).unwrap()
    }

    fn rest(ws: &mut Workspace, ctx: &egui::Context, at: Pos2) {
        frame(ctx, ws, vec![egui::Event::PointerMoved(at)]);
        pass(ctx, ws, 0.25);
    }

    fn worn(ws: &Workspace, dimension: &Constraint) -> bool {
        ws.wears_lock(ws.session.active_sketch.unwrap(), |c| c.same_dimension(dimension))
    }

    fn show(ws: &mut Workspace, ctx: &egui::Context, dimension: &Constraint) -> Pos2 {
        rest(ws, ctx, label(ws, ctx, dimension).center);
        assert!(worn(ws, dimension));
        label(ws, ctx, dimension).lock.unwrap()
    }

    fn delete_and_undo(ws: &mut Workspace, ctx: &egui::Context, dimension: &Constraint) {
        let before = ws.session.active_sketch().unwrap().clone();
        let selection = ws.session.selection.clone();
        let depth = ws.session.undo_depth();
        let lock = show(ws, ctx, dimension);
        let l = label(ws, ctx, dimension);
        let text = match dimension {
            Constraint::Distance { value, .. } | Constraint::PointDistance { value, .. } => format_length(*value, ws.session.doc.units),
            Constraint::Radius { value, .. } => format!(
                "{} {}",
                if matches!(
                    ws.session.active_sketch().unwrap().entities[dimension.elements()[0].entity() as usize],
                    shapecraft_doc::SketchEntity::Circle { .. }
                ) {
                    "Ø"
                } else {
                    "R"
                },
                format_length(
                    if matches!(
                        ws.session.active_sketch().unwrap().entities[dimension.elements()[0].entity() as usize],
                        shapecraft_doc::SketchEntity::Circle { .. }
                    ) {
                        *value * 2.0
                    } else {
                        *value
                    },
                    ws.session.doc.units
                )
            ),
            Constraint::Angle { value, .. } => format_degrees(*value),
            _ => unreachable!(),
        }
        .replace(' ', "");
        assert!(
            painted_values(ctx, ws).iter().any(|glyphs| middle(glyphs).distance(l.center) < 3.0 && glyphs.iter().all(|p| l.holds(*p))),
            "{text} is not painted at {:?}",
            l.center
        );
        tap(ctx, ws, lock);
        let mut expected = before.constraints.clone();
        expected.retain(|c| !c.same_dimension(dimension));
        assert_eq!(ws.session.active_sketch().unwrap().constraints, expected);
        assert_eq!(ws.session.active_sketch().unwrap().entities, before.entities);
        assert!(ws.dim_edit.is_none());
        assert_eq!(ws.session.selection, selection);
        assert_eq!(ws.session.undo_depth(), depth + 1);
        ws.run("undo", json!({})).unwrap();
        assert_eq!(ws.session.active_sketch().unwrap().constraints, before.constraints);
    }

    /// A size that isn't kept yet: its value opened, a click on the open padlock beside the field keeps it as it is.
    #[test]
    fn a_length_is_kept_as_it_is_by_its_padlock() {
        let shapes = [
            json!(["line", {"a": [0,0], "b": [31.5,0]}]),
            json!(["rectangle", {"corner": [0,20], "opposite": [40,45]}]),
            json!(["circle", {"center": [70,30], "radius": 8}]),
            json!(["line", {"a": [0,0], "b": [20,-20]}]),
        ];
        let line = |k| Pick::SketchEntity { sketch: ItemId(0), entity: k };
        for picks in [vec![line(0)], vec![line(1)], vec![line(5)], vec![line(0), line(6)]] {
            let (mut ws, ctx) = sketch_with(&shapes);
            let sketch = ws.session.active_sketch.unwrap();
            ws.camera.fit(glam::DVec3::new(-20.0, -40.0, 0.0), glam::DVec3::new(90.0, 60.0, 0.0));
            look_from(&ctx, &mut ws, shapecraft_render::StandardView::Top);
            let picked = |p: &Pick| if let Pick::SketchEntity { entity, .. } = *p { Pick::SketchEntity { sketch, entity } } else { *p };
            ws.session.selection = picks.iter().map(picked).collect();
            frame(&ctx, &mut ws, Vec::new());
            let before = ws.session.active_sketch().unwrap().clone();
            let at = match ws.angle_dims().first() {
                Some(a) => quad_box(angle_quad(&ws, a, value_size(&ctx, &format_degrees(a.degrees), true)).unwrap()).0,
                None => ws.entity_dims()[0].label,
            };
            assert!(ws.keep_button(&ctx).is_none(), "nothing before a value is opened");
            tap(&ctx, &mut ws, at);
            assert!(ws.dim_edit.is_some(), "{picks:?}: the value opens");
            frame(&ctx, &mut ws, Vec::new());
            let (lock, ..) = ws.keep_button(&ctx).unwrap();
            tap(&ctx, &mut ws, lock);
            let after = ws.session.active_sketch().unwrap();
            let still = |(a, b): (&shapecraft_doc::SketchEntity, &shapecraft_doc::SketchEntity)| {
                use shapecraft_doc::constraints::points;
                points(a).iter().zip(points(b)).all(|(p, q)| p.distance(q) < 1e-9)
            };
            assert!(after.entities.iter().zip(&before.entities).all(still), "{picks:?}: nothing moves");
            assert_eq!(after.constraints.len(), before.constraints.len() + 1, "{picks:?}: {:?}", after.constraints);
            assert!(ws.dim_edit.is_none() && ws.numeric.is_none());
            // Kept now: there is nothing left for the button to do.
            let kept = ws.kept_labels(&ctx);
            ws.dim_edit = ws.edit_kept(kept.last().unwrap());
            ws.numeric = Some(String::new());
            assert!(ws.keep_button(&ctx).is_none());
        }
    }

    #[test]
    fn the_lock_shows_after_a_moment_and_hides_two_seconds_after() {
        let (mut ws, ctx, dim) = setup(0);
        let at = label(&ws, &ctx, &dim).center;
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(at)]);
        frame_after(&ctx, &mut ws, Vec::new(), 0.1);
        assert!(!worn(&ws, &dim));
        frame_after(&ctx, &mut ws, Vec::new(), 0.15);
        assert!(worn(&ws, &dim));
        let away = at + egui::vec2(200.0, 200.0);
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(away)]);
        frame_after(&ctx, &mut ws, Vec::new(), 1.9);
        assert!(worn(&ws, &dim));
        frame_after(&ctx, &mut ws, Vec::new(), 0.2);
        assert!(!worn(&ws, &dim));
        show(&mut ws, &ctx, &dim);
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(away)]);
        frame_after(&ctx, &mut ws, Vec::new(), 1.5);
        rest(&mut ws, &ctx, at);
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(away)]);
        frame_after(&ctx, &mut ws, Vec::new(), 1.9);
        assert!(worn(&ws, &dim));
    }

    #[test]
    fn a_click_on_the_lock_deletes_only_that_dimension() {
        for case in 0..6 {
            let (mut ws, ctx, dim) = setup(case);
            if case == 0 {
                ws.session.selection = vec![Pick::SketchEntity { sketch: ws.session.active_sketch.unwrap(), entity: 0 }];
                frame(&ctx, &mut ws, Vec::new());
            }
            delete_and_undo(&mut ws, &ctx, &dim);
        }
    }

    #[test]
    fn the_lock_works_on_turned_and_moved_values() {
        for case in 0..3 {
            let (mut ws, ctx, dim) = setup(0);
            match case {
                0 => ws.orbit_view(120.0, 80.0),
                1 => look_from(&ctx, &mut ws, shapecraft_render::StandardView::Bottom),
                _ => {
                    ws.run("place_dimension", json!({"kind": "distance", "elements": [segment(0)], "along": 0.25, "out": -8})).unwrap();
                }
            }
            frame(&ctx, &mut ws, Vec::new());
            delete_and_undo(&mut ws, &ctx, &dim);
        }
        let (mut ws, ctx) = sketch_with(&[
            json!(["line", {"a": [1,1], "b": [1,31]}]),
            json!(["constrain", {"kind": "distance", "entities": [0], "value": 30}]),
        ]);
        look_from(&ctx, &mut ws, shapecraft_render::StandardView::Top);
        let dim = ws.session.active_sketch().unwrap().constraints.last().unwrap().clone();
        delete_and_undo(&mut ws, &ctx, &dim);
    }

    #[test]
    fn the_lock_on_a_tilted_plane_deletes_only_its_dimension() {
        for (case, moved) in [(0, false), (0, true), (1, false), (3, false)] {
            let (mut ws, ctx, dim) = setup(case);
            if moved {
                ws.run("place_dimension", json!({"kind": "distance", "elements": [segment(0)], "along": 0.25, "out": -8})).unwrap();
            }
            tilt(&ctx, &mut ws, glam::DVec2::new(30.0, 25.0));
            delete_and_undo(&mut ws, &ctx, &dim);
        }
    }

    #[test]
    fn a_click_on_the_value_still_opens_it() {
        for (case, end) in (0..6).flat_map(|case| [(case, false), (case, true)]) {
            let (mut ws, ctx, dim) = setup(case);
            let before = ws.session.active_sketch().unwrap().constraints.clone();
            let l = label(&ws, &ctx, &dim);
            let at = l.center + l.along * if end { l.half.x - 2.0 } else { 0.0 };
            rest(&mut ws, &ctx, at);
            assert!(worn(&ws, &dim));
            tap(&ctx, &mut ws, at);
            assert!(ws.dim_edit.is_some(), "case {case}, end {end}");
            assert_eq!(ws.session.active_sketch().unwrap().constraints, before);
        }
    }

    #[test]
    fn the_lock_goes_at_once_for_a_click_or_another_value() {
        let (mut ws, ctx, dim) = setup(0);
        show(&mut ws, &ctx, &dim);
        let other = ws
            .session
            .active_sketch()
            .unwrap()
            .constraints
            .iter()
            .find(|c| matches!(c, Constraint::Distance { a, .. } if *a == segment(1)))
            .unwrap()
            .clone();
        let other_at = label(&ws, &ctx, &other).center;
        rest(&mut ws, &ctx, other_at);
        assert!(worn(&ws, &other));
        assert!(!worn(&ws, &dim));
        let at = screen(&ws, DVec2::new(16.0, 1.0));
        tap(&ctx, &mut ws, at);
        assert!(ws.dim_lock.shown.is_none());
        assert_eq!(ws.session.selection, [Pick::SketchEntity { sketch: ws.session.active_sketch.unwrap(), entity: 0 }]);
    }

    #[test]
    fn no_lock_where_there_is_nothing_to_unlock() {
        for mode in 0..6 {
            let (mut ws, ctx, dim) = setup(0);
            let at = label(&ws, &ctx, &dim).center;
            match mode {
                0 => {
                    ws.tool = Tool::Line { first: None, last: None };
                }
                1 => {
                    let other = ws.kept_labels(&ctx).into_iter().find(|l| !l.dimension.same_dimension(&dim)).unwrap().center;
                    tap(&ctx, &mut ws, other);
                }
                2 => {
                    ws.touch_drag = true;
                }
                3 => {
                    ws.measuring = true;
                }
                4 => {
                    ws.visualizing = true;
                }
                _ => {
                    frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(at), button(at, true)]);
                    frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(at + egui::vec2(30.0, 0.0))]);
                }
            }
            rest(&mut ws, &ctx, at);
            assert!(ws.dim_lock.shown.is_none(), "mode {mode}");
        }
        let (mut ws, ctx) = sketch_with(&[json!(["line", {"a": [1,1], "b": [31,1]}])]);
        ws.session.selection = vec![Pick::SketchEntity { sketch: ws.session.active_sketch.unwrap(), entity: 0 }];
        frame(&ctx, &mut ws, Vec::new());
        let at = ws.movable_labels()[0].center;
        rest(&mut ws, &ctx, at);
        assert!(ws.dim_lock.shown.is_none());
        let (mut ws, ctx, dim) = setup(0);
        let lock = show(&mut ws, &ctx, &dim);
        ws.run("exit_sketching", json!({})).unwrap();
        frame(&ctx, &mut ws, Vec::new());
        assert!(ws.dim_lock.shown.is_none());
        let before = ws.session.doc.sketches[0].constraints.clone();
        tap(&ctx, &mut ws, lock);
        assert_eq!(ws.session.doc.sketches[0].constraints, before);
    }

    #[test]
    fn the_lock_wins_over_what_is_under_it() {
        for value in [false, true] {
            let (mut ws, ctx, dim) = setup(0);
            let lock = show(&mut ws, &ctx, &dim);
            if value {
                let second = ws
                    .session
                    .active_sketch()
                    .unwrap()
                    .constraints
                    .iter()
                    .find(|c| matches!(c, Constraint::Distance { a, .. } if *a == segment(1)))
                    .unwrap()
                    .clone();
                let l = label(&ws, &ctx, &second);
                let sk = ws.session.active_sketch().unwrap();
                let current = ws.on_sketch(l.center).unwrap();
                let target = ws.on_sketch(lock).unwrap();
                let at = ws
                    .driving_dims()
                    .0
                    .into_iter()
                    .find(|d| d.dimension.as_ref().is_some_and(|c| c.same_dimension(&second)))
                    .unwrap()
                    .label;
                let at = ws.on_sketch(at).unwrap();
                let placed = second.placed_at(&sk.entities, at + (target - current)).unwrap();
                let Constraint::Distance { spot: Some(spot), .. } = placed else { panic!("line spot") };
                ws.run("place_dimension", json!({"kind": "distance", "elements": [segment(1)], "along": spot.along, "out": spot.out}))
                    .unwrap();
                assert!(label(&ws, &ctx, &second).center.distance(lock) < 1.0);
            } else {
                let a = ws.on_sketch(lock - egui::vec2(0.0, 10.0)).unwrap();
                let b = ws.on_sketch(lock + egui::vec2(0.0, 10.0)).unwrap();
                ws.session.execute("line", &json!({"a": a.to_array(), "b": b.to_array()})).unwrap();
            }
            frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(lock)]);
            assert!(ws.hover.is_none());
            tap(&ctx, &mut ws, lock);
            assert!(!ws.session.active_sketch().unwrap().constraints.iter().any(|c| c.same_dimension(&dim)));
            assert!(ws.session.selection.is_empty());
        }
    }

    #[test]
    fn a_lock_hides_the_snap_name_of_the_curve_under_it() {
        let (mut ws, ctx, dim) = setup(0);
        let lock = show(&mut ws, &ctx, &dim);
        let a = ws.on_sketch(lock - egui::vec2(0.0, 40.0)).unwrap();
        let b = ws.on_sketch(lock + egui::vec2(0.0, 80.0)).unwrap();
        ws.session.execute("line", &json!({"a": a.to_array(), "b": b.to_array()})).unwrap();
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(lock - egui::vec2(0.0, 20.0))]);
        assert!(painted(&ctx, &mut ws).iter().any(|(text, ..)| text == "Edge"));
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(lock)]);
        assert!(ws.hover.is_none());
        assert!(!painted(&ctx, &mut ws).iter().any(|(text, ..)| text == "Edge"));
    }

    #[test]
    fn a_double_click_on_the_lock_deletes_one_dimension() {
        let (mut ws, ctx, dim) = setup(0);
        let lock = show(&mut ws, &ctx, &dim);
        let before = ws.session.active_sketch().unwrap().constraints.len();
        let depth = ws.session.undo_depth();
        tap(&ctx, &mut ws, lock);
        tap(&ctx, &mut ws, lock);
        assert!(ws.session.active_sketch.is_some());
        assert_eq!(ws.session.active_sketch().unwrap().constraints.len(), before - 1);
        assert_eq!(ws.session.undo_depth(), depth + 1);
        assert!(ws.dim_edit.is_none());
        assert!(ws.session.selection.is_empty());
    }

    #[test]
    fn a_value_press_cannot_become_a_lock_click() {
        for covered in [true, false] {
            let (mut ws, ctx, dim) = setup(0);
            let before = ws.session.active_sketch().unwrap().constraints.clone();
            let l = label(&ws, &ctx, &dim);
            let origin = l.center + l.along * (l.half.x - 2.0);
            if covered {
                rest(&mut ws, &ctx, origin);
            } else {
                show(&mut ws, &ctx, &dim);
                let l = label(&ws, &ctx, &dim);
                let at = l.center + l.along * (l.half.x - 1.0);
                frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(at)]);
            }
            let l = label(&ws, &ctx, &dim);
            let from = if covered { origin } else { l.center + l.along * (l.half.x - 1.0) };
            let to = from + l.along * if covered { 4.0 } else { 5.0 };
            frame(&ctx, &mut ws, vec![button(from, true)]);
            frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(to)]);
            frame(&ctx, &mut ws, vec![button(to, false)]);
            assert_eq!(ws.session.active_sketch().unwrap().constraints, before, "covered {covered}");
            assert!(ws.dim_edit.is_some(), "covered {covered}");
        }
    }

    #[test]
    fn unlocking_clears_a_badges_stale_list_position() {
        let (mut ws, ctx, dim) = setup(0);
        let id = ws.session.active_sketch.unwrap();
        let constraints = &mut ws.session.doc.sketch_mut(id).unwrap().constraints;
        constraints.swap(0, 2);
        let badge = constraints.iter().position(|c| matches!(c, Constraint::Parallel { .. })).unwrap();
        ws.selected_constraint = Some((ws.session.active_sketch.unwrap(), badge));
        let lock = show(&mut ws, &ctx, &dim);
        tap(&ctx, &mut ws, lock);
        let before = ws.session.active_sketch().unwrap().constraints.clone();
        assert!(ws.selected_constraint.is_none());
        ws.delete_selection();
        assert_eq!(ws.session.active_sketch().unwrap().constraints, before);
    }

    #[test]
    fn the_lock_paints_above_a_badge_and_takes_its_hover() {
        let (mut ws, ctx, dim) = setup(0);
        ws.settings.always_show_constraints = true;
        let lock = show(&mut ws, &ctx, &dim);
        let local = ws.on_sketch(lock - egui::vec2(12.0, 16.0)).unwrap();
        ws.session
            .execute("line", &json!({"a": (local - DVec2::new(2.0,0.0)).to_array(), "b": (local + DVec2::new(2.0,0.0)).to_array()}))
            .unwrap();
        ws.session.execute("constrain", &json!({"kind": "horizontal_vertical", "entities": [2]})).unwrap();
        let badge = ws.constraint_badges().into_iter().find(|b| b.0.center().distance(lock) < 1.0).unwrap();
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(lock)]);
        let input =
            egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1400.0, 900.0))), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| ws.ui(ui, None));
        output.textures_delta.clear();
        fn flat<'a>(s: &'a egui::Shape, out: &mut Vec<&'a egui::Shape>) {
            if let egui::Shape::Vec(shapes) = s {
                for shape in shapes {
                    flat(shape, out);
                }
            } else {
                out.push(s);
            }
        }
        let mut shapes = Vec::new();
        for s in &output.shapes {
            flat(&s.shape, &mut shapes);
        }
        let disc = shapes
            .iter()
            .rposition(|s| matches!(s, egui::Shape::Circle(c) if c.center.distance(lock) < 0.5 && (c.radius - 8.0).abs() < 0.1))
            .unwrap();
        let badge_at = shapes.iter().rposition(|s| matches!(s, egui::Shape::Rect(r) if r.rect.center().distance(badge.0.center()) < 0.5 && (r.rect.width() - 17.0).abs() < 0.1)).unwrap();
        assert!(disc > badge_at, "badge paints over lock");
        assert!(!shapes.iter().any(
            |s| matches!(s, egui::Shape::Rect(r) if r.rect.center().distance(badge.0.center()) < 0.5 && r.fill == crate::theme::c(0x4a4a4e))
        ));
        tap(&ctx, &mut ws, lock);
        assert!(!ws.session.active_sketch().unwrap().constraints.iter().any(|c| c.same_dimension(&dim)));
        assert!(ws.selected_constraint.is_none());
    }

    #[test]
    fn a_drag_on_the_shifted_first_digit_moves_its_value() {
        let (mut ws, ctx, dim) = setup(0);
        show(&mut ws, &ctx, &dim);
        let before = ws.session.active_sketch().unwrap().entities.clone();
        let l = label(&ws, &ctx, &dim);
        let from = l.center - l.along * (l.half.x - 1.0);
        super::super::in_app::drag(&ctx, &mut ws, from, from + egui::vec2(20.0, 25.0));
        assert_eq!(ws.session.active_sketch().unwrap().entities, before);
        assert!(
            ws.session
                .active_sketch()
                .unwrap()
                .constraints
                .iter()
                .any(|c| matches!(c, Constraint::Distance { a, spot: Some(_), .. } if *a == segment(0)))
        );
        assert!(label(&ws, &ctx, &dim).center.distance(l.center + egui::vec2(20.0, 25.0)) < 0.5, "the value jumped during its drag");
    }

    #[test]
    fn a_visible_lock_stays_with_its_value_through_a_long_drag() {
        for case in [0, 1, 2, 3] {
            let (mut ws, ctx, dim) = setup(case);
            if case == 3 {
                ws.run("place_dimension", json!({"kind": "radius", "elements": dim.elements(), "along": 3.0, "angle": 0})).unwrap();
            }
            show(&mut ws, &ctx, &dim);
            let before = ws.session.active_sketch().unwrap().entities.clone();
            let l = label(&ws, &ctx, &dim);
            let from = l.center - l.along * (l.half.x - 1.0);
            let to = from + egui::vec2(20.0, 25.0);
            frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(from)]);
            frame(&ctx, &mut ws, vec![button(from, true)]);
            for k in 1..=8 {
                frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(from.lerp(to, k as f32 / 8.0))]);
                assert!(worn(&ws, &dim), "case {case}, move {k}");
                assert!(label(&ws, &ctx, &dim).lock.is_some());
                if k >= 2 {
                    assert!(ws.label_drag.is_some(), "case {case}, the value did not take the drag");
                }
            }
            pass(&ctx, &mut ws, 3.0);
            assert!(worn(&ws, &dim), "case {case}, held still while dragging");
            frame(&ctx, &mut ws, vec![button(to, false)]);
            frame(&ctx, &mut ws, Vec::new());
            assert!(worn(&ws, &dim), "case {case}, released");
            assert_eq!(ws.session.active_sketch().unwrap().entities, before);
            if case == 0 {
                assert!(
                    label(&ws, &ctx, &dim).center.distance(l.center + egui::vec2(20.0, 25.0)) < 0.5,
                    "the value jumped during its drag"
                );
            }
            let away = to + egui::vec2(200.0, 200.0);
            frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(away)]);
            pass(&ctx, &mut ws, 1.9);
            assert!(worn(&ws, &dim), "case {case}, before the hide delay");
            pass(&ctx, &mut ws, 0.2);
            assert!(!worn(&ws, &dim), "case {case}, after the hide delay");
        }
    }

    #[test]
    fn the_lock_goes_with_its_dimension() {
        let (mut ws, ctx, dim) = setup(0);
        show(&mut ws, &ctx, &dim);
        ws.run("undo", json!({})).unwrap();
        frame(&ctx, &mut ws, Vec::new());
        assert!(ws.dim_lock.shown.is_none());
        assert!(ws.toasts.is_empty());
    }

    #[test]
    fn the_value_makes_room_for_the_lock() {
        for case in [0, 3] {
            let (mut ws, ctx, dim) = setup(case);
            let before = label(&ws, &ctx, &dim);
            show(&mut ws, &ctx, &dim);
            let after = label(&ws, &ctx, &dim);
            let expected = before.center - before.along * if case == 0 { 10.0 } else { 0.0 };
            assert!(after.center.distance(expected) < 0.5);
            assert!(after.lock.unwrap().distance(after.center + after.along * (after.half.x + 12.0)) < 0.5);
        }
    }
}
