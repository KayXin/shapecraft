//! Body edges from far off, checked in rendered pixels. Returns early where there's no graphics adapter.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use glam::DVec3;
use shapecraft_doc::{Body, Document, ItemId};
use shapecraft_render::{Camera, Renderer, Rgba, SceneColors, SceneInput, StandardView};

struct NoShape;
impl shapecraft_kernel::ShapeData for NoShape {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// A 200 mm square plate facing up, with a 3 mm edge on its left half and a 60 mm one on its right.
fn plate() -> Document {
    let mut m = shapecraft_kernel::Mesh {
        positions: vec![[-100.0, -100.0, 0.0], [100.0, -100.0, 0.0], [100.0, 100.0, 0.0], [-100.0, 100.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
        triangle_faces: vec![0, 0],
        ..Default::default()
    };
    m.edges = vec![vec![[-50.0, -1.5, 0.0], [-50.0, 1.5, 0.0]], vec![[50.0, -30.0, 0.0], [50.0, 30.0, 0.0]]];
    m.edge_ids = vec![0, 1];
    m.edge_faces = vec![[0, 0], [0, 0]];
    let mut doc = Document::new("t");
    doc.bodies.push(Body {
        id: ItemId(1),
        name: "Body 01".into(),
        shape: shapecraft_kernel::Shape::new(NoShape),
        mesh: Arc::new(m),
        visible: true,
        appearance: None,
        face_colors: Vec::new(),
        facets: None,
    });
    doc
}

/// The darkest pixel on each half of the middle rows, against the plate between them: (left, right).
fn edges_at(distance: f64) -> Option<(u8, u8)> {
    let mut renderer = Renderer::headless().ok()?;
    let doc = plate();
    let scene = SceneInput {
        doc: &doc,
        selection: &[],
        hover: None,
        active_sketch: None,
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
    let camera = Camera::standard(StandardView::Top, DVec3::ZERO, distance);
    renderer.render(&scene, &camera, (600, 400)).expect("rendered");
    let (w, h, px) = renderer.read_pixels().expect("pixels");
    let at = |x: u32, y: u32| px[((y * w + x) * 4) as usize];
    let reach = (50.0 / camera.world_per_pixel(f64::from(h))).round() as u32;
    let face = at(w / 2, h / 2);
    assert!(face > 60, "the plate is drawn: {face}");
    let dark =
        |x: u32| (x - 2..=x + 2).flat_map(|x| (h / 2 - 1..=h / 2).map(move |y| (x, y))).map(|(x, y)| face.saturating_sub(at(x, y))).max();
    Some((dark(w / 2 - reach)?, dark(w / 2 + reach)?))
}

/// Edges too small to see as more than specks go from afar, and the rest stay.
#[test]
fn tiny_edges_of_far_off_bodies_are_left_out() {
    let Some((small, large)) = edges_at(150.0) else { return };
    assert!(small > 40 && large > 40, "both up close: {small} {large}");
    let Some((small, large)) = edges_at(2000.0) else { return };
    assert!(small < 10 && large > 25, "only the long one from afar: {small} {large}");
}
