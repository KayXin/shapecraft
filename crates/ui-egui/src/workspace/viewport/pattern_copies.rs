//! A running pattern of bodies (Pattern - Linear or Pattern - Circular) in the view: where its copies go, the
//! bodies they reach, and the see-through copies of a Subtract or Intersect.

use glam::{DAffine3, DVec3};
use shapecraft_doc::ItemId;
use shapecraft_render::{Overlay, Rgba};

use crate::workspace::Workspace;
use crate::workspace::tools::Tool;

/// The most triangles the see-through copies of a running pattern are drawn with; past it each copy is its box.
const COPY_TRIS: usize = 200_000;
/// A box's sides and edges by corner (bit 0: x, bit 1: y, bit 2: z; set = the high end).
const BOX_SIDES: [[usize; 4]; 6] = [[0, 2, 6, 4], [1, 3, 7, 5], [0, 1, 5, 4], [2, 3, 7, 6], [0, 1, 3, 2], [4, 5, 7, 6]];
const BOX_EDGES: [[usize; 2]; 12] = [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]];

fn boxed(b: &shapecraft_doc::Body) -> Option<(DVec3, DVec3)> {
    b.mesh.bounds().map(|(lo, hi)| (DVec3::from(lo.map(f64::from)), DVec3::from(hi.map(f64::from))))
}

impl Workspace {
    /// The bodies a running pattern repeats and its Result; `None` for a pattern of curves or faces, or no pattern.
    pub(in crate::workspace) fn running_pattern(&self) -> Option<(&[ItemId], &'static str)> {
        match &self.tool {
            Tool::Pattern(t) if !t.items.is_empty() => Some((&t.items, t.result)),
            Tool::CircularPattern(t) if !t.items.is_empty() => Some((&t.items, t.result)),
            _ => None,
        }
    }

    /// Where each copy of the running pattern puts a body whose box is centred on `center`, as the commands place
    /// them: along the arrow at the gap between neighbours, or round the axis (turned, or Uniform: only moved).
    pub(in crate::workspace) fn copy_places(&self, center: DVec3) -> Vec<DAffine3> {
        match &self.tool {
            Tool::Pattern(t) => {
                // The grid, X fastest; a direction that makes no copies counts once.
                let n = t.dirs.map(|d| if d.makes_copies() { d.count } else { 1 });
                let step = [0, 1, 2].map(|k| t.frame.axes[k] * t.dirs[k].gap());
                let cell = |a: u32, b: u32, c: u32| step[0] * f64::from(a) + step[1] * f64::from(b) + step[2] * f64::from(c);
                let cells = (0..n[2]).flat_map(|c| (0..n[1]).flat_map(move |b| (0..n[0]).map(move |a| (a, b, c))));
                cells.skip(1).map(|(a, b, c)| DAffine3::from_translation(cell(a, b, c))).collect()
            }
            Tool::CircularPattern(t) => Self::circular_turns(t)
                .into_iter()
                .map(|q| {
                    if t.uniform {
                        DAffine3::from_translation(t.pivot + q * (center - t.pivot) - center)
                    } else {
                        DAffine3::from_translation(t.pivot) * DAffine3::from_quat(q) * DAffine3::from_translation(-t.pivot)
                    }
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The other visible bodies a copy of the running pattern would reach, going by their boxes.
    pub(in crate::workspace) fn pattern_reached(&self) -> Vec<ItemId> {
        let Some((items, _)) = self.running_pattern() else { return Vec::new() };
        let bodies = &self.session.doc.bodies;
        let mut copies = Vec::new();
        for (lo, hi) in bodies.iter().filter(|b| items.contains(&b.id)).filter_map(boxed) {
            for m in self.copy_places((lo + hi) / 2.0) {
                let corners =
                    (0..8).map(|k| m.transform_point3(DVec3::select(glam::BVec3::new(k & 1 != 0, k & 2 != 0, k & 4 != 0), hi, lo)));
                copies.push(corners.fold((DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)), |(a, b), c| (a.min(c), b.max(c))));
            }
        }
        bodies
            .iter()
            .filter(|b| b.visible && !items.contains(&b.id))
            .filter(|b| boxed(b).is_some_and(|(lo, hi)| copies.iter().any(|(a, b)| lo.cmple(*b).all() && a.cmple(hi).all())))
            .map(|b| b.id)
            .collect()
    }

    /// A running pattern of bodies, pulled, set to Subtract or Intersect: its Result, and the colour its copies are
    /// drawn see-through in over the result (red for what is taken away).
    pub(in crate::workspace) fn pattern_tinted(&self) -> Option<(&'static str, Rgba)> {
        let (_, result) = self.running_pattern()?;
        let color = match result {
            "subtract" => Rgba::hex(0xd92027),
            "intersect" => Rgba::hex(0xc9a989),
            _ => return None,
        };
        let pulled = match &self.tool {
            Tool::Pattern(t) => t.step.is_none() && t.pulled(),
            Tool::CircularPattern(t) => t.step.is_none() && t.turn.is_some() && t.total_angle(t.angle).abs() > 1e-6,
            _ => false,
        };
        pulled.then_some((result, color))
    }

    pub(super) fn pattern_copy_overlays(&self, out: &mut Vec<Overlay>) {
        let Some((_, color)) = self.pattern_tinted() else { return };
        let Some((items, _)) = self.running_pattern() else { return };
        let to = |p: &[f32; 3]| DVec3::from(p.map(f64::from));
        let patterned = || self.session.doc.bodies.iter().filter(|b| items.contains(&b.id));
        let copies = self.copy_places(DVec3::ZERO).len();
        // ponytail: past the budget every copy is drawn as its box, since the copies are built again each frame;
        // keep the built copies per tool state if heavy bodies need their real shape here.
        let boxes = patterned().map(|b| b.mesh.indices.len() / 3).sum::<usize>().saturating_mul(copies) > COPY_TRIS;
        for b in patterned() {
            let Some((lo, hi)) = boxed(b) else { continue };
            let (tris, lines): (Vec<[DVec3; 3]>, Vec<[DVec3; 2]>) = if boxes {
                let c = |k: usize| DVec3::select(glam::BVec3::new(k & 1 != 0, k & 2 != 0, k & 4 != 0), hi, lo);
                (
                    BOX_SIDES.iter().flat_map(|[i, j, k, l]| [[c(*i), c(*j), c(*k)], [c(*i), c(*k), c(*l)]]).collect(),
                    BOX_EDGES.iter().map(|[i, j]| [c(*i), c(*j)]).collect(),
                )
            } else {
                let corner = |i: &u32| b.mesh.positions.get(*i as usize).map(to);
                (
                    b.mesh.indices.as_chunks::<3>().0.iter().filter_map(|[i, j, k]| Some([corner(i)?, corner(j)?, corner(k)?])).collect(),
                    b.mesh.edges.iter().flat_map(|line| line.windows(2).map(|w| [to(&w[0]), to(&w[1])])).collect(),
                )
            };
            for m in self.copy_places((lo + hi) / 2.0) {
                let put = |p: DVec3| m.transform_point3(p);
                out.push(Overlay::Fill { tris: tris.iter().map(|tri| tri.map(put)).collect(), color: color.with_alpha(40) });
                out.extend(lines.iter().map(|[a, b]| Overlay::Line { a: put(*a), b: put(*b), color: color.with_alpha(150), width: 1.0 }));
            }
        }
    }
}
