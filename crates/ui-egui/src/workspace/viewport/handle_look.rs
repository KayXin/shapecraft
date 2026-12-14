//! How the transform handles look (Move, Scale, the patterns): soft light-grey shapes, each traced by one dark rim
//! with rounded ends and corners, and a faint shadow under them. Sizes are in points, measured on retina captures:
//! an arrow is one round stroke for its shaft and both barbs, a turning arrow a thinner one with a barb at each end
//! over a faint track, a plane tab a rounded quad.

use egui::{Color32, Painter, Pos2, Stroke, Vec2, vec2};

use crate::theme;

/// A handle at rest.
pub(super) fn idle() -> Color32 {
    theme::c(0xe5e5e9)
}

/// A handle under the pointer.
pub(super) fn hovered() -> Color32 {
    theme::c(0x6f96f8)
}

/// The handle being used (dragged, or the one typed numbers go to).
pub(super) fn active() -> Color32 {
    theme::c(0x4a69f6)
}

/// The fill for a handle: in use beats under the pointer beats at rest.
pub(super) fn tone(hover: bool, in_use: bool) -> Color32 {
    if in_use {
        active()
    } else if hover {
        hovered()
    } else {
        idle()
    }
}

/// The centre's dot (off a snap point).
pub(super) fn dot() -> Color32 {
    theme::c(0x58baf9)
}

/// The rim round every handle.
fn rim() -> Color32 {
    theme::c(0x636366)
}

const RIM: f32 = 1.1;
const SHADOW: Vec2 = vec2(0.0, 1.0);

fn shadow() -> Color32 {
    Color32::from_black_alpha(70)
}

/// Strokes polylines `w` wide with round ends and joins.
fn round_stroke(p: &Painter, paths: &[&[Pos2]], w: f32, color: Color32, shift: Vec2) {
    for path in paths {
        for s in path.windows(2) {
            p.line_segment([s[0] + shift, s[1] + shift], Stroke::new(w, color));
        }
        for q in path.iter() {
            p.circle_filled(*q + shift, w / 2.0, color);
        }
    }
}

/// Polylines drawn as one shape: shadow, then the rim round all of them, then the fill, so where they meet they
/// read as one outline.
fn glyph(p: &Painter, paths: &[&[Pos2]], w: f32, fill: Color32) {
    round_stroke(p, paths, w + 2.0 * RIM, shadow(), SHADOW);
    round_stroke(p, paths, w + 2.0 * RIM, rim(), Vec2::ZERO);
    round_stroke(p, paths, w, fill, Vec2::ZERO);
}

/// The two barbs of a chevron head at `tip`, pointing along `dir`.
fn barbs(tip: Pos2, dir: Vec2, back: f32, wing: f32) -> [Pos2; 3] {
    let perp = vec2(-dir.y, dir.x);
    [tip - dir * back + perp * wing, tip, tip - dir * back - perp * wing]
}

/// A Move arrow from `from` to its tip `to`: a shaft and a chevron head in one round stroke.
pub(super) fn arrow(p: &Painter, from: Pos2, to: Pos2, fill: Color32) {
    let dir = (to - from).normalized();
    if !dir.is_finite() {
        return;
    }
    let head = barbs(to, dir, 6.0, 6.5);
    glyph(p, &[&[from, to], &head], 3.6, fill);
}

/// A turning arrow along `pts`: a thin round stroke with a chevron at each end, over a faint track that runs on a
/// little past both ends.
pub(super) fn turning_arrow(p: &Painter, pts: &[Pos2], fill: Color32) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    let (d0, d1) = ((pts[0] - pts[1]).normalized(), (pts[n - 1] - pts[n - 2]).normalized());
    if !d0.is_finite() || !d1.is_finite() {
        return;
    }
    let reach = 6.0;
    let mut track = vec![pts[0] + d0 * reach];
    track.extend_from_slice(pts);
    track.push(pts[n - 1] + d1 * reach);
    p.add(egui::Shape::line(track, Stroke::new(3.0, Color32::from_black_alpha(55))));
    let (a, b) = (barbs(pts[0], d0, 4.2, 4.2), barbs(pts[n - 1], d1, 4.2, 4.2));
    glyph(p, &[pts, &a, &b], 1.8, fill);
}

/// The corners of `quad` rounded by up to `r`, as a closed outline.
fn rounded(quad: &[Pos2], r: f32) -> Vec<Pos2> {
    let n = quad.len();
    let mut out = Vec::with_capacity(n * 6);
    for i in 0..n {
        let (prev, c, next) = (quad[(i + n - 1) % n], quad[i], quad[(i + 1) % n]);
        let (a, b) = (prev - c, next - c);
        let k = r.min(a.length() * 0.3).min(b.length() * 0.3);
        let (s, e) = (c + a.normalized() * k, c + b.normalized() * k);
        // A quadratic from one edge to the next with the corner as its control point.
        for j in 0..=4 {
            let t = j as f32 / 4.0;
            let u = 1.0 - t;
            out.push((s.to_vec2() * (u * u) + c.to_vec2() * (2.0 * u * t) + e.to_vec2() * (t * t)).to_pos2());
        }
    }
    out
}

/// A plane tab: the quad `quad` (its four corners in order) with round corners.
pub(super) fn tab(p: &Painter, quad: &[Pos2], fill: Color32) {
    if quad.len() < 4 {
        return;
    }
    let outline = rounded(&quad[..4], 3.0);
    let shade: Vec<Pos2> = outline.iter().map(|q| *q + SHADOW).collect();
    p.add(egui::Shape::convex_polygon(shade, shadow(), Stroke::NONE));
    p.add(egui::Shape::convex_polygon(outline, fill, Stroke::new(RIM * 1.3, rim())));
}

/// A Scale hammer from `from` to its far end `to`: a round stem and a rounded head across the end.
pub(super) fn hammer(p: &Painter, from: Pos2, to: Pos2, fill: Color32) {
    let dir = (to - from).normalized();
    if !dir.is_finite() {
        return;
    }
    let perp = vec2(-dir.y, dir.x);
    // The stem starts nearer the centre than an arrow's shaft.
    let (from, neck) = (from - dir * 7.0, to - dir * 9.0);
    glyph(p, &[&[from, neck]], 4.2, fill);
    let w = 6.5;
    tab(p, &[neck + perp * w, to + perp * w, to - perp * w, neck - perp * w], fill);
}

/// The centre dot: a light disc with a small coloured dot (purple on a snap point).
pub(super) fn center(p: &Painter, c: Pos2, dot: Color32, ring: Option<Color32>) {
    p.circle_filled(c + SHADOW, 6.6, shadow());
    p.circle_filled(c, 5.6, idle());
    p.circle_stroke(c, 5.6, Stroke::new(if ring.is_some() { 2.0 } else { RIM }, ring.unwrap_or_else(rim)));
    p.circle_filled(c, 1.8, dot);
}
