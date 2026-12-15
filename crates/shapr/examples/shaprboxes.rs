//! `shaprboxes FILE…`: for each Shapr3D project, its bodies as `name  min  max` (millimeters, from the B-rep's
//! vertices and the mesh), sorted, after a `# FILE bodies=N unreadable=M` line. A before/after check for the reader:
//! run it over the sample projects, change the reader, run it again and diff.
fn main() {
    for path in std::env::args().skip(1) {
        let read = shapecraft_shapr::ShaprFile::read(std::path::Path::new(&path)).and_then(|f| shapecraft_shapr::Project::read(&f));
        let p = match read {
            Ok(p) => p,
            Err(e) => {
                println!("# {path} ERROR {e}");
                continue;
            }
        };
        println!("# {path} bodies={} unreadable={}", p.bodies.len(), p.unreadable.len());
        let mut lines: Vec<String> = p
            .bodies
            .iter()
            .map(|b| {
                let pts = b.brep.vertices.iter().copied().chain(b.mesh.iter().flat_map(|m| m.points.iter().copied()));
                let (lo, hi) = pts.fold((glam::DVec3::splat(f64::MAX), glam::DVec3::splat(f64::MIN)), |(lo, hi), v| (lo.min(v), hi.max(v)));
                let f = |v: glam::DVec3| format!("{:.2},{:.2},{:.2}", v.x, v.y, v.z);
                let detail = if std::env::var_os("SHAPRBOXES_DETAIL").is_some() {
                    format!("  p={:?} imp={:?} in={:?}", b.partition, b.import, b.folder)
                } else {
                    String::new()
                };
                format!("{}  {}  {}{}{detail}", b.name.as_deref().unwrap_or("?"), f(lo), f(hi), if b.hidden { "  hidden" } else { "" })
            })
            .collect();
        lines.sort();
        lines.iter().for_each(|l| println!("{l}"));
    }
}
