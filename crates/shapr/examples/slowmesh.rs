// slowmesh FILE.step...: display meshing time, triangles, mesh volume and area per body; `OUT=dir` writes each body alone.
use shapecraft_kernel::Kernel;
fn main() {
    let k = shapecraft_kernel_occt::OcctKernel::new();
    let only: Option<usize> = std::env::var("ONLY").ok().and_then(|v| v.parse().ok());
    for f in std::env::args().skip(1) {
        for (i, s) in k.read_step_roots(std::path::Path::new(&f)).unwrap().iter().enumerate() {
            if only.is_some_and(|o| o != i) {
                continue;
            }
            let t = std::time::Instant::now();
            let Ok(m) = k.tessellate(s, 0.02) else {
                println!("failed");
                continue;
            };
            let dt = t.elapsed().as_secs_f64();
            if dt < 0.5 && only.is_none() && std::env::var("ALL").is_err() {
                continue;
            }
            let p = m.mass_props();
            println!(
                "{} {i}: {dt:.2}s faces {} tris {} area {:.4} vol {:.2}",
                f.rsplit('/').next().unwrap(),
                k.face_count(s).unwrap(),
                m.indices.len() / 3,
                p.area,
                p.volume
            );
            if let Ok(d) = std::env::var("OUT") {
                k.write_step(std::slice::from_ref(s), &std::path::Path::new(&d).join(format!("slow{i}-{}", f.rsplit('/').next().unwrap())))
                    .unwrap();
            }
        }
    }
}
