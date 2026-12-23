//! Align by dragging: the snap points of a face or a straight edge, where a dragged one would land, the drop, and
//! what the pointer does to them and what is drawn.

use std::sync::Arc;

use egui::{Color32, Pos2, Stroke, vec2};
use glam::DVec3;
use serde_json::json;
use shapecraft_doc::{ItemId, Pick, format_length};
use shapecraft_kernel::{EdgeCurve, Kernel, KernelError, Shape};

use super::paint::axis_pill;
use super::snap::SNAP_PX;
use crate::theme;
use crate::workspace::Workspace;
use crate::workspace::tools::{AlignDrag, AlignDrop, AlignLive, Tool, align_from};

/// Points closer than this are one dot.
const SAME_POINT: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DotKind {
    Corner,
    Mid,
    Center,
}

/// A point of a face or edge that a drag can start from or land on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AlignDot {
    pub at: DVec3,
    pub kind: DotKind,
}

/// The snap points of a flat face, with the face's center and outward normal.
pub(crate) struct FaceDots {
    pub dots: Vec<AlignDot>,
    /// The whole boundary is one circle: the only dot is its center, and drops snap there.
    pub round: bool,
    pub origin: DVec3,
    pub normal: DVec3,
}

/// Adds a dot unless one is already there: the first dot at a point keeps its kind.
fn push(dots: &mut Vec<AlignDot>, at: DVec3, kind: DotKind) {
    if !dots.iter().any(|d| d.at.distance(at) < SAME_POINT) {
        dots.push(AlignDot { at, kind });
    }
}

/// The center of the circle through three points, if they aren't in a line.
pub(super) fn circle_center(a: DVec3, b: DVec3, c: DVec3) -> Option<DVec3> {
    let (ab, ac) = (b - a, c - a);
    let n = ab.cross(ac);
    let d = 2.0 * n.length_squared();
    (d > 1e-18).then(|| a + (ac.length_squared() * n.cross(ab) + ab.length_squared() * ac.cross(n)) / d)
}

/// The snap points of a flat face: the ends and middles of its straight edges, the centers of its round ones
/// and its own center. `None` when the face isn't flat.
pub(crate) fn face_dots(k: &dyn Kernel, shape: &Shape, face: u32) -> Result<Option<FaceDots>, KernelError> {
    let Some(plane) = k.face_plane(shape, face)? else { return Ok(None) };
    let mut curves = Vec::new();
    for edge in k.face_edges(shape, face)? {
        curves.push(k.edge_curve(shape, edge)?.recognized());
    }
    let (origin, normal) = (plane.origin, plane.normal);
    if let [EdgeCurve::Circle { center, .. }] = curves[..] {
        let dots = vec![AlignDot { at: center, kind: DotKind::Center }];
        return Ok(Some(FaceDots { dots, round: true, origin, normal }));
    }
    let mut dots = Vec::new();
    for curve in &curves {
        match curve {
            EdgeCurve::Line { a, b } => {
                push(&mut dots, *a, DotKind::Corner);
                push(&mut dots, (*a + *b) / 2.0, DotKind::Mid);
                push(&mut dots, *b, DotKind::Corner);
            }
            EdgeCurve::Circle { center, .. } => push(&mut dots, *center, DotKind::Center),
            EdgeCurve::Arc { a, mid, b } => {
                if let Some(center) = circle_center(*a, *mid, *b) {
                    push(&mut dots, center, DotKind::Center);
                }
            }
            EdgeCurve::Other { points } => {
                for end in points.first().into_iter().chain(points.last()) {
                    push(&mut dots, *end, DotKind::Corner);
                }
            }
        }
    }
    push(&mut dots, origin, DotKind::Center);
    Ok(Some(FaceDots { dots, round: false, origin, normal }))
}

/// The snap points of a straight edge: an end, the middle, the other end. `None` when the edge isn't straight.
pub(crate) fn edge_dots(k: &dyn Kernel, shape: &Shape, edge: u32) -> Result<Option<[AlignDot; 3]>, KernelError> {
    let EdgeCurve::Line { a, b } = k.edge_curve(shape, edge)?.recognized() else { return Ok(None) };
    Ok(Some([
        AlignDot { at: a, kind: DotKind::Corner },
        AlignDot { at: (a + b) / 2.0, kind: DotKind::Mid },
        AlignDot { at: b, kind: DotKind::Corner },
    ]))
}

/// Where a drag lands on a face or edge with these snap points: a round face's center wherever the cursor is on it,
/// else the nearest snap point within reach of the cursor on screen (`true`), else `hit` (`false`).
pub(crate) fn snap_drop(
    dots: &[AlignDot],
    round: bool,
    hit: DVec3,
    cursor: Pos2,
    to_screen: impl Fn(DVec3) -> Option<Pos2>,
) -> (DVec3, bool) {
    if round && let Some(center) = dots.first() {
        return (center.at, true);
    }
    let away = |dot: &AlignDot| to_screen(dot.at).map(|p| (p.distance(cursor), dot.at));
    let nearest = dots.iter().filter_map(away).filter(|(px, _)| f64::from(*px) <= SNAP_PX).min_by(|p, q| p.0.total_cmp(&q.0));
    nearest.map_or((hit, false), |(_, at)| (at, true))
}

/// The point of the segment from `a` to `b` nearest the ray from `o` along `d`.
fn nearest_on_segment(a: DVec3, b: DVec3, o: DVec3, d: DVec3) -> DVec3 {
    let (u, w) = (b - a, a - o);
    let (uu, ud, dd) = (u.length_squared(), u.dot(d), d.length_squared());
    let across = uu * dd - ud * ud;
    // Seen end on, every point of it is as near: its start.
    let t = if across > 1e-12 * uu * dd { (ud * d.dot(w) - dd * u.dot(w)) / across } else { 0.0 };
    a + u * t.clamp(0.0, 1.0)
}

/// The body and face or edge (as `kind` says) an `align` target names.
pub(super) fn align_to(to: &serde_json::Value, kind: &str) -> Option<(ItemId, u32)> {
    Some((ItemId(to["body"].as_u64()?), u32::try_from(to[kind].as_u64()?).ok()?))
}

/// What [`Workspace::align_face_dots`] keeps an answer for: the body, the face, and the body's mesh.
pub(in crate::workspace) type DotsKey = (ItemId, u32, usize);

/// The answers [`Workspace::align_face_dots`] keeps, the latest first: during a drag the grabbed face and the one
/// under the cursor are both asked about in every frame.
pub(in crate::workspace) type KeptDots = [Option<(DotsKey, Option<Arc<FaceDots>>)>; 2];

/// How much bigger the snap point under the pointer is drawn.
const HOT_DOT: f32 = 1.4;

/// A snap point drawn on screen: a corner white, a middle or a center white in a purple ring. The one under the
/// pointer (`hot`) is a little bigger.
pub(super) fn paint_dot(painter: &egui::Painter, at: Pos2, kind: DotKind, hot: bool) {
    let grow = if hot { HOT_DOT } else { 1.0 };
    match kind {
        DotKind::Corner => {
            painter.circle_filled(at, 4.0 * grow, Color32::WHITE);
        }
        DotKind::Mid | DotKind::Center => {
            painter.circle_filled(at, 3.5 * grow, Color32::WHITE);
            painter.circle_stroke(at, 3.5 * grow, Stroke::new(1.5, theme::c(0x8b5cf6)));
        }
    }
}

impl Workspace {
    /// The snap points of a flat face of a body (`None` for any other face).
    ///
    /// Asked every frame while the pointer is over the face, so the answers for the last two faces are kept while the
    /// face and the body's mesh stay the same.
    pub(in crate::workspace) fn align_face_dots(&self, body: ItemId, face: u32) -> Option<Arc<FaceDots>> {
        let b = self.session.doc.body(body)?;
        let key = (body, face, Arc::as_ptr(&b.mesh) as usize);
        let mut kept = self.align_dots.borrow_mut();
        if let Some(at) = kept.iter().position(|k| k.as_ref().is_some_and(|(was, _)| *was == key)) {
            kept.swap(0, at);
            return kept[0].as_ref().and_then(|(_, dots)| dots.clone());
        }
        // A face the kernel can't read is no target, like a curved one.
        let dots = face_dots(self.session.kernel.as_ref(), &b.shape, face).ok().flatten().map(Arc::new);
        kept.swap(0, 1);
        kept[0] = Some((key, dots.clone()));
        dots
    }

    /// The flat face of a body being aligned that shows under the cursor, through its own edges. None with an edge
    /// picked (its points are the ones to grab) or a point being dragged.
    pub(super) fn align_face_under(&self, cursor: Pos2) -> Option<(ItemId, u32)> {
        let Tool::Align { items, to: None, edge: false, chosen: true, drag: None, .. } = &self.tool else { return None };
        let hits = self.hits_through(cursor);
        let (nearest, _) = hits.iter().find(|(p, _)| !matches!(p, Pick::Edge { .. } | Pick::Region { .. }))?;
        let &Pick::Face { body, face } = nearest else { return None };
        (items.contains(&body) && self.align_face_dots(body, face).is_some()).then_some((body, face))
    }

    /// The face or edge whose points show and can be grabbed, and whether it is an edge: the picked edge; else the
    /// face being dragged from, the one under the pointer (`hovered`), or the picked one.
    fn align_grab(&self, hovered: Option<(ItemId, u32)>) -> Option<((ItemId, u32), bool)> {
        let Tool::Align { from, to: None, edge, chosen: true, drag, .. } = &self.tool else { return None };
        match (drag, from) {
            (Some(drag), _) => Some((drag.from, drag.edge)),
            (None, Some(from)) if *edge => Some((*from, true)),
            (None, from) => hovered.or(*from).map(|face| (face, false)),
        }
    }

    /// The snap points of a face or a straight edge of a body. Empty for a curved one.
    fn align_points(&self, (body, index): (ItemId, u32), edge: bool) -> Vec<AlignDot> {
        if !edge {
            return self.align_face_dots(body, index).map(|f| f.dots.clone()).unwrap_or_default();
        }
        let dots = self.session.doc.body(body).and_then(|b| edge_dots(self.session.kernel.as_ref(), &b.shape, index).ok().flatten());
        dots.map(Vec::from).unwrap_or_default()
    }

    /// The point a press here grabs: the body, its face or edge, whether that is an edge, and the point. It is one
    /// of the points of the flat face of a body being aligned under the cursor (or of the face already picked), or
    /// of the picked edge, the nearest within reach.
    pub(in crate::workspace) fn align_dot_under(&self, cursor: Pos2) -> Option<(ItemId, u32, bool, DVec3)> {
        let (on, edge) = self.align_grab(self.align_face_under(cursor))?;
        let dots = self.align_points(on, edge);
        let away = |dot: &AlignDot| self.to_screen(dot.at).map(|p| (p.distance(cursor), dot.at));
        let nearest = dots.iter().filter_map(away).filter(|(px, _)| f64::from(*px) <= SNAP_PX).min_by(|p, q| p.0.total_cmp(&q.0));
        nearest.map(|(_, at)| (on.0, on.1, edge, at))
    }

    /// The snap point under the pointer, drawn bigger: one that a press would grab, or during a drag the one the
    /// dragged point has snapped to.
    pub(in crate::workspace) fn align_hot_dot(&self) -> Option<DVec3> {
        match &self.tool {
            Tool::Align { drag: Some(drag), .. } => drag.over.as_ref().filter(|o| o.snapped).map(|o| o.at),
            _ => self.cursor.and_then(|c| self.align_dot_under(c)).map(|(.., at)| at),
        }
    }

    /// The faces Align fills: the picked one, the one under the pointer whose points can be grabbed, and during a
    /// drag the one the point would land on.
    pub(super) fn align_lit_faces(&self) -> Vec<(ItemId, u32)> {
        let mut lit = Vec::new();
        match &self.tool {
            Tool::Align { from, edge, drag, .. } => {
                lit.extend(from.filter(|_| !edge));
                let hover = self.align_hover_pick();
                // By an edge a click picks the edge, so the face behind it stays plain.
                if !matches!(hover, Some(Pick::Edge { .. })) {
                    lit.extend(self.align_grab(self.align_hover).filter(|(_, edge)| !edge).map(|(face, _)| face));
                }
                lit.extend(hover.and_then(|p| if let Pick::Face { body, face } = p { Some((body, face)) } else { None }));
                lit.extend(drag.as_ref().filter(|d| !d.edge).and_then(|d| d.over.as_ref()).map(|over| (over.body, over.index)));
            }
            Tool::Move(t) => lit.extend(t.align.as_deref().filter(|a| !a.edge).map(|a| a.from)),
            _ => {}
        }
        let mut seen = Vec::new();
        lit.retain(|face| {
            let new = !seen.contains(face);
            seen.push(*face);
            new
        });
        lit
    }

    /// Whether a lit face is one Align has picked (or a drag's end) rather than only under the pointer.
    pub(super) fn align_picked_face(&self, on: (ItemId, u32)) -> bool {
        !matches!(&self.tool, Tool::Align { from, edge, drag: None, .. } if *edge || *from != Some(on))
    }

    /// The edges Align draws purple, and whether each is picked: the one to align, the one it is aligned to (or would
    /// be, during a drag), and the one under the pointer that a click would pick.
    pub(super) fn align_lit_edges(&self) -> Vec<(Pick, bool)> {
        let edge = |(body, edge): (ItemId, u32)| Pick::Edge { body, edge };
        let mut lit = Vec::new();
        match &self.tool {
            Tool::Align { from, edge: by_edge, .. } => {
                lit.extend(from.filter(|_| *by_edge).map(|f| (edge(f), true)));
                lit.extend(self.align_drop_edge().map(|p| (p, true)));
                let hover = self.align_hover_pick().filter(|p| matches!(p, Pick::Edge { .. }));
                lit.extend(hover.filter(|p| !lit.iter().any(|(l, _)| l == p)).map(|p| (p, false)));
            }
            Tool::Move(t) => {
                if let Some(al) = t.align.as_deref().filter(|al| al.edge) {
                    lit.push((edge(al.from), true));
                    lit.extend(align_to(&al.to, "edge").map(|on| (edge(on), true)));
                }
            }
            _ => {}
        }
        lit
    }

    /// Whether a world target shows under `c` for what is picked to align: an axis for an edge, a plane's square for a
    /// face. (The other kind takes no clicks away from the model.)
    pub(super) fn align_world_under(&self, c: Pos2) -> bool {
        let Tool::Align { from: Some(_), edge, .. } = &self.tool else { return false };
        if *edge { self.world_axis_under(c).is_some() } else { self.tile_under(c).is_some() }
    }

    /// The face or edge under the pointer that a click would pick in Align: one of the bodies being aligned, or once
    /// that is picked, a target of the same kind.
    fn align_hover_pick(&self) -> Option<Pick> {
        let Tool::Align { items, from, to: None, edge, chosen: true, drag: None, .. } = &self.tool else { return None };
        if self.cursor.is_some_and(|c| self.align_world_under(c)) {
            return None;
        }
        self.hover.filter(|p| match *p {
            Pick::Face { body, face } => (items.contains(&body) || from.is_some() && !edge) && self.align_face_dots(body, face).is_some(),
            Pick::Edge { body, .. } => items.contains(&body) || from.is_some() && *edge,
            _ => false,
        })
    }

    /// A click on a face or edge of the bodies being aligned: it is the one to align, instead of any other; the picked
    /// one again is let go.
    pub(super) fn pick_align_from(&mut self, on: (ItemId, u32), by_edge: bool) {
        let Tool::Align { items, from, edge, from_at, .. } = &mut self.tool else { return };
        let again = *from == Some(on) && *edge == by_edge;
        (*from, *edge, *from_at) = ((!again).then_some(on), by_edge && !again, None);
        self.session.selection = match (again, by_edge) {
            (true, _) => items.iter().map(|&body| Pick::Body { body }).collect(),
            (_, true) => vec![Pick::Edge { body: on.0, edge: on.1 }],
            (_, false) => vec![Pick::Face { body: on.0, face: on.1 }],
        };
    }

    /// The target of an applied Align clicked again is let go: the bodies go back and what aligns stays picked.
    pub(super) fn drop_align_target(&mut self, al: &AlignLive) {
        self.run_live("align", al.request(DVec3::ZERO, 0.0), true);
        self.numeric = None;
        let (body, index) = al.from;
        self.session.selection = vec![if al.edge { Pick::Edge { body, edge: index } } else { Pick::Face { body, face: index } }];
        self.tool = Tool::Align {
            items: al.items.clone(),
            from: Some(al.from),
            to: None,
            flip: al.flip,
            edge: al.edge,
            chosen: true,
            from_at: None,
            drag: None,
        };
    }

    /// Whether Align shows this in its own way, so it doesn't also light up as what a click would select: the face
    /// whose points can be grabbed, and everything while a point is dragged.
    pub(super) fn align_shows(&self, pick: &Pick) -> bool {
        match &self.tool {
            Tool::Align { drag: Some(_), .. } => true,
            Tool::Align { .. } => {
                self.align_hover_pick() == Some(*pick)
                    || matches!(pick, Pick::Face { body, face } if self.align_hover == Some((*body, *face)))
            }
            _ => false,
        }
    }

    /// The straight edge a dragged edge point would land on.
    pub(super) fn align_drop_edge(&self) -> Option<Pick> {
        let Tool::Align { drag: Some(AlignDrag { edge: true, over: Some(over), .. }), .. } = &self.tool else { return None };
        Some(Pick::Edge { body: over.body, edge: over.index })
    }

    /// The pointer on Align's points: a press on one that moves off starts dragging it, the drag follows the cursor,
    /// and letting go aligns onto what is under it. Returns whether a point is (or was just) being dragged.
    pub(super) fn align_drags(&mut self, pressed: bool, released: bool, pointer: Option<Pos2>) -> bool {
        if pressed
            && let Some((body, index, edge, at)) = pointer.and_then(|p| self.align_dot_under(p))
            && let Tool::Align { from, edge: by_edge, from_at, drag, .. } = &mut self.tool
        {
            (*from, *by_edge, *from_at) = (Some((body, index)), edge, None);
            *drag = Some(AlignDrag { from: (body, index), edge, at, over: None });
            self.session.selection = vec![if edge { Pick::Edge { body, edge: index } } else { Pick::Face { body, face: index } }];
        }
        let Tool::Align { drag: Some(held), .. } = &self.tool else { return false };
        if let Some(p) = pointer {
            let over = self.align_drop_under(held, p);
            if let Tool::Align { drag: Some(held), .. } = &mut self.tool {
                held.over = over;
            }
        }
        if released {
            self.release_align_drag();
        }
        true
    }

    /// Escape while a point is dragged: the drag ends, the tool stays, and the rest of the gesture does nothing.
    /// Returns whether there was one.
    pub(in crate::workspace) fn cancel_align_drag(&mut self) -> bool {
        let Tool::Align { drag, .. } = &mut self.tool else { return false };
        let had = drag.take().is_some();
        self.align_let_go |= had;
        had
    }

    /// Align's points, and the drag of one: a dashed line from the grabbed point (a diamond) to the cursor, where a
    /// red disc says nothing is there to land on, or to the drop point, with a square lying on the target there and
    /// the distance along the line.
    pub(super) fn paint_align_drag(&self, painter: &egui::Painter) {
        let Some((on, edge)) = self.align_grab(self.align_hover) else { return };
        let hot = self.align_hot_dot();
        let is_hot = |at: DVec3| hot.is_some_and(|h| h.distance_squared(at) < 1e-12);
        for dot in self.align_points(on, edge) {
            if let Some(at) = self.to_screen(dot.at) {
                paint_dot(painter, at, dot.kind, is_hot(dot.at));
            }
        }
        let Tool::Align { drag: Some(drag), .. } = &self.tool else { return };
        let Some(grabbed) = self.to_screen(drag.at) else { return };
        let white = Color32::from_white_alpha(235);
        let diamond = [vec2(0.0, -5.5), vec2(5.5, 0.0), vec2(0.0, 5.5), vec2(-5.5, 0.0)].map(|d| grabbed + d);
        let mark = |end: Option<Pos2>| {
            if let Some(end) = end {
                painter.add(egui::Shape::dashed_line(&[grabbed, end], Stroke::new(1.3, white), 5.0, 4.0));
            }
            painter.add(egui::Shape::convex_polygon(diamond.to_vec(), Color32::WHITE, Stroke::new(1.0, theme::c(0x2a2a2c))));
        };
        let Some(over) = &drag.over else {
            // Nothing to land on: an arrowhead into a red disc at the cursor.
            let cursor = self.cursor.filter(|c| c.distance(grabbed) > 1.0);
            mark(cursor.map(|c| c - (c - grabbed).normalized() * 6.0));
            if let Some(c) = cursor {
                let dir = (c - grabbed).normalized();
                let (tip, side) = (c - dir * 5.0, dir.rot90() * 4.5);
                painter.add(egui::Shape::convex_polygon(vec![tip, tip - dir * 11.0 + side, tip - dir * 11.0 - side], white, Stroke::NONE));
                painter.circle_filled(c, 6.0, theme::c(0xf0453a));
            }
            return;
        };
        // The target's own points, and a square lying on it at the drop point (facing the viewer on an edge).
        for dot in self.align_points((over.body, over.index), drag.edge) {
            if let Some(at) = self.to_screen(dot.at) {
                paint_dot(painter, at, dot.kind, is_hot(dot.at));
            }
        }
        let end = self.to_screen(over.at);
        mark(end);
        let (_, toward) = self.camera.ray(self.local(end.unwrap_or(grabbed)), self.size());
        let normal = self.align_face_dots(over.body, over.index).filter(|_| !drag.edge).map_or(toward, |f| f.normal);
        let (x, y) = normal.normalize_or(DVec3::Z).any_orthonormal_pair();
        let half = self.camera.world_per_pixel(self.size().y) * 9.0;
        let corners: Vec<Pos2> = [x + y, y - x, -x - y, x - y].into_iter().filter_map(|d| self.to_screen(over.at + d * half)).collect();
        if corners.len() == 4 {
            painter.add(egui::Shape::convex_polygon(
                corners,
                Color32::from_white_alpha(120),
                Stroke::new(1.0, Color32::from_white_alpha(200)),
            ));
        }
        if let Some(end) = end
            && end.distance(grabbed) > 40.0
        {
            let text = format_length(drag.at.distance(over.at), self.session.doc.units);
            axis_pill(painter, grabbed + (end - grabbed) / 2.0, (end - grabbed).normalized(), &text, false);
        }
    }

    /// Where the dragged point would land with the cursor here. The bodies being aligned are looked through. A face's
    /// point lands on a flat face of another body, an edge's on a straight edge of one; anything else is no target.
    pub(in crate::workspace) fn align_drop_under(&self, drag: &AlignDrag, cursor: Pos2) -> Option<AlignDrop> {
        let Tool::Align { items, .. } = &self.tool else { return None };
        let (o, d) = self.camera.ray(self.local(cursor), self.size());
        let hits: Vec<(Pick, f64)> =
            self.hits_through(cursor).into_iter().filter(|(p, _)| p.body().is_none_or(|b| !items.contains(&b))).collect();
        let to_screen = |p| self.to_screen(p);
        if drag.edge {
            // Behind something else an edge isn't under the cursor. The faces it bounds are about as far away as it is.
            let slack = self.camera.world_per_pixel(self.size().y) * 12.0;
            let hidden = |depth: f64| hits.iter().any(|(p, at)| !matches!(p, Pick::Edge { .. }) && *at < depth - slack);
            // Of the straight edges in reach, the one that passes nearest the cursor on screen.
            let straight = hits.iter().filter_map(|&(p, depth)| {
                let Pick::Edge { body, edge } = p else { return None };
                if hidden(depth) {
                    return None;
                }
                let shape = &self.session.doc.body(body)?.shape;
                // An edge the kernel can't read is no target, like a curved one.
                let dots = edge_dots(self.session.kernel.as_ref(), shape, edge).ok().flatten()?;
                let hit = nearest_on_segment(dots[0].at, dots[2].at, o, d);
                Some((self.to_screen(hit)?.distance(cursor), body, edge, dots, hit))
            });
            let (_, body, index, dots, hit) = straight.min_by(|p, q| p.0.total_cmp(&q.0))?;
            let (at, snapped) = snap_drop(&dots, false, hit, cursor, to_screen);
            return Some(AlignDrop { body, index, at, snapped });
        }
        // The nearest face, through its own edges and what is drawn on it.
        let &(nearest, depth) = hits.iter().find(|(p, _)| !matches!(p, Pick::Edge { .. } | Pick::Region { .. }))?;
        let Pick::Face { body, face } = nearest else { return None };
        let dots = self.align_face_dots(body, face)?;
        // On the face itself rather than on its mesh.
        let facing = d.dot(dots.normal);
        let along = if facing.abs() > 1e-9 { (dots.origin - o).dot(dots.normal) / facing } else { depth };
        let (at, snapped) = snap_drop(&dots.dots, dots.round, o + d * along, cursor, to_screen);
        Some(AlignDrop { body, index: face, at, snapped })
    }

    /// The dragged point is let go. Over a target the bodies are aligned, the grabbed point on the drop point, and the
    /// handles come up; over nothing the drag just ends. Returns whether it aligned.
    pub(in crate::workspace) fn release_align_drag(&mut self) -> bool {
        let Tool::Align { items, flip, drag, .. } = &mut self.tool else { return false };
        let Some(AlignDrag { from, edge, at, over: Some(over) }) = drag.take() else { return false };
        let (items, flip) = (items.clone(), *flip);
        let to = align_from((over.body, over.index), edge, Some(over.at));
        let ids: Vec<u64> = items.iter().map(|i| i.0).collect();
        let params = json!({ "from": align_from(from, edge, Some(at)), "to": to, "items": ids, "flip": flip });
        if !self.run_live("align", params, false) {
            return false;
        }
        self.align_gizmo(AlignLive { items, from, to, flip, edge, from_at: Some(at), slide: DVec3::ZERO, turn: 0.0 });
        true
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shapecraft_engine::Session;
    use shapecraft_kernel_occt::OcctKernel;

    use super::*;

    /// A session with one primitive, and that body's shape.
    fn primitive(params: serde_json::Value) -> (Session, Shape) {
        let mut s = Session::new(Arc::new(OcctKernel::new()), "Align");
        s.execute("primitive", &params).unwrap();
        let shape = s.doc.bodies.last().unwrap().shape.clone();
        (s, shape)
    }

    /// The flat face whose normal points up, and the first face that isn't flat (if any).
    fn top_and_curved(s: &Session, shape: &Shape) -> (u32, Option<u32>) {
        let n = s.kernel.face_count(shape).unwrap() as u32;
        let plane = |f| s.kernel.face_plane(shape, f).unwrap();
        let top = (0..n).find(|&f| plane(f).is_some_and(|p| p.normal.z > 0.99)).unwrap();
        (top, (0..n).find(|&f| plane(f).is_none()))
    }

    fn count(dots: &[AlignDot], kind: DotKind) -> usize {
        dots.iter().filter(|d| d.kind == kind).count()
    }

    #[test]
    fn the_first_dot_at_a_point_keeps_its_kind() {
        let mut dots = Vec::new();

        push(&mut dots, DVec3::new(1.0, 2.0, 3.0), DotKind::Corner);
        push(&mut dots, DVec3::new(1.0, 2.0, 3.0 + 1e-7), DotKind::Center);
        push(&mut dots, DVec3::new(1.0, 2.0, 3.1), DotKind::Mid);

        let kept = [
            AlignDot { at: DVec3::new(1.0, 2.0, 3.0), kind: DotKind::Corner },
            AlignDot { at: DVec3::new(1.0, 2.0, 3.1), kind: DotKind::Mid },
        ];
        assert_eq!(dots, kept);
    }

    #[test]
    fn a_box_face_has_corners_midpoints_and_a_center() {
        // Spans x 0..10, y 0..20, z 0..5.
        let (s, shape) = primitive(json!({"kind": "box", "at": [5, 10, 0], "length": 10, "width": 20, "height": 5}));
        let (top, _) = top_and_curved(&s, &shape);

        let face = face_dots(s.kernel.as_ref(), &shape, top).unwrap().unwrap();

        assert!(!face.round);
        assert_eq!(face.dots.len(), 9, "{:?}", face.dots);
        assert_eq!(count(&face.dots, DotKind::Corner), 4);
        assert_eq!(count(&face.dots, DotKind::Mid), 4);
        let centers: Vec<_> = face.dots.iter().filter(|d| d.kind == DotKind::Center).collect();
        assert_eq!(centers.len(), 1);
        assert!(centers[0].at.distance(DVec3::new(5.0, 10.0, 5.0)) < 1e-9, "{:?}", centers[0].at);
        assert!(face.origin.distance(DVec3::new(5.0, 10.0, 5.0)) < 1e-9 && face.normal.distance(DVec3::Z) < 1e-9);
        for (x, y) in [(0.0, 0.0), (10.0, 0.0), (10.0, 20.0), (0.0, 20.0)] {
            let corner = AlignDot { at: DVec3::new(x, y, 5.0), kind: DotKind::Corner };
            assert!(face.dots.iter().any(|d| d.kind == corner.kind && d.at.distance(corner.at) < 1e-9), "no {corner:?}");
        }
        for (x, y) in [(5.0, 0.0), (10.0, 10.0), (5.0, 20.0), (0.0, 10.0)] {
            let mid = AlignDot { at: DVec3::new(x, y, 5.0), kind: DotKind::Mid };
            assert!(face.dots.iter().any(|d| d.kind == mid.kind && d.at.distance(mid.at) < 1e-9), "no {mid:?}");
        }
    }

    #[test]
    fn a_cylinder_end_has_only_its_center() {
        let (s, shape) = primitive(json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 10, "height": 10}));
        let (top, side) = top_and_curved(&s, &shape);

        let end = face_dots(s.kernel.as_ref(), &shape, top).unwrap().unwrap();

        assert!(end.round);
        assert_eq!(end.dots.len(), 1, "{:?}", end.dots);
        assert_eq!(end.dots[0].kind, DotKind::Center);
        assert!(end.dots[0].at.distance(DVec3::new(0.0, 0.0, 10.0)) < 1e-6, "{:?}", end.dots[0].at);
        assert!(face_dots(s.kernel.as_ref(), &shape, side.unwrap()).unwrap().is_none(), "the side isn't flat");
    }

    #[test]
    fn a_straight_edge_has_ends_and_a_middle() {
        let (s, shape) = primitive(json!({"kind": "box", "at": [5, 10, 0], "length": 10, "width": 20, "height": 5}));
        let (top, _) = top_and_curved(&s, &shape);
        let edge = s.kernel.face_edges(&shape, top).unwrap()[0];
        let EdgeCurve::Line { a, b } = s.kernel.edge_curve(&shape, edge).unwrap() else { panic!("a box edge is a line") };

        let [start, mid, end] = edge_dots(s.kernel.as_ref(), &shape, edge).unwrap().unwrap();

        assert_eq!([start.kind, mid.kind, end.kind], [DotKind::Corner, DotKind::Mid, DotKind::Corner]);
        assert!(start.at.distance(a) < 1e-9 && end.at.distance(b) < 1e-9);
        assert!(mid.at.distance((start.at + end.at) / 2.0) < 1e-9);
        assert!((start.at.distance(end.at) - 10.0).abs() < 1e-9 || (start.at.distance(end.at) - 20.0).abs() < 1e-9);

        let (s, shape) = primitive(json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 10, "height": 10}));
        let (top, _) = top_and_curved(&s, &shape);
        let rim = s.kernel.face_edges(&shape, top).unwrap()[0];
        assert!(edge_dots(s.kernel.as_ref(), &shape, rim).unwrap().is_none(), "a rim isn't straight");
    }

    #[test]
    fn snap_drop_prefers_a_nearby_dot_then_the_hit_and_a_round_face_its_center() {
        // One world unit is one pixel.
        let to_screen = |p: DVec3| Some(Pos2::new(p.x as f32, p.y as f32));
        let dot = |x: f64, kind| AlignDot { at: DVec3::new(x, 0.0, 0.0), kind };
        let dots = [dot(0.0, DotKind::Corner), dot(50.0, DotKind::Mid), dot(100.0, DotKind::Corner)];
        let cursor = |x: f32| Pos2::new(x, 0.0);

        let hit = DVec3::new(54.0, 0.0, 3.0);
        assert_eq!(snap_drop(&dots, false, hit, cursor(54.0), to_screen), (dots[1].at, true), "4 px from a dot");
        let hit = DVec3::new(65.0, 0.0, 3.0);
        assert_eq!(snap_drop(&dots, false, hit, cursor(65.0), to_screen), (hit, false), "15 px from the nearest");
        let hit = DVec3::new(94.0, 0.0, 0.0);
        assert_eq!(snap_drop(&dots, false, hit, cursor(94.0), to_screen), (dots[2].at, true), "the nearest one, not the first");
        assert_eq!(snap_drop(&dots, false, hit, cursor(94.0), |_| None), (hit, false), "dots off screen don't snap");

        let center = [dot(7.0, DotKind::Center)];
        let hit = DVec3::new(400.0, 0.0, 0.0);
        assert_eq!(snap_drop(&center, true, hit, cursor(400.0), to_screen), (center[0].at, true), "anywhere on a round face");
    }
}
