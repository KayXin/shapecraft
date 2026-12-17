//! Rounding or bevelling an edge of an existing round: the round comes off first, then the tool runs on the corner
//! it leaves.

use glam::DVec3;
use shapecraft_doc::Body;
use shapecraft_kernel::{EdgeCurve, KernelError, Shape};

use crate::{Result, Session};

/// The rounds bordering the picked `edges` taken off `shape`, and the picked edges found again on what is left.
/// `None` when no picked edge borders a round. A failure reads as `op`'s own ("This radius doesn't fit…").
pub(super) fn unround(s: &Session, body: &Body, edges: &[u32], op: &'static str) -> Result<Option<(Shape, Vec<u32>)>> {
    if edges.is_empty() {
        return Ok(None);
    }
    let (k, shape) = (&s.kernel, &body.shape);
    // The faces either side of each picked edge, from the body's mesh (the kernel would walk every face).
    let faces_of = |e: u32| -> Vec<u32> {
        let mut out: Vec<u32> = body
            .mesh
            .edge_ids
            .iter()
            .zip(&body.mesh.edge_faces)
            .filter(|(id, _)| **id == e)
            .flat_map(|(_, fs)| fs.iter().copied().filter(|f| *f != u32::MAX))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    };
    // Each picked edge's round: of its faces that read as rounds, the narrowest. A wall between two rounds meets both
    // smoothly and reads as a (much wider) round itself; it stays. Only a round's side edges count: picking its end
    // rounds the edge across it, as before.
    let mut blends = Vec::new();
    for e in edges {
        let curve = k.edge_curve(shape, *e)?;
        let mut round: Option<(f64, u32)> = None;
        for f in faces_of(*e) {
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
    let mut out = Vec::with_capacity(edges.len());
    for &e in edges {
        let kept: Vec<u32> = faces_of(e).into_iter().filter(|f| !blends.contains(f)).collect();
        let mut candidates = Vec::new();
        for (f, img) in (0u32..).zip(&images) {
            if kept.is_empty() || img.is_some_and(|i| kept.contains(&i)) {
                candidates.extend(k.face_edges(&healed, f)?);
            }
        }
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
