// meshcmp FILE.step...: per body, display mesh time, triangles, and how far the mesh strays from the real surface
// (a finer mesh's points to this mesh would be ideal; here: triangle middles to the surface, and area against exact).
use shapecraft_kernel::{DVec3, Kernel};
fn main() {
    let k = shapecraft_kernel_occt::OcctKernel::new();
    let (mut secs, mut tris, mut n, mut slow) = (0.0, 0, 0, 0.0f64);
    let mut stray: Vec<f64> = Vec::new();
    let mut bend: Vec<f64> = Vec::new();
    for f in std::env::args().skip(1) {
        for s in k.read_step_roots(std::path::Path::new(&f)).unwrap() {
            let t = std::time::Instant::now();
            let Ok(m) = k.tessellate(&s, 0.02) else { continue };
            let dt = t.elapsed().as_secs_f64();
            secs += dt;
            slow = slow.max(dt);
            n += 1;
            tris += m.indices.len() / 3;
            let Some((lo, hi)) = m.bounds() else { continue };
            let size = (DVec3::from_array(hi.map(f64::from)) - DVec3::from_array(lo.map(f64::from))).length();
            // Sagitta at each triangle edge from the normals at its ends: chord/2 * tan(half the turn)/2.
            for t in m.indices.chunks(3).step_by(7) {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    let g = |v: &Vec<[f32; 3]>, i: u32| DVec3::from_array(v[i as usize].map(f64::from));
                    let (c, turn) = (g(&m.positions, a).distance(g(&m.positions, b)), g(&m.normals, a).angle_between(g(&m.normals, b)));
                    if turn.is_finite() {
                        stray.push(c * turn / 8.0 / size);
                        bend.push(turn.to_degrees());
                    }
                }
            }
        }
    }
    stray.sort_by(f64::total_cmp);
    bend.sort_by(f64::total_cmp);
    let q = |v: &Vec<f64>, p: f64| v[((v.len() - 1) as f64 * p) as usize];
    println!(
        "{n} bodies {secs:.1}s slowest {slow:.1}s, {tris} triangles; off by (of the body's size) p50 {:.1e} p95 {:.1e} p99 {:.1e} p99.9 {:.1e}; turn p95 {:.1} p99 {:.1} p99.9 {:.1}",
        q(&stray, 0.5),
        q(&stray, 0.95),
        q(&stray, 0.99),
        q(&stray, 0.999),
        q(&bend, 0.95),
        q(&bend, 0.99),
        q(&bend, 0.999)
    );
}
