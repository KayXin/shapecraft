//! `shaprmeasure FILE.shapr [--tess] [--only I,J]`: every body of a Shapr3D project as one JSON line (name, hidden, mesh, partition,
//! import, faces, volume, area, bounds from OCCT), built on all cores. For comparing the reader with another app's
//! STEP export of the same project without a full import.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use shapecraft_kernel::Kernel;

fn main() {
    let Some(path) = std::env::args().nth(1) else { return eprintln!("usage: shaprmeasure FILE") };
    let t0 = Instant::now();
    let p = match shapecraft_shapr::Project::open(std::path::Path::new(&path)) {
        Ok(p) => p,
        Err(e) => return eprintln!("{e}"),
    };
    eprintln!("read {} bodies, {} unreadable in {:.1}s", p.bodies.len(), p.unreadable.len(), t0.elapsed().as_secs_f64());
    for u in &p.unreadable {
        eprintln!("unreadable {u}");
    }
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let lines = std::sync::Mutex::new(());
    let tess = std::env::args().any(|a| a == "--tess");
    // `--only 3,17`: just these body indices.
    let args: Vec<String> = std::env::args().collect();
    let only: Vec<usize> = args
        .iter()
        .position(|a| a == "--only")
        .and_then(|i| args.get(i + 1))
        .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
        .unwrap_or_default();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let k = shapecraft_kernel_occt::OcctKernel::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(b) = p.bodies.get(i) else { break };
                    if std::env::var("EVERY").ok().and_then(|e| e.parse::<usize>().ok()).is_some_and(|e| i % e != 0) {
                        continue;
                    }
                    if !only.is_empty() && !only.contains(&i) {
                        continue;
                    }
                    let t = Instant::now();
                    eprintln!("start {i} {:?} faces {}", b.name, b.brep.faces.len());
                    let mut j = serde_json::json!({
                        "i": i, "name": b.name, "hidden": b.hidden, "partition": b.partition, "import": b.import,
                        "step": b.step, "folder": b.folder, "faces": b.brep.faces.len(), "mesh": b.mesh.is_some(),
                    });
                    if std::env::var_os("SHAPRMEASURE_DETAIL").is_some() {
                        let kinds: Vec<String> = b
                            .brep
                            .surfaces
                            .iter()
                            .map(|x| match x {
                                shapecraft_kernel::brep::Surface::BSpline(n) => format!(
                                    "bspline {}x{} deg {}/{} knots {}/{}",
                                    n.nu,
                                    n.nv,
                                    n.u_degree,
                                    n.v_degree,
                                    n.u_knots.len(),
                                    n.v_knots.len()
                                ),
                                other => format!("{other:?}").chars().take(40).collect(),
                            })
                            .collect();
                        j["surfaces"] = serde_json::json!(kinds);
                    }
                    if b.brep.faces.is_empty() {
                        if let Some(m) = &b.mesh {
                            let (lo, hi) = m
                                .points
                                .iter()
                                .fold((glam::DVec3::splat(f64::MAX), glam::DVec3::splat(f64::MIN)), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
                            j["min"] = serde_json::json!([lo.x, lo.y, lo.z]);
                            j["max"] = serde_json::json!([hi.x, hi.y, hi.z]);
                        }
                    } else {
                        match k.from_brep(&b.brep) {
                            Ok(sh) => {
                                j["build_secs"] = t.elapsed().as_secs_f64().into();
                                if std::env::var_os("SHAPRMEASURE_FACES").is_some() {
                                    for f in 0..k.face_count(&sh).unwrap_or(0) {
                                        if let Ok(fs) = k.face(&sh, f)
                                            && let Ok(mut fb) = k.to_brep(&fs)
                                        {
                                            let fb = fb.remove(0);
                                            let desc: Vec<String> = fb
                                                .surfaces
                                                .iter()
                                                .map(|x| match x {
                                                    shapecraft_kernel::brep::Surface::BSpline(n) => format!(
                                                        "bspline {}x{} deg {}/{} uk {:?} um {:?} vk {:?} vm {:?} rational {}",
                                                        n.nu,
                                                        n.nv,
                                                        n.u_degree,
                                                        n.v_degree,
                                                        n.u_knots,
                                                        n.u_mults,
                                                        n.v_knots,
                                                        n.v_mults,
                                                        n.weights.is_some()
                                                    ),
                                                    o => format!("{o:?}").chars().take(200).collect(),
                                                })
                                                .collect();
                                            let mp = k.mass_props_within(&fs, 2.0).map(|m| m.0.area).unwrap_or(-1.0);
                                            eprintln!("face {f} edges {} area {mp:.1} surf {desc:?}", fb.edges.len());
                                        }
                                        let tf = Instant::now();
                                        let n = k.face(&sh, f).and_then(|fs| k.tessellate(&fs, 0.02)).map(|m| m.indices.len() / 3);
                                        eprintln!("face {f}: {n:?} in {:.2}s", tf.elapsed().as_secs_f64());
                                    }
                                }
                                if tess {
                                    let tt = Instant::now();
                                    if let Ok(m) = k.tessellate(&sh, 0.02) {
                                        j["tris"] = m.indices.len().into();
                                    }
                                    j["tess_secs"] = tt.elapsed().as_secs_f64().into();
                                }
                                if std::env::var_os("MESHSETS").is_some() {
                                    let d = k.bounds_within(&sh, 5.0).map(|b| (b.0.max - b.0.min).length()).unwrap_or(0.0);
                                    let mut sets = Vec::new();
                                    for (defl, ang) in [
                                        (0.0, 0.0),
                                        ((3e-4 * d).max(0.02), 0.35),
                                        ((3e-4 * d).max(0.02), 0.14),
                                        ((3e-4 * d).max(0.02), 0.07),
                                        ((5e-4 * d).max(0.02), 0.07),
                                    ] {
                                        let t = Instant::now();
                                        let m = if defl == 0.0 { k.tessellate(&sh, 0.02) } else { k.mesh_within(&sh, defl, ang) };
                                        let (n, v, l) = m.map_or((0, 0, 0), |m| {
                                            (m.indices.len() / 3, m.positions.len(), m.edges.iter().map(|e| e.len() - 1).sum::<usize>())
                                        });
                                        sets.push(serde_json::json!([n, v, l, t.elapsed().as_secs_f64()]));
                                    }
                                    j["sets"] = sets.into();
                                    j["diag"] = d.into();
                                }
                                let tm = Instant::now();
                                if let Ok((m, rough)) = k.mass_props_within(&sh, 2.0) {
                                    j["volume"] = m.volume.into();
                                    j["area"] = m.area.into();
                                    j["rough"] = rough.into();
                                }
                                j["props_secs"] = tm.elapsed().as_secs_f64().into();
                                if let Ok((bb, rough)) = k.bounds_within(&sh, 5.0) {
                                    j["min"] = serde_json::json!([bb.min.x, bb.min.y, bb.min.z]);
                                    j["max"] = serde_json::json!([bb.max.x, bb.max.y, bb.max.z]);
                                    j["rough_box"] = rough.into();
                                }
                            }
                            Err(e) => j["error"] = e.to_string().into(),
                        }
                    }
                    j["secs"] = t.elapsed().as_secs_f64().into();
                    if let Ok(_l) = lines.lock() {
                        use std::io::Write;
                        let mut out = std::io::stdout().lock();
                        let _ = writeln!(out, "{j}");
                        let _ = out.flush();
                    }
                }
            });
        }
    });
    eprintln!("done in {:.1}s", t0.elapsed().as_secs_f64());
}
