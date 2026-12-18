fn main() {
    let p = shapecraft_shapr::Project::open(std::path::Path::new(&std::env::args().nth(1).unwrap())).unwrap();
    let painted = p.bodies.iter().filter(|b| b.brep.faces.iter().any(|f| f.color.is_some())).count();
    println!(
        "bodies {} with painted faces {painted}, painted faces {}",
        p.bodies.len(),
        p.bodies.iter().flat_map(|b| &b.brep.faces).filter(|f| f.color.is_some()).count()
    );
    for b in p.bodies.iter().filter(|b| b.folder.first().is_some_and(|f| f == "Studio") && b.folder.len() < 3) {
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for v in &b.brep.vertices {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
        let d: Vec<i64> = (0..3).map(|k| (hi[k] - lo[k]) as i64).collect();
        if d.iter().filter(|x| **x > 2500).count() >= 2 {
            println!(
                "BIG {:?} part {:?} import {:?} {d:?} faces {} painted {} colour {:?} {:?}",
                b.name,
                b.partition,
                b.import,
                b.brep.faces.len(),
                b.brep.faces.iter().filter(|f| f.color.is_some()).count(),
                b.color,
                b.folder
            );
        }
    }
}
