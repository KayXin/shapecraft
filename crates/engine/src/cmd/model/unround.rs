//! Rounding or bevelling an edge of an existing round: the round comes off first, then the tool runs on the corner
//! it leaves.

use glam::DVec3;
use shapecraft_kernel::{EdgeCurve, KernelError, Shape};

use crate::{Result, Session};

/// The rounds bordering the picked `edges` taken off `shape`, and the picked edges found again on what is left.
/// `None` when no picked edge borders a round. A failure reads as `op`'s own ("This radius doesn't fit…").
pub(super) fn unround(s: &Session, shape: &Shape, edges: &[u32], op: &'static str) -> Result<Option<(Shape, Vec<u32>)>> {
    if edges.is_empty() {
        return Ok(None);
    }
    let k = &s.kernel;
    let faces_of = edge_faces(s, shape)?;
    // Each picked edge's round: of its faces that read as rounds, the narrowest. A wall between two rounds meets both
    // smoothly and reads as a (much wider) round itself; it stays. Only a round's side edges count: picking its end
    // rounds the edge across it, as before.
    let mut blends = Vec::new();
    for e in edges {
        let curve = k.edge_curve(shape, *e)?;
        let mut round: Option<(f64, u32)> = None;
        for &f in faces_of.get(*e as usize).into_iter().flatten() {
            if let Some((r, _)) = k.blend_of(shape, f)?
                && is_side(&curve, r)
                && round.is_none_or(|(best, _)| r < best)
            {
                round = Some((r, f));
            }
        }
        if let Some((_, f)) = round
            && !blends.contains(&f)
        {
            blends.push(f);
        }
    }
    if blends.is_empty() {
        return Ok(None);
    }
    let failed = |_| KernelError::Operation { op, message: format!("{op} failed: the old round couldn't be taken off") };
    let healed = k.remove_faces(shape, &blends).map_err(failed)?;
    let images = k.match_faces(shape, &healed).map_err(failed)?;
    let healed_edges: Vec<Vec<u32>> = (0..images.len() as u32).map(|f| k.face_edges(&healed, f)).collect::<std::result::Result<_, _>>()?;
    let mut out = Vec::with_capacity(edges.len());
    for &e in edges {
        let kept: Vec<u32> = faces_of.get(e as usize).into_iter().flatten().copied().filter(|f| !blends.contains(f)).collect();
        let candidates = images
            .iter()
            .zip(&healed_edges)
            .filter(|(img, _)| kept.is_empty() || img.is_some_and(|i| kept.contains(&i)))
            .flat_map(|(_, es)| es.iter().copied());
        let at = middle(k.edge_curve(shape, e)?);
        // ponytail: nearest middle next to the kept face; ambiguous only where a round is wider than half its edge.
        let mut best: Option<(f64, u32)> = None;
        for c in candidates {
            let d = middle(k.edge_curve(&healed, c)?).distance(at);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, c));
            }
        }
        let (_, found) = best.ok_or_else(|| failed(KernelError::InvalidInput(String::new())))?;
        out.push(found);
    }
    out.sort_unstable();
    out.dedup();
    Ok(Some((healed, out)))
}

/// For each edge of `shape`, the faces it bounds.
fn edge_faces(s: &Session, shape: &Shape) -> Result<Vec<Vec<u32>>> {
    let mut by_edge = vec![Vec::new(); s.kernel.edge_count(shape)? as usize];
    for f in 0..s.kernel.face_count(shape)? {
        for e in s.kernel.face_edges(shape, f)? {
            if let Some(list) = by_edge.get_mut(e as usize).filter(|l: &&mut Vec<u32>| !l.contains(&f)) {
                list.push(f);
            }
        }
    }
    Ok(by_edge)
}

/// Whether an edge of a round of radius `r` runs along it (a side) rather than across it (an end): an end is the
/// round's cross-section, a circle of its own radius.
// ponytail: a free-form edge counts as neither (the tool runs as before); a torus round swept at its own radius
// would read its sides as ends.
fn is_side(curve: &EdgeCurve, r: f64) -> bool {
    let not_r = |x: f64| (x - r).abs() > 1e-6 * (1.0 + r);
    match curve {
        EdgeCurve::Line { .. } => true,
        EdgeCurve::Circle { radius, .. } => not_r(*radius),
        EdgeCurve::Arc { a, mid, b } => {
            // The radius of the circle through three points: |ab| |bc| |ca| / (4 area).
            let (ab, bc, ca) = (*mid - *a, *b - *mid, *a - *b);
            let twice_area = ab.cross(bc).length();
            twice_area > 1e-12 && not_r(ab.length() * bc.length() * ca.length() / (2.0 * twice_area))
        }
        EdgeCurve::Other { .. } => false,
    }
}

/// A point in the middle of an edge (a full circle's centre).
fn middle(c: EdgeCurve) -> DVec3 {
    match c {
        EdgeCurve::Line { a, b } => (a + b) / 2.0,
        EdgeCurve::Arc { mid, .. } => mid,
        EdgeCurve::Circle { center, .. } => center,
        EdgeCurve::Other { points } => points.get(points.len() / 2).copied().unwrap_or(DVec3::ZERO),
    }
}
