//! Tools ▸ Primitives: Box, Sphere, Cone and Cylinder made at a point without a sketch. The point's
//! direction (a face's outward normal, else world Z) is the shape's up; height may be negative (it then goes the other
//! way from the base). Result: a new body by default, or united with, cut from or intersected with bodies.

use glam::{DMat3, DQuat, DVec3};
use serde_json::{Value, json};
use shapecraft_kernel::{Axis, BoolOp, PlanarCurve, PlaneFrame, Shape};

use super::add_body;
use super::extrude::{boolean_targets, combine, result_param};
use crate::{EngineError, Params, Result, Session};

/// Sizes are capped (mm): a typed 1e12 shouldn't reach the kernel.
const MAX_SIZE: f64 = 1e6;

fn size(p: &Params, key: &str, default: f64, zero_ok: bool, signed: bool) -> Result<f64> {
    let v = p.f64_or(key, default)?;
    let ok = v.is_finite()
        && v.abs() <= MAX_SIZE
        && if signed {
            v.abs() > 1e-9
        } else if zero_ok {
            v >= 0.0
        } else {
            v > 1e-9
        };
    if !ok {
        let need = if signed {
            "can't be zero"
        } else if zero_ok {
            "must be zero or more"
        } else {
            "must be more than zero"
        };
        return Err(EngineError::BadParams(format!("{key} {need}")));
    }
    Ok(v)
}

/// The frame the primitive is built in: `at`, its up (`normal`) and its length direction (`x`).
fn frame(p: &Params) -> Result<(DVec3, DVec3, DVec3)> {
    let at = if p.has("at") { p.vec3("at")? } else { DVec3::ZERO };
    let n = if p.has("normal") { p.vec3("normal")?.normalize_or_zero() } else { DVec3::Z };
    if !at.is_finite() || at.abs().max_element() > 1e9 || n == DVec3::ZERO {
        return Err(EngineError::BadParams("at and normal must be finite, normal not zero".into()));
    }
    let hint = if p.has("x") {
        p.vec3("x")?
    } else if n.x.abs() < 0.9 {
        DVec3::X
    } else {
        DVec3::Y
    };
    let mut u = (hint - n * hint.dot(n)).normalize_or_zero();
    if u == DVec3::ZERO {
        u = n.any_orthonormal_vector();
    }
    Ok((at, n, u))
}

/// Turns a shape built around the origin on world axes into the frame (X → u, Z → n), then moves it to `at`.
fn place(s: &Session, shape: Shape, at: DVec3, n: DVec3, u: DVec3) -> Result<Shape> {
    let v = n.cross(u);
    let q = DQuat::from_mat3(&DMat3::from_cols(u, v, n));
    let (axis, angle) = q.to_axis_angle();
    let turned = if angle.abs() > 1e-12 && axis.length_squared() > 0.5 {
        s.kernel.rotate(&shape, Axis::new(DVec3::ZERO, axis), angle)?
    } else {
        shape
    };
    Ok(s.kernel.translate(&turned, at)?)
}

pub(super) fn primitive(s: &mut Session, p: &Params) -> Result<Value> {
    let kind = p.str("kind")?;
    let (at, n, u) = frame(p)?;
    let shape = match kind {
        "box" => {
            let (l, w, h) =
                (size(p, "length", 10.0, false, false)?, size(p, "width", 10.0, false, false)?, size(p, "height", 10.0, false, true)?);
            let b = s.kernel.make_box(DVec3::new(-l / 2.0, -w / 2.0, h.min(0.0)), DVec3::new(l, w, h.abs()))?;
            place(s, b, at, n, u)?
        }
        "sphere" => {
            let d = size(p, "diameter", 10.0, false, false)?;
            // A half disc (its flat side on the axis) turned once round.
            let r = d / 2.0;
            let frame = PlaneFrame { origin: at, x: u, y: n };
            let half =
                [PlanarCurve::Line { a: at - n * r, b: at + n * r }, PlanarCurve::Arc { a: at + n * r, mid: at + u * r, b: at - n * r }];
            let face = s
                .kernel
                .planar_regions(frame, &half)?
                .into_iter()
                .next()
                .ok_or_else(|| EngineError::NotAvailable("the sphere couldn't be made".into()))?;
            s.kernel.revolve(&face, Axis::new(at, n), std::f64::consts::TAU)?
        }
        "cylinder" | "cone" => {
            let d = size(p, if kind == "cone" { "base_diameter" } else { "diameter" }, 10.0, false, false)?;
            let top = if kind == "cone" { size(p, "top_diameter", 0.0, true, false)? } else { d };
            let h = size(p, "height", 10.0, false, true)?;
            let (r0, r1) = (d / 2.0, top / 2.0);
            let up = n * h;
            let mut pts = vec![at, at + u * r0, at + up + u * r1, at + up];
            if r1 < 1e-9 {
                pts.remove(2);
            }
            s.kernel.revolve_polygon(&pts, Axis::new(at, n), std::f64::consts::TAU)?
        }
        other => return Err(EngineError::BadParams(format!("kind is box, sphere, cone or cylinder, not {other:?}"))),
    };
    // The default is a new body even where it overlaps others.
    let op = result_param(p)?.flatten();
    let id = match op {
        None => add_body(s, shape)?,
        Some(op) => {
            let targets = if p.has("from") { p.ids("from")? } else { boolean_targets(s, &shape, op, &[])? };
            if targets.is_empty() {
                return Err(EngineError::NotAvailable("the primitive doesn't touch a body".into()));
            }
            combine(s, op, &targets, &shape)?
        }
    };
    // Nothing is left picked: the new body shows plain grey while its sizes change.
    s.selection.clear();
    Ok(
        json!({ "body": id.0, "result": match op { None => "new", Some(BoolOp::Union) => "union", Some(BoolOp::Subtract) => "subtract", Some(_) => "intersect" } }),
    )
}
