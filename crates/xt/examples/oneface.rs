//! `oneface FILE I[,J..]`: builds only these faces of the first body, as a sheet, and prints what comes out.
use shapecraft_kernel::{Kernel, SubShape, brep::BodyKind};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let f = shapecraft_xt::parse(&std::fs::read(&a[1]).unwrap()).expect("parse");
    let mut b = shapecraft_xt::bodies(&f).expect("bodies")[0].brep.clone();
    let keep: Vec<usize> = a[2].split(',').filter_map(|s| s.parse().ok()).collect();
    b.faces = keep.iter().map(|&i| b.faces[i].clone()).collect();
    b.shells = vec![(0..b.faces.len()).collect()];
    b.kind = BodyKind::Sheet;
    for fc in &b.faces {
        for l in &fc.loops {
            for fin in l {
                let e = &b.edges[fin.edge];
                println!(
                    "edge {} fwd {} {:?} {:?}",
                    fin.edge,
                    fin.forward,
                    e,
                    e.curve.map(|c| format!("{:?}", b.curves[c]).chars().take(500).collect::<String>())
                );
            }
        }
        println!("surface {}", format!("{:?}", b.surfaces[fc.surface]).chars().take(500).collect::<String>());
        if let shapecraft_kernel::brep::Surface::Offset { basis, .. } = &b.surfaces[fc.surface] {
            println!("  basis {}", format!("{:?}", b.surfaces[*basis]).chars().take(1500).collect::<String>());
        }
    }
    let k = shapecraft_kernel_occt::OcctKernel::new();
    let s = k.from_brep(&b).expect("build");
    for j in 0..k.face_count(&s).unwrap_or(0) {
        println!("occt {j} {:?}", k.measure(&s, SubShape::Face(j)));
        if let Ok(m) = k.tessellate(&s, 0.05) {
            let at = |i: u32| shapecraft_kernel::DVec3::from_array(m.positions[i as usize].map(|x| x as f64));
            let a: f64 = m
                .indices
                .chunks_exact(3)
                .zip(&m.triangle_faces)
                .filter(|(_, f)| **f == j)
                .map(|(t, _)| (at(t[1]) - at(t[0])).cross(at(t[2]) - at(t[0])).length() / 2.0)
                .sum();
            println!("  drawn {a}");
            if let Ok(out) = std::env::var("TRIS") {
                let t: Vec<String> = m
                    .indices
                    .chunks_exact(3)
                    .zip(&m.triangle_faces)
                    .filter(|(_, f)| **f == j)
                    .map(|(t, _)| format!("{:?}", [at(t[0]).to_array(), at(t[1]).to_array(), at(t[2]).to_array()]))
                    .collect();
                std::fs::write(format!("{out}-{j}.json"), format!("[{}]", t.join(","))).unwrap();
            }
        }
    }
}
