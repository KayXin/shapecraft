//! Rounding or bevelling several edges, or an edge of an existing round: the round comes off first, then the tool
//! runs on the corner it leaves; edges the kernel can't do in one go are done one after the other.

use glam::DVec3;
use shapecraft_doc::Body;
use shapecraft_kernel::{EdgeCurve, KernelError, Shape};

use crate::{Result, Session};

/// Runs a fillet or chamfer (`run`, on a shape and its edges) on the picked `edges` of `body`, replacing the rounds
/// that border them: one round at a time (it comes off, then `run` on the corner it leaves), then `run` once on the
/// sharp edges. Rounds replaced together in one pass come out broken more often than one by one. Edges that won't
/// go in one `run` go one at a time (`together_or_apart`). A failure reads as `op`'s own ("This radius doesn't fit…").
pub(super) fn rework(
    s: &Session,
    body: &Body,
    edges: &[u32],
    op: &'static str,
    replace: bool,
    run: &dyn Fn(&Shape, &[u32]) -> Result<Shape>,
) -> Result<Shape> {
    // Replacing a round is a ShapeCraft Extra (`replace_rounds`), off by default since a round's side edge is normally refused.
    if !replace {
        return together_or_apart(s, &body.shape, edges, run);
    }
    let k = &s.kernel;
    // The faces either side of each picked edge, from the body's mesh (the kernel would walk every face).
    let mesh_faces = |e: u32| -> Vec<u32> {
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
    // Each round with the picked edges along it; the rest are sharp.
    let mut rounds: Vec<(u32, Vec<u32>)> = Vec::new();
    let mut sharp = Vec::new();
    for &e in edges {
        match round_of(s, &body.shape, e, &mesh_faces(e))? {
            Some(f) => match rounds.iter_mut().find(|(r, _)| *r == f) {
                Some((_, list)) => list.push(e),
                None => rounds.push((f, vec![e])),
            },
            None => sharp.push(e),
        }
    }
    if rounds.is_empty() {
        return together_or_apart(s, &body.shape, edges, run);
    }
    let failed = |_| KernelError::Operation { op, message: format!("{op} failed: the old round couldn't be taken off") };
    // Where each picked edge lies, to find it again once the shape around it has changed.
    let mut middles = Vec::with_capacity(edges.len());
    for &e in edges {
        middles.push((e, middle(k.edge_curve(&body.shape, e)?)));
    }
    let middles_of =
        |list: &[u32]| -> Vec<DVec3> { list.iter().filter_map(|e| middles.iter().find(|(x, _)| x == e).map(|(_, p)| *p)).collect() };
    let mut shape = body.shape.clone();
    for (i, (round, picked)) in rounds.iter().enumerate() {
        // The first pass works on the body as it is; later ones find the round's edges again on what the earlier made.
        let (round, faces) = if i == 0 {
            (*round, picked.iter().map(|e| (*e, mesh_faces(*e))).collect::<Vec<_>>())
        } else {
            let found = find_edges(s, &shape, &middles_of(picked), op)?;
            let all = edge_faces(s, &shape)?;
            let faces: Vec<(u32, Vec<u32>)> = found.iter().map(|e| (*e, all.get(*e as usize).cloned().unwrap_or_default())).collect();
            let mut round = None;
            for (e, fs) in &faces {
                if round.is_none() {
                    round = round_of(s, &shape, *e, fs)?;
                }
            }
            (round.ok_or_else(|| failed(KernelError::InvalidInput(String::new())))?, faces)
        };
        let healed = k.remove_faces(&shape, &[round]).map_err(failed)?;
        let images = k.match_faces(&shape, &healed).map_err(failed)?;
        let mut corners = Vec::with_capacity(faces.len());
        for (e, fs) in &faces {
            let kept: Vec<u32> = fs.iter().copied().filter(|f| *f != round).collect();
            let mut candidates = Vec::new();
            for (f, img) in (0u32..).zip(&images) {
                if kept.is_empty() || img.is_some_and(|i| kept.contains(&i)) {
                    candidates.extend(k.face_edges(&healed, f)?);
                }
            }
            // ponytail: nearest middle next to the kept face; ambiguous only where a round is wider than half its edge.
            let at = middle(k.edge_curve(&shape, *e)?);
            corners.push(nearest(s, &healed, candidates, at)?.ok_or_else(|| failed(KernelError::InvalidInput(String::new())))?);
        }
        corners.sort_unstable();
        corners.dedup();
        shape = together_or_apart(s, &healed, &corners, run)?;
    }
    if !sharp.is_empty() {
        let found = find_edges(s, &shape, &middles_of(&sharp), op)?;
        shape = together_or_apart(s, &shape, &found, run)?;
    }
    Ok(shape)
}

/// `run` on all of `edges` at once; when that fails on several, on one edge at a time, each on what the last made, as
/// done by hand. The kernel can't always round several edges in one go where each works alone (the corners either side
/// of a narrow tab). An edge an earlier one took along (its tangent run) is left to it. Any failure on the way gives
/// the first one's error.
fn together_or_apart(s: &Session, shape: &Shape, edges: &[u32], run: &dyn Fn(&Shape, &[u32]) -> Result<Shape>) -> Result<Shape> {
    let first = match run(shape, edges) {
        Ok(done) => return Ok(done),
        Err(e) if edges.len() < 2 => return Err(e),
        Err(e) => e,
    };
    // Where each edge lies, and how far its middle may move as the rounds before it trim its ends.
    let mut spots = Vec::with_capacity(edges.len());
    for &e in edges {
        let curve = s.kernel.edge_curve(shape, e)?;
        spots.push((reach(&curve), middle(curve)));
    }
    let mut out = shape.clone();
    for (i, (reach, at)) in spots.into_iter().enumerate() {
        let edge = if i == 0 {
            edges[0]
        } else {
            match nearest(s, &out, 0..s.kernel.edge_count(&out)?, at)? {
                Some(e) if middle(s.kernel.edge_curve(&out, e)?).distance(at) <= reach => e,
                _ => continue,
            }
        };
        match run(&out, &[edge]) {
            Ok(done) => out = done,
            Err(_) => return Err(first),
        }
    }
    Ok(out)
}

/// How far an edge's middle may move and still be that edge: a quarter of its length (a full circle's, its radius).
fn reach(c: &EdgeCurve) -> f64 {
    match c {
        EdgeCurve::Line { a, b } => a.distance(*b) / 4.0,
        EdgeCurve::Arc { a, mid, b } => (a.distance(*mid) + mid.distance(*b)) / 4.0,
        EdgeCurve::Circle { radius, .. } => *radius,
        EdgeCurve::Other { points } => points.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>() / 4.0,
    }
}

/// The round a picked edge runs along: of its faces that read as rounds, the narrowest. A wall between two rounds meets
/// both smoothly and reads as a (much wider) round itself; it stays. Only a round's side edges count: picking its end
/// rounds the edge across it, as before.
fn round_of(s: &Session, shape: &Shape, edge: u32, faces: &[u32]) -> Result<Option<u32>> {
    let curve = s.kernel.edge_curve(shape, edge)?;
    let mut round: Option<(f64, u32)> = None;
    for &f in faces {
        if let Some((r, _)) = s.kernel.blend_of(shape, f)?
            && is_side(&curve, r)
            && round.is_none_or(|(best, _)| r < best)
        {
            round = Some((r, f));
        }
    }
    Ok(round.map(|(_, f)| f))
}

/// The edges of `shape` nearest where `middles` were: an earlier pass leaves them where they were, or (an edge running
/// into a corner it re-rounded) a little longer or shorter.
// ponytail: nearest middle over every edge; a picked edge that an earlier pass swallowed matches a neighbour.
fn find_edges(s: &Session, shape: &Shape, middles: &[DVec3], op: &'static str) -> Result<Vec<u32>> {
    let count = s.kernel.edge_count(shape)?;
    let mut out = Vec::with_capacity(middles.len());
    for p in middles {
        let found = nearest(s, shape, 0..count, *p)?;
        out.push(found.ok_or_else(|| KernelError::Operation { op, message: format!("{op} failed: a picked edge is gone") })?);
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// The edge of `shape` among `candidates` whose middle is nearest `p`.
fn nearest(s: &Session, shape: &Shape, candidates: impl IntoIterator<Item = u32>, p: DVec3) -> Result<Option<u32>> {
    let mut best: Option<(f64, u32)> = None;
    for c in candidates {
        let d = middle(s.kernel.edge_curve(shape, c)?).distance(p);
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, c));
        }
    }
    Ok(best.map(|(_, c)| c))
}

/// For each edge of `shape`, the faces it bounds (for a shape an earlier pass made, which has no mesh yet).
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
