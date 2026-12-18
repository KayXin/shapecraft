//! Dashed sketch lines, checked in rendered pixels. Every test returns early where there's no graphics adapter.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Mutex, PoisonError};

use glam::{DVec2, DVec3};
use shapecraft_doc::{Document, Sketch, SketchEntity, SketchPlane};
use shapecraft_render::{Camera, Renderer, Rgba, SceneColors, SceneInput, StandardView, set_line_scale};

/// The line scale is one for the whole process, so one test draws at a time.
static SCALE: Mutex<()> = Mutex::new(());

fn line(a: (f64, f64), b: (f64, f64)) -> SketchEntity {
    SketchEntity::Line { a: a.into(), b: b.into() }
}

/// Which pixels along the middle row (or column) differ from the backdrop by more than half of what the brightest one
/// does. The middle falls between two rows, and a line there can lie more on either: the brighter one counts.
fn lit(
    entities: Vec<SketchEntity>,
    construction: &[u32],
    active: bool,
    camera: &Camera,
    size: (u32, u32),
    column: bool,
    thick: f32,
) -> Option<Vec<bool>> {
    let _one_at_a_time = SCALE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut renderer = Renderer::headless().ok()?;
    let mut doc = Document::new("t");
    let id = doc.alloc_id();
    let mut sketch = Sketch::new(id, "S".into(), SketchPlane::XY, None);
    sketch.entities = entities;
    sketch.construction = construction.iter().copied().collect();
    doc.sketches.push(sketch);
    let scene = SceneInput {
        doc: &doc,
        selection: &[],
        hover: None,
        active_sketch: active.then_some(id),
        plane_tiles: &[],
        overlays: &[],
        colors: SceneColors::default(),
        show_axes: false,
        show_edges: true,
        show_hidden_edges: false,
        show_decals: false,
        grid: None,
        grid_step: None,
        display: Default::default(),
        section: None,
        presentation: false,
        backdrop: Rgba::hex(0x101010),
        shadow: 0.0,
        ghosts: &[],
        tints: &[],
        drawn: &[],
        defined: &[],
        boxing: false,
        bare: false,
    };
    set_line_scale(thick);
    renderer.render(&scene, camera, size).expect("rendered");
    set_line_scale(1.0);
    let (w, h, px) = renderer.read_pixels().expect("pixels");
    let at = |x: u32, y: u32| &px[((y * w + x) * 4) as usize..][..3];
    let off = |x: u32, y: u32| at(x, y).iter().zip(at(0, 0)).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    let row: Vec<u8> = if column {
        (0..h).map(|y| off(w / 2 - 1, y).max(off(w / 2, y))).collect()
    } else {
        (0..w).map(|x| off(x, h / 2 - 1).max(off(x, h / 2))).collect()
    };
    let brightest = row.iter().copied().max().unwrap_or(0);
    assert!(brightest > 40, "nothing drawn: {row:?}");
    Some(row.iter().map(|v| *v > brightest / 2).collect())
}

/// Runs of lit and unlit pixels, the cut-off first and last left out.
fn runs(lit: &[bool]) -> Vec<(bool, usize)> {
    let all: Vec<(bool, usize)> = lit.chunk_by(|a, b| a == b).map(|run| (run[0], run.len())).collect();
    all.get(1..all.len().saturating_sub(1)).unwrap_or(&[]).to_vec()
}

/// Where each run longer than `min` lit pixels starts, one that begins at the very first pixel left out.
fn starts(lit: &[bool], min: usize) -> Vec<usize> {
    let mut at = 0;
    let mut out = Vec::new();
    for run in lit.chunk_by(|a, b| a == b) {
        if run[0] && run.len() > min && at > 0 {
            out.push(at);
        }
        at += run.len();
    }
    out
}

#[test]
fn dashes_keep_their_size_at_every_zoom() {
    for distance in [1.0, 20.0, 400.0] {
        let cam = Camera::standard(StandardView::Top, DVec3::ZERO, distance);
        let Some(px) = lit(vec![line((-1000.0, 0.0), (1000.0, 0.0))], &[0], false, &cam, (800, 100), false, 1.0) else { return };
        let runs = runs(&px);
        assert!(runs.len() > 100, "{distance}: {runs:?}");
        for (on, n) in &runs {
            let ok = if *on { (11..=13).contains(n) || (1..=3).contains(n) } else { (2..=4).contains(n) };
            assert!(ok, "{distance}: {runs:?}");
        }
        // Dash and dot take turns.
        let on: Vec<usize> = runs.iter().filter(|r| r.0).map(|r| r.1).collect();
        assert!(on.windows(2).all(|w| (w[0] > 8) != (w[1] > 8)), "{distance}: {on:?}");
    }
}

/// The pattern starts and ends in the middle of a dash, stretched a little to come out even.
#[test]
fn dashes_start_and_end_alike() {
    let cam = Camera::standard(StandardView::Top, DVec3::ZERO, 100.0);
    for px_long in [300.0, 309.0, 317.0] {
        let half = px_long / 2.0 * cam.world_per_pixel(100.0);
        let Some(px) = lit(vec![line((-half, 0.0), (half, 0.0))], &[0], false, &cam, (800, 100), false, 1.0) else { return };
        let on: Vec<usize> = px.chunk_by(|a, b| a == b).filter(|r| r[0]).map(<[bool]>::len).collect();
        let (first, last) = (on[0], on[on.len() - 1]);
        assert!((5..=8).contains(&first) && first.abs_diff(last) <= 1, "{px_long}: {on:?}");
    }
}

#[test]
fn a_short_line_in_a_large_sketch_is_dashed() {
    // 60 px long, in a sketch that reaches 7 m out.
    let cam = Camera::standard(StandardView::Top, DVec3::ZERO, 100.0);
    let half = 30.0 * cam.world_per_pixel(100.0);
    let far = line((5000.0, 5000.0), (5000.0, 5001.0));
    let Some(px) = lit(vec![line((-half, 0.0), (half, 0.0)), far], &[0], false, &cam, (800, 100), false, 1.0) else { return };
    assert!(starts(&px, 8).len() >= 2, "{:?}", runs(&px));
}

/// The dashes lie on the sketch: farther ones look shorter, as the sketch does, and they don't drift with the view.
#[test]
fn dashes_shorten_with_distance() {
    let cam = Camera { pitch: 0.9, ortho: 0.0, ..Camera::standard(StandardView::Front, DVec3::ZERO, 100.0) };
    // Starting in front of the eye, then behind it.
    for from in [-20.0, -1000.0] {
        let Some(px) = lit(vec![line((0.0, from), (0.0, 60.0))], &[0], false, &cam, (100, 1200), true, 1.0) else { return };
        let s = starts(&px, 4);
        let apart: Vec<usize> = s.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(apart.len() >= 3, "{from}: {s:?}");
        // The far end is up. A dash only a few pixels long can start a pixel or two off (a software renderer rounds its
        // ends differently), so whole stretches of the line are compared, not one gap with the next.
        let mean = |part: &[usize]| part.iter().sum::<usize>() as f64 / part.len() as f64;
        let part = apart.len().div_ceil(4);
        let parts: Vec<f64> = apart.chunks(part).map(mean).collect();
        assert!(parts.windows(2).all(|w| w[0] < w[1]), "{from}: {apart:?}");
        // (A far dash can fall just under the length counted: the gap over it is two.)
        let off = |(i, gap): &(usize, &usize)| (**gap as f64 / parts[i / part] - 1.0).abs() > 0.5;
        assert!(apart.iter().enumerate().filter(off).count() * 10 <= apart.len(), "{from}: {apart:?}");
    }
}

#[test]
fn thick_lines_scale_the_dashes() {
    let cam = Camera::standard(StandardView::Top, DVec3::ZERO, 20.0);
    let Some(px) = lit(vec![line((-1000.0, 0.0), (1000.0, 0.0))], &[0], false, &cam, (800, 100), false, 1.7) else { return };
    let s = starts(&px, 12);
    // 19.1 * 1.7 = 32.5
    assert!(s.len() >= 10 && s.windows(2).all(|w| (31..=34).contains(&(w[1] - w[0]))), "{s:?}");
    assert!(runs(&px).iter().all(|(on, n)| *on || *n >= 4), "{:?}", runs(&px));
}

#[test]
fn other_sketch_lines_stay_solid() {
    let cam = Camera::standard(StandardView::Top, DVec3::ZERO, 20.0);
    let Some(px) = lit(vec![line((-1000.0, 0.0), (1000.0, 0.0))], &[], false, &cam, (800, 100), false, 1.0) else { return };
    assert!(px.iter().all(|on| *on));
}

#[test]
fn a_control_polygon_keeps_its_dashes_at_every_zoom() {
    for distance in [50.0, 150.0] {
        let cam = Camera::standard(StandardView::Top, DVec3::ZERO, distance);
        // The first leg lies on the middle row; the curve has left it well before the middle.
        let poles = [(-40.0, 0.0), (40.0, 0.0), (40.0, 30.0), (-40.0, 30.0)].map(|(x, y)| DVec2::new(x, y)).to_vec();
        let Some(px) = lit(vec![SketchEntity::ControlSpline { poles }], &[], true, &cam, (800, 400), false, 1.0) else { return };
        let runs = runs(&px[350..450]);
        assert!(runs.len() >= 10, "{distance}: {runs:?}");
        assert!(runs.iter().all(|(on, n)| if *on { (3..=5).contains(n) } else { (2..=4).contains(n) }), "{distance}: {runs:?}");
    }
}
