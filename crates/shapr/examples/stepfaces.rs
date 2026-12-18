//! `stepfaces FILE.step OUTDIR X Y Z AREA [X Y Z AREA ...]`: for each position (mm), the STEP body there with the nearest area:
//! its faces (area, center, kind) as one JSON line each in OUTDIR/ref-N.jsonl. A development tool for comparing an
//! import against another app's export of the same project.
use shapecraft_kernel::{Kernel, SubShape};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n: Vec<f64> = a[3..].iter().filter_map(|s| s.parse().ok()).collect();
    let want: Vec<(glam::DVec3, f64)> = n.chunks_exact(4).map(|c| (glam::DVec3::new(c[0], c[1], c[2]), c[3])).collect();
    let k = shapecraft_kernel_occt::OcctKernel::new();
    let shapes = k.read_step(std::path::Path::new(&a[1])).expect("read");
    eprintln!("read {} shapes", shapes.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let found = std::sync::Mutex::new(vec![None; shapes.len()]);
    std::thread::scope(|sc| {
        for _ in 0..10 {
            sc.spawn(|| {
                let k = shapecraft_kernel_occt::OcctKernel::new();
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(s) = shapes.get(i) else { break };
                    let b = k.bounds_mesh(s).or_else(|_| k.bounds(s)).ok();
                    found.lock().unwrap()[i] = b;
                }
            });
        }
    });
    let boxes = found.into_inner().unwrap();
    for (w, (want, area)) in want.iter().enumerate() {
        let near = boxes.iter().enumerate().filter_map(|(i, b)| b.as_ref().map(|b| (((b.min + b.max) * 0.5 - *want).length(), i)));
        let near = near.filter(|(d, _)| *d < 12.0).map(|(_, i)| ((k.mass_props(&shapes[i]).map_or(1e99, |m| m.area) - area).abs(), i));
        let Some((d, i)) = near.min_by(|x, y| x.0.total_cmp(&y.0)) else { continue };
        let s = &shapes[i];
        let mut out = format!("{{\"body\":{i},\"off\":{d:.3},\"faces\":{}}}\n", k.face_count(s).unwrap_or(0));
        for f in 0..k.face_count(s).unwrap_or(0) {
            let (area, c) = k.measure(s, SubShape::Face(f)).unwrap_or((-1.0, glam::DVec3::ZERO));
            let kind = k
                .face(s, f)
                .and_then(|fs| k.to_brep(&fs))
                .ok()
                .and_then(|b| b.first().and_then(|b| b.surfaces.first()).map(|x| format!("{x:?}").chars().take(240).collect::<String>()))
                .unwrap_or_default();
            out += &format!("{{\"f\":{f},\"area\":{area:.4},\"c\":[{:.4},{:.4},{:.4}],\"kind\":{kind:?}}}\n", c.x, c.y, c.z);
        }
        let _ = std::fs::write(format!("{}/ref-{w}.jsonl", a[2]), out);
        eprintln!("{w}: body {i} off {d:.2}");
    }
}
