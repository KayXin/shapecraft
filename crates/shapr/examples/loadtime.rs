// loadtime PROJECT: time of reading each bodies file, meshing, per stage.
use shapecraft_kernel::Kernel;
use std::time::Instant;
fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    let k = shapecraft_kernel_occt::OcctKernel::new();
    let t = Instant::now();
    let mut all = Vec::new();
    for e in std::fs::read_dir(dir.join("bodies")).unwrap().flatten() {
        let t = Instant::now();
        let n = e.metadata().unwrap().len() / 1_000_000;
        let s = k.read_step_roots(&e.path()).unwrap();
        eprintln!("{} {n} MB {} bodies {:.2}s", e.file_name().to_string_lossy(), s.len(), t.elapsed().as_secs_f64());
        all.extend(s);
    }
    eprintln!("read {:.1}s", t.elapsed().as_secs_f64());
    let t = Instant::now();
    let times = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..8 {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(s) = all.get(i) else { break };
                    let t = Instant::now();
                    let m = k.tessellate(s, 0.02).map(|m| m.indices.len() / 3).unwrap_or(0);
                    times.lock().unwrap().push((t.elapsed().as_secs_f64(), i, k.face_count(s).unwrap(), m));
                }
            });
        }
    });
    let mut v = times.into_inner().unwrap();
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    eprintln!("mesh {:.1}s, sum {:.1}s", t.elapsed().as_secs_f64(), v.iter().map(|x| x.0).sum::<f64>());
    for x in v.iter().take(15) {
        eprintln!("{:.1}s body {} faces {} triangles {}", x.0, x.1, x.2, x.3);
    }
}
