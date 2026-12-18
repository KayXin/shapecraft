//! `edgeprobe FILE FACE`: each edge of one face: its curve, ends, and how far it runs from the face's surface.
use shapecraft_kernel::brep::*;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let f = shapecraft_xt::parse(&std::fs::read(&a[1]).unwrap()).expect("parse");
    let b = &shapecraft_xt::bodies(&f).expect("bodies")[0].brep;
    let face = &b.faces[a[2].parse::<usize>().unwrap()];
    if let Surface::BSpline(s) = &b.surfaces[face.surface] {
        println!("nu {} nv {} uk {:?}..{:?} per {}", s.nu, s.nv, s.u_knots.first(), s.u_knots.last(), s.u_periodic);
        for i in 0..s.nu {
            println!(
                " row {i} {:?} w {:?}",
                (0..s.nv).map(|j| s.poles[i * s.nv + j].to_array().map(|x| (x * 10.0).round() / 10.0)).collect::<Vec<_>>(),
                s.weights.as_ref().map(|w| w[i * s.nv + 1])
            );
        }
    }
    for (l, lp) in face.loops.iter().enumerate() {
        for fin in lp {
            let e = &b.edges[fin.edge];
            let c = e.curve.map(|c| &b.curves[c]);
            let v = |i: Option<usize>| i.map(|i| b.vertices[i].to_array().map(|x| (x * 1000.0).round() / 1000.0));
            print!(
                "loop {l} edge {} fwd {} rev {} pc {} tol {:?} {:?}->{:?} ",
                fin.edge,
                fin.forward,
                e.reversed,
                fin.pcurve.is_some(),
                e.tolerance,
                v(e.start),
                v(e.end)
            );
            match c {
                Some(Curve::Through(p)) => {
                    let d: Vec<f64> = p
                        .iter()
                        .map(|q| {
                            shapecraft_xt::blend::project(&b.surfaces, face.surface, *q)
                                .map_or(-1.0, |x| (x.0.distance(*q) * 1e4).round() / 1e4)
                        })
                        .collect();
                    println!("through {} closed {} off-surface max {:?}", p.len(), p[0].distance(p[p.len() - 1]), d);
                }
                c => println!("{}", format!("{c:?}").chars().take(200).collect::<String>()),
            }
        }
    }
}
