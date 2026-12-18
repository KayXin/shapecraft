//! `steparea FILE.step...`: the total exact area and the face count of each file. A development tool.
use shapecraft_kernel::{Kernel, SubShape};
fn main() {
    let k = shapecraft_kernel_occt::OcctKernel::new();
    let mut sum = 0.0;
    for f in std::env::args().skip(1) {
        for s in k.read_step_roots(std::path::Path::new(&f)).unwrap_or_default() {
            let n = k.face_count(&s).unwrap_or(0);
            let a: f64 = (0..n).filter_map(|i| k.measure(&s, SubShape::Face(i)).ok()).map(|m| m.0).sum();
            sum += a;
            println!("{} {n} {a:.3}", f.rsplit('/').next().unwrap_or(""));
        }
    }
    println!("sum {sum:.3}");
}
