//! `isoarea FILE FACE`: area of a band on a spline surface between two whole circles, by direct summation.
use shapecraft_kernel::{DVec3, brep::*, nurbs};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let f = shapecraft_xt::parse(&std::fs::read(&a[1]).unwrap()).expect("parse");
    let b = &shapecraft_xt::bodies(&f).expect("bodies")[0].brep;
    let face = &b.faces[a[2].parse::<usize>().unwrap()];
    let Surface::BSpline(s) = &b.surfaces[face.surface] else { return };
    let (fu, fv) = (nurbs::expand(&s.u_knots, &s.u_mults), nurbs::expand(&s.v_knots, &s.v_mults));
    let at = |u: f64, v: f64| {
        let (nu, nv) = (nurbs::basis_all(&fu, s.u_degree as usize, u), nurbs::basis_all(&fv, s.v_degree as usize, v));
        let (mut p, mut w) = (DVec3::ZERO, 0.0);
        for i in 0..s.nu {
            for j in 0..s.nv {
                let k = nu[i] * nv[j] * s.weights.as_ref().map_or(1.0, |w| w[i * s.nv + j]);
                p += k * s.poles[i * s.nv + j];
                w += k;
            }
        }
        p / w
    };
    let mut us = vec![];
    for l in &face.loops {
        if let Some(Curve::Circle { center, normal, radius, .. }) = b.edges[l[0].edge].curve.map(|c| &b.curves[c]) {
            // u where the column v = 0 meets this circle
            let best = (0..20000)
                .map(|i| i as f64 / 20000.0)
                .min_by(|&x, &y| {
                    let d = |u: f64| {
                        let q = at(u, 0.0) - *center;
                        let h = q.dot(*normal);
                        h.hypot((q - h * *normal).length() - radius)
                    };
                    d(x).total_cmp(&d(y))
                })
                .unwrap();
            let q = at(best, 0.0) - *center;
            let h = q.dot(*normal);
            println!("circle r {radius} at u {best} off {}", h.hypot((q - h * *normal).length() - radius));
            us.push(best);
        }
    }
    let area = |u0: f64, u1: f64| {
        let n = 400;
        let m = 400;
        let mut t = 0.0;
        let pt = |i: usize, j: usize| at((u0 + (u1 - u0) * i as f64 / n as f64).rem_euclid(1.0), j as f64 / m as f64 % 1.0);
        for i in 0..n {
            let r0: Vec<_> = (0..=m).map(|j| pt(i, j)).collect();
            let r1: Vec<_> = (0..=m).map(|j| pt(i + 1, j)).collect();
            for j in 0..m {
                t += (r1[j + 1] - r0[j]).cross(r1[j] - r0[j + 1]).length() / 2.0;
            }
        }
        t
    };
    let (lo, hi) = (us[0].min(us[1]), us[0].max(us[1]));
    println!("between {} other way {}", area(lo, hi), area(hi, lo + 1.0));
}
