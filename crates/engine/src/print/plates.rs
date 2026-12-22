//! Plates: print objects laid out on as many of the printer's plates as they need. Objects kept on a plate go there
//! first; the rest go, biggest first, into the first plate with room (turned a quarter on the plate when that fits
//! better), and a new plate starts when none has room. Plates sit side by side the way Bambu Studio and OrcaSlicer
//! lay theirs out, so a file holding them all opens with each object on its plate.

use glam::{DQuat, DVec2, DVec3};

use shapecraft_doc::{Document, ItemId};
use shapecraft_kernel::Mesh;

use super::objects::{self, ObjectSpec};

/// The space between plates, as a share of a plate (Bambu Studio's and OrcaSlicer's plate grid).
pub const PLATE_GAP: f64 = 0.2;
/// Space kept between objects, and from the plate's edge (mm).
pub const OBJECT_GAP: f64 = 8.0;
pub const EDGE: f64 = 4.0;
/// The corner kept free for the prime tower when a plate prints more than one colour: its size (mm) and how far in
/// from the plate's back right corner it ends.
pub const TOWER: f64 = 50.0;
/// Where a big bed's slicer keeps it (the H2 series, 340 mm and up across).
const TOWER_IN: [f64; 2] = [54.0, 49.0];
/// On smaller beds right by the corner, so a big part still fits beside it.
const TOWER_IN_SMALL: [f64; 2] = [15.0, 15.0];

/// How many plates go in one row of the grid (as the slicers do: the square root, rounded up).
pub fn columns(count: usize) -> usize {
    let v = (count.max(1) as f64).sqrt();
    let r = v.round();
    (if v > r { r + 1.0 } else { r }).max(1.0) as usize
}

/// Where plate `i` of `count` starts (its front left corner): rows run left to right, then on towards the front.
pub fn origin(i: usize, count: usize, bed: [f64; 2]) -> DVec2 {
    let cols = columns(count);
    let (row, col) = (i / cols, i % cols);
    DVec2::new(col as f64 * bed[0] * (1.0 + PLATE_GAP), -(row as f64) * bed[1] * (1.0 + PLATE_GAP))
}

/// The prime tower's corner on a plate (x, y, width, depth), in the plate's own frame.
pub fn tower_rect(bed: [f64; 2]) -> [f64; 4] {
    let w = TOWER.min(bed[0] * 0.3);
    let d = TOWER.min(bed[1] * 0.3);
    let inset = if bed[0] >= 300.0 { TOWER_IN } else { TOWER_IN_SMALL };
    let x = (bed[0] - inset[0] - w).max(EDGE);
    let y = (bed[1] - inset[1] - d).max(EDGE);
    [x, y, w, d]
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct R {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl R {
    fn contains(&self, o: &R) -> bool {
        o.x >= self.x - 1e-9 && o.y >= self.y - 1e-9 && o.x + o.w <= self.x + self.w + 1e-9 && o.y + o.h <= self.y + self.h + 1e-9
    }
    fn overlaps(&self, o: &R) -> bool {
        o.x < self.x + self.w - 1e-9 && self.x < o.x + o.w - 1e-9 && o.y < self.y + self.h - 1e-9 && self.y < o.y + o.h - 1e-9
    }
}

/// One plate's free space (maximal rectangles), whether the prime tower's corner is kept in it, and the colours
/// printed on it.
struct Bin {
    free: Vec<R>,
    tower: bool,
    colours: Vec<usize>,
}

impl Bin {
    fn new(area: R) -> Self {
        Bin { free: vec![area], tower: false, colours: Vec::new() }
    }

    /// How many colours it would print with `more` added.
    fn colours_with(&self, more: &[usize]) -> usize {
        self.colours.len() + more.iter().filter(|c| !self.colours.contains(c)).count()
    }

    /// The best spot for a `w` × `h` box (either way round when `turn`): the one leaving the least on its tighter
    /// side, nearest the front left.
    fn find(&self, w: f64, h: f64, turn: bool) -> Option<(R, bool)> {
        let mut best: Option<(R, bool, (f64, f64, f64))> = None;
        for f in &self.free {
            for (ww, hh, t) in [(w, h, false), (h, w, true)] {
                if t && (!turn || (w - h).abs() < 1e-9) {
                    continue;
                }
                if ww <= f.w + 1e-9 && hh <= f.h + 1e-9 {
                    let short = (f.w - ww).min(f.h - hh);
                    let key = (short, f.y, f.x);
                    if best.as_ref().is_none_or(|b| key < b.2) {
                        best = Some((R { x: f.x, y: f.y, w: ww, h: hh }, t, key));
                    }
                }
            }
        }
        best.map(|(r, t, _)| (r, t))
    }

    /// Takes `r` out of the free space.
    fn place(&mut self, r: R) {
        let mut next = Vec::with_capacity(self.free.len() + 4);
        for f in self.free.drain(..) {
            if !f.overlaps(&r) {
                next.push(f);
                continue;
            }
            if r.x > f.x {
                next.push(R { x: f.x, y: f.y, w: r.x - f.x, h: f.h });
            }
            if r.x + r.w < f.x + f.w {
                next.push(R { x: r.x + r.w, y: f.y, w: f.x + f.w - r.x - r.w, h: f.h });
            }
            if r.y > f.y {
                next.push(R { x: f.x, y: f.y, w: f.w, h: r.y - f.y });
            }
            if r.y + r.h < f.y + f.h {
                next.push(R { x: f.x, y: r.y + r.h, w: f.w, h: f.y + f.h - r.y - r.h });
            }
        }
        next.retain(|r| r.w > 1e-6 && r.h > 1e-6);
        let mut keep = vec![true; next.len()];
        for i in 0..next.len() {
            for j in 0..next.len() {
                if i != j && keep[j] && next[j].contains(&next[i]) && (next[i] != next[j] || i > j) {
                    keep[i] = false;
                    break;
                }
            }
        }
        self.free = next.into_iter().zip(keep).filter(|(_, k)| *k).map(|(r, _)| r).collect();
    }
}

/// Where one object goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub plate: usize,
    /// Its footprint's middle in the plate's own frame.
    pub center: DVec2,
    /// Turned a quarter (about the vertical) to fit.
    pub turned: bool,
    /// False when it doesn't fit (too big for any plate, or for the plate it's kept on): it waits beside the plate.
    pub on_plate: bool,
}

/// One thing to lay out: its footprint, the plate it's kept on, and its colours (numbered across the job).
#[derive(Clone, Debug, Default)]
pub struct Item {
    pub w: f64,
    pub d: f64,
    pub pin: Option<usize>,
    pub colours: Vec<usize>,
    /// Put down by hand on its pinned plate: its footprint's middle (plate frame) and whether it's turned a quarter.
    pub at: Option<(DVec2, bool)>,
}

/// Packs footprints onto plates of `bed`: at least `min_plates`, with the prime tower's corner kept free on each
/// when `tower` (a plate gives it up for a thing too big to go round it), and no more than `slots` colours on a plate
/// (0: any number) unless one thing alone has more, or the person put it there. Returns each plate's tower (kept or
/// not) and each footprint's spot.
pub fn pack(items: &[Item], min_plates: usize, bed: [f64; 2], tower: bool, slots: usize) -> (Vec<bool>, Vec<Spot>) {
    let g = OBJECT_GAP;
    // Each box carries half the gap on every side; the plate's edge keeps EDGE clear.
    let area = R { x: EDGE - g * 0.5, y: EDGE - g * 0.5, w: bed[0] - 2.0 * EDGE + g, h: bed[1] - 2.0 * EDGE + g };
    let new_bin = |tower: bool| {
        let mut b = Bin::new(area);
        if tower {
            let [x, y, w, d] = tower_rect(bed);
            b.place(R { x: x - g * 0.5, y: y - g * 0.5, w: w + g, h: d + g });
            b.tower = true;
        }
        b
    };
    let mut bins: Vec<Bin> = Vec::new();
    let want = items.iter().filter_map(|i| i.pin).map(|p| p + 1).max().unwrap_or(0).max(min_plates);
    while bins.len() < want {
        bins.push(new_bin(tower));
    }
    let mut out = vec![Spot { plate: 0, center: DVec2::ZERO, turned: false, on_plate: false }; items.len()];
    // Objects put down by hand stay where they were put (kept inside the plate's clear edge), and their plates aren't
    // centred again; the rest are packed round them. The tower keeps its corner if none of them is in it.
    let mut by_hand = vec![false; bins.len()];
    let mut done = vec![false; items.len()];
    for p in 0..bins.len() {
        let mine: Vec<usize> = (0..items.len()).filter(|i| items[*i].pin == Some(p) && items[*i].at.is_some()).collect();
        if mine.is_empty() {
            continue;
        }
        by_hand[p] = true;
        let mut bin = new_bin(false);
        let mut taken: Vec<R> = Vec::new();
        for i in mine {
            let Some((at, turned)) = items[i].at else { continue };
            let (w, d) = (items[i].w.max(0.0), items[i].d.max(0.0));
            let (ww, hh) = if turned { (d, w) } else { (w, d) };
            let fits = ww <= bed[0] + 1e-6 && hh <= bed[1] + 1e-6;
            let keep = |v: f64, half: f64, len: f64| {
                if 2.0 * half <= len - 2.0 * EDGE { v.clamp(EDGE + half, len - EDGE - half) } else { len * 0.5 }
            };
            let c = DVec2::new(keep(at.x, ww * 0.5, bed[0]), keep(at.y, hh * 0.5, bed[1]));
            let r = R { x: c.x - ww * 0.5 - g * 0.5, y: c.y - hh * 0.5 - g * 0.5, w: ww + g, h: hh + g };
            bin.place(r);
            taken.push(r);
            for col in &items[i].colours {
                if !bin.colours.contains(col) {
                    bin.colours.push(*col);
                }
            }
            out[i] = Spot { plate: p, center: c, turned, on_plate: fits };
            done[i] = true;
        }
        if tower {
            let [x, y, w, d] = tower_rect(bed);
            let t = R { x: x - g * 0.5, y: y - g * 0.5, w: w + g, h: d + g };
            if !taken.iter().any(|r| r.overlaps(&t)) {
                bin.place(t);
                bin.tower = true;
            }
        }
        bins[p] = bin;
    }
    let mut order: Vec<usize> = (0..items.len()).filter(|i| !done[*i]).collect();
    // Kept ones first, then biggest first (by area, then the longer side).
    order.sort_by(|a, b| {
        let (ia, ib) = (&items[*a], &items[*b]);
        ib.pin
            .is_some()
            .cmp(&ia.pin.is_some())
            .then((ib.w * ib.d).total_cmp(&(ia.w * ia.d)))
            .then(ib.w.max(ib.d).total_cmp(&ia.w.max(ia.d)))
            .then(a.cmp(b))
    });
    let fits_empty = |w: f64, d: f64| new_bin(false).find(w + g, d + g, true).is_some();
    for i in order {
        let it = &items[i];
        let (w, d, pin) = (it.w.max(0.0), it.d.max(0.0), it.pin);
        let colours = &it.colours;
        let put = |bin: &mut Bin, plate: usize| -> Option<Spot> {
            let (r, turned) = bin.find(w + g, d + g, true)?;
            bin.place(r);
            for c in colours {
                if !bin.colours.contains(c) {
                    bin.colours.push(*c);
                }
            }
            Some(Spot { plate, center: DVec2::new(r.x + r.w * 0.5, r.y + r.h * 0.5), turned, on_plate: true })
        };
        // Room for its colours: a plate stays within the filament slots (an empty one takes anything).
        let room = |bin: &Bin| slots == 0 || bin.colours.is_empty() || bin.colours_with(colours) <= slots;
        // A plate still empty gives up its tower corner for a thing that only fits with it.
        let put_or_clear = |bin: &mut Bin, plate: usize, empty: bool| -> Option<Spot> {
            put(bin, plate).or_else(|| {
                if empty && bin.tower {
                    *bin = new_bin(false);
                    put(bin, plate)
                } else {
                    None
                }
            })
        };
        let mut used = vec![false; bins.len().max(shapecraft_doc::print::MAX_PLATES)];
        for s in out.iter().filter(|s| s.on_plate) {
            if let Some(u) = used.get_mut(s.plate) {
                *u = true;
            }
        }
        // Fits the bed but not inside its clear edge: it prints alone, in the middle of a plate of its own.
        let tight = !fits_empty(w, d) && ((w <= bed[0] + 1e-6 && d <= bed[1] + 1e-6) || (d <= bed[0] + 1e-6 && w <= bed[1] + 1e-6));
        let alone = |bin: &mut Bin, plate: usize| -> Spot {
            *bin = new_bin(false);
            bin.place(area);
            bin.colours = colours.clone();
            let turned = !(w <= bed[0] + 1e-6 && d <= bed[1] + 1e-6);
            Spot { plate, center: DVec2::new(bed[0], bed[1]) * 0.5, turned, on_plate: true }
        };
        let spot = match pin {
            Some(p) if tight => (!used[p]).then(|| alone(&mut bins[p], p)),
            Some(p) => put_or_clear(&mut bins[p], p, !used[p]),
            None if tight => {
                let free = (0..bins.len()).find(|k| !used[*k] && bins[*k].colours.is_empty());
                match free {
                    Some(k) => Some(alone(&mut bins[k], k)),
                    None if bins.len() < shapecraft_doc::print::MAX_PLATES => {
                        bins.push(new_bin(false));
                        let k = bins.len() - 1;
                        Some(alone(&mut bins[k], k))
                    }
                    None => None,
                }
            }
            None if !fits_empty(w, d) => None,
            None => {
                let mut s = None;
                for (k, bin) in bins.iter_mut().enumerate() {
                    if !room(bin) {
                        continue;
                    }
                    if let Some(x) = put_or_clear(bin, k, !used[k]) {
                        s = Some(x);
                        break;
                    }
                }
                if s.is_none() && bins.len() < shapecraft_doc::print::MAX_PLATES {
                    bins.push(new_bin(tower));
                    let k = bins.len() - 1;
                    s = put_or_clear(&mut bins[k], k, true);
                }
                s
            }
        };
        out[i] = spot.unwrap_or(Spot { plate: pin.unwrap_or(0), center: DVec2::ZERO, turned: false, on_plate: false });
    }
    if bins.is_empty() {
        bins.push(new_bin(tower));
    }
    let count = bins.len();
    // What didn't fit waits in a row behind its plate.
    let mut behind = vec![0.0f64; count];
    for (i, s) in out.iter_mut().enumerate() {
        if !s.on_plate {
            let (w, d) = (items[i].w, items[i].d);
            let p = s.plate.min(count - 1);
            s.plate = p;
            s.center = DVec2::new(behind[p] + w * 0.5, bed[1] + 20.0 + d * 0.5);
            behind[p] += w + g;
        }
    }
    // Each plate's group sits in its middle, as a slicer centres it; with a tower corner to keep clear, as near the
    // middle as it goes without coming into that corner (not packed into the far corners of the plate).
    let half_of = |i: usize, s: &Spot| if s.turned { DVec2::new(items[i].d, items[i].w) } else { DVec2::new(items[i].w, items[i].d) } * 0.5;
    let [tx, ty, tw, td] = tower_rect(bed);
    let keep_out = R { x: tx - g, y: ty - g, w: tw + 2.0 * g, h: td + 2.0 * g };
    for (p, bin) in bins.iter().enumerate().take(count) {
        if by_hand.get(p).copied().unwrap_or(false) {
            continue;
        }
        let (mut lo, mut hi) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
        for (i, s) in out.iter().enumerate().filter(|(_, s)| s.on_plate && s.plate == p) {
            let half = half_of(i, s);
            lo = lo.min(s.center - half);
            hi = hi.max(s.center + half);
        }
        if !lo.is_finite() {
            continue;
        }
        let full = DVec2::new(bed[0], bed[1]) * 0.5 - (lo + hi) * 0.5;
        let clear = |shift: DVec2| {
            out.iter().enumerate().filter(|(_, s)| s.on_plate && s.plate == p).all(|(i, s)| {
                let (c, h) = (s.center + shift, half_of(i, s));
                let r = R { x: c.x - h.x, y: c.y - h.y, w: 2.0 * h.x, h: 2.0 * h.y };
                r.x >= EDGE - 1e-6
                    && r.y >= EDGE - 1e-6
                    && r.x + r.w <= bed[0] - EDGE + 1e-6
                    && r.y + r.h <= bed[1] - EDGE + 1e-6
                    && !r.overlaps(&keep_out)
            })
        };
        let shift = if !bin.tower {
            full
        } else {
            // The furthest step towards the middle that stays clear, then each way on its own for the rest.
            let mut best = DVec2::ZERO;
            for k in (1..=20).rev() {
                let t = full * (k as f64 / 20.0);
                if clear(t) {
                    best = t;
                    break;
                }
            }
            for axis in [DVec2::X, DVec2::Y] {
                for k in (1..=20).rev() {
                    let t = best + (full - best) * axis * (k as f64 / 20.0);
                    if clear(t) {
                        best = t;
                        break;
                    }
                }
            }
            best
        };
        for s in out.iter_mut().filter(|s| s.on_plate && s.plate == p) {
            s.center += shift;
        }
    }
    (bins.iter().map(|b| b.tower).collect(), out)
}

/// An object where it prints: its parts, the turn that lays it down (its pose, then a quarter turn on the plate if
/// that's how it fits) and the shift onto its plate.
#[derive(Clone, Debug)]
pub struct Placed {
    pub object: ObjectSpec,
    pub plate: usize,
    pub on_plate: bool,
    pub turn: DQuat,
    pub shift: DVec3,
    /// Its size as it prints.
    pub size: DVec3,
    /// Its footprint's middle in its plate's own frame.
    pub center: DVec2,
    /// Turned a quarter on the plate to fit.
    pub turned: bool,
    /// Its outline seen from above (convex), where it prints.
    pub hull: Vec<DVec2>,
}

impl Placed {
    /// A point of the model where it prints.
    pub fn place(&self, p: DVec3) -> DVec3 {
        self.turn * p + self.shift
    }
}

#[derive(Clone, Debug)]
pub struct PlateOut {
    pub name: String,
    /// The plate's front left corner.
    pub origin: DVec2,
    /// The prime tower's corner (x, y, w, d in the world) when this plate prints more than one colour.
    pub tower: Option<[f64; 4]>,
    /// It prints more than one colour but something took the tower's corner: the slicer has to find room itself.
    pub no_tower_room: bool,
    /// The colours printed on it.
    pub colours: Vec<[f32; 3]>,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub plates: Vec<PlateOut>,
    pub objects: Vec<Placed>,
    pub bed: [f64; 3],
    /// Objects on the same plate that run into each other (put down by hand on top of one another): main bodies.
    pub overlaps: Vec<(ItemId, ItemId)>,
}

impl Layout {
    pub fn placed(&self, body: ItemId) -> Option<&Placed> {
        self.objects.iter().find(|o| o.object.parts.contains(&body))
    }

    /// The plate a point of the world is on (by the plates' squares, gaps included).
    pub fn plate_at(&self, p: DVec2) -> Option<usize> {
        let (w, d) = (self.bed[0], self.bed[1]);
        self.plates.iter().position(|pl| {
            let q = p - pl.origin;
            q.x >= -w * PLATE_GAP * 0.5
                && q.x <= w * (1.0 + PLATE_GAP * 0.5)
                && q.y >= -d * PLATE_GAP * 0.5
                && q.y <= d * (1.0 + PLATE_GAP * 0.5)
        })
    }
}

/// The box of `meshes` turned by `q`.
fn turned_box(meshes: &[&Mesh], q: DQuat) -> Option<(DVec3, DVec3)> {
    let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
    for m in meshes {
        for p in &m.positions {
            let v = q * DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
            if v.is_finite() {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
    }
    lo.is_finite().then_some((lo, hi))
}

/// Lays `objects` out on plates of the printer `bed` (x, y, z), each turned by `pose` (of its main body), at most
/// `slots` colours to a plate (0: no limit).
pub fn layout(doc: &Document, objects: &[ObjectSpec], pose: &dyn Fn(ItemId) -> DQuat, bed: [f64; 3], slots: usize) -> Layout {
    let bed2 = [bed[0], bed[1]];
    let mut boxes = Vec::with_capacity(objects.len());
    for o in objects {
        let meshes: Vec<&Mesh> = o.parts.iter().filter_map(|id| doc.body(*id)).map(|b| b.mesh.as_ref()).collect();
        let q = pose(o.root);
        boxes.push((q, turned_box(&meshes, q).unwrap_or((DVec3::ZERO, DVec3::ZERO))));
    }
    let colours_of = |o: &ObjectSpec| -> Vec<[f32; 3]> {
        let mut out: Vec<[f32; 3]> = Vec::new();
        for b in o.parts.iter().filter_map(|id| doc.body(*id)) {
            for c in objects::body_colours(b) {
                if !out.iter().any(|x| super::spools::delta_e(*x, c) < 0.5) {
                    out.push(c);
                }
            }
        }
        out
    };
    let job: Vec<Vec<[f32; 3]>> = objects.iter().map(colours_of).collect();
    let mut all: Vec<[f32; 3]> = Vec::new();
    for c in job.iter().flatten() {
        if !all.iter().any(|x| super::spools::delta_e(*x, *c) < 0.5) {
            all.push(*c);
        }
    }
    let tower = all.len() > 1;
    let items: Vec<Item> = objects
        .iter()
        .zip(&boxes)
        .zip(&job)
        .map(|((o, (_, (lo, hi))), cs)| Item {
            w: hi.x - lo.x,
            d: hi.y - lo.y,
            pin: doc.print.pin(o.root),
            at: doc.print.spot(o.root).map(|(c, t)| (DVec2::new(c[0], c[1]), t)),
            colours: cs.iter().filter_map(|c| all.iter().position(|x| super::spools::delta_e(*x, *c) < 0.5)).collect(),
        })
        .collect();
    let (towers, spots) = pack(&items, doc.print.plates.len(), bed2, tower, slots);
    let count = towers.len();
    let mut plates: Vec<PlateOut> = (0..count)
        .map(|i| PlateOut {
            name: doc.print.plate_name(i),
            origin: origin(i, count, bed2),
            tower: None,
            no_tower_room: false,
            colours: Vec::new(),
        })
        .collect();
    let mut placed = Vec::with_capacity(objects.len());
    for ((o, (q, (lo, hi))), s) in objects.iter().zip(boxes).zip(spots) {
        let quarter = if s.turned { DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2) } else { DQuat::IDENTITY };
        let turn = quarter * q;
        // The box's middle and floor after the quarter turn.
        let mid = quarter * ((lo + hi) * 0.5);
        let world = plates[s.plate].origin + s.center;
        let shift = DVec3::new(world.x - mid.x, world.y - mid.y, -lo.z);
        let size = hi - lo;
        if s.on_plate {
            let pl = &mut plates[s.plate];
            for c in colours_of(o) {
                if !pl.colours.iter().any(|x| super::spools::delta_e(*x, c) < 0.5) {
                    pl.colours.push(c);
                }
            }
        }
        placed.push(Placed {
            object: o.clone(),
            plate: s.plate,
            on_plate: s.on_plate && size.z <= bed[2] + 1e-6,
            turn,
            shift,
            size: if s.turned { DVec3::new(size.y, size.x, size.z) } else { size },
            center: s.center,
            turned: s.turned,
            hull: hull(o.parts.iter().filter_map(|id| doc.body(*id)).flat_map(|b| {
                b.mesh.positions.iter().map(move |p| {
                    let v = turn * DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])) + shift;
                    DVec2::new(v.x, v.y)
                })
            })),
        });
    }
    for (pl, kept) in plates.iter_mut().zip(towers) {
        if pl.colours.len() > 1 {
            if kept {
                let [x, y, w, d] = tower_rect(bed2);
                pl.tower = Some([pl.origin.x + x, pl.origin.y + y, w, d]);
            } else {
                pl.no_tower_room = true;
            }
        }
    }
    let mut overlaps = Vec::new();
    for (i, a) in placed.iter().enumerate() {
        for b in &placed[i + 1..] {
            if a.on_plate && b.on_plate && a.plate == b.plate && hulls_overlap(&a.hull, &b.hull, 0.5) {
                overlaps.push((a.object.root, b.object.root));
            }
        }
    }
    Layout { plates, objects: placed, bed, overlaps }
}

/// The convex hull of points (counter-clockwise).
fn hull(points: impl Iterator<Item = DVec2>) -> Vec<DVec2> {
    let mut p: Vec<DVec2> = points.filter(|v| v.is_finite()).collect();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup_by(|a, b| (*a - *b).length_squared() < 1e-12);
    if p.len() < 3 {
        return p;
    }
    let cross = |o: DVec2, a: DVec2, b: DVec2| (a - o).perp_dot(b - o);
    let mut h: Vec<DVec2> = Vec::with_capacity(64);
    for pass in 0..2 {
        let start = h.len();
        let it: Box<dyn Iterator<Item = &DVec2>> = if pass == 0 { Box::new(p.iter()) } else { Box::new(p.iter().rev()) };
        for &q in it {
            while h.len() >= start + 2 && cross(h[h.len() - 2], h[h.len() - 1], q) <= 0.0 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
    }
    h
}

/// Whether two objects' outlines (see [`Placed::hull`]) run into each other.
pub fn outlines_overlap(a: &[DVec2], b: &[DVec2]) -> bool {
    hulls_overlap(a, b, 0.5)
}

/// Whether two convex outlines overlap by more than `by` (mm) along every way of telling them apart.
fn hulls_overlap(a: &[DVec2], b: &[DVec2], by: f64) -> bool {
    if a.len() < 3 || b.len() < 3 {
        return false;
    }
    for poly in [a, b] {
        for k in 0..poly.len() {
            let e = poly[(k + 1) % poly.len()] - poly[k];
            let n = DVec2::new(-e.y, e.x).normalize_or_zero();
            if n == DVec2::ZERO {
                continue;
            }
            let span = |q: &[DVec2]| q.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v.dot(n)), hi.max(v.dot(n))));
            let ((a0, a1), (b0, b1)) = (span(a), span(b));
            if a1.min(b1) - a0.max(b0) <= by {
                return false;
            }
        }
    }
    true
}

/// A mesh turned by `q` (about the origin) and moved by `shift`.
pub fn place_mesh(m: &Mesh, q: DQuat, shift: DVec3) -> Mesh {
    let f = |v: DVec3| [v.x as f32, v.y as f32, v.z as f32];
    let at = |p: &[f32; 3]| f(q * DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])) + shift);
    Mesh {
        positions: m.positions.iter().map(at).collect(),
        normals: m.normals.iter().map(|n| f(q * DVec3::new(f64::from(n[0]), f64::from(n[1]), f64::from(n[2])))).collect(),
        indices: m.indices.clone(),
        triangle_faces: m.triangle_faces.clone(),
        edges: m.edges.iter().map(|l| l.iter().map(at).collect()).collect(),
        edge_ids: m.edge_ids.clone(),
        edge_faces: m.edge_faces.clone(),
        bounds_cache: Default::default(),
        smooth_cache: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_matches_the_slicers() {
        assert_eq!(columns(1), 1);
        assert_eq!(columns(2), 2);
        assert_eq!(columns(3), 2);
        assert_eq!(columns(4), 2);
        assert_eq!(columns(5), 3);
        // The owner's two-plate H2S file: plate 2 starts 408 mm to the right.
        assert_eq!(origin(1, 2, [340.0, 320.0]), DVec2::new(408.0, 0.0));
        assert_eq!(origin(2, 3, [340.0, 320.0]), DVec2::new(0.0, -384.0));
    }

    fn it(w: f64, d: f64, pin: Option<usize>) -> Item {
        Item { w, d, pin, ..Default::default() }
    }

    #[test]
    fn a_plate_keeps_to_the_filament_slots() {
        // The nativity: the wheel's four colours fill plate 1; the box's silver starts plate 2, the flap (silver,
        // black, yellow) joins it, the black feet go back to plate 1.
        let (bk, y, w, f, si) = (0, 1, 2, 3, 4);
        let items = [
            Item { w: 160.0, d: 160.0, pin: None, colours: vec![bk, y, w, f], at: None },
            Item { w: 176.0, d: 112.0, pin: None, colours: vec![si], at: None },
            Item { w: 176.0, d: 94.0, pin: None, colours: vec![si, bk, y], at: None },
            Item { w: 58.0, d: 28.0, pin: None, colours: vec![bk], at: None },
            Item { w: 58.0, d: 28.0, pin: None, colours: vec![bk], at: None },
        ];
        let (t, s) = pack(&items, 0, [340.0, 320.0], true, 4);
        assert_eq!(t.len(), 2);
        assert_eq!(s.iter().map(|x| x.plate).collect::<Vec<_>>(), vec![0, 1, 1, 0, 0]);
        // Without a limit it all goes on one.
        let (t, _) = pack(&items, 0, [340.0, 320.0], true, 0);
        assert_eq!(t.len(), 1);
    }

    #[test]
    fn what_doesnt_fit_one_plate_goes_on_the_next() {
        let bed = [256.0, 256.0];
        let (t, s) = pack(&[it(200.0, 200.0, None), it(200.0, 200.0, None), it(30.0, 30.0, None)], 0, bed, false, 0);
        assert_eq!(t.len(), 2);
        assert_ne!(s[0].plate, s[1].plate);
        assert!(s.iter().all(|x| x.on_plate));
        // The small one fills a gap instead of opening a third plate.
        for (i, a) in s.iter().enumerate() {
            let (w, d) = [(200.0, 200.0), (200.0, 200.0), (30.0, 30.0)][i];
            assert!(a.center.x - w / 2.0 >= EDGE - 1e-6 && a.center.x + w / 2.0 <= bed[0] - EDGE + 1e-6, "{a:?}");
            assert!(a.center.y - d / 2.0 >= EDGE - 1e-6 && a.center.y + d / 2.0 <= bed[1] - EDGE + 1e-6, "{a:?}");
        }
    }

    #[test]
    fn a_part_put_down_by_hand_stays_and_the_rest_go_round_it() {
        let bed = [256.0, 256.0];
        // Put by the left edge, out of the way of a scratch in the middle; dragged a little past the edge.
        let placed = Item { w: 60.0, d: 40.0, pin: Some(0), colours: vec![0], at: Some((DVec2::new(20.0, 128.0), false)) };
        let other = Item { w: 100.0, d: 100.0, pin: None, colours: vec![1], at: None };
        let (t, s) = pack(&[placed, other], 0, bed, true, 0);
        assert_eq!(t.len(), 1);
        assert!(t[0], "the tower keeps its corner");
        assert_eq!(s[0].center, DVec2::new(EDGE + 30.0, 128.0));
        assert!(s[0].on_plate && s[1].on_plate && s[1].plate == 0);
        // The other one is packed round it, not over it, nor into the tower's corner.
        let gap = (s[1].center.x - 50.0) - (s[0].center.x + 30.0);
        let apart_y = (s[1].center.y - s[0].center.y).abs() >= 70.0 - 1e-6;
        assert!(gap >= OBJECT_GAP - 1e-6 || apart_y, "{s:?}");
        // Put over the tower's corner: the plate gives the corner up.
        let [tx, ty, tw, td] = tower_rect(bed);
        let over =
            Item { w: 30.0, d: 30.0, pin: Some(0), colours: vec![0, 1], at: Some((DVec2::new(tx + tw * 0.5, ty + td * 0.5), false)) };
        let (t, _) = pack(&[over], 0, bed, true, 0);
        assert!(!t[0]);
    }

    #[test]
    fn outlines_tell_overlapping_objects_from_neighbours() {
        let sq = |x: f64, y: f64, s: f64| {
            hull(
                [DVec2::new(x, y), DVec2::new(x + s, y), DVec2::new(x + s, y + s), DVec2::new(x, y + s), DVec2::new(x + 1.0, y + 1.0)]
                    .into_iter(),
            )
        };
        assert_eq!(sq(0.0, 0.0, 10.0).len(), 4);
        assert!(hulls_overlap(&sq(0.0, 0.0, 10.0), &sq(5.0, 5.0, 10.0), 0.5));
        assert!(!hulls_overlap(&sq(0.0, 0.0, 10.0), &sq(10.2, 0.0, 10.0), 0.5));
        // A round thing's box corner over a square's corner, with room between the two.
        let round: Vec<DVec2> = (0..32).map(|k| DVec2::from_angle(k as f64 / 32.0 * std::f64::consts::TAU) * 10.0).collect();
        assert!(!hulls_overlap(&hull(round.into_iter()), &sq(8.0, 8.0, 10.0), 0.5));
    }

    #[test]
    fn long_things_turn_to_fit_and_kept_ones_stay() {
        let bed = [300.0, 200.0];
        // 250 deep doesn't fit 200 deep; turned it does.
        let (_, s) = pack(&[it(150.0, 250.0, None)], 0, bed, false, 0);
        assert!(s[0].turned && s[0].on_plate);
        let (t, s) = pack(&[it(20.0, 20.0, Some(2)), it(20.0, 20.0, None)], 0, bed, false, 0);
        assert_eq!(t.len(), 3);
        assert_eq!(s[0].plate, 2);
        assert_eq!(s[1].plate, 0);
        // Too big for any plate: it waits beside, flagged.
        let (_, s) = pack(&[it(500.0, 500.0, None)], 0, bed, false, 0);
        assert!(!s[0].on_plate);
    }

    #[test]
    fn the_tower_corner_stays_free() {
        let bed = [340.0, 320.0];
        let items: Vec<Item> = (0..12).map(|_| it(60.0, 60.0, None)).collect();
        let (t, s) = pack(&items, 0, bed, true, 0);
        assert!(t.iter().all(|k| *k));
        // A thing that only fits over the tower's corner takes it.
        let (t2, s2) = pack(&[it(320.0, 300.0, None)], 0, bed, true, 0);
        assert!(s2[0].on_plate && !t2[0]);
        let [tx, ty, tw, td] = tower_rect(bed);
        for a in &s {
            let clear = a.center.x + 30.0 <= tx + 1e-6
                || a.center.x - 30.0 >= tx + tw - 1e-6
                || a.center.y + 30.0 <= ty + 1e-6
                || a.center.y - 30.0 >= ty + td - 1e-6;
            assert!(clear || !a.on_plate, "{a:?}");
        }
    }
}
