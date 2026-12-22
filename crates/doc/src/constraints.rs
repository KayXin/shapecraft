//! Sketch constraints and the solver that keeps them. A constraint ties parts of sketch elements together
//! (an endpoint, a side, a circle); the solver nudges the elements' parameters until every constraint holds,
//! moving as little as possible and leaving locked and pinned elements where they are.

use std::collections::{BTreeMap, BTreeSet};

use glam::DVec2;
use serde::{Deserialize, Serialize};

use crate::ItemId;
use crate::sketch::{SketchEntity, circle_through};
use crate::sketch_ops::{arc_frame, arc_param};

/// A part of a sketch element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Element {
    /// An endpoint, corner or center (see [`point`]).
    Point { entity: u32, index: u32 },
    /// A straight side (see [`segment`]).
    Segment { entity: u32, index: u32 },
    /// A circle or arc.
    Curve { entity: u32 },
    /// The origin as it lies in the sketch, in nanometres (whole numbers, so elements compare exactly): a point
    /// drawn onto it is held there, which is what makes a shape drawn from the origin fully defined.
    Origin { u: i64, v: i64 },
    /// The middle of a rectangle of four lines (see [`crate::rectangle_loop`]), in ascending order: where their ends
    /// average, so it moves smoothly with them while the solver works. Moving it moves the rectangle.
    Center { lines: [u32; 4] },
    /// A body's edge as it lies in the sketch: a point drawn onto it slides along it (`body` and `edge` name the edge in
    /// the body, `shape` is where it lies now). Like the origin it belongs to no curve.
    /// `far` when the edge lies off the sketch's plane and `shape` is where it is straight onto it.
    BodyEdge {
        body: ItemId,
        edge: u32,
        shape: EdgeShape,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        far: bool,
    },
    /// The corner where two of a body's edges meet, in nanometres along the sketch's axes: a point drawn onto it is held there.
    /// `far` as for [`Element::BodyEdge`].
    BodyCorner {
        body: ItemId,
        edges: [u32; 2],
        u: i64,
        v: i64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        far: bool,
    },
}

/// A body edge's curve in the sketch, in nanometres, numbers in the order of [`params`]. An arc's middle number pair is
/// the point halfway along it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeShape {
    Line([i64; 4]),
    Circle([i64; 3]),
    Arc([i64; 6]),
}

fn nm(x: f64) -> Option<i64> {
    (x.is_finite() && x.abs() < 1e9).then(|| (x * 1e6).round() as i64)
}

fn mm(n: i64) -> f64 {
    n as f64 * 1e-6
}

impl EdgeShape {
    /// The shape of a line, circle or arc; `None` for any other curve or one out of range.
    pub fn of(e: &SketchEntity) -> Option<Self> {
        Some(match e {
            SketchEntity::Line { a, b } => EdgeShape::Line([nm(a.x)?, nm(a.y)?, nm(b.x)?, nm(b.y)?]),
            SketchEntity::Circle { center, radius } => EdgeShape::Circle([nm(center.x)?, nm(center.y)?, nm(*radius)?]),
            SketchEntity::Arc { a, mid, b } => {
                // The middle number pair is halfway along the arc, not wherever it was given through: the extreme of the
                // circle on `mid`'s side of the chord.
                let (c, r) = circle_through(*a, *mid, *b)?;
                let n = (*b - *a).perp().normalize_or_zero();
                let side = if (*mid - (*a + *b) / 2.0).dot(n) < 0.0 { -1.0 } else { 1.0 };
                let half = c + n * (r * side);
                EdgeShape::Arc([nm(a.x)?, nm(a.y)?, nm(half.x)?, nm(half.y)?, nm(b.x)?, nm(b.y)?])
            }
            _ => return None,
        })
    }

    pub fn entity(self) -> SketchEntity {
        let p = |x: i64, y: i64| DVec2::new(mm(x), mm(y));
        match self {
            EdgeShape::Line([ax, ay, bx, by]) => SketchEntity::Line { a: p(ax, ay), b: p(bx, by) },
            EdgeShape::Circle([x, y, r]) => SketchEntity::Circle { center: p(x, y), radius: mm(r) },
            EdgeShape::Arc([ax, ay, mx, my, bx, by]) => SketchEntity::Arc { a: p(ax, ay), mid: p(mx, my), b: p(bx, by) },
        }
    }

    /// A line's middle or the point halfway along an arc; a circle has none.
    pub fn middle(self) -> Option<DVec2> {
        match self.entity() {
            SketchEntity::Line { a, b } => Some((a + b) / 2.0),
            SketchEntity::Arc { mid, .. } => Some(mid),
            _ => None,
        }
    }
}

/// What [`Element::entity`] gives for the origin and a body's edges and corners, which belong to no curve.
pub const NO_ENTITY: u32 = u32::MAX;

impl Element {
    pub fn entity(self) -> u32 {
        match self {
            Element::Point { entity, .. } | Element::Segment { entity, .. } | Element::Curve { entity } => entity,
            Element::Center { lines } => lines[0],
            Element::Origin { .. } | Element::BodyEdge { .. } | Element::BodyCorner { .. } => NO_ENTITY,
        }
    }

    /// The origin at sketch point `p`, or `None` when it is out of range.
    pub fn origin_at(p: DVec2) -> Option<Self> {
        Some(Element::Origin { u: nm(p.x)?, v: nm(p.y)? })
    }

    /// Whether it is a fixed place in the sketch that belongs to no curve: the origin, a body's edge or a corner of it.
    pub fn is_fixed(self) -> bool {
        matches!(self, Element::Origin { .. } | Element::BodyEdge { .. } | Element::BodyCorner { .. })
    }

    /// Whether it is a body's edge or a corner of one.
    pub fn on_body(self) -> bool {
        matches!(self, Element::BodyEdge { .. } | Element::BodyCorner { .. })
    }

    /// The same point, side or curve of element `e`. Fixed elements belong to no element and stay as they are.
    #[must_use]
    pub fn with_entity(self, e: u32) -> Self {
        match self {
            Element::Point { index, .. } => Element::Point { entity: e, index },
            Element::Segment { index, .. } => Element::Segment { entity: e, index },
            Element::Curve { .. } => Element::Curve { entity: e },
            Element::Center { .. } | Element::Origin { .. } | Element::BodyEdge { .. } | Element::BodyCorner { .. } => self,
        }
    }

    /// The curves it belongs to: its own, a rectangle's four for its middle, none for the origin or a body's edge.
    pub fn curves(self) -> Vec<u32> {
        match self {
            Element::Origin { .. } | Element::BodyEdge { .. } | Element::BodyCorner { .. } => Vec::new(),
            Element::Center { lines } => lines.to_vec(),
            _ => vec![self.entity()],
        }
    }

    /// The same element on renumbered curves, or `None` when its curve is gone.
    pub fn remapped(self, map: &dyn Fn(u32) -> Option<u32>) -> Option<Element> {
        match self {
            Element::Origin { .. } | Element::BodyEdge { .. } | Element::BodyCorner { .. } => Some(self),
            Element::Center { lines } => {
                let mut l = [map(lines[0])?, map(lines[1])?, map(lines[2])?, map(lines[3])?];
                l.sort_unstable();
                Some(Element::Center { lines: l })
            }
            _ => map(self.entity()).map(|n| self.with_entity(n)),
        }
    }
}

/// How a length dimension measures its two ends (its Distance Type badge): straight between them, or only across
/// the sketch's horizontal or vertical axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Along {
    #[default]
    Absolute,
    Horizontal,
    Vertical,
}

impl Along {
    pub fn is_absolute(&self) -> bool {
        *self == Along::Absolute
    }

    /// The distance from `p` to `q` this way.
    pub fn measure(self, p: DVec2, q: DVec2) -> f64 {
        match self {
            Along::Absolute => p.distance(q),
            Along::Horizontal => (q.x - p.x).abs(),
            Along::Vertical => (q.y - p.y).abs(),
        }
    }
}

/// A curve and its copy in a [`Constraint::Offset`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OffsetPair {
    /// A line, one side of a polygon copied as a line, or a whole circle, arc or polygon.
    pub source: Element,
    pub copy: Element,
    /// 1: to the left of a line's start → end, or away from a center. -1: the other way.
    pub side: i8,
}

/// Where an offset's dimension sits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OffsetSpot {
    /// The pair it is drawn between.
    pub pair: u32,
    /// Where on that pair's source (see [`offset_spot`]); `None` is its middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t: Option<f64>,
    /// Where its value sits on the dimension line, in mm from the source, positive toward the copy; `None` is between
    /// the two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<f64>,
}

/// Where a length's or a distance's value was put, relative to what it measures.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineSpot {
    /// 0 at the first measured end, 1 at the second, less or more past them.
    pub along: f64,
    /// How far the dimension line is from what it measures, in mm: positive is to the left of first end → second,
    /// up for a horizontal length, right for a vertical one, and along the first line for a gap between two.
    pub out: f64,
}

/// Where a circle's diameter was put.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoundSpot {
    /// The value's direction from the center, in radians from the sketch's X axis.
    pub angle: f64,
    /// 0 at the center, 1 at the rim, more outside.
    pub along: f64,
}

/// Where an angle's value was put.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AngleSpot {
    /// The value's distance in mm from the corner (its arc runs just inside); negative puts it in the opposite angle.
    pub out: f64,
    /// 0 on the first side, 1 on the second, less or more past them.
    pub along: f64,
}

/// A moved dimension, in sketch coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedDimension {
    /// The value's place on the dimension line.
    pub label: DVec2,
    /// The dimension line's ends; for a diameter the far rim point, then the one by the value.
    pub line: [DVec2; 2],
    /// Where the extension lines start (the same as `line` where there is none).
    pub ends: [DVec2; 2],
}

/// A moved angle, in sketch coordinates: its arc, run on past a side to reach the value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedArc {
    /// The corner the sides meet at.
    pub center: DVec2,
    /// The value's distance from `center`, in mm. The drawn arc runs inside it (the view draws an angle's 14 px inside,
    /// a sweep's 9 px inside).
    pub radius: f64,
    /// Where the drawn arc starts, in radians, and how far it turns (signed).
    pub start: f64,
    pub sweep: f64,
    /// The directions of the two sides, where its arrows sit.
    pub sides: [f64; 2],
    /// Where the value sits, `radius` from `center`.
    pub label: DVec2,
    /// In the angle opposite the corner's: extension lines run from the center along both sides.
    pub opposite: bool,
}

/// A stored or given number that can place something: not NaN, infinite or absurdly large.
fn usable(x: f64) -> Option<f64> {
    (x.abs() <= 1e9).then_some(x)
}

/// A stored or given fraction of a length (how far along or out a value sits) that can place something: `usable`, and
/// within a thousand times the length.
fn fraction(x: f64) -> Option<f64> {
    (x.abs() <= 1e3).then_some(x)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Constraint {
    Horizontal {
        a: Element,
    },
    Vertical {
        a: Element,
    },
    /// Two points level with each other across the sketch.
    HorizontalPoints {
        a: Element,
        b: Element,
    },
    /// Two points one above the other.
    VerticalPoints {
        a: Element,
        b: Element,
    },
    Parallel {
        a: Element,
        b: Element,
    },
    Perpendicular {
        a: Element,
        b: Element,
    },
    /// Same length (segments) or radius (curves).
    Equal {
        a: Element,
        b: Element,
    },
    /// A point on a point, on a segment's line, or on a curve.
    Coincident {
        a: Element,
        b: Element,
    },
    /// A point at a segment's middle.
    Midpoint {
        a: Element,
        b: Element,
    },
    Concentric {
        a: Element,
        b: Element,
    },
    /// A segment touching a curve, or two curves touching (`inside`: one within the other).
    Tangent {
        a: Element,
        b: Element,
        inside: bool,
    },
    /// Two points mirrored about a segment's line.
    Symmetric {
        a: Element,
        b: Element,
        axis: Element,
    },
    /// The element doesn't move.
    Lock {
        entity: u32,
    },
    /// A point (a line's end, a corner, a center) stays where it was put; the rest of its curve may still move.
    LockPoint {
        a: Element,
        at: DVec2,
    },
    /// A driving dimension: a segment's length (a typed line length, a rectangle's width or height, s11-037/056).
    Distance {
        a: Element,
        value: f64,
        /// Measured straight, or across one sketch axis only.
        #[serde(default, skip_serializing_if = "Along::is_absolute")]
        along: Along,
        /// Where its value was put; `None` is its automatic place.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spot: Option<LineSpot>,
    },
    /// A driving dimension: a circle's or arc's radius.
    Radius {
        a: Element,
        value: f64,
        /// Where a circle's diameter or an arc's radius was put; `None` is its automatic place.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spot: Option<RoundSpot>,
    },
    /// A driving dimension: the angle in degrees between two straight sides, measured between the rays leaving the
    /// corner they share (their nearest ends), as observed s15-006 (an obtuse corner reads 120.9638°).
    Angle {
        a: Element,
        b: Element,
        value: f64,
        /// Where its value was put; `None` is its automatic place.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spot: Option<AngleSpot>,
    },
    /// A driving dimension from a point: to another point (aligned), or square to a straight side's line.
    /// Between two straight sides kept parallel, their gap: measured from the first one's middle.
    PointDistance {
        a: Element,
        b: Element,
        value: f64,
        /// Where its value was put; `None` is its automatic place.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spot: Option<LineSpot>,
    },
    /// A driving dimension: curves and their copies, all the same distance apart.
    Offset {
        pairs: Vec<OffsetPair>,
        value: f64,
        at: OffsetSpot,
    },
}

impl Constraint {
    pub fn elements(&self) -> Vec<Element> {
        match *self {
            Constraint::Horizontal { a } | Constraint::Vertical { a } => vec![a],
            Constraint::Parallel { a, b }
            | Constraint::HorizontalPoints { a, b }
            | Constraint::VerticalPoints { a, b }
            | Constraint::Perpendicular { a, b }
            | Constraint::Equal { a, b }
            | Constraint::Coincident { a, b }
            | Constraint::Midpoint { a, b }
            | Constraint::Concentric { a, b }
            | Constraint::Tangent { a, b, .. }
            | Constraint::Angle { a, b, .. }
            | Constraint::PointDistance { a, b, .. } => vec![a, b],
            Constraint::Symmetric { a, b, axis } => vec![a, b, axis],
            Constraint::Lock { entity } => vec![Element::Curve { entity }],
            Constraint::LockPoint { a, .. } => vec![a],
            Constraint::Distance { a, .. } | Constraint::Radius { a, .. } => vec![a],
            Constraint::Offset { ref pairs, .. } => pairs.iter().flat_map(|p| [p.source, p.copy]).collect(),
        }
    }

    /// Whether it points at a body's edge or corner.
    pub fn on_body(&self) -> bool {
        self.elements().iter().any(|e| e.on_body())
    }

    pub fn entities(&self) -> BTreeSet<u32> {
        self.elements().iter().flat_map(|e| e.curves()).collect()
    }

    /// The same constraint on other elements, given in the order of [`Constraint::elements`].
    pub fn with_elements(&self, els: &[Element]) -> Option<Constraint> {
        let el = |i: usize| els.get(i).copied();
        Some(match *self {
            Constraint::Horizontal { .. } => Constraint::Horizontal { a: el(0)? },
            Constraint::Vertical { .. } => Constraint::Vertical { a: el(0)? },
            Constraint::HorizontalPoints { .. } => Constraint::HorizontalPoints { a: el(0)?, b: el(1)? },
            Constraint::VerticalPoints { .. } => Constraint::VerticalPoints { a: el(0)?, b: el(1)? },
            Constraint::Parallel { .. } => Constraint::Parallel { a: el(0)?, b: el(1)? },
            Constraint::Perpendicular { .. } => Constraint::Perpendicular { a: el(0)?, b: el(1)? },
            Constraint::Equal { .. } => Constraint::Equal { a: el(0)?, b: el(1)? },
            Constraint::Coincident { .. } => Constraint::Coincident { a: el(0)?, b: el(1)? },
            Constraint::Midpoint { .. } => Constraint::Midpoint { a: el(0)?, b: el(1)? },
            Constraint::Concentric { .. } => Constraint::Concentric { a: el(0)?, b: el(1)? },
            Constraint::Tangent { inside, .. } => Constraint::Tangent { a: el(0)?, b: el(1)?, inside },
            Constraint::Symmetric { .. } => Constraint::Symmetric { a: el(0)?, b: el(1)?, axis: el(2)? },
            Constraint::Lock { .. } => Constraint::Lock { entity: el(0)?.entity() },
            Constraint::LockPoint { at, .. } => Constraint::LockPoint { a: el(0)?, at },
            Constraint::Distance { value, along, spot, .. } => Constraint::Distance { a: el(0)?, value, along, spot },
            Constraint::Radius { value, spot, .. } => Constraint::Radius { a: el(0)?, value, spot },
            Constraint::Angle { value, spot, .. } => Constraint::Angle { a: el(0)?, b: el(1)?, value, spot },
            Constraint::PointDistance { value, spot, .. } => Constraint::PointDistance { a: el(0)?, b: el(1)?, value, spot },
            Constraint::Offset { ref pairs, value, at } => {
                let moved = |(i, p): (usize, &OffsetPair)| Some(OffsetPair { source: el(2 * i)?, copy: el(2 * i + 1)?, ..*p });
                Constraint::Offset { pairs: pairs.iter().enumerate().map(moved).collect::<Option<_>>()?, value, at }
            }
        })
    }

    /// The same constraint on renumbered elements, or `None` when one of them is gone (an offset keeps the pairs that
    /// are left).
    pub fn remapped(&self, map: &dyn Fn(u32) -> Option<u32>) -> Option<Constraint> {
        let m = |e: Element| e.remapped(map);
        Some(match *self {
            Constraint::Horizontal { a } => Constraint::Horizontal { a: m(a)? },
            Constraint::Vertical { a } => Constraint::Vertical { a: m(a)? },
            Constraint::HorizontalPoints { a, b } => Constraint::HorizontalPoints { a: m(a)?, b: m(b)? },
            Constraint::VerticalPoints { a, b } => Constraint::VerticalPoints { a: m(a)?, b: m(b)? },
            Constraint::Parallel { a, b } => Constraint::Parallel { a: m(a)?, b: m(b)? },
            Constraint::Perpendicular { a, b } => Constraint::Perpendicular { a: m(a)?, b: m(b)? },
            Constraint::Equal { a, b } => Constraint::Equal { a: m(a)?, b: m(b)? },
            Constraint::Coincident { a, b } => Constraint::Coincident { a: m(a)?, b: m(b)? },
            Constraint::Midpoint { a, b } => Constraint::Midpoint { a: m(a)?, b: m(b)? },
            Constraint::Concentric { a, b } => Constraint::Concentric { a: m(a)?, b: m(b)? },
            Constraint::Tangent { a, b, inside } => Constraint::Tangent { a: m(a)?, b: m(b)?, inside },
            Constraint::Symmetric { a, b, axis } => Constraint::Symmetric { a: m(a)?, b: m(b)?, axis: m(axis)? },
            Constraint::Lock { entity } => Constraint::Lock { entity: map(entity)? },
            Constraint::LockPoint { a, at } => Constraint::LockPoint { a: m(a)?, at },
            Constraint::Distance { a, value, along, spot } => Constraint::Distance { a: m(a)?, value, along, spot },
            Constraint::Radius { a, value, spot } => Constraint::Radius { a: m(a)?, value, spot },
            Constraint::Angle { a, b, value, spot } => Constraint::Angle { a: m(a)?, b: m(b)?, value, spot },
            Constraint::PointDistance { a, b, value, spot } => Constraint::PointDistance { a: m(a)?, b: m(b)?, value, spot },
            Constraint::Offset { ref pairs, value, at } => {
                let mut left = Vec::new();
                let mut spot = OffsetSpot::default();
                for (i, p) in (0..).zip(pairs) {
                    let (Some(source), Some(copy)) = (m(p.source), m(p.copy)) else { continue };
                    if i == at.pair {
                        spot = OffsetSpot { pair: left.len() as u32, ..at };
                    }
                    left.push(OffsetPair { source, copy, side: p.side });
                }
                if left.is_empty() {
                    return None;
                }
                Constraint::Offset { pairs: left, value, at: spot }
            }
        })
    }

    /// The name shown for it ("Parallel").
    pub fn label(&self) -> &'static str {
        match self {
            Constraint::Horizontal { .. } | Constraint::HorizontalPoints { .. } => "Horizontal",
            Constraint::Vertical { .. } | Constraint::VerticalPoints { .. } => "Vertical",
            Constraint::Parallel { .. } => "Parallel",
            Constraint::Perpendicular { .. } => "Perpendicular",
            Constraint::Equal { .. } => "Equal",
            Constraint::Coincident { .. } => "Coincident",
            Constraint::Midpoint { .. } => "Midpoint",
            Constraint::Concentric { .. } => "Concentric",
            Constraint::Tangent { .. } => "Tangent",
            Constraint::Symmetric { .. } => "Symmetry",
            Constraint::Lock { .. } | Constraint::LockPoint { .. } => "Lock",
            Constraint::Distance { .. } => "Distance",
            Constraint::Radius { .. } => "Radius",
            Constraint::Angle { .. } => "Angle",
            Constraint::PointDistance { .. } => "Distance",
            Constraint::Offset { .. } => "Offset",
        }
    }

    /// An offset as ordinary constraints: each line parallel to its source at the distance, each circle or arc sharing
    /// its center (nothing says the same of a whole polygon). Any other constraint is itself.
    pub fn spelled_out(&self) -> Vec<Constraint> {
        let Constraint::Offset { pairs, value, .. } = self else { return vec![self.clone()] };
        pairs
            .iter()
            .flat_map(|p| match (p.source, p.copy) {
                (a @ Element::Segment { .. }, b @ Element::Segment { entity, .. }) => vec![
                    Constraint::Parallel { a, b },
                    Constraint::PointDistance { a: Element::Point { entity, index: 0 }, b: a, value: *value, spot: None },
                ],
                (a, b) => vec![Constraint::Concentric { a, b }],
            })
            .collect()
    }

    /// Whether both are the same dimension: its kind, Distance Type, and elements in the same order, whatever the value.
    ///
    /// For lengths, radii, distances, angles and offsets (by their pairs of curves).
    pub fn same_dimension(&self, o: &Constraint) -> bool {
        match (self, o) {
            (Constraint::Distance { a, along, .. }, Constraint::Distance { a: b, along: other, .. }) => (a, along) == (b, other),
            (Constraint::Radius { a, .. }, Constraint::Radius { a: b, .. }) => a == b,
            (Constraint::PointDistance { a, b, .. }, Constraint::PointDistance { a: x, b: y, .. })
            | (Constraint::Angle { a, b, .. }, Constraint::Angle { a: x, b: y, .. }) => (a, b) == (x, y),
            (Constraint::Offset { pairs, .. }, Constraint::Offset { pairs: other, .. }) => {
                pairs.len() == other.len() && pairs.iter().zip(other).all(|(p, q)| (p.source, p.copy) == (q.source, q.copy))
            }
            _ => false,
        }
    }

    /// Where a moved dimension is drawn.
    ///
    /// `None` when it is in its automatic place, can't be moved, or its stored numbers are unusable.
    pub fn placed(&self, es: &[SketchEntity]) -> Option<PlacedDimension> {
        match *self {
            Constraint::Radius { a, spot: Some(spot), .. } if arc_of(es, a).is_some() => {
                let (center, radius, start, sweep) = arc_of(es, a)?;
                radius_leader(center, radius, Some((start, sweep)), spot)
            }
            Constraint::Offset { ref pairs, value, at: OffsetSpot { pair, t: Some(t), out: Some(out) } } => {
                let p = pairs.get(pair as usize)?;
                offset_placed(es, p, f64::from(p.side) * value, usable(t)?, usable(out)?)
            }
            Constraint::Radius { a, spot: Some(RoundSpot { angle, along }), .. } => {
                let (center, radius) = circle_of(es, a)?;
                let out = DVec2::from_angle(usable(angle)?) * radius;
                let line = [center - out, center + out];
                Some(PlacedDimension { label: center + out * usable(along).filter(|t| *t >= 0.0)?, line, ends: line })
            }
            Constraint::Distance { spot: Some(spot), .. } | Constraint::PointDistance { spot: Some(spot), .. } => {
                let rail = self.rail(es)?;
                let out = usable(spot.out)?;
                let line = [rail.from + rail.n * out, rail.to + rail.n * out];
                let label = line[0].lerp(line[1], usable(spot.along)?);
                let ends = match rail.measured {
                    Measured::Points(ends) => ends,
                    // A line's nearest end when the dimension line is past it, else no extension line.
                    Measured::Lines(sides) => {
                        let t = |p: DVec2| (p - rail.from).dot(rail.n);
                        let end = |(p, q): (DVec2, DVec2), own: DVec2| {
                            let (low, high) = if t(p) <= t(q) { (p, q) } else { (q, p) };
                            if out > t(high) {
                                high
                            } else if out < t(low) {
                                low
                            } else {
                                own
                            }
                        };
                        [end(sides[0], line[0]), end(sides[1], line[1])]
                    }
                };
                Some(PlacedDimension { label, line, ends })
            }
            _ => None,
        }
    }

    /// The same dimension with its value moved to `p`, or as near as it goes; `None` when it can't be moved.
    pub fn placed_at(&self, es: &[SketchEntity], p: DVec2) -> Option<Constraint> {
        let p = DVec2::new(usable(p.x)?, usable(p.y)?);
        let mut moved = self.clone();
        match &mut moved {
            Constraint::Radius { a, spot, .. } if arc_of(es, *a).is_some() => {
                let (center, radius, start, sweep) = arc_of(es, *a)?;
                let leader = leader_spot(center, radius, (start, sweep), p);
                fraction(leader.along)?;
                *spot = Some(leader);
            }
            Constraint::Angle { a, b, value, spot } => {
                let (center, start, sweep) = corner_of(es, *a, *b, *value)?;
                *spot = Some(angle_spot(center, start, sweep, p, true)?);
            }
            Constraint::Offset { pairs, value, at } => {
                let pair = pairs.get(at.pair as usize)?;
                let v = f64::from(pair.side) * *value;
                let t = offset_t(es, pair.source, p)?;
                let (from, to) = offset_base(es, pair, v, t)?;
                let u = (to - from).try_normalize()?;
                (at.t, at.out) = (Some(t), Some(usable((p - from).dot(u))?));
            }
            Constraint::Radius { a, spot, .. } => {
                let (center, radius) = circle_of(es, *a)?;
                let d = p - center;
                *spot = Some(RoundSpot { angle: d.to_angle(), along: d.length() / radius });
            }
            Constraint::Distance { spot, .. } | Constraint::PointDistance { spot, .. } => {
                let rail = self.rail(es)?;
                let (d, across) = (p - rail.from, rail.to - rail.from);
                *spot = Some(LineSpot { along: usable(d.dot(across) / across.length_squared())?, out: d.dot(rail.n) });
            }
            _ => return None,
        }
        Some(moved)
    }

    /// Where a moved angle is drawn; `None` when it is in its automatic place or its stored numbers are unusable.
    pub fn placed_arc(&self, es: &[SketchEntity]) -> Option<PlacedArc> {
        let Constraint::Angle { a, b, value, spot: Some(spot) } = *self else { return None };
        let (center, start, sweep) = corner_of(es, a, b, value)?;
        angle_arc(center, start, sweep, spot)
    }

    /// How a length or a distance is laid out; `None` when it measures nothing.
    fn rail(&self, es: &[SketchEntity]) -> Option<Rail> {
        let aligned =
            |p: DVec2, q: DVec2| Rail { from: p, to: q, n: (q - p).normalize_or_zero().perp(), measured: Measured::Points([p, q]) };
        let rail = match *self {
            Constraint::Distance { a, along, .. } => {
                let (p, q) = segment_of(es, a)?;
                let m = (p + q) / 2.0;
                let measured = Measured::Points([p, q]);
                match along {
                    Along::Absolute => aligned(p, q),
                    Along::Horizontal => Rail { from: DVec2::new(p.x, m.y), to: DVec2::new(q.x, m.y), n: DVec2::Y, measured },
                    Along::Vertical => Rail { from: DVec2::new(m.x, p.y), to: DVec2::new(m.x, q.y), n: DVec2::X, measured },
                }
            }
            Constraint::PointDistance { a, b, .. } => match (segment_of(es, a), segment_of(es, b)) {
                (Some(s), Some(t)) => {
                    let n = (s.1 - s.0).try_normalize()?;
                    let (from, across) = ((s.0 + s.1) / 2.0, n.perp());
                    let to = from + across * ((t.0 + t.1) / 2.0 - from).dot(across);
                    Rail { from, to, n, measured: Measured::Lines([s, t]) }
                }
                (None, Some(t)) => {
                    let (p, d) = (point_of(es, a)?, (t.1 - t.0).try_normalize()?);
                    aligned(p, t.0 + d * (p - t.0).dot(d))
                }
                (None, None) => aligned(point_of(es, a)?, point_of(es, b)?),
                (Some(_), None) => return None,
            },
            _ => return None,
        };
        (rail.from.distance(rail.to) > 1e-9).then_some(rail)
    }
}

/// A radius drawn as a leader from `spot`: `line` runs to the rim where its arrow sits, from the center while the value is
/// inside, else from the value (outside, or past the center on the far side). On an arc (`span`: start and signed sweep)
/// whose rim point lies outside it, `ends` are that point and the arc's nearer end, for a thin arc between them.
pub fn radius_leader(center: DVec2, radius: f64, span: Option<(f64, f64)>, spot: RoundSpot) -> Option<PlacedDimension> {
    let (angle, along) = (usable(spot.angle)?, fraction(spot.along)?);
    if !(radius > 1e-9 && radius < 1e9) {
        return None;
    }
    let dir = DVec2::from_angle(angle);
    let (rim, label) = (center + dir * radius, center + dir * along * radius);
    let from = if (0.0..1.0).contains(&along) { center } else { label };
    let end = span.filter(|&(start, sweep)| arc_param(center, start, sweep, rim).is_none()).map(|(start, sweep)| {
        let (a, b) = (center + DVec2::from_angle(start) * radius, center + DVec2::from_angle(start + sweep) * radius);
        if a.distance(rim) <= b.distance(rim) { a } else { b }
    });
    Some(PlacedDimension { label, line: [from, rim], ends: [rim, end.unwrap_or(rim)] })
}

/// Where an arc's radius goes for `p`: toward it; but from inside the rim, toward a side the arc doesn't reach while the
/// arc lies on the far side, through the center to it.
fn leader_spot(center: DVec2, radius: f64, (start, sweep): (f64, f64), p: DVec2) -> RoundSpot {
    let d = p - center;
    let toward = RoundSpot { angle: d.to_angle(), along: d.length() / radius };
    let on = |q: DVec2| arc_param(center, start, sweep, q).is_some();
    if d.length() < radius && d.length() > 1e-12 && !on(p) && on(center - d) {
        RoundSpot { angle: (-d).to_angle(), along: -d.length() / radius }
    } else {
        toward
    }
}

/// The arc an angle is drawn on for `spot` (see [`AngleSpot`]), between sides at `start` and `start + sweep` from
/// `center`.
pub fn angle_arc(center: DVec2, start: f64, sweep: f64, spot: AngleSpot) -> Option<PlacedArc> {
    let (out, along) = (usable(spot.out)?, fraction(spot.along)?);
    if sweep.abs() < 1e-9 || !sweep.is_finite() {
        return None;
    }
    let opposite = out < 0.0;
    let base = if opposite { start + std::f64::consts::PI } else { start };
    let (low, high) = (along.min(0.0), along.max(1.0));
    Some(PlacedArc {
        center,
        radius: out.abs(),
        start: base + low * sweep,
        sweep: (high - low) * sweep,
        sides: [base, base + sweep],
        label: center + DVec2::from_angle(base + along * sweep) * out.abs(),
        opposite,
    })
}

/// The spot that puts an angle's value at `p` (see [`angle_arc`]). Inside the angle, or in the one opposite when
/// `opposite` allows it; anywhere else, past the nearer side.
pub fn angle_spot(center: DVec2, start: f64, sweep: f64, p: DVec2, opposite: bool) -> Option<AngleSpot> {
    use std::f64::consts::{PI, TAU};
    let d = p - center;
    let w = sweep.abs();
    if w < 1e-9 || !w.is_finite() || d.length() < 1e-12 {
        return None;
    }
    // How far round from the first side, the way the angle turns.
    let u = ((d.to_angle() - start) * sweep.signum()).rem_euclid(TAU);
    let (out, u) = if opposite && w < PI && (PI..=PI + w).contains(&u) {
        (-d.length(), u - PI)
    } else if u > w && u > w + (TAU - w) / 2.0 {
        (d.length(), u - TAU)
    } else {
        (d.length(), u)
    };
    Some(AngleSpot { out: usable(out)?, along: fraction(u / w)? })
}

/// An arc's center, radius, start and signed sweep, when `el` is a whole arc that isn't straight.
fn arc_of(es: &[SketchEntity], el: Element) -> Option<(DVec2, f64, f64, f64)> {
    match (el, es.get(el.entity() as usize)?) {
        (Element::Curve { .. }, SketchEntity::Arc { a, mid, b }) => arc_frame(*a, *mid, *b).filter(|f| f.1 < 1e9),
        _ => None,
    }
}

/// The corner an angle of `value` degrees between two straight sides is measured at ([`angle_rays`]), and the angle
/// between them as a start and a signed sweep (the short way).
fn corner_of(es: &[SketchEntity], a: Element, b: Element, value: f64) -> Option<(DVec2, f64, f64)> {
    let (center, d1, d2) = angle_rays(segment_of(es, a)?, segment_of(es, b)?, Some(value));
    if d1.length() < 1e-9 || d2.length() < 1e-9 {
        return None;
    }
    let sweep = cross(d1, d2).atan2(d1.dot(d2));
    (sweep.abs() > 1e-9).then_some((center, d1.to_angle(), sweep))
}

/// Where on `source` an offset's moved value is, for `p`: like [`offset_spot`], but past a line's or an arc's ends.
fn offset_t(es: &[SketchEntity], source: Element, p: DVec2) -> Option<f64> {
    use std::f64::consts::TAU;
    if let Some((a, b)) = segment_of(es, source) {
        let d = b - a;
        return usable((p - a).dot(d) / d.length_squared().max(1e-24));
    }
    if let Some(SketchEntity::Arc { a, mid, b }) = es.get(source.entity() as usize) {
        let (c, _, start, sweep) = arc_frame(*a, *mid, *b)?;
        let mut f = ((p - c).to_angle() - start) * sweep.signum();
        f = f.rem_euclid(TAU);
        if f > sweep.abs() + (TAU - sweep.abs()) / 2.0 {
            f -= TAU;
        }
        return usable(f / sweep.abs());
    }
    offset_spot(es, source, p)
}

/// An offset's dimension at `t` on its source (not held to the source's ends): the points on the source and on the copy.
fn offset_base(es: &[SketchEntity], pair: &OffsetPair, v: f64, t: f64) -> Option<(DVec2, DVec2)> {
    if let Some((a, b)) = segment_of(es, pair.source) {
        let p = a + (b - a) * t;
        return Some((p, p + (b - a).try_normalize()?.perp() * v));
    }
    match es.get(pair.source.entity() as usize)? {
        SketchEntity::Circle { center, radius } => {
            let n = DVec2::from_angle(t);
            Some((*center + n * *radius, *center + n * (radius + v)))
        }
        SketchEntity::Arc { a, mid, b } => {
            let (c, r, start, sweep) = arc_frame(*a, *mid, *b)?;
            let n = DVec2::from_angle(start + sweep * t);
            Some((c + n * r, c + n * (r + v)))
        }
        _ => {
            let at = Constraint::Offset {
                pairs: vec![*pair],
                value: v * f64::from(pair.side),
                at: OffsetSpot { pair: 0, t: Some(t), out: None },
            };
            offset_ends(es, &at)
        }
    }
}

/// A moved offset's dimension: the line from source to copy at `t`, its value `out` along it, and where its extension
/// lines start (the nearer end of each curve when past it, else the line's own ends).
fn offset_placed(es: &[SketchEntity], pair: &OffsetPair, v: f64, t: f64, out: f64) -> Option<PlacedDimension> {
    let (from, to) = offset_base(es, pair, v, t)?;
    let u = (to - from).try_normalize()?;
    let nearest = |el: Element, q: DVec2| -> Option<DVec2> {
        if let Some((a, b)) = segment_of(es, el) {
            let d = b - a;
            return Some(a + d * ((q - a).dot(d) / d.length_squared().max(1e-24)).clamp(0.0, 1.0));
        }
        match es.get(el.entity() as usize)? {
            SketchEntity::Arc { a, mid, b } => {
                let (c, _, start, sweep) = arc_frame(*a, *mid, *b)?;
                Some(if arc_param(c, start, sweep, q).is_some() {
                    q
                } else if a.distance(q) <= b.distance(q) {
                    *a
                } else {
                    *b
                })
            }
            _ => Some(q),
        }
    };
    Some(PlacedDimension { label: from + u * out, line: [from, to], ends: [nearest(pair.source, from)?, nearest(pair.copy, to)?] })
}

/// A dimension line before it is moved out: its two ends, and the direction it moves in.
struct Rail {
    from: DVec2,
    to: DVec2,
    n: DVec2,
    measured: Measured,
}

/// What the extension lines of a dimension start from.
enum Measured {
    Points([DVec2; 2]),
    Lines([(DVec2, DVec2); 2]),
}

/// A whole circle's center and radius (an arc's radius isn't drawn across it).
fn circle_of(es: &[SketchEntity], el: Element) -> Option<(DVec2, f64)> {
    match (el, es.get(el.entity() as usize)?) {
        (Element::Curve { .. }, SketchEntity::Circle { center, radius }) if *radius > 1e-9 => Some((*center, *radius)),
        _ => None,
    }
}

/// The pair linking curve `source` to `copy`, `value` away from it, or `None` when they aren't an offset of each other.
pub fn offset_pair(es: &[SketchEntity], source: u32, copy: u32, value: f64, tol: f64) -> Option<OffsetPair> {
    let (from, to) = (es.get(source as usize)?, es.get(copy as usize)?);
    if let SketchEntity::Line { a, b } = *to {
        // The side it runs along, the nearest one when several lie on the same line.
        let middle = |s: (DVec2, DVec2)| (s.0 + s.1) / 2.0;
        return (0..)
            .zip(segments(from))
            .filter_map(|(index, s)| {
                let (da, db) = (line_distance(a, s), line_distance(b, s));
                let fits = (da.abs() - value).abs() < tol && (da - db).abs() < tol;
                fits.then_some((middle(s).distance(middle((a, b))), index, da))
            })
            .min_by(|p, q| p.0.total_cmp(&q.0))
            .map(|(_, index, d)| OffsetPair {
                source: Element::Segment { entity: source, index },
                copy: Element::Segment { entity: copy, index: 0 },
                side: if d < 0.0 { -1 } else { 1 },
            });
    }
    let round = |e: &SketchEntity| matches!(e, SketchEntity::Circle { .. } | SketchEntity::Arc { .. });
    if !(round(from) && round(to) || matches!((from, to), (SketchEntity::Polygon { .. }, SketchEntity::Polygon { .. }))) {
        return None;
    }
    let pair = |side| OffsetPair { source: Element::Curve { entity: source }, copy: Element::Curve { entity: copy }, side };
    [pair(1), pair(-1)].into_iter().find(|p| pair_residuals(es, p, value).is_some_and(|r| r.iter().all(|v| v.abs() < tol)))
}

/// Reads the offsets' sides off the sketch again after their copies moved from where they were in `old`: a mirrored
/// line has its copy on its other hand, and so has an outline turned past its own side. Offsets that hold, or that
/// don't hold either way, stay as they are.
pub fn reread_offsets(old: &[SketchEntity], es: &[SketchEntity], cs: &mut [Constraint]) {
    let size = es.iter().flat_map(points).fold(1.0f64, |m, p| m.max(p.length()));
    let tol = size * 1e-6;
    for c in cs {
        let holds = error(es, std::slice::from_ref(c)) < tol;
        let Constraint::Offset { pairs, value, .. } = c else { continue };
        let moved = |p: &OffsetPair| es.get(p.copy.entity() as usize) != old.get(p.copy.entity() as usize);
        if holds || !pairs.iter().any(moved) {
            continue;
        }
        let read = |p: &OffsetPair| offset_pair(es, p.source.entity(), p.copy.entity(), *value, tol);
        if let Some(now) = pairs.iter().map(read).collect() {
            *pairs = now;
        }
    }
}

/// How far a pair is from lying `value` apart.
fn pair_residuals(es: &[SketchEntity], pair: &OffsetPair, value: f64) -> Option<Vec<f64>> {
    let v = f64::from(pair.side) * value;
    if let Some(s) = segment_of(es, pair.source) {
        let (a, b) = segment_of(es, pair.copy)?;
        return Some(vec![line_distance(a, s) - v, line_distance(b, s) - v]);
    }
    let ((c0, r0), (c1, r1)) = (curve_of(es, pair.source)?, curve_of(es, pair.copy)?);
    let d = c1 - c0;
    match (es.get(pair.source.entity() as usize)?, es.get(pair.copy.entity() as usize)?) {
        (SketchEntity::Polygon { sides, angle: a0, .. }, SketchEntity::Polygon { sides: n, angle: a1, .. }) => {
            // The sides move by the offset, the corners by more.
            (sides == n).then(|| vec![d.x, d.y, (a1 - a0) * r0, (r1 - r0) * half_corner(*sides).cos() - v])
        }
        (SketchEntity::Polygon { .. }, _) | (_, SketchEntity::Polygon { .. }) => None,
        _ => Some(vec![d.x, d.y, (r1 - r0) - v]),
    }
}

/// Half the angle a polygon's side spans at its center.
fn half_corner(sides: u32) -> f64 {
    std::f64::consts::PI / f64::from(sides.max(3))
}

/// The place on `source` nearest `p`, as [`OffsetSpot::t`] keeps it: 0 to 1 along a line or an arc, a circle's angle in
/// radians, and on a whole polygon the side's number plus 0 to 1 along it.
pub fn offset_spot(es: &[SketchEntity], source: Element, p: DVec2) -> Option<f64> {
    let along = |(a, b): (DVec2, DVec2)| ((p - a).dot(b - a) / (b - a).length_squared().max(1e-24)).clamp(0.0, 1.0);
    if let Some(s) = segment_of(es, source) {
        return Some(along(s));
    }
    match es.get(source.entity() as usize)? {
        SketchEntity::Circle { center, .. } => Some((p - *center).to_angle()),
        SketchEntity::Arc { a, mid, b } => {
            let (c, _, start, sweep) = arc_frame(*a, *mid, *b)?;
            let end = if p.distance(*a) <= p.distance(*b) { 0.0 } else { 1.0 };
            Some(arc_param(c, start, sweep, p).unwrap_or(end))
        }
        e @ SketchEntity::Polygon { .. } => segments(e)
            .into_iter()
            .enumerate()
            .map(|(i, s)| (s.0.lerp(s.1, along(s)).distance(p), i as f64 + along(s).min(1.0 - 1e-9)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, t)| t),
        _ => None,
    }
}

/// The two ends of an offset's dimension: on the source at its spot, and square to it on the copy.
pub fn offset_ends(es: &[SketchEntity], c: &Constraint) -> Option<(DVec2, DVec2)> {
    let Constraint::Offset { pairs, value, at } = c else { return None };
    let pair = pairs.get(at.pair as usize)?;
    let v = f64::from(pair.side) * value;
    let t = at.t.filter(|t| t.is_finite());
    // Straight: moved along the side to where the copy is, so it doesn't end beside a shorter one.
    let straight = |s: (DVec2, DVec2), copy: (DVec2, DVec2), t: f64, v: f64| {
        let d = s.1 - s.0;
        let place = |p: DVec2| (p - s.0).dot(d) / d.length_squared().max(1e-24);
        let (c0, c1) = (place(copy.0), place(copy.1));
        let (low, high) = (c0.min(c1).max(0.0), c0.max(c1).min(1.0));
        let t = t.clamp(0.0, 1.0);
        let p = s.0 + d * if low <= high { t.clamp(low, high) } else { t };
        (p, p + d.normalize_or_zero().perp() * v)
    };
    if let Some(s) = segment_of(es, pair.source) {
        return Some(straight(s, segment_of(es, pair.copy)?, t.unwrap_or(0.5), v));
    }
    let copy = es.get(pair.copy.entity() as usize)?;
    match es.get(pair.source.entity() as usize)? {
        SketchEntity::Circle { center, radius } => {
            let n = DVec2::from_angle(t.unwrap_or(0.0));
            Some((*center + n * *radius, *center + n * (radius + v)))
        }
        SketchEntity::Arc { a, mid, b } => {
            let (c, r, start, sweep) = arc_frame(*a, *mid, *b)?;
            let n = DVec2::from_angle(start + sweep * t.unwrap_or(0.5).clamp(0.0, 1.0));
            Some((c + n * r, c + n * (r + v)))
        }
        e @ SketchEntity::Polygon { sides, .. } => {
            let t = t.unwrap_or(0.5).clamp(0.0, f64::from((*sides).max(3)) - 1e-9);
            let k = t.floor() as usize;
            // Its corners run counter-clockwise: the outside is to the right.
            Some(straight(*segments(e).get(k)?, *segments(copy).get(k)?, t.fract(), -v))
        }
        _ => None,
    }
}

/// The numbers that place an element (what the solver may change).
pub fn params(e: &SketchEntity) -> Vec<f64> {
    match e {
        SketchEntity::Line { a, b } => vec![a.x, a.y, b.x, b.y],
        SketchEntity::Rectangle { min, max } => vec![min.x, min.y, max.x, max.y],
        SketchEntity::Circle { center, radius } => vec![center.x, center.y, *radius],
        SketchEntity::Polygon { center, radius, angle, .. } => vec![center.x, center.y, *radius, *angle],
        SketchEntity::Arc { a, mid, b } => vec![a.x, a.y, mid.x, mid.y, b.x, b.y],
        SketchEntity::Ellipse { center, rx, ry, angle } => vec![center.x, center.y, *rx, *ry, *angle],
        SketchEntity::Spline { points } | SketchEntity::ControlSpline { poles: points } => points.iter().flat_map(|p| [p.x, p.y]).collect(),
        SketchEntity::Text { origin, .. } => vec![origin.x, origin.y],
    }
}

pub fn with_params(e: &SketchEntity, v: &[f64]) -> SketchEntity {
    let p = |i: usize| DVec2::new(v.get(i).copied().unwrap_or(0.0), v.get(i + 1).copied().unwrap_or(0.0));
    let s = |i: usize| v.get(i).copied().unwrap_or(0.0);
    match e {
        SketchEntity::Line { .. } => SketchEntity::Line { a: p(0), b: p(2) },
        SketchEntity::Rectangle { .. } => SketchEntity::Rectangle { min: p(0), max: p(2) },
        SketchEntity::Circle { .. } => SketchEntity::Circle { center: p(0), radius: s(2) },
        SketchEntity::Polygon { sides, inner, .. } => {
            SketchEntity::Polygon { center: p(0), radius: s(2), sides: *sides, angle: s(3), inner: *inner }
        }
        SketchEntity::Arc { .. } => SketchEntity::Arc { a: p(0), mid: p(2), b: p(4) },
        SketchEntity::Ellipse { .. } => SketchEntity::Ellipse { center: p(0), rx: s(2), ry: s(3), angle: s(4) },
        SketchEntity::Spline { points } => SketchEntity::Spline { points: (0..points.len()).map(|i| p(i * 2)).collect() },
        SketchEntity::ControlSpline { poles } => SketchEntity::ControlSpline { poles: (0..poles.len()).map(|i| p(i * 2)).collect() },
        SketchEntity::Text { text, size, angle, font, .. } => {
            SketchEntity::Text { origin: p(0), text: text.clone(), size: *size, angle: *angle, font: font.clone() }
        }
    }
}

fn polygon_corner(center: DVec2, radius: f64, sides: u32, angle: f64, i: u32) -> DVec2 {
    let t = angle + std::f64::consts::TAU * i as f64 / sides.max(3) as f64;
    center + DVec2::new(t.cos(), t.sin()) * radius
}

/// The element's points: line ends; rectangle corners (counter-clockwise from `min`) then center; circle,
/// polygon and ellipse center (polygons then their corners); arc ends then center; spline points; text origin.
pub fn points(e: &SketchEntity) -> Vec<DVec2> {
    match e {
        SketchEntity::Line { a, b } => vec![*a, *b],
        SketchEntity::Rectangle { min, max } => vec![*min, DVec2::new(max.x, min.y), *max, DVec2::new(min.x, max.y), (*min + *max) / 2.0],
        SketchEntity::Circle { center, .. } | SketchEntity::Ellipse { center, .. } => vec![*center],
        SketchEntity::Polygon { center, radius, sides, angle, .. } => {
            std::iter::once(*center).chain((0..*sides).map(|i| polygon_corner(*center, *radius, *sides, *angle, i))).collect()
        }
        SketchEntity::Arc { a, mid, b } => {
            let c = circle_through(*a, *mid, *b).map_or((*a + *b) / 2.0, |(c, _)| c);
            vec![*a, *b, c]
        }
        SketchEntity::Spline { points } | SketchEntity::ControlSpline { poles: points } => points.clone(),
        SketchEntity::Text { origin, .. } => vec![*origin],
    }
}

/// The element with its point `index` (as in [`points`]) moved to `to`: a line's end, a rectangle's corner (the
/// opposite corner stays) or center (the whole rectangle), a center (the whole circle, ellipse, polygon or arc), a
/// polygon's corner (it turns and grows about its center), an arc's end, a spline point, a text's origin.
pub fn with_point(e: &SketchEntity, index: usize, to: DVec2) -> Option<SketchEntity> {
    let pts = points(e);
    let from = *pts.get(index)?;
    let by = to - from;
    Some(match e {
        SketchEntity::Line { a, b } => match index {
            0 => SketchEntity::Line { a: to, b: *b },
            _ => SketchEntity::Line { a: *a, b: to },
        },
        SketchEntity::Rectangle { min, max } if index == 4 => SketchEntity::Rectangle { min: *min + by, max: *max + by },
        SketchEntity::Rectangle { .. } => {
            let opp = pts[(index + 2) % 4];
            SketchEntity::Rectangle { min: to.min(opp), max: to.max(opp) }
        }
        SketchEntity::Circle { center, radius } => SketchEntity::Circle { center: *center + by, radius: *radius },
        SketchEntity::Ellipse { center, rx, ry, angle } => SketchEntity::Ellipse { center: *center + by, rx: *rx, ry: *ry, angle: *angle },
        SketchEntity::Polygon { center, radius, sides, angle, inner } if index == 0 => {
            SketchEntity::Polygon { center: *center + by, radius: *radius, sides: *sides, angle: *angle, inner: *inner }
        }
        SketchEntity::Polygon { center, sides, inner, .. } => {
            let d = to - *center;
            let radius = d.length();
            if radius < 1e-9 {
                return None;
            }
            let angle = d.y.atan2(d.x) - std::f64::consts::TAU * (index - 1) as f64 / (*sides).max(3) as f64;
            SketchEntity::Polygon { center: *center, radius, sides: *sides, angle, inner: *inner }
        }
        SketchEntity::Arc { a, mid, b } => match index {
            0 => SketchEntity::Arc { a: to, mid: *mid, b: *b },
            1 => SketchEntity::Arc { a: *a, mid: *mid, b: to },
            _ => SketchEntity::Arc { a: *a + by, mid: *mid + by, b: *b + by },
        },
        SketchEntity::Spline { points } => {
            let mut points = points.clone();
            *points.get_mut(index)? = to;
            SketchEntity::Spline { points }
        }
        SketchEntity::ControlSpline { poles } => {
            let mut poles = poles.clone();
            *poles.get_mut(index)? = to;
            SketchEntity::ControlSpline { poles }
        }
        SketchEntity::Text { text, size, angle, font, .. } => {
            SketchEntity::Text { origin: to, text: text.clone(), size: *size, angle: *angle, font: font.clone() }
        }
    })
}

/// The element's straight sides: the line itself; rectangle sides (bottom, right, top, left); polygon sides.
pub fn segments(e: &SketchEntity) -> Vec<(DVec2, DVec2)> {
    match e {
        SketchEntity::Line { a, b } => vec![(*a, *b)],
        SketchEntity::Rectangle { .. } => {
            let c = points(e);
            (0..4).map(|i| (c[i], c[(i + 1) % 4])).collect()
        }
        SketchEntity::Polygon { center, radius, sides, angle, .. } => (0..*sides)
            .map(|i| (polygon_corner(*center, *radius, *sides, *angle, i), polygon_corner(*center, *radius, *sides, *angle, i + 1)))
            .collect(),
        _ => Vec::new(),
    }
}

/// Center and radius of a circle or arc (a polygon's circumcircle).
pub fn curve(e: &SketchEntity) -> Option<(DVec2, f64)> {
    match e {
        SketchEntity::Circle { center, radius } | SketchEntity::Polygon { center, radius, .. } => Some((*center, *radius)),
        SketchEntity::Arc { a, mid, b } => circle_through(*a, *mid, *b),
        SketchEntity::Ellipse { center, rx, ry, .. } => Some((*center, (rx + ry) / 2.0)),
        _ => None,
    }
}

/// Whether the lines of a rectangle's middle still make that rectangle.
pub fn center_holds(es: &[SketchEntity], lines: [u32; 4]) -> bool {
    crate::rectangle_loop(es, lines[0]).is_some_and(|mut lp| {
        lp.sort_unstable();
        lp == lines
    })
}

/// Where a point element lies (a segment's middle, a curve's center).
pub fn point_of(es: &[SketchEntity], el: Element) -> Option<DVec2> {
    match el {
        Element::Point { entity, index } => points(es.get(entity as usize)?).get(index as usize).copied(),
        Element::Curve { entity } => curve(es.get(entity as usize)?).map(|c| c.0),
        Element::Segment { entity, index } => segments(es.get(entity as usize)?).get(index as usize).map(|s| (s.0 + s.1) / 2.0),
        Element::Origin { u, v } | Element::BodyCorner { u, v, .. } => Some(DVec2::new(mm(u), mm(v))),
        Element::BodyEdge { .. } => None,
        Element::Center { lines } => {
            let mut sum = DVec2::ZERO;
            for k in lines {
                let Some(SketchEntity::Line { a, b }) = es.get(k as usize) else { return None };
                sum += *a + *b;
            }
            Some(sum / 8.0)
        }
    }
}

/// The endpoints of a straight sketch segment or body edge.
pub fn segment_of(es: &[SketchEntity], el: Element) -> Option<(DVec2, DVec2)> {
    match el {
        Element::Segment { entity, index } => segments(es.get(entity as usize)?).get(index as usize).copied(),
        Element::BodyEdge { shape: shape @ EdgeShape::Line(_), .. } => match shape.entity() {
            SketchEntity::Line { a, b } => Some((a, b)),
            _ => None,
        },
        _ => None,
    }
}

/// The center and radius of a round sketch curve or body edge.
pub fn curve_of(es: &[SketchEntity], el: Element) -> Option<(DVec2, f64)> {
    match el {
        Element::Curve { entity } => curve(es.get(entity as usize)?),
        Element::BodyEdge { shape: shape @ (EdgeShape::Circle(_) | EdgeShape::Arc(_)), .. } => curve(&shape.entity()),
        _ => None,
    }
}

/// An arc's end nearer to touching the curve `(c, r)` (the one the tangent attaches), if `el` is an arc.
fn arc_end_near(es: &[SketchEntity], el: Element, (c, r): (DVec2, f64)) -> Option<DVec2> {
    let Element::Curve { entity } = el else { return None };
    let SketchEntity::Arc { a, b, .. } = es.get(entity as usize)? else { return None };
    let gap = |p: &DVec2| (p.distance(c) - r).abs();
    Some(if gap(a) <= gap(b) { *a } else { *b })
}

fn cross(a: DVec2, b: DVec2) -> f64 {
    a.x * b.y - a.y * b.x
}

/// Signed distance from `p` to the line through `s`.
fn line_distance(p: DVec2, s: (DVec2, DVec2)) -> f64 {
    let d = s.1 - s.0;
    let len = d.length().max(1e-12);
    cross(d, p - s.0) / len
}

/// The distance between two parallel straight sides, 0 when they lie on one line.
///
/// `None` if either isn't a straight side or has no length, or if they aren't parallel.
pub fn line_gap(es: &[SketchEntity], a: Element, b: Element) -> Option<f64> {
    let (s, t) = (segment_of(es, a)?, segment_of(es, b)?);
    let (d1, d2) = ((s.1 - s.0).try_normalize()?, (t.1 - t.0).try_normalize()?);
    (cross(d1, d2).abs() <= 1e-5).then(|| line_distance((s.0 + s.1) / 2.0, t).abs())
}

/// Whether `c` is a distance between the lines `a` and `b`, either way round.
///
/// It may run from one line to the other, or from an end of one to the other. At a corner, that end may belong to
/// another line.
pub fn keeps_gap(es: &[SketchEntity], c: &Constraint, a: Element, b: Element) -> bool {
    let Constraint::PointDistance { a: from, b: to, .. } = *c else { return false };
    let end = if matches!(from, Element::Point { .. }) { point_of(es, from) } else { None };
    let at = |p: DVec2, q: DVec2| p.distance(q) < 1e-6 * (1.0 + q.length());
    let on = |line: Element| from == line || end.zip(segment_of(es, line)).is_some_and(|(p, s)| at(p, s.0) || at(p, s.1));
    let lines = matches!((a, b), (Element::Segment { .. }, Element::Segment { .. }));
    lines && ((on(a) && to == b) || (on(b) && to == a))
}

/// How far from holding a constraint is, as lengths (zero when it holds). `None` if its elements are missing.
pub fn residuals(es: &[SketchEntity], c: &Constraint) -> Option<Vec<f64>> {
    Some(match *c {
        Constraint::Horizontal { a } => {
            let s = segment_of(es, a)?;
            vec![s.1.y - s.0.y]
        }
        Constraint::Vertical { a } => {
            let s = segment_of(es, a)?;
            vec![s.1.x - s.0.x]
        }
        Constraint::HorizontalPoints { a, b } => vec![point_of(es, b)?.y - point_of(es, a)?.y],
        Constraint::VerticalPoints { a, b } => vec![point_of(es, b)?.x - point_of(es, a)?.x],
        Constraint::Parallel { a, b } | Constraint::Perpendicular { a, b } => {
            let (s, t) = (segment_of(es, a)?, segment_of(es, b)?);
            let (d1, d2) = (s.1 - s.0, t.1 - t.0);
            let (l1, l2) = (d1.length().max(1e-12), d2.length().max(1e-12));
            let scale = (l1 + l2) / 2.0;
            let v = if matches!(c, Constraint::Parallel { .. }) { cross(d1, d2) } else { d1.dot(d2) };
            vec![v / (l1 * l2) * scale]
        }
        Constraint::Equal { a, b } => match (segment_of(es, a), segment_of(es, b)) {
            (Some(s), Some(t)) => vec![s.0.distance(s.1) - t.0.distance(t.1)],
            _ => vec![curve_of(es, a)?.1 - curve_of(es, b)?.1],
        },
        Constraint::Coincident { a, b } => {
            let p = point_of(es, a)?;
            match b {
                Element::Point { .. } | Element::Origin { .. } | Element::Center { .. } | Element::BodyCorner { .. } => {
                    let q = point_of(es, b)?;
                    vec![p.x - q.x, p.y - q.y]
                }
                Element::BodyEdge { shape, .. } => match shape {
                    EdgeShape::Line(_) => vec![line_distance(p, segments(&shape.entity()).first().copied()?)],
                    _ => {
                        let (c, r) = curve(&shape.entity())?;
                        vec![p.distance(c) - r]
                    }
                },
                Element::Segment { .. } => vec![line_distance(p, segment_of(es, b)?)],
                Element::Curve { .. } => {
                    let (c, r) = curve_of(es, b)?;
                    vec![p.distance(c) - r]
                }
            }
        }
        Constraint::Midpoint { a, b } => {
            let p = point_of(es, a)?;
            let m = match b {
                Element::BodyEdge { shape, .. } => shape.middle()?,
                _ => {
                    let s = segment_of(es, b)?;
                    (s.0 + s.1) / 2.0
                }
            };
            vec![p.x - m.x, p.y - m.y]
        }
        Constraint::Concentric { a, b } => {
            let (p, q) = (curve_of(es, a)?.0, curve_of(es, b)?.0);
            vec![p.x - q.x, p.y - q.y]
        }
        Constraint::Tangent { a, b, inside } => match (segment_of(es, a), curve_of(es, b)) {
            // The line touches the circle at its own end (the one nearer the touching point):
            // its length follows the circle (#120).
            // A body's edge can't change length: the curve touches it anywhere along.
            (Some(s), Some((c, r))) if a.on_body() => vec![line_distance(c, s).abs() - r],
            (Some(s), Some((c, r))) => {
                // Second residual: the end is the foot of the perpendicular from the center (well conditioned,
                // unlike "the end lies on the circle", which is flat where the line touches).
                let d = s.1 - s.0;
                let len = d.length().max(1e-12);
                let t = (c - s.0).dot(d) / (len * len);
                let end = if t < 0.5 { s.0 } else { s.1 };
                vec![line_distance(c, s).abs() - r, (c - end).dot(d) / len]
            }
            _ => {
                let (c1, r1) = curve_of(es, a)?;
                let (c2, r2) = curve_of(es, b)?;
                let d = c1.distance(c2);
                let mut out = vec![if inside { d - (r1 - r2).abs() } else { d - (r1 + r2) }];
                // An arc touching a circle ends where it touches (#124): its end nearer the other curve sits on the
                // line through both centers (the touching point lies there), so a new radius keeps it attached.
                if let Some((end, (p, q))) =
                    arc_end_near(es, a, (c2, r2)).map(|e| (e, (c1, c2))).or_else(|| arc_end_near(es, b, (c1, r1)).map(|e| (e, (c2, c1))))
                    && d > 1e-9
                {
                    out.push(line_distance(end, (p, q)));
                }
                out
            }
        },
        Constraint::Symmetric { a, b, axis } => {
            let (p, q, s) = (point_of(es, a)?, point_of(es, b)?, segment_of(es, axis)?);
            let dir = (s.1 - s.0).normalize_or_zero();
            vec![line_distance((p + q) / 2.0, s), (q - p).dot(dir)]
        }
        Constraint::Lock { entity } => {
            es.get(entity as usize)?;
            Vec::new()
        }
        Constraint::LockPoint { a, at } => {
            let p = point_of(es, a)?;
            vec![p.x - at.x, p.y - at.y]
        }
        Constraint::Distance { a, value, along, .. } => {
            let s = segment_of(es, a)?;
            vec![along.measure(s.0, s.1) - value]
        }
        Constraint::Radius { a, value, .. } => vec![curve_of(es, a)?.1 - value],
        Constraint::PointDistance { a, b, value, .. } => match b {
            Element::BodyEdge { .. } if matches!(a, Element::Segment { .. }) => {
                let (start, end) = segment_of(es, a)?;
                let edge = segment_of(es, b)?;
                let (d0, d1) = (line_distance(start, edge), line_distance(end, edge));
                vec![((d0 + d1) / 2.0).abs() - value, d1 - d0]
            }
            Element::Segment { .. } | Element::BodyEdge { .. } => {
                vec![line_distance(point_of(es, a)?, segment_of(es, b)?).abs() - value]
            }
            _ => vec![point_of(es, a)?.distance(point_of(es, b)?) - value],
        },
        Constraint::Offset { ref pairs, value, .. } => {
            let mut out = Vec::with_capacity(pairs.len() * 4);
            for p in pairs {
                out.extend(pair_residuals(es, p, value)?);
            }
            out
        }
        Constraint::Angle { a, b, value, .. } => {
            let (s, t) = (segment_of(es, a)?, segment_of(es, b)?);
            let (_, d1, d2) = angle_rays(s, t, Some(value));
            let scale = (s.0.distance(s.1) + t.0.distance(t.1)) / 2.0;
            vec![(ray_angle(d1, d2) - value.to_radians()) * scale]
        }
    })
}

/// Where two straight sides meet and the rays leaving that corner along each: the pair of ends nearest each other
/// is the corner (the first side's end of it is returned), each ray runs from there to the side's far end.
pub fn corner_rays(s: (DVec2, DVec2), t: (DVec2, DVec2)) -> (DVec2, DVec2, DVec2) {
    let pairs = [(s.0, s.1, t.0, t.1), (s.0, s.1, t.1, t.0), (s.1, s.0, t.0, t.1), (s.1, s.0, t.1, t.0)];
    let (c, sf, tc, tf) = pairs.into_iter().min_by(|p, q| p.0.distance(p.2).total_cmp(&q.0.distance(q.2))).unwrap_or(pairs[0]);
    (c, sf - c, tf - tc)
}

/// Whether two straight sides touch at an end.
pub fn share_corner(s: (DVec2, DVec2), t: (DVec2, DVec2)) -> bool {
    let size = 1.0 + [s.0, s.1, t.0, t.1].into_iter().map(DVec2::length).fold(0.0, f64::max);
    [s.0, s.1].into_iter().any(|p| [t.0, t.1].into_iter().any(|q| p.distance(q) < 1e-6 * size))
}

/// Where the lines two straight sides lie on cross; `None` when they are parallel.
fn crossing(s: (DVec2, DVec2), t: (DVec2, DVec2)) -> Option<DVec2> {
    let (u, v) = ((s.1 - s.0).try_normalize()?, (t.1 - t.0).try_normalize()?);
    let sin = cross(u, v);
    (sin.abs() > 1e-9).then(|| s.0 + u * (cross(t.0 - s.0, v) / sin)).filter(|p| p.is_finite())
}

/// The corner an angle between two straight sides is measured at, and the rays along them. Sides that touch meet at
/// their shared end ([`corner_rays`]); the others where they would if they ran on, each ray towards its side's far
/// end. Two lines make two angles where they cross: a kept one (`value`, in degrees) is read as the one nearer to it,
/// so it holds while the sides slide past each other.
pub fn angle_rays(s: (DVec2, DVec2), t: (DVec2, DVec2), value: Option<f64>) -> (DVec2, DVec2, DVec2) {
    let ends = corner_rays(s, t);
    if share_corner(s, t) {
        return ends;
    }
    let Some(at) = crossing(s, t) else { return ends };
    let ray = |(a, b): (DVec2, DVec2)| if a.distance(at) <= b.distance(at) { b - a } else { a - b };
    let (d1, d2) = (ray(s), ray(t));
    let off = |d1| value.map_or(0.0, |v| (ray_angle(d1, d2) - v.to_radians()).abs());
    (at, if off(-d1) < off(d1) { -d1 } else { d1 }, d2)
}

/// The unsigned angle between two rays, 0..π.
pub fn ray_angle(d1: DVec2, d2: DVec2) -> f64 {
    cross(d1, d2).abs().atan2(d1.dot(d2))
}

/// Which elements the constraints pin down completely (drawn green, as observed s14-145): an element is fully
/// defined when no motion the constraints allow moves any of its parameters. Found from the null space of the
/// constraints' Jacobian (locked elements contribute their own parameters as fixed). Elements without parameters,
/// and sketches too big to analyse, count as not defined.
pub fn fully_defined(es: &[SketchEntity], cs: &[Constraint]) -> Vec<bool> {
    const MAX_PARAMS: usize = 600;
    let offsets: Vec<usize> = es
        .iter()
        .scan(0usize, |acc, e| {
            let at = *acc;
            *acc += params(e).len();
            Some(at)
        })
        .collect();
    let n = es.iter().map(|e| params(e).len()).sum::<usize>();
    if n == 0 || n > MAX_PARAMS || cs.is_empty() {
        return vec![false; es.len()];
    }
    let size = es.iter().flat_map(points).fold(1.0f64, |m, p| m.max(p.length())).max(1.0);
    let cs = &with_joins(es, cs, size);
    let h = size * 1e-6;
    // Jacobian rows by central differences, one constraint at a time (only its own elements' columns).
    let mut rows: Vec<Vec<f64>> = Vec::new();
    for c in cs {
        if let Constraint::Lock { entity } = c {
            let Some(e) = es.get(*entity as usize) else { continue };
            for k in 0..params(e).len() {
                let mut row = vec![0.0; n];
                row[offsets[*entity as usize] + k] = 1.0;
                rows.push(row);
            }
            continue;
        }
        let Some(base) = residuals(es, c) else { continue };
        let mut block = vec![vec![0.0; n]; base.len()];
        for ent in c.entities() {
            let Some(e) = es.get(ent as usize) else { continue };
            let p = params(e);
            for k in 0..p.len() {
                let mut moved = es.to_vec();
                let mut plus = p.clone();
                plus[k] += h;
                moved[ent as usize] = with_params(e, &plus);
                let Some(rp) = residuals(&moved, c) else { continue };
                let mut minus = p.clone();
                minus[k] -= h;
                moved[ent as usize] = with_params(e, &minus);
                let Some(rm) = residuals(&moved, c) else { continue };
                for (r, row) in block.iter_mut().enumerate() {
                    if let (Some(a), Some(b)) = (rp.get(r), rm.get(r)) {
                        row[offsets[ent as usize] + k] = (a - b) / (2.0 * h);
                    }
                }
            }
        }
        rows.extend(block);
    }
    // An arc's middle point can slide along it without changing the arc: hold it halfway between the ends, so an
    // arc whose ends and radius are pinned counts as defined.
    for (i, e) in es.iter().enumerate() {
        if !matches!(e, SketchEntity::Arc { .. }) {
            continue;
        }
        let gauge = |e: &SketchEntity| match e {
            SketchEntity::Arc { a, mid, b } => mid.distance(*a) - mid.distance(*b),
            _ => 0.0,
        };
        let p = params(e);
        let mut row = vec![0.0; n];
        for k in 0..p.len() {
            let (mut plus, mut minus) = (p.clone(), p.clone());
            plus[k] += h;
            minus[k] -= h;
            row[offsets[i] + k] = (gauge(&with_params(e, &plus)) - gauge(&with_params(e, &minus))) / (2.0 * h);
        }
        rows.push(row);
    }
    // Reduced row echelon form; a column is pinned down when it's a pivot whose row has no free columns in it.
    let tol = 1e-7;
    let mut pivots: Vec<(usize, usize)> = Vec::new();
    let mut r = 0;
    for col in 0..n {
        let Some(best) = (r..rows.len()).max_by(|&a, &b| rows[a][col].abs().total_cmp(&rows[b][col].abs())) else { break };
        if rows[best][col].abs() < tol {
            continue;
        }
        rows.swap(r, best);
        let pv = rows[r][col];
        for v in rows[r].iter_mut() {
            *v /= pv;
        }
        for i in 0..rows.len() {
            if i != r && rows[i][col].abs() > 0.0 {
                let f = rows[i][col];
                let (src, dst) = if i < r {
                    let (a, b) = rows.split_at_mut(r);
                    (&b[0], &mut a[i])
                } else {
                    let (a, b) = rows.split_at_mut(i);
                    (&a[r], &mut b[0])
                };
                for (d, s) in dst.iter_mut().zip(src) {
                    *d -= f * s;
                }
            }
        }
        pivots.push((r, col));
        r += 1;
        if r == rows.len() {
            break;
        }
    }
    let pivot_cols: BTreeSet<usize> = pivots.iter().map(|p| p.1).collect();
    let mut defined = vec![false; n];
    for &(row, col) in &pivots {
        defined[col] = (0..n).filter(|c| !pivot_cols.contains(c)).all(|free| rows[row][free].abs() < tol * 10.0);
    }
    es.iter()
        .enumerate()
        .map(|(i, e)| {
            let k = params(e).len();
            k > 0 && (offsets[i]..offsets[i] + k).all(|j| defined[j])
        })
        .collect()
}

/// Where the end drawn at `p` and held by `c` goes now that what it's held on is `now`.
pub fn placed(c: &Constraint, p: DVec2, now: Element) -> Option<DVec2> {
    let old = match c {
        Constraint::Coincident { b, .. } | Constraint::Midpoint { b, .. } => *b,
        _ => return None,
    };
    match (c, old, now) {
        (Constraint::Midpoint { .. }, _, Element::BodyEdge { shape, .. }) => shape.middle(),
        (Constraint::Coincident { .. }, _, Element::BodyCorner { u, v, .. }) => Some(DVec2::new(mm(u), mm(v))),
        (Constraint::Coincident { .. }, Element::BodyEdge { shape: was, .. }, Element::BodyEdge { shape: to, .. }) => {
            match (was.entity(), to.entity()) {
                (SketchEntity::Line { a, b }, SketchEntity::Line { a: na, b: nb }) => {
                    let d = (b - a).normalize_or_zero();
                    let mut nd = (nb - na).normalize_or_zero();
                    if nd.dot(d) < 0.0 {
                        nd = -nd;
                    }
                    let half = na.distance(nb) / 2.0;
                    let along = (p - (a + b) / 2.0).dot(d).clamp(-half, half);
                    Some((na + nb) / 2.0 + nd * along)
                }
                (was, to) => {
                    let (oc, _) = curve(&was)?;
                    let (nc, nr) = curve(&to)?;
                    let dir = (p - oc).try_normalize()?;
                    let at = nc + dir * nr;
                    match to {
                        SketchEntity::Arc { a, mid, b } if !on_arc(nc, a, mid, b, at) => {
                            Some(if at.distance(a) <= at.distance(b) { a } else { b })
                        }
                        _ => Some(at),
                    }
                }
            }
        }
        _ => None,
    }
}

/// Whether `q`, on the circle about `c`, lies on the arc from `a` through `mid` to `b`.
fn on_arc(c: DVec2, a: DVec2, mid: DVec2, b: DVec2, q: DVec2) -> bool {
    let angle = |x: DVec2| (x.y - c.y).atan2(x.x - c.x);
    let ccw = |from: f64, to: f64| (to - from).rem_euclid(std::f64::consts::TAU);
    let (ta, tm, tb) = (angle(a), angle(mid), angle(b));
    if ccw(ta, tm) <= ccw(ta, tb) { ccw(ta, angle(q)) <= ccw(ta, tb) } else { ccw(angle(q), ta) <= ccw(tb, ta) }
}

/// The constraints that hold the joint at this point (any end at the same spot) on a curve or on a body's edge or corner.
/// Joins to other curves' points and the origin don't count.
pub fn holds_at(es: &[SketchEntity], cs: &[Constraint], entity: u32, index: u32) -> Vec<usize> {
    let size = es.iter().flat_map(points).fold(1.0f64, |m, p| m.max(p.length())).max(1.0);
    let Some(at) = point_of(es, Element::Point { entity, index }) else { return Vec::new() };
    let at_joint = |end| matches!(end, Element::Point { .. }) && point_of(es, end).is_some_and(|p| p.distance(at) <= size * 1e-7);
    cs.iter()
        .enumerate()
        .filter(|(_, c)| match c {
            Constraint::Coincident { a: Element::Center { .. }, b } => at_joint(*b),
            Constraint::Coincident { a, b } => !matches!(b, Element::Point { .. } | Element::Origin { .. }) && at_joint(*a),
            Constraint::Midpoint { a, .. } => at_joint(*a),
            _ => false,
        })
        .map(|(i, _)| i)
        .collect()
}

/// Total misfit of all constraints (root of the sum of squares).
pub fn error(es: &[SketchEntity], cs: &[Constraint]) -> f64 {
    cs.iter().filter_map(|c| residuals(es, c)).flatten().map(|r| r * r).sum::<f64>().sqrt()
}

/// The index of the point lock that holds the point `el` is at (so either end of a joined corner reads locked).
pub fn locked_at(es: &[SketchEntity], cs: &[Constraint], el: Element) -> Option<usize> {
    locked_near(es, cs, point_of(es, el)?)
}

/// The index of the point lock that holds the place `p`, give or take the drift a solve leaves.
pub fn locked_near(es: &[SketchEntity], cs: &[Constraint], p: DVec2) -> Option<usize> {
    // Most sketches hold no point lock: don't measure them for it.
    if !cs.iter().any(|c| matches!(c, Constraint::LockPoint { .. })) {
        return None;
    }
    let size = es.iter().flat_map(points).fold(1.0f64, |m, p| m.max(p.length()));
    cs.iter().position(|c| matches!(c, Constraint::LockPoint { at, .. } if at.distance(p) <= size * 1e-7))
}

/// A lock that holds the point `el` where it is now; `None` for anything but a point or a center, or one that can't
/// be placed.
pub fn lock_point(es: &[SketchEntity], el: Element) -> Option<Constraint> {
    if !matches!(el, Element::Point { .. } | Element::Center { .. }) {
        return None;
    }
    let at = point_of(es, el).filter(|p| p.is_finite())?;
    Some(Constraint::LockPoint { a: el, at })
}

/// The circles and arcs that points are held on. An edit leaves them as they are for as long as there's a solution
/// that way: what ends on them slides along.
pub fn hosts(cs: &[Constraint]) -> BTreeSet<u32> {
    let host = |c: &Constraint| match c {
        Constraint::Coincident { a: Element::Point { .. }, b: Element::Curve { entity } } => Some(*entity),
        _ => None,
    };
    cs.iter().filter_map(host).collect()
}

/// Moves the elements until every constraint holds. Locked elements and `pinned` ones stay put; the rest move as
/// little as they can. Returns the new elements, or `None` when the constraints can't all be met.
pub fn solve(es: &[SketchEntity], cs: &[Constraint], pinned: &BTreeSet<u32>) -> Option<Vec<SketchEntity>> {
    source_first(es, cs, pinned).or_else(|| solve_together(es, cs, pinned))
}

/// The curves that own a locked point.
pub fn point_locked_curves(cs: &[Constraint]) -> BTreeSet<u32> {
    cs.iter()
        .flat_map(|c| match c {
            Constraint::LockPoint { a, .. } => a.curves(),
            _ => Vec::new(),
        })
        .collect()
}

/// The sketch with the `selected` curves moved together by the offset nearest `want` that their constraints allow,
/// and the curves joined to them settled. `None` when they can't move that way at all.
///
/// Only constraints between the selection and what can't move (the origin, a body's edges, locked curves) limit
/// the offset; curves joined to the selection follow it through the solver.
pub fn group_move(es: &[SketchEntity], cs: &[Constraint], selected: &BTreeSet<u32>, want: DVec2) -> Option<Vec<SketchEntity>> {
    if !want.is_finite() {
        return None;
    }
    // A curve with a locked point doesn't move as a whole either.
    let locked: BTreeSet<u32> = cs
        .iter()
        .filter_map(|c| match c {
            Constraint::Lock { entity } => Some(*entity),
            _ => None,
        })
        .chain(point_locked_curves(cs))
        .collect();
    if !locked.is_disjoint(selected) {
        return None;
    }
    let on_selection = |e: Element| match e {
        Element::Center { lines } => lines.iter().all(|k| selected.contains(k)),
        e => !e.is_fixed() && selected.contains(&e.entity()),
    };
    let anchors: Vec<&Constraint> = cs
        .iter()
        .filter(|c| {
            let els = c.elements();
            let fixed = |e: &Element| e.is_fixed() || locked.contains(&e.entity());
            // Ties within the selection move with it and can't hold it back.
            els.iter().any(|e| on_selection(*e)) && els.iter().any(fixed) && els.iter().all(|e| on_selection(*e) || fixed(e))
        })
        .collect();
    let moved = |d: DVec2| -> Option<Vec<SketchEntity>> {
        let m = glam::DAffine2::from_translation(d);
        es.iter()
            .enumerate()
            .map(|(k, e)| {
                if !selected.contains(&(k as u32)) {
                    return Some(e.clone());
                }
                match crate::sketch_ops::transform(e, m).as_slice() {
                    [one] => Some(one.clone()),
                    _ => None,
                }
            })
            .collect()
    };
    let misfit = |d: DVec2| -> Option<Vec<f64>> {
        let at = moved(d)?;
        Some(anchors.iter().filter_map(|c| residuals(&at, c)).flatten().collect())
    };
    let size = es.iter().flat_map(points).fold(1.0f64, |m, q| m.max(q.length())).max(want.length());
    // ponytail: Gauss-Newton on the two offset numbers, ≤ 20 steps; enough for the axis, origin and edge ties a
    // drag meets. Damped so a direction nothing holds stays as wanted.
    let norm = |r: Vec<f64>| r.iter().map(|x| x * x).sum::<f64>().sqrt();
    // What the ties already miss by before the move (a solved or loaded sketch is rarely exact).
    let leftover = norm(misfit(DVec2::ZERO)?);
    let mut d = want;
    for _ in 0..20 {
        let r = misfit(d)?;
        if r.is_empty() {
            break;
        }
        let h = 1e-6 * size;
        let (rx, ry) = (misfit(d + DVec2::X * h)?, misfit(d + DVec2::Y * h)?);
        let (mut a, mut b, mut c, mut gx, mut gy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for ((r0, x), y) in r.iter().zip(&rx).zip(&ry) {
            let (jx, jy) = ((x - r0) / h, (y - r0) / h);
            a += jx * jx;
            b += jx * jy;
            c += jy * jy;
            gx += jx * r0;
            gy += jy * r0;
        }
        let damp = 1e-12 * (a + c).max(1e-300);
        let (a, c) = (a + damp, c + damp);
        let det = a * c - b * b;
        if !det.is_finite() || det.abs() < 1e-300 {
            return None;
        }
        let step = DVec2::new(c * gx - b * gy, a * gy - b * gx) / det;
        d -= step;
        if !d.is_finite() {
            return None;
        }
        if step.length() <= 1e-12 * size {
            break;
        }
    }
    if norm(misfit(d)?) > leftover.max(1e-6 * size) {
        return None;
    }
    // Held where it is: exactly as it was, so the drag adds no step.
    if d.length() <= 1e-9 * size {
        return Some(es.to_vec());
    }
    let out = moved(d)?;
    if error(&out, cs) <= error(es, cs) + 1e-7 * size {
        return Some(out);
    }
    solve(&out, cs, selected)
}

/// Solves with each offset's source leading: the sketch settles as if the offsets weren't there, then the copies
/// follow. `None` without offsets, or when a source has to give way too.
fn source_first(es: &[SketchEntity], cs: &[Constraint], pinned: &BTreeSet<u32>) -> Option<Vec<SketchEntity>> {
    let pairs = || cs.iter().filter_map(|c| if let Constraint::Offset { pairs, .. } = c { Some(pairs) } else { None }).flatten();
    let mut held: BTreeSet<u32> = pairs().map(|p| p.source.entity()).collect();
    if held.is_empty() {
        return None;
    }
    // A copy that has a copy of its own follows as well.
    for p in pairs() {
        held.remove(&p.copy.entity());
    }
    held.extend(pinned);
    let rest: Vec<Constraint> = cs.iter().filter(|c| !matches!(c, Constraint::Offset { .. })).cloned().collect();
    let mut es = solve_together(es, &rest, pinned)?;
    let mut cs = cs.to_vec();
    for c in &mut cs {
        let locked = |e: u32| rest.iter().any(|c| matches!(c, Constraint::Lock { entity } if *entity == e));
        if let Constraint::Offset { pairs, value, .. } = c
            && !pairs.iter().any(|p| held.contains(&p.copy.entity()) || locked(p.copy.entity()))
            && let Some((turned, sides)) = turn_copy(&es, pairs, *value)
        {
            es = turned;
            *pairs = sides;
        }
    }
    solve_together(&es, &cs, &held)
}

/// The corners of a closed outline of lines, by the order its offset's copy runs in: for each pair, whether the line
/// runs that way, and the corner it starts from. `None` when the lines don't close.
fn outline_corners(lines: &[(DVec2, DVec2)], tol: f64) -> Option<Vec<(usize, bool, DVec2)>> {
    let mut left: Vec<usize> = (1..lines.len()).collect();
    let (start, mut at) = *lines.first()?;
    let mut out = vec![(0, true, start)];
    while !left.is_empty() {
        let next = left.iter().position(|&k| lines[k].0.distance(at) < tol || lines[k].1.distance(at) < tol)?;
        let k = left.swap_remove(next);
        let along = lines[k].0.distance(at) < tol;
        out.push((k, along, at));
        at = if along { lines[k].1 } else { lines[k].0 };
    }
    (at.distance(start) < tol).then_some(out)
}

/// An offset outline whose source was turned past its own side (a rectangle's corner dragged over the opposite one),
/// with the copy put around it the way it was before, and the pairs' sides to match. `None` when the source runs the
/// way its copy does, isn't a closed outline of lines, or leaves the copy no room.
fn turn_copy(es: &[SketchEntity], pairs: &[OffsetPair], value: f64) -> Option<(Vec<SketchEntity>, Vec<OffsetPair>)> {
    let tol = es.iter().flat_map(points).fold(1.0f64, |m, p| m.max(p.length())) * 1e-6;
    let lines = |el: fn(&OffsetPair) -> Element| pairs.iter().map(|p| segment_of(es, el(p))).collect::<Option<Vec<_>>>();
    let (sources, copies) = (lines(|p| p.source)?, lines(|p| p.copy)?);
    let order = outline_corners(&copies, tol)?;
    let n = order.len();
    if n < 3 {
        return None;
    }
    let was: Vec<DVec2> = order.iter().map(|o| o.2).collect();
    // The source's corners in the same order: the end each line shares with the one before it.
    let near = |p: DVec2, s: (DVec2, DVec2)| p.distance(s.0) < tol || p.distance(s.1) < tol;
    let corner = |i: usize| {
        let (s, before) = (sources[order[i].0], sources[order[(i + n - 1) % n].0]);
        [s.0, s.1].into_iter().find(|p| near(*p, before))
    };
    let corners: Vec<DVec2> = (0..n).map(corner).collect::<Option<_>>()?;
    let side = |c: &[DVec2], i: usize| c[(i + 1) % n] - c[i];
    let same_way = |a: &[DVec2], b: &[DVec2]| (0..n).all(|i| side(a, i).dot(side(b, i)) > 0.0);
    if same_way(&corners, &was) {
        return None;
    }
    // Around the other way, the outside is on each line's other hand.
    let area = |c: &[DVec2]| (0..n).map(|i| cross(c[i] - c[0], c[(i + 1) % n] - c[0])).sum::<f64>();
    let flip = if area(&corners) * area(&was) < 0.0 { -1 } else { 1 };
    let mut turned = pairs.to_vec();
    for p in &mut turned {
        p.side = p.side.saturating_mul(flip);
    }
    // Each side moved over by the offset; the copy's corners are where they cross.
    let moved = |i: usize| {
        let k = order[i].0;
        let along = if corners[i].distance(sources[k].0) < tol { 1.0 } else { -1.0 };
        (side(&corners, i).normalize_or_zero().perp(), along * f64::from(turned[k].side) * value)
    };
    let now = |i: usize| {
        let ((n0, d0), (n1, d1)) = (moved((i + n - 1) % n), moved(i));
        let det = cross(n0, n1);
        let by = if det.abs() > 1e-9 { DVec2::new(d0 * n1.y - d1 * n0.y, d1 * n0.x - d0 * n1.x) / det } else { n1 * d1 };
        corners[i] + by
    };
    let now: Vec<DVec2> = (0..n).map(now).collect();
    if !same_way(&corners, &now) {
        return None;
    }
    // What ends on a corner of the copy goes along.
    let carried = |q: DVec2| was.iter().position(|p| p.distance(q) < tol).map_or(q, |i| now[i]);
    let stays = |k: usize| pairs.iter().any(|p| p.source.entity() as usize == k);
    let es = es.iter().enumerate().map(|(k, e)| match e {
        SketchEntity::Line { a, b } if !stays(k) => SketchEntity::Line { a: carried(*a), b: carried(*b) },
        _ => e.clone(),
    });
    Some((es.collect(), turned))
}

/// Moves everything that isn't locked or pinned at once, with no curve leading another.
fn solve_together(es: &[SketchEntity], cs: &[Constraint], pinned: &BTreeSet<u32>) -> Option<Vec<SketchEntity>> {
    let size = es.iter().flat_map(points).fold(1.0f64, |m, p| m.max(p.length())).max(1.0);
    let tol = size * 1e-9;
    if error(es, cs) <= tol {
        return Some(es.to_vec());
    }
    let joined = with_joins(es, cs, size);
    let cs: &[Constraint] = &joined;
    let locked: BTreeSet<u32> = cs.iter().filter_map(|c| if let Constraint::Lock { entity } = c { Some(*entity) } else { None }).collect();
    // The variables: parameters of constrained elements that may move.
    let mut movable: BTreeSet<u32> = cs.iter().flat_map(|c| c.entities()).collect();
    movable.retain(|e| !locked.contains(e) && !pinned.contains(e) && (*e as usize) < es.len());
    // Where each element's parameters start among the variables.
    let mut starts: BTreeMap<u32, usize> = BTreeMap::new();
    let mut x: Vec<f64> = Vec::new();
    for &e in &movable {
        starts.insert(e, x.len());
        x.extend(params(&es[e as usize]));
    }
    let n = x.len();
    if n == 0 {
        return None;
    }
    let mut cur = es.to_vec();
    let write = |cur: &mut [SketchEntity], x: &[f64]| {
        for (&e, &at) in &starts {
            cur[e as usize] = with_params(&cur[e as usize], &x[at..]);
        }
    };
    // Each constraint with the variables it depends on: only those are probed for it, so a sketch with a constraint
    // on every line still solves within a frame.
    let cs: Vec<(&Constraint, Vec<(u32, usize)>)> =
        cs.iter().map(|c| (c, c.entities().iter().filter_map(|e| Some((*e, *starts.get(e)?))).collect())).collect();
    let misfit = |cur: &[SketchEntity]| cs.iter().filter_map(|(c, _)| residuals(cur, c)).flatten().map(|v| v * v).sum::<f64>().sqrt();
    // Lines of no length satisfy constraints that contradict each other: that's no solution.
    let shortest = size * 1e-7;
    // Nor is an offset turned inside out: each side still lies at the distance, but runs the other way.
    let way = |es: &[SketchEntity], p: &OffsetPair| {
        let (s, c) = (segment_of(es, p.source)?, segment_of(es, p.copy)?);
        Some((s.1 - s.0).dot(c.1 - c.0) > 0.0)
    };
    let collapsed = |cur: &[SketchEntity]| {
        let short = |e: &SketchEntity| matches!(e, SketchEntity::Line { a, b } if a.distance(*b) < shortest);
        movable.iter().any(|&e| short(&cur[e as usize]) && !short(&es[e as usize]))
            || joined.iter().any(|c| matches!(c, Constraint::Offset { pairs, .. } if pairs.iter().any(|p| way(cur, p) != way(es, p))))
    };
    let h = size * 1e-7;
    let mut mu = 1e-3;
    for _ in 0..200 {
        let err = misfit(&cur);
        if err <= tol {
            return (!collapsed(&cur)).then_some(cur);
        }
        // Numeric Jacobian, one sparse row per residual, gathered into JᵀJ and −Jᵀr.
        let mut normal = vec![0.0; n * n];
        let mut g = vec![0.0; n];
        for (c, vars) in &cs {
            let Some(r) = residuals(&cur, c) else { continue };
            let mut rows: Vec<Vec<(usize, f64)>> = vec![Vec::new(); r.len()];
            for &(e, at) in vars {
                let e = e as usize;
                let kept = cur[e].clone();
                let p = params(&kept);
                for k in 0..p.len() {
                    let mut moved = p.clone();
                    moved[k] += h;
                    cur[e] = with_params(&kept, &moved);
                    let Some(rp) = residuals(&cur, c) else { continue };
                    for ((row, rp), r) in rows.iter_mut().zip(rp).zip(&r) {
                        row.push((at + k, (rp - r) / h));
                    }
                }
                cur[e] = kept;
            }
            for (row, r) in rows.iter().zip(&r) {
                for &(j, v) in row {
                    g[j] -= v * r;
                    for &(k, w) in row {
                        normal[j * n + k] += v * w;
                    }
                }
            }
        }
        // Damped least squares, smallest step first: (JᵀJ + μI) dx = −Jᵀr.
        let mut improved = false;
        for _ in 0..12 {
            let mut a = normal.clone();
            for j in 0..n {
                a[j * n + j] += mu;
            }
            let Some(dx) = linear_solve(a, g.clone(), n) else { break };
            let xn: Vec<f64> = x.iter().zip(&dx).map(|(a, b)| a + b).collect();
            let mut trial = cur.clone();
            write(&mut trial, &xn);
            if misfit(&trial) < err && trial.iter().all(valid) {
                x = xn;
                cur = trial;
                mu = (mu * 0.3).max(1e-12);
                improved = true;
                break;
            }
            mu *= 10.0;
        }
        if !improved {
            break;
        }
    }
    (misfit(&cur) <= size * 1e-6 && !collapsed(&cur)).then_some(cur)
}

/// The constraints plus the joins the sketch holds without saying so: ends drawn onto each other share a spot (a
/// line chain drawn by clicks, a line snapped to an arc's end), and moving one must bring the other along, as a drag
/// does. Only joins reachable from a constrained element are added; sketches with very many points get none.
/// An offset comes back as one constraint per pair, so that each depends only on its own two curves.
fn with_joins(es: &[SketchEntity], cs: &[Constraint], size: f64) -> Vec<Constraint> {
    const MAX_POINTS: usize = 4000;
    let mut out = Vec::with_capacity(cs.len());
    for c in cs {
        match c {
            Constraint::Offset { pairs, value, .. } => {
                out.extend(pairs.iter().map(|p| Constraint::Offset { pairs: vec![*p], value: *value, at: OffsetSpot::default() }));
            }
            _ => out.push(c.clone()),
        }
    }
    let pts: Vec<(u32, u32, DVec2)> = es
        .iter()
        .enumerate()
        .filter(|(_, e)| !matches!(e, SketchEntity::Text { .. }))
        .flat_map(|(i, e)| points(e).into_iter().enumerate().map(move |(k, p)| (i as u32, k as u32, p)))
        .collect();
    if pts.len() > MAX_POINTS {
        return out;
    }
    let eps = size * 1e-7;
    // Pairs of points at one spot, from a sweep along x.
    let mut order: Vec<usize> = (0..pts.len()).collect();
    order.sort_by(|&i, &j| pts[i].2.x.total_cmp(&pts[j].2.x));
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (n, &i) in order.iter().enumerate() {
        for &j in &order[n + 1..] {
            if pts[j].2.x - pts[i].2.x > eps {
                break;
            }
            if pts[i].0 != pts[j].0 && pts[i].2.distance(pts[j].2) <= eps {
                pairs.push((i, j));
            }
        }
    }
    // Elements reachable from the constrained ones through those joins.
    let mut reach: BTreeSet<u32> = cs.iter().flat_map(|c| c.entities()).collect();
    loop {
        let before = reach.len();
        for &(i, j) in &pairs {
            if reach.contains(&pts[i].0) || reach.contains(&pts[j].0) {
                reach.insert(pts[i].0);
                reach.insert(pts[j].0);
            }
        }
        if reach.len() == before {
            break;
        }
    }
    for &(i, j) in &pairs {
        if reach.contains(&pts[i].0) {
            out.push(Constraint::Coincident {
                a: Element::Point { entity: pts[i].0, index: pts[i].1 },
                b: Element::Point { entity: pts[j].0, index: pts[j].1 },
            });
        }
    }
    out
}

fn valid(e: &SketchEntity) -> bool {
    match e {
        SketchEntity::Circle { radius, .. } | SketchEntity::Polygon { radius, .. } => *radius > 0.0,
        SketchEntity::Rectangle { min, max } => max.x > min.x && max.y > min.y,
        SketchEntity::Ellipse { rx, ry, .. } => *rx > 0.0 && *ry > 0.0,
        SketchEntity::Line { a, b } => a.distance(*b) > 1e-9,
        _ => true,
    }
}

/// Gaussian elimination with partial pivoting.
fn linear_solve(mut a: Vec<f64>, mut b: Vec<f64>, n: usize) -> Option<Vec<f64>> {
    for col in 0..n {
        let piv = (col..n).max_by(|&i, &j| a[i * n + col].abs().total_cmp(&a[j * n + col].abs()))?;
        if a[piv * n + col].abs() < 1e-300 {
            return None;
        }
        if piv != col {
            for k in 0..n {
                a.swap(piv * n + k, col * n + k);
            }
            b.swap(piv, col);
        }
        // A chain of elements leaves most of a row empty: nothing to subtract past its last value.
        let end = (col..n).rev().find(|&k| a[col * n + k] != 0.0).map_or(n, |k| k + 1);
        for i in col + 1..n {
            let f = a[i * n + col] / a[col * n + col];
            if f == 0.0 {
                continue;
            }
            for k in col..end {
                a[i * n + k] -= f * a[col * n + k];
            }
            b[i] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|k| a[i * n + k] * x[k]).sum();
        x[i] = (b[i] - s) / a[i * n + i];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// Picks the elements a constraint works on from two (or three) selected sketch elements, the way the reference
/// app does it from whole curves: the nearest endpoints, the side that's closest in direction, circle centers.
pub fn constraint_for(kind: &str, es: &[SketchEntity], picked: &[u32]) -> Result<Constraint, &'static str> {
    let get = |i: usize| picked.get(i).and_then(|&e| es.get(e as usize).map(|x| (e, x)));
    let first_segment = |e: u32, x: &SketchEntity| (!segments(x).is_empty()).then_some(Element::Segment { entity: e, index: 0 });
    // The side of `x` closest in direction to `dir`.
    let side_like = |e: u32, x: &SketchEntity, dir: DVec2| {
        let segs = segments(x);
        let best = (0..segs.len()).max_by(|&i, &j| {
            let f = |k: usize| (segs[k].1 - segs[k].0).normalize_or_zero().dot(dir).abs();
            f(i).total_cmp(&f(j))
        })?;
        Some(Element::Segment { entity: e, index: best as u32 })
    };
    let curve_el = |e: u32, x: &SketchEntity| curve(x).map(|_| Element::Curve { entity: e });
    // The pair of points (one per element) closest to each other.
    let nearest_points = |(ea, xa): (u32, &SketchEntity), (eb, xb): (u32, &SketchEntity)| {
        let (pa, pb) = (points(xa), points(xb));
        let mut best = None;
        let mut d = f64::INFINITY;
        for (i, p) in pa.iter().enumerate() {
            for (j, q) in pb.iter().enumerate() {
                if p.distance(*q) < d {
                    d = p.distance(*q);
                    best = Some((Element::Point { entity: ea, index: i as u32 }, Element::Point { entity: eb, index: j as u32 }));
                }
            }
        }
        best
    };
    let need2 = "select two sketch elements first";
    match kind {
        "horizontal_vertical" => {
            let (e, x) = get(0).ok_or("select a line first")?;
            let s = segments(x).first().copied().ok_or("pick a straight line")?;
            let d = s.1 - s.0;
            let a = first_segment(e, x).ok_or("pick a straight line")?;
            Ok(if d.x.abs() >= d.y.abs() { Constraint::Horizontal { a } } else { Constraint::Vertical { a } })
        }
        "parallel" | "perpendicular" => {
            let ((ea, xa), (eb, xb)) = (get(0).ok_or(need2)?, get(1).ok_or(need2)?);
            let a = first_segment(ea, xa).ok_or("pick straight lines")?;
            let da = segments(xa).first().map(|s| (s.1 - s.0).normalize_or_zero()).unwrap_or(DVec2::X);
            let want = if kind == "parallel" { da } else { da.perp() };
            let b = side_like(eb, xb, want).ok_or("pick straight lines")?;
            Ok(if kind == "parallel" { Constraint::Parallel { a, b } } else { Constraint::Perpendicular { a, b } })
        }
        "equal" => {
            let ((ea, xa), (eb, xb)) = (get(0).ok_or(need2)?, get(1).ok_or(need2)?);
            match (curve_el(ea, xa), curve_el(eb, xb)) {
                (Some(a), Some(b)) => Ok(Constraint::Equal { a, b }),
                _ => Ok(Constraint::Equal {
                    a: first_segment(ea, xa).ok_or("pick two lines or two circles")?,
                    b: first_segment(eb, xb).ok_or("pick two lines or two circles")?,
                }),
            }
        }
        "coincident" => {
            let (a, b) = (get(0).ok_or(need2)?, get(1).ok_or(need2)?);
            // A point-like element (a circle's center) onto a curve or line, else the nearest points.
            if matches!(a.1, SketchEntity::Line { .. } | SketchEntity::Arc { .. })
                || matches!(b.1, SketchEntity::Line { .. } | SketchEntity::Arc { .. })
            {
                let (pa, pb) = nearest_points(a, b).ok_or(need2)?;
                return Ok(Constraint::Coincident { a: pa, b: pb });
            }
            let center = Element::Point { entity: a.0, index: 0 };
            match (curve_el(b.0, b.1), first_segment(b.0, b.1)) {
                (Some(c), _) => Ok(Constraint::Coincident { a: center, b: c }),
                (None, Some(s)) => Ok(Constraint::Coincident { a: center, b: s }),
                _ => Err("those can't be made coincident"),
            }
        }
        "midpoint" => {
            let ((ea, xa), (eb, xb)) = (get(0).ok_or(need2)?, get(1).ok_or(need2)?);
            // The first element's point nearest the second's middle.
            let s = segments(xb).first().copied().ok_or("the second element must be a line")?;
            let m = (s.0 + s.1) / 2.0;
            let pts = points(xa);
            let i = (0..pts.len()).min_by(|&i, &j| pts[i].distance(m).total_cmp(&pts[j].distance(m))).ok_or(need2)?;
            Ok(Constraint::Midpoint { a: Element::Point { entity: ea, index: i as u32 }, b: Element::Segment { entity: eb, index: 0 } })
        }
        "concentric" => {
            let ((ea, xa), (eb, xb)) = (get(0).ok_or(need2)?, get(1).ok_or(need2)?);
            Ok(Constraint::Concentric {
                a: curve_el(ea, xa).ok_or("pick circles or arcs")?,
                b: curve_el(eb, xb).ok_or("pick circles or arcs")?,
            })
        }
        "tangent" => {
            let ((ea, xa), (eb, xb)) = (get(0).ok_or(need2)?, get(1).ok_or(need2)?);
            match (curve_el(ea, xa), curve_el(eb, xb)) {
                (Some(a), Some(b)) => {
                    let ((c1, r1), (c2, r2)) = (curve(xa).ok_or(need2)?, curve(xb).ok_or(need2)?);
                    let d = c1.distance(c2);
                    let inside = (d - (r1 - r2).abs()).abs() < (d - (r1 + r2)).abs();
                    Ok(Constraint::Tangent { a, b, inside })
                }
                (None, Some(b)) => {
                    Ok(Constraint::Tangent { a: first_segment(ea, xa).ok_or("pick a line and a circle")?, b, inside: false })
                }
                (Some(a), None) => {
                    Ok(Constraint::Tangent { a: first_segment(eb, xb).ok_or("pick a line and a circle")?, b: a, inside: false })
                }
                _ => Err("pick a line and a circle, or two circles"),
            }
        }
        "symmetry" => {
            let (a, b, axis) = (
                get(0).ok_or("select two elements and a line")?,
                get(1).ok_or("select two elements and a line")?,
                get(2).ok_or("select two elements and a line")?,
            );
            let axis_el = first_segment(axis.0, axis.1).ok_or("the last element must be a line")?;
            let (pa, pb) = match (curve_el(a.0, a.1), curve_el(b.0, b.1)) {
                (Some(_), Some(_)) => (Element::Point { entity: a.0, index: 0 }, Element::Point { entity: b.0, index: 0 }),
                _ => nearest_points(a, b).ok_or("select two elements and a line")?,
            };
            Ok(Constraint::Symmetric { a: pa, b: pb, axis: axis_el })
        }
        "lock" => {
            let (e, _) = get(0).ok_or("select an element first")?;
            Ok(Constraint::Lock { entity: e })
        }
        _ => Err("unknown constraint"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn line(a: (f64, f64), b: (f64, f64)) -> SketchEntity {
        SketchEntity::Line { a: DVec2::new(a.0, a.1), b: DVec2::new(b.0, b.1) }
    }

    fn edge(a: [f64; 2], b: [f64; 2]) -> Element {
        let e = SketchEntity::Line { a: a.into(), b: b.into() };
        Element::BodyEdge { body: ItemId(1), edge: 3, shape: EdgeShape::of(&e).unwrap(), far: false }
    }

    /// A 10 × 6 rectangle of four lines from the origin, its corners joined, and an ellipse at (30, 3) as entity 4.
    fn rect_and_ellipse() -> (Vec<SketchEntity>, Vec<Constraint>) {
        let mut es = SketchEntity::rectangle_lines(DVec2::ZERO, DVec2::new(10.0, 6.0)).to_vec();
        es.push(SketchEntity::Ellipse { center: DVec2::new(30.0, 3.0), rx: 4.0, ry: 2.0, angle: 0.5 });
        let cs = (0..4)
            .map(|i| Constraint::Coincident {
                a: Element::Point { entity: i, index: 1 },
                b: Element::Point { entity: (i + 1) % 4, index: 0 },
            })
            .collect();
        (es, cs)
    }

    fn moved_by(before: &SketchEntity, after: &SketchEntity) -> Vec<DVec2> {
        points(before).iter().zip(points(after)).map(|(a, b)| b - *a).collect()
    }

    fn all(n: u32) -> BTreeSet<u32> {
        (0..n).collect()
    }

    #[test]
    fn a_free_group_moves_the_whole_way() {
        let (es, cs) = rect_and_ellipse();
        let out = group_move(&es, &cs, &all(5), DVec2::new(5.0, 7.0)).unwrap();
        for (a, b) in es.iter().zip(&out) {
            assert!(moved_by(a, b).iter().all(|d| d.distance(DVec2::new(5.0, 7.0)) < 1e-9), "{a:?} → {b:?}");
        }
    }

    #[test]
    fn a_group_held_on_the_vertical_axis_only_slides_up_and_down() {
        let (es, mut cs) = rect_and_ellipse();
        cs.push(Constraint::VerticalPoints { a: Element::Point { entity: 0, index: 0 }, b: Element::Origin { u: 0, v: 0 } });
        let out = group_move(&es, &cs, &all(5), DVec2::new(5.0, 7.0)).unwrap();
        for (a, b) in es.iter().zip(&out) {
            assert!(moved_by(a, b).iter().all(|d| d.distance(DVec2::new(0.0, 7.0)) < 1e-9), "{a:?} → {b:?}");
        }
        assert!(matches!(out[4], SketchEntity::Ellipse { center, .. } if center.distance(DVec2::new(30.0, 10.0)) < 1e-9));
    }

    #[test]
    fn unselected_sides_stretch_to_follow() {
        let (mut es, cs) = rect_and_ellipse();
        es.truncate(4);
        let selected: BTreeSet<u32> = [2, 3].into();
        let out = group_move(&es, &cs, &selected, DVec2::new(-2.0, 3.0)).unwrap();
        for k in [2, 3] {
            assert!(moved_by(&es[k], &out[k]).iter().all(|d| d.distance(DVec2::new(-2.0, 3.0)) < 1e-9), "{:?}", out[k]);
        }
        assert!(error(&out, &cs) < 1e-6, "the corners still meet");
        assert_ne!(out[0], es[0]);
        assert_ne!(out[1], es[1]);
    }

    #[test]
    fn a_locked_member_or_one_held_on_the_origin_keeps_the_group_still() {
        let (es, mut cs) = rect_and_ellipse();
        cs.push(Constraint::Lock { entity: 4 });
        assert!(group_move(&es, &cs, &all(5), DVec2::new(5.0, 7.0)).is_none());
        let (es, mut cs) = rect_and_ellipse();
        cs.push(Constraint::Coincident { a: Element::Point { entity: 0, index: 0 }, b: Element::Origin { u: 0, v: 0 } });
        let out = group_move(&es, &cs, &all(5), DVec2::new(5.0, 7.0));
        assert!(out.is_none_or(|out| out == es), "exactly as it was, so the drag adds no step");
    }

    #[test]
    fn a_group_whose_own_constraints_are_a_hair_off_still_moves() {
        let (mut es, mut cs) = rect_and_ellipse();
        // The bottom side a millionth out of level, as a solved or loaded sketch can be.
        if let SketchEntity::Line { b, .. } = &mut es[0] {
            b.y += 1e-6;
        }
        cs.push(Constraint::Horizontal { a: Element::Segment { entity: 0, index: 0 } });
        let out = group_move(&es, &cs, &all(5), DVec2::new(5.0, 7.0)).unwrap();
        for (a, b) in es.iter().zip(&out) {
            assert!(moved_by(a, b).iter().all(|d| d.distance(DVec2::new(5.0, 7.0)) < 1e-9), "{a:?} → {b:?}");
        }
    }

    #[test]
    fn a_group_with_text_and_spline_translates() {
        let es = vec![
            SketchEntity::Text { origin: DVec2::new(1.0, 1.0), text: "Hi".into(), size: 5.0, angle: 0.0, font: None },
            SketchEntity::Spline { points: vec![DVec2::ZERO, DVec2::new(3.0, 4.0), DVec2::new(6.0, 0.0)] },
        ];
        let out = group_move(&es, &[], &all(2), DVec2::new(1.0, 2.0)).unwrap();
        for (a, b) in es.iter().zip(&out) {
            assert!(moved_by(a, b).iter().all(|d| d.distance(DVec2::new(1.0, 2.0)) < 1e-9), "{a:?} → {b:?}");
        }
    }

    #[test]
    fn an_end_on_a_body_edge_slides_and_one_at_its_middle_stays() {
        let es = vec![line((0.0, 4.0), (30.0, 40.0))]; // off the edge by 4
        let end = Element::Point { entity: 0, index: 0 };
        let on = Constraint::Coincident { a: end, b: edge([-50.0, 0.0], [50.0, 0.0]) };
        let out = solve(&es, &[on.clone()], &BTreeSet::new()).unwrap();
        assert!(points(&out[0])[0].distance(DVec2::ZERO) < 1e-6);
        assert_eq!(fully_defined(&es, &[on]), vec![false]);
        let mid = Constraint::Midpoint { a: end, b: edge([0.0, 0.0], [50.0, 0.0]) };
        let corner = Constraint::Coincident {
            a: Element::Point { entity: 0, index: 1 },
            b: Element::BodyCorner { body: ItemId(1), edges: [3, 4], u: 50_000_000, v: 10_000_000, far: false },
        };
        let out = solve(&es, &[mid.clone(), corner.clone()], &BTreeSet::new()).unwrap();
        assert!(points(&out[0])[0].distance(DVec2::new(25.0, 0.0)) < 1e-6 && points(&out[0])[1].distance(DVec2::new(50.0, 10.0)) < 1e-6);
        assert_eq!(fully_defined(&out, &[mid, corner]), vec![true]);
    }

    #[test]
    fn a_linked_end_is_placed_on_the_changed_edge() {
        let end = Element::Point { entity: 0, index: 0 };
        let on = Constraint::Coincident { a: end, b: edge([-50.0, 0.0], [50.0, 0.0]) };
        let at = |now| placed(&on, DVec2::new(20.0, 0.0), now).unwrap();
        // As far from the edge's middle as before, whichever way round the edge runs now.
        assert!(at(edge([-40.0, 5.0], [60.0, 5.0])).distance(DVec2::new(30.0, 5.0)) < 1e-6);
        assert!(at(edge([60.0, 5.0], [-40.0, 5.0])).distance(DVec2::new(30.0, 5.0)) < 1e-6);
        // Never past its end.
        assert!(at(edge([-10.0, 0.0], [10.0, 0.0])).distance(DVec2::new(10.0, 0.0)) < 1e-6);
        let rim = |c: DVec2, r| Element::BodyEdge {
            body: ItemId(1),
            edge: 3,
            shape: EdgeShape::of(&SketchEntity::Circle { center: c, radius: r }).unwrap(),
            far: false,
        };
        let on = Constraint::Coincident { a: end, b: rim(DVec2::ZERO, 10.0) };
        assert!(placed(&on, DVec2::new(0.0, 10.0), rim(DVec2::new(5.0, 0.0), 20.0)).unwrap().distance(DVec2::new(5.0, 20.0)) < 1e-6);
    }

    #[test]
    fn an_arc_edge_is_halfway_and_a_linked_end_stays_on_it() {
        let at = |deg: f64, r: f64| DVec2::new(r * deg.to_radians().cos(), r * deg.to_radians().sin());
        let arc = |a: DVec2, mid: DVec2, b: DVec2| EdgeShape::of(&SketchEntity::Arc { a, mid, b }).unwrap();
        // The middle is halfway along, whichever point the arc was given through: counter-clockwise and clockwise,
        // under, at and over a half circle.
        let halfway = |a, mid, b| arc(a, mid, b).middle().unwrap();
        assert!(halfway(at(0.0, 10.0), at(30.0, 10.0), at(180.0, 10.0)).distance(at(90.0, 10.0)) < 1e-5);
        assert!(halfway(at(0.0, 10.0), at(-30.0, 10.0), at(180.0, 10.0)).distance(at(-90.0, 10.0)) < 1e-5);
        assert!(halfway(at(0.0, 10.0), at(10.0, 10.0), at(90.0, 10.0)).distance(at(45.0, 10.0)) < 1e-5);
        assert!(halfway(at(0.0, 10.0), at(45.0, 10.0), at(270.0, 10.0)).distance(at(135.0, 10.0)) < 1e-5);
        assert!(halfway(at(0.0, 10.0), at(-45.0, 10.0), at(90.0, 10.0)).distance(at(-135.0, 10.0)) < 1e-5);
        let straight = SketchEntity::Arc { a: DVec2::ZERO, mid: DVec2::new(5.0, 0.0), b: DVec2::new(10.0, 0.0) };
        assert_eq!(EdgeShape::of(&straight), None);

        // An end that stays inside the arc keeps its direction from the center; one that falls outside goes to the
        // nearer end.
        let end = Element::Point { entity: 0, index: 0 };
        let rim = |shape| Element::BodyEdge { body: ItemId(1), edge: 3, shape, far: false };
        let on =
            Constraint::Coincident { a: end, b: rim(EdgeShape::of(&SketchEntity::Circle { center: DVec2::ZERO, radius: 10.0 }).unwrap()) };
        let go = |now: EdgeShape, deg: f64| placed(&on, at(deg, 10.0), rim(now)).unwrap();
        let (r, e0, e90, e180, e270) = (20.0, at(0.0, 20.0), at(90.0, 20.0), at(180.0, 20.0), at(270.0, 20.0));
        let ccw_half = arc(e0, at(30.0, r), e180);
        assert!(go(ccw_half, 90.0).distance(e90) < 1e-5);
        assert!(go(ccw_half, 280.0).distance(e0) < 1e-5);
        assert!(go(ccw_half, 260.0).distance(e180) < 1e-5);
        let cw_half = arc(e0, at(-30.0, r), e180);
        assert!(go(cw_half, 270.0).distance(e270) < 1e-5);
        assert!(go(cw_half, 80.0).distance(e0) < 1e-5);
        assert!(go(cw_half, 100.0).distance(e180) < 1e-5);
        let ccw_big = arc(e0, at(45.0, r), e270);
        assert!(go(ccw_big, 200.0).distance(at(200.0, r)) < 1e-5);
        assert!(go(ccw_big, 300.0).distance(e270) < 1e-5);
        assert!(go(ccw_big, 340.0).distance(e0) < 1e-5);
        let cw_big = arc(e0, at(-45.0, r), e90);
        assert!(go(cw_big, 200.0).distance(at(200.0, r)) < 1e-5);
        assert!(go(cw_big, 60.0).distance(e90) < 1e-5);
        assert!(go(cw_big, 20.0).distance(e0) < 1e-5);
    }

    #[test]
    fn a_joint_is_held_for_every_end_at_it() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0)), line((10.0, 0.0), (10.0, 9.0))];
        let cs = [
            Constraint::Coincident { a: Element::Point { entity: 0, index: 1 }, b: edge([10.0, -5.0], [10.0, 50.0]) },
            Constraint::Coincident { a: Element::Point { entity: 0, index: 1 }, b: Element::Point { entity: 1, index: 0 } },
        ];
        assert_eq!(holds_at(&es, &cs, 1, 0), vec![0], "the join itself isn't a hold");
        assert_eq!(holds_at(&es, &cs, 1, 1), Vec::<usize>::new());
    }

    #[test]
    fn a_corner_holds_a_joint_and_the_origin_does_not() {
        let es = [line((0.0, 0.0), (10.0, 0.0)), line((10.0, 0.0), (10.0, 5.0))];
        let end = |entity, index| Element::Point { entity, index };
        let corner = Element::BodyCorner { body: ItemId(1), edges: [3, 4], u: 10_000_000, v: 0, far: false };
        let cs = [
            Constraint::Coincident { a: end(0, 0), b: Element::Origin { u: 0, v: 0 } },
            Constraint::Coincident { a: end(0, 1), b: corner },
        ];
        assert_eq!(holds_at(&es, &cs, 0, 1), [1]);
        assert_eq!(holds_at(&es, &cs, 1, 0), [1]);
        assert!(holds_at(&es, &cs, 0, 0).is_empty() && holds_at(&es, &cs, 1, 1).is_empty());
    }

    #[test]
    fn a_body_link_survives_saving_and_renumbering() {
        let c = Constraint::Midpoint { a: Element::Point { entity: 2, index: 0 }, b: edge([0.0, 0.0], [50.0, 0.0]) };
        let json = serde_json::to_value(&c).unwrap();
        assert_eq!((&json["b"]["kind"], &json["b"]["body"], &json["b"]["edge"]), (&"body_edge".into(), &1.into(), &3.into()));
        assert_eq!(serde_json::from_value::<Constraint>(json).unwrap(), c);
        let moved = c.remapped(&|e| (e == 2).then_some(0)).unwrap();
        assert!(moved.on_body() && moved.entities() == BTreeSet::from([0]));
    }

    #[test]
    fn the_gap_between_parallel_lines() {
        let es = [
            line((0.0, 0.0), (0.0, 10.0)),
            line((7.0, 30.0), (7.0, 20.0)), // the other way, not facing it
            line((0.0, 20.0), (0.0, 30.0)), // on the same line
            line((3.0, 0.0), (4.0, 10.0)),
            SketchEntity::Circle { center: DVec2::ZERO, radius: 1.0 },
            line((0.0, 10.0), (5.0, 10.0)), // from the end of the first
        ];
        let side = |entity| Element::Segment { entity, index: 0 };
        assert!((line_gap(&es, side(0), side(1)).unwrap() - 7.0).abs() < 1e-9);
        assert!(line_gap(&es, side(0), side(2)).unwrap() < 1e-9);
        assert_eq!(line_gap(&es, side(0), side(3)), None, "not parallel");
        assert_eq!(line_gap(&es, side(0), side(4)), None, "not a line");
        let end = Element::Point { entity: 1, index: 0 };
        let kept = |a, b| Constraint::PointDistance { a, b, value: 7.0, spot: None };
        for c in [kept(side(0), side(1)), kept(side(1), side(0)), kept(end, side(0))] {
            assert!(keeps_gap(&es, &c, side(0), side(1)) && keeps_gap(&es, &c, side(1), side(0)), "{c:?}");
            assert!(!keeps_gap(&es, &c, side(0), side(2)));
        }
        assert!(!keeps_gap(&es, &kept(end, Element::Point { entity: 0, index: 0 }), side(0), side(1)), "two points");
        assert!(!keeps_gap(&es, &kept(end, side(0)), Element::Point { entity: 1, index: 1 }, side(0)), "the other end alone");
        // A corner is an end of both lines meeting there.
        let corner = |index| kept(Element::Point { entity: 5, index }, side(1));
        assert!(keeps_gap(&es, &corner(0), side(0), side(1)) && keeps_gap(&es, &corner(0), side(1), side(0)));
        assert!(!keeps_gap(&es, &corner(1), side(0), side(1)), "off the line");
    }

    #[test]
    fn a_point_moves_on_its_own() {
        let line = SketchEntity::Line { a: DVec2::ZERO, b: DVec2::new(4.0, 0.0) };
        assert_eq!(with_point(&line, 1, DVec2::new(4.0, 2.0)), Some(SketchEntity::Line { a: DVec2::ZERO, b: DVec2::new(4.0, 2.0) }));
        let rect = SketchEntity::Rectangle { min: DVec2::ZERO, max: DVec2::new(4.0, 2.0) };
        // The corner at max goes; min, across from it, stays.
        assert_eq!(
            with_point(&rect, 2, DVec2::new(5.0, 3.0)),
            Some(SketchEntity::Rectangle { min: DVec2::ZERO, max: DVec2::new(5.0, 3.0) })
        );
        // The center takes the whole rectangle.
        assert_eq!(
            with_point(&rect, 4, DVec2::new(3.0, 1.0)),
            Some(SketchEntity::Rectangle { min: DVec2::new(1.0, 0.0), max: DVec2::new(5.0, 2.0) })
        );
        let poly = SketchEntity::Polygon { center: DVec2::ZERO, radius: 1.0, sides: 4, angle: 0.0, inner: false };
        let Some(SketchEntity::Polygon { radius, angle, .. }) = with_point(&poly, 1, DVec2::new(0.0, 2.0)) else { panic!() };
        assert!((radius - 2.0).abs() < 1e-12 && (angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert_eq!(with_point(&line, 7, DVec2::ZERO), None);
    }

    #[test]
    fn an_arc_with_pinned_ends_and_radius_is_defined() {
        // Radius 10 around (0, -5√3): a flatter arc than a half circle (whose radius can't shrink, so it reads as stuck).
        let c = DVec2::new(0.0, -75f64.sqrt());
        let arc = SketchEntity::Arc { a: DVec2::new(-5.0, 0.0), mid: c + DVec2::new(2.0, 96f64.sqrt()), b: DVec2::new(5.0, 0.0) };
        let es = vec![line((-5.0, 0.0), (5.0, 0.0)), arc];
        let pt = |entity, index| Element::Point { entity, index };
        let mut cs = vec![
            Constraint::Lock { entity: 0 },
            Constraint::Coincident { a: pt(1, 0), b: pt(0, 0) },
            Constraint::Coincident { a: pt(1, 1), b: pt(0, 1) },
        ];
        assert_eq!(fully_defined(&es, &cs), vec![true, false], "the radius is still free");
        cs.push(Constraint::Radius { a: Element::Curve { entity: 1 }, value: 10.0, spot: None });
        assert_eq!(fully_defined(&es, &cs), vec![true, true]);
    }

    #[test]
    fn a_driving_distance_sets_a_lines_length() {
        let es = vec![line((0.0, 0.0), (3.0, 4.0))];
        let cs =
            vec![Constraint::Distance { a: Element::Segment { entity: 0, index: 0 }, value: 10.0, along: Along::Absolute, spot: None }];
        let out = solve(&es, &cs, &Default::default()).unwrap();
        let SketchEntity::Line { a, b } = out[0] else { panic!("not a line") };
        assert!((a.distance(b) - 10.0).abs() < 1e-6);
    }

    #[test]
    fn a_horizontal_distance_sets_only_the_lines_width() {
        let es = vec![line((0.0, 0.0), (3.0, 4.0))];
        let cs =
            vec![Constraint::Distance { a: Element::Segment { entity: 0, index: 0 }, value: 6.0, along: Along::Horizontal, spot: None }];
        let out = solve(&es, &cs, &Default::default()).unwrap();
        let SketchEntity::Line { a, b } = out[0] else { panic!("not a line") };
        assert!(((b.x - a.x).abs() - 6.0).abs() < 1e-6, "{a} {b}");
        // Saved without the field when it's Absolute, so older files read the same.
        let json = serde_json::to_string(&cs[0]).unwrap();
        assert!(json.contains("horizontal"));
        let plain: Constraint =
            serde_json::from_str(r#"{"kind":"distance","a":{"kind":"segment","entity":0,"index":0},"value":2.0}"#).unwrap();
        assert!(matches!(plain, Constraint::Distance { along: Along::Absolute, .. }));
    }

    #[test]
    fn parallel_moves_the_second_line_only() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0)), line((0.0, 5.0), (10.0, 7.0))];
        let c = constraint_for("parallel", &es, &[0, 1]).unwrap();
        let out = solve(&es, std::slice::from_ref(&c), &BTreeSet::from([0])).unwrap();
        assert_eq!(out[0], es[0]);
        assert!(error(&out, &[c]) < 1e-6);
    }

    #[test]
    fn horizontal_coincident_and_tangent() {
        let es = vec![
            line((0.0, 0.0), (10.0, 1.0)),
            line((10.5, 1.2), (12.0, 8.0)),
            SketchEntity::Circle { center: DVec2::new(5.0, 6.0), radius: 3.0 },
        ];
        let cs = vec![
            constraint_for("horizontal_vertical", &es, &[0]).unwrap(),
            constraint_for("coincident", &es, &[0, 1]).unwrap(),
            constraint_for("tangent", &es, &[0, 2]).unwrap(),
        ];
        assert!(matches!(cs[0], Constraint::Horizontal { .. }));
        let out = solve(&es, &cs, &BTreeSet::new()).unwrap();
        assert!(error(&out, &cs) < 1e-6);
    }

    /// Stairs of `n` lines as Auto-constraining keeps them: the first level, each one square to the one before.
    fn stairs(n: u32) -> (Vec<SketchEntity>, Vec<Constraint>) {
        let corner = |i: u32| (f64::from(i.div_ceil(2)) * 10.0, f64::from(i / 2) * 7.0);
        let side = |entity| Element::Segment { entity, index: 0 };
        let mut cs = vec![Constraint::Horizontal { a: side(0) }];
        cs.extend((1..n).map(|i| Constraint::Perpendicular { a: side(i - 1), b: side(i) }));
        ((0..n).map(|i| line(corner(i), corner(i + 1))).collect(), cs)
    }

    /// A drag solves on every frame: a drawn outline of a hundred lines has to keep up.
    #[test]
    fn a_long_chain_follows_a_dragged_corner_at_once() {
        let (mut es, mut cs) = stairs(100);
        let to = DVec2::new(253.0, 179.0);
        for (k, i) in [(49, 1), (50, 0)] {
            es[k] = with_point(&es[k], i, to).unwrap();
        }
        cs.push(Constraint::Coincident { a: Element::Point { entity: 49, index: 1 }, b: Element::origin_at(to).unwrap() });
        let start = std::time::Instant::now();
        let out = solve(&es, &cs, &BTreeSet::new()).expect("the chain follows");
        let took = start.elapsed();
        assert!(error(&out, &cs) < 1e-5);
        assert!(points(&out[49])[1].distance(to) < 1e-5);
        assert!(points(&out[10])[0].distance(points(&es[10])[0]) < 1e-3, "far lines stay: {:?}", out[10]);
        assert!(took.as_millis() < 1000, "{took:?}");
    }

    /// Two constraints that contradict each other hold for lines of no length: that's no solution.
    #[test]
    fn contradictions_dont_collapse_lines() {
        let es = vec![line((10.0, 10.0), (50.0, 10.0)), line((50.0, 10.0), (50.0, 40.0))];
        let side = |entity| Element::Segment { entity, index: 0 };
        let cs = vec![
            Constraint::Horizontal { a: side(0) },
            Constraint::Perpendicular { a: side(0), b: side(1) },
            Constraint::Parallel { a: side(0), b: side(1) },
        ];
        assert!(solve(&es, &cs, &BTreeSet::new()).is_none());
    }

    #[test]
    fn impossible_constraints_fail() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0)), line((0.0, 5.0), (10.0, 5.0))];
        let cs = vec![
            Constraint::Lock { entity: 0 },
            Constraint::Lock { entity: 1 },
            Constraint::Perpendicular { a: Element::Segment { entity: 0, index: 0 }, b: Element::Segment { entity: 1, index: 0 } },
        ];
        assert!(solve(&es, &cs, &BTreeSet::new()).is_none());
    }

    #[test]
    fn remapping_drops_constraints_on_removed_elements() {
        let c = Constraint::Parallel { a: Element::Segment { entity: 0, index: 0 }, b: Element::Segment { entity: 2, index: 0 } };
        let shifted = c
            .remapped(&|e| {
                if e == 1 {
                    None
                } else if e > 1 {
                    Some(e - 1)
                } else {
                    Some(e)
                }
            })
            .unwrap();
        assert_eq!(shifted.entities(), BTreeSet::from([0, 1]));
        assert!(c.remapped(&|e| if e == 2 { None } else { Some(e) }).is_none());
    }
}

#[cfg(test)]
mod definition_tests {
    use super::*;

    fn line(a: (f64, f64), b: (f64, f64)) -> SketchEntity {
        SketchEntity::Line { a: DVec2::new(a.0, a.1), b: DVec2::new(b.0, b.1) }
    }

    #[test]
    fn locking_one_line_and_dimensioning_the_other_defines_both() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0)), line((10.0, 0.0), (10.0, 5.0))];
        let p = |e: u32, i: u32| Element::Point { entity: e, index: i };
        let seg = |e: u32| Element::Segment { entity: e, index: 0 };
        let mut cs = vec![Constraint::Coincident { a: p(1, 0), b: p(0, 1) }, Constraint::Perpendicular { a: seg(0), b: seg(1) }];
        assert_eq!(fully_defined(&es, &cs), vec![false, false]);
        cs.push(Constraint::Lock { entity: 0 });
        assert_eq!(fully_defined(&es, &cs), vec![true, false], "the second line can still grow");
        cs.push(Constraint::Distance { a: seg(1), value: 5.0, along: Along::Absolute, spot: None });
        assert_eq!(fully_defined(&es, &cs), vec![true, true]);
    }

    #[test]
    fn lines_drawn_end_to_end_are_defined_through_their_corners() {
        // Two level lines out from a circle and an upright one across, sized 32 and symmetric about a locked axis.
        let x = (55.5f64 * 55.5 - 256.0).sqrt();
        let circle = SketchEntity::Circle { center: DVec2::ZERO, radius: 55.5 };
        let es = vec![
            circle,
            line((0.0, 0.0), (45.0, 0.0)),
            line((x, 16.0), (95.0, 16.0)),
            line((95.0, 16.0), (95.0, -16.0)),
            line((95.0, -16.0), (x, -16.0)),
        ];
        let p = |entity, index| Element::Point { entity, index };
        let seg = |entity| Element::Segment { entity, index: 0 };
        let rim = Element::Curve { entity: 0 };
        let mut cs = vec![
            Constraint::Lock { entity: 0 },
            Constraint::Lock { entity: 1 },
            Constraint::Coincident { a: p(2, 0), b: rim },
            Constraint::Coincident { a: p(4, 1), b: rim },
            Constraint::Horizontal { a: seg(2) },
            Constraint::Perpendicular { a: seg(2), b: seg(3) },
            Constraint::Horizontal { a: seg(4) },
            Constraint::Symmetric { a: p(2, 1), b: p(4, 0), axis: seg(1) },
            Constraint::Distance { a: seg(3), value: 32.0, along: Along::Absolute, spot: None },
        ];
        assert_eq!(fully_defined(&es, &cs), vec![true, true, false, false, false], "the upright line can still slide out");
        cs.push(Constraint::Distance { a: seg(2), value: 95.0 - x, along: Along::Absolute, spot: None });
        assert_eq!(fully_defined(&es, &cs), vec![true; 5]);
    }
}

#[cfg(test)]
pub(crate) mod offset_tests {
    use super::*;

    fn line(a: (f64, f64), b: (f64, f64)) -> SketchEntity {
        SketchEntity::Line { a: DVec2::new(a.0, a.1), b: DVec2::new(b.0, b.1) }
    }

    fn circle(x: f64, y: f64, radius: f64) -> SketchEntity {
        SketchEntity::Circle { center: DVec2::new(x, y), radius }
    }

    fn offset(es: &[SketchEntity], pairs: &[(u32, u32)], value: f64, at: OffsetSpot) -> Constraint {
        let pairs = pairs.iter().map(|&(s, c)| offset_pair(es, s, c, value, 1e-6).unwrap()).collect();
        Constraint::Offset { pairs, value, at }
    }

    /// A circle of radius 15 and its copy 5 outside.
    fn ring() -> (Vec<SketchEntity>, Constraint) {
        let es = vec![circle(0.0, 0.0, 15.0), circle(0.0, 0.0, 20.0)];
        let c = offset(&es, &[(0, 1)], 5.0, OffsetSpot::default());
        (es, c)
    }

    /// The sides of a rectangle from (x0, y0) to (x1, y1): bottom, right, top, left.
    fn sides(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<SketchEntity> {
        vec![line((x0, y0), (x1, y0)), line((x1, y0), (x1, y1)), line((x1, y1), (x0, y1)), line((x0, y1), (x0, y0))]
    }

    /// A 40 × 20 outline (curves 0..4) and its copy `d` outside, or inside when negative (4..8).
    pub(crate) fn frame(d: f64, at: OffsetSpot) -> (Vec<SketchEntity>, Constraint) {
        let mut es = sides(0.0, 0.0, 40.0, 20.0);
        es.extend(sides(-d, -d, 40.0 + d, 20.0 + d));
        let c = offset(&es, &[(0, 4), (1, 5), (2, 6), (3, 7)], d.abs(), at);
        (es, c)
    }

    fn near(p: DVec2, q: (f64, f64)) -> bool {
        p.distance(DVec2::new(q.0, q.1)) < 1e-6
    }

    fn with_value(c: &Constraint, v: f64) -> Constraint {
        let Constraint::Offset { pairs, at, .. } = c else { panic!("{c:?}") };
        Constraint::Offset { pairs: pairs.clone(), value: v, at: *at }
    }

    #[test]
    fn an_offset_holds_at_its_distance() {
        let arc = |r: f64| SketchEntity::Arc { a: DVec2::new(r, 0.0), mid: DVec2::from_angle(0.7) * r, b: DVec2::new(0.0, r) };
        let hexagon = |radius: f64| SketchEntity::Polygon { center: DVec2::new(3.0, 1.0), radius, sides: 6, angle: 0.2, inner: false };
        let arcs = vec![arc(10.0), arc(8.0)];
        let hexagons = vec![hexagon(10.0), hexagon(10.0 + 2.0 / (std::f64::consts::PI / 6.0).cos())];
        let cases = [
            ring(),
            frame(3.5, OffsetSpot::default()),
            frame(-3.5, OffsetSpot::default()),
            (arcs.clone(), offset(&arcs, &[(0, 1)], 2.0, OffsetSpot::default())),
            (hexagons.clone(), offset(&hexagons, &[(0, 1)], 2.0, OffsetSpot::default())),
        ];
        for (es, c) in &cases {
            assert!(error(es, std::slice::from_ref(c)) < 1e-9, "{es:?}");
        }
        let (mut es, c) = ring();
        es[1] = circle(0.0, 0.0, 21.0);
        assert!((error(&es, &[c]) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_polygons_side_pairs_with_a_line() {
        let hexagon = SketchEntity::Polygon { center: DVec2::ZERO, radius: 10.0, sides: 6, angle: 0.0, inner: false };
        let (a, b) = segments(&hexagon)[2];
        let n = (b - a).normalize().perp() * -2.0;
        let es = vec![hexagon, SketchEntity::Line { a: b + n, b: a + n }];
        let pair = offset_pair(&es, 0, 1, 2.0, 1e-6).unwrap();
        assert_eq!((pair.source, pair.copy), (Element::Segment { entity: 0, index: 2 }, Element::Segment { entity: 1, index: 0 }));
        assert!(offset_pair(&es, 0, 1, 2.5, 1e-6).is_none(), "not that far apart");
    }

    #[test]
    fn moving_the_source_moves_the_copy() {
        let (mut es, c) = ring();
        es[0] = circle(3.0, 4.0, 10.0);
        let out = solve(&es, &[c], &BTreeSet::from([0])).unwrap();
        let (center, radius) = curve(&out[1]).unwrap();
        assert!(near(center, (3.0, 4.0)) && (radius - 15.0).abs() < 1e-6, "{center} {radius}");

        let (mut es, c) = frame(3.5, OffsetSpot::default());
        es.splice(0..4, sides(0.0, 0.0, 50.0, 20.0));
        let out = solve(&es, &[c], &(0..4).collect()).unwrap();
        let (a, b) = segments(&out[5])[0];
        assert!(near(a, (53.5, -3.5)) && near(b, (53.5, 23.5)), "{a} {b}");
    }

    #[test]
    fn a_polygon_without_sides_has_no_offset_ends() {
        let polygon = |radius: f64, sides| SketchEntity::Polygon { center: DVec2::ZERO, radius, sides, angle: 0.0, inner: false };
        let pair = OffsetPair { source: Element::Curve { entity: 0 }, copy: Element::Curve { entity: 1 }, side: 1 };
        let c = Constraint::Offset { pairs: vec![pair], value: 2.0, at: OffsetSpot::default() };
        assert_eq!(offset_ends(&[polygon(10.0, 0), polygon(12.0, 6)], &c), None);
    }

    #[test]
    fn the_source_leads_and_the_copy_follows() {
        let (mut es, c) = frame(3.5, OffsetSpot::default());
        let held = |entity, index, x: f64, y: f64| Constraint::Coincident {
            a: Element::Point { entity, index },
            b: Element::origin_at(DVec2::new(x, y)).unwrap(),
        };
        // The source's top right corner goes to (46, 23).
        es[1] = line((40.0, 0.0), (46.0, 23.0));
        es[2] = line((46.0, 23.0), (0.0, 20.0));
        let cs = [c, held(1, 1, 46.0, 23.0)];
        let out = solve(&es, &cs, &BTreeSet::new()).unwrap();
        assert_eq!(out[..4], es[..4], "the other corners stay");
        assert!(error(&out, &cs) < 1e-6);

        // A corner of the copy put somewhere else still takes the source along.
        let (es, c) = frame(3.5, OffsetSpot::default());
        let cs = [c, held(5, 1, 50.0, 25.0)];
        let out = solve(&es, &cs, &BTreeSet::new()).unwrap();
        assert!(error(&out, &cs) < 1e-6 && out[..4] != es[..4]);
    }

    #[test]
    fn a_fixed_source_defines_its_offset() {
        let (es, c) = ring();
        let center = Element::Point { entity: 0, index: 0 };
        let cs = [
            c,
            Constraint::Coincident { a: center, b: Element::Origin { u: 0, v: 0 } },
            Constraint::Radius { a: Element::Curve { entity: 0 }, value: 15.0, spot: None },
        ];
        assert_eq!(fully_defined(&es, &cs[..2]), vec![false, false]);
        assert_eq!(fully_defined(&es, &cs), vec![true, true]);
    }

    #[test]
    fn a_copy_never_turns_around() {
        let (es, c) = frame(-3.0, OffsetSpot::default());
        let sources = (0..4).collect();
        assert!(solve(&es, &[with_value(&c, 9.0)], &sources).is_some(), "9 from each side still leaves room");
        assert!(solve(&es, &[with_value(&c, 12.0)], &sources).is_none());
        let mut low = es.clone();
        low.splice(0..4, sides(0.0, 0.0, 40.0, 5.0));
        assert!(solve(&low, &[c], &sources).is_none(), "5 high has no room 3 inside");
    }

    #[test]
    fn losing_a_side_keeps_the_rest() {
        let (_, c) = frame(3.5, OffsetSpot { pair: 2, t: Some(0.25), out: None });
        let without = |gone: &'static [u32]| c.remapped(&move |e| (!gone.contains(&e)).then_some(e));
        let parts = |c: Option<Constraint>| match c {
            Some(Constraint::Offset { pairs, at, .. }) => Some((pairs.len(), at)),
            _ => None,
        };
        assert_eq!(parts(without(&[2])), Some((3, OffsetSpot::default())), "the dimension's own side went");
        assert_eq!(parts(without(&[4])), Some((3, OffsetSpot { pair: 1, t: Some(0.25), out: None })));
        assert_eq!(parts(without(&[0, 1, 2, 3])), None);
    }

    #[test]
    fn the_dimension_sits_at_its_spot() {
        let (es, c) = ring();
        let Constraint::Offset { pairs, value, .. } = c else { panic!() };
        let t = offset_spot(&es, pairs[0].source, DVec2::new(12.0, -9.0));
        let (p, q) = offset_ends(&es, &Constraint::Offset { pairs, value, at: OffsetSpot { pair: 0, t, out: None } }).unwrap();
        assert!(near(p, (12.0, -9.0)) && near(q, (16.0, -12.0)), "{p} {q}");

        let side = Element::Segment { entity: 3, index: 0 };
        let (es, _) = frame(3.5, OffsetSpot::default());
        let t = offset_spot(&es, side, DVec2::new(0.0, 8.0));
        let (p, q) = offset_ends(&es, &frame(3.5, OffsetSpot { pair: 3, t, out: None }).1).unwrap();
        assert!(near(p, (0.0, 8.0)) && near(q, (-3.5, 8.0)), "{p} {q}");

        // Beside the inner copy's end: moved along to where the copy is.
        let t = offset_spot(&es, side, DVec2::new(0.0, 1.0));
        let (es, c) = frame(-3.5, OffsetSpot { pair: 3, t, out: None });
        let (p, q) = offset_ends(&es, &c).unwrap();
        assert!(near(p, (0.0, 3.5)) && near(q, (3.5, 3.5)), "{p} {q}");

        let (es, c) = frame(3.5, OffsetSpot::default());
        let (p, q) = offset_ends(&es, &c).unwrap();
        assert!(near(p, (20.0, 0.0)) && near(q, (20.0, -3.5)), "the middle: {p} {q}");
    }

    #[test]
    fn a_spot_on_an_arc_or_a_polygon_comes_back() {
        let arc = SketchEntity::Arc { a: DVec2::new(10.0, 0.0), mid: DVec2::from_angle(-0.7) * 10.0, b: DVec2::new(0.0, -10.0) };
        let out = SketchEntity::Arc { a: DVec2::new(12.0, 0.0), mid: DVec2::from_angle(-0.7) * 12.0, b: DVec2::new(0.0, -12.0) };
        let hexagon = |radius: f64| SketchEntity::Polygon { center: DVec2::ZERO, radius, sides: 6, angle: 0.0, inner: false };
        let grown = hexagon(10.0 + 2.0 / (std::f64::consts::PI / 6.0).cos());
        let corners = segments(&hexagon(10.0))[4];
        for (es, p) in [(vec![arc, out], DVec2::from_angle(-0.3) * 10.0), (vec![hexagon(10.0), grown], corners.0.lerp(corners.1, 0.3))] {
            let t = offset_spot(&es, Element::Curve { entity: 0 }, p);
            let (from, to) = offset_ends(&es, &offset(&es, &[(0, 1)], 2.0, OffsetSpot { pair: 0, t, out: None })).unwrap();
            assert!(from.distance(p) < 1e-9, "{from} {p}");
            assert!((from.distance(to) - 2.0).abs() < 1e-9 && to.length() > from.length(), "{from} {to}");
        }
    }

    #[test]
    fn an_offset_saves_and_loads() {
        let (_, c) = frame(3.5, OffsetSpot { pair: 1, t: Some(0.4), out: None });
        let json = serde_json::to_value(&c).unwrap();
        assert_eq!(json["kind"], "offset");
        assert_eq!(serde_json::from_value::<Constraint>(json).unwrap(), c);
    }

    #[test]
    fn an_offset_spelled_out() {
        let count = |c: &Constraint, label: &str| c.spelled_out().iter().filter(|c| c.label() == label).count();
        let (es, c) = frame(3.5, OffsetSpot::default());
        assert_eq!((count(&c, "Parallel"), count(&c, "Distance"), c.spelled_out().len()), (4, 4, 8));
        assert!(error(&es, &c.spelled_out()) < 1e-9);
        let (_, c) = ring();
        assert_eq!((count(&c, "Concentric"), c.spelled_out().len()), (1, 1));
        let lock = Constraint::Lock { entity: 0 };
        assert_eq!(lock.spelled_out(), vec![lock.clone()]);
    }
}

#[cfg(test)]
mod placing_tests {
    use super::*;

    fn line(a: (f64, f64), b: (f64, f64)) -> SketchEntity {
        SketchEntity::Line { a: DVec2::new(a.0, a.1), b: DVec2::new(b.0, b.1) }
    }

    fn side(entity: u32) -> Element {
        Element::Segment { entity, index: 0 }
    }

    fn length(along: Along) -> Constraint {
        Constraint::Distance { a: side(0), value: 10.0, along, spot: None }
    }

    fn gap(a: Element, b: Element) -> Constraint {
        Constraint::PointDistance { a, b, value: 15.0, spot: None }
    }

    fn radius() -> Constraint {
        Constraint::Radius { a: Element::Curve { entity: 0 }, value: 5.0, spot: None }
    }

    /// `c` moved to `p`, and where it is drawn then.
    fn moved(c: &Constraint, es: &[SketchEntity], p: (f64, f64)) -> (Constraint, PlacedDimension) {
        let c = c.placed_at(es, DVec2::new(p.0, p.1)).unwrap();
        let at = c.placed(es).unwrap();
        (c, at)
    }

    #[track_caller]
    fn near(got: DVec2, want: (f64, f64)) {
        assert!(got.distance(DVec2::new(want.0, want.1)) < 1e-9, "{got} is not {want:?}");
    }

    #[track_caller]
    fn near_both(got: [DVec2; 2], want: [(f64, f64); 2]) {
        near(got[0], want[0]);
        near(got[1], want[1]);
    }

    #[test]
    fn a_moved_length_keeps_its_place_beside_the_line() {
        let es = [line((0.0, 0.0), (10.0, 0.0))];
        assert_eq!(length(Along::Absolute).placed(&es), None, "not moved");
        let (c, at) = moved(&length(Along::Absolute), &es, (2.5, 4.0));
        let Constraint::Distance { value: 10.0, spot: Some(spot), .. } = c else { panic!("{c:?}") };
        assert!((spot.along - 0.25).abs() < 1e-9 && (spot.out - 4.0).abs() < 1e-9, "{spot:?}");
        near(at.label, (2.5, 4.0));
        near_both(at.line, [(0.0, 4.0), (10.0, 4.0)]);
        near_both(at.ends, [(0.0, 0.0), (10.0, 0.0)]);
        near(moved(&length(Along::Absolute), &es, (14.0, -3.0)).1.label, (14.0, -3.0));
        near(moved(&length(Along::Absolute), &es, (-6.0, 2.0)).1.label, (-6.0, 2.0));
        near_both(moved(&length(Along::Absolute), &es, (14.0, -3.0)).1.line, [(0.0, -3.0), (10.0, -3.0)]);
        near(c.placed(&[line((0.0, 0.0), (20.0, 0.0))]).unwrap().label, (5.0, 4.0));

        let es = [line((0.0, 0.0), (6.0, 8.0))];
        near_both(moved(&length(Along::Horizontal), &es, (3.0, 12.0)).1.line, [(0.0, 12.0), (6.0, 12.0)]);
        let (_, at) = moved(&length(Along::Vertical), &es, (10.0, 4.0));
        near_both(at.line, [(10.0, 0.0), (10.0, 8.0)]);
        near_both(at.ends, [(0.0, 0.0), (6.0, 8.0)]);
    }

    #[test]
    fn a_moved_distance_keeps_its_place() {
        let es = [line((0.0, 5.0), (0.0, 9.0)), line((-10.0, 0.0), (10.0, 0.0))];
        let (c, at) = moved(&gap(Element::Point { entity: 0, index: 0 }, side(1)), &es, (3.0, 2.5));
        let Constraint::PointDistance { spot: Some(spot), .. } = c else { panic!("{c:?}") };
        assert!((spot.along - 0.5).abs() < 1e-9 && (spot.out - 3.0).abs() < 1e-9, "{spot:?}");
        near(at.label, (3.0, 2.5));
        near_both(at.ends, [(0.0, 5.0), (0.0, 0.0)]);

        let es = [line((0.0, 0.0), (0.0, 20.0)), line((15.0, 0.0), (15.0, 30.0))];
        let (_, at) = moved(&gap(side(0), side(1)), &es, (5.0, 40.0));
        near_both(at.line, [(0.0, 40.0), (15.0, 40.0)]);
        near_both(at.ends, [(0.0, 20.0), (15.0, 30.0)]);
        near_both(moved(&gap(side(0), side(1)), &es, (5.0, 25.0)).1.ends, [(0.0, 20.0), (15.0, 25.0)]);
        near_both(moved(&gap(side(0), side(1)), &es, (5.0, 10.0)).1.ends, [(0.0, 10.0), (15.0, 10.0)]);
        near_both(moved(&gap(side(0), side(1)), &es, (5.0, -7.0)).1.ends, [(0.0, 0.0), (15.0, 0.0)]);
    }

    #[test]
    fn a_moved_diameter_turns_about_its_center() {
        let circle = |radius| [SketchEntity::Circle { center: DVec2::new(3.0, 2.0), radius }];
        let (c, at) = moved(&radius(), &circle(5.0), (3.0, 9.5));
        let Constraint::Radius { spot: Some(spot), .. } = c else { panic!("{c:?}") };
        assert!((spot.along - 1.5).abs() < 1e-9, "{spot:?}");
        near(at.label, (3.0, 9.5));
        near_both(at.line, [(3.0, -3.0), (3.0, 7.0)]);
        assert_eq!(at.ends, at.line);
        near(c.placed(&circle(10.0)).unwrap().label, (3.0, 17.0));

        let arc = [SketchEntity::Arc { a: DVec2::new(5.0, 0.0), mid: DVec2::new(0.0, 5.0), b: DVec2::new(-5.0, 0.0) }];
        // An arc's radius is a leader instead, ending on the curve.
        let leader = c.placed(&arc).unwrap();
        near(leader.line[1], (0.0, 5.0));
    }

    #[test]
    fn unusable_positions_are_automatic() {
        let es = [line((0.0, 0.0), (10.0, 0.0))];
        let at = |along, out| Constraint::Distance { a: side(0), value: 10.0, along: Along::Absolute, spot: Some(LineSpot { along, out }) };
        assert!(at(0.5, 3.0).placed(&es).is_some());
        for x in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN, 1e300] {
            assert_eq!(at(x, 1.0).placed(&es), None, "along {x}");
            assert_eq!(at(0.5, x).placed(&es), None, "out {x}");
            assert_eq!(length(Along::Absolute).placed_at(&es, DVec2::new(1.0, x)), None, "{x}");
        }
        assert_eq!(at(0.5, 3.0).placed(&[line((1.0, 1.0), (1.0, 1.0))]), None, "no length");
        assert_eq!(at(0.5, 3.0).placed(&[]), None, "no line");
        let circle = [SketchEntity::Circle { center: DVec2::ZERO, radius: 5.0 }];
        let round =
            |along, angle| Constraint::Radius { a: Element::Curve { entity: 0 }, value: 5.0, spot: Some(RoundSpot { along, angle }) };
        assert!(round(0.5, 3.0).placed(&circle).is_some());
        for (along, angle) in [(-1.0, 0.0), (f64::NAN, 0.0), (1e300, 0.0), (0.5, f64::INFINITY)] {
            assert_eq!(round(along, angle).placed(&circle), None, "{along} {angle}");
        }
    }

    #[test]
    fn positions_follow_renumbering_and_old_files_load() {
        let line_spot = Some(LineSpot { along: 0.25, out: 4.0 });
        let all = [
            Constraint::Distance { a: side(0), value: 10.0, along: Along::Horizontal, spot: line_spot },
            Constraint::PointDistance { a: side(0), b: side(1), value: 10.0, spot: line_spot },
            Constraint::Radius { a: Element::Curve { entity: 0 }, value: 5.0, spot: Some(RoundSpot { along: 1.5, angle: 0.5 }) },
        ];
        for c in &all {
            let up = c.remapped(&|e| Some(e + 1)).unwrap();
            assert_ne!(up.elements(), c.elements());
            assert_eq!(up.with_elements(&c.elements()).as_ref(), Some(c));
            let json = serde_json::to_string(c).unwrap();
            assert_eq!(&serde_json::from_str::<Constraint>(&json).unwrap(), c);
        }
        let old = r#"{"kind":"distance","a":{"kind":"segment","entity":0,"index":0},"value":10.0}"#;
        let c: Constraint = serde_json::from_str(old).unwrap();
        assert_eq!(c, length(Along::Absolute));
        assert_eq!(serde_json::to_string(&c).unwrap(), old);
    }

    #[test]
    fn only_the_same_dimension_is_the_same() {
        let es = [line((0.0, 0.0), (10.0, 0.0)), line((0.0, 5.0), (10.0, 5.0))];
        let c = gap(side(0), side(1));
        assert!(c.same_dimension(&c.placed_at(&es, DVec2::new(1.0, 20.0)).unwrap()));
        assert!(!c.same_dimension(&gap(side(1), side(0))), "the other way round");
        assert!(!length(Along::Absolute).same_dimension(&gap(side(0), side(1))));
        assert!(!length(Along::Absolute).same_dimension(&length(Along::Vertical)), "another Distance Type");
        let lock = Constraint::Lock { entity: 0 };
        assert!(!lock.same_dimension(&lock), "not a dimension");
    }

    #[test]
    fn the_position_does_not_reach_the_solver() {
        let es = [line((0.0, 0.0), (7.0, 0.0))];
        let plain = length(Along::Absolute);
        let placed = plain.placed_at(&es, DVec2::new(1.0, 30.0)).unwrap();
        assert_ne!(plain, placed);
        assert_eq!(residuals(&es, &plain), residuals(&es, &placed));
        assert_eq!(solve(&es, &[plain], &BTreeSet::new()), solve(&es, &[placed], &BTreeSet::new()));
    }

    #[test]
    fn round_and_straight_body_edges_meet_the_constraints() {
        let rim = Element::BodyEdge {
            body: ItemId(1),
            edge: 3,
            shape: EdgeShape::of(&SketchEntity::Circle { center: DVec2::new(50.0, 0.0), radius: 5.0 }).unwrap(),
            far: false,
        };
        let side = Element::BodyEdge {
            body: ItemId(1),
            edge: 4,
            shape: EdgeShape::of(&SketchEntity::Line { a: DVec2::new(-200.0, -100.0), b: DVec2::new(200.0, -100.0) }).unwrap(),
            far: false,
        };
        let es = vec![
            SketchEntity::Circle { center: DVec2::new(60.0, 10.0), radius: 20.0 },
            SketchEntity::Line { a: DVec2::new(0.0, 0.0), b: DVec2::new(10.0, 30.0) },
        ];
        let circle = Element::Curve { entity: 0 };
        let line = Element::Segment { entity: 1, index: 0 };
        for c in [
            Constraint::Concentric { a: circle, b: rim },
            Constraint::Equal { a: circle, b: rim },
            Constraint::Parallel { a: line, b: side },
        ] {
            let all = vec![c.clone()];
            let solved = solve(&es, &all, &BTreeSet::new()).unwrap_or_else(|| panic!("{c:?}"));
            assert!(residuals(&solved, &c).unwrap().iter().all(|r| r.abs() < 1e-6), "{c:?}");
        }
        let concentric = solve(&es, &[Constraint::Concentric { a: circle, b: rim }], &BTreeSet::new()).unwrap();
        assert!(
            matches!(concentric[0], SketchEntity::Circle { center, radius } if center.distance(DVec2::new(50.0, 0.0)) < 1e-6 && (radius - 20.0).abs() < 1e-6)
        );
    }

    #[test]
    fn angle_and_offset_positions_survive_save_and_load() {
        let angle = Constraint::Angle { a: side(0), b: side(1), value: 40.0, spot: Some(AngleSpot { out: 12.0, along: 1.4 }) };
        let back: Constraint = serde_json::from_str(&serde_json::to_string(&angle).unwrap()).unwrap();
        assert_eq!(back, angle);
        let plain = Constraint::Angle { a: side(0), b: side(1), value: 40.0, spot: None };
        assert!(!serde_json::to_string(&plain).unwrap().contains("spot"));
        let offset = Constraint::Offset {
            pairs: vec![OffsetPair { source: side(0), copy: side(1), side: 1 }],
            value: 2.0,
            at: OffsetSpot { pair: 0, t: Some(1.3), out: Some(-0.5) },
        };
        let back: Constraint = serde_json::from_str(&serde_json::to_string(&offset).unwrap()).unwrap();
        assert_eq!(back, offset);
        // Saved before positions: no `spot`, no `out`.
        let mut old = serde_json::to_value(&angle).unwrap();
        old.as_object_mut().unwrap().remove("spot").unwrap();
        assert_eq!(serde_json::from_value::<Constraint>(old).unwrap(), plain);
        let mut old = serde_json::to_value(&offset).unwrap();
        old["at"].as_object_mut().unwrap().remove("out").unwrap();
        assert!(matches!(serde_json::from_value(old).unwrap(), Constraint::Offset { at: OffsetSpot { out: None, .. }, .. }));
        let plain = Constraint::Offset { pairs: Vec::new(), value: 2.0, at: OffsetSpot { pair: 0, t: Some(0.5), out: None } };
        assert!(!serde_json::to_string(&plain).unwrap().contains("out"));
    }

    #[test]
    fn an_offset_is_the_same_dimension_whatever_its_value_and_place() {
        let pair = |copy| OffsetPair { source: side(0), copy: side(copy), side: 1 };
        let offset = |copy, value, t| Constraint::Offset { pairs: vec![pair(copy)], value, at: OffsetSpot { pair: 0, t, out: None } };
        assert!(offset(1, 2.0, None).same_dimension(&offset(1, 5.0, Some(0.2))));
        assert!(!offset(1, 2.0, None).same_dimension(&offset(2, 2.0, None)));
    }

    #[test]
    fn angle_and_offset_positions_follow_their_curves() {
        let angle = Constraint::Angle { a: side(0), b: side(1), value: 40.0, spot: Some(AngleSpot { out: 3.0, along: 0.2 }) };
        let moved = angle.with_elements(&[side(4), side(5)]).unwrap();
        assert!(matches!(moved, Constraint::Angle { spot: Some(AngleSpot { out: 3.0, .. }), .. }));
        let renumbered = angle.remapped(&|e| Some(e + 1)).unwrap();
        assert!(matches!(renumbered, Constraint::Angle { spot: Some(AngleSpot { along: 0.2, .. }), .. }));
        let offset = Constraint::Offset {
            pairs: vec![OffsetPair { source: side(0), copy: side(1), side: 1 }],
            value: 2.0,
            at: OffsetSpot { pair: 0, t: Some(0.4), out: Some(1.5) },
        };
        let renumbered = offset.remapped(&|e| Some(e + 1)).unwrap();
        assert!(matches!(renumbered, Constraint::Offset { at: OffsetSpot { out: Some(1.5), .. }, .. }));
    }

    fn is_at(p: DVec2, x: f64, y: f64) -> bool {
        p.distance(DVec2::new(x, y)) < 1e-9
    }

    #[test]
    fn a_radius_leader_sits_inside_outside_and_past_the_center() {
        let at = |angle: f64, along| radius_leader(DVec2::ZERO, 10.0, None, RoundSpot { angle: angle.to_radians(), along }).unwrap();
        let inside = at(0.0, 0.5);
        assert!(is_at(inside.line[0], 0.0, 0.0) && is_at(inside.line[1], 10.0, 0.0) && is_at(inside.label, 5.0, 0.0));
        let outside = at(90.0, 2.0);
        assert!(is_at(outside.line[0], 0.0, 20.0) && is_at(outside.line[1], 0.0, 10.0) && is_at(outside.label, 0.0, 20.0));
        let past = at(0.0, -0.5);
        assert!(is_at(past.label, -5.0, 0.0) && is_at(past.line[0], -5.0, 0.0) && is_at(past.line[1], 10.0, 0.0));
        assert_eq!(past.ends[0], past.ends[1], "a whole circle has nothing to continue");
    }

    #[test]
    fn an_arcs_leader_outside_its_sweep_continues_the_curve() {
        // The upper half, (10,0) round to (-10,0).
        let es = vec![SketchEntity::Arc { a: DVec2::new(10.0, 0.0), mid: DVec2::new(0.0, 10.0), b: DVec2::new(-10.0, 0.0) }];
        let r = Constraint::Radius { a: Element::Curve { entity: 0 }, value: 10.0, spot: None };
        let below = r.placed_at(&es, DVec2::new(1.0, -15.0)).unwrap().placed(&es).unwrap();
        assert!(below.ends[0].distance(DVec2::new(10.0 / 226f64.sqrt(), -150.0 / 226f64.sqrt())) < 1e-6, "{below:?}");
        assert!(is_at(below.ends[1], 10.0, 0.0), "the nearer end: {below:?}");
        let over = r.placed_at(&es, DVec2::new(3.0, 4.0)).unwrap().placed(&es).unwrap();
        assert_eq!(over.ends[0], over.ends[1]);
        assert!(is_at(over.label, 3.0, 4.0));
    }

    #[test]
    fn an_arcs_radius_dragged_past_the_center_runs_through_it() {
        let es = vec![SketchEntity::Arc { a: DVec2::new(10.0, 0.0), mid: DVec2::new(0.0, 10.0), b: DVec2::new(-10.0, 0.0) }];
        let r = Constraint::Radius { a: Element::Curve { entity: 0 }, value: 10.0, spot: None };
        let moved = r.placed_at(&es, DVec2::new(0.0, -3.0)).unwrap();
        let Constraint::Radius { spot: Some(spot), .. } = moved else { panic!("{moved:?}") };
        assert!(spot.along < 0.0, "{spot:?}");
        let at = moved.placed(&es).unwrap();
        assert!(is_at(at.label, 0.0, -3.0) && is_at(at.line[0], 0.0, -3.0) && is_at(at.line[1], 0.0, 10.0), "{at:?}");
        assert_eq!(at.ends[0], at.ends[1]);
    }

    #[test]
    fn an_angle_moves_out_past_a_side_and_into_the_opposite_angle() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0)), line((0.0, 0.0), (0.0, 10.0))];
        let angle = Constraint::Angle { a: side(0), b: side(1), value: 90.0, spot: None };
        let spot = |x, y| {
            let moved = angle.placed_at(&es, DVec2::new(x, y)).unwrap();
            let arc = moved.placed_arc(&es).unwrap();
            assert!(arc.label.distance(DVec2::new(x, y)) < 1e-9, "{arc:?} for ({x}, {y})");
            let Constraint::Angle { spot: Some(spot), .. } = moved else { panic!() };
            (spot, arc)
        };
        let (s, arc) = spot(5.0, 5.0);
        assert!((s.out - 50f64.sqrt()).abs() < 1e-9 && (s.along - 0.5).abs() < 1e-9 && !arc.opposite);
        assert!((arc.sweep.abs() - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "unmoved past neither side");
        let (s, arc) = spot(5.0, -1.0);
        assert!(s.along < 0.0 && s.out > 0.0 && !arc.opposite);
        assert!(arc.sweep.abs() > std::f64::consts::FRAC_PI_2, "the arc runs on past the first side");
        let (s, arc) = spot(-5.0, -5.0);
        assert!(s.out < 0.0 && arc.opposite);
        let (s, arc) = spot(-5.0, 5.0);
        assert!(s.along > 1.0 && !arc.opposite, "{s:?}");
    }

    #[test]
    fn an_offset_value_slides_past_the_source_and_along_the_arrow() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0)), line((0.0, 3.0), (10.0, 3.0))];
        let offset = Constraint::Offset {
            pairs: vec![OffsetPair { source: side(0), copy: side(1), side: 1 }],
            value: 3.0,
            at: OffsetSpot::default(),
        };
        let moved = offset.placed_at(&es, DVec2::new(14.0, 1.5)).unwrap();
        let Constraint::Offset { at, .. } = moved else { panic!() };
        assert!(at.t.unwrap() > 1.0 && (at.out.unwrap() - 1.5).abs() < 1e-9, "{at:?}");
        let placed = moved.placed(&es).unwrap();
        assert!(is_at(placed.label, 14.0, 1.5) && is_at(placed.line[0], 14.0, 0.0) && is_at(placed.line[1], 14.0, 3.0), "{placed:?}");
        assert!(is_at(placed.ends[0], 10.0, 0.0) && is_at(placed.ends[1], 10.0, 3.0), "extension lines from the ends: {placed:?}");
        let beyond = offset.placed_at(&es, DVec2::new(5.0, 7.0)).unwrap().placed(&es).unwrap();
        assert!(is_at(beyond.label, 5.0, 7.0) && is_at(beyond.ends[0], 5.0, 0.0));
        assert!(offset.placed(&es).is_none(), "unmoved: drawn as before");
    }

    #[test]
    fn a_circles_offset_turns_with_the_pointer() {
        let es = vec![SketchEntity::Circle { center: DVec2::ZERO, radius: 5.0 }, SketchEntity::Circle { center: DVec2::ZERO, radius: 7.0 }];
        let pair = OffsetPair { source: Element::Curve { entity: 0 }, copy: Element::Curve { entity: 1 }, side: 1 };
        let offset = Constraint::Offset { pairs: vec![pair], value: 2.0, at: OffsetSpot::default() };
        let placed = offset.placed_at(&es, DVec2::new(0.0, -9.0)).unwrap().placed(&es).unwrap();
        assert!(is_at(placed.label, 0.0, -9.0) && is_at(placed.line[0], 0.0, -5.0) && is_at(placed.line[1], 0.0, -7.0), "{placed:?}");
    }

    #[test]
    fn stored_positions_that_make_no_sense_fall_back() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0)), line((0.0, 0.0), (0.0, 10.0))];
        for bad in [f64::NAN, 1e300] {
            let angle = Constraint::Angle { a: side(0), b: side(1), value: 90.0, spot: Some(AngleSpot { out: bad, along: 0.5 }) };
            assert!(angle.placed_arc(&es).is_none());
            let arc = vec![SketchEntity::Arc { a: DVec2::new(10.0, 0.0), mid: DVec2::new(0.0, 10.0), b: DVec2::new(-10.0, 0.0) }];
            let r = Constraint::Radius { a: Element::Curve { entity: 0 }, value: 10.0, spot: Some(RoundSpot { angle: 0.0, along: bad }) };
            assert!(r.placed(&arc).is_none());
            let offset = Constraint::Offset {
                pairs: vec![OffsetPair { source: side(0), copy: side(1), side: 1 }],
                value: 3.0,
                at: OffsetSpot { pair: 0, t: Some(0.5), out: Some(bad) },
            };
            assert!(offset.placed(&es).is_none());
        }
        // Collapsed: a zero-length side, an arc made straight.
        let flat = vec![line((0.0, 0.0), (0.0, 0.0)), line((0.0, 0.0), (0.0, 10.0))];
        let angle = Constraint::Angle { a: side(0), b: side(1), value: 90.0, spot: Some(AngleSpot { out: 3.0, along: 0.5 }) };
        assert!(angle.placed_arc(&flat).is_none() && angle.placed_at(&flat, DVec2::ONE).is_none());
        let straight = vec![SketchEntity::Arc { a: DVec2::new(10.0, 0.0), mid: DVec2::new(0.0, 0.0), b: DVec2::new(-10.0, 0.0) }];
        let r = Constraint::Radius { a: Element::Curve { entity: 0 }, value: 10.0, spot: Some(RoundSpot { angle: 0.0, along: 0.5 }) };
        assert!(r.placed(&straight).is_none() && r.placed_at(&straight, DVec2::ONE).is_none());
        // Usable but absurd fractions: the automatic place.
        let arc = vec![SketchEntity::Arc { a: DVec2::new(10.0, 0.0), mid: DVec2::new(0.0, 10.0), b: DVec2::new(-10.0, 0.0) }];
        for along in [1e4, -1e4] {
            let r = Constraint::Radius { a: Element::Curve { entity: 0 }, value: 10.0, spot: Some(RoundSpot { angle: 0.0, along }) };
            assert!(r.placed(&arc).is_none());
            assert!(radius_leader(DVec2::ZERO, 10.0, None, RoundSpot { angle: 0.0, along }).is_none());
            let angle = Constraint::Angle { a: side(0), b: side(1), value: 90.0, spot: Some(AngleSpot { out: 3.0, along }) };
            assert!(angle.placed_arc(&es).is_none() && angle_arc(DVec2::ZERO, 0.0, 1.0, AngleSpot { out: 3.0, along }).is_none());
        }
        let far = DVec2::new(5e6, 5e6);
        let r = Constraint::Radius { a: Element::Curve { entity: 0 }, value: 10.0, spot: None };
        assert!(r.placed_at(&arc, far).is_none());
    }
}

#[cfg(test)]
mod angle_tests {
    use super::*;

    fn seg(a: (f64, f64), b: (f64, f64)) -> (DVec2, DVec2) {
        (DVec2::new(a.0, a.1), DVec2::new(b.0, b.1))
    }

    #[test]
    fn lines_apart_are_measured_where_they_would_meet() {
        // Along x, and up at 45 degrees from the origin: they'd meet there, whichever way each was drawn.
        let s = seg((5.0, 0.0), (20.0, 0.0));
        for t in [seg((8.0, 8.0), (12.0, 12.0)), seg((12.0, 12.0), (8.0, 8.0))] {
            let (at, d1, d2) = angle_rays(s, t, None);
            assert!(at.length() < 1e-9, "{at}");
            assert!((ray_angle(d1, d2).to_degrees() - 45.0).abs() < 1e-9);
        }
        // Parallel ones never meet: read from their ends.
        let t = seg((5.0, 3.0), (20.0, 3.0));
        assert_eq!(angle_rays(s, t, None), corner_rays(s, t));
    }

    #[test]
    fn a_shared_corner_stays_the_corner() {
        let (s, t) = (seg((0.0, 0.0), (10.0, 0.0)), seg((10.0, 0.0), (10.0, 5.0)));
        assert_eq!(angle_rays(s, t, Some(90.0)), corner_rays(s, t));
    }

    /// An angle kept from the ends nearest each other, as earlier versions read it, still holds.
    #[test]
    fn a_kept_angle_keeps_its_reading() {
        let (s, t) = (seg((0.0, 0.0), (10.0, 0.0)), seg((9.0, 1.0), (30.0, 3.0)));
        let before = ray_angle(corner_rays(s, t).1, corner_rays(s, t).2).to_degrees();
        let (_, d1, d2) = angle_rays(s, t, Some(before));
        assert!(before > 170.0 && (ray_angle(d1, d2).to_degrees() - before).abs() < 1e-9, "{before}");
        let (_, d1, d2) = angle_rays(s, t, None);
        assert!(ray_angle(d1, d2).to_degrees() < 10.0);
    }
}

#[cfg(test)]
mod lock_point_tests {
    use super::*;

    fn line(a: (f64, f64), b: (f64, f64)) -> SketchEntity {
        SketchEntity::Line { a: DVec2::new(a.0, a.1), b: DVec2::new(b.0, b.1) }
    }

    fn end(entity: u32, index: u32) -> Element {
        Element::Point { entity, index }
    }

    fn side(entity: u32) -> Element {
        Element::Segment { entity, index: 0 }
    }

    fn length(a: f64) -> Constraint {
        Constraint::Distance { a: side(0), value: a, along: Along::default(), spot: None }
    }

    /// Four lines of a 10 × 6 rectangle with their corners joined and their sides level or plumb.
    fn rectangle() -> (Vec<SketchEntity>, Vec<Constraint>) {
        let es = SketchEntity::rectangle_lines(DVec2::ZERO, DVec2::new(10.0, 6.0)).to_vec();
        let mut cs: Vec<Constraint> = (0..4).map(|i| Constraint::Coincident { a: end(i, 1), b: end((i + 1) % 4, 0) }).collect();
        cs.extend((0..4).map(|i| if i % 2 == 0 { Constraint::Horizontal { a: side(i) } } else { Constraint::Vertical { a: side(i) } }));
        (es, cs)
    }

    #[test]
    fn a_locked_line_end_stays_while_the_other_end_moves() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0))];
        let cs = vec![lock_point(&es, end(0, 0)).unwrap(), length(20.0)];
        let out = solve(&es, &cs, &BTreeSet::new()).unwrap();
        assert!(point_of(&out, end(0, 0)).unwrap().length() < 1e-6);
        assert!((point_of(&out, end(0, 1)).unwrap().distance(DVec2::ZERO) - 20.0).abs() < 1e-6);
    }

    #[test]
    fn a_locked_polygon_vertex_holds_as_the_polygon_turns() {
        let es = vec![SketchEntity::Polygon { center: DVec2::new(1.0, 2.0), radius: 5.0, sides: 6, angle: 0.3, inner: false }];
        let corner = end(0, 3);
        let before = point_of(&es, corner).unwrap();
        let cs = vec![lock_point(&es, corner).unwrap(), Constraint::Radius { a: Element::Curve { entity: 0 }, value: 8.0, spot: None }];
        let out = solve(&es, &cs, &BTreeSet::new()).unwrap();
        assert!(point_of(&out, corner).unwrap().distance(before) < 1e-6);
        assert!(matches!(out[0], SketchEntity::Polygon { radius, .. } if (radius - 8.0).abs() < 1e-6));
    }

    #[test]
    fn a_locked_rectangle_center_holds_as_it_resizes() {
        let (es, mut cs) = rectangle();
        let center = Element::Center { lines: [0, 1, 2, 3] };
        let before = point_of(&es, center).unwrap();
        cs.push(lock_point(&es, center).unwrap());
        cs.push(length(14.0));
        let out = solve(&es, &cs, &BTreeSet::new()).unwrap();
        assert!(point_of(&out, center).unwrap().distance(before) < 1e-6);
        assert!((segments(&out[0])[0].0.distance(segments(&out[0])[0].1) - 14.0).abs() < 1e-6);
    }

    #[test]
    fn a_locked_corner_with_width_and_height_is_fully_defined() {
        let (es, mut cs) = rectangle();
        cs.push(lock_point(&es, end(0, 0)).unwrap());
        cs.push(length(10.0));
        cs.push(Constraint::Distance { a: side(1), value: 6.0, along: Along::default(), spot: None });
        assert_eq!(fully_defined(&es, &cs), vec![true; 4]);
    }

    #[test]
    fn a_locked_rectangle_center_with_width_and_height_is_fully_defined() {
        let (es, mut cs) = rectangle();
        let center = Element::Center { lines: [0, 1, 2, 3] };
        cs.push(lock_point(&es, center).unwrap());
        cs.push(length(10.0));
        cs.push(Constraint::Distance { a: side(1), value: 6.0, along: Along::default(), spot: None });
        assert_eq!(fully_defined(&es, &cs), vec![true; 4]);
    }

    #[test]
    fn a_polygon_with_a_locked_center_and_vertex_is_fully_defined() {
        let es = vec![SketchEntity::Polygon { center: DVec2::new(1.0, 2.0), radius: 5.0, sides: 6, angle: 0.3, inner: false }];
        let mut cs = vec![lock_point(&es, end(0, 0)).unwrap()];
        assert_eq!(fully_defined(&es, &cs), vec![false], "the center alone leaves its size and turn free");
        cs.push(lock_point(&es, end(0, 3)).unwrap());
        assert_eq!(fully_defined(&es, &cs), vec![true]);
    }

    #[test]
    fn a_locked_line_end_and_length_still_turn() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0))];
        let mut cs = vec![lock_point(&es, end(0, 0)).unwrap(), length(10.0)];
        assert_eq!(fully_defined(&es, &cs), vec![false]);
        cs.push(Constraint::Horizontal { a: side(0) });
        assert_eq!(fully_defined(&es, &cs), vec![true]);
    }

    #[test]
    fn either_end_of_a_joined_corner_reads_locked() {
        let (es, mut cs) = rectangle();
        cs.push(lock_point(&es, end(0, 1)).unwrap());
        let at = cs.len() - 1;
        assert_eq!(locked_at(&es, &cs, end(1, 0)), Some(at));
        assert_eq!(locked_at(&es, &cs, end(0, 1)), Some(at));
        assert_eq!(locked_at(&es, &cs, end(0, 0)), None);
    }

    #[test]
    fn only_points_and_centers_can_be_locked() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0))];
        assert!(lock_point(&es, side(0)).is_none());
        assert!(lock_point(&es, end(5, 0)).is_none());
        assert!(lock_point(&es, end(0, 9)).is_none());
        let lock = lock_point(&es, end(0, 1)).unwrap();
        assert_eq!(lock, Constraint::LockPoint { a: end(0, 1), at: DVec2::new(10.0, 0.0) });
        assert_eq!(lock.label(), "Lock");
    }

    #[test]
    fn a_non_finite_point_cannot_be_locked() {
        let es = vec![line((0.0, 0.0), (f64::NAN, 0.0))];
        assert!(lock_point(&es, end(0, 1)).is_none());
    }

    #[test]
    fn a_point_lock_is_saved_as_lock_point() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0))];
        let lock = lock_point(&es, end(0, 1)).unwrap();
        let json = serde_json::to_value(&lock).unwrap();
        assert_eq!(json["kind"], "lock_point");
        assert_eq!(serde_json::from_value::<Constraint>(json).unwrap(), lock);
    }

    #[test]
    fn deleting_the_curve_drops_its_point_lock() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0)), line((0.0, 5.0), (10.0, 5.0))];
        let lock = lock_point(&es, end(1, 0)).unwrap();
        // Entity 0 is deleted, so entity 1 becomes 0; a lock on the deleted one has nowhere to go.
        let after_delete = |e: u32| e.checked_sub(1);
        assert_eq!(lock.remapped(&after_delete), Some(Constraint::LockPoint { a: end(0, 0), at: DVec2::new(0.0, 5.0) }));
        let on_deleted = lock_point(&es, end(0, 0)).unwrap();
        assert!(on_deleted.remapped(&after_delete).is_none());
    }

    #[test]
    fn a_curve_with_a_locked_point_does_not_group_move() {
        let es = vec![line((0.0, 0.0), (10.0, 0.0)), line((0.0, 5.0), (10.0, 5.0))];
        let cs = vec![lock_point(&es, end(0, 0)).unwrap()];
        assert!(group_move(&es, &cs, &[0].into(), DVec2::new(1.0, 1.0)).is_none());
        assert!(group_move(&es, &cs, &[1].into(), DVec2::new(1.0, 1.0)).is_some());
    }
}
