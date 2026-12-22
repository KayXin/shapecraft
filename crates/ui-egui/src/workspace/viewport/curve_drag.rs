//! Dragging a sketch's curves straight in the view, with no tool running, as observed (#87): a line's side slides
//! (a rectangle stays a rectangle), a rectangle's corner moves with the opposite one held, a circle's rim sets its
//! radius, and a polygon or ellipse grows or shrinks about its middle. One step, live while dragging.
//!
//! A key point drags too (#107, #110; observed i107-04/09): a line's or arc's end moves and whatever meets it there
//! follows, a circle's, arc's, ellipse's or polygon's centre carries the whole curve, a polygon's corner turns and
//! grows it. The point snaps to the rest of the sketch as it was when the drag began (never to itself).

use egui::{Pos2, Ui};
use glam::DVec2;
use serde_json::json;
use std::collections::BTreeSet;

use shapecraft_doc::{Constraint, ItemId, Pick, SketchEntity};

use super::clicks::moved_side;
use super::snap::to_d;
use crate::workspace::Workspace;
use crate::workspace::tools::Tool;

/// How near (screen points) a press has to be to a rectangle's corner to take the corner rather than a side.
const CORNER_PX: f64 = 9.0;

#[derive(Clone, Debug)]
pub(crate) struct CurveDrag {
    sketch: ItemId,
    entity: u32,
    /// The sketch's curves when the drag started: every frame works from these, so nothing drifts.
    base: Vec<SketchEntity>,
    /// The sketch's constraints when the drag started: a size kept among them moves the shape instead of resizing it.
    constraints: Vec<Constraint>,
    /// Where it was grabbed, on the sketch plane.
    start: DVec2,
    grab: Grab,
    /// A key point being dragged (Grab::Point).
    point: Option<crate::workspace::tools::PointMove>,
    /// The selected curves moved together (Grab::Group), and the sketch's constraints when the drag began.
    group: Option<(BTreeSet<u32>, Vec<Constraint>)>,
    /// The group's last edits that worked, kept while the pointer is where it can't go.
    last_good: Vec<serde_json::Value>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// A key point, moved with whatever meets it (see `point`).
    Point,
    /// A line, pushed sideways; lines meeting its ends stretch with it.
    Side,
    /// A rectangle's corner: the rectangle's four lines (in order) and which of its frame's corners.
    Corner([u32; 4], usize),
    /// A circle's rim.
    Rim,
    /// A polygon or an ellipse, scaled about its middle.
    Scale,
    /// One of several selected curves: they all move together, as far as their constraints let them.
    Group,
}

impl CurveDrag {
    /// Whether this grab takes hold of a point a lock keeps in place: the point itself, or a rectangle's corner.
    fn grabs_locked_point(&self, sk: &shapecraft_doc::Sketch) -> bool {
        use shapecraft_doc::constraints;
        match self.grab {
            Grab::Point => {
                self.pick().point_element(sk).is_some_and(|el| constraints::locked_at(&sk.entities, &sk.constraints, el).is_some())
            }
            Grab::Corner(lines, k) => shapecraft_doc::rectangle_frame(&sk.entities, lines)
                .is_some_and(|f| constraints::locked_near(&sk.entities, &sk.constraints, f.corners()[k]).is_some()),
            _ => false,
        }
    }

    /// The group's changed curves for the pointer at `at`, as `set_entity` takes them; where the group can't go, the
    /// last place it could.
    fn group_step(&mut self, at: DVec2) -> Vec<serde_json::Value> {
        let Some((selected, cs)) = &self.group else { return Vec::new() };
        if let Some(moved) = shapecraft_doc::constraints::group_move(&self.base, cs, selected, at - self.start) {
            self.last_good =
                moved.iter().zip(&self.base).enumerate().filter(|(_, (m, b))| m != b).map(|(k, (m, _))| json!([k, m])).collect();
        }
        self.last_good.clone()
    }

    /// The changed curves for the pointer at `at` (on the sketch plane, already snapped), as `set_entity` takes them.
    fn edits(&self, at: DVec2) -> Vec<serde_json::Value> {
        if let (Grab::Point, Some(pm)) = (self.grab, &self.point) {
            let d = at - pm.at;
            if d.length() < 1e-9 {
                return Vec::new();
            }
            return pm.edits(pm.plane.x * d.x + pm.plane.y * d.y);
        }
        let Some(e) = self.base.get(self.entity as usize) else { return Vec::new() };
        match (self.grab, e) {
            (Grab::Side, SketchEntity::Line { a, b }) => {
                let n = (*b - *a).normalize_or_zero().perp();
                let by = (at - self.start).dot(n);
                if by.abs() < 1e-9 || n == DVec2::ZERO {
                    return Vec::new();
                }
                held_side(&self.base, &self.constraints, self.entity, n * by)
            }
            (Grab::Corner(lines, k), _) => {
                let Some(f) = shapecraft_doc::rectangle_frame(&self.base, lines) else { return Vec::new() };
                // Across a kept width or height the rectangle moves with the corner; the rest of the way it stretches.
                let d = at - f.corners()[k];
                let along =
                    |axis: DVec2| if kept_across(&self.base, &self.constraints, lines, axis) { axis * d.dot(axis) } else { DVec2::ZERO };
                let by = along(f.u) + along(f.v);
                if by == DVec2::ZERO {
                    return corner_moved(&self.base, lines, k, at);
                }
                corner_moved(&rectangle_moved(&self.base, lines, by), lines, k, at)
            }
            (Grab::Rim, SketchEntity::Circle { center, .. }) => {
                let radius = at.distance(*center);
                if radius < 1e-6 {
                    return Vec::new();
                }
                vec![json!([self.entity, SketchEntity::Circle { center: *center, radius }])]
            }
            (Grab::Scale, SketchEntity::Polygon { center, radius, sides, angle, inner }) => {
                let Some(s) = self.scale(*center, at) else { return Vec::new() };
                vec![json!([
                    self.entity,
                    SketchEntity::Polygon { center: *center, radius: radius * s, sides: *sides, angle: *angle, inner: *inner }
                ])]
            }
            (Grab::Scale, SketchEntity::Ellipse { center, rx, ry, angle }) => {
                let Some(s) = self.scale(*center, at) else { return Vec::new() };
                vec![json!([self.entity, SketchEntity::Ellipse { center: *center, rx: rx * s, ry: ry * s, angle: *angle }])]
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn snaps_as_point(&self) -> bool {
        matches!(self.grab, Grab::Point | Grab::Corner(..))
    }

    /// While a point is dragged: the sketch as it was, and which of its elements move with the point (they mustn't
    /// be snapped to).
    pub(super) fn point_snap_base(&self) -> Option<(&[SketchEntity], Vec<usize>)> {
        if let Grab::Corner(lines, _) = self.grab {
            return Some((&self.base, lines.into_iter().map(|k| k as usize).collect()));
        }
        let pm = self.point.as_ref().filter(|_| self.grab == Grab::Point)?;
        let size = pm.base.iter().flat_map(shapecraft_doc::constraints::points).fold(1.0f64, |m, q| m.max(q.length()));
        let moving = match pm.picked {
            shapecraft_doc::Element::Center { lines } => lines.iter().map(|&k| k as usize).collect(),
            _ => (0..pm.base.len())
                .filter(|&i| shapecraft_doc::constraints::points(&pm.base[i]).iter().any(|q| q.distance(pm.at) < 1e-7 * size))
                .collect(),
        };
        Some((&pm.base, moving))
    }

    /// The four lines of the rectangle being dragged by its middle.
    pub(super) fn center(&self) -> Option<[u32; 4]> {
        match self.point.as_ref().filter(|_| self.grab == Grab::Point)?.picked {
            shapecraft_doc::Element::Center { lines } => Some(lines),
            _ => None,
        }
    }

    /// What shows as picked while dragging: the point or the rectangle's corner (as observed), else the curve.
    fn pick(&self) -> Pick {
        if let Grab::Corner(lines, k) = self.grab
            && let Some((entity, index)) = corner_point(&self.base, lines, k)
        {
            return Pick::SketchPoint { sketch: self.sketch, entity, index };
        }
        match (&self.point, self.grab) {
            (Some(pm), Grab::Point) => match pm.picked {
                shapecraft_doc::Element::Point { entity, index } => Pick::SketchPoint { sketch: self.sketch, entity, index },
                shapecraft_doc::Element::Center { lines } => Pick::SketchCenter { sketch: self.sketch, entity: lines[0] },
                _ => Pick::SketchEntity { sketch: self.sketch, entity: self.entity },
            },
            _ => Pick::SketchEntity { sketch: self.sketch, entity: self.entity },
        }
    }

    /// How much bigger the pointer's distance from `center` is than the grab's.
    fn scale(&self, center: DVec2, at: DVec2) -> Option<f64> {
        let from = self.start.distance(center);
        let s = at.distance(center) / from;
        (from > 1e-9 && s.is_finite() && s > 1e-6 && (s - 1.0).abs() > 1e-9).then_some(s)
    }
}

/// The line end (entity and point) at corner `k` of a rectangle's frame: its lowest-numbered line's. A drag keeps each
/// line's ends in order, so it stays the same point all the way.
fn corner_point(base: &[SketchEntity], mut lines: [u32; 4], k: usize) -> Option<(u32, u32)> {
    let corners = shapecraft_doc::rectangle_frame(base, lines)?.corners();
    let at = |p: DVec2| (0..4).min_by(|&i, &j| corners[i].distance(p).total_cmp(&corners[j].distance(p)));
    lines.sort_unstable();
    lines.iter().find_map(|&l| {
        let Some(SketchEntity::Line { a, b }) = base.get(l as usize) else { return None };
        [*a, *b].into_iter().position(|p| at(p) == Some(k)).map(|i| (l, i as u32))
    })
}

/// Whether no curve of the sketch moved or changed size from `before` (the solve may nudge a free size by a hair).
pub(super) fn unmoved(before: &[SketchEntity], after: &[SketchEntity]) -> bool {
    use shapecraft_doc::constraints::points;
    let near = |p: f64, q: f64| (p - q).abs() < 1e-3;
    let sizes = |e: &SketchEntity| match e {
        SketchEntity::Circle { radius, .. } | SketchEntity::Polygon { radius, .. } => vec![*radius],
        SketchEntity::Ellipse { rx, ry, angle, .. } => vec![*rx, *ry, *angle],
        _ => Vec::new(),
    };
    before.len() == after.len()
        && before.iter().zip(after).all(|(b, a)| {
            let (pb, pa, sb, sa) = (points(b), points(a), sizes(b), sizes(a));
            pb.len() == pa.len()
                && sb.len() == sa.len()
                && pb.iter().zip(&pa).all(|(p, q)| p.distance(*q) < 1e-3)
                && sb.iter().zip(&sa).all(|(p, q)| near(*p, *q))
        })
}

/// [`moved_side`], unless that changes a size the side's rectangle keeps (the length of a side beside it, or its gap
/// to the side across): then the whole rectangle moves by `by`.
pub(super) fn held_side(base: &[SketchEntity], constraints: &[Constraint], line: u32, by: DVec2) -> Vec<serde_json::Value> {
    let Some(lp) = shapecraft_doc::rectangle_loop(base, line).filter(|lp| kept_across(base, constraints, *lp, by.normalize_or_zero()))
    else {
        return moved_side(base, line, by);
    };
    let moved = rectangle_moved(base, lp, by);
    (0..).zip(base.iter().zip(&moved)).filter(|(_, (was, now))| was != now).map(|(k, (_, now))| json!([k, now])).collect()
}

/// Whether the rectangle `lines` keeps its size along `axis`: a dimension on a side that runs that way, or on the gap
/// between the two sides across it.
fn kept_across(base: &[SketchEntity], constraints: &[Constraint], lines: [u32; 4], axis: DVec2) -> bool {
    let runs = |k: u32| match base.get(k as usize) {
        Some(SketchEntity::Line { a, b }) => (*b - *a).normalize_or_zero().dot(axis).abs(),
        _ => 0.0,
    };
    let seg = |entity| shapecraft_doc::Element::Segment { entity, index: 0 };
    let along: Vec<u32> = lines.into_iter().filter(|&k| runs(k) > 0.999).collect();
    let [a, b] = lines.map(seg).into_iter().filter(|e| runs(e.entity()) < 1e-3).collect::<Vec<_>>()[..] else {
        return false;
    };
    constraints.iter().any(|c| {
        matches!(c, Constraint::Distance { a, .. } if along.contains(&a.entity())) || shapecraft_doc::constraints::keeps_gap(base, c, a, b)
    })
}

/// The sketch's curves with the rectangle `lines` moved by `by`, and the ends of other lines that meet its corners.
fn rectangle_moved(base: &[SketchEntity], lines: [u32; 4], by: DVec2) -> Vec<SketchEntity> {
    let corners: Vec<DVec2> = lines
        .iter()
        .filter_map(|&k| match base.get(k as usize) {
            Some(SketchEntity::Line { a, b }) => Some([*a, *b]),
            _ => None,
        })
        .flatten()
        .collect();
    let shift = |p: DVec2| if corners.iter().any(|q| p.distance(*q) < 1e-7 * (1.0 + q.length())) { p + by } else { p };
    base.iter()
        .map(|e| match e {
            SketchEntity::Line { a, b } => SketchEntity::Line { a: shift(*a), b: shift(*b) },
            e => e.clone(),
        })
        .collect()
}

/// A rectangle with corner `k` (of its frame's corners) moved to `at`, the opposite corner held and the sides
/// kept square to each other.
fn corner_moved(base: &[SketchEntity], lines: [u32; 4], k: usize, at: DVec2) -> Vec<serde_json::Value> {
    let Some(f) = shapecraft_doc::rectangle_frame(base, lines) else { return Vec::new() };
    let old = f.corners();
    let uv = |p: DVec2| DVec2::new((p - f.origin).dot(f.u), (p - f.origin).dot(f.v));
    let back = |q: DVec2| f.origin + f.u * q.x + f.v * q.y;
    let (o, q) = (uv(old[(k + 2) % 4]), uv(at));
    if (q.x - o.x).abs() < 1e-6 || (q.y - o.y).abs() < 1e-6 {
        return Vec::new();
    }
    let mut new = old;
    new[k] = back(q);
    for j in [(k + 1) % 4, (k + 3) % 4] {
        // The corner beside it on the same side keeps the grabbed corner's place along that side's direction.
        new[j] = if (uv(old[j]).x - uv(old[k]).x).abs() < 1e-9 { back(DVec2::new(q.x, o.y)) } else { back(DVec2::new(o.x, q.y)) };
    }
    let moved = |p: DVec2| {
        let i = (0..4).min_by(|&i, &j| old[i].distance(p).total_cmp(&old[j].distance(p))).unwrap_or(0);
        new[i]
    };
    lines
        .iter()
        .filter_map(|&l| match base.get(l as usize) {
            Some(SketchEntity::Line { a, b }) => Some(json!([l, SketchEntity::Line { a: moved(*a), b: moved(*b) }])),
            _ => None,
        })
        .collect()
}

/// A side's or corner's `edits` for a rectangle (`lines`) whose middle stays put: each of its corners also moves
/// against what the corner across from it does, so what is dragged stays under the pointer.
fn mirrored(base: &[SketchEntity], lines: [u32; 4], edits: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    let line = |k: u32| match base.get(k as usize) {
        Some(SketchEntity::Line { a, b }) => Some((*a, *b)),
        _ => None,
    };
    let Some(f) = shapecraft_doc::rectangle_frame(base, lines) else { return edits };
    let old = f.corners();
    let corner = |p: DVec2| (0..4).min_by(|&i, &j| old[i].distance(p).total_cmp(&old[j].distance(p))).unwrap_or(0);
    let mut by = [DVec2::ZERO; 4];
    let mut out = Vec::new();
    for e in edits {
        let Some(k) = e[0].as_u64().and_then(|k| u32::try_from(k).ok()).filter(|k| lines.contains(k)) else {
            out.push(e);
            continue;
        };
        if let (Some((a, b)), Ok(SketchEntity::Line { a: p, b: q })) = (line(k), serde_json::from_value(e[1].clone())) {
            by[corner(a)] = p - a;
            by[corner(b)] = q - b;
        }
    }
    let moved = |p: DVec2| p + by[corner(p)] - by[(corner(p) + 2) % 4];
    for k in lines {
        let Some((a, b)) = line(k).map(|(a, b)| (moved(a), moved(b))) else { continue };
        // Dragged onto the middle: no rectangle left.
        if a.distance(b) < 1e-6 {
            return Vec::new();
        }
        out.push(json!([k, SketchEntity::Line { a, b }]));
    }
    out
}

impl Workspace {
    /// The `edits` that move `line` (or a corner at its end), kept about its rectangle's middle when that is held at the
    /// origin, or with Auto-constraining when the rectangle was drawn from it.
    pub(super) fn about_held_center(&self, base: &[SketchEntity], line: u32, edits: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
        use shapecraft_doc::{Constraint, Element};
        let held = self.session.active_sketch().and_then(|sk| {
            sk.constraints
                .iter()
                .find_map(|c| match *c {
                    Constraint::Coincident { a: Element::Center { lines }, b: Element::Origin { .. } } if lines.contains(&line) => {
                        Some(lines)
                    }
                    _ => None,
                })
                .or_else(|| match sk.center_start(line).filter(|_| self.settings.auto_constrain)? {
                    Element::Center { lines } => Some(lines),
                    _ => None,
                })
        });
        match held {
            Some(lines) if !edits.is_empty() => mirrored(base, lines, edits),
            _ => edits,
        }
    }

    /// Where a screen point lands on the sketch being edited.
    pub(super) fn on_sketch(&self, p: Pos2) -> Option<DVec2> {
        let plane = self.sketch_plane()?;
        Some(plane.to_local(self.sketch_cursor_raw(p)?))
    }

    /// Whether a press at `p` would drag a point or a rectangle's corner.
    pub(super) fn grabs_point(&self, p: Pos2) -> bool {
        self.grab_curve(p).is_some_and(|d| matches!(d.grab, Grab::Point | Grab::Corner(..)))
    }

    /// What a press at `p` would drag: a rectangle's corner, else the curve under it.
    fn grab_curve(&self, p: Pos2) -> Option<CurveDrag> {
        let sk = self.session.active_sketch()?;
        let start = self.on_sketch(p)?;
        let screen = |q: DVec2| self.to_screen(sk.plane.to_world(q)).map(|s| to_d(s).distance(to_d(p)));
        let drag = |entity, grab| CurveDrag {
            sketch: sk.id,
            entity,
            base: sk.entities.clone(),
            constraints: sk.constraints.clone(),
            start,
            grab,
            point: None,
            group: None,
            last_good: Vec::new(),
        };
        // A press on one of several selected curves takes them all along.
        let selected: BTreeSet<u32> = self
            .session
            .selection
            .iter()
            .filter_map(|q| match *q {
                Pick::SketchEntity { sketch, entity } if sketch == sk.id => Some(entity),
                _ => None,
            })
            .collect();
        if selected.len() > 1 {
            let under = match self.sketch_point_at(p) {
                Some(Pick::SketchPoint { entity, .. } | Pick::SketchCenter { entity, .. }) => Some(entity),
                _ => match self.pick_at(p) {
                    Some((Pick::SketchEntity { sketch, entity }, _)) if sketch == sk.id => Some(entity),
                    _ => None,
                },
            };
            if let Some(entity) = under.filter(|e| selected.contains(e)) {
                return Some(CurveDrag { group: Some((selected, sk.constraints.clone())), ..drag(entity, Grab::Group) });
            }
        }
        for (i, e) in sk.entities.iter().enumerate() {
            if !matches!(e, SketchEntity::Line { .. }) {
                continue;
            }
            if let Some(lp) = shapecraft_doc::rectangle_loop(&sk.entities, i as u32)
                && lp.iter().min() == Some(&(i as u32))
                && let Some(f) = shapecraft_doc::rectangle_frame(&sk.entities, lp)
                && let Some(k) = (0..4).find(|&k| screen(f.corners()[k]).is_some_and(|d| d < CORNER_PX))
            {
                return Some(drag(i as u32, Grab::Corner(lp, k)));
            }
        }
        // A key point under the press: it moves, and what meets it follows. A line's middle isn't one: grabbed
        // there, the line slides as before (as observed).
        if let Some(Pick::SketchPoint { entity, index, .. }) = self.sketch_point_at(p)
            && let Some(e) = sk.entities.get(entity as usize)
            && let Some(&at) = shapecraft_doc::constraints::points(e).get(index as usize)
            && !matches!(e, SketchEntity::Text { .. } | SketchEntity::Rectangle { .. })
        {
            let point = crate::workspace::tools::PointMove {
                sketch: sk.id,
                at,
                plane: sk.plane,
                base: sk.entities.clone(),
                constraints: sk.constraints.clone(),
                picked: shapecraft_doc::Element::Point { entity, index },
            };
            return Some(CurveDrag { start: at, point: Some(point), ..drag(entity, Grab::Point) });
        }
        // A rectangle's middle: the whole rectangle goes with it.
        if let Some(pk @ Pick::SketchCenter { entity, .. }) = self.sketch_point_at(p)
            && let Some(picked) = pk.point_element(sk)
            && let Some(at) = shapecraft_doc::constraints::point_of(&sk.entities, picked)
        {
            let point = crate::workspace::tools::PointMove {
                sketch: sk.id,
                at,
                plane: sk.plane,
                base: sk.entities.clone(),
                constraints: sk.constraints.clone(),
                picked,
            };
            return Some(CurveDrag { start: at, point: Some(point), ..drag(entity, Grab::Point) });
        }
        let (Pick::SketchEntity { sketch, entity }, _) = self.pick_at(p)? else { return None };
        if sketch != sk.id {
            return None;
        }
        let grab = match sk.entities.get(entity as usize)? {
            SketchEntity::Line { .. } => Grab::Side,
            SketchEntity::Circle { .. } => Grab::Rim,
            SketchEntity::Polygon { .. } | SketchEntity::Ellipse { .. } => Grab::Scale,
            _ => return None,
        };
        Some(drag(entity, grab))
    }

    /// A press and drag on a curve of the sketch being edited reshapes it (see the module notes). Returns whether
    /// the drag was this one's.
    pub(super) fn curve_drags(&mut self, ui: &Ui, resp: &egui::Response) -> bool {
        if self.refused_drag {
            self.refused_drag = resp.dragged() && !resp.drag_stopped();
            return true;
        }
        if self.curve_drag.is_none()
            && resp.drag_started_by(egui::PointerButton::Primary)
            && matches!(self.tool, Tool::Idle)
            && !self.visualizing
            && self.drawings.is_none()
            && !self.touch_drag
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some(mut drag) = self.grab_curve(origin)
        {
            if self.session.active_sketch().is_some_and(|sk| drag.grabs_locked_point(sk)) {
                // Said in the banner's place, as other refusals are.
                self.notice = Some(("Locked point can't be moved.".into(), self.now + 3.0));
                self.refused_drag = true;
                return true;
            }
            if drag.grab != Grab::Point {
                drag.start = self.grid_snapped(drag.start);
            }
            self.live_step = None;
            self.dim_edit = None;
            self.numeric = None;
            if drag.grab != Grab::Group {
                self.session.selection = vec![drag.pick()];
            }
            self.held_note = None;
            self.curve_drag = Some(drag);
        }
        let Some(drag) = self.curve_drag.clone() else { return false };
        if let Some(at) = ui.input(|i| i.pointer.interact_pos()).and_then(|p| self.on_sketch(p)) {
            // A point goes where the sketch's snaps put it (key points, curves, guide lines, the grid).
            let at = if drag.snaps_as_point() { self.sketch_cursor().unwrap_or(at) } else { self.grid_snapped(at) };
            let mut edits = match self.curve_drag.as_mut() {
                Some(d) if d.grab == Grab::Group => d.group_step(at),
                _ => drag.edits(at),
            };
            if matches!(drag.grab, Grab::Side | Grab::Corner(..)) {
                edits = self.about_held_center(&drag.base, drag.entity, edits);
            }
            let nothing = edits.is_empty();
            let mut params = json!({ "sketch": drag.sketch.0, "entities": edits, "keep_sizes": true });
            let picked = drag.pick();
            if resp.drag_stopped()
                && self.settings.auto_constrain
                && !nothing
                && drag.grab == Grab::Point
                && let Pick::SketchPoint { entity, index: index @ (0 | 1), .. } = picked
                && matches!(drag.base.get(entity as usize), Some(SketchEntity::Line { .. } | SketchEntity::Arc { .. }))
            {
                params["hold"] = json!([entity, index]);
                params["far"] = json!(self.snap_opts.distant_edges);
            }
            self.run_live("set_entity", params, nothing);
            let held = !nothing && self.session.doc.sketch(drag.sketch).is_none_or(|sk| unmoved(&drag.base, &sk.entities));
            self.held_note = held.then_some(self.session.revision);
            if drag.grab != Grab::Group {
                self.session.selection = vec![picked];
            }
        }
        if resp.drag_stopped() {
            self.curve_drag = None;
        }
        true
    }
}

impl Workspace {
    /// What Trim and Extend are asked: the curve and where on it, with its sketch when that isn't the open one.
    pub(super) fn on_curve_params(&self, sketch: ItemId, entity: u32, at: DVec2) -> serde_json::Value {
        let mut params = json!({ "entity": entity, "at": [at.x, at.y] });
        if Some(sketch) != self.session.active_sketch
            && let Some(map) = params.as_object_mut()
        {
            map.insert("sketch".into(), sketch.0.into());
        }
        params
    }

    /// Continuous trimming: with Trim running, a drag cuts away every piece of curve the pointer crosses,
    /// as a click would one by one; the whole drag is one undo step. Returns whether the drag was this one's.
    pub(super) fn trim_drags(&mut self, ui: &Ui, resp: &egui::Response) -> bool {
        if !matches!(self.tool, Tool::Trim { .. }) {
            self.trim_drag = None;
            return false;
        }
        if self.trim_drag.is_none()
            && resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            self.trim_drag = Some((origin, 0));
        }
        let Some((last, mut cut)) = self.trim_drag else { return false };
        let now = ui.input(|i| i.pointer.interact_pos()).unwrap_or(last);
        // Every few points along the way from last frame's spot, so a fast swipe doesn't skip a curve.
        let steps = ((now - last).length() / 3.0).ceil().max(1.0) as usize;
        let mut reached = last;
        for k in 0..=steps {
            let q = last + (now - last) * (k as f32 / steps as f32);
            let Some((Pick::SketchEntity { sketch, entity }, hit)) = self.pick_at(q) else { continue };
            let Some(at) = self.session.doc.sketch(sketch).map(|sk| sk.plane.to_local(hit)) else { continue };
            if self.run("trim", self.on_curve_params(sketch, entity, at)).is_some() {
                if cut > 0 {
                    self.session.join_last_step();
                }
                cut += 1;
                // The curves are numbered anew after a cut and picks catch up next frame: go on from here then.
                reached = q;
                break;
            }
            reached = q;
        }
        self.tool = Tool::Trim { target: None };
        // Once the button is up and the whole way has been walked, the drag is over.
        let down = ui.input(|i| i.pointer.primary_down());
        self.trim_drag = if !down && reached == now && !resp.dragged() { None } else { Some((reached, cut)) };
        let _ = resp.drag_stopped();
        true
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn rect() -> Vec<SketchEntity> {
        SketchEntity::rectangle_lines(DVec2::ZERO, DVec2::new(10.0, 6.0)).to_vec()
    }

    fn apply(base: &[SketchEntity], edits: &[serde_json::Value]) -> Vec<SketchEntity> {
        let mut out = base.to_vec();
        for e in edits {
            let k = e[0].as_u64().unwrap() as usize;
            out[k] = serde_json::from_value(e[1].clone()).unwrap();
        }
        out
    }

    fn frame(es: &[SketchEntity]) -> shapecraft_doc::RectFrame {
        shapecraft_doc::rectangle_frame(es, shapecraft_doc::rectangle_loop(es, 0).unwrap()).unwrap()
    }

    /// A rectangle's side pulled out 3: the rectangle is 3 wider and still a rectangle.
    #[test]
    fn a_side_slides_and_the_rectangle_stays_square() {
        let base = rect();
        // Line 1 is the right side (10,0)→(10,6).
        let d = CurveDrag {
            sketch: ItemId(1),
            entity: 1,
            base: base.clone(),
            constraints: Vec::new(),
            start: DVec2::new(10.0, 3.0),
            grab: Grab::Side,
            point: None,
            group: None,
            last_good: Vec::new(),
        };
        let out = apply(&base, &d.edits(DVec2::new(13.0, 4.0)));
        let f = frame(&out);
        assert!((f.width - 13.0).abs() < 1e-9 && (f.height - 6.0).abs() < 1e-9, "{f:?}");
        assert!(d.edits(DVec2::new(10.0, 5.0)).is_empty(), "along the side: nothing moves");
    }

    /// The top-right corner to (14, 9): the bottom-left one stays put and the sides stay square.
    #[test]
    fn a_corner_moves_with_the_opposite_one_held() {
        let base = rect();
        let lp = shapecraft_doc::rectangle_loop(&base, 0).unwrap();
        let k = frame(&base).corners().iter().position(|c| c.distance(DVec2::new(10.0, 6.0)) < 1e-9).unwrap();
        let d = CurveDrag {
            sketch: ItemId(1),
            entity: 0,
            base: base.clone(),
            constraints: Vec::new(),
            start: DVec2::new(10.0, 6.0),
            grab: Grab::Corner(lp, k),
            point: None,
            group: None,
            last_good: Vec::new(),
        };
        let out = apply(&base, &d.edits(DVec2::new(14.0, 9.0)));
        let f = frame(&out);
        assert!(f.origin.distance(DVec2::ZERO) < 1e-9 && (f.width - 14.0).abs() < 1e-9 && (f.height - 9.0).abs() < 1e-9, "{f:?}");
        assert!(d.edits(DVec2::new(0.0, 4.0)).is_empty(), "flat onto the held corner: refused");
    }

    /// A circle's rim pulled to 7 from its middle: radius 7. A pentagon pulled from 4 to 6 out: 1.5 times as big.
    #[test]
    fn a_rim_sets_the_radius_and_a_polygon_scales() {
        let base = vec![
            SketchEntity::Circle { center: DVec2::new(1.0, 1.0), radius: 3.0 },
            SketchEntity::Polygon { center: DVec2::ZERO, radius: 5.0, sides: 5, angle: 0.0, inner: false },
        ];
        let d = CurveDrag {
            sketch: ItemId(1),
            entity: 0,
            base: base.clone(),
            constraints: Vec::new(),
            start: DVec2::new(4.0, 1.0),
            grab: Grab::Rim,
            point: None,
            group: None,
            last_good: Vec::new(),
        };
        assert!(
            matches!(apply(&base, &d.edits(DVec2::new(8.0, 1.0)))[0], SketchEntity::Circle { radius, .. } if (radius - 7.0).abs() < 1e-9)
        );
        let d = CurveDrag {
            sketch: ItemId(1),
            entity: 1,
            base: base.clone(),
            constraints: Vec::new(),
            start: DVec2::new(-4.0, 0.0),
            grab: Grab::Scale,
            point: None,
            group: None,
            last_good: Vec::new(),
        };
        assert!(
            matches!(apply(&base, &d.edits(DVec2::new(-6.0, 0.0)))[1], SketchEntity::Polygon { radius, sides: 5, .. } if (radius - 7.5).abs() < 1e-9)
        );
    }

    /// A distance kept on line `entity`.
    fn kept_length(entity: u32) -> Constraint {
        Constraint::Distance { a: shapecraft_doc::Element::Segment { entity, index: 0 }, value: 1.0, along: Default::default(), spot: None }
    }

    /// `grab` on line or circle `entity` of `base`, from `start`, with `constraints` kept.
    fn held(base: &[SketchEntity], constraints: Vec<Constraint>, entity: u32, start: DVec2, grab: Grab) -> CurveDrag {
        CurveDrag {
            sketch: ItemId(1),
            entity,
            base: base.to_vec(),
            constraints,
            start,
            grab,
            point: None,
            group: None,
            last_good: Vec::new(),
        }
    }

    /// The width, height and origin of the rectangle after `edits`.
    fn sized(base: &[SketchEntity], edits: &[serde_json::Value]) -> (f64, f64, DVec2) {
        let f = frame(&apply(base, edits));
        (f.width, f.height, f.origin)
    }

    fn near(got: (f64, f64, DVec2), want: (f64, f64, DVec2)) -> bool {
        (got.0 - want.0).abs() < 1e-9 && (got.1 - want.1).abs() < 1e-9 && got.2.distance(want.2) < 1e-9
    }

    /// The top-right corner's grab for the 10 × 6 rectangle.
    fn top_right(base: &[SketchEntity]) -> Grab {
        let lp = shapecraft_doc::rectangle_loop(base, 0).unwrap();
        let k = frame(base).corners().iter().position(|c| c.distance(DVec2::new(10.0, 6.0)) < 1e-9).unwrap();
        Grab::Corner(lp, k)
    }

    /// The width kept (the bottom): the right side pulled out 3 moves the whole rectangle 3.
    #[test]
    fn a_side_across_a_kept_width_moves_the_rectangle() {
        let base = rect();
        let d = held(&base, vec![kept_length(0)], 1, DVec2::new(10.0, 3.0), Grab::Side);
        let got = sized(&base, &d.edits(DVec2::new(13.0, 3.0)));
        assert!(near(got, (10.0, 6.0, DVec2::new(3.0, 0.0))), "{got:?}");
    }

    #[test]
    fn a_side_with_both_sizes_kept_moves_the_rectangle() {
        let base = rect();
        let d = held(&base, vec![kept_length(0), kept_length(1)], 1, DVec2::new(10.0, 3.0), Grab::Side);
        let got = sized(&base, &d.edits(DVec2::new(13.0, 3.0)));
        assert!(near(got, (10.0, 6.0, DVec2::new(3.0, 0.0))), "{got:?}");
    }

    /// The left and right sides kept 10 apart.
    #[test]
    fn a_side_kept_apart_from_the_opposite_one_moves_the_rectangle() {
        let base = rect();
        let seg = |entity| shapecraft_doc::Element::Segment { entity, index: 0 };
        let gap = Constraint::PointDistance { a: seg(3), b: seg(1), value: 10.0, spot: None };
        let d = held(&base, vec![gap], 1, DVec2::new(10.0, 3.0), Grab::Side);
        let got = sized(&base, &d.edits(DVec2::new(13.0, 3.0)));
        assert!(near(got, (10.0, 6.0, DVec2::new(3.0, 0.0))), "{got:?}");
    }

    /// Only the height kept (the right side): pulling that side out still makes the rectangle wider.
    #[test]
    fn a_side_along_a_kept_height_still_stretches() {
        let base = rect();
        let d = held(&base, vec![kept_length(1)], 1, DVec2::new(10.0, 3.0), Grab::Side);
        let got = sized(&base, &d.edits(DVec2::new(13.0, 3.0)));
        assert!(near(got, (13.0, 6.0, DVec2::ZERO)), "{got:?}");
    }

    /// Only the height kept: the top-right corner to (14, 9) moves the rectangle up 3 and makes it 14 wide.
    #[test]
    fn a_corner_with_the_height_kept_moves_up_and_stretches_across() {
        let base = rect();
        let d = held(&base, vec![kept_length(1)], 0, DVec2::new(10.0, 6.0), top_right(&base));
        let got = sized(&base, &d.edits(DVec2::new(14.0, 9.0)));
        assert!(near(got, (14.0, 6.0, DVec2::new(0.0, 3.0))), "{got:?}");
    }

    #[test]
    fn a_corner_with_both_sizes_kept_moves_the_rectangle() {
        let base = rect();
        let d = held(&base, vec![kept_length(0), kept_length(1)], 0, DVec2::new(10.0, 6.0), top_right(&base));
        let got = sized(&base, &d.edits(DVec2::new(14.0, 9.0)));
        assert!(near(got, (10.0, 6.0, DVec2::new(4.0, 3.0))), "{got:?}");
    }

    /// Five curves dragged as one group from (10, 3) to (12, 4): each of them moves by (2, 1), none changes shape.
    #[test]
    fn a_group_grab_moves_every_member() {
        let mut base = rect();
        base.push(SketchEntity::Circle { center: DVec2::new(20.0, 3.0), radius: 2.0 });
        let mut d = CurveDrag {
            sketch: ItemId(1),
            entity: 1,
            base: base.clone(),
            constraints: Vec::new(),
            start: DVec2::new(10.0, 3.0),
            grab: Grab::Group,
            point: None,
            group: Some(((0..5).collect(), Vec::new())),
            last_good: Vec::new(),
        };
        let out = apply(&base, &d.group_step(DVec2::new(12.0, 4.0)));
        for (a, b) in base.iter().zip(&out) {
            let (pa, pb) = (shapecraft_doc::constraints::points(a), shapecraft_doc::constraints::points(b));
            assert!(pa.iter().zip(&pb).all(|(p, q)| (*q - *p).distance(DVec2::new(2.0, 1.0)) < 1e-9), "{a:?} → {b:?}");
        }
    }

    /// A rectangle hung from the origin by a 20 long line to its corner: the corner can go round the origin but not
    /// off that circle. Where it can't go, the group stays where it last could.
    #[test]
    fn a_group_stays_at_its_last_good_place_where_it_cant_go() {
        use shapecraft_doc::Element;
        let mut base = SketchEntity::rectangle_lines(DVec2::new(20.0, 0.0), DVec2::new(30.0, 6.0)).to_vec();
        base.push(SketchEntity::Line { a: DVec2::ZERO, b: DVec2::new(20.0, 0.0) });
        let p = |entity, index| Element::Point { entity, index };
        let mut cs: Vec<Constraint> = (0..4).map(|i| Constraint::Coincident { a: p(i, 1), b: p((i + 1) % 4, 0) }).collect();
        cs.push(Constraint::Coincident { a: p(4, 0), b: Element::Origin { u: 0, v: 0 } });
        cs.push(Constraint::Coincident { a: p(4, 1), b: p(0, 0) });
        cs.push(Constraint::Distance { a: Element::Segment { entity: 4, index: 0 }, value: 20.0, along: Default::default(), spot: None });
        let mut d = CurveDrag {
            sketch: ItemId(1),
            entity: 0,
            base: base.clone(),
            constraints: Vec::new(),
            start: DVec2::new(20.0, 0.0),
            grab: Grab::Group,
            point: None,
            group: Some(((0..4).collect(), cs)),
            last_good: Vec::new(),
        };
        let round = d.group_step(DVec2::new(0.0, 20.0));
        assert!(!round.is_empty(), "round the origin: it goes");
        assert_eq!(d.group_step(DVec2::new(5.0, 5.0)), round, "off the circle: it stays");
    }

    mod in_the_app {

        use egui::{Event, Rect, pos2, vec2};
        use glam::DVec2;
        use serde_json::json;
        use shapecraft_doc::{Pick, SketchEntity};

        use super::super::super::in_app::{button, drag, frame, pass, screen, sketch_with, tap, watch};
        use crate::workspace::Workspace;
        use crate::workspace::constraints::{POINT_BUTTON_BELOW, POINT_BUTTON_PAIR};

        fn on_body(primitive: serde_json::Value, distance: f64) -> (Workspace, egui::Context) {
            use glam::DVec3;
            use shapecraft_render::{Camera, StandardView};

            let mut s = shapecraft_engine::Session::new(std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Body edge snaps");
            s.execute("primitive", &primitive).unwrap();
            let body = s.doc.bodies[0].id;
            let inspected = s.execute("inspect", &json!({})).unwrap().value;
            let face = inspected["bodies"][0]["faces"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["normal"][2].as_f64().is_some_and(|z| z > 0.999))
                .unwrap()["face"]
                .clone();
            s.execute("sketch", &json!({"body": body.0, "face": face})).unwrap();
            let origin = s.active_sketch().unwrap().plane.origin;
            s.selection.clear();
            let mut ws = Workspace::new(s, crate::settings::Settings::default());
            ws.camera = Camera::standard(StandardView::Top, DVec3::new(0.0, 0.0, origin.z), distance);
            let ctx = egui::Context::default();
            frame(&ctx, &mut ws, Vec::new());
            (ws, ctx)
        }

        fn on_board() -> (Workspace, egui::Context) {
            on_body(json!({"kind": "box", "at": [0, 0, 0], "length": 400, "width": 200, "height": 20}), 850.0)
        }

        fn uv(ws: &Workspace, x: f64, y: f64) -> DVec2 {
            let plane = ws.sketch_plane().unwrap();
            plane.to_local(glam::DVec3::new(x, y, plane.origin.z))
        }

        #[test]
        fn the_pointer_snaps_along_a_body_edge() {
            let (mut ws, ctx) = on_board();
            let edge = uv(&ws, -200.0, 60.0);
            let near = screen(&ws, edge) + vec2(5.0, 0.0);
            frame(&ctx, &mut ws, vec![Event::PointerMoved(near)]);
            let snap = ws.sketch_snap().unwrap();
            assert!(snap.point && snap.body_edge.is_some() && snap.curve.is_none() && snap.p.distance(edge) < 1e-3, "{:?}", snap.p);

            ws.snap_opts.points_3d = false;
            assert!(ws.sketch_snap().unwrap().body_edge.is_none());
            ws.snap_opts.points_3d = true;

            let corner = uv(&ws, -200.0, 100.0);
            let near = screen(&ws, corner) + vec2(0.0, 5.0);
            frame(&ctx, &mut ws, vec![Event::PointerMoved(near)]);
            let snap = ws.sketch_snap().unwrap();
            assert_eq!(snap.p, corner);
            assert!(snap.body_edge.is_none());

            let a = uv(&ws, -200.0, 30.0);
            let b = uv(&ws, -200.0, 90.0);
            ws.session.execute("line", &json!({"a": a.to_array(), "b": b.to_array()})).unwrap();
            let near = screen(&ws, uv(&ws, -200.0, 45.0)) + vec2(4.0, 0.0);
            frame(&ctx, &mut ws, vec![Event::PointerMoved(near)]);
            let snap = ws.sketch_snap().unwrap();
            assert_eq!(snap.curve, Some(0));
            assert!(snap.body_edge.is_none());
        }

        #[test]
        fn a_rim_snaps_to_the_true_circle() {
            let (mut ws, ctx) = on_body(json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 10}), 75.0);
            let near = screen(&ws, uv(&ws, 12.12, 16.16));
            frame(&ctx, &mut ws, vec![Event::PointerMoved(near)]);
            let snap = ws.sketch_snap().unwrap();
            assert!(snap.body_edge.is_some() && (snap.p.distance(uv(&ws, 0.0, 0.0)) - 20.0).abs() < 1e-6, "{:?}", snap.p);
        }

        fn link_count(ws: &Workspace) -> usize {
            ws.session.active_sketch().unwrap().constraints.iter().filter(|c| c.on_body()).count()
        }

        #[test]
        fn drawing_and_dropping_link_only_with_auto_constraining() {
            for enabled in [false, true] {
                let (mut ws, ctx) = on_board();
                ws.settings.auto_constrain = enabled;
                let edge = uv(&ws, -200.0, 60.0);
                let a = uv(&ws, -125.0, 55.0);
                let b = uv(&ws, -50.0, 30.0);
                assert!(ws.add_line(edge, b));
                assert_eq!(link_count(&ws), usize::from(enabled));
                ws.session.execute("undo", &json!({})).unwrap();
                assert!(ws.session.active_sketch().unwrap().entities.is_empty());

                assert!(ws.add_line(a, b));
                ws.session.selection.clear();
                let from = screen(&ws, a);
                let to = screen(&ws, edge) + vec2(5.0, 0.0);
                drag(&ctx, &mut ws, from, to);
                assert_eq!(link_count(&ws), usize::from(enabled));
                ws.session.execute("undo", &json!({})).unwrap();
                let sk = ws.session.active_sketch().unwrap();
                assert_eq!(sk.entities, [SketchEntity::Line { a, b }]);
                assert_eq!(link_count(&ws), 0);
            }
        }

        #[test]
        fn dragging_a_rectangle_links_nothing() {
            for center in [false, true] {
                let (mut ws, ctx) = on_board();
                let a = uv(&ws, -150.0, 20.0);
                let b = uv(&ws, -110.0, 60.0);
                ws.session.execute("rectangle", &json!({"corner": a.to_array(), "opposite": b.to_array()})).unwrap();
                ws.session.selection.clear();
                let (x, y) = if center { (-130.0, 40.0) } else { (-150.0, 20.0) };
                let from = screen(&ws, uv(&ws, x, y));
                let to = screen(&ws, uv(&ws, x - 50.0, y));
                drag(&ctx, &mut ws, from, to);
                assert_eq!(link_count(&ws), 0);
                let sk = ws.session.active_sketch().unwrap();
                assert!(shapecraft_doc::rectangle_loop(&sk.entities, 0).is_some());
                assert!(
                    sk.entities
                        .iter()
                        .flat_map(shapecraft_doc::constraints::points)
                        .any(|p| { (sk.plane.to_world(p).x + 200.0).abs() < 1e-3 })
                );
            }
        }

        #[test]
        fn the_link_button_frees_only_that_end() {
            let (mut ws, ctx) = on_board();
            let a = uv(&ws, 0.0, 100.0);
            let b = uv(&ws, -200.0, -100.0);
            assert!(ws.add_line(a, b));
            let sketch = ws.session.active_sketch.unwrap();
            ws.session.selection = vec![shapecraft_doc::Pick::SketchEntity { sketch, entity: 0 }];
            assert_eq!(ws.constraint_badges().len(), 1);
            ws.session.selection = vec![shapecraft_doc::Pick::SketchPoint { sketch, entity: 0, index: 0 }];
            assert!(ws.constraint_applies("disconnect"));
            let button_at = pad_center(&ws, a, -POINT_BUTTON_PAIR);
            assert_eq!(ws.link_button().unwrap().0.center(), button_at);
            tap(&ctx, &mut ws, button_at);
            assert_eq!(link_count(&ws), 1);
            assert!(!ws.constraint_applies("disconnect"));
        }

        fn pad_center(ws: &Workspace, p: DVec2, dx: f32) -> egui::Pos2 {
            screen(ws, p) + vec2(dx, POINT_BUTTON_BELOW)
        }

        #[test]
        fn a_selected_point_shows_an_open_padlock_below_it() {
            let (mut ws, _ctx) = on_board();
            let b = uv(&ws, -50.0, -20.0);
            assert!(ws.add_line(uv(&ws, 50.0, 20.0), b));
            let sketch = ws.session.active_sketch.unwrap();
            ws.session.selection = vec![Pick::SketchPoint { sketch, entity: 0, index: 1 }];
            let (rect, _, _, locked) = ws.lock_button().unwrap();
            assert_eq!(rect.center(), pad_center(&ws, b, 0.0));
            assert!(!locked);
        }

        #[test]
        fn a_held_point_shows_link_left_and_padlock_right() {
            let (mut ws, sketch) = two_line_ends();
            let b = uv(&ws, -100.0, -100.0);
            ws.session.selection = vec![Pick::SketchPoint { sketch, entity: 0, index: 1 }];
            let link = ws.link_button().unwrap().0.center();
            let pad = ws.lock_button().unwrap().0.center();
            assert_eq!(link, pad_center(&ws, b, -POINT_BUTTON_PAIR));
            assert_eq!(pad, pad_center(&ws, b, POINT_BUTTON_PAIR));
        }

        #[test]
        fn a_rectangle_center_shows_the_padlock() {
            let (mut ws, _ctx) = on_board();
            let (a, b) = (uv(&ws, -150.0, 20.0), uv(&ws, -110.0, 60.0));
            ws.session.execute("rectangle", &json!({"corner": a.to_array(), "opposite": b.to_array()})).unwrap();
            let sketch = ws.session.active_sketch.unwrap();
            ws.session.selection = vec![Pick::SketchCenter { sketch, entity: 0 }];
            assert!(ws.lock_button().is_some());
        }

        #[test]
        fn the_padlock_locks_and_clears_the_selection() {
            let (mut ws, ctx) = on_board();
            let (a, b) = (uv(&ws, 0.0, 100.0), uv(&ws, -100.0, -100.0));
            assert!(ws.add_line(a, b));
            let sketch = ws.session.active_sketch.unwrap();
            ws.session.selection = vec![Pick::SketchPoint { sketch, entity: 0, index: 1 }];
            let at = ws.lock_button().unwrap().0.center();
            tap(&ctx, &mut ws, at);
            assert_eq!(lock_points(&ws), 1);
            assert!(ws.session.selection.is_empty());
        }

        #[test]
        fn the_padlock_unlocks_and_keeps_the_point_selected() {
            let (mut ws, ctx) = on_board();
            let (a, b) = (uv(&ws, 0.0, 100.0), uv(&ws, -100.0, -100.0));
            assert!(ws.add_line(a, b));
            let sketch = ws.session.active_sketch.unwrap();
            let picks = vec![Pick::SketchPoint { sketch, entity: 0, index: 1 }];
            ws.session.selection = picks.clone();
            ws.apply_constraint("lock");
            assert_eq!(lock_points(&ws), 1);
            let (rect, _, _, locked) = ws.lock_button().unwrap();
            assert!(locked);
            tap(&ctx, &mut ws, rect.center());
            assert_eq!(lock_points(&ws), 0);
            assert_eq!(ws.session.selection, picks);
            assert!(!ws.lock_button().unwrap().3);
        }

        #[test]
        fn hovering_the_padlock_shows_the_click_s_result() {
            use crate::icons::Icon;
            let icon = crate::workspace::constraints::padlock_icon;
            assert_eq!(icon(false, false), Icon::Unlock);
            assert_eq!(icon(false, true), Icon::Lock);
            assert_eq!(icon(true, false), Icon::Lock);
            assert_eq!(icon(true, true), Icon::Unlock);
        }

        #[test]
        fn two_selected_points_show_no_padlock() {
            let (mut ws, sketch) = two_line_ends();
            ws.session.selection =
                vec![Pick::SketchPoint { sketch, entity: 0, index: 0 }, Pick::SketchPoint { sketch, entity: 0, index: 1 }];
            assert!(ws.lock_button().is_none());
        }

        #[test]
        fn the_origin_gets_no_padlock_and_no_lock() {
            let (mut ws, sketch) = two_line_ends();
            ws.session.selection = vec![Pick::SketchOrigin { sketch }];
            assert!(ws.lock_button().is_none());
            assert!(!ws.constraint_applies("lock"));
        }

        #[test]
        fn a_corner_locked_through_one_line_reads_locked_through_the_other() {
            let (mut ws, _ctx) = on_board();
            let (a, m, c) = (uv(&ws, 0.0, 100.0), uv(&ws, -100.0, 0.0), uv(&ws, -200.0, 100.0));
            assert!(ws.add_line(a, m));
            assert!(ws.add_line(m, c));
            let sketch = ws.session.active_sketch.unwrap();
            ws.session.selection = vec![Pick::SketchPoint { sketch, entity: 0, index: 1 }];
            ws.apply_constraint("lock");
            ws.session.selection = vec![Pick::SketchPoint { sketch, entity: 1, index: 0 }];
            assert_eq!(ws.lock_button().map(|b| b.3), Some(true));
        }

        fn two_line_ends() -> (Workspace, shapecraft_doc::ItemId) {
            let (mut ws, _ctx) = on_board();
            let (a, b) = (uv(&ws, 0.0, 100.0), uv(&ws, -100.0, -100.0));
            assert!(ws.add_line(a, b));
            let sketch = ws.session.active_sketch.unwrap();
            (ws, sketch)
        }

        fn lock_points(ws: &Workspace) -> usize {
            let cs = &ws.session.active_sketch().unwrap().constraints;
            cs.iter().filter(|c| matches!(c, shapecraft_doc::constraints::Constraint::LockPoint { .. })).count()
        }

        #[test]
        fn lock_applies_to_a_picked_point() {
            let (mut ws, sketch) = two_line_ends();
            ws.session.selection = vec![Pick::SketchPoint { sketch, entity: 0, index: 0 }];
            assert!(ws.constraint_applies("lock"));
            ws.session.selection.clear();
            assert!(!ws.constraint_applies("lock"));
        }

        #[test]
        fn a_locked_point_shows_no_badge() {
            let (mut ws, sketch) = two_line_ends();
            ws.settings.always_show_constraints = true;
            ws.session.selection = vec![Pick::SketchPoint { sketch, entity: 0, index: 0 }];
            ws.apply_constraint("lock");
            assert_eq!(lock_points(&ws), 1);
            assert!(ws.constraint_badges().iter().all(|b| !matches!(b.3, shapecraft_doc::constraints::Constraint::LockPoint { .. })));
        }

        #[test]
        fn mixed_points_read_lock_and_lock_the_rest() {
            let (mut ws, sketch) = two_line_ends();
            ws.session.selection = vec![Pick::SketchPoint { sketch, entity: 0, index: 0 }];
            ws.apply_constraint("lock");
            assert_eq!(lock_points(&ws), 1);
            assert!(ws.picked_all_locked());
            ws.session.selection =
                vec![Pick::SketchPoint { sketch, entity: 0, index: 0 }, Pick::SketchPoint { sketch, entity: 0, index: 1 }];
            assert!(!ws.picked_all_locked());
            let picks = ws.session.selection.clone();
            ws.apply_constraint("lock");
            assert_eq!(lock_points(&ws), 2);
            assert!(ws.picked_all_locked());
            assert_eq!(ws.session.selection, picks);
        }

        #[test]
        fn all_locked_points_and_curves_unlock_together() {
            let (mut ws, sketch) = two_line_ends();
            ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }, Pick::SketchPoint { sketch, entity: 0, index: 1 }];
            ws.apply_constraint("lock");
            assert!(ws.picked_all_locked());
            let locked = ws.session.active_sketch().unwrap().constraints.clone();
            let picks = ws.session.selection.clone();
            ws.apply_constraint("lock");
            assert!(!ws.picked_all_locked());
            assert_eq!(lock_points(&ws), 0);
            assert!(
                !ws.session
                    .active_sketch()
                    .unwrap()
                    .constraints
                    .iter()
                    .any(|c| matches!(c, shapecraft_doc::constraints::Constraint::Lock { .. }))
            );
            assert_eq!(ws.session.selection, picks);
            ws.session.execute("undo", &json!({})).unwrap();
            assert_eq!(ws.session.active_sketch().unwrap().constraints, locked);
        }

        #[test]
        fn body_link_marks_show_after_drawing_and_dropping() {
            let (mut ws, ctx) = on_board();
            let a = uv(&ws, 0.0, 100.0);
            let b = uv(&ws, -125.0, 30.0);
            assert!(ws.add_line(a, b));
            ws.session.selection.clear();
            assert!(matches!(ws.constraint_badges().as_slice(), [(_, _, _, shapecraft_doc::Constraint::Midpoint { .. })]));
            let from = screen(&ws, b);
            let to = screen(&ws, uv(&ws, -200.0, 60.0));
            drag(&ctx, &mut ws, from, to);
            assert!(
                ws.constraint_badges().into_iter().any(|(_, _, _, c)| {
                    matches!(c, shapecraft_doc::Constraint::Coincident { b: shapecraft_doc::Element::BodyEdge { .. }, .. })
                }),
                "the dropped link has a badge"
            );
        }

        #[test]
        fn the_link_button_waits_for_the_drag() {
            let (mut ws, ctx) = on_board();
            let a = uv(&ws, -200.0, 60.0);
            let b = uv(&ws, -125.0, 35.0);
            assert!(ws.add_line(a, b));
            let from = screen(&ws, a);
            let to = screen(&ws, uv(&ws, -200.0, 35.0));
            watch(&ctx, &mut ws, from, to, |ws, phase| {
                assert_eq!(ws.link_button().is_some(), phase == "release", "{phase}");
            });
            assert_eq!(link_count(&ws), 1);
        }

        fn rect_and_circle() -> (Workspace, egui::Context) {
            sketch_with(&[
                json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}]),
                json!(["circle", {"center": [30, 8], "radius": 3}]),
            ])
        }

        /// How far each point of each curve went, from `before` to `after`.
        fn shifts(before: &[SketchEntity], after: &[SketchEntity]) -> Vec<DVec2> {
            before
                .iter()
                .zip(after)
                .flat_map(|(a, b)| {
                    let (pa, pb) = (shapecraft_doc::constraints::points(a), shapecraft_doc::constraints::points(b));
                    pa.into_iter().zip(pb).map(|(p, q)| q - p).collect::<Vec<_>>()
                })
                .collect()
        }

        #[test]
        fn dragging_one_of_several_selected_curves_moves_them_all_and_keeps_the_selection() {
            let (mut ws, ctx) = rect_and_circle();
            let sketch = ws.session.active_sketch.unwrap();
            let n = ws.session.active_sketch().unwrap().entities.len() as u32;
            ws.session.selection = (0..n).map(|entity| Pick::SketchEntity { sketch, entity }).collect();
            let before = ws.session.active_sketch().unwrap().entities.clone();
            let (from, to) = (screen(&ws, DVec2::new(16.0, 8.0)), screen(&ws, DVec2::new(20.0, 10.0)));
            drag(&ctx, &mut ws, from, to);
            let after = ws.session.active_sketch().unwrap().entities.clone();
            let d = shifts(&before, &after);
            assert!(d[0].length() > 1.0, "it moved: {d:?}");
            assert!(d.iter().all(|x| x.distance(d[0]) < 1e-6), "every point by the same offset: {d:?}");
            assert_eq!(ws.session.selection.len(), n as usize, "{:?}", ws.session.selection);
            ws.session.execute("undo", &json!({})).unwrap();
            assert_eq!(ws.session.active_sketch().unwrap().entities, before, "one undo step");
        }

        #[test]
        fn dragging_an_unselected_curve_still_reshapes_it_alone() {
            let (mut ws, ctx) = rect_and_circle();
            let sketch = ws.session.active_sketch.unwrap();
            let sk = ws.session.active_sketch().unwrap();
            let circle = sk.entities.iter().position(|e| matches!(e, SketchEntity::Circle { .. })).unwrap() as u32;
            let right =
                sk.entities.iter().position(|e| matches!(e, SketchEntity::Line { a, b } if a.x == 16.0 && b.x == 16.0)).unwrap() as u32;
            let left =
                sk.entities.iter().position(|e| matches!(e, SketchEntity::Line { a, b } if a.x == 4.0 && b.x == 4.0)).unwrap() as u32;
            ws.session.selection = vec![Pick::SketchEntity { sketch, entity: circle }, Pick::SketchEntity { sketch, entity: left }];
            let before = ws.session.active_sketch().unwrap().entities.clone();
            let (from, to) = (screen(&ws, DVec2::new(16.0, 8.0)), screen(&ws, DVec2::new(20.0, 8.0)));
            drag(&ctx, &mut ws, from, to);
            let after = &ws.session.active_sketch().unwrap().entities;
            assert_eq!(after[circle as usize], before[circle as usize], "the circle stays");
            assert_eq!(after[left as usize], before[left as usize], "the left side stays");
            assert!(matches!(after[right as usize], SketchEntity::Line { a, .. } if a.x > 17.0), "{:?}", after[right as usize]);
            assert_eq!(ws.session.selection, vec![Pick::SketchEntity { sketch, entity: right }]);
        }

        #[test]
        fn the_link_button_hides_during_area_selection() {
            let (mut ws, ctx) = on_board();
            let a = uv(&ws, -200.0, 60.0);
            let b = uv(&ws, -125.0, 35.0);
            assert!(ws.add_line(a, b));
            ws.session.selection =
                vec![shapecraft_doc::Pick::SketchPoint { sketch: ws.session.active_sketch.unwrap(), entity: 0, index: 0 }];
            assert!(ws.link_button().is_some());
            let from = screen(&ws, uv(&ws, 50.0, -20.0));
            let to = screen(&ws, uv(&ws, 110.0, -60.0));
            watch(&ctx, &mut ws, from, to, |ws, phase| {
                if ws.area.is_some() {
                    assert!(ws.link_button().is_none(), "{phase}");
                }
            });
        }

        #[test]
        fn a_rectangle_side_can_be_dimensioned_from_a_body_edge() {
            for body_first in [false, true] {
                let (mut ws, ctx) = on_board();
                let a = uv(&ws, -100.0, -100.0);
                let b = uv(&ws, -40.0, -20.0);
                ws.session.execute("rectangle", &json!({"corner": a.to_array(), "opposite": b.to_array()})).unwrap();
                let sketch_side = screen(&ws, uv(&ws, -100.0, -63.0));
                let body_edge = screen(&ws, uv(&ws, -200.0, 17.0));
                let side = ws.pick_at(sketch_side).unwrap().0;
                let edge = ws.pick_at(body_edge).unwrap().0;
                assert!(matches!(side, shapecraft_doc::Pick::SketchEntity { .. }));
                assert!(matches!(edge, shapecraft_doc::Pick::Edge { .. }));
                ws.session.selection = if body_first { vec![edge, side] } else { vec![side, edge] };
                frame(&ctx, &mut ws, Vec::new());
                let dims = ws.point_dims();
                let [dim] = dims.as_slice() else { panic!("expected one edge-to-edge dimension, got {}", dims.len()) };
                assert!(dim.live && (dim.value - 100.0).abs() < 1e-6);
                assert!(ws.entity_dims().is_empty());
                use crate::workspace::viewport::dimensions::{DimEdit, DimKind};
                ws.apply_dim(
                    DimEdit { sketch: dim.sketch, entity: u32::MAX, kind: DimKind::PointDistance, other: None, pair: Some((dim.a, dim.b)) },
                    85.0,
                );
                let dims = ws.point_dims();
                let [dim] = dims.as_slice() else { panic!("expected one kept dimension, got {}", dims.len()) };
                assert!(!dim.live && (dim.value - 85.0).abs() < 1e-5, "{}", dim.value);
                assert!(ws.session.selection.is_empty());
            }
        }

        #[test]
        fn visible_body_edges_win_over_other_sketches_at_every_zoom() {
            use glam::DVec3;
            use shapecraft_doc::Pick;
            use shapecraft_render::{Camera, StandardView};

            let (mut ws, ctx) = on_body(json!({"kind": "box", "at": [0, 0, 0], "length": 400, "width": 200, "height": 200}), 1400.0);
            ws.session.execute("exit_sketching", &json!({})).unwrap();
            ws.session.execute("sketch", &json!({"origin": [0, 100, 100], "normal": [0, 1, 0]})).unwrap();
            ws.session.execute("rectangle", &json!({"corner": [-200, -100], "opposite": [200, 100]})).unwrap();
            ws.session.execute("exit_sketching", &json!({})).unwrap();
            ws.session.execute("sketch", &json!({"origin": [0, -100, 100], "normal": [0, -1, 0]})).unwrap();
            ws.session.execute("rectangle", &json!({"corner": [-60, -40], "opposite": [60, 40]})).unwrap();
            ws.session.selection.clear();

            for distance in [1180.0, 1500.0, 2200.0] {
                ws.camera = Camera::standard(StandardView::Front, DVec3::new(0.0, -100.0, 100.0), distance);
                ws.camera.yaw = 0.052;
                frame(&ctx, &mut ws, Vec::new());
                for at in [
                    DVec3::new(-200.0, -100.0, 60.0),
                    DVec3::new(200.0, -100.0, 80.0),
                    DVec3::new(90.0, -100.0, 200.0),
                    DVec3::new(-80.0, -100.0, 0.0),
                ] {
                    let cursor = ws.to_screen(at).unwrap();
                    let picked = ws.pick_at(cursor);
                    assert!(
                        matches!(picked, Some((Pick::Edge { .. }, hit)) if hit.distance(at) < 1e-3),
                        "{distance}: {at:?} picked {picked:?}"
                    );
                }
            }

            let sk = ws.session.active_sketch.unwrap();
            ws.session.execute("line", &json!({"a": [-140, -100], "b": [-30, -100], "hold": false})).unwrap();
            let cursor = ws.to_screen(DVec3::new(-80.0, -100.0, 0.0)).unwrap();
            assert!(matches!(ws.pick_at(cursor), Some((Pick::SketchEntity { sketch, entity: 4 }, _)) if sketch == sk));
        }

        #[test]
        fn concentric_lights_up_for_a_picked_hole_rim_at_every_zoom() {
            use glam::DVec3;
            use shapecraft_doc::{Pick, SketchPlane};
            use shapecraft_render::{Camera, StandardView};

            let (mut ws, ctx) = on_body(json!({"kind": "box", "at": [0, 0, 0], "length": 400, "width": 200, "height": 20}), 1400.0);
            ws.session.execute("exit_sketching", &json!({})).unwrap();
            ws.session
                .execute("primitive", &json!({"kind": "cylinder", "at": [50, 0, -5], "diameter": 10, "height": 40, "result": "subtract"}))
                .unwrap();
            ws.session.execute("sketch", &json!({"origin": [0, 0, 20], "normal": [0, 0, 1], "x_dir": [1, 0, 0]})).unwrap();
            ws.session.execute("circle", &json!({"center": [-100, 0], "radius": 20})).unwrap();
            let sketch = ws.session.active_sketch.unwrap();
            for distance in [300.0, 1400.0, 2200.0] {
                ws.camera = Camera::standard(StandardView::Top, DVec3::new(0.0, 0.0, 20.0), distance);
                frame(&ctx, &mut ws, Vec::new());
                let rim = ws.to_screen(DVec3::new(55.0, 0.0, 20.0)).unwrap();
                let Some((Pick::Edge { body, edge }, _)) = ws.pick_at(rim) else { panic!("{distance}: no edge at the rim") };
                ws.session.selection = vec![Pick::Edge { body, edge }, Pick::SketchEntity { sketch, entity: 0 }];
                assert!(ws.constraint_applies("concentric"), "{distance}");
                assert!(ws.constraint_applies("equal") && ws.constraint_applies("tangent"), "{distance}");
                assert!(!ws.constraint_applies("parallel") && !ws.constraint_applies("symmetry"), "{distance}");
            }
            // An edge off the plane (the board's bottom rim) counts for nothing.
            let body = ws.session.doc.bodies[0].id;
            let floor = SketchPlane { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Y };
            let bottom = shapecraft_engine::links::body_edges_on(&ws.session, &ws.session.doc.bodies, &floor)[0].edge;
            ws.session.selection = vec![Pick::Edge { body, edge: bottom }, Pick::SketchEntity { sketch, entity: 0 }];
            assert!(!ws.constraint_applies("concentric"));
        }

        #[test]
        fn the_concentric_chip_centers_a_circle_on_a_picked_hole_rim() {
            use glam::DVec3;
            use shapecraft_doc::{Constraint, Pick, SketchEntity};
            use shapecraft_render::{Camera, StandardView};

            let (mut ws, ctx) = on_body(json!({"kind": "box", "at": [0, 0, 0], "length": 400, "width": 200, "height": 20}), 1400.0);
            ws.session.execute("exit_sketching", &json!({})).unwrap();
            ws.session
                .execute("primitive", &json!({"kind": "cylinder", "at": [50, 0, -5], "diameter": 10, "height": 40, "result": "subtract"}))
                .unwrap();
            ws.session.execute("sketch", &json!({"origin": [0, 0, 20], "normal": [0, 0, 1], "x_dir": [1, 0, 0]})).unwrap();
            ws.session.execute("circle", &json!({"center": [-100, 0], "radius": 20})).unwrap();
            let sketch = ws.session.active_sketch.unwrap();
            ws.camera = Camera::standard(StandardView::Top, DVec3::new(0.0, 0.0, 20.0), 1400.0);
            frame(&ctx, &mut ws, Vec::new());
            let rim = ws.to_screen(DVec3::new(55.0, 0.0, 20.0)).unwrap();
            let Some((Pick::Edge { body, edge }, _)) = ws.pick_at(rim) else { panic!("no edge at the rim") };
            ws.session.selection = vec![Pick::Edge { body, edge }, Pick::SketchEntity { sketch, entity: 0 }];
            ws.apply_constraint("concentric");
            let sk = ws.session.active_sketch().unwrap();
            assert!(sk.constraints.iter().any(|c| matches!(c, Constraint::Concentric { .. })), "{:?}", sk.constraints);
            assert!(matches!(sk.entities[0], SketchEntity::Circle { center, .. } if center.distance(glam::DVec2::new(50.0, 0.0)) < 1e-5));
        }

        /// Body edges keep the look they have outside a sketch, hovered and picked; a side picked with one counts as two edges.
        #[test]
        fn a_body_edge_on_the_sketch_plane_keeps_its_own_look() {
            use glam::DVec3;
            use shapecraft_doc::Pick;
            use shapecraft_render::Overlay;

            let (mut ws, ctx) = on_body(json!({"kind": "box", "at": [0, 0, 0], "length": 400, "width": 200, "height": 20}), 1400.0);
            ws.session.execute("line", &json!({"a": [0, 0], "b": [0, 50]})).unwrap();
            frame(&ctx, &mut ws, Vec::new());
            let side = ws.to_screen(DVec3::new(200.0, 0.0, 20.0)).unwrap();
            let Some((edge @ Pick::Edge { .. }, _)) = ws.pick_at(side) else { panic!("no edge") };
            let lines = |ws: &Workspace| ws.overlays().iter().filter(|o| matches!(o, Overlay::Line { .. })).count();
            let before = lines(&ws);
            ws.hover = Some(edge);
            assert_eq!(lines(&ws), before);
            let sketch = ws.session.active_sketch.unwrap();
            ws.session.selection = vec![edge, Pick::SketchEntity { sketch, entity: 0 }];
            assert_eq!(ws.session.selection_summary().as_deref(), Some("2 edges"));
        }

        /// The rectangle line 0 belongs to: its width, height and middle.
        fn rect_of(ws: &Workspace) -> (f64, f64, DVec2) {
            let es = &ws.session.active_sketch().unwrap().entities;
            let f = shapecraft_doc::rectangle_frame(es, shapecraft_doc::rectangle_loop(es, 0).unwrap()).unwrap();
            let [p0, _, p2, _] = f.corners();
            (f.width, f.height, (p0 + p2) / 2.0)
        }

        /// The origin and a rectangle's middle are picked by a click (⇧ adds), and Coincident joins them.
        #[test]
        fn clicking_the_origin_or_a_center_picks_it() {
            use shapecraft_doc::Pick;
            let (mut ws, ctx) = sketch_with(&[json!(["rectangle", {"center": [10, 8], "size": [12, 8]}])]);
            let at = screen(&ws, DVec2::ZERO);
            tap(&ctx, &mut ws, at);
            assert!(matches!(ws.session.selection.as_slice(), [Pick::SketchOrigin { .. }]), "{:?}", ws.session.selection);
            // Half a second on (egui steps 1/60 s a frame here), so this isn't a double-click; ⇧ held.
            for _ in 0..30 {
                frame(&ctx, &mut ws, Vec::new());
            }
            let c = screen(&ws, DVec2::new(10.0, 8.0));
            let shift = egui::Modifiers::SHIFT;
            for events in [
                vec![Event::ModifiersChanged(shift), Event::PointerMoved(c)],
                vec![Event::PointerButton { pos: c, button: egui::PointerButton::Primary, pressed: true, modifiers: shift }],
                vec![Event::PointerButton { pos: c, button: egui::PointerButton::Primary, pressed: false, modifiers: shift }],
                vec![Event::ModifiersChanged(egui::Modifiers::NONE)],
            ] {
                frame(&ctx, &mut ws, events);
            }
            assert!(
                matches!(ws.session.selection.as_slice(), [Pick::SketchOrigin { .. }, Pick::SketchCenter { entity: 0, .. }]),
                "{:?}",
                ws.session.selection
            );
            ws.run("constrain", json!({"kind": "coincident"})).unwrap();
            let (w, h, m) = rect_of(&ws);
            assert!((w - 12.0).abs() < 1e-6 && (h - 8.0).abs() < 1e-6 && m.length() < 1e-6, "{w} × {h} at {m}");
        }

        /// A rectangle's middle drags the whole rectangle, which stays one; the middle shows picked meanwhile.
        #[test]
        fn dragging_a_rectangles_center_moves_the_rectangle() {
            use shapecraft_doc::Pick;
            let (mut ws, ctx) = sketch_with(&[json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}])]);
            let (from, to) = (screen(&ws, DVec2::new(10.0, 8.0)), screen(&ws, DVec2::new(14.3, 11.2)));
            frame(&ctx, &mut ws, vec![Event::PointerMoved(from)]);
            frame(&ctx, &mut ws, vec![button(from, true)]);
            for k in 1..=8 {
                frame(&ctx, &mut ws, vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
            }
            assert!(matches!(ws.session.selection.as_slice(), [Pick::SketchCenter { entity: 0, .. }]), "{:?}", ws.session.selection);
            frame(&ctx, &mut ws, vec![button(to, false)]);
            frame(&ctx, &mut ws, Vec::new());
            let (w, h, m) = rect_of(&ws);
            assert!((w - 12.0).abs() < 1e-6 && (h - 8.0).abs() < 1e-6, "{w} × {h}");
            // Under the pointer, or on the grid point beside it (as a dragged point snaps).
            assert!(m.distance(DVec2::new(14.3, 11.2)) < 0.5, "middle at {m}");
            assert!(m.distance(DVec2::new(10.0, 8.0)) > 4.0, "it moved: {m}");
        }

        /// Review: Auto-constraining off reaches the slot too (it draws through the same path).
        #[test]
        fn a_slot_from_the_origin_is_not_held_with_auto_constraining_off() {
            let (mut ws, _ctx) = sketch_with(&[]);
            ws.settings.auto_constrain = false;
            ws.run("slot", json!({"a": [0, 0], "b": [20, 0], "radius": 3})).unwrap();
            let sk = ws.session.active_sketch().unwrap();
            assert!(
                !sk.constraints.iter().any(|c| c.elements().iter().any(|e| matches!(e, shapecraft_doc::Element::Origin { .. }))),
                "{:?}",
                sk.constraints
            );
        }

        /// Review: big sketches don't look for rectangle middles under the pointer (every line against every
        /// line), as their middles' snaps don't (`rectangle_centers`).
        #[test]
        fn big_sketches_skip_the_rectangle_middle_hit_test() {
            let mut shapes = vec![json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}])];
            for k in 0..400 {
                shapes.push(json!(["line", {"a": [100 + k, 50], "b": [100 + k, 60]}]));
            }
            let (ws, _ctx) = sketch_with(&shapes);
            assert!(ws.session.active_sketch().unwrap().entities.len() > 400);
            let c = screen(&ws, DVec2::new(10.0, 8.0));
            assert!(!matches!(ws.sketch_point_at(c), Some(shapecraft_doc::Pick::SketchCenter { .. })));
        }

        /// The start's X shows from a rectangle's first click until it's finished or given up, and not after.
        #[test]
        fn the_start_mark_shows_while_a_rectangle_is_drawn() {
            use crate::workspace::tools::Tool;
            let (mut ws, _ctx) = sketch_with(&[json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}])]);
            let p = DVec2::new(-8.0, -6.0);
            assert_eq!(ws.start_mark(), None, "a finished rectangle has none");
            ws.tool = Tool::Rectangle { first: None };
            assert_eq!(ws.start_mark(), None);
            ws.tool = Tool::Rectangle { first: Some(p) };
            assert_eq!(ws.start_mark(), Some(p));
            ws.add_rectangle(p, DVec2::new(-2.0, -1.0));
            assert_eq!(ws.start_mark(), None, "finished");
            for b in [None, Some(DVec2::ZERO)] {
                ws.tool = Tool::Rect3 { a: Some(p), b };
                assert_eq!(ws.start_mark(), Some(p));
            }
            ws.tool = Tool::Idle;
            assert_eq!(ws.start_mark(), None, "given up");
        }

        /// Dragging a rectangle's center shows that rectangle's start, moving along; a side or a corner shows none.
        #[test]
        fn the_start_mark_shows_while_a_rectangles_center_is_dragged() {
            // (where it's grabbed, whether the X shows, whether the starts are kept)
            for (grab, shows, recorded) in [
                (DVec2::new(10.0, 8.0), true, true),
                (DVec2::new(10.0, 8.0), false, false), // saved before starts were recorded
                (DVec2::new(16.0, 6.0), false, true),  // a side, off its middle
                (DVec2::new(16.0, 12.0), false, true), // a corner
            ] {
                let (mut ws, ctx) = sketch_with(&[
                    json!(["rectangle", {"center": [-10, -8], "size": [8, 6]}]),
                    json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}]),
                ]);
                if !recorded {
                    let id = ws.session.active_sketch.unwrap();
                    ws.session.doc.sketch_mut(id).unwrap().starts.clear();
                }
                let (from, to) = (screen(&ws, grab), screen(&ws, grab + DVec2::new(4.0, 3.0)));
                frame(&ctx, &mut ws, vec![Event::PointerMoved(from)]);
                frame(&ctx, &mut ws, vec![button(from, true)]);
                for k in 1..=8 {
                    frame(&ctx, &mut ws, vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
                }
                assert!(ws.curve_drag.is_some(), "{grab} is being dragged");
                let mark = ws.start_mark();
                assert_eq!(mark.is_some(), shows, "{grab}, recorded {recorded}: {mark:?}");
                if let Some(m) = mark {
                    // The second rectangle's first corner, carried along with it.
                    assert!(m.distance(DVec2::new(8.0, 7.0)) < 0.5, "{m}");
                }
                frame(&ctx, &mut ws, vec![button(to, false)]);
                frame(&ctx, &mut ws, Vec::new());
                assert_eq!(ws.start_mark(), None, "let go");
            }
        }

        /// The orange ring marks a rectangle's middle under the pointer; while it's dragged the start's X shows there.
        #[test]
        fn the_center_ring_gives_way_to_the_start_mark_in_a_drag() {
            let (mut ws, ctx) = sketch_with(&[json!(["rectangle", {"center": [10, 8], "size": [12, 8]}])]);
            let rings = |ws: &mut Workspace, events: Vec<Event>| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
                out.textures_delta.clear();
                let orange = crate::theme::c(0xfaa84b);
                out.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Circle(c) if c.radius == 9.0 && c.fill == orange)).count()
            };
            let at = screen(&ws, DVec2::new(10.0, 8.0));
            rings(&mut ws, vec![Event::PointerMoved(at)]);
            assert_eq!(rings(&mut ws, Vec::new()), 1, "hovered");
            rings(&mut ws, vec![button(at, true)]);
            for k in 1..=8 {
                rings(&mut ws, vec![Event::PointerMoved(at + vec2(8.0, 5.0) * k as f32)]);
            }
            assert!(ws.start_mark().is_some(), "dragged");
            assert_eq!(rings(&mut ws, Vec::new()), 0, "the ring would cover the X");
        }

        /// A rectangle held at the origin by its middle grows both ways: what is dragged stays under the pointer.
        #[test]
        fn a_rectangle_centered_on_the_origin_follows_the_pointer() {
            let centered = || sketch_with(&[json!(["rectangle", {"center": [0, 0], "size": [20, 12]}])]);
            let check = |ws: &Workspace, size: DVec2, what: &str| {
                let (w, h, m) = rect_of(ws);
                assert!((w - size.x).abs() < 0.5 && (h - size.y).abs() < 0.5 && m.length() < 1e-6, "{what}: {w} × {h} at {m}");
            };
            for (what, from, to, size) in [
                ("side", DVec2::new(10.0, 3.0), DVec2::new(16.0, 3.0), DVec2::new(32.0, 12.0)),
                ("corner", DVec2::new(10.0, 6.0), DVec2::new(16.0, 11.0), DVec2::new(32.0, 22.0)),
            ] {
                let (mut ws, ctx) = centered();
                let (from, to) = (screen(&ws, from), screen(&ws, to));
                drag(&ctx, &mut ws, from, to);
                check(&ws, size, what);
            }
            // The picked side's own arrow: that side goes as far as on a rectangle nothing holds.
            let right_side = |anchor: bool| {
                let (mut ws, ctx) = sketch_with(&[json!(["rectangle", {"center": [0, 0], "size": [20, 12], "anchor": anchor}])]);
                let sk = ws.session.active_sketch().unwrap();
                let k = sk.entities.iter().position(|e| matches!(e, SketchEntity::Line { a, b } if a.x > 9.0 && b.x > 9.0)).unwrap();
                ws.session.selection = vec![shapecraft_doc::Pick::SketchEntity { sketch: sk.id, entity: k as u32 }];
                frame(&ctx, &mut ws, Vec::new());
                let arrow = ws.side_handle().unwrap().2;
                let by = screen(&ws, DVec2::new(6.0, 0.0)) - screen(&ws, DVec2::ZERO);
                drag(&ctx, &mut ws, arrow, arrow + by);
                let (w, _, m) = rect_of(&ws);
                (m.x + w / 2.0, m)
            };
            let ((free, _), (held, m)) = (right_side(false), right_side(true));
            assert!(free > 14.0, "the arrow was dragged: {free}");
            assert!((held - free).abs() < 1e-6 && m.length() < 1e-6, "arrow: {held} held, {free} free, middle {m}");
        }

        /// A rectangle drawn from its middle away from the origin keeps that when a size is typed, typed again or dragged,
        /// and after a rebuild; one drawn from a corner still grows from there.
        #[test]
        fn a_rectangle_drawn_from_its_center_stays_centered() {
            use crate::workspace::viewport::dimensions::{DimEdit, DimKind};
            let at = DVec2::new(30.0, 15.0);
            let (mut ws, ctx) = sketch_with(&[json!(["rectangle", {"center": [30, 15], "size": [20, 12]}])]);
            let size = |ws: &Workspace| {
                let (w, h, m) = rect_of(ws);
                assert!(m.distance(at) < 1e-6, "{w} × {h} at {m}");
                (w, h)
            };
            for (kind, value) in [(DimKind::Width, 50.0), (DimKind::Length, 34.0), (DimKind::Height, 6.0), (DimKind::Height, 18.0)] {
                let sk = ws.session.active_sketch().unwrap();
                let level = |e: &SketchEntity| matches!(e, SketchEntity::Line { a, b } if (a.y - b.y).abs() < 1e-9);
                let side = sk.entities.iter().position(|e| level(e) == (kind != DimKind::Height)).unwrap();
                let edit = DimEdit { sketch: sk.id, entity: side as u32, kind, other: None, pair: None };
                ws.set_dim(edit, value);
                let (w, h) = size(&ws);
                let got = if kind == DimKind::Height { h } else { w };
                assert!((got - value).abs() < 1e-6, "{kind:?}: {got}");
            }
            let (from, to) = (screen(&ws, at + DVec2::new(17.0, 4.0)), screen(&ws, at + DVec2::new(20.0, 4.0)));
            ws.session.selection.clear();
            drag(&ctx, &mut ws, from, to);
            size(&ws);

            let (mut ws, _) = sketch_with(&[json!(["rectangle", {"corner": [0, 0], "opposite": [20, 12]}])]);
            let sketch = ws.session.active_sketch.unwrap();
            ws.set_dim(DimEdit { sketch, entity: 0, kind: DimKind::Width, other: None, pair: None }, 50.0);
            ws.set_dim(DimEdit { sketch, entity: 1, kind: DimKind::Height, other: None, pair: None }, 30.0);
            let (w, h, m) = rect_of(&ws);
            assert!((w - 50.0).abs() < 1e-6 && (h - 30.0).abs() < 1e-6 && m.distance(DVec2::new(25.0, 15.0)) < 1e-6, "{w} × {h} at {m}");
        }

        /// A line drawn from the origin keeps its end grabbable there.
        #[test]
        fn a_point_on_the_origin_wins_the_click() {
            use shapecraft_doc::Pick;
            let (mut ws, ctx) = sketch_with(&[json!(["line", {"a": [0, 0], "b": [10, 0]}])]);
            let at = screen(&ws, DVec2::ZERO);
            tap(&ctx, &mut ws, at);
            assert!(
                matches!(ws.session.selection.as_slice(), [Pick::SketchPoint { entity: 0, index: 0, .. }]),
                "{:?}",
                ws.session.selection
            );
        }

        /// A center rectangle started on the origin is held there by its middle, unless Auto-constraining is off.
        /// Its first click is its middle (the Center variant passes it on as such).
        #[test]
        fn a_center_rectangle_drawn_from_the_origin_is_anchored_unless_auto_constraining_is_off() {
            use shapecraft_doc::{Constraint, Element};
            for auto in [true, false] {
                let (mut ws, _ctx) = sketch_with(&[]);
                ws.settings.auto_constrain = auto;
                ws.variants.insert("Rectangle".into(), 0);
                // The tool's second click (the field beside the cursor takes raw test clicks).
                ws.add_rectangle(DVec2::ZERO, DVec2::new(20.0, 15.0));
                let sk = ws.session.active_sketch().unwrap();
                assert_eq!(sk.entities.len(), 4, "{:?}", sk.entities);
                let held = sk
                    .constraints
                    .iter()
                    .any(|c| matches!(c, Constraint::Coincident { a: Element::Center { .. }, b: Element::Origin { .. } }));
                let any_origin = sk.constraints.iter().any(|c| c.elements().iter().any(|e| matches!(e, Element::Origin { .. })));
                assert_eq!((held, any_origin), (auto, auto), "auto {auto}: {:?}", sk.constraints);
            }
        }

        /// #87: a press on a circle's rim and a drag outward makes it bigger, in one step, with no selection box.
        #[test]
        fn dragging_a_circles_rim_resizes_it() {
            let (mut ws, ctx) = sketch_with(&[json!(["circle", {"center": [0, 0], "radius": 10}])]);
            let (rim, out) = (screen(&ws, DVec2::new(10.0, 0.0)), screen(&ws, DVec2::new(15.0, 0.0)));
            drag(&ctx, &mut ws, rim, out);
            let sk = ws.session.active_sketch().unwrap();
            let Some(SketchEntity::Circle { radius, .. }) = sk.entities.first() else { panic!("{:?}", sk.entities) };
            assert!((radius - 15.0).abs() < 1.0, "radius {radius}");
            assert!(ws.area.is_none() && ws.curve_drag.is_none(), "no selection box, and the drag is over");
            // One step: a single undo puts it back.
            let _ = ws.run("undo", json!({}));
            let Some(SketchEntity::Circle { radius, .. }) = ws.session.active_sketch().unwrap().entities.first() else { panic!() };
            assert!((radius - 10.0).abs() < 1e-9, "undone in one: {radius}");
        }

        /// #87: a rectangle's side dragged out moves that side; its free corner dragged moves the corner.
        #[test]
        fn dragging_a_rectangles_side_and_corner_reshapes_it() {
            let (mut ws, ctx) = sketch_with(&[json!(["rectangle", {"corner": [0, 0], "opposite": [20, 10]}])]);
            let (a, b) = (screen(&ws, DVec2::new(20.0, 5.0)), screen(&ws, DVec2::new(25.0, 6.0)));
            drag(&ctx, &mut ws, a, b);
            let es = ws.session.active_sketch().unwrap().entities.clone();
            let f = shapecraft_doc::rectangle_frame(&es, shapecraft_doc::rectangle_loop(&es, 0).unwrap()).unwrap();
            assert!((f.width - 25.0).abs() < 1.0 && (f.height - 10.0).abs() < 1e-6, "{f:?}");
            let (a, b) = (screen(&ws, DVec2::new(25.0, 10.0)), screen(&ws, DVec2::new(30.0, 15.0)));
            drag(&ctx, &mut ws, a, b);
            let es = ws.session.active_sketch().unwrap().entities.clone();
            let f = shapecraft_doc::rectangle_frame(&es, shapecraft_doc::rectangle_loop(&es, 0).unwrap()).unwrap();
            assert!((f.width - 30.0).abs() < 1.0 && (f.height - 15.0).abs() < 1.0, "{f:?}");
        }

        /// A rectangle's corner dragged over the opposite side: the offset's copy stays outside it, or inside.
        #[test]
        fn a_corner_dragged_across_keeps_the_offset() {
            for d in [1.5, -1.5] {
                let (mut ws, ctx) = sketch_with(&[
                    json!(["rectangle", {"corner": [-5, -6], "opposite": [15, 6]}]),
                    json!(["offset_edge", {"entities": [0, 1, 2, 3], "distance": d, "dimension": true}]),
                ]);
                let (a, b) = (screen(&ws, DVec2::new(15.0, 6.0)), screen(&ws, DVec2::new(-18.0, 7.0)));
                frame(&ctx, &mut ws, vec![Event::PointerMoved(a)]);
                frame(&ctx, &mut ws, vec![button(a, true)]);
                for k in 1..=20 {
                    frame(&ctx, &mut ws, vec![Event::PointerMoved(a + (b - a) * (k as f32 / 20.0))]);
                }
                frame(&ctx, &mut ws, vec![button(b, false)]);
                frame(&ctx, &mut ws, Vec::new());
                let es = ws.session.active_sketch().unwrap().entities.clone();
                let bounds = |es: &[SketchEntity]| {
                    let points: Vec<DVec2> = es.iter().flat_map(|e| e.outline()).collect();
                    points.iter().fold((points[0], points[0]), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
                };
                let ((lo, hi), (low, high)) = (bounds(&es[..4]), bounds(&es[4..]));
                assert!(lo.distance(DVec2::new(-18.0, -6.0)) < 1.0 && (hi.x + 5.0).abs() < 1e-6, "it follows the pointer: {lo} {hi}");
                assert!(low.distance(lo - d) < 1e-5 && high.distance(hi + d) < 1e-5, "{d}: {low} {high}");
            }
        }

        /// #107, #110: a loose line's end drags, and the line meeting it there follows; the point shows picked.
        #[test]
        fn dragging_a_shared_end_moves_both_lines() {
            let (mut ws, ctx) = sketch_with(&[json!(["line", {"a": [0, 0], "b": [10, 0]}]), json!(["line", {"a": [10, 0], "b": [10, 8]}])]);
            let (a, b) = (screen(&ws, DVec2::new(10.0, 0.0)), screen(&ws, DVec2::new(14.3, 3.2)));
            frame(&ctx, &mut ws, vec![Event::PointerMoved(a)]);
            frame(&ctx, &mut ws, vec![button(a, true)]);
            for k in 1..=8 {
                frame(&ctx, &mut ws, vec![Event::PointerMoved(a + (b - a) * (k as f32 / 8.0))]);
            }
            assert!(ws.area.is_none(), "no selection box");
            assert!(matches!(ws.session.selection.as_slice(), [shapecraft_doc::Pick::SketchPoint { entity: 0, index: 1, .. }]));
            frame(&ctx, &mut ws, vec![button(b, false)]);
            frame(&ctx, &mut ws, Vec::new());
            let es = ws.session.active_sketch().unwrap().entities.clone();
            let (SketchEntity::Line { a: a0, b: b0 }, SketchEntity::Line { a: a1, b: b1 }) = (&es[0], &es[1]) else { panic!("{es:?}") };
            assert!(a0.distance(DVec2::ZERO) < 1e-9 && b1.distance(DVec2::new(10.0, 8.0)) < 1e-9, "the far ends stay: {es:?}");
            assert!(b0.distance(*a1) < 1e-9 && b0.distance(DVec2::new(14.3, 3.2)) < 1.0, "the shared end moved: {es:?}");
            let _ = ws.run("undo", json!({}));
            let es = ws.session.active_sketch().unwrap().entities.clone();
            assert!(matches!(es[0], SketchEntity::Line { b, .. } if b.distance(DVec2::new(10.0, 0.0)) < 1e-9), "one undo: {es:?}");
        }

        /// #107: an end dragged near another curve's end lands exactly on it (snapping stays on while dragging),
        /// and never on its own old spot.
        #[test]
        fn a_dragged_end_snaps_to_other_points() {
            let (mut ws, ctx) = sketch_with(&[json!(["line", {"a": [2, 1], "b": [10, 1]}]), json!(["line", {"a": [20, 6], "b": [30, 6]}])]);
            let (from, to) = (screen(&ws, DVec2::new(10.0, 1.0)), screen(&ws, DVec2::new(20.15, 6.1)));
            drag(&ctx, &mut ws, from, to);
            for _ in 0..4 {
                frame(&ctx, &mut ws, vec![Event::PointerMoved(to)]);
            }
            let es = ws.session.active_sketch().unwrap().entities.clone();
            assert!(matches!(es[0], SketchEntity::Line { b, .. } if b.distance(DVec2::new(20.0, 6.0)) < 1e-9), "{es:?}");
            // A small nudge isn't swallowed by the point's own old position.
            let (from, to) = (screen(&ws, DVec2::new(2.0, 1.0)), screen(&ws, DVec2::new(2.0, -7.0)));
            drag(&ctx, &mut ws, from, to);
            let es = ws.session.active_sketch().unwrap().entities.clone();
            assert!(matches!(es[0], SketchEntity::Line { a, .. } if a.distance(DVec2::new(2.0, -7.0)) < 1.0), "{es:?}");
        }

        /// #107: a circle's centre carries the circle; a line grabbed in its middle still slides.
        #[test]
        fn a_centre_carries_its_circle_and_a_middle_slides_the_line() {
            let (mut ws, ctx) =
                sketch_with(&[json!(["circle", {"center": [3, 2], "radius": 5}]), json!(["line", {"a": [20, 0], "b": [30, 0]}])]);
            let (from, to) = (screen(&ws, DVec2::new(3.0, 2.0)), screen(&ws, DVec2::new(-8.0, 9.0)));
            drag(&ctx, &mut ws, from, to);
            let es = ws.session.active_sketch().unwrap().entities.clone();
            let SketchEntity::Circle { center, radius } = es[0] else { panic!("{es:?}") };
            assert!(center.distance(DVec2::new(-8.0, 9.0)) < 1.0 && (radius - 5.0).abs() < 1e-9, "{es:?}");
            let (from, to) = (screen(&ws, DVec2::new(25.0, 0.0)), screen(&ws, DVec2::new(25.0, 4.0)));
            drag(&ctx, &mut ws, from, to);
            let es = ws.session.active_sketch().unwrap().entities.clone();
            let SketchEntity::Line { a, b } = es[1] else { panic!("{es:?}") };
            assert!((a.y - 4.0).abs() < 1.0 && (a.y - b.y).abs() < 1e-9 && (b.x - a.x - 10.0).abs() < 1e-9, "slid: {es:?}");
        }

        /// #110: a tool started while the pointer rests in the view (a pen lifted off the menu leaves it there)
        /// doesn't aim at that spot until the pointer moves; a press aims at once.
        #[test]
        fn a_new_tool_waits_for_the_pointer_to_move() {
            let (mut ws, ctx) = sketch_with(&[]);
            let rest = screen(&ws, DVec2::new(5.0, 5.0));
            frame(&ctx, &mut ws, vec![Event::PointerMoved(rest)]);
            ws.start_tool(crate::workspace::toolbar::ToolKind::Line);
            for _ in 0..3 {
                frame(&ctx, &mut ws, Vec::new());
            }
            assert!(ws.cursor.is_none(), "no point at the stale spot");
            frame(&ctx, &mut ws, vec![Event::PointerMoved(rest + egui::vec2(12.0, 0.0))]);
            assert!(ws.cursor.is_some(), "aimed once it moves");
            ws.start_tool(crate::workspace::toolbar::ToolKind::Line);
            frame(&ctx, &mut ws, Vec::new());
            frame(&ctx, &mut ws, vec![button(rest + egui::vec2(12.0, 0.0), true)]);
            assert!(ws.cursor.is_some(), "a press aims at once");
            frame(&ctx, &mut ws, vec![button(rest + egui::vec2(12.0, 0.0), false)]);
        }

        /// Continuous trimming: with Trim running, a drag across two lines cuts the crossed piece of each, in
        /// one undo step.
        #[test]
        fn a_trim_drag_cuts_every_piece_it_crosses() {
            let (mut ws, ctx) = sketch_with(&[
                json!(["line", {"a": [-30, 0], "b": [30, 0]}]),
                json!(["line", {"a": [-15, -15], "b": [-15, 15]}]),
                json!(["line", {"a": [15, -15], "b": [15, 15]}]),
            ]);
            ws.settings.animate_camera = false;
            ws.standard_view(shapecraft_render::StandardView::Top);
            ws.start_tool(crate::workspace::toolbar::ToolKind::Trim);
            // The panels beside the view settle first, so that the drag starts clear of their buttons.
            pass(&ctx, &mut ws, 1.0);
            for _ in 0..3 {
                frame(&ctx, &mut ws, Vec::new());
            }
            let depth = ws.session.undo_depth();
            let (from, to) = (screen(&ws, DVec2::new(-20.0, 8.0)), screen(&ws, DVec2::new(20.0, 8.0)));
            drag(&ctx, &mut ws, from, to);
            for _ in 0..4 {
                frame(&ctx, &mut ws, vec![Event::PointerMoved(to)]);
            }
            let es = ws.session.active_sketch().unwrap().entities.clone();
            let tops =
                es.iter().filter(|e| matches!(e, SketchEntity::Line { a, b } if (a.x - b.x).abs() < 1e-9 && a.y.max(b.y) > 3.0)).count();
            assert_eq!(tops, 0, "both upper pieces are gone: {es:?}");
            assert_eq!(es.len(), 3, "{es:?}");
            assert!(matches!(ws.tool, crate::workspace::tools::Tool::Trim { .. }), "Trim keeps running");
            assert_eq!(ws.session.undo_depth(), depth + 1, "one undo step");
        }

        /// #176: Trim cuts a shown sketch's curve with no sketch open, and with another sketch open.
        #[test]
        fn trim_reaches_the_curves_of_a_sketch_that_isnt_open() {
            use crate::workspace::tools::Tool;
            for other in [false, true] {
                let (mut ws, ctx) =
                    sketch_with(&[json!(["line", {"a": [-30, 0], "b": [30, 0]}]), json!(["line", {"a": [0, -15], "b": [0, 15]}])]);
                let first = ws.session.active_sketch.unwrap();
                ws.session.execute("exit_sketching", &json!({})).unwrap();
                if other {
                    ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
                }
                let open = ws.session.active_sketch;
                ws.settings.animate_camera = false;
                ws.standard_view(shapecraft_render::StandardView::Top);
                ws.start_tool(crate::workspace::toolbar::ToolKind::Trim);
                for _ in 0..3 {
                    frame(&ctx, &mut ws, Vec::new());
                }
                let at = ws.to_screen(ws.session.doc.sketch(first).unwrap().plane.to_world(DVec2::new(8.0, 0.0))).unwrap();
                frame(&ctx, &mut ws, vec![Event::PointerMoved(at + egui::vec2(0.0, 20.0))]);
                frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
                assert!(matches!(ws.tool, Tool::Trim { target: Some((s, 0, _)) } if s == first), "{other} {:?}", ws.tool);
                frame(&ctx, &mut ws, vec![button(at, true)]);
                frame(&ctx, &mut ws, vec![button(at, false)]);
                let es = &ws.session.doc.sketch(first).unwrap().entities;
                assert!(es.iter().any(|e| matches!(e, SketchEntity::Line { b, .. } if b.length() < 1e-9)), "{es:?}");
                assert_eq!(ws.session.active_sketch, open);
                assert!(matches!(ws.tool, Tool::Trim { .. }), "Trim keeps running");
            }
        }

        /// Nothing else lights up while a curve is dragged, whichever way it goes.
        #[test]
        fn nothing_is_hovered_while_a_curve_is_dragged() {
            let rect = json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}]);
            let circle = json!(["circle", {"center": [10, 8], "radius": 6}]);
            for (what, shape, from, to) in [
                ("side in", &rect, DVec2::new(16.0, 6.0), DVec2::new(9.0, 6.0)),
                ("side out", &rect, DVec2::new(16.0, 6.0), DVec2::new(24.0, 6.0)),
                ("corner in", &rect, DVec2::new(16.0, 12.0), DVec2::new(9.0, 8.0)),
                ("corner out", &rect, DVec2::new(16.0, 12.0), DVec2::new(24.0, 18.0)),
                ("rim in", &circle, DVec2::new(16.0, 8.0), DVec2::new(13.0, 8.0)),
            ] {
                let (mut ws, ctx) = sketch_with(std::slice::from_ref(shape));
                let (from, to) = (screen(&ws, from), screen(&ws, to));
                let mut dragged = 0;
                watch(&ctx, &mut ws, from, to, |ws, when| {
                    if ws.curve_drag.is_some() || when == "release" {
                        dragged += 1;
                        assert_eq!(ws.hover, None, "{what}, {when}");
                    }
                });
                assert!(dragged > 5, "{what} was dragged: {dragged}");
            }
        }

        /// The rectangle (4, 4) to (16, 12) with nothing picked, and its right side (x = 16).
        fn rect_and_right_side() -> (Workspace, egui::Context, shapecraft_doc::Pick) {
            let (ws, ctx) = sketch_with(&[json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}])]);
            let sk = ws.session.active_sketch().unwrap();
            let k = sk.entities.iter().position(|e| matches!(e, SketchEntity::Line { a, b } if a.x > 15.0 && b.x > 15.0)).unwrap();
            let side = shapecraft_doc::Pick::SketchEntity { sketch: sk.id, entity: k as u32 };
            (ws, ctx, side)
        }

        /// Nor while a picked side is pushed by its arrow.
        #[test]
        fn nothing_is_hovered_while_a_sides_arrow_is_dragged() {
            let (mut ws, ctx, side) = rect_and_right_side();
            ws.session.selection = vec![side];
            frame(&ctx, &mut ws, Vec::new());
            let arrow = ws.side_handle().unwrap().2;
            let by = screen(&ws, DVec2::new(-7.0, 0.0)) - screen(&ws, DVec2::ZERO);
            let mut dragged = 0;
            watch(&ctx, &mut ws, arrow, arrow + by, |ws, when| {
                if ws.side_drag.is_some() || when == "release" {
                    dragged += 1;
                    assert_eq!(ws.hover, None, "{when}");
                }
            });
            assert!(dragged > 5, "the arrow was dragged: {dragged}");
        }

        /// What is lit at the press stays lit until the press turns into a drag or ends.
        #[test]
        fn a_press_holds_what_is_lit() {
            use shapecraft_doc::Pick;
            let (mut ws, ctx, side) = rect_and_right_side();
            // Straight into the rectangle from its right side, on screen.
            let (a, b) = (screen(&ws, DVec2::new(16.0, 6.0)), screen(&ws, DVec2::new(16.0, 7.0)));
            let n = vec2(-(b - a).y, (b - a).x).normalized();
            let n = if n.dot(screen(&ws, DVec2::new(10.0, 6.0)) - a) < 0.0 { -n } else { n };
            let (at, on) = (a + n * 5.0, a + n * 9.0);
            frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
            assert_eq!(ws.hover, Some(side), "lit 5 px off");
            frame(&ctx, &mut ws, vec![button(at, true)]);
            frame(&ctx, &mut ws, vec![Event::PointerMoved(on)]);
            assert!(ws.curve_drag.is_none(), "4 px is no drag yet");
            assert_eq!(ws.hover, Some(side), "still lit 9 px off");
            frame(&ctx, &mut ws, vec![button(on, false)]);
            frame(&ctx, &mut ws, Vec::new());
            assert!(matches!(ws.hover, Some(Pick::Region { .. })), "let go: {:?}", ws.hover);
        }

        /// A click whose pointer slips a little on the way up picks what was lit, not what it slipped onto.
        #[test]
        fn a_click_that_slips_picks_what_was_lit() {
            // (The left side and a left corner: the right ones lie under the right column's labels here.)
            for (what, on, to) in
                [("side", DVec2::new(4.0, 6.0), DVec2::new(10.0, 6.0)), ("corner", DVec2::new(4.0, 4.0), DVec2::new(10.0, 10.0))]
            {
                let (mut ws, ctx, _) = rect_and_right_side();
                ws.settings.animate_camera = false;
                ws.standard_view(shapecraft_render::StandardView::Top);
                frame(&ctx, &mut ws, Vec::new());
                let a = screen(&ws, on);
                let n = (screen(&ws, to) - a).normalized();
                let (at, up) = (a + n * 5.0, a + n * 10.0);
                frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
                let lit = ws.hover.unwrap();
                assert_ne!(ws.pick_at(up).map(|(p, _)| p), Some(lit), "{what}: something else is there");
                assert_eq!(ws.line_end_of(lit).is_some(), what == "corner", "{what}: {lit:?}");
                frame(&ctx, &mut ws, vec![button(at, true)]);
                frame(&ctx, &mut ws, vec![Event::PointerMoved(up)]);
                frame(&ctx, &mut ws, vec![button(up, false)]);
                assert_eq!(ws.session.selection, [lit], "{what}");
            }
        }

        /// A press and release with no drag picks as before, and the hover goes on after it.
        #[test]
        fn a_click_still_picks_the_side_under_it() {
            use shapecraft_doc::Pick;
            let (mut ws, ctx, _) = rect_and_right_side();
            // The left side: the right one lies under the right column's labels here, which take the click.
            let (at, inside) = (screen(&ws, DVec2::new(4.0, 6.0)), screen(&ws, DVec2::new(8.0, 6.0)));
            let (side, _) = ws.pick_at(at).unwrap();
            assert!(matches!(side, Pick::SketchEntity { .. }), "{side:?}");
            tap(&ctx, &mut ws, at);
            assert_eq!(ws.session.selection, [side]);
            frame(&ctx, &mut ws, vec![Event::PointerMoved(inside)]);
            assert!(matches!(ws.hover, Some(Pick::Region { .. })), "{:?}", ws.hover);
        }

        /// "Endpoint" names the corner under the pointer, but not while it's dragged (as observed).
        #[test]
        fn the_point_label_hides_during_a_drag() {
            let (mut ws, ctx, _) = rect_and_right_side();
            let labels = |ws: &mut Workspace, events: Vec<Event>| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
                out.textures_delta.clear();
                out.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Endpoint")).count()
            };
            let at = screen(&ws, DVec2::new(16.0, 12.0));
            labels(&mut ws, vec![Event::PointerMoved(at)]);
            assert_eq!(labels(&mut ws, Vec::new()), 1, "hovered");
            labels(&mut ws, vec![button(at, true)]);
            for k in 1..=8 {
                labels(&mut ws, vec![Event::PointerMoved(at + vec2(5.0, 3.0) * k as f32)]);
            }
            assert!(ws.curve_drag.is_some());
            assert_eq!(labels(&mut ws, Vec::new()), 0, "dragged");
        }

        /// A dragged corner is what's picked, on every frame and after it's let go, even past the corner across from it.
        #[test]
        fn dragging_a_corner_picks_only_that_corner() {
            use shapecraft_doc::Pick;
            let corners = [DVec2::new(4.0, 4.0), DVec2::new(16.0, 4.0), DVec2::new(16.0, 12.0), DVec2::new(4.0, 12.0)];
            for from in corners {
                // A little way, and 2 past the corner across (landing right on it is refused).
                let across = DVec2::new(20.0, 16.0) - from;
                for to in [from + DVec2::new(3.0, 2.0), across + (across - from).signum() * 2.0] {
                    let (mut ws, ctx) = sketch_with(&[json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}])]);
                    let (a, b) = (screen(&ws, from), screen(&ws, to));
                    let check = |ws: &Workspace, when: &str| {
                        let [pk @ Pick::SketchPoint { .. }] = ws.session.selection[..] else {
                            panic!("{from} {when}: {:?}", ws.session.selection)
                        };
                        ws.line_end_of(pk).unwrap()
                    };
                    watch(&ctx, &mut ws, a, b, |ws, when| {
                        if ws.curve_drag.is_some() {
                            check(ws, when);
                            assert!(ws.side_handle().is_none(), "no side's arrow");
                        }
                    });
                    frame(&ctx, &mut ws, Vec::new());
                    let at = check(&ws, "after");
                    assert!(at.distance(to) < 1.0, "the picked corner is where it was let go: {at}, not {to}");
                }
            }
        }

        /// Another line ending at the corner: still one point, and it goes with the drag.
        #[test]
        fn a_corner_shared_with_another_line_picks_one_point() {
            let (mut ws, ctx) = sketch_with(&[
                json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}]),
                json!(["line", {"a": [16, 12], "b": [22, 18]}]),
            ]);
            let to = DVec2::new(13.0, 10.0);
            let (a, b) = (screen(&ws, DVec2::new(16.0, 12.0)), screen(&ws, to));
            drag(&ctx, &mut ws, a, b);
            let [pk] = ws.session.selection[..] else { panic!("{:?}", ws.session.selection) };
            let at = ws.line_end_of(pk).unwrap();
            assert!(at.distance(to) < 1.0, "{at}");
        }

        /// A corner under the pointer lights up itself, not one of the sides meeting there; a side does off its ends.
        #[test]
        fn hovering_a_corner_lights_the_corner() {
            use shapecraft_doc::Pick;
            let (mut ws, ctx) = sketch_with(&[
                json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}]),
                json!(["circle", {"center": [-8, -6], "radius": 4}]),
            ]);
            let mut hover = |p: DVec2| {
                let at = screen(&ws, p);
                frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
                (ws.hover, ws.hover.and_then(|h| ws.line_end_of(h)))
            };
            for c in [DVec2::new(4.0, 4.0), DVec2::new(16.0, 4.0), DVec2::new(16.0, 12.0), DVec2::new(4.0, 12.0)] {
                let (pick, at) = hover(c);
                assert!(at.is_some_and(|at| at.distance(c) < 1e-9), "{c}: {pick:?}");
            }
            let (side, _) = hover(DVec2::new(4.0, 6.5));
            assert!(matches!(side, Some(Pick::SketchEntity { .. })), "{side:?}");
            let (middle, _) = hover(DVec2::new(-8.0, -6.0));
            assert!(!matches!(middle, Some(Pick::SketchPoint { .. })), "a circle's middle: {middle:?}");
        }

        /// A locked corner under the pointer shows green; a free one keeps the hover blue.
        #[test]
        fn a_hovered_locked_point_overlay_is_green() {
            let (mut ws, ctx) = sketch_with(&[json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}])]);
            lock_corner(&mut ws, DVec2::new(16.0, 12.0));
            let dot_at = |ws: &mut Workspace, p: DVec2| {
                let at = screen(ws, p);
                frame(&ctx, ws, vec![Event::PointerMoved(at)]);
                ws.overlays().into_iter().find_map(|o| match o {
                    shapecraft_render::Overlay::PickedPoint { color, .. } => Some(color),
                    _ => None,
                })
            };
            assert_eq!(dot_at(&mut ws, DVec2::new(16.0, 12.0)), Some(shapecraft_render::Rgba::hex(0x2ecd05)));
            assert_eq!(dot_at(&mut ws, DVec2::new(4.0, 4.0)), Some(shapecraft_render::Rgba::hex(0x2e68ff)));
        }

        /// A selected locked corner is drawn without the soft disc; a free one keeps it.
        #[test]
        fn a_selected_locked_point_overlay_has_no_halo() {
            let (mut ws, ctx) = sketch_with(&[json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}])]);
            lock_corner(&mut ws, DVec2::new(16.0, 12.0));
            let mut locked_of = |p: DVec2| {
                let at = screen(&ws, p);
                frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
                ws.session.selection = vec![ws.hover.unwrap()];
                ws.overlays().into_iter().find_map(|o| match o {
                    shapecraft_render::Overlay::PickedPoint { locked, .. } => Some(locked),
                    _ => None,
                })
            };
            assert_eq!(locked_of(DVec2::new(16.0, 12.0)), Some(true));
            assert_eq!(locked_of(DVec2::new(4.0, 4.0)), Some(false));
        }

        /// Locks the rectangle corner at `at`.
        fn lock_corner(ws: &mut Workspace, at: DVec2) {
            let sk = ws.session.active_sketch().unwrap();
            let (entity, index, _) = sk
                .entities
                .iter()
                .enumerate()
                .find_map(|(i, e)| {
                    let pts = shapecraft_doc::constraints::points(e);
                    pts.iter().position(|p| p.distance(at) < 1e-9).map(|k| (i as u32, k as u32, ()))
                })
                .unwrap();
            let id = sk.id;
            let el = shapecraft_doc::Element::Point { entity, index };
            let lock = shapecraft_doc::constraints::lock_point(&ws.session.active_sketch().unwrap().entities, el).unwrap();
            ws.session.doc.sketch_mut(id).unwrap().constraints.push(lock);
        }

        /// The corner's orange disc: hovered, dragged and once let go, and drawn once.
        #[test]
        fn a_corner_shows_the_orange_disc() {
            let (mut ws, ctx, _) = rect_and_right_side();
            let discs = |ws: &mut Workspace, events: Vec<Event>| {
                frame(&ctx, ws, events);
                ws.overlays().iter().filter(|o| matches!(o, shapecraft_render::Overlay::PickedPoint { .. })).count()
            };
            assert_eq!(discs(&mut ws, Vec::new()), 0, "nothing hovered or picked");
            let at = screen(&ws, DVec2::new(16.0, 12.0));
            assert_eq!(discs(&mut ws, vec![Event::PointerMoved(at)]), 1, "hovered");
            discs(&mut ws, vec![button(at, true)]);
            let mut end = at;
            for k in 1..=8 {
                end = at + vec2(5.0, 3.0) * k as f32;
                discs(&mut ws, vec![Event::PointerMoved(end)]);
            }
            assert!(ws.curve_drag.is_some());
            assert_eq!(discs(&mut ws, Vec::new()), 1, "dragged");
            discs(&mut ws, vec![button(end, false)]);
            assert_eq!(discs(&mut ws, Vec::new()), 1, "let go, the pointer still on it");
        }

        /// A picked corner shows the width and the height along the two sides meeting there, outside the rectangle, from
        /// above and from below.
        #[test]
        fn a_picked_corner_shows_the_sizes_beside_it() {
            use crate::workspace::viewport::dimensions::DimKind;
            use shapecraft_render::StandardView;
            let (lo, hi) = (DVec2::new(4.0, 4.0), DVec2::new(16.0, 12.0));
            for view in [StandardView::Top, StandardView::Bottom] {
                for corner in [lo, DVec2::new(hi.x, lo.y), hi, DVec2::new(lo.x, hi.y)] {
                    let (mut ws, ctx) = sketch_with(&[json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}])]);
                    ws.settings.animate_camera = false;
                    ws.standard_view(view);
                    frame(&ctx, &mut ws, Vec::new());
                    let (at, middle) = (screen(&ws, corner), screen(&ws, (lo + hi) / 2.0));
                    ws.session.selection = vec![ws.line_end_at(at).unwrap()];
                    let dims = ws.entity_dims();
                    assert_eq!(dims.len(), 2, "{view:?} {corner}: the width and the height");
                    for (kind, value) in [(DimKind::Width, 12.0), (DimKind::Height, 8.0)] {
                        let d = dims.iter().find(|d| d.kind == kind).unwrap();
                        let line = match d.line {
                            crate::workspace::viewport::dimensions::DimLine::Linear(line) => Some(line),
                            _ => None,
                        }
                        .unwrap();
                        let [a, b] = line.ends;
                        let side = a + (b - a) * 0.5;
                        assert!((d.value - value).abs() < 1e-9);
                        assert!(a.distance(at) < 0.5 || b.distance(at) < 0.5, "{view:?} {corner} {kind:?}: on a side meeting there");
                        assert!(d.label.distance(middle) > side.distance(middle) + 60.0, "{view:?} {corner} {kind:?}: outside");
                    }
                }
            }
        }

        /// The sides a picked rectangle's width and height are shown on. Drawn from two corners, sides 0 to 3 are the
        /// bottom, the right, the top and the left.
        fn sizes_on(ws: &Workspace) -> (u32, u32) {
            use crate::workspace::viewport::dimensions::DimKind;
            let on = |kind| ws.entity_dims().iter().find(|d| d.kind == kind).unwrap().entity;
            (on(DimKind::Width), on(DimKind::Height))
        }

        fn pick_side(ws: &mut Workspace, entity: u32) {
            let sketch = ws.session.active_sketch.unwrap();
            ws.session.selection = vec![shapecraft_doc::Pick::SketchEntity { sketch, entity }];
        }

        #[test]
        fn a_picked_sides_sizes_know_the_side_they_are_on() {
            let (mut ws, _ctx) = sketch_with(&[json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}])]);
            for (side, on) in [(0, (0, 3)), (1, (2, 1)), (2, (2, 3)), (3, (2, 3))] {
                pick_side(&mut ws, side);
                assert_eq!(sizes_on(&ws), on, "side {side}");
            }
        }

        #[test]
        fn a_turned_rectangles_sizes_know_the_side_they_are_on() {
            for points in
                [json!([[5, 5], [21, 17], [15, 25]]), json!([[1.3, 2.7], [9.1, 4.9], [8.0, 9.0]]), json!([[0, 0], [7, 0.3], [6, 5]])]
            {
                let (mut ws, _ctx) = sketch_with(&[json!(["rectangle", { "points": points }])]);
                for side in 0..4 {
                    pick_side(&mut ws, side);
                    let (width, height) = sizes_on(&ws);
                    assert!(width == side || height == side, "{points} {side}: its own size sits on it, not on {width} and {height}");
                    assert_eq!((width + height) % 2, 1, "{points} {side}: the two sizes sit on sides that meet");
                }
            }
        }

        /// Seen at a slant, where the near half of a side looks longer than the far half.
        #[test]
        fn a_thin_rectangles_sizes_know_the_side_they_are_on_from_every_direction() {
            let (mut ws, _ctx) = sketch_with(&[json!(["rectangle", {"corner": [0, 0], "opposite": [100, 4]}])]);
            (ws.camera.target, ws.camera.distance, ws.camera.ortho) = (glam::DVec3::new(50.0, 2.0, 0.0), 200.0, 0.0);
            for (pitch, turn) in [0.3, 0.52].into_iter().flat_map(|pitch| (0..36).map(move |k| (pitch, k * 10))) {
                (ws.camera.pitch, ws.camera.yaw) = (pitch, f64::from(turn).to_radians());
                for side in [0, 2] {
                    pick_side(&mut ws, side);
                    assert_eq!(sizes_on(&ws).0, side, "the width, {turn}° around at {pitch}");
                }
            }
        }

        /// The same on a tilted plane, where a side's ends sit at different depths.
        #[test]
        fn a_thin_rectangles_typed_size_stays_on_its_side_in_a_tilted_plane() {
            let (mut ws, _ctx) = sketch_with(&[json!(["rectangle", {"corner": [0, 0], "opposite": [100, 4]}])]);
            let normal = glam::DVec3::new(1.0, -2.0, 3.0);
            let plane =
                shapecraft_doc::SketchPlane::on_face(glam::DVec3::new(3.0, 2.0, 11.0), normal, shapecraft_doc::FaceAxes::Views).unwrap();
            ws.session.doc.sketches[0].plane = plane;
            (ws.camera.target, ws.camera.distance, ws.camera.ortho) = (plane.to_world(DVec2::new(50.0, 2.0)), 200.0, 0.0);
            for (pitch, turn) in [0.3, 0.52].into_iter().flat_map(|pitch| (0..36).map(move |k| (pitch, k * 10))) {
                (ws.camera.pitch, ws.camera.yaw) = (pitch, f64::from(turn).to_radians());
                for side in [0, 2] {
                    pick_side(&mut ws, side);
                    assert_eq!(sizes_on(&ws).0, side, "the width, {turn}° around at {pitch}");
                }
            }
        }

        #[test]
        fn a_picked_corners_sizes_know_the_side_they_are_on() {
            let (mut ws, _ctx) = sketch_with(&[json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}])]);
            for (corner, on) in [((4.0, 4.0), (0, 3)), ((16.0, 4.0), (0, 1)), ((16.0, 12.0), (2, 1)), ((4.0, 12.0), (2, 3))] {
                ws.session.selection = vec![ws.line_end_at(screen(&ws, DVec2::from(corner))).unwrap()];
                assert_eq!(sizes_on(&ws), on, "{corner:?}");
            }
        }

        /// With the width kept as a dimension, a picked side still shows the height, and a click on it takes a value.
        #[test]
        fn a_kept_width_leaves_the_height_to_be_typed() {
            use crate::workspace::viewport::dimensions::DimKind;
            let (mut ws, ctx) = sketch_with(&[
                json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}]),
                json!(["constrain", {"kind": "distance", "value": 12, "entities": [2]}]),
            ]);
            ws.settings.animate_camera = false;
            ws.standard_view(shapecraft_render::StandardView::Top);
            frame(&ctx, &mut ws, Vec::new());
            pick_side(&mut ws, 2);
            frame(&ctx, &mut ws, Vec::new());
            let dims = ws.entity_dims();
            let of = |kind| dims.iter().find(|d| d.kind == kind).unwrap();
            let (width, height) = (of(DimKind::Width), of(DimKind::Height));
            let counted = ws.driving_dims().1;
            assert!(counted.contains(&(width.sketch, width.entity)), "the width shows once, as the kept dimension");
            assert!(!counted.contains(&(height.sketch, height.entity)), "the height shows");
            tap(&ctx, &mut ws, height.label);
            assert!(ws.dim_edit.is_some_and(|e| e.kind == DimKind::Height && e.entity == 3), "{:?}", ws.dim_edit);
        }

        #[test]
        fn a_rectangles_width_and_height_typed_one_after_the_other_both_stay() {
            use crate::workspace::viewport::dimensions::DimKind;
            let (mut ws, ctx) = sketch_with(&[json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}])]);
            ws.settings.animate_camera = false;
            ws.standard_view(shapecraft_render::StandardView::Top);
            frame(&ctx, &mut ws, Vec::new());
            for (kind, typed) in [(DimKind::Width, "14"), (DimKind::Height, "6")] {
                pick_side(&mut ws, 2);
                frame(&ctx, &mut ws, Vec::new());
                let label = ws.entity_dims().iter().find(|d| d.kind == kind).unwrap().label;
                tap(&ctx, &mut ws, label);
                frame(&ctx, &mut ws, vec![Event::Text(typed.into())]);
                ws.commit_dim_edit();
            }
            let (width, height, _) = rect_of(&ws);
            assert!((width - 14.0).abs() < 1e-5 && (height - 6.0).abs() < 1e-5, "{width} by {height}");
            assert_eq!(ws.driving_dims().0.len(), 2, "both stay drawn");
        }

        /// Two corners picked: their distance shows, not the rectangle's sizes too.
        #[test]
        fn two_picked_points_show_no_rectangle_sizes() {
            let (mut ws, _, _) = rect_and_right_side();
            let pick = |p| ws.line_end_at(screen(&ws, p)).unwrap();
            let picks = vec![pick(DVec2::new(4.0, 4.0)), pick(DVec2::new(16.0, 12.0))];
            ws.session.selection = picks;
            assert!(ws.entity_dims().is_empty());
        }

        /// A rectangle, `line` to its left (entity 4) and no camera animation, seen from `view`.
        fn rectangle_beside(line: serde_json::Value, view: shapecraft_render::StandardView) -> (Workspace, egui::Context) {
            let shapes = [json!(["rectangle", {"corner": [-4, 4], "opposite": [16, 12]}]), json!(["line", line])];
            let (mut ws, ctx) = sketch_with(&shapes);
            ws.settings.animate_camera = false;
            ws.standard_view(view);
            frame(&ctx, &mut ws, Vec::new());
            (ws, ctx)
        }

        /// The rectangle and a line 8 to the left of its side 3, from above.
        fn rectangle_and_line() -> (Workspace, egui::Context) {
            rectangle_beside(json!({"a": [-12, 12], "b": [-12, 4]}), shapecraft_render::StandardView::Top)
        }

        fn pick_lines(ws: &mut Workspace, lines: [u32; 2]) {
            let sketch = ws.session.active_sketch.unwrap();
            ws.session.selection = lines.map(|entity| shapecraft_doc::Pick::SketchEntity { sketch, entity }).to_vec();
        }

        /// The ends of line `k` of the open sketch.
        fn ends(ws: &Workspace, k: usize) -> [DVec2; 2] {
            let SketchEntity::Line { a, b } = ws.session.active_sketch().unwrap().entities[k] else { panic!("{k} is no line") };
            [a, b]
        }

        /// Two parallel edges picked show their gap alone; a value typed there is kept, and typed again on the kept one.
        #[test]
        fn two_picked_edges_take_a_typed_gap() {
            let (mut ws, ctx) = rectangle_and_line();
            pick_lines(&mut ws, [4, 3]);
            assert!(ws.entity_dims().is_empty());
            let dims = ws.point_dims();
            let [d] = &dims[..] else { panic!("{} dimensions", dims.len()) };
            assert!(d.live && (d.value - 8.0).abs() < 1e-9, "{}", d.value);
            for (text, x) in [("10", -2.0), ("14", 2.0)] {
                let label = ws.point_dims()[0].linear.label;
                tap(&ctx, &mut ws, label);
                assert!(ws.dim_edit.is_some(), "{text}: the value opens");
                frame(&ctx, &mut ws, vec![Event::Text(text.into())]);
                let away = screen(&ws, DVec2::new(-12.0, 25.0));
                tap(&ctx, &mut ws, away);
                assert!(ends(&ws, 4).iter().all(|p| (p.x + 12.0).abs() < 1e-5), "{text}: {:?}", ends(&ws, 4));
                assert!(ends(&ws, 3).iter().all(|p| (p.x - x).abs() < 1e-5), "{text}: {:?}", ends(&ws, 3));
                assert!(ws.session.selection.is_empty());
                let dims = ws.point_dims();
                let [d] = &dims[..] else { panic!("{text}: {} dimensions", dims.len()) };
                assert!(!d.live && (d.value - text.parse::<f64>().unwrap()).abs() < 1e-5, "{text}: {}", d.value);
            }
        }

        /// The gap runs past the ends of both edges: below while picked and above once kept; for level edges, left and
        /// right.
        #[test]
        fn the_gap_is_drawn_clear_of_both_edges() {
            use crate::workspace::viewport::dimensions::{DimEdit, DimKind};
            use shapecraft_render::StandardView;
            // Where the one gap shown runs, and the four ends it has to clear.
            let drawn = |ws: &Workspace, lines: [usize; 2]| {
                let dims = ws.point_dims();
                let [d] = &dims[..] else { panic!("{} dimensions", dims.len()) };
                (d.linear.dim, lines.map(|k| ends(ws, k).map(|p| screen(ws, p))), d.live)
            };
            let keep = |ws: &mut Workspace| {
                let d = ws.point_dims().remove(0);
                let pair = Some((d.a, d.b));
                ws.apply_dim(DimEdit { sketch: d.sketch, entity: u32::MAX, kind: DimKind::PointDistance, other: None, pair }, 10.0);
            };
            let near = |a: f32, b: f32| (a - b).abs() < 0.5;
            for view in [StandardView::Top, StandardView::Bottom] {
                for line in [json!({"a": [-12, 12], "b": [-12, 4]}), json!({"a": [-12, 30], "b": [-12, 20]})] {
                    let (mut ws, _) = rectangle_beside(line.clone(), view);
                    pick_lines(&mut ws, [4, 3]);
                    for kept in [false, true] {
                        if kept {
                            keep(&mut ws);
                        }
                        let (dim, edges, live) = drawn(&ws, [4, 3]);
                        assert_eq!(live, !kept);
                        let ys = edges.iter().flatten().map(|p| p.y);
                        let y = if kept { ys.fold(f32::INFINITY, f32::min) - 45.0 } else { ys.fold(f32::NEG_INFINITY, f32::max) + 45.0 };
                        for (p, edge) in dim.iter().zip(&edges) {
                            assert!(near(p.y, y) && near(p.x, edge[0].x), "{view:?} {line} kept {kept}: {p}, not y {y} on {edge:?}");
                        }
                    }
                }
            }
            let (mut ws, ctx) = sketch_with(&[json!(["line", {"a": [0, 0], "b": [10, 0]}]), json!(["line", {"a": [4, 6], "b": [20, 6]}])]);
            ws.settings.animate_camera = false;
            ws.standard_view(StandardView::Top);
            frame(&ctx, &mut ws, Vec::new());
            pick_lines(&mut ws, [0, 1]);
            for kept in [false, true] {
                if kept {
                    keep(&mut ws);
                }
                let (dim, edges, _) = drawn(&ws, [0, 1]);
                let xs = edges.iter().flatten().map(|p| p.x);
                let x = if kept { xs.fold(f32::NEG_INFINITY, f32::max) + 45.0 } else { xs.fold(f32::INFINITY, f32::min) - 45.0 };
                for (p, edge) in dim.iter().zip(&edges) {
                    assert!(near(p.x, x) && near(p.y, edge[0].y), "level, kept {kept}: {p}, not x {x} on {edge:?}");
                }
            }
        }

        /// Edges a distance from one's end already holds apart show that one alone, also when the end is a corner that
        /// belongs to the side next to it.
        #[test]
        fn edges_already_held_apart_show_one_gap() {
            for ((entity, index), to) in [((4, 0), 3), ((2, 1), 4)] {
                let (mut ws, _) = rectangle_and_line();
                ws.session.execute("constrain", &json!({"kind": "parallel", "entities": [4, 3]})).unwrap();
                let from_end = json!([{"kind": "point", "entity": entity, "index": index}, {"kind": "segment", "entity": to, "index": 0}]);
                ws.session.execute("constrain", &json!({"kind": "point_distance", "value": 8, "elements": from_end})).unwrap();
                pick_lines(&mut ws, [4, 3]);
                assert_eq!(ws.point_dims().iter().map(|d| d.live).collect::<Vec<_>>(), [false], "from {entity}");
                assert!(ws.entity_dims().is_empty());
            }
        }

        /// A kept gap stays on screen, with the distance it drives, when its lines stop being parallel.
        #[test]
        fn a_kept_gap_shows_after_its_lines_turn() {
            use shapecraft_doc::Constraint;
            let (mut ws, _) = sketch_with(&[json!(["line", {"a": [0, 0], "b": [0, 8]}]), json!(["line", {"a": [9, 0], "b": [9, 12]}])]);
            pick_lines(&mut ws, [0, 1]);
            ws.run("constrain", json!({"kind": "point_distance", "value": 9})).unwrap();
            let cs = &ws.session.active_sketch().unwrap().constraints;
            let parallel = cs.iter().position(|c| matches!(c, Constraint::Parallel { .. })).unwrap();
            ws.run("delete_constraint", json!({"index": parallel})).unwrap();
            let sketch = ws.session.active_sketch.unwrap().0;
            ws.run("set_entity", json!({"sketch": sketch, "entity": 1, "value": {"type": "line", "a": [8, 0], "b": [12, 12]}})).unwrap();
            let [a, b] = ends(&ws, 1);
            assert!((a.x - b.x).abs() > 1.0, "turned: {a} {b}");
            ws.session.selection.clear();
            assert_eq!(ws.point_dims().iter().map(|d| (d.live, (d.value * 1e4).round() / 1e4)).collect::<Vec<_>>(), [(false, 9.0)]);
        }

        /// A rectangle whose opposite sides are kept apart takes a typed width or height as that distance.
        #[test]
        fn a_typed_size_changes_the_gap_kept_between_the_sides() {
            use crate::workspace::viewport::dimensions::{DimEdit, DimKind};
            for (kind, sides) in [(DimKind::Width, [3, 1]), (DimKind::Height, [0, 2])] {
                let (mut ws, _) = rectangle_and_line();
                pick_lines(&mut ws, sides);
                ws.run("constrain", json!({"kind": "point_distance", "value": 15})).unwrap();
                let still = ends(&ws, sides[0] as usize)[0];
                let sketch = ws.session.active_sketch.unwrap();
                ws.apply_dim(DimEdit { sketch, entity: 0, kind, other: None, pair: None }, 30.0);
                let (w, h, _) = rect_of(&ws);
                let (typed, start) =
                    if kind == DimKind::Width { (w, ends(&ws, 3)[0].x - still.x) } else { (h, ends(&ws, 0)[0].y - still.y) };
                assert!((typed - 30.0).abs() < 1e-5, "{kind:?}: {w} × {h}");
                assert!(start.abs() < 1e-5, "{kind:?}: the first side moved by {start}");
                assert_eq!(ws.point_dims().iter().map(|d| d.value.round()).collect::<Vec<_>>(), [30.0]);
            }
        }

        /// Edges meeting at a corner, or lying on one line, have no gap: their own sizes show.
        #[test]
        fn edges_without_a_gap_show_their_own_sizes() {
            let (mut corner, _) = rectangle_and_line();
            pick_lines(&mut corner, [3, 0]);
            let (mut in_line, _) =
                sketch_with(&[json!(["line", {"a": [0, 0], "b": [5, 0]}]), json!(["line", {"a": [8, 0], "b": [12, 0]}])]);
            pick_lines(&mut in_line, [0, 1]);
            for ws in [corner, in_line] {
                assert!(ws.picked_gap().is_none() && !ws.entity_dims().is_empty());
            }
        }

        /// #87: a drag that starts on nothing still draws the selection box.
        #[test]
        fn a_drag_on_nothing_still_boxes() {
            let (mut ws, ctx) = sketch_with(&[json!(["circle", {"center": [0, 0], "radius": 5}])]);
            let (a, b) = (screen(&ws, DVec2::new(-15.0, 15.0)), screen(&ws, DVec2::new(-20.0, 20.0)));
            frame(&ctx, &mut ws, vec![Event::PointerMoved(a)]);
            frame(&ctx, &mut ws, vec![button(a, true)]);
            for k in 1..=4 {
                frame(&ctx, &mut ws, vec![Event::PointerMoved(a + (b - a) * (k as f32 / 4.0))]);
            }
            assert!(ws.area.is_some() && ws.curve_drag.is_none());
            frame(&ctx, &mut ws, vec![button(b, false)]);
        }

        /// #88: a value typed into a dimension is applied by a click elsewhere, not thrown away.
        #[test]
        fn a_typed_dimension_is_applied_by_clicking_away() {
            let (mut ws, ctx) = sketch_with(&[json!(["circle", {"center": [0, 0], "radius": 10}])]);
            let sk = ws.session.active_sketch.unwrap().0;
            ws.session.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": sk, "entity": 0}]})).unwrap();
            frame(&ctx, &mut ws, Vec::new());
            let label = ws.entity_dims().first().map(|d| d.label).expect("the circle's diameter");
            tap(&ctx, &mut ws, label);
            assert!(ws.dim_edit.is_some());
            frame(&ctx, &mut ws, vec![Event::Text("50".into())]);
            let away = screen(&ws, DVec2::new(-10.0, 25.0));
            tap(&ctx, &mut ws, away);
            assert!(ws.dim_edit.is_none());
            let Some(SketchEntity::Circle { radius, .. }) = ws.session.active_sketch().unwrap().entities.first() else { panic!() };
            assert!((radius - 25.0).abs() < 1e-6, "diameter 50 applied: radius {radius}");
        }

        /// #86: a rectangle's middle snaps, named Sketch Center (as observed).
        #[test]
        fn a_rectangles_middle_snaps() {
            let (mut ws, ctx) = sketch_with(&[json!(["rectangle", {"corner": [0, 0], "opposite": [20, 10]}])]);
            let near = screen(&ws, DVec2::new(10.2, 5.1));
            frame(&ctx, &mut ws, vec![Event::PointerMoved(near)]);
            let snap = ws.sketch_snap().unwrap();
            assert!(snap.point && snap.p.distance(DVec2::new(10.0, 5.0)) < 1e-9, "{:?}", snap.p);
            assert_eq!(snap.name, Some("Sketch Center"));
        }

        /// #102: near a curve but away from its key points, the point lands on the curve itself (a side, a circle);
        /// a key point close by still wins.
        #[test]
        fn points_snap_onto_curves_anywhere_along_them() {
            let (mut ws, ctx) = sketch_with(&[
                json!(["rectangle", {"corner": [0, 0], "opposite": [20, 10]}]),
                json!(["circle", {"center": [-12, 5], "radius": 4}]),
            ]);
            let mut at = |p: DVec2| {
                let s = screen(&ws, p);
                frame(&ctx, &mut ws, vec![Event::PointerMoved(s)]);
                ws.sketch_snap().unwrap()
            };
            let side = at(DVec2::new(6.3, 0.06));
            assert!(side.point && side.curve.is_some() && side.p.distance(DVec2::new(6.3, 0.0)) < 1e-3, "{:?}", side.p);
            let rim = at(DVec2::new(-12.0 + 2.9, 5.0 + 2.8));
            let r = rim.p.distance(DVec2::new(-12.0, 5.0));
            assert!(rim.curve.is_some() && (r - 4.0).abs() < 1e-9, "on the circle: {:?}", rim.p);
            let mid = at(DVec2::new(10.1, 0.05));
            assert!(mid.curve.is_none() && mid.p.distance(DVec2::new(10.0, 0.0)) < 1e-9, "the midpoint wins: {:?}", mid.p);
        }

        /// The value of the distance kept on line `k` of the open sketch.
        fn kept(ws: &Workspace, k: u32) -> f64 {
            ws.session
                .active_sketch()
                .unwrap()
                .constraints
                .iter()
                .find_map(|c| match c {
                    shapecraft_doc::Constraint::Distance { a, value, .. } if a.entity() == k => Some(*value),
                    _ => None,
                })
                .unwrap()
        }

        /// A line from the origin kept 10 long: its far end pulled out 5 leaves it 10 long, still on the origin.
        #[test]
        fn a_line_held_on_the_origin_keeps_its_length_when_its_end_is_dragged() {
            let (mut ws, ctx) = sketch_with(&[json!(["line", {"a": [0, 0], "b": [10, 0]}])]);
            ws.settings.animate_camera = false;
            ws.standard_view(shapecraft_render::StandardView::Top);
            frame(&ctx, &mut ws, Vec::new());
            ws.session.execute("constrain", &json!({"kind": "distance", "value": 10, "entities": [0]})).unwrap();
            ws.session.selection.clear();
            let (from, to) = (screen(&ws, DVec2::new(10.0, 0.0)), screen(&ws, DVec2::new(15.0, 0.0)));
            drag(&ctx, &mut ws, from, to);
            let [a, b] = ends(&ws, 0);
            assert!((a.distance(b) - 10.0).abs() < 1e-6, "{a} {b}");
            assert!(a.length() < 1e-6, "still on the origin: {a}");
            assert_eq!(kept(&ws, 0), 10.0);
        }

        /// A held drag is one step: Undo puts the rectangle back, and the dimension keeps its value.
        #[test]
        fn undo_after_a_held_drag_puts_the_rectangle_back() {
            let (mut ws, ctx) = rectangle_and_line();
            ws.session.execute("constrain", &json!({"kind": "distance", "value": 20, "entities": [0]})).unwrap();
            ws.session.selection.clear();
            let (from, to) = (screen(&ws, DVec2::new(16.0, 8.0)), screen(&ws, DVec2::new(21.0, 8.0)));
            drag(&ctx, &mut ws, from, to);
            assert_ne!(rect_of(&ws).2, DVec2::new(6.0, 8.0), "the drag did something");
            ws.run("undo", json!({})).unwrap();
            let (w, h, mid) = rect_of(&ws);
            assert!((w - 20.0).abs() < 1e-9 && (h - 8.0).abs() < 1e-9 && mid.distance(DVec2::new(6.0, 8.0)) < 1e-9, "{w} {h} {mid}");
            assert_eq!(kept(&ws, 0), 20.0);
        }

        /// The bottom kept 20 wide: the right side dragged out 5, by itself or by its ↕, moves the whole rectangle 5.
        #[test]
        fn dragging_a_side_across_a_kept_width_moves_the_whole_rectangle() {
            for by_handle in [false, true] {
                let (mut ws, ctx) = rectangle_and_line();
                ws.session.execute("constrain", &json!({"kind": "distance", "value": 20, "entities": [0]})).unwrap();
                ws.session.selection.clear();
                if by_handle {
                    let sketch = ws.session.active_sketch.unwrap();
                    ws.session.selection = vec![shapecraft_doc::Pick::SketchEntity { sketch, entity: 1 }];
                    frame(&ctx, &mut ws, Vec::new());
                    let (.., c, ns, _, px) = ws.side_handle().unwrap();
                    drag(&ctx, &mut ws, c, c + ns * (5.0 * px) as f32);
                } else {
                    let (from, to) = (screen(&ws, DVec2::new(16.0, 8.0)), screen(&ws, DVec2::new(21.0, 8.0)));
                    drag(&ctx, &mut ws, from, to);
                }
                let (w, h, mid) = rect_of(&ws);
                assert!(
                    // (The handle's 5 is worked out in screen pixels, so it lands within a hair of 5.)
                    (w - 20.0).abs() < 1e-6 && (h - 8.0).abs() < 1e-6 && mid.distance(DVec2::new(11.0, 8.0)) < 1e-3,
                    "by the handle {by_handle}: {w} {h} {mid}"
                );
                assert_eq!(kept(&ws, 0), 20.0);
            }
        }

        fn lock_point_of(ws: &mut Workspace, entity: u32, index: u32) {
            let el = json!({"kind": "point", "entity": entity, "index": index});
            ws.session.execute("constrain", &json!({"kind": "lock", "entities": [], "elements": [el]})).unwrap();
            ws.session.selection.clear();
        }

        const LOCKED_POINT_NOTE: &str = "Locked point can't be moved.";

        /// Whether the banner says the point can't move (1) or not (0).
        fn locked_notes(ws: &Workspace) -> usize {
            usize::from(ws.notice.as_ref().is_some_and(|(t, _)| t == LOCKED_POINT_NOTE))
        }

        #[test]
        fn dragging_a_locked_point_says_it_cant_move() {
            let (mut ws, ctx) = rectangle_and_line();
            lock_point_of(&mut ws, 4, 0);
            let before = ends(&ws, 4);
            let (from, to) = (screen(&ws, DVec2::new(-12.0, 12.0)), screen(&ws, DVec2::new(-12.0, 20.0)));
            drag(&ctx, &mut ws, from, to);
            assert!(ends(&ws, 4).iter().zip(before).all(|(a, b)| a.distance(b) < 1e-6), "{:?}", ends(&ws, 4));
            assert_eq!(locked_notes(&ws), 1, "said once");
        }

        #[test]
        fn a_drag_from_a_locked_point_draws_no_box_and_keeps_the_selection() {
            let (mut ws, ctx) = rectangle_and_line();
            lock_point_of(&mut ws, 4, 0);
            let (from, to) = (screen(&ws, DVec2::new(-12.0, 12.0)), screen(&ws, DVec2::new(-20.0, 20.0)));
            frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(from)]);
            frame(&ctx, &mut ws, vec![button(from, true)]);
            for k in 1..=8 {
                frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
                assert!(ws.area.is_none(), "no area selection while held");
            }
            frame(&ctx, &mut ws, vec![button(to, false)]);
            frame(&ctx, &mut ws, Vec::new());
            assert!(ws.session.selection.is_empty(), "{:?}", ws.session.selection);
            assert_eq!(locked_notes(&ws), 1);
        }

        #[test]
        fn dragging_the_other_end_solves_around_the_lock() {
            let (mut ws, ctx) = rectangle_and_line();
            lock_point_of(&mut ws, 4, 0);
            let before = ends(&ws, 4);
            let (from, to) = (screen(&ws, DVec2::new(-12.0, 4.0)), screen(&ws, DVec2::new(-20.0, 4.0)));
            drag(&ctx, &mut ws, from, to);
            let after = ends(&ws, 4);
            assert!(after[0].distance(before[0]) < 1e-6, "the locked end stays");
            assert!(after[1].distance(before[1]) > 1.0, "the other end follows: {:?}", after[1]);
            assert_eq!(locked_notes(&ws), 0);
        }

        #[test]
        fn a_locked_corner_still_refuses_after_drifting() {
            let (mut ws, ctx) = rectangle_and_line();
            lock_point_of(&mut ws, 0, 0);
            let es = ws.session.active_sketch().unwrap().entities.clone();
            let corner = shapecraft_doc::constraints::point_of(&es, shapecraft_doc::Element::Point { entity: 0, index: 0 }).unwrap();
            let sketch = ws.session.active_sketch;
            let moved = {
                let sk = ws.session.doc.sketch_mut(sketch.unwrap()).unwrap();
                for e in sk.entities.iter_mut().take(4) {
                    if let SketchEntity::Line { a, b } = e {
                        for p in [a, b] {
                            if p.distance(corner) < 1e-6 {
                                p.x += 5e-9;
                            }
                        }
                    }
                }
                sk.entities.clone()
            };
            assert!(moved != es, "the corner drifted");
            let (from, to) = (screen(&ws, corner), screen(&ws, corner + DVec2::new(-6.0, 6.0)));
            drag(&ctx, &mut ws, from, to);
            assert_eq!(locked_notes(&ws), 1, "said once");
        }

        #[test]
        fn dragging_a_locked_rectangle_corner_is_refused() {
            let (mut ws, ctx) = rectangle_and_line();
            lock_point_of(&mut ws, 0, 0);
            let before = rect_of(&ws);
            let es = ws.session.active_sketch().unwrap().entities.clone();
            let corner = shapecraft_doc::constraints::point_of(&es, shapecraft_doc::Element::Point { entity: 0, index: 0 }).unwrap();
            let (from, to) = (screen(&ws, corner), screen(&ws, corner + DVec2::new(-6.0, 6.0)));
            drag(&ctx, &mut ws, from, to);
            let now = rect_of(&ws);
            assert!((now.0 - before.0).abs() < 1e-6 && (now.1 - before.1).abs() < 1e-6 && now.2.distance(before.2) < 1e-6, "{now:?}");
            assert_eq!(locked_notes(&ws), 1, "said once");
        }

        /// The rectangle 8 from a locked line and 20 wide: its right side can't move, and the banner says why.
        fn pinned() -> (Workspace, egui::Context) {
            let (mut ws, ctx) = rectangle_and_line();
            let gap = json!([{"kind": "segment", "entity": 4, "index": 0}, {"kind": "segment", "entity": 3, "index": 0}]);
            for c in [
                json!({"kind": "lock", "entities": [4]}),
                json!({"kind": "point_distance", "value": 8, "elements": gap}),
                json!({"kind": "distance", "value": 20, "entities": [0]}),
            ] {
                ws.session.execute("constrain", &c).unwrap();
            }
            ws.session.selection.clear();
            let (from, to) = (screen(&ws, DVec2::new(16.0, 8.0)), screen(&ws, DVec2::new(21.0, 8.0)));
            drag(&ctx, &mut ws, from, to);
            (ws, ctx)
        }

        #[test]
        fn a_pinned_rectangle_says_why_it_will_not_move() {
            let (ws, _) = pinned();
            let (w, h, mid) = rect_of(&ws);
            // (The solve may nudge its free height by a hair.)
            assert!((w - 20.0).abs() < 1e-6 && (h - 8.0).abs() < 1e-3 && mid.distance(DVec2::new(6.0, 8.0)) < 1e-3, "{w} {h} {mid}");
            assert!(says_held(&ws));
            let hint = crate::workspace::panels::sketch_hint(&ws, &ws.tool);
            assert_eq!(hint.map(|h| h.0), Some("Held by its dimensions"));
        }

        #[test]
        fn the_held_note_goes_away_when_a_drag_moves() {
            let (mut ws, ctx) = pinned();
            let lock =
                ws.session.active_sketch().unwrap().constraints.iter().position(|c| matches!(c, shapecraft_doc::Constraint::Lock { .. }));
            ws.run("delete_constraint", json!({"index": lock.unwrap()})).unwrap();
            ws.session.selection.clear();
            let (from, to) = (screen(&ws, DVec2::new(16.0, 8.0)), screen(&ws, DVec2::new(21.0, 8.0)));
            drag(&ctx, &mut ws, from, to);
            assert!(rect_of(&ws).2.distance(DVec2::new(6.0, 8.0)) > 1.0, "moved: {:?}", rect_of(&ws));
            assert!(!says_held(&ws));
        }

        /// Whether the banner is saying the last drag was held.
        fn says_held(ws: &Workspace) -> bool {
            crate::workspace::panels::sketch_hint(ws, &ws.tool).is_some_and(|h| h.0 == "Held by its dimensions")
        }

        /// A circle with no dimensions pulled from 4 to 8 across: it grows, and nothing says it was held.
        #[test]
        fn a_free_rim_drag_does_not_say_held() {
            let (mut ws, ctx) = sketch_with(&[json!(["circle", {"center": [10, 10], "radius": 4}])]);
            ws.settings.animate_camera = false;
            ws.standard_view(shapecraft_render::StandardView::Top);
            frame(&ctx, &mut ws, Vec::new());
            let (from, to) = (screen(&ws, DVec2::new(14.0, 10.0)), screen(&ws, DVec2::new(18.0, 10.0)));
            drag(&ctx, &mut ws, from, to);
            let SketchEntity::Circle { radius, .. } = ws.session.active_sketch().unwrap().entities[0] else { panic!("no circle") };
            assert!((radius - 8.0).abs() < 1e-6, "{radius}");
            assert!(!says_held(&ws));
        }

        /// The banner goes once the dimension that held the drag is deleted, and once the sketch is left.
        #[test]
        fn the_held_note_goes_when_the_sketch_changes_or_closes() {
            let (mut ws, _) = pinned();
            assert!(says_held(&ws));
            let k = ws
                .session
                .active_sketch()
                .unwrap()
                .constraints
                .iter()
                .position(|c| matches!(c, shapecraft_doc::Constraint::Distance { .. }));
            ws.run("delete_constraint", json!({"index": k.unwrap()})).unwrap();
            assert!(!says_held(&ws), "after deleting the dimension");
            let (mut ws, _) = pinned();
            ws.run("exit_sketching", json!({})).unwrap();
            assert!(!says_held(&ws), "after leaving the sketch");
        }

        /// A circle kept at radius 4: its rim pulled out leaves it as it was and says why; from its center it moves.
        #[test]
        fn a_kept_radius_holds_the_rim_and_moves_from_the_center() {
            let (mut ws, ctx) = sketch_with(&[json!(["circle", {"center": [10, 10], "radius": 4}])]);
            ws.settings.animate_camera = false;
            ws.standard_view(shapecraft_render::StandardView::Top);
            frame(&ctx, &mut ws, Vec::new());
            ws.session.execute("constrain", &json!({"kind": "radius", "value": 4, "entities": [0]})).unwrap();
            ws.session.selection.clear();
            let circle = |ws: &Workspace| match ws.session.active_sketch().unwrap().entities[0] {
                SketchEntity::Circle { center, radius } => (center, radius),
                _ => panic!("no circle"),
            };
            let (from, to) = (screen(&ws, DVec2::new(14.0, 10.0)), screen(&ws, DVec2::new(18.0, 11.0)));
            drag(&ctx, &mut ws, from, to);
            let (center, radius) = circle(&ws);
            assert!(center.distance(DVec2::new(10.0, 10.0)) < 1e-3 && (radius - 4.0).abs() < 1e-6, "{center} {radius}");
            assert!(says_held(&ws));
            let (from, to) = (screen(&ws, DVec2::new(10.0, 10.0)), screen(&ws, DVec2::new(13.0, 12.0)));
            drag(&ctx, &mut ws, from, to);
            let (center, radius) = circle(&ws);
            assert!(center.distance(DVec2::new(13.0, 12.0)) < 1e-6 && (radius - 4.0).abs() < 1e-6, "{center} {radius}");
        }

        /// A point on a curve also lines up with a key point: ending a line on an axis level with where it began
        /// gives a level line, not one a hair off.
        #[test]
        fn a_point_on_a_curve_lines_up_with_a_key_point() {
            let (mut ws, ctx) =
                sketch_with(&[json!(["line", {"a": [0, 20], "b": [0, -20]}]), json!(["line", {"a": [-7, 0], "b": [-7, -10]}])]);
            let near = screen(&ws, DVec2::new(0.02, -9.9));
            frame(&ctx, &mut ws, vec![Event::PointerMoved(near)]);
            let snap = ws.sketch_snap().unwrap();
            assert!(snap.curve.is_some() && snap.p.distance(DVec2::new(0.0, -10.0)) < 1e-9, "{:?}", snap.p);
            assert_eq!(snap.guides.len(), 1, "the guide back to (-7, -10)");
        }
    }
}
