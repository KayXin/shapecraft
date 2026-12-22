//! A large project's bodies and their display meshes, kept on this computer in the kernel's own binary form.
//!
//! The project's STEP files are what counts: they are read one at a time, and that and meshing take most of opening a
//! large project. What they came to is kept here, under the size and hash each file has in `project.json`, and read back
//! on every core. Anything missing, damaged or from another kernel is simply read from the STEP file again.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use shapecraft_kernel::{Kernel, Mesh, Shape};

/// The most the folder keeps; the files longest unused go first.
const KEEP_BYTES: u64 = 3 << 30;
const MAGIC: &[u8; 8] = b"SCPARTS1";

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Where to keep them; nothing is kept until it's said (tools and tests don't).
pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

fn path_of((len, hash): (u64, u64)) -> Option<PathBuf> {
    Some(DIR.get()?.join(format!("{hash:016x}-{len:x}.bodies")))
}

fn sum(bytes: &[u8]) -> u64 {
    // Eight bytes at a time: these files are hundreds of megabytes.
    let (words, rest) = bytes.as_chunks::<8>();
    let mix = |h: u64, w: u64| (h ^ w).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
    let h = words.iter().fold(bytes.len() as u64, |h, w| mix(h, u64::from_le_bytes(*w)));
    rest.iter().fold(h, |h, b| mix(h, u64::from(*b)))
}

/// Keeps a bodies file's shapes and meshes, unless they are kept already.
pub(crate) fn keep(kernel: &dyn Kernel, check: (u64, u64), bodies: &[(Shape, Arc<Mesh>)], deflection: f64) {
    let Some(path) = path_of(check).filter(|p| !p.exists()) else { return };
    let shapes: Vec<Shape> = bodies.iter().map(|b| b.0.clone()).collect();
    let Ok(Some(packed)) = kernel.pack(&shapes) else { return };
    let mut out = Vec::with_capacity(packed.len() + (16 << 20));
    out.extend_from_slice(MAGIC);
    number(&mut out, packed.len());
    out.extend_from_slice(&packed);
    drop(packed);
    out.extend_from_slice(&deflection.to_bits().to_le_bytes());
    for (_, mesh) in bodies {
        write_mesh(&mut out, mesh);
    }
    let check = sum(&out);
    out.extend_from_slice(&check.to_le_bytes());
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let written =
        path.parent().map(fs::create_dir_all).transpose().and_then(|_| fs::write(&tmp, &out)).and_then(|()| fs::rename(&tmp, &path));
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

/// What was kept for a bodies file of `count` bodies: its shapes, and its meshes if they were made at this deflection.
pub(crate) fn find(kernel: &dyn Kernel, check: (u64, u64), count: usize, deflection: f64) -> Option<Vec<(Shape, Option<Mesh>)>> {
    let path = path_of(check)?;
    let bytes = fs::read(&path).ok()?;
    let found = read(kernel, &bytes, count, deflection);
    match &found {
        // Used now: the last to go.
        Some(_) => drop(fs::File::options().append(true).open(&path).and_then(|f| f.set_modified(std::time::SystemTime::now()))),
        None => drop(fs::remove_file(&path)),
    }
    found
}

fn read(kernel: &dyn Kernel, bytes: &[u8], count: usize, deflection: f64) -> Option<Vec<(Shape, Option<Mesh>)>> {
    let (bytes, check) = bytes.split_last_chunk::<8>()?;
    if sum(bytes) != u64::from_le_bytes(*check) {
        return None;
    }
    let mut r = Reader(bytes.strip_prefix(MAGIC)?);
    let len = r.number()?;
    let shapes = kernel.unpack(r.take(len)?).ok()?;
    if shapes.len() != count {
        return None;
    }
    if f64::from_bits(u64::from_le_bytes(*r.take(8)?.first_chunk()?)) != deflection {
        return Some(shapes.into_iter().map(|s| (s, None)).collect());
    }
    shapes.into_iter().map(|s| Some((s, Some(r.mesh()?)))).collect()
}

/// Lets go of the files longest unused once there's more than [`KEEP_BYTES`] of them.
pub(crate) fn tidy() {
    let Some(entries) = DIR.get().and_then(|d| fs::read_dir(d).ok()) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (_, len, path) in files {
        if total <= KEEP_BYTES {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
}

fn number(out: &mut Vec<u8>, n: usize) {
    out.extend_from_slice(&(n as u64).to_le_bytes());
}

fn points(out: &mut Vec<u8>, p: &[[f32; 3]]) {
    number(out, p.len());
    p.iter().flatten().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
}

fn ints(out: &mut Vec<u8>, v: &[u32]) {
    number(out, v.len());
    v.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
}

fn write_mesh(out: &mut Vec<u8>, m: &Mesh) {
    points(out, &m.positions);
    points(out, &m.normals);
    ints(out, &m.indices);
    ints(out, &m.triangle_faces);
    number(out, m.edges.len());
    m.edges.iter().for_each(|line| points(out, line));
    ints(out, &m.edge_ids);
    ints(out, m.edge_faces.as_flattened());
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn number(&mut self) -> Option<usize> {
        usize::try_from(u64::from_le_bytes(*self.take(8)?.first_chunk()?)).ok()
    }

    /// Runs of `N` four-byte values.
    fn many<const N: usize, T>(&mut self, value: impl Fn([u8; 4]) -> T) -> Option<Vec<[T; N]>> {
        let n = self.number()?;
        let bytes = self.take(n.checked_mul(4 * N)?)?;
        let words = bytes.as_chunks::<4>().0;
        Some(words.as_chunks::<N>().0.iter().map(|w| w.map(&value)).collect())
    }

    fn points(&mut self) -> Option<Vec<[f32; 3]>> {
        self.many::<3, _>(f32::from_le_bytes)
    }

    fn ints(&mut self) -> Option<Vec<u32>> {
        Some(self.many::<1, _>(u32::from_le_bytes)?.into_iter().map(|[v]| v).collect())
    }

    fn mesh(&mut self) -> Option<Mesh> {
        let (positions, normals) = (self.points()?, self.points()?);
        let (indices, triangle_faces) = (self.ints()?, self.ints()?);
        let lines = self.number()?;
        let edges = (0..lines).map(|_| self.points()).collect::<Option<_>>()?;
        let (edge_ids, sides) = (self.ints()?, self.ints()?);
        Some(Mesh {
            positions,
            normals,
            indices,
            triangle_faces,
            edges,
            edge_ids,
            edge_faces: sides.as_chunks::<2>().0.to_vec(),
            bounds_cache: Default::default(),
            smooth_cache: Default::default(),
        })
    }
}
