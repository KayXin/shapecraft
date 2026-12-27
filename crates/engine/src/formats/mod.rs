//! File formats written and read in Rust: mesh exports (OBJ, 3MF, GLB, FBX, VRML), mesh imports (STL, OBJ, 3MF) and 2D sketch
//! imports (DXF, SVG). B-rep formats (STEP, IGES) go through the kernel.

mod fbx;
pub(crate) mod glb_in;
mod mesh_in;
mod mesh_out;
mod sketch_in;
mod sketch_out;
mod threemf;
mod zip;

pub use fbx::{write_fbx, write_vrml};
pub use mesh_in::{ObjGroup, obj_material_libraries, read_mtl_colors, read_obj, read_obj_groups, read_stl};
pub use mesh_out::{
    BambuFilament, BambuProject, ExportBody, GlbAnimation, PrintGroups, write_3mf, write_3mf_print, write_glb, write_glb_animated,
    write_obj, write_stl_ascii, write_usdz,
};
pub use sketch_in::{read_dxf, read_svg};
pub use sketch_out::{SvgOptions, entity_in_frame, plane_to_plane, write_dwg, write_dxf, write_svg};
pub use threemf::read_3mf;
pub use zip::store as zip_store;

use std::collections::HashMap;

use glam::DVec3;

/// Most triangles a mesh import accepts. STL and OBJ stay mesh bodies (nothing is sewn), so this only guards memory
/// (about 100 bytes a triangle for the body and its display).
pub const MAX_IMPORT_TRIANGLES: usize = 10_000_000;

/// Merges positions that are equal to within 1e-6 of the mesh size and drops triangles that collapse.
pub fn weld(points: &[DVec3], tris: &[[u32; 3]]) -> (Vec<DVec3>, Vec<u32>) {
    let (pts, kept) = weld_each(points, tris);
    (pts, kept.into_iter().flatten().flatten().collect())
}

/// Like [`weld`], with each triangle kept in its place (`None` where it collapsed).
pub fn weld_each(points: &[DVec3], tris: &[[u32; 3]]) -> (Vec<DVec3>, Vec<Option<[u32; 3]>>) {
    let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
    for p in points {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let size = (hi - lo).max_element();
    let q = if size.is_finite() && size > 0.0 { size * 1e-6 } else { 1e-9 };
    let mut seen: HashMap<[i64; 3], u32> = HashMap::new();
    let mut out = Vec::new();
    let mut map = Vec::with_capacity(points.len());
    for p in points {
        let key = [(p.x / q).round() as i64, (p.y / q).round() as i64, (p.z / q).round() as i64];
        let id = *seen.entry(key).or_insert_with(|| {
            out.push(*p);
            (out.len() - 1) as u32
        });
        map.push(id);
    }
    let idx = tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| map.get(i as usize).copied().unwrap_or(u32::MAX));
            (!(a == u32::MAX || b == u32::MAX || c == u32::MAX || a == b || b == c || a == c)).then_some([a, b, c])
        })
        .collect();
    (out, idx)
}
