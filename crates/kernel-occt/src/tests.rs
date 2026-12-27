#![allow(clippy::unwrap_used)]

use super::*;
use shapecraft_kernel::SubShape;

fn k() -> OcctKernel {
    OcctKernel::new()
}

fn rect(w: f64, h: f64) -> Vec<DVec3> {
    vec![DVec3::ZERO, DVec3::new(w, 0.0, 0.0), DVec3::new(w, h, 0.0), DVec3::new(0.0, h, 0.0)]
}

#[test]
fn extruded_rectangle_has_exact_volume() {
    let s = k().extrude_polygon(&rect(12.0, 5.0), DVec3::new(0.0, 0.0, 10.0)).unwrap();
    let mp = k().mass_props(&s).unwrap();
    assert!((mp.volume - 600.0).abs() < 1e-6, "{}", mp.volume);
    assert!((mp.centroid - DVec3::new(6.0, 2.5, 5.0)).length() < 1e-6);
}

#[test]
fn subtract_cylinder_from_box() {
    let b = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    let c = k().extrude_circle(DVec3::new(5.0, 5.0, -1.0), 2.0, DVec3::new(0.0, 0.0, 12.0)).unwrap();
    let r = k().boolean(BoolOp::Subtract, &b, &c).unwrap();
    let v = k().mass_props(&r).unwrap().volume;
    let expected = 1000.0 - std::f64::consts::PI * 4.0 * 10.0;
    assert!((v - expected).abs() < 1e-3, "{v} vs {expected}");
    // The hole's seam isn't drawn: 12 box edges + the two rims.
    assert_eq!(k().tessellate(&r, 0.05).unwrap().edges.len(), 14);
}

#[test]
fn fillet_removes_material() {
    let b = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    let f = k().fillet_all_edges(&b, 1.0).unwrap();
    let v = k().mass_props(&f).unwrap().volume;
    assert!(v < 1000.0 && v > 950.0, "{v}");
}

#[test]
fn oversized_fillet_is_an_error_not_a_crash() {
    let b = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    assert!(k().fillet_all_edges(&b, 50.0).is_err());
}

#[test]
fn bad_input_is_rejected() {
    assert!(k().extrude_polygon(&rect(1.0, 1.0)[..2], DVec3::Z).is_err());
    assert!(k().extrude_polygon(&rect(f64::NAN, 1.0), DVec3::Z).is_err());
    assert!(k().make_box(DVec3::ZERO, DVec3::new(1.0, 0.0, 1.0)).is_err());
}

#[test]
fn tessellation_tags_triangles_with_faces() {
    let b = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    let m = k().tessellate(&b, 0.05).unwrap();
    assert_eq!(m.triangle_count(), 12);
    assert_eq!(m.triangle_faces.len(), 12);
    assert_eq!(*m.triangle_faces.iter().max().unwrap(), 5);
    assert_eq!(m.edges.len(), 12);
}

#[test]
fn step_round_trip_keeps_volume() {
    let dir = std::env::temp_dir().join(format!("shapecraft-step-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("box.step");
    let b = k().make_box(DVec3::ZERO, DVec3::new(10.0, 20.0, 30.0)).unwrap();
    k().write_step(&[b], &path).unwrap();
    let back = k().read_step(&path).unwrap();
    assert_eq!(back.len(), 1);
    let v = k().mass_props(&back[0]).unwrap().volume;
    assert!((v - 6000.0).abs() < 1e-6);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn push_pull_top_face() {
    let b = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    let n = k().face_count(&b).unwrap();
    let top = (0..n).find(|&f| k().face_plane(&b, f).unwrap().is_some_and(|p| p.normal.z > 0.99)).unwrap();
    let up = k().extrude_face(&b, top, 5.0).unwrap();
    assert!((k().mass_props(&up).unwrap().volume - 1500.0).abs() < 1e-6);
    let down = k().extrude_face(&b, top, -4.0).unwrap();
    assert!((k().mass_props(&down).unwrap().volume - 600.0).abs() < 1e-6);
}

#[test]
fn fillet_one_edge() {
    let b = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    let m = k().tessellate(&b, 0.1).unwrap();
    let f = k().fillet_edges(&b, &m.edge_ids[..1], 2.0).unwrap();
    let removed = 1000.0 - k().mass_props(&f).unwrap().volume;
    let expected = (4.0 - std::f64::consts::PI) * 10.0; // (r² - πr²/4) · length
    assert!((removed - expected).abs() < 1e-3, "{removed}");
    assert!(k().fillet_edges(&b, &[999], 1.0).is_err());
}

#[test]
fn translate_moves_bounds() {
    let b = k().make_box(DVec3::ZERO, DVec3::ONE).unwrap();
    let m = k().translate(&b, DVec3::new(5.0, 0.0, 0.0)).unwrap();
    assert!((k().bounds(&m).unwrap().min.x - 5.0).abs() < 1e-6);
}

#[test]
fn shell_a_box_open_at_the_top() {
    let b = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    let n = k().face_count(&b).unwrap();
    let top = (0..n).find(|&f| k().face_plane(&b, f).unwrap().is_some_and(|p| p.normal.z > 0.99)).unwrap();
    let s = k().shell(&b, &[top], 1.0).unwrap();
    // Outer 10³ minus the 8 × 8 × 9 cavity.
    assert!((k().mass_props(&s).unwrap().volume - (1000.0 - 576.0)).abs() < 1e-3);
    assert!(k().shell(&b, &[top], 20.0).is_err());
}

#[test]
fn chamfer_one_edge() {
    let b = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    let m = k().tessellate(&b, 0.1).unwrap();
    let c = k().chamfer_edges(&b, &m.edge_ids[..1], 2.0).unwrap();
    assert!((1000.0 - k().mass_props(&c).unwrap().volume - 20.0).abs() < 1e-6);
}

#[test]
fn revolve_rectangle_into_a_tube() {
    // A 1 × 10 strip at radius 4–5 around Z, full turn: π(5² − 4²)·10.
    let pts = [DVec3::new(4.0, 0.0, 0.0), DVec3::new(5.0, 0.0, 0.0), DVec3::new(5.0, 0.0, 10.0), DVec3::new(4.0, 0.0, 10.0)];
    let t = k().revolve_polygon(&pts, Axis::new(DVec3::ZERO, DVec3::Z), std::f64::consts::TAU).unwrap();
    let v = k().mass_props(&t).unwrap().volume;
    assert!((v - std::f64::consts::PI * 9.0 * 10.0).abs() < 1e-3, "{v}");
}

#[test]
fn rotate_and_mirror_keep_volume() {
    let b = k().make_box(DVec3::new(2.0, 0.0, 0.0), DVec3::new(1.0, 2.0, 3.0)).unwrap();
    let r = k().rotate(&b, Axis::new(DVec3::ZERO, DVec3::Z), std::f64::consts::FRAC_PI_2).unwrap();
    let bb = k().bounds(&r).unwrap();
    assert!((bb.max.y - 3.0).abs() < 1e-6 && bb.min.x < -1.9);
    let m = k().mirror(&b, DVec3::ZERO, DVec3::X).unwrap();
    assert!((k().bounds(&m).unwrap().max.x + 2.0).abs() < 1e-6);
    assert!((k().mass_props(&m).unwrap().volume - 6.0).abs() < 1e-9);
}

fn frame() -> PlaneFrame {
    PlaneFrame { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Y }
}

fn rect_lines(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<PlanarCurve> {
    let p = |x, y| DVec3::new(x, y, 0.0);
    vec![
        PlanarCurve::Line { a: p(x0, y0), b: p(x1, y0) },
        PlanarCurve::Line { a: p(x1, y0), b: p(x1, y1) },
        PlanarCurve::Line { a: p(x1, y1), b: p(x0, y1) },
        PlanarCurve::Line { a: p(x0, y1), b: p(x0, y0) },
    ]
}

#[test]
fn a_circle_inside_a_rectangle_makes_a_ring_and_a_disc() {
    let mut curves = rect_lines(0.0, 0.0, 20.0, 10.0);
    curves.push(PlanarCurve::Circle { center: DVec3::new(10.0, 5.0, 0.0), radius: 3.0 });
    let regions = k().planar_regions(frame(), &curves).unwrap();
    assert_eq!(regions.len(), 2);
    let mut areas: Vec<f64> = regions.iter().map(|r| k().mass_props(r).unwrap().area).collect();
    areas.sort_by(f64::total_cmp);
    let disc = std::f64::consts::PI * 9.0;
    assert!((areas[0] - disc).abs() < 1e-6);
    assert!((areas[1] - (200.0 - disc)).abs() < 1e-6);
    // The ring extrudes to a plate with a hole.
    let ring = regions.iter().find(|r| k().mass_props(r).unwrap().area > 100.0).unwrap();
    let v = k().mass_props(&k().prism(ring, DVec3::new(0.0, 0.0, 2.0)).unwrap()).unwrap().volume;
    assert!((v - (200.0 - disc) * 2.0).abs() < 1e-6);
}

#[test]
fn a_flat_face_has_its_own_middle_as_centroid() {
    // A face has no volume; its centroid is the surface's, not the origin (region handles sit there).
    let regions = k().planar_regions(frame(), &rect_lines(10.0, 0.0, 20.0, 15.0)).unwrap();
    let mp = k().mass_props(&regions[0]).unwrap();
    assert!((mp.centroid - DVec3::new(15.0, 7.5, 0.0)).length() < 1e-6, "{:?}", mp.centroid);
}

#[test]
fn overlapping_rectangles_split_into_three_cells_and_open_lines_make_none() {
    let mut curves = rect_lines(0.0, 0.0, 10.0, 10.0);
    curves.extend(rect_lines(5.0, 5.0, 15.0, 15.0));
    assert_eq!(k().planar_regions(frame(), &curves).unwrap().len(), 3);
    let open = vec![PlanarCurve::Line { a: DVec3::ZERO, b: DVec3::X }];
    assert!(k().planar_regions(frame(), &open).unwrap().is_empty());
}

#[test]
fn an_arc_and_a_line_close_a_half_disc() {
    let curves = vec![
        PlanarCurve::Line { a: DVec3::new(-5.0, 0.0, 0.0), b: DVec3::new(5.0, 0.0, 0.0) },
        PlanarCurve::Arc { a: DVec3::new(5.0, 0.0, 0.0), mid: DVec3::new(0.0, 5.0, 0.0), b: DVec3::new(-5.0, 0.0, 0.0) },
    ];
    let r = k().planar_regions(frame(), &curves).unwrap();
    assert_eq!(r.len(), 1);
    assert!((k().mass_props(&r[0]).unwrap().area - std::f64::consts::PI * 12.5).abs() < 1e-6);
}

#[test]
fn measure_faces_edges_and_gaps() {
    let a = k().make_box(DVec3::ZERO, DVec3::new(10.0, 20.0, 30.0)).unwrap();
    let m = k().tessellate(&a, 0.1).unwrap();
    let mut lengths: Vec<f64> = m.edge_ids.iter().map(|e| k().measure(&a, SubShape::Edge(*e)).unwrap().0).collect();
    lengths.sort_by(f64::total_cmp);
    assert!((lengths[0] - 10.0).abs() < 1e-9 && (lengths[11] - 30.0).abs() < 1e-9);
    let (area, _) = k().measure(&a, SubShape::Face(0)).unwrap();
    assert!([200.0, 300.0, 600.0].iter().any(|x| (area - x).abs() < 1e-9));
    let b = k().make_box(DVec3::new(15.0, 0.0, 0.0), DVec3::ONE).unwrap();
    let d = k().distance(&a, SubShape::Whole, &b, SubShape::Whole).unwrap();
    assert!((d.distance - 5.0).abs() < 1e-9);
    assert!(k().measure(&a, SubShape::Edge(99)).is_err());
}

#[test]
fn ellipse_and_closed_spline_regions() {
    let e = vec![PlanarCurve::Ellipse { center: DVec3::ZERO, major: DVec3::X, rx: 5.0, ry: 2.0 }];
    let r = k().planar_regions(frame(), &e).unwrap();
    assert_eq!(r.len(), 1);
    assert!((k().mass_props(&r[0]).unwrap().area - std::f64::consts::PI * 10.0).abs() < 1e-6);
    // A spline from one end of a line to the other closes a region.
    let s = vec![
        PlanarCurve::Line { a: DVec3::new(-5.0, 0.0, 0.0), b: DVec3::new(5.0, 0.0, 0.0) },
        PlanarCurve::Spline {
            points: vec![DVec3::new(5.0, 0.0, 0.0), DVec3::new(2.0, 4.0, 0.0), DVec3::new(-2.0, 3.0, 0.0), DVec3::new(-5.0, 0.0, 0.0)],
        },
    ];
    assert_eq!(k().planar_regions(frame(), &s).unwrap().len(), 1);
}

#[test]
fn scale_uniform_and_per_axis() {
    let a = k().make_box(DVec3::ZERO, DVec3::new(10.0, 10.0, 10.0)).unwrap();
    let b = k().scale(&a, DVec3::ZERO, DVec3::splat(2.0)).unwrap();
    assert!((k().mass_props(&b).unwrap().volume - 8000.0).abs() < 1e-6);
    let c = k().scale(&a, DVec3::splat(5.0), DVec3::new(2.0, 1.0, 0.5)).unwrap();
    let bb = k().bounds(&c).unwrap();
    assert!((bb.min.x + 5.0).abs() < 1e-6 && (bb.max.x - 15.0).abs() < 1e-6 && (bb.max.z - 7.5).abs() < 1e-6);
    assert!(k().scale(&a, DVec3::ZERO, DVec3::new(0.0, 1.0, 1.0)).is_err());
    assert!(k().scale(&a, DVec3::ZERO, DVec3::splat(f64::NAN)).is_err());
}

#[test]
fn offset_a_planar_and_a_curved_face() {
    let a = k().make_box(DVec3::ZERO, DVec3::new(10.0, 10.0, 10.0)).unwrap();
    let top = (0..k().face_count(&a).unwrap()).find(|f| k().face_plane(&a, *f).unwrap().is_some_and(|p| p.normal.z > 0.9)).unwrap();
    let b = k().offset_faces(&a, &[top], 2.0).unwrap();
    assert!((k().mass_props(&b).unwrap().volume - 1200.0).abs() < 1e-3);
    let c = k().offset_faces(&a, &[top], -3.0).unwrap();
    assert!((k().mass_props(&c).unwrap().volume - 700.0).abs() < 1e-3);
    // The side of a cylinder grows its radius.
    let cyl = k().extrude_circle(DVec3::ZERO, 5.0, DVec3::new(0.0, 0.0, 10.0)).unwrap();
    let side = (0..k().face_count(&cyl).unwrap()).find(|f| k().face_plane(&cyl, *f).unwrap().is_none()).unwrap();
    let fat = k().offset_faces(&cyl, &[side], 1.0).unwrap();
    let v = std::f64::consts::PI * 36.0 * 10.0;
    assert!((k().mass_props(&fat).unwrap().volume - v).abs() < 1e-2);
    assert!(k().offset_faces(&a, &[99], 1.0).is_err());
}

#[test]
fn split_a_box_in_two() {
    let a = k().make_box(DVec3::ZERO, DVec3::new(10.0, 10.0, 10.0)).unwrap();
    let parts = k().split_by_plane(&a, DVec3::new(3.0, 0.0, 0.0), DVec3::X).unwrap();
    assert_eq!(parts.len(), 2);
    let mut v: Vec<f64> = parts.iter().map(|p| k().mass_props(p).unwrap().volume).collect();
    v.sort_by(f64::total_cmp);
    assert!((v[0] - 300.0).abs() < 1e-6 && (v[1] - 700.0).abs() < 1e-6);
    assert!(k().split_by_plane(&a, DVec3::new(30.0, 0.0, 0.0), DVec3::X).is_err());
}

fn square_face(z: f64, half: f64) -> Shape {
    let f = PlaneFrame { origin: DVec3::new(0.0, 0.0, z), x: DVec3::X, y: DVec3::Y };
    let c = |x: f64, y: f64| DVec3::new(x, y, z);
    let curves = vec![
        PlanarCurve::Line { a: c(-half, -half), b: c(half, -half) },
        PlanarCurve::Line { a: c(half, -half), b: c(half, half) },
        PlanarCurve::Line { a: c(half, half), b: c(-half, half) },
        PlanarCurve::Line { a: c(-half, half), b: c(-half, -half) },
    ];
    k().planar_regions(f, &curves).unwrap().remove(0)
}

#[test]
fn loft_between_two_squares_is_a_frustum() {
    let s = k().loft(&[square_face(0.0, 5.0), square_face(10.0, 2.5)]).unwrap();
    // Frustum of a square pyramid: h/3 (A1 + A2 + sqrt(A1 A2)).
    let expected = 10.0 / 3.0 * (100.0 + 25.0 + 50.0);
    let v = k().mass_props(&s).unwrap().volume;
    assert!((v - expected).abs() < 1e-3, "{v} vs {expected}");
    assert!(k().loft(&[square_face(0.0, 5.0)]).is_err());
}

#[test]
fn loft_square_to_circle_and_body_face() {
    let f = PlaneFrame { origin: DVec3::new(0.0, 0.0, 8.0), x: DVec3::X, y: DVec3::Y };
    let disc = k().planar_regions(f, &[PlanarCurve::Circle { center: DVec3::new(0.0, 0.0, 8.0), radius: 3.0 }]).unwrap().remove(0);
    let s = k().loft(&[square_face(0.0, 5.0), disc]).unwrap();
    let v = k().mass_props(&s).unwrap().volume;
    assert!(v > std::f64::consts::PI * 9.0 * 8.0 && v < 800.0, "{v}");
    // A body's face works as a profile too.
    let b = k().make_box(DVec3::new(-5.0, -5.0, -4.0), DVec3::new(10.0, 10.0, 4.0)).unwrap();
    let top = (0..k().face_count(&b).unwrap()).find(|&i| k().face_plane(&b, i).unwrap().is_some_and(|p| p.normal.z > 0.9)).unwrap();
    let top = k().face(&b, top).unwrap();
    assert!(k().loft(&[top, square_face(6.0, 2.0)]).is_ok());
}

#[test]
fn sweep_a_disc_along_an_l_path() {
    let disc = k().planar_regions(frame(), &[PlanarCurve::Circle { center: DVec3::ZERO, radius: 1.0 }]).unwrap().remove(0);
    let path_frame = PlaneFrame { origin: DVec3::ZERO, x: DVec3::Z, y: DVec3::X };
    let path = vec![
        PlanarCurve::Line { a: DVec3::ZERO, b: DVec3::new(0.0, 0.0, 10.0) },
        PlanarCurve::Arc {
            a: DVec3::new(0.0, 0.0, 10.0),
            mid: DVec3::new(5.0 - 5.0 * std::f64::consts::FRAC_1_SQRT_2, 0.0, 10.0 + 5.0 * std::f64::consts::FRAC_1_SQRT_2),
            b: DVec3::new(5.0, 0.0, 15.0),
        },
    ];
    let s = k().sweep(&disc, path_frame, &path).unwrap();
    let length = 10.0 + std::f64::consts::PI * 5.0 / 2.0;
    let expected = std::f64::consts::PI * length;
    let v = k().mass_props(&s).unwrap().volume;
    assert!((v - expected).abs() / expected < 1e-3, "{v} vs {expected}");
    let gap = vec![
        PlanarCurve::Line { a: DVec3::ZERO, b: DVec3::Z },
        PlanarCurve::Line { a: DVec3::new(0.0, 0.0, 3.0), b: DVec3::new(0.0, 0.0, 4.0) },
    ];
    assert!(k().sweep(&disc, path_frame, &gap).is_err());
}

#[test]
fn delete_face_closes_a_hole_and_refuses_a_cap() {
    let b = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    let c = k().extrude_circle(DVec3::new(5.0, 5.0, -1.0), 2.0, DVec3::new(0.0, 0.0, 12.0)).unwrap();
    let holed = k().boolean(BoolOp::Subtract, &b, &c).unwrap();
    // The hole's wall is the one curved face; taking it out fills the hole.
    let wall = (0..k().face_count(&holed).unwrap()).find(|&f| k().face_plane(&holed, f).unwrap().is_none()).unwrap();
    let filled = k().remove_faces(&holed, &[wall]).unwrap();
    assert!((k().mass_props(&filled).unwrap().volume - 1000.0).abs() < 1e-3);
    // A cylinder's cap can't be closed over: refused, not handed back unchanged.
    let cyl = k().extrude_circle(DVec3::ZERO, 2.0, DVec3::new(0.0, 0.0, 5.0)).unwrap();
    let cap = (0..k().face_count(&cyl).unwrap()).find(|&f| k().face_plane(&cyl, f).unwrap().is_some()).unwrap();
    assert!(k().remove_faces(&cyl, &[cap]).is_err());
}

#[test]
fn sweep_with_twist_scale_and_orientation() {
    let path_frame = PlaneFrame { origin: DVec3::ZERO, x: DVec3::Z, y: DVec3::X };
    let path = vec![PlanarCurve::Line { a: DVec3::ZERO, b: DVec3::new(0.0, 0.0, 10.0) }];
    let vol = |o: SweepOptions| k().mass_props(&k().sweep_with(&square_face(0.0, 1.0), path_frame, &path, &o).unwrap()).unwrap().volume;
    // A 2 × 2 square: twisting keeps the volume (40); growing to twice the size makes a frustum (10/3 · (4 + 16 + 8)).
    let twisted = vol(SweepOptions { twist: 90.0, ..Default::default() });
    assert!((twisted - 40.0).abs() < 0.5, "{twisted}");
    let grown = vol(SweepOptions { scale: 2.0, ..Default::default() });
    assert!((grown - 280.0 / 3.0).abs() < 0.5, "{grown}");
    let parallel = vol(SweepOptions { parallel: true, round: true, ..Default::default() });
    assert!((parallel - 40.0).abs() < 1e-3, "{parallel}");
    assert!(k().sweep_with(&square_face(0.0, 1.0), path_frame, &path, &SweepOptions { scale: f64::NAN, ..Default::default() }).is_err());
}

#[test]
fn axes_of_edges_and_faces() {
    let c = k().extrude_circle(DVec3::new(1.0, 2.0, 0.0), 3.0, DVec3::new(0.0, 0.0, 5.0)).unwrap();
    let side = (0..k().face_count(&c).unwrap()).find(|&i| k().face_plane(&c, i).unwrap().is_none()).unwrap();
    let ax = k().axis_of(&c, SubShape::Face(side)).unwrap().unwrap();
    assert!(ax.dir.normalize().cross(DVec3::Z).length() < 1e-9);
    assert!((DVec3::new(ax.origin.x, ax.origin.y, 0.0) - DVec3::new(1.0, 2.0, 0.0)).length() < 1e-9);
    let b = k().make_box(DVec3::ZERO, DVec3::splat(2.0)).unwrap();
    let e = k().axis_of(&b, SubShape::Edge(0)).unwrap().unwrap();
    assert!((e.dir.length() - 1.0).abs() < 1e-9 && e.dir.abs().max_element() > 0.999);
    assert!(k().axis_of(&b, SubShape::Edge(9999)).is_err());
}

/// A flat face's axis is its outward normal, on a mirrored body too.
#[test]
fn a_flat_faces_axis_is_its_normal_on_a_mirrored_body() {
    let kernel = k();
    let v = DVec3::new;
    let block = kernel.make_box(v(5.0, 0.0, 0.0), v(40.0, 30.0, 20.0)).unwrap();
    let pocket = kernel.make_box(v(15.0, 10.0, 10.0), v(10.0, 10.0, 20.0)).unwrap();
    let body = kernel.boolean(BoolOp::Subtract, &block, &pocket).unwrap();
    let mirrored = kernel.mirror(&body, DVec3::ZERO, DVec3::X).unwrap();
    let twice = kernel.mirror(&mirrored, DVec3::ZERO, DVec3::Y).unwrap();
    let turned = kernel.rotate(&mirrored, Axis::new(v(3.0, 5.0, 7.0), v(1.0, 2.0, 3.0).normalize()), 0.7).unwrap();
    let corner = kernel.make_box(v(-50.0, -5.0, -5.0), v(15.0, 15.0, 15.0)).unwrap();
    let cut = kernel.boolean(BoolOp::Subtract, &mirrored, &corner).unwrap();
    for (name, shape) in [("body", body), ("mirrored", mirrored), ("twice", twice), ("turned", turned), ("cut", cut)] {
        for face in 0..kernel.face_count(&shape).unwrap() {
            let normal = kernel.face_plane(&shape, face).unwrap().unwrap().normal;
            let axis = kernel.axis_of(&shape, SubShape::Face(face)).unwrap().unwrap();
            assert!((axis.dir - normal).length() < 1e-9, "{name}, face {face}: {:?} vs {normal:?}", axis.dir);
        }
    }
}

#[test]
fn a_box_face_has_four_edges() {
    let b = k().make_box(DVec3::ZERO, DVec3::splat(2.0)).unwrap();
    let e = k().face_edges(&b, 0).unwrap();
    assert_eq!(e.len(), 4);
    assert!(e.iter().all(|i| *i < 12));
    assert!(k().face_edges(&b, 99).is_err());
}

#[test]
fn drafted_extrude_tapers() {
    let sq = square_face(0.0, 5.0);
    let straight = k().mass_props(&k().prism_draft(&sq, DVec3::new(0.0, 0.0, 10.0), 0.0).unwrap()).unwrap().volume;
    assert!((straight - 1000.0).abs() < 1e-3, "{straight}");
    let tapered = k().prism_draft(&sq, DVec3::new(0.0, 0.0, 10.0), 10f64.to_radians()).unwrap();
    let v = k().mass_props(&tapered).unwrap().volume;
    assert!(v < 1000.0 && v > 500.0, "{v}");
    let bb = k().bounds(&tapered).unwrap();
    assert!((bb.max.z - 10.0).abs() < 1e-6 && bb.min.z.abs() < 1e-6, "{bb:?}");
    let down = k().bounds(&k().prism_draft(&sq, DVec3::new(0.0, 0.0, -10.0), 0.0).unwrap()).unwrap();
    assert!((down.min.z + 10.0).abs() < 1e-6, "{:?}", down);
    // A ring keeps its hole.
    let f = PlaneFrame { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Y };
    let c = |x: f64, y: f64| DVec3::new(x, y, 0.0);
    let ring = k()
        .planar_regions(
            f,
            &[
                PlanarCurve::Line { a: c(-5.0, -5.0), b: c(5.0, -5.0) },
                PlanarCurve::Line { a: c(5.0, -5.0), b: c(5.0, 5.0) },
                PlanarCurve::Line { a: c(5.0, 5.0), b: c(-5.0, 5.0) },
                PlanarCurve::Line { a: c(-5.0, 5.0), b: c(-5.0, -5.0) },
                PlanarCurve::Circle { center: DVec3::ZERO, radius: 2.0 },
            ],
        )
        .unwrap()
        .into_iter()
        .max_by(|a, b| k().mass_props(a).unwrap().area.total_cmp(&k().mass_props(b).unwrap().area))
        .unwrap();
    let v = k().mass_props(&k().prism_draft(&ring, DVec3::new(0.0, 0.0, 4.0), 5f64.to_radians()).unwrap()).unwrap().volume;
    assert!(v < 400.0 && v > 300.0, "{v}");
    assert!(k().prism_draft(&sq, DVec3::new(1.0, 0.0, 1.0), 0.1).is_err(), "only straight out");
}

/// An open chain's copy goes to its left for a positive distance and to its right for a negative one, its curves in the
/// chain's order.
#[test]
fn an_open_chain_offsets_to_either_side() {
    let l = vec![
        PlanarCurve::Line { a: DVec3::new(0.0, 10.0, 0.0), b: DVec3::ZERO },
        PlanarCurve::Line { a: DVec3::ZERO, b: DVec3::new(10.0, 0.0, 0.0) },
    ];
    for d in [1.0, -1.0] {
        let o = k().offset_curves(frame(), &l, d).unwrap();
        let n = k().edge_count(&o).unwrap();
        let ends: Vec<_> = (0..n)
            .map(|i| match k().edge_curve(&o, i).unwrap() {
                EdgeCurve::Line { a, b } => (a, b),
                c => panic!("{c:?}"),
            })
            .collect();
        let corner = DVec3::new(d, d, 0.0);
        let want = [(DVec3::new(d, 10.0, 0.0), corner), (corner, DVec3::new(10.0, d, 0.0))];
        assert_eq!(ends.len(), 2, "{d}: {ends:?}");
        assert!(ends.iter().zip(want).all(|(e, w)| e.0.distance(w.0) < 1e-9 && e.1.distance(w.1) < 1e-9), "{d}: {ends:?}");
    }
}

/// The same on a plane that is turned and away from the origin: the side is seen from the plane's own front.
#[test]
fn an_open_chain_offsets_to_either_side_of_a_turned_plane() {
    let f = PlaneFrame { origin: DVec3::new(3.0, -4.0, 5.0), x: DVec3::Z, y: DVec3::new(0.6, 0.8, 0.0) };
    let at = |u: f64, v: f64| f.origin + f.x * u + f.y * v;
    let l = vec![PlanarCurve::Line { a: at(0.0, 10.0), b: at(0.0, 0.0) }, PlanarCurve::Line { a: at(0.0, 0.0), b: at(10.0, 0.0) }];
    for d in [1.0, -1.0] {
        let o = k().offset_curves(f, &l, d).unwrap();
        let first = k().edge_curve(&o, 0).unwrap();
        assert!(
            matches!(first, EdgeCurve::Line { a, b } if a.distance(at(d, 10.0)) < 1e-9 && b.distance(at(d, d)) < 1e-9),
            "{d}: {first:?}"
        );
    }
}

#[test]
fn chain_and_outline_offsets() {
    // An L of two lines, offset 1 to the inside corner: still two lines, joined.
    let l = vec![
        PlanarCurve::Line { a: DVec3::new(0.0, 10.0, 0.0), b: DVec3::ZERO },
        PlanarCurve::Line { a: DVec3::ZERO, b: DVec3::new(10.0, 0.0, 0.0) },
    ];
    let o = k().offset_curves(frame(), &l, 1.0).unwrap();
    let n = k().edge_count(&o).unwrap();
    let curves: Vec<_> = (0..n).map(|i| k().edge_curve(&o, i).unwrap()).collect();
    assert_eq!(n, 2, "{curves:?}");
    assert!(curves.iter().any(|c| matches!(c, EdgeCurve::Line { b, .. } if b.distance(DVec3::new(1.0, 1.0, 0.0)) < 1e-9)), "{curves:?}");
    let sq = square_face(0.0, 5.0);
    let grown = k().offset_face_outline(&sq, 1.0).unwrap();
    assert_eq!(k().edge_count(&grown).unwrap(), 4, "sharp corners: still four sides");
    let lens: f64 = (0..4).map(|i| k().measure(&grown, SubShape::Edge(i)).unwrap().0).sum();
    assert!((lens - 48.0).abs() < 1e-6, "{lens}");
}

/// Many edges asked for at once: each one's curve as when asked for alone, in the order asked, and an error only for
/// an edge that isn't there.
#[test]
fn edge_curves_match_each_edge_alone() {
    let post = k().extrude_circle(DVec3::ZERO, 5.0, DVec3::Z * 20.0).unwrap();
    let slanted = k().split_by_plane(&post, DVec3::new(0.0, 0.0, 10.0), DVec3::new(1.0, 0.0, 2.0)).unwrap().remove(0);
    for shape in [k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap(), slanted] {
        let n = k().edge_count(&shape).unwrap();
        let ids: Vec<u32> = (0..n).rev().chain([n, 0]).collect();
        let together = k().edge_curves(&shape, &ids, None);
        assert_eq!(together.len(), ids.len());
        for (id, curve) in ids.iter().zip(together) {
            assert_eq!(curve.ok(), k().edge_curve(&shape, *id).ok(), "edge {id} of {n}");
        }
        assert!(k().edge_curves(&shape, &[], None).is_empty());
    }
}

#[test]
fn non_uniform_scale_remeshes() {
    let b = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    let _ = k().tessellate(&b, 0.02).unwrap();
    let s = k().scale(&b, DVec3::ZERO, DVec3::new(2.0, 1.0, 1.0)).unwrap();
    let m = k().tessellate(&s, 0.02).unwrap();
    let xmax = m.positions.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
    assert!((xmax - 20.0).abs() < 1e-3, "display mesh follows the stretch: {xmax}");
}

#[test]
fn front_view_shows_a_hole_as_hidden_lines() {
    let b = k().make_box(DVec3::ZERO, DVec3::new(20.0, 10.0, 5.0)).unwrap();
    let front = ViewFrame { origin: DVec3::ZERO, toward: DVec3::new(0.0, -1.0, 0.0), x: DVec3::X };
    let lines = k().hidden_lines(std::slice::from_ref(&b), front, 0.05).unwrap();
    assert!(lines.iter().any(|l| !l.hidden));
    let (lo, hi) = lines
        .iter()
        .flat_map(|l| l.points.iter())
        .fold((shapecraft_kernel::DVec2::splat(f64::MAX), shapecraft_kernel::DVec2::splat(f64::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
    assert!((hi - lo - shapecraft_kernel::DVec2::new(20.0, 5.0)).length() < 1e-6, "{lo} {hi}");
    let hole = k().extrude_circle(DVec3::new(10.0, 5.0, -1.0), 2.0, DVec3::new(0.0, 0.0, 7.0)).unwrap();
    let holed = k().boolean(BoolOp::Subtract, &b, &hole).unwrap();
    // The hole's two sides show up dashed, at x = 8 and 12.
    let hidden: Vec<_> = k().hidden_lines(&[holed], front, 0.05).unwrap().into_iter().filter(|l| l.hidden).collect();
    for x in [8.0, 12.0] {
        assert!(hidden.iter().any(|l| l.points.iter().all(|p| (p.x - x).abs() < 1e-6)), "no dashed line at x = {x}: {hidden:?}");
    }
}

/// A shape described as a B-rep and rebuilt keeps its volume and stays one valid solid (curved faces, seams,
/// degenerate apex edges, left-handed frames).
#[test]
fn a_lemon_torus_keeps_its_signed_radius_and_surface_parameters() {
    use shapecraft_kernel::DVec2;
    use shapecraft_kernel::brep::{BodyKind, Brep, Curve, Edge, Face, Fin, Nurbs, Surface};
    // An exact rectangular patch, drawn here from the published torus equation, not from an imported file.
    // Its area integral is minor * (major * dv + minor * (sin(v1)-sin(v0))) * du.
    let (major, minor) = (-2.0, 5.0);
    let du = std::f64::consts::FRAC_PI_2;
    let v: f64 = 0.7;
    let uv = [DVec2::new(0.0, -v), DVec2::new(du, -v), DVec2::new(du, v), DVec2::new(0.0, v)];
    let point = |p: DVec2| DVec3::new((major + minor * p.y.cos()) * p.x.cos(), (major + minor * p.y.cos()) * p.x.sin(), minor * p.y.sin());
    let mut b = Brep {
        kind: BodyKind::Sheet,
        surfaces: vec![Surface::Torus { center: DVec3::ZERO, axis: DVec3::Z, x: DVec3::X, major, minor }],
        vertices: uv.iter().copied().map(point).collect(),
        ..Brep::default()
    };
    for i in 0..4 {
        b.curves.push(Curve::OnSurface {
            surface: 0,
            uv: Nurbs {
                degree: 1,
                poles: vec![uv[i], uv[(i + 1) % 4]],
                weights: None,
                knots: vec![0.0, 1.0],
                mults: vec![2, 2],
                periodic: false,
            },
        });
        b.edges.push(Edge { curve: Some(i), reversed: false, start: Some(i), end: Some((i + 1) % 4), tolerance: None });
    }
    b.faces.push(Face {
        surface: 0,
        flip: false,
        loops: vec![(0..4).map(|i| Fin { edge: i, forward: true, pcurve: Some(i) }).collect()],
        color: None,
    });
    b.shells.push(vec![0]);
    let kernel = k();
    let shape = kernel.from_brep(&b).unwrap();
    let area = minor * (major * (2.0 * v) + minor * (2.0 * v.sin())) * du;
    assert!((kernel.mass_props(&shape).unwrap().area - area).abs() < 1e-5);
    let mesh = kernel.tessellate(&shape, 0.02).unwrap();
    assert!(!mesh.indices.is_empty());
    let back = kernel.to_brep(&shape).unwrap().remove(0);
    assert!(
        back.surfaces
            .iter()
            .any(|s| matches!(s, Surface::Torus { major: r, minor: t, .. } if (*r-major).abs()<1e-9 && (*t-minor).abs()<1e-9))
    );
    let rebuilt = kernel.from_brep(&back).unwrap();
    assert!((kernel.mass_props(&rebuilt).unwrap().area - area).abs() < 1e-5);
    for major in [0.0, -minor, -minor - 1.0] {
        b.surfaces[0] = Surface::Torus { center: DVec3::ZERO, axis: DVec3::Z, x: DVec3::X, major, minor };
        assert!(kernel.from_brep(&b).is_err());
    }
}

/// A ring thicker than its hole crosses itself on its axis. A face there is the small cap inside its edge, not the rest
/// of the ring: the dimple at the bottom of a drilled hole came in as a ball around it.
#[test]
fn a_cap_at_the_pole_of_a_self_crossing_ring_stays_small() {
    use shapecraft_kernel::brep::*;
    let kernel = k();
    let (minor, r) = (5.0f64, 0.5f64);
    for major in [2.0f64, -2.0] {
        // The height of the cap at a distance from the axis: a dimple on the outer part, a tip on the inner.
        let top = |d: f64| (minor * minor - (major - d).powi(2)).sqrt();
        let circle = |z: f64| Curve::Circle { center: DVec3::Z * z, normal: DVec3::Z, x: DVec3::X, radius: r };
        let rim = |edge, forward| vec![Fin { edge, forward, pcurve: None }];
        let face = |surface, loops| Face { surface, flip: false, loops, color: None };
        let edge = |c| Edge { curve: Some(c), reversed: false, start: None, end: None, tolerance: None };
        let rod = Brep {
            kind: BodyKind::Solid,
            surfaces: vec![
                Surface::Torus { center: DVec3::ZERO, axis: DVec3::Z, x: DVec3::X, major, minor },
                Surface::Cylinder { origin: DVec3::ZERO, axis: DVec3::Z, x: DVec3::X, radius: r },
                Surface::Plane { origin: DVec3::ZERO, normal: -DVec3::Z, x: DVec3::X },
            ],
            curves: vec![circle(top(r)), circle(0.0)],
            edges: vec![edge(0), edge(1)],
            faces: vec![face(0, vec![rim(0, true)]), face(1, vec![rim(0, false), rim(1, true)]), face(2, vec![rim(1, false)])],
            shells: vec![vec![0, 1, 2]],
            ..Brep::default()
        };
        let n = 2000;
        let volume: f64 =
            (0..n).map(|i| (f64::from(i) + 0.5) * r / f64::from(n)).map(|d| std::f64::consts::TAU * d * top(d) * r / f64::from(n)).sum();
        let shape = kernel.from_brep(&rod).unwrap();
        for _ in 0..2 {
            let shape = kernel.from_brep(&kernel.to_brep(&shape).unwrap().remove(0)).unwrap();
            let found = kernel.mass_props(&shape).unwrap().volume;
            assert!((found - volume).abs() < 1e-5, "{major}: {found} for {volume}");
            let (lo, hi) = kernel.tessellate(&shape, 0.02).unwrap().bounds().unwrap();
            assert!(lo[2] > -1e-4 && f64::from(hi[2]) < top(r).max(top(0.0)) + 1e-4, "{major}: {lo:?} {hi:?}");
        }
        let found = kernel.mass_props(&shape).unwrap().volume;
        assert!((found - volume).abs() < 1e-5, "{major}: {found} for {volume}");
        // Out to a STEP file and back, the surface written as its arc; then as the whole circle (older files) and as a
        // plain ring (other programs), where only the corners of the face tell which side of the axis is meant.
        let path = std::env::temp_dir().join(format!("sc-step-cap-{}-{major}.step", std::process::id()));
        kernel.write_step(std::slice::from_ref(&shape), &path).unwrap();
        let ours = std::fs::read_to_string(&path).unwrap();
        let at = ours.find("SURFACE_OF_REVOLUTION('',#").unwrap();
        let (head, rest) = ours.split_at(at);
        let rest = &rest[rest.find(';').unwrap()..];
        let axes = |x: f64, n: &str| {
            format!(
                "#90002 = AXIS2_PLACEMENT_3D('',#90003,#90004,#90005);\n#90003 = CARTESIAN_POINT('',({x:?},0.,0.));\n\
                 #90004 = DIRECTION('',({n}));\n#90005 = DIRECTION('',(1.,0.,0.));\n"
            )
        };
        let more = |text: String, extra: String| {
            let end = text.rfind("ENDSEC;").unwrap();
            format!("{}{extra}{}", &text[..end], &text[end..])
        };
        let circle = more(
            format!("{head}SURFACE_OF_REVOLUTION('',#90001,#90006){rest}"),
            format!(
                "#90001 = CIRCLE('',#90002,5.);\n{}#90006 = AXIS1_PLACEMENT('',#90007,#90008);\n\
                 #90007 = CARTESIAN_POINT('',(0.,0.,0.));\n#90008 = DIRECTION('',(0.,0.,1.));\n",
                axes(major, "0.,-1.,0.")
            ),
        );
        let mut files = vec![ours.clone(), circle];
        if major > 0.0 {
            files.push(more(format!("{head}TOROIDAL_SURFACE('',#90002,2.,5.){rest}"), axes(0.0, "0.,0.,1.")));
        }
        for (i, text) in files.iter().enumerate() {
            std::fs::write(&path, text).unwrap();
            let back = kernel.read_step(&path).unwrap();
            assert_eq!(back.len(), 1);
            let found = kernel.mass_props(&back[0]).unwrap().volume;
            assert!((found - volume).abs() < 1e-5, "{major}, file {i}: {found} for {volume}");
            let (lo, hi) = kernel.tessellate(&back[0], 0.02).unwrap().bounds().unwrap();
            assert!(lo[2] > -1e-4 && f64::from(hi[2]) < top(r).max(top(0.0)) + 1e-4, "{major}, file {i}: {lo:?} {hi:?}");
        }
        let _ = std::fs::remove_file(&path);
    }
}

/// A rod's end rounded by more than the flat it leaves: the round lies on a ring that crosses itself, but between two
/// rims, away from the axis. It goes round once after a STEP file, not twice.
#[test]
fn a_round_bigger_than_the_flat_it_leaves_survives_step() {
    use shapecraft_kernel::brep::*;
    let kernel = k();
    let (major, minor, long) = (0.2f64, 0.25f64, 3.0f64);
    // Along x, the wide rim drawn the other way round, as rims often are.
    let (along, up) = (DVec3::new(1.0, -1.9e-16, -1.2e-16), DVec3::Z);
    let circle = |z: f64, radius: f64, normal: DVec3| Curve::Circle { center: DVec3::X * z, normal, x: up, radius };
    let rim = |edge, forward| vec![Fin { edge, forward, pcurve: None }];
    let face = |surface, loops| Face { surface, flip: false, loops, color: None };
    let edge = |c| Edge { curve: Some(c), reversed: false, start: None, end: None, tolerance: None };
    let rod = Brep {
        kind: BodyKind::Solid,
        surfaces: vec![
            Surface::Torus { center: DVec3::X * long, axis: along, x: up, major, minor },
            Surface::Cylinder { origin: DVec3::ZERO, axis: along, x: up, radius: major + minor },
            Surface::Plane { origin: DVec3::ZERO, normal: -along, x: up },
            Surface::Plane { origin: DVec3::X * (long + minor), normal: along, x: up },
        ],
        curves: vec![circle(long + minor, major, along), circle(long, major + minor, -along), circle(0.0, major + minor, along)],
        edges: vec![edge(0), edge(1), edge(2)],
        faces: vec![
            face(0, vec![rim(1, false), rim(0, false)]),
            face(1, vec![rim(2, true), rim(1, true)]),
            face(2, vec![rim(2, false)]),
            face(3, vec![rim(0, true)]),
        ],
        shells: vec![vec![0, 1, 2, 3]],
        ..Brep::default()
    };
    let pi = std::f64::consts::PI;
    let round = 2.0 * pi * minor * (major * pi / 2.0 + minor);
    let area = round + 2.0 * pi * (major + minor) * long + pi * (major + minor).powi(2) + pi * major * major;
    let shape = kernel.from_brep(&rod).unwrap();
    let found = kernel.mass_props(&shape).unwrap();
    assert!((found.area - area).abs() < 1e-5, "{} for {area}", found.area);
    let path = std::env::temp_dir().join(format!("sc-step-round-{}.step", std::process::id()));
    kernel.write_step(std::slice::from_ref(&shape), &path).unwrap();
    // As other programs write it: a quarter arc, ending at the rims, turned round the axis.
    let text = std::fs::read_to_string(&path).unwrap();
    let at = ["SURFACE_OF_REVOLUTION(", "TOROIDAL_SURFACE("].iter().find_map(|s| text.find(s)).unwrap();
    let rest = at + text[at..].find(';').unwrap();
    let end = text.rfind("ENDSEC;").unwrap();
    let arc = format!(
        "#90001 = ( BOUNDED_CURVE() B_SPLINE_CURVE(2,(#90002,#90003,#90004),.UNSPECIFIED.,.F.,.F.) \
         B_SPLINE_CURVE_WITH_KNOTS((3,3),(0.,1.),.PIECEWISE_BEZIER_KNOTS.) CURVE() GEOMETRIC_REPRESENTATION_ITEM() \
         RATIONAL_B_SPLINE_CURVE((1.,{:?},1.)) REPRESENTATION_ITEM('') );\n\
         #90002 = CARTESIAN_POINT('',(3.,0.,0.45));\n#90003 = CARTESIAN_POINT('',(3.25,0.,0.45));\n\
         #90004 = CARTESIAN_POINT('',(3.25,0.,0.2));\n#90005 = AXIS1_PLACEMENT('',#90006,#90007);\n\
         #90006 = CARTESIAN_POINT('',(3.,0.,0.));\n#90007 = DIRECTION('',(1.,0.,0.));\n",
        std::f64::consts::FRAC_1_SQRT_2
    );
    let turned = format!("{}SURFACE_OF_REVOLUTION('',#90001,#90005){}{arc}{}", &text[..at], &text[rest..end], &text[end..]);
    std::fs::write(&path, turned).unwrap();
    let back = kernel.read_step(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let again = kernel.mass_props(&back[0]).unwrap();
    assert!((again.area - area).abs() < 1e-5, "{} for {area}", again.area);
    assert!((again.volume - found.volume).abs() < 1e-6, "{} for {}", again.volume, found.volume);
}

/// A rim in two halves on one closed curve: one of them runs over the place where the curve starts.
#[test]
fn half_a_ring_can_run_over_its_start() {
    use shapecraft_kernel::brep::*;
    let kernel = k();
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let corners = [(1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (-1.0, 1.0), (-1.0, 0.0), (-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (1.0, 0.0)];
    let top = Curve::BSpline(Nurbs {
        degree: 2,
        poles: corners.iter().map(|(x, y)| DVec3::new(*x, *y, 1.0)).collect(),
        weights: Some((0..9).map(|i| if i % 2 == 0 { 1.0 } else { half }).collect()),
        knots: vec![0.0, 1.0, 2.0, 3.0, 4.0],
        mults: vec![3, 2, 2, 2, 3],
        periodic: false,
    });
    let fin = |edge, forward| Fin { edge, forward, pcurve: None };
    let face = |surface, loops| Face { surface, flip: false, loops, color: None };
    let edge = |curve, start, end| Edge { curve: Some(curve), reversed: false, start, end, tolerance: None };
    let rod = Brep {
        kind: BodyKind::Solid,
        surfaces: vec![
            Surface::Cylinder { origin: DVec3::ZERO, axis: DVec3::Z, x: DVec3::X, radius: 1.0 },
            Surface::Plane { origin: DVec3::Z, normal: DVec3::Z, x: DVec3::X },
            Surface::Plane { origin: DVec3::ZERO, normal: -DVec3::Z, x: DVec3::X },
        ],
        curves: vec![top, Curve::Circle { center: DVec3::ZERO, normal: DVec3::Z, x: DVec3::X, radius: 1.0 }],
        vertices: vec![DVec3::new(0.0, 1.0, 1.0), DVec3::new(0.0, -1.0, 1.0)],
        edges: vec![edge(0, Some(0), Some(1)), edge(0, Some(1), Some(0)), edge(1, None, None)],
        faces: vec![
            face(0, vec![vec![fin(1, false), fin(0, false)], vec![fin(2, true)]]),
            face(1, vec![vec![fin(0, true), fin(1, true)]]),
            face(2, vec![vec![fin(2, false)]]),
        ],
        shells: vec![vec![0, 1, 2]],
    };
    let shape = kernel.from_brep(&rod).unwrap();
    let props = kernel.mass_props(&shape).unwrap();
    assert!((props.volume - std::f64::consts::PI).abs() < 5e-3, "{}", props.volume);
    assert!((props.area - 4.0 * std::f64::consts::PI).abs() < 5e-3, "{}", props.area);
}

#[test]
fn unused_offset_of_a_creased_surface_does_not_block_a_solid() {
    use shapecraft_kernel::brep::{NurbsSurface, Surface};
    let kernel = k();
    let solid = kernel.make_box(DVec3::ZERO, DVec3::splat(4.0)).unwrap();
    let mut brep = kernel.to_brep(&solid).unwrap().remove(0);
    let mut poles = Vec::new();
    // Two quadratic patches meet with a sharp crease at u = 0.5.
    for (x, z) in [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (3.0, 1.0), (4.0, 2.0)] {
        for y in [0.0, 1.0] {
            poles.push(DVec3::new(x, y, z));
        }
    }
    let basis = brep.surfaces.len();
    brep.surfaces.push(Surface::BSpline(NurbsSurface {
        u_degree: 2,
        v_degree: 1,
        nu: 5,
        nv: 2,
        poles,
        weights: None,
        u_knots: vec![0.0, 0.5, 1.0],
        u_mults: vec![3, 2, 3],
        v_knots: vec![0.0, 1.0],
        v_mults: vec![2, 2],
        u_periodic: false,
        v_periodic: false,
    }));
    brep.surfaces.push(Surface::Offset { basis, distance: 0.25 });
    let rebuilt = kernel.from_brep(&brep).unwrap();
    assert!((kernel.mass_props(&rebuilt).unwrap().volume - 64.0).abs() < 1e-8);
    // A used offset of the crease is built too (each side by its own normal, as the files' own app shows such
    // bodies), and doesn't fail the solid.
    brep.faces[0].surface = basis + 1;
    let _ = kernel.from_brep(&brep);
}

#[test]
fn used_offset_accepts_smooth_rational_joins_and_creases() {
    use shapecraft_kernel::DVec2;
    use shapecraft_kernel::brep::{BodyKind, Brep, Curve, Edge, Face, Fin, Nurbs, NurbsSurface, Surface};
    // Two rational quarter circles form a smooth half-cylinder, but the
    // double quadratic knot declares only C0 continuity.
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let arc = [(1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (-1.0, 1.0), (-1.0, 0.0)];
    let mut poles = Vec::new();
    for z in [0.0, 2.0] {
        poles.extend(arc.iter().map(|&(x, y)| DVec3::new(x, y, z)));
    }
    let basis = NurbsSurface {
        u_degree: 1,
        v_degree: 2,
        nu: 2,
        nv: 5,
        poles,
        weights: Some(vec![1.0, q, 1.0, q, 1.0, 1.0, q, 1.0, q, 1.0]),
        u_knots: vec![0.0, 1.0],
        u_mults: vec![2, 2],
        v_knots: vec![0.0, 0.5, 1.0],
        v_mults: vec![3, 2, 3],
        u_periodic: false,
        v_periodic: false,
    };
    let uv = [DVec2::new(0.0, 0.0), DVec2::new(1.0, 0.0), DVec2::new(1.0, 1.0), DVec2::new(0.0, 1.0)];
    let points = [DVec3::new(0.75, 0.0, 0.0), DVec3::new(0.75, 0.0, 2.0), DVec3::new(-0.75, 0.0, 2.0), DVec3::new(-0.75, 0.0, 0.0)];
    let mut b = Brep {
        kind: BodyKind::Sheet,
        surfaces: vec![Surface::BSpline(basis), Surface::Offset { basis: 0, distance: 0.25 }],
        vertices: points.to_vec(),
        ..Brep::default()
    };
    for i in 0..4 {
        b.curves.push(Curve::OnSurface {
            surface: 1,
            uv: Nurbs {
                degree: 1,
                poles: vec![uv[i], uv[(i + 1) % 4]],
                weights: None,
                knots: vec![0.0, 1.0],
                mults: vec![2, 2],
                periodic: false,
            },
        });
        b.edges.push(Edge { curve: Some(i), reversed: false, start: Some(i), end: Some((i + 1) % 4), tolerance: None });
    }
    b.faces.push(Face {
        surface: 1,
        flip: false,
        loops: vec![(0..4).map(|i| Fin { edge: i, forward: true, pcurve: Some(i) }).collect()],
        color: None,
    });
    b.shells.push(vec![0]);
    let kernel = k();
    let shape = kernel.from_brep(&b).unwrap();
    let area = kernel.mass_props(&shape).unwrap().area;
    // OCCT mass integration is approximate for this offset surface.
    assert!((area - 1.5 * std::f64::consts::PI).abs() < 0.005, "{area}");
    assert!(!kernel.tessellate(&shape, 0.02).unwrap().indices.is_empty());
    // Keep an independent translated case: the continuity test must not lose
    // its ability to detect the same crease far from the global origin.
    let mut translated = b.clone();
    let shift = DVec3::new(1.0e10, -1.0e10, 1.0e10);
    for p in &mut translated.vertices {
        *p += shift;
    }
    if let Surface::BSpline(ref mut n) = translated.surfaces[0] {
        for p in &mut n.poles {
            *p += shift;
        }
    }
    kernel.from_brep(&translated).unwrap();
    // With a real (small) crease the face still comes in, about as large.
    for model in [&mut b, &mut translated] {
        if let Surface::BSpline(ref mut n) = model.surfaces[0] {
            n.poles[3].y += 0.001;
        }
        let creased = kernel.from_brep(model).unwrap();
        let a = kernel.mass_props(&creased).unwrap().area;
        assert!((a - area).abs() < 0.01 * area, "{a} against {area}");
    }
}

/// The same, with the line's own direction running through several Bézier segments — the case a real
/// sweep hits: the profile is carried on by a straight piece (a C0 knot of full multiplicity in U, here with a
/// sliver span beside it, as the file had), while the sweep direction has knots of its own (C1, so they don't
/// count). The offset's normal carries on, so the face comes in; with a real crease too, also far from the
/// origin.
#[test]
fn used_offset_accepts_a_sweep_whose_line_runs_through_several_segments() {
    use shapecraft_kernel::DVec2;
    use shapecraft_kernel::brep::{BodyKind, Brep, Curve, Edge, Face, Fin, Nurbs, NurbsSurface, Surface};
    let q = std::f64::consts::FRAC_1_SQRT_2;
    // A quarter arc in x–z, split at mid (two pieces, tangent-continuous: the poles stay collinear), swept along
    // a path in y–z whose own direction has interior knots. 5 poles in U: the arc's two pieces share the middle.
    let profile = [
        DVec3::new(1.0, 0.0, 0.0),
        DVec3::new(1.0, 0.0, 0.5),
        DVec3::new(0.75, 0.0, 0.75),
        DVec3::new(0.5, 0.0, 1.0),
        DVec3::new(0.0, 0.0, 1.0),
    ];
    let path = [(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (2.0, 0.0), (3.0, 1.0)];
    let mut poles = Vec::new();
    for p in &profile {
        for (y, z) in path {
            poles.push(*p + DVec3::new(0.0, y, z));
        }
    }
    let basis = NurbsSurface {
        u_degree: 2,
        v_degree: 2,
        nu: 5,
        nv: 5,
        poles,
        weights: None,
        // U: a sliver span by the start, then the join of the arc's two pieces at C0 (multiplicity == degree).
        u_knots: vec![0.0, 0.4, 1.0],
        u_mults: vec![3, 2, 3],
        // V: the path's own knots, C1 (multiplicity < degree): none of them is a join to prove.
        v_knots: vec![0.0, 0.25, 0.6, 1.0],
        v_mults: vec![3, 1, 1, 3],
        u_periodic: false,
        v_periodic: false,
    };
    // The face sits on the far half of the sweep, clear of the join's line (a real file splits its faces at
    // it), with the vertices at the offset surface's own corners.
    let uv = [DVec2::new(0.5, 0.0), DVec2::new(1.0, 0.0), DVec2::new(1.0, 1.0), DVec2::new(0.5, 1.0)];
    let d = 0.25;
    let points = [
        DVec3::new(0.514413, 0.0, 0.622956),
        DVec3::new(0.0, 0.0, 0.75),
        DVec3::new(0.0, 3.17678, 1.82322),
        DVec3::new(0.547014, 3.15779, 1.6686),
    ];
    let mut b = Brep {
        kind: BodyKind::Sheet,
        surfaces: vec![Surface::BSpline(basis), Surface::Offset { basis: 0, distance: d }],
        vertices: points.to_vec(),
        ..Brep::default()
    };
    for i in 0..4 {
        b.curves.push(Curve::OnSurface {
            surface: 1,
            uv: Nurbs {
                degree: 1,
                poles: vec![uv[i], uv[(i + 1) % 4]],
                weights: None,
                knots: vec![0.0, 1.0],
                mults: vec![2, 2],
                periodic: false,
            },
        });
        b.edges.push(Edge { curve: Some(i), reversed: false, start: Some(i), end: Some((i + 1) % 4), tolerance: None });
    }
    b.faces.push(Face {
        surface: 1,
        flip: false,
        loops: vec![(0..4).map(|i| Fin { edge: i, forward: true, pcurve: Some(i) }).collect()],
        color: None,
    });
    b.shells.push(vec![0]);
    let kernel = k();
    let shape = kernel.from_brep(&b).unwrap();
    assert!(kernel.mass_props(&shape).unwrap().area > 1.0);
    assert!(!kernel.tessellate(&shape, 0.02).unwrap().indices.is_empty());
    // The arc's two pieces stop being collinear: a crease along the whole join. It still comes in at the original
    // position; 1e10 away it may fail cleanly (an edge can't be laid on the offset that far out), never crash.
    for shift in [DVec3::new(0.0, 0.0, 0.0), DVec3::new(1.0e10, -1.0e10, 1.0e10)] {
        let mut c = b.clone();
        if let Surface::BSpline(ref mut n) = c.surfaces[0] {
            for p in &mut n.poles {
                *p += shift;
            }
            // Break the collinearity of the arc's two pieces at the join: the join's left neighbour is U pole
            // column 1 (flat 5..10), and tipping it alone turns the left tangent off the right one.
            for b in 0..5 {
                n.poles[5 + b].y -= 0.001;
            }
        }
        match kernel.from_brep(&c) {
            Ok(creased) => assert!(kernel.mass_props(&creased).unwrap().area > 1.0),
            Err(e) => assert!(shift != DVec3::ZERO, "{e}"),
        }
    }
}

/// A swept arc carried on by a straight piece keeps a knot of full multiplicity where the path's speed changes: the
/// surface is smooth there (OCCT calls it C0), so a face on its offset comes in; with a real crease it comes in too.
#[test]
fn used_offset_accepts_a_sweep_that_changes_speed_at_a_full_knot() {
    use shapecraft_kernel::DVec2;
    use shapecraft_kernel::brep::{BodyKind, Brep, Curve, Edge, Face, Fin, Nurbs, NurbsSurface, Surface};
    let q = std::f64::consts::FRAC_1_SQRT_2;
    // A quarter arc in x–z, moved along a path in y–z: straight for the first tenth of its parameter, then a curve.
    let profile = [(DVec3::new(1.0, 0.0, 0.0), 1.0), (DVec3::new(1.0, 0.0, 1.0), q), (DVec3::new(0.0, 0.0, 1.0), 1.0)];
    let path = [(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (2.0, 0.0), (3.0, 1.0)];
    let mut poles = Vec::new();
    let mut weights = Vec::new();
    for (p, w) in profile {
        for (y, z) in path {
            poles.push(p + DVec3::new(0.0, y, z));
            weights.push(w);
        }
    }
    let basis = NurbsSurface {
        u_degree: 2,
        v_degree: 2,
        nu: 3,
        nv: 5,
        poles,
        weights: Some(weights),
        u_knots: vec![0.0, 1.0],
        u_mults: vec![3, 3],
        v_knots: vec![0.0, 0.1, 1.0],
        v_mults: vec![3, 2, 3],
        u_periodic: false,
        v_periodic: false,
    };
    // The face sits on the far half of the sweep, clear of the join's line (a real file splits its faces at
    // it), with the vertices at the offset surface's own corners.
    let uv = [DVec2::new(0.5, 0.0), DVec2::new(1.0, 0.0), DVec2::new(1.0, 1.0), DVec2::new(0.5, 1.0)];
    let d = 0.25;
    let points = [
        DVec3::new(0.514413, 0.0, 0.622956),
        DVec3::new(0.0, 0.0, 0.75),
        DVec3::new(0.0, 3.17678, 1.82322),
        DVec3::new(0.547014, 3.15779, 1.6686),
    ];
    let mut b = Brep {
        kind: BodyKind::Sheet,
        surfaces: vec![Surface::BSpline(basis), Surface::Offset { basis: 0, distance: d }],
        vertices: points.to_vec(),
        ..Brep::default()
    };
    for i in 0..4 {
        b.curves.push(Curve::OnSurface {
            surface: 1,
            uv: Nurbs {
                degree: 1,
                poles: vec![uv[i], uv[(i + 1) % 4]],
                weights: None,
                knots: vec![0.0, 1.0],
                mults: vec![2, 2],
                periodic: false,
            },
        });
        b.edges.push(Edge { curve: Some(i), reversed: false, start: Some(i), end: Some((i + 1) % 4), tolerance: None });
    }
    b.faces.push(Face {
        surface: 1,
        flip: false,
        loops: vec![(0..4).map(|i| Fin { edge: i, forward: true, pcurve: Some(i) }).collect()],
        color: None,
    });
    b.shells.push(vec![0]);
    let kernel = k();
    let shape = kernel.from_brep(&b).unwrap();
    assert!(kernel.mass_props(&shape).unwrap().area > 1.0);
    assert!(!kernel.tessellate(&shape, 0.02).unwrap().indices.is_empty());
    // The path turns a little at the knot: a crease along the whole arc.
    if let Surface::BSpline(ref mut n) = b.surfaces[0] {
        for row in 0..3 {
            n.poles[row * 5 + 3].z += 0.001;
        }
    }
    // With a crease the face still comes in.
    let creased = kernel.from_brep(&b).unwrap();
    assert!(kernel.mass_props(&creased).unwrap().area > 1.0);
}

/// Faces painted their own colour go out in a STEP file and come back on the same faces (told apart by which way
/// they face), beside the part's own colour.
#[test]
fn step_keeps_colours_set_on_single_faces() {
    let k = k();
    let block = k.extrude_polygon(&rect(20.0, 10.0), DVec3::new(0.0, 0.0, 8.0)).unwrap();
    let normal = |s: &Shape, f: u32| k.face_plane(s, f).unwrap().unwrap().normal;
    let (red, blue) = ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let info = PartInfo { name: Some("Block".into()), color: Some([0.5, 0.5, 0.5]), path: vec![], face_colors: vec![(0, red), (3, blue)] };
    let path = std::env::temp_dir().join(format!("sc-step-face-colours-{}.step", std::process::id()));
    k.write_step_parts(&[(block.clone(), info)], &path, 214).unwrap();
    let back = k.read_step_parts(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let [(shape, read)] = back.as_slice() else { panic!("{} parts", back.len()) };
    assert_eq!(read.face_colors.len(), 2);
    for (want_face, want) in [(0, red), (3, blue)] {
        let (face, got) = read.face_colors.iter().find(|(f, _)| normal(shape, *f).dot(normal(&block, want_face)) > 0.999).unwrap();
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3), "face {face}: {got:?}");
    }
}

/// Parts that are placements of one shape all go out in a STEP file: the one it was made from, one in the same place as
/// another and one with a painted face too, inside assemblies or not.
#[test]
fn step_writes_every_placement_of_a_shared_shape() {
    let k = k();
    let block = k.extrude_polygon(&rect(20.0, 10.0), DVec3::new(0.0, 0.0, 8.0)).unwrap();
    let at =
        |x: f64| k.placed(&block, &Place { rot: shapecraft_kernel::DMat3::IDENTITY, shift: DVec3::new(x, 0.0, 0.0) }).unwrap().unwrap();
    for folder in [vec![], vec!["Frame".to_string()]] {
        let part = |shape: Shape, name: &str, face_colors| {
            (shape, PartInfo { name: Some(name.into()), color: None, path: folder.clone(), face_colors })
        };
        let parts = [
            part(block.clone(), "First", vec![]),
            part(at(50.0), "Moved", vec![]),
            part(at(50.0), "Same place", vec![]),
            part(at(100.0), "Painted", vec![(0, [1.0, 0.0, 0.0])]),
            (at(150.0), PartInfo { name: Some("Blue".into()), color: Some([0.0, 0.0, 1.0]), path: folder.clone(), face_colors: vec![] }),
        ];
        let path = std::env::temp_dir().join(format!("sc-step-placements-{}-{}.step", std::process::id(), folder.len()));
        k.write_step_parts(&parts, &path, 214).unwrap();
        let back = k.read_step_parts(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(back.len(), 5, "{folder:?}");
        for (shape, want) in &parts {
            let (got, info) = back.iter().find(|(_, i)| i.name == want.name).unwrap();
            let (a, b) = (k.bounds(shape).unwrap(), k.bounds(got).unwrap());
            assert!((a.min - b.min).length() < 1e-6 && (a.max - b.max).length() < 1e-6, "{:?}: {b:?}", want.name);
            assert_eq!(info.face_colors.len(), want.face_colors.len(), "{:?}", want.name);
            assert_eq!(info.path, folder);
            assert_eq!(info.color.is_some(), want.color.is_some(), "{:?}", want.name);
        }
    }
}

/// A body joined with one that lies apart keeps its very faces, and so does one cut by a body that doesn't reach it: no
/// geometry is worked out, so a face the kernel can't intersect is no reason to refuse.
#[test]
fn bodies_apart_are_joined_and_cut_as_they_are() {
    let k = k();
    let block = k.extrude_polygon(&rect(20.0, 10.0), DVec3::new(0.0, 0.0, 8.0)).unwrap();
    let away = k.translate(&block, DVec3::new(50.0, 0.0, 0.0)).unwrap();
    let tools = std::slice::from_ref(&away);
    assert!(k.same_faces(&block, &k.boolean_many(BoolOp::Subtract, &block, tools).unwrap()).unwrap());
    let both = k.boolean_many(BoolOp::Union, &block, tools).unwrap();
    assert_eq!(k.face_count(&both).unwrap(), 12);
    assert!((k.mass_props(&both).unwrap().volume - 3200.0).abs() < 1e-6);
}

/// A repaired shape's faces are traced back to the faces they came from, even when every face was made anew.
#[test]
fn match_faces_traces_rebuilt_faces_back() {
    let k = k();
    let block = k.extrude_polygon(&rect(20.0, 10.0), DVec3::new(0.0, 0.0, 8.0)).unwrap();
    let rebuilt = k.from_brep(&k.to_brep(&block).unwrap().remove(0)).unwrap();
    let from = k.match_faces(&block, &rebuilt).unwrap();
    assert_eq!(from.len(), 6);
    let normal = |s: &Shape, f: u32| k.face_plane(s, f).unwrap().unwrap().normal;
    for (face, was) in from.iter().enumerate() {
        let was = was.unwrap();
        assert!(normal(&rebuilt, face as u32).dot(normal(&block, was)) > 0.999, "face {face} from {was}");
    }
}

/// Each face of the stream is told apart in the shape it builds: the faces a filleted block comes back with all map, each
/// to a face of its own.
#[test]
fn from_brep_faces_says_which_face_each_became() {
    let k = k();
    let block = k.extrude_polygon(&rect(20.0, 10.0), DVec3::new(0.0, 0.0, 8.0)).unwrap();
    let rounded = k.fillet_all_edges(&block, 2.0).unwrap();
    let brep = k.to_brep(&rounded).unwrap().remove(0);
    let (shape, faces) = k.from_brep_faces(&brep).unwrap();
    assert_eq!(faces.len(), brep.faces.len());
    let mut seen: Vec<u32> = faces.iter().map(|f| f.unwrap()).collect();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), brep.faces.len());
    assert_eq!(k.face_count(&shape).unwrap() as usize, brep.faces.len());
    assert!(seen.iter().all(|&f| (f as usize) < brep.faces.len()));
}

#[test]
fn brep_round_trip_keeps_curved_solids() {
    let k = k();
    let cyl = k.extrude_circle(DVec3::ZERO, 5.0, DVec3::new(0.0, 0.0, 12.0)).unwrap();
    let boxy = k.extrude_polygon(&rect(20.0, 10.0), DVec3::new(0.0, 0.0, 8.0)).unwrap();
    let rounded = k.fillet_all_edges(&boxy, 2.0).unwrap();
    let cone = k
        .revolve_polygon(
            &[DVec3::new(0.0, 0.0, 0.0), DVec3::new(6.0, 0.0, 0.0), DVec3::new(0.0, 0.0, 9.0)],
            Axis::new(DVec3::ZERO, DVec3::Z),
            std::f64::consts::TAU,
        )
        .unwrap();
    let holed = k
        .boolean(BoolOp::Subtract, &boxy, &k.extrude_circle(DVec3::new(10.0, 5.0, -1.0), 3.0, DVec3::new(0.0, 0.0, 10.0)).unwrap())
        .unwrap();
    for (name, s) in [("cylinder", cyl), ("rounded box", rounded), ("cone", cone), ("box with hole", holed)] {
        let v0 = k.mass_props(&s).unwrap().volume;
        let breps = k.to_brep(&s).unwrap();
        assert_eq!(breps.len(), 1, "{name}");
        let back = k.from_brep(&breps[0]).unwrap_or_else(|e| panic!("{name}: {e}"));
        let v1 = k.mass_props(&back).unwrap().volume;
        assert!((v0 - v1).abs() < 1e-4 * v0, "{name}: volume {v0} -> {v1}");
        assert_eq!(k.solids(&back).unwrap().len(), 1, "{name}");
    }
}

/// An edge given only as curves in its faces' (u, v) (a tolerant edge as Parasolid files carry them, one curve per
/// fin) rebuilds into the same solid, with its vertex a little off the curve's end.
#[test]
fn brep_edge_from_curves_in_its_faces() {
    use shapecraft_kernel::brep::{Curve, Nurbs, Surface};
    let k = k();
    let boxy = k.extrude_polygon(&rect(20.0, 10.0), DVec3::new(0.0, 0.0, 8.0)).unwrap();
    let v0 = k.mass_props(&boxy).unwrap().volume;
    let mut b = k.to_brep(&boxy).unwrap().remove(0);
    // A straight edge between two planar faces.
    let e = (0..b.edges.len()).find(|&e| matches!(b.edges[e].curve.map(|c| &b.curves[c]), Some(Curve::Line { .. }))).unwrap();
    let (s, t) = (b.vertices[b.edges[e].start.unwrap()], b.vertices[b.edges[e].end.unwrap()]);
    let uv = |surface: usize, p: DVec3| match &b.surfaces[surface] {
        Surface::Plane { origin, normal, x } => {
            let (n, x) = (normal.normalize(), x.normalize());
            let x = (x - n * x.dot(n)).normalize();
            let d = p - *origin;
            Some(shapecraft_kernel::DVec2::new(d.dot(x), d.dot(n.cross(x))))
        }
        _ => None,
    };
    let faces: Vec<(usize, usize, usize)> = b
        .faces
        .iter()
        .enumerate()
        .flat_map(|(f, face)| {
            face.loops.iter().enumerate().flat_map(move |(l, lp)| lp.iter().enumerate().map(move |(i, fin)| (f, l, i, fin.edge)))
        })
        .filter(|x| x.3 == e)
        .map(|(f, l, i, _)| (f, l, i))
        .collect();
    assert_eq!(faces.len(), 2);
    // The parameters run over [0, 3] rather than the edge's length, and the end overshoots a little.
    let line = |surface: usize| Curve::OnSurface {
        surface,
        uv: Nurbs {
            degree: 1,
            poles: vec![uv(surface, s).unwrap(), uv(surface, t + (t - s) * 1e-6).unwrap()],
            weights: None,
            knots: vec![0.0, 3.0],
            mults: vec![2, 2],
            periodic: false,
        },
    };
    let (fa, la, ia) = faces[0];
    let (fb, lb, ib) = faces[1];
    b.curves.push(line(b.faces[fa].surface));
    b.edges[e].curve = Some(b.curves.len() - 1);
    b.edges[e].reversed = false;
    b.edges[e].tolerance = Some(1e-4);
    b.curves.push(line(b.faces[fb].surface));
    b.faces[fb].loops[lb][ib].pcurve = Some(b.curves.len() - 1);
    b.faces[fa].loops[la][ia].pcurve = Some(b.curves.len() - 2);
    let back = k.from_brep(&b).unwrap();
    let v1 = k.mass_props(&back).unwrap().volume;
    assert!((v0 - v1).abs() < 1e-4 * v0, "volume {v0} -> {v1}");
    assert_eq!(k.solids(&back).unwrap().len(), 1);
}

#[test]
fn a_step_file_written_per_body_reads_back_one_shape_per_body() {
    let k = k();
    let a = k.make_box(DVec3::ZERO, DVec3::splat(2.0)).unwrap();
    let b = k.make_box(DVec3::splat(10.0), DVec3::splat(2.0)).unwrap();
    let c = k.make_box(DVec3::splat(-10.0), DVec3::splat(3.0)).unwrap();
    // A surface body, one body of two separate pieces, and a plain solid. Read solid by solid (as an import is),
    // the surface would go and the pair would come back as two.
    let sheet = k.face(&c, 0).unwrap();
    let pair = k.boolean(shapecraft_kernel::BoolOp::Union, &a, &b).unwrap();
    let solo = k.make_box(DVec3::new(20.0, 0.0, 0.0), DVec3::splat(2.0)).unwrap();
    let path = std::env::temp_dir().join(format!("sc-step-roots-{}.step", std::process::id()));
    k.write_step(&[sheet, pair, solo], &path).unwrap();
    let back = k.read_step_roots(&path).unwrap();
    assert_eq!(k.read_step(&path).unwrap().len(), 3);
    let _ = std::fs::remove_file(&path);
    assert_eq!(back.len(), 3);
    assert_eq!(k.face_count(&back[0]).unwrap(), 1);
    assert!((k.mass_props(&back[1]).unwrap().volume - 16.0).abs() < 1e-6);
    assert!((k.mass_props(&back[2]).unwrap().volume - 8.0).abs() < 1e-6);
}

#[test]
fn stretching_again_and_again_keeps_every_part_whole() {
    // A second one-axis stretch of a cylinder used to crash inside OCCT's NURBS conversion (a null curve on the
    // seam, no exception to catch), and filleted or chamfered rims crashed on the first one.
    let kk = k();
    let cyl = kk.extrude_circle(DVec3::ZERO, 9.0, DVec3::new(0.0, 0.0, 19.0)).unwrap();
    let rims: Vec<u32> = (0..kk.edge_count(&cyl).unwrap()).collect();
    let boxed = kk.make_box(DVec3::ZERO, DVec3::new(20.0, 12.0, 8.0)).unwrap();
    let hole = kk.extrude_circle(DVec3::new(10.0, 6.0, -1.0), 3.0, DVec3::new(0.0, 0.0, 10.0)).unwrap();
    let parts = [
        cyl.clone(),
        kk.fillet_edges(&cyl, &rims, 1.6).unwrap(),
        kk.chamfer_edges(&cyl, &rims, 1.2).unwrap(),
        kk.fillet_all_edges(&boxed, 1.0).unwrap(),
        kk.boolean(BoolOp::Subtract, &boxed, &hole).unwrap(),
        kk.shell(&cyl, &[1], 1.0).unwrap(),
    ];
    for (n, part) in parts.iter().enumerate() {
        let v0 = kk.mass_props(part).unwrap().volume;
        let mut s = part.clone();
        let mut grow = 1.0;
        for f in [DVec3::new(1.3, 1.0, 1.0), DVec3::new(1.0, 1.0, 1.25), DVec3::new(1.0, 0.8, 1.0), DVec3::new(1.2, 1.2, 1.0)] {
            s = kk.scale(&s, DVec3::new(1.0, 2.0, 9.0), f).unwrap_or_else(|e| panic!("part {n} {f}: {e}"));
            grow *= f.x * f.y * f.z;
            let v = kk.mass_props(&s).unwrap().volume;
            assert!((v / (v0 * grow) - 1.0).abs() < 1e-4, "part {n} after {f}: {v} vs {}", v0 * grow);
            assert!(!kk.tessellate(&s, 0.05).unwrap().positions.is_empty());
        }
        // A uniform scale after the stretches still works on the B-spline part.
        let u = kk.scale(&s, DVec3::ZERO, DVec3::splat(0.5)).unwrap();
        assert!((kk.mass_props(&u).unwrap().volume / (v0 * grow * 0.125) - 1.0).abs() < 1e-4, "part {n} uniform");
    }
}

#[test]
#[ignore]
// Slow (about 20 s): every face and edge operation on stretched (B-spline) parts, looking for hard crashes.
fn sweep_every_op_on_stretched_parts() {
    let kk = k();
    let cyl = kk.extrude_circle(DVec3::ZERO, 9.0, DVec3::new(0.0, 0.0, 19.0)).unwrap();
    let rims: Vec<u32> = (0..kk.edge_count(&cyl).unwrap()).collect();
    let fil = kk.fillet_edges(&cyl, &rims, 1.6).unwrap();
    let bx = kk.make_box(DVec3::ZERO, DVec3::new(20.0, 12.0, 8.0)).unwrap();
    let st = |s: &Shape| {
        kk.scale(&kk.scale(s, DVec3::ZERO, DVec3::new(1.3, 1.0, 1.0)).unwrap(), DVec3::ZERO, DVec3::new(1.0, 1.0, 1.2)).unwrap()
    };
    let dir = std::env::temp_dir();
    for (name, s) in [("cyl", st(&cyl)), ("fil", st(&fil)), ("box", st(&bx))] {
        let nf = kk.face_count(&s).unwrap();
        let ne = kk.edge_count(&s).unwrap();
        eprintln!("{name}: {nf} faces {ne} edges");
        for f in 0..nf {
            for d in [2.0, -0.5] {
                eprintln!("{name} face {f} extrude {d}");
                let _ = kk.extrude_face(&s, f, d);
                eprintln!("{name} face {f} offset {d}");
                let _ = kk.offset_faces(&s, &[f], d);
            }
            eprintln!("{name} face {f} shell");
            let _ = kk.shell(&s, &[f], 0.8);
            eprintln!("{name} face {f} remove/plane/axis/blend/measure/face");
            let _ = kk.remove_faces(&s, &[f]);
            let _ = kk.face_plane(&s, f);
            let _ = kk.axis_of(&s, SubShape::Face(f));
            let _ = kk.blend_of(&s, f);
            let _ = kk.measure(&s, SubShape::Face(f));
            let _ = kk.face_edges(&s, f);
            let _ = kk.face(&s, f);
        }
        for e in 0..ne {
            eprintln!("{name} edge {e} fillet/chamfer/curve/axis");
            let _ = kk.fillet_edges(&s, &[e], 0.8);
            let _ = kk.chamfer_edges(&s, &[e], 0.8);
            let _ = kk.fillet_edges_variable(&s, &[e], 0.5, 1.0);
            let _ = kk.edge_curve(&s, e);
            let _ = kk.axis_of(&s, SubShape::Edge(e));
            let _ = kk.measure(&s, SubShape::Edge(e));
            let _ = kk.fill(&s, &[e]);
        }
        eprintln!("{name} whole-body ops");
        let _ = kk.fillet_all_edges(&s, 0.5);
        let _ = kk.split_by_plane(&s, DVec3::new(0.0, 0.0, 5.0), DVec3::Z);
        let _ = kk.split_by_plane(&s, DVec3::new(1.0, 0.0, 0.0), DVec3::X);
        for op in [BoolOp::Union, BoolOp::Subtract, BoolOp::Intersect] {
            let _ = kk.boolean(op, &s, &bx);
            let _ = kk.boolean(op, &bx, &s);
        }
        let _ = kk.mirror(&s, DVec3::ZERO, DVec3::X);
        let _ = kk.rotate(&s, Axis::new(DVec3::ZERO, DVec3::Z), 0.7);
        let _ = kk.translate(&s, DVec3::ONE);
        let _ = kk.scale(&s, DVec3::ZERO, DVec3::splat(2.0));
        let _ = kk.mass_props(&s);
        let _ = kk.bounds(&s);
        let _ = kk.hidden_lines(
            std::slice::from_ref(&s),
            ViewFrame { origin: DVec3::ZERO, toward: DVec3::new(0.0, -1.0, 0.0), x: DVec3::X },
            0.05,
        );
        let p = dir.join(format!("sc-sweep-{name}.step"));
        kk.write_step(std::slice::from_ref(&s), &p).unwrap();
        let back = kk.read_step(&p).unwrap();
        let _ = kk.scale(&back[0], DVec3::ZERO, DVec3::new(1.0, 1.4, 1.0)).unwrap();
        let _ = std::fs::remove_file(&p);
    }
    eprintln!("sweep done");
}

#[test]
fn scaling_a_rim_tapers_the_cylinder() {
    let kk = k();
    let cyl = kk.extrude_circle(DVec3::ZERO, 4.5, DVec3::new(0.0, 0.0, 19.0)).unwrap();
    let top = (0..kk.edge_count(&cyl).unwrap())
        .find(|e| matches!(kk.edge_curve(&cyl, *e), Ok(EdgeCurve::Circle { center, .. }) if center.z > 18.0))
        .unwrap();
    let c = DVec3::new(0.0, 0.0, 19.0);
    // Uniform ×2: a cone frustum r 4.5 → 9 over 19 mm.
    let up = kk.scale_edge(&cyl, top, c, DVec3::splat(2.0)).unwrap();
    let v = kk.mass_props(&up).unwrap().volume;
    let frustum = std::f64::consts::PI * 19.0 / 3.0 * (4.5f64.powi(2) + 4.5 * 9.0 + 9.0f64.powi(2));
    assert!((v / frustum - 1.0).abs() < 1e-3, "{v} vs {frustum}");
    let bb = kk.bounds(&up).unwrap();
    assert!((bb.max.x - 9.0).abs() < 1e-3 && (bb.max.z - 19.0).abs() < 1e-3, "{bb:?}");
    // One axis: an oval top, the bottom untouched.
    let oval = kk.scale_edge(&cyl, top, c, DVec3::new(1.8, 1.0, 1.0)).unwrap();
    let bb = kk.bounds(&oval).unwrap();
    assert!((bb.max.x - 8.1).abs() < 1e-2 && (bb.max.y - 4.5).abs() < 1e-2, "{bb:?}");
    assert!(kk.mass_props(&oval).unwrap().volume > std::f64::consts::PI * 4.5 * 4.5 * 19.0);
    // And again on the result (a B-spline rim now).
    let top2 = (0..kk.edge_count(&oval).unwrap())
        .max_by(|a, b| kk.measure(&oval, SubShape::Edge(*a)).unwrap().1.z.total_cmp(&kk.measure(&oval, SubShape::Edge(*b)).unwrap().1.z))
        .unwrap();
    assert!(kk.scale_edge(&oval, top2, c, DVec3::new(1.0, 1.5, 1.0)).is_ok());
    // Moved: up makes it taller, sideways slants it (same volume).
    let base = std::f64::consts::PI * 4.5 * 4.5 * 19.0;
    let up = kk.map_edge(&cyl, top, shapecraft_kernel::DMat3::IDENTITY, DVec3::new(0.0, 0.0, 5.0)).unwrap();
    assert!((kk.mass_props(&up).unwrap().volume / (base * 24.0 / 19.0) - 1.0).abs() < 1e-3);
    let slant = kk.map_edge(&cyl, top, shapecraft_kernel::DMat3::IDENTITY, DVec3::new(6.0, 0.0, 0.0)).unwrap();
    assert!((kk.mass_props(&slant).unwrap().volume / base - 1.0).abs() < 1e-3);
    assert!((kk.bounds(&slant).unwrap().max.x - 10.5).abs() < 1e-2);
}

#[test]
fn scaling_a_straight_edge_stretches_it_and_the_ends_follow() {
    let kk = k();
    // 40 × 30 × 12 with a hole; the top edge along y at x = 20.
    let bx = kk.make_box(DVec3::new(-20.0, -15.0, 0.0), DVec3::new(40.0, 30.0, 12.0)).unwrap();
    let pin = kk.extrude_circle(DVec3::new(-10.0, 0.0, -1.0), 4.0, DVec3::new(0.0, 0.0, 14.0)).unwrap();
    let bx = kk.boolean(shapecraft_kernel::BoolOp::Subtract, &bx, &pin).unwrap();
    let edge = (0..kk.edge_count(&bx).unwrap())
        .find(|e| {
            matches!(kk.edge_curve(&bx, *e), Ok(EdgeCurve::Line { a, b })
                if (a.x - 20.0).abs() < 1e-6 && (b.x - 20.0).abs() < 1e-6 && a.z > 11.9 && b.z > 11.9)
        })
        .unwrap();
    let c = DVec3::new(20.0, 0.0, 12.0);
    let k = 26.926 / 15.0;
    let out = kk.scale_edge(&bx, edge, c, DVec3::new(1.0, k, 1.0)).unwrap();
    let bb = kk.bounds(&out).unwrap();
    assert!((bb.max.y - 26.926).abs() < 1e-2 && (bb.min.y + 26.926).abs() < 1e-2, "{bb:?}");
    assert!((bb.max.x - 20.0).abs() < 1e-3 && (bb.max.z - 12.0).abs() < 1e-3, "{bb:?}");
    // The two end faces bend (ruled); the box keeps its 7 faces.
    assert_eq!(kk.face_count(&out).unwrap(), 7);
    assert!(kk.mass_props(&out).unwrap().volume > kk.mass_props(&bx).unwrap().volume);
    // Along a direction the edge doesn't run: nothing to stretch, the part stays as it was.
    let same = kk.scale_edge(&bx, edge, c, DVec3::new(2.0, 1.0, 1.0)).unwrap();
    assert!((kk.mass_props(&same).unwrap().volume / kk.mass_props(&bx).unwrap().volume - 1.0).abs() < 1e-6);
    // A turn about the edge's middle (a quarter turn round z) bends both long sides.
    let turned =
        kk.map_edge(&bx, edge, shapecraft_kernel::DMat3::from_rotation_z(0.3), c - shapecraft_kernel::DMat3::from_rotation_z(0.3) * c);
    assert!(turned.is_ok(), "{:?}", turned.err());
}

#[test]
fn mixed_torus_ring_trims_at_period_seam() {
    use shapecraft_kernel::DVec2;
    use shapecraft_kernel::brep::{BodyKind, Brep, Curve, Edge, Face, Fin, Nurbs, Surface};
    let (r, t) = (10.0_f64, 2.0_f64);
    let lo = -2.0 * std::f64::consts::PI / 3.0;
    let hi = -std::f64::consts::FRAC_PI_2;
    let uv =
        [DVec2::new(0.0, hi), DVec2::new(0.25, hi - 0.2), DVec2::new(1.4, hi), DVec2::new(1.7, hi), DVec2::new(std::f64::consts::TAU, hi)];
    let point = |p: DVec2| DVec3::new((r + t * p.y.cos()) * p.x.cos(), (r + t * p.y.cos()) * p.x.sin(), t * p.y.sin());
    let torus = Surface::Torus { center: DVec3::ZERO, axis: DVec3::Z, x: DVec3::X, major: r, minor: t };
    let mut b = Brep {
        kind: BodyKind::Sheet,
        surfaces: vec![torus.clone(), torus],
        vertices: uv[..4].iter().copied().map(point).collect(),
        ..Brep::default()
    };
    for i in 0..4 {
        if i < 2 {
            b.curves.push(Curve::OnSurface {
                surface: 1,
                uv: Nurbs {
                    degree: 1,
                    poles: vec![uv[i + 1], uv[i]],
                    weights: None,
                    knots: vec![0.0, 1.0],
                    mults: vec![2, 2],
                    periodic: false,
                },
            });
        } else {
            b.curves.push(Curve::Circle {
                center: DVec3::new(0., 0., t * hi.sin()),
                normal: DVec3::Z,
                x: DVec3::X,
                radius: r + t * hi.cos(),
            });
        }
        b.edges.push(Edge {
            curve: Some(i),
            reversed: i >= 2,
            start: Some(if i >= 2 { (i + 1) % 4 } else { i }),
            end: Some(if i >= 2 { i } else { (i + 1) % 4 }),
            tolerance: None,
        });
    }
    b.curves.push(Curve::Circle { center: DVec3::new(0., 0., t * lo.sin()), normal: DVec3::Z, x: DVec3::X, radius: r + t * lo.cos() });
    b.edges.push(Edge { curve: Some(4), reversed: false, start: None, end: None, tolerance: None });
    for i in 0..2 {
        b.curves.push(Curve::OnSurface {
            surface: 0,
            uv: Nurbs {
                degree: 1,
                poles: vec![uv[i], uv[i + 1]],
                weights: None,
                knots: vec![0.0, 1.0],
                mults: vec![2, 2],
                periodic: false,
            },
        });
    }
    b.faces.push(Face {
        surface: 0,
        flip: true,
        loops: vec![
            (0..4).map(|edge| Fin { edge, forward: edge < 2, pcurve: if edge < 2 { Some(edge + 5) } else { None } }).collect(),
            vec![Fin { edge: 4, forward: false, pcurve: None }],
        ],
        color: None,
    });
    b.shells.push(vec![0]);
    let shape = k().from_brep(&b).unwrap();
    let actual = k().mass_props(&shape).unwrap().area;
    let expected: f64 = uv
        .windows(2)
        .map(|p| {
            let du = p[1].x - p[0].x;
            let dv = p[1].y - p[0].y;
            let avg = if dv.abs() < 1e-12 { p[0].y.sin() } else { (p[0].y.cos() - p[1].y.cos()) / dv };
            t * du * (r * ((p[0].y + p[1].y) / 2.0 - lo) + t * (avg - lo.sin()))
        })
        .sum();
    assert!((actual - expected).abs() < 1e-4, "area {actual}, expected {expected}");
}

/// #21: a repair that runs past its time is cut short (here a deadline already gone), and the shape comes back
/// unrepaired instead of the import hanging; with no limit nothing is cut.
#[test]
fn a_repair_past_its_budget_is_cut_short() {
    let opts = shapecraft_kernel::HealOptions { repair: true, edges: false, sew: false, simplify: false };
    let b = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    let (_, cut) = k().heal_within(&b, opts, 0.0).unwrap();
    assert_eq!(cut, 0);
    let (same, cut) = k().heal_within(&b, opts, 1e-12).unwrap();
    assert_eq!(cut, 2);
    assert!((k().mass_props(&same).unwrap().volume - 1000.0).abs() < 1e-6);
}

/// #22: Cancel stops the repair of an import running on its own thread, and only there.
#[test]
fn cancel_stops_only_a_cancellable_thread() {
    let opts = shapecraft_kernel::HealOptions { repair: true, edges: false, sew: false, simplify: false };
    k().cancel(true);
    let b = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    let here = k().heal_within(&b, opts, 0.0);
    let there = std::thread::spawn(move || {
        k().cancellable(true);
        k().heal_within(&b, opts, 0.0).map(|(_, c)| c)
    })
    .join()
    .unwrap();
    k().cancel(false);
    assert!(here.is_ok_and(|(_, c)| c == 0), "a thread that isn't importing is never stopped");
    assert!(there.is_err_and(|e| e.to_string().contains("canceled")));
}

/// #20: a body of very dense B-spline surfaces (a loft through many finely drawn sections) gets its volume in
/// seconds from a triangulation, not after minutes of exact integration (237 s before), and still close to the
/// true one.
#[test]
fn dense_bspline_body_mass_props_stay_quick() {
    let section = |z: f64, i: usize| {
        let n = 900;
        let r = 10.0 + 0.2 * (i % 3) as f64;
        let mut poles: Vec<DVec3> = (0..n)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                let w = r + 0.3 * (a * 40.0).sin();
                DVec3::new(w * a.cos(), w * a.sin(), z)
            })
            .collect();
        poles.push(poles[0]);
        let f = PlaneFrame { origin: DVec3::new(0.0, 0.0, z), x: DVec3::X, y: DVec3::Y };
        k().planar_regions(f, &[PlanarCurve::BSpline { poles }]).unwrap().remove(0)
    };
    let sections: Vec<Shape> = (0..40).map(|i| section(i as f64 * 1.5, i)).collect();
    let started = std::time::Instant::now();
    let body = k().loft(&sections).unwrap();
    let made = started.elapsed();
    let started = std::time::Instant::now();
    let v = k().mass_props(&body).unwrap().volume;
    let took = started.elapsed();
    eprintln!("loft {made:?}, mass props {took:?}, volume {v}");
    // About π r² h with r near 10.2 and h 58.5.
    let expected = std::f64::consts::PI * 10.2f64.powi(2) * 58.5;
    assert!((v - expected).abs() < 0.03 * expected, "{v} vs {expected}");
    assert!(took.as_secs_f64() < 30.0, "{took:?}");
    // On screen it's whole too.
    let started = std::time::Instant::now();
    let shown = k().tessellate(&body, 0.02).unwrap();
    eprintln!("shown {:?} {} triangles, volume {}", started.elapsed(), shown.indices.len() / 3, shown.mass_props().volume);
    assert!((shown.mass_props().volume - expected).abs() < 0.03 * expected);
}

/// #26: measuring with a time budget gives the exact value when there's time, and the triangles' value (close to
/// it) when the exact one can't be had in time, saying which it was.
#[test]
fn mass_props_within_a_budget_falls_back_to_triangles() {
    let cube = k().make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
    let rod = k().make_box(DVec3::new(3.0, 3.0, -1.0), DVec3::new(4.0, 4.0, 12.0)).unwrap();
    let part = k().fillet_all_edges(&k().boolean(BoolOp::Subtract, &cube, &rod).unwrap(), 1.0).unwrap();
    let exact = k().mass_props(&part).unwrap();
    let (m, mesh) = k().mass_props_within(&part, 30.0).unwrap();
    assert!(!mesh);
    assert!((m.volume - exact.volume).abs() < 1e-9);
    // A nanosecond's budget gives the triangles, unless the helper beat the clock (a busy runner can schedule it
    // first, and then the exact value is right to return): try again until the budget runs out first.
    let (m, mesh) = (0..20).map(|_| k().mass_props_within(&part, 1e-9).unwrap()).find(|r| r.1).unwrap_or((exact, false));
    assert!(mesh, "no time for the exact one");
    assert!((m.volume - exact.volume).abs() < 0.01 * exact.volume, "{} vs {}", m.volume, exact.volume);
    let again = k().mass_props_mesh(&part).unwrap();
    assert_eq!(again.volume, m.volume, "the same shape measures the same from its triangles");
    // The helper left running finishes on its own and is counted off.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while overrunning() > 0 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(overrunning(), 0);
}

/// #59: an offset past its thread's time limit stops with a reason instead of running on; without one it works.
#[test]
fn offset_stops_at_its_time_limit() {
    let a = k().make_box(DVec3::ZERO, DVec3::new(10.0, 10.0, 10.0)).unwrap();
    let top = (0..k().face_count(&a).unwrap()).find(|f| k().face_plane(&a, *f).unwrap().is_some_and(|p| p.normal.z > 0.9)).unwrap();
    let job = std::thread::spawn(move || {
        let k = k();
        k.time_limit(Some(1e-9));
        std::thread::sleep(std::time::Duration::from_millis(5));
        let late = k.offset_faces(&a, &[top], 2.0);
        k.time_limit(None);
        let fine = k.offset_faces(&a, &[top], 2.0);
        (late.err().map(|e| e.to_string()), fine.is_ok())
    });
    let (late, fine) = job.join().unwrap();
    assert!(late.as_deref().is_some_and(|e| e.contains("time limit")), "{late:?}");
    assert!(fine);
}

/// A band on a surface that closes up but is stored unclamped (end knots below degree + 1, not flagged periodic), as
/// Parasolid writes some: its two rims are seamless closed edges. Read as open, the repair cut it into slivers.
#[test]
fn unclamped_closed_band_keeps_its_area() {
    use shapecraft_kernel::brep::{BodyKind, Brep, Curve, Edge, Face, Fin, Nurbs, NurbsSurface, Surface};
    let (r, h, n) = (30.0_f64, 7.0_f64, 8usize);
    // A uniform cubic loop: n poles on a circle, the first three repeated at the end, plain knots.
    let ring: Vec<DVec3> = (0..n + 3)
        .map(|i| {
            let a = std::f64::consts::TAU * (i % n) as f64 / n as f64;
            DVec3::new(r * a.cos(), r * a.sin(), 0.0)
        })
        .collect();
    let knots: Vec<f64> = (0..n + 7).map(|k| k as f64).collect();
    let mults = vec![1u32; n + 7];
    let at = |z: f64| ring.iter().map(|p| *p + DVec3::Z * z).collect::<Vec<_>>();
    let row = |z: f64| {
        Curve::BSpline(Nurbs { degree: 3, poles: at(z), weights: None, knots: knots.clone(), mults: mults.clone(), periodic: false })
    };
    // The rim's length, segment by segment (uniform cubic B-spline basis).
    let mut length = 0.0;
    let mut last = None;
    for i in 0..n {
        for s in 0..=200 {
            let t = s as f64 / 200.0;
            let b = [(1.0 - t).powi(3), 3.0 * t.powi(3) - 6.0 * t * t + 4.0, -3.0 * t.powi(3) + 3.0 * t * t + 3.0 * t + 1.0, t.powi(3)];
            let p = (0..4).fold(DVec3::ZERO, |acc, k| acc + ring[i + k] * b[k]) / 6.0;
            if let Some(q) = last {
                length += p.distance(q);
            }
            last = Some(p);
        }
    }
    let surface = NurbsSurface {
        u_degree: 1,
        v_degree: 3,
        nu: 2,
        nv: n + 3,
        poles: [at(0.0), at(h)].concat(),
        weights: None,
        u_knots: vec![0.0, 1.0],
        u_mults: vec![2, 2],
        v_knots: knots.clone(),
        v_mults: mults.clone(),
        u_periodic: false,
        v_periodic: false,
    };
    let b = Brep {
        kind: BodyKind::Sheet,
        surfaces: vec![Surface::BSpline(surface)],
        curves: vec![row(0.0), row(h)],
        edges: vec![
            Edge { curve: Some(0), reversed: false, start: None, end: None, tolerance: None },
            Edge { curve: Some(1), reversed: false, start: None, end: None, tolerance: None },
        ],
        faces: vec![Face {
            surface: 0,
            flip: false,
            loops: vec![vec![Fin { edge: 0, forward: true, pcurve: None }], vec![Fin { edge: 1, forward: false, pcurve: None }]],
            color: None,
        }],
        shells: vec![vec![0]],
        ..Brep::default()
    };
    let (s, index) = k().from_brep_faces(&b).unwrap();
    let face = index[0].expect("the band is one face");
    let (area, _) = k().measure(&s, SubShape::Face(face)).unwrap();
    assert!((area - length * h).abs() < 0.01 * length * h, "band area {area}, want {}", length * h);
}

/// Two bands stacked on a rod, each with a surface that starts at its own angle, their rims split at corners that meet
/// neither start. The rim between them runs across the start of its curve, whichever way that curve is given. Cut at
/// both seams by the repair, the second band came out torn or empty; the other arc was taken where the curve starts.
#[test]
fn bands_that_share_a_split_rim_stay_whole() {
    use shapecraft_kernel::DVec2;
    use shapecraft_kernel::brep::{BodyKind, Brep, Curve, Edge, Face, Fin, Nurbs, Surface};
    use std::f64::consts::{PI, TAU};
    let (r, h) = (5.0, 4.0);
    let dir = |a: f64| DVec3::new(a.cos(), a.sin(), 0.0);
    let side = |start: f64| Surface::Cylinder { origin: DVec3::ZERO, axis: DVec3::Z, x: dir(start), radius: r };
    let cap = |z: f64| Surface::Plane { origin: DVec3::Z * z, normal: DVec3::Z, x: DVec3::X };
    let circle = |z: f64, start: f64| Curve::Circle { center: DVec3::Z * z, normal: DVec3::Z, x: dir(start), radius: r };
    let through = |start: f64| Curve::Through((0..=96).map(|i| dir(start + TAU * (i % 96) as f64 / 96.0) * r + DVec3::Z * h).collect());
    let on_surface = Curve::OnSurface {
        surface: 1,
        uv: Nurbs {
            degree: 1,
            poles: vec![DVec2::new(0.0, h), DVec2::new(TAU, h)],
            weights: None,
            knots: vec![0.0, TAU],
            mults: vec![2, 2],
            periodic: false,
        },
    };
    for (name, between) in [("circle", circle(h, 0.4)), ("points", through(0.4)), ("on the band", on_surface)] {
        // Corners of the three rims, the surfaces' starts (0.7 and 2.1) and the curves' all at different angles.
        let corners = [[0.3, 3.5], [1.2, 4.4], [2.9, 5.0]];
        let vertices = corners.iter().enumerate().flat_map(|(i, c)| c.map(|a| dir(a) * r + DVec3::Z * h * i as f64)).collect();
        let edge = |c: usize, a: usize, b: usize| Edge { curve: Some(c), reversed: false, start: Some(a), end: Some(b), tolerance: None };
        let rim = |i: usize, forward: bool| {
            let fin = |edge| Fin { edge, forward, pcurve: None };
            if forward { vec![fin(2 * i), fin(2 * i + 1)] } else { vec![fin(2 * i + 1), fin(2 * i)] }
        };
        let face = |surface, flip, loops| Face { surface, flip, loops, color: None };
        let b = Brep {
            kind: BodyKind::Solid,
            surfaces: vec![cap(0.0), side(0.7), side(2.1), cap(2.0 * h)],
            curves: vec![circle(0.0, 0.0), between, circle(2.0 * h, 1.0)],
            vertices,
            edges: vec![edge(0, 0, 1), edge(0, 1, 0), edge(1, 2, 3), edge(1, 3, 2), edge(2, 4, 5), edge(2, 5, 4)],
            faces: vec![
                face(0, true, vec![rim(0, false)]),
                face(1, false, vec![rim(0, true), rim(1, false)]),
                face(2, false, vec![rim(1, true), rim(2, false)]),
                face(3, false, vec![rim(2, true)]),
            ],
            shells: vec![vec![0, 1, 2, 3]],
        };
        let kk = k();
        let (s, index) = kk.from_brep_faces(&b).unwrap();
        assert_eq!(kk.face_count(&s).unwrap(), 4, "{name}");
        for (i, want) in [PI * r * r, TAU * r * h, TAU * r * h, PI * r * r].into_iter().enumerate() {
            let (area, _) = kk.measure(&s, SubShape::Face(index[i].expect("one face each"))).unwrap();
            assert!((area - want).abs() < 1e-3 * want, "{name}: face {i} is {area}, want {want}");
        }
        let mesh = kk.tessellate(&s, 0.01).unwrap();
        let (v, drawn) = (kk.mass_props(&s).unwrap().volume, mesh.mass_props().volume);
        let want = PI * r * r * 2.0 * h;
        assert!((v - want).abs() < 1e-3 * want && (drawn - want).abs() < 0.01 * want, "{name}: volume {v}, drawn {drawn}, want {want}");
    }
}

/// A STEP face on the offset of a wall whose profile is written in two pieces of unequal pace (full inner knots, as
/// other apps export thin shells). OCCT's translator refuses such an offset and dropped the face.
#[test]
fn step_faces_on_offsets_of_full_knot_surfaces_come_in() {
    let corner = [(0.0, 0.0), (20.0, 0.0), (20.0, 8.0), (0.0, 8.0)];
    let mut t = String::from(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n",
    );
    for (i, x) in [0.0, 5.0, 10.0, 12.0, 20.0].iter().enumerate() {
        t += &format!("#{}=CARTESIAN_POINT('',({x:?},0.,0.));\n", i + 1);
    }
    t += "#6=B_SPLINE_CURVE_WITH_KNOTS('',2,(#1,#2,#3,#4,#5),.UNSPECIFIED.,.F.,.F.,(3,2,3),(0.,1.,2.),.UNSPECIFIED.);\n\
          #7=DIRECTION('',(0.,0.,1.));\n#8=VECTOR('',#7,1.);\n#9=SURFACE_OF_LINEAR_EXTRUSION('',#6,#8);\n#10=OFFSET_SURFACE('',#9,3.,.F.);\n";
    for (i, (x, z)) in corner.iter().enumerate() {
        let (xn, zn) = corner[(i + 1) % 4];
        let n = 20 + 10 * i;
        let d = (xn - x, zn - z);
        let len = f64::hypot(d.0, d.1);
        t += &format!(
            "#{n}=CARTESIAN_POINT('',({x:?},-3.,{z:?}));\n#{}=VERTEX_POINT('',#{n});\n#{}=DIRECTION('',({:?},0.,{:?}));\n#{}=VECTOR('',#{},{len:?});\n#{}=LINE('',#{n},#{});\n#{}=EDGE_CURVE('',#{},#{},#{},.T.);\n#{}=ORIENTED_EDGE('',*,*,#{},.T.);\n",
            n + 1,
            n + 2,
            d.0 / len,
            d.1 / len,
            n + 3,
            n + 2,
            n + 4,
            n + 3,
            n + 5,
            n + 1,
            20 + 10 * ((i + 1) % 4) + 1,
            n + 4,
            n + 6,
            n + 5,
        );
    }
    t += "#60=EDGE_LOOP('',(#26,#36,#46,#56));\n#61=FACE_OUTER_BOUND('',#60,.T.);\n#62=ADVANCED_FACE('',(#61),#10,.T.);\n\
          #63=OPEN_SHELL('',(#62));\n#64=SHELL_BASED_SURFACE_MODEL('',(#63));\n\
          #70=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));\n#71=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));\n\
          #72=(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT());\n\
          #73=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#70,#71,#72))REPRESENTATION_CONTEXT('',''));\n\
          #74=MANIFOLD_SURFACE_SHAPE_REPRESENTATION('',(#64),#73);\n#75=APPLICATION_CONTEXT('automotive design');\n\
          #76=PRODUCT_CONTEXT('',#75,'mechanical');\n#77=PRODUCT('p','p','',(#76));\n#78=PRODUCT_DEFINITION_FORMATION('','',#77);\n\
          #79=PRODUCT_DEFINITION_CONTEXT('part definition',#75,'design');\n#80=PRODUCT_DEFINITION('design','',#78,#79);\n\
          #81=PRODUCT_DEFINITION_SHAPE('','',#80);\n#82=SHAPE_DEFINITION_REPRESENTATION(#81,#74);\nENDSEC;\nEND-ISO-10303-21;\n";
    let kk = k();
    // The same file in meters: a thousand times the size, and the fit as close as before.
    for (name, text, scale) in [("mm", t.clone(), 1.0), ("m", t.replace("SI_UNIT(.MILLI.,.METRE.)", "SI_UNIT($,.METRE.)"), 1000.0)] {
        let path = std::env::temp_dir().join(format!("sc-step-offset-{name}-{}.step", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let read = kk.read_step_parts(&path);
        let _ = std::fs::remove_file(&path);
        let parts = read.unwrap();
        assert_eq!((parts.len(), kk.face_count(&parts[0].0).unwrap()), (1, 1), "{name}");
        let (area, c) = kk.measure(&parts[0].0, SubShape::Face(0)).unwrap();
        let want = 160.0 * scale * scale;
        assert!((area - want).abs() < 3e-3 * want, "{name}: area {area}, want {want}");
        assert!(c.distance(DVec3::new(10.0, -3.0, 4.0) * scale) < 0.05 * scale, "{name}: {c}");
    }
}

/// A bad read inside the kernel (#91) fails the operation; the app, the thread and the next operation go on.
#[test]
fn a_bad_read_inside_the_kernel_is_an_error() {
    let k = k();
    // Through a null pointer, from an address nothing is mapped at, and from one no memory can have.
    for at in [0x60, 0x7000_0000_1000, 0x5555_5560_885c_55d0, 0x60] {
        // SAFETY: reads one byte; the fault it raises is what's being tested.
        let e = check("fault", unsafe { ffi::sk_fault_test(at) }).unwrap_err().to_string();
        assert!(e.contains("geometry kernel failed on this shape"), "{e}");
        let block = k.make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
        assert!((k.mass_props(&block).unwrap().volume - 1000.0).abs() < 1e-6);
    }
    // On other threads too, several at once.
    let threads: Vec<_> = (0..4)
        .map(|_| {
            std::thread::spawn(|| {
                // SAFETY: as above.
                (0..50).all(|_| check("fault", unsafe { ffi::sk_fault_test(0x60) }).is_err())
            })
        })
        .collect();
    assert!(threads.into_iter().all(|t| t.join().unwrap()));
}

/// A bad read inside one of OCCT's own `try`s (its repair code is full of them) is caught by that `try`, and OCCT's
/// list of open `try`s, shared by all threads under one lock, stays whole: another thread can still mesh. Jumping
/// past that `try` left a stale entry, and a later import froze for good on the list's lock.
#[cfg(not(windows))]
#[test]
fn a_bad_read_inside_an_occt_try_leaves_other_threads_working() {
    for _ in 0..20 {
        // SAFETY: reads one byte from an unmapped address; the fault it raises is what's being tested.
        assert_eq!(unsafe { ffi::sk_fault_in_occt_try(0x60) }, 0, "OCCT's own try catches the fault");
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let k = k();
        let ball = k.make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
        let _ = tx.send(k.tessellate(&ball, 0.01).map(|m| m.indices.len() / 3));
    });
    let meshed = rx.recv_timeout(std::time::Duration::from_secs(30)).expect("meshing on another thread finishes");
    assert!(meshed.unwrap() >= 12);
}

/// #122: a wall thicker than the body's fillets. Inside, a rounding smaller than the wall leaves a sharp corner, so the
/// cavity is the plain box's: 34 × 24 × 17 open at the top (14 tall when closed).
#[test]
fn shell_thicker_than_the_fillets() {
    let kk = k();
    let b = kk.make_box(DVec3::ZERO, DVec3::new(40.0, 30.0, 20.0)).unwrap();
    let ne = kk.edge_count(&b).unwrap();
    let vertical: Vec<u32> = (0..ne)
        .filter(|&e| matches!(kk.edge_curve(&b, e).unwrap(), EdgeCurve::Line { a, b } if (a - b).normalize().z.abs() > 0.99))
        .collect();
    let rounded =
        [kk.fillet_edges(&b, &vertical, 1.0).unwrap(), kk.fillet_edges(&b, &vertical, 3.0).unwrap(), kk.fillet_all_edges(&b, 1.0).unwrap()];
    for (i, f) in rounded.iter().enumerate() {
        let outer = kk.mass_props(f).unwrap().volume;
        let n = kk.face_count(f).unwrap();
        let top = (0..n).find(|&j| kk.face_plane(f, j).unwrap().is_some_and(|p| p.normal.z > 0.99)).unwrap();
        for round in [false, true] {
            let s = kk.shell_corners(f, &[top], 3.0, round).unwrap_or_else(|e| panic!("body {i} round {round}: {e}"));
            let v = kk.mass_props(&s).unwrap().volume;
            assert!((v - (outer - 34.0 * 24.0 * 17.0)).abs() < 1e-2, "body {i} round {round}: {v}");
        }
        let closed = kk.shell_corners(f, &[], 3.0, false).unwrap_or_else(|e| panic!("body {i} closed: {e}"));
        let v = kk.mass_props(&closed).unwrap().volume;
        assert!((v - (outer - 34.0 * 24.0 * 14.0)).abs() < 1e-2, "body {i} closed: {v}");
    }
}

/// #190: opened faces whose neighbours can't be stretched past the opening: a filleted or chamfered rim, a flat side
/// between two round ends. The wall is as thick as asked everywhere else, and too thick a wall is still refused.
#[test]
fn shell_opened_at_a_rounded_or_chamfered_rim() {
    let kk = k();
    let facing = |s: &Shape, n: DVec3| {
        (0..kk.face_count(s).unwrap()).find(|&j| kk.face_plane(s, j).unwrap().is_some_and(|p| p.normal.dot(n) > 0.99)).unwrap()
    };
    let volume = |s: &Shape| kk.mass_props(s).unwrap().volume;
    let b = kk.make_box(DVec3::ZERO, DVec3::new(40.0, 30.0, 20.0)).unwrap();
    let filleted = kk.fillet_all_edges(&b, 3.0).unwrap();
    let every: Vec<u32> = (0..kk.edge_count(&b).unwrap()).collect();
    let chamfered = kk.chamfer_edges(&b, &every, 1.5).unwrap();
    for round in [false, true] {
        // The hollow is the rounded box 2 inside, 36 × 26 × 16 with 1 mm edges, opened by its flat top, 34 × 24, 2 up.
        let s = kk.shell_corners(&filleted, &[facing(&filleted, DVec3::Z)], 2.0, round).unwrap();
        let inside = kk.fillet_all_edges(&kk.make_box(DVec3::ZERO, DVec3::new(36.0, 26.0, 16.0)).unwrap(), 1.0).unwrap();
        let want = volume(&filleted) - volume(&inside) - 34.0 * 24.0 * 2.0;
        assert!((volume(&s) - want).abs() < 1e-2, "{} {want}", volume(&s));
        for t in [1.0, 2.0] {
            let s = kk.shell_corners(&chamfered, &[facing(&chamfered, DVec3::Z)], t, round).unwrap();
            // Closed, it keeps the lid as well.
            let closed = kk.shell_corners(&chamfered, &[], t, round).unwrap();
            let (open, closed) = (volume(&s), volume(&closed));
            assert!(open < closed && open > volume(&chamfered) * 0.1, "{t}: {open} {closed}");
        }
        for t in [10.0, 25.0] {
            assert!(kk.shell_corners(&filleted, &[], t, round).is_err() && kk.shell_corners(&chamfered, &[], t, round).is_err(), "{t}");
        }
    }
}

#[test]
fn a_union_a_hair_off_the_top_leaves_no_seam() {
    // A block put on a box's side with its top snapped to the box's top through single-precision points: 4e-7 high.
    let body = k().make_box(DVec3::ZERO, DVec3::new(20.0, 20.0, 20.6)).unwrap();
    let top = 10.3_f32 as f64 + 10.3;
    let block = k().make_box(DVec3::new(20.0, 5.0, 15.8), DVec3::new(13.0, 10.0, top - 15.8)).unwrap();
    let joined = k().boolean(BoolOp::Union, &body, &block).unwrap();
    // One top instead of two with a line between them: top, bottom, the box's four sides, the block's two sides,
    // end and underside.
    assert_eq!(k().face_count(&joined).unwrap(), 10);
    let exact = k().make_box(DVec3::new(20.0, 5.0, 15.8), DVec3::new(13.0, 10.0, 4.8)).unwrap();
    let flush = k().boolean(BoolOp::Union, &body, &exact).unwrap();
    assert_eq!(k().face_count(&joined).unwrap(), k().face_count(&flush).unwrap());
}

/// A huge curved body is shown with a coarser deflection instead of millions of triangles (a 1 m free-form body of
/// one large project took 4 million at 0.02 mm); a small one keeps the deflection asked for.
#[test]
fn display_meshes_of_huge_curved_bodies_stay_within_their_budget() {
    let kernel = k();
    let axis = shapecraft_kernel::Axis { origin: DVec3::ZERO, dir: DVec3::Z };
    // A torus 5 m across: about 700 000 triangles at 0.02 mm.
    let huge = kernel.revolve_circle(DVec3::new(1500.0, 0.0, 0.0), DVec3::Y, 1000.0, axis, std::f64::consts::TAU).unwrap();
    let triangles = kernel.tessellate(&huge, 0.02).unwrap().indices.len() / 3;
    assert!((10_000..500_000).contains(&triangles), "{triangles}");
    let small = || kernel.revolve_circle(DVec3::new(15.0, 0.0, 0.0), DVec3::Y, 10.0, axis, std::f64::consts::TAU).unwrap();
    let fine = kernel.tessellate(&small(), 0.02).unwrap().indices.len() / 3;
    let finer = kernel.tessellate(&small(), 0.005).unwrap().indices.len() / 3;
    assert!(finer > fine, "{finer} {fine}");
}

/// Bounds within a time budget are the exact ones when they come quickly, and a box from the triangles is close.
#[test]
fn bounds_within_a_budget_are_exact_when_quick() {
    let kernel = k();
    let b = kernel.make_box(DVec3::new(1.0, 2.0, 3.0), DVec3::new(4.0, 5.0, 6.0)).unwrap();
    let (bb, rough) = kernel.bounds_within(&b, 5.0).unwrap();
    assert!(!rough);
    assert!((bb.min - DVec3::new(1.0, 2.0, 3.0)).length() < 1e-9 && (bb.max - DVec3::new(5.0, 7.0, 9.0)).length() < 1e-9, "{bb:?}");
    kernel.tessellate(&b, 0.02).unwrap();
    let m = kernel.bounds_mesh(&b).unwrap();
    assert!((m.min - bb.min).length() < 1e-3 && (m.max - bb.max).length() < 1e-3, "{m:?}");
}

/// A copy that shares another body's geometry, turned and shifted, gives what a copy with geometry of its own does,
/// whatever is done to it, and leaves the one it shares with alone.
#[test]
fn placed_copies_work_like_any_body() {
    use shapecraft_kernel::{Axis, BoolOp, Place, ViewFrame};
    let kernel = k();
    let v = DVec3::new;
    let block = kernel.make_box(DVec3::ZERO, v(40.0, 30.0, 20.0)).unwrap();
    let hole = kernel.extrude_circle(v(15.0, 12.0, -1.0), 5.0, v(0.0, 0.0, 30.0)).unwrap();
    let body = kernel.boolean(BoolOp::Subtract, &block, &hole).unwrap();
    let (angle, shift) = (0.7, v(100.0, -50.0, 12.0));
    let own = kernel.translate(&kernel.rotate(&body, Axis { origin: DVec3::ZERO, dir: DVec3::Z }, angle).unwrap(), shift).unwrap();
    // In two moves: they add up to one.
    let at = |shift: DVec3, angle: f64| Place { rot: shapecraft_kernel::DMat3::from_rotation_z(angle), shift };
    let half = kernel.placed(&body, &at(v(3.0, 4.0, 5.0), 0.0)).unwrap().unwrap();
    let first = at(v(3.0, 4.0, 5.0), 0.0);
    let copy = kernel.placed(&half, &first.to(&at(shift, angle))).unwrap().unwrap();
    let ((a, pa), (b, pb)) = (kernel.place_of(&body).unwrap(), kernel.place_of(&copy).unwrap());
    assert_eq!(a, b);
    let moved = pa.to(&pb);
    assert!((moved.shift - shift).length() < 1e-9 && moved.rot.abs_diff_eq(at(shift, angle).rot, 1e-12), "{moved:?}");
    assert_ne!(kernel.place_of(&own).unwrap().0, a);
    assert!(Place::from_rows(&moved.rows()).is_some_and(|p| p.to(&moved).shift.length() < 1e-9));
    assert!(Place::from_rows(&[-1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]).is_none(), "a mirror isn't a place");

    let tool = kernel.make_box(v(100.0, -50.0, 20.0), v(25.0, 60.0, 30.0)).unwrap();
    let origin = v(110.0, -30.0, 20.0);
    type Op<'a> = (&'a str, Box<dyn Fn(&Shape) -> Result<Shape> + 'a>);
    let ops: Vec<Op> = vec![
        ("as it is", Box::new(|s| Ok(s.clone()))),
        ("cut", Box::new(|s| kernel.boolean(BoolOp::Subtract, s, &tool))),
        ("cut with it", Box::new(|s| kernel.boolean(BoolOp::Subtract, &tool, s))),
        ("join with the first", Box::new(|s| kernel.boolean(BoolOp::Union, s, &body))),
        ("fillet", Box::new(|s| kernel.fillet_edges(s, &[0, 3], 2.0))),
        ("chamfer", Box::new(|s| kernel.chamfer_edges(s, &[1], 2.0))),
        ("shell", Box::new(|s| kernel.shell(s, &[0], 1.5))),
        ("offset", Box::new(|s| kernel.offset_faces(s, &[1], 3.0))),
        ("extrude a face", Box::new(|s| kernel.extrude_face(s, 2, 4.0))),
        ("mirror", Box::new(|s| kernel.mirror(s, origin, DVec3::X))),
        ("scale", Box::new(|s| kernel.scale(s, origin, v(1.0, 2.0, 1.5)))),
        ("translate", Box::new(|s| kernel.translate(s, v(1.0, 2.0, 3.0)))),
        ("rotate", Box::new(|s| kernel.rotate(s, Axis { origin, dir: DVec3::X }, 0.4))),
        ("split", Box::new(|s| Ok(kernel.split_by_plane(s, origin, DVec3::X)?.remove(0)))),
        ("one face", Box::new(|s| kernel.face(s, 3))),
        ("neutral", Box::new(|s| kernel.from_brep(&kernel.to_brep(s)?[0]))),
        ("text", Box::new(|s| kernel.shape_from_text(&kernel.shape_to_text(s)?))),
        ("heal", Box::new(|s| kernel.heal(s, Default::default()))),
        (
            "STEP",
            Box::new(|s| {
                let path = std::env::temp_dir().join(format!("sk-placed-{}.step", std::process::id()));
                kernel.write_step(std::slice::from_ref(s), &path)?;
                let back = kernel.read_step(&path)?.remove(0);
                let _ = std::fs::remove_file(&path);
                Ok(back)
            }),
        ),
    ];
    for (name, op) in &ops {
        let (x, y) = (op(&own).unwrap(), op(&copy).unwrap());
        let (p, q) = (kernel.mass_props(&x).unwrap(), kernel.mass_props(&y).unwrap());
        assert!(
            (p.volume - q.volume).abs() < 1e-6 * p.volume.abs().max(1.0) && (p.area - q.area).abs() < 1e-6 * p.area,
            "{name}: {p:?} {q:?}"
        );
        assert!((p.centroid - q.centroid).length() < 1e-6, "{name}: {p:?} {q:?}");
        assert_eq!(kernel.face_count(&x).unwrap(), kernel.face_count(&y).unwrap(), "{name}");
        assert_eq!(kernel.edge_count(&x).unwrap(), kernel.edge_count(&y).unwrap(), "{name}");
        let (m, n) = (kernel.tessellate(&x, 0.02).unwrap().mass_props(), kernel.tessellate(&y, 0.02).unwrap().mass_props());
        assert!((m.centroid - n.centroid).length() < 1e-2 && (m.area - n.area).abs() < 1e-2 * m.area, "{name}: {m:?} {n:?}");
    }
    for f in 0..kernel.face_count(&own).unwrap() {
        let (x, y) = (kernel.face_plane(&own, f).unwrap(), kernel.face_plane(&copy, f).unwrap());
        assert!(x.is_some() == y.is_some() && x.zip(y).is_none_or(|(x, y)| (x.normal - y.normal).length() < 1e-9), "face {f}");
    }
    let view = ViewFrame { origin, toward: DVec3::Z, x: DVec3::X };
    let lines = |s: &Shape| kernel.hidden_lines(std::slice::from_ref(s), view, 0.02).unwrap().len();
    assert_eq!(lines(&own), lines(&copy));
    // Meshes are placed as the shapes are.
    let mesh = kernel.tessellate(&body, 0.02).unwrap().placed(&at(shift, angle));
    let (lo, hi) = mesh.bounds().unwrap();
    let b = kernel.bounds(&own).unwrap();
    let f = |p: [f32; 3]| v(p[0].into(), p[1].into(), p[2].into());
    assert!((f(lo) - b.min).length() < 1e-3 && (f(hi) - b.max).length() < 1e-3);
    // The first is as it was.
    let b = kernel.bounds(&body).unwrap();
    assert!(b.min.length() < 1e-9 && (b.max - v(40.0, 30.0, 20.0)).length() < 1e-9);
    assert!((kernel.mass_props(&body).unwrap().volume - (24000.0 - std::f64::consts::PI * 25.0 * 20.0)).abs() < 1e-6);
}

/// Bodies that are one body in different places are told from ones that only look alike.
#[test]
fn copies_are_recognized() {
    let kernel = k();
    let v = DVec3::new;
    let brep = |s: &Shape| kernel.to_brep(s).unwrap().remove(0);
    let wedge = |h: f64| {
        let corners = [v(0.0, 0.0, 0.0), v(30.0, 0.0, 0.0), v(20.0, 11.0, 0.0), v(0.0, 17.0, 0.0)];
        kernel.extrude_polygon(&corners, v(0.0, 0.0, h)).unwrap()
    };
    let a = wedge(5.0);
    let rot = shapecraft_kernel::DMat3::from_axis_angle(v(1.0, 2.0, 3.0).normalize(), 1.1);
    let shift = v(40_000.0, -3_000.0, 12.0);
    let mut there = brep(&a);
    there.transform_rigid(rot, shift);
    let found = brep(&a).motion_to(&there).unwrap();
    assert!(found.rot.abs_diff_eq(rot, 1e-9) && (found.shift - shift).length() < 1e-6, "{found:?}");
    assert!(brep(&a).motion_to(&brep(&wedge(5.001))).is_none(), "a little taller");
    assert!(brep(&a).motion_to(&brep(&kernel.mirror(&a, DVec3::ZERO, DVec3::X).unwrap())).is_none(), "mirrored");
    // Free-form all over, with no corner and nothing round: found by its poles.
    let mut blob = shapecraft_kernel::brep::Brep::default();
    blob.surfaces.push(shapecraft_kernel::brep::Surface::BSpline(shapecraft_kernel::brep::NurbsSurface {
        u_degree: 1,
        v_degree: 1,
        nu: 2,
        nv: 2,
        poles: vec![v(0.0, 0.0, 0.0), v(9.0, 0.0, 1.0), v(0.0, 7.0, 2.0), v(8.0, 6.0, 5.0)],
        weights: None,
        u_knots: vec![0.0, 1.0],
        u_mults: vec![2, 2],
        v_knots: vec![0.0, 1.0],
        v_mults: vec![2, 2],
        u_periodic: false,
        v_periodic: false,
    }));
    let mut there = blob.clone();
    there.transform_rigid(rot, shift);
    assert!(blob.motion_to(&there).is_some_and(|p| p.rot.abs_diff_eq(rot, 1e-9)));
    // Only shifted: no turn at all. Round, with no corner anywhere: found by its middle and axis.
    let axis = shapecraft_kernel::Axis { origin: DVec3::ZERO, dir: DVec3::Z };
    for s in [a, kernel.revolve_circle(v(20.0, 0.0, 0.0), DVec3::Y, 5.0, axis, std::f64::consts::TAU).unwrap()] {
        let mut there = brep(&s);
        there.transform_rigid(shapecraft_kernel::DMat3::IDENTITY, shift);
        let found = brep(&s).motion_to(&there).unwrap();
        assert!(found.rot == shapecraft_kernel::DMat3::IDENTITY && (found.shift - shift).length() < 1e-6, "{found:?}");
    }
}

/// Offset Face on a body that isn't square to the axes: every face moves, out and in, as it does on the upright one.
#[test]
fn faces_of_a_turned_body_offset_both_ways() {
    let kernel = k();
    let v = DVec3::new;
    let block = kernel.make_box(DVec3::ZERO, v(40.0, 30.0, 20.0)).unwrap();
    let hole = kernel.extrude_circle(v(15.0, 12.0, -1.0), 5.0, v(0.0, 0.0, 30.0)).unwrap();
    let body = kernel.boolean(BoolOp::Subtract, &block, &hole).unwrap();
    let axis = Axis { origin: v(3.0, 5.0, 7.0), dir: v(1.0, 2.0, 3.0).normalize() };
    let turned = kernel.rotate(&body, axis, 0.7).unwrap();
    for face in 0..kernel.face_count(&body).unwrap() {
        for d in [3.0, 0.01, -1.0] {
            let volume = |s: &Shape| kernel.mass_props(&kernel.offset_faces(s, &[face], d).unwrap()).unwrap().volume;
            let (a, b) = (volume(&body), volume(&turned));
            assert!((a - b).abs() < 1e-6 * a, "face {face} by {d}: {a} {b}");
        }
    }
}

/// Offset Face on a mirrored body: every face moves, out and in, as it does on the body it was mirrored from.
#[test]
fn faces_of_a_mirrored_body_offset_both_ways() {
    let kernel = k();
    let v = DVec3::new;
    let body = kernel.make_box(v(5.0, 0.0, 0.0), v(40.0, 30.0, 20.0)).unwrap();
    let mirrored = kernel.mirror(&body, DVec3::ZERO, DVec3::X).unwrap();
    for face in 0..kernel.face_count(&body).unwrap() {
        for d in [3.0, -1.0] {
            let volume = |s: &Shape| kernel.mass_props(&kernel.offset_faces(s, &[face], d).unwrap()).unwrap().volume;
            let (a, b) = (volume(&body), volume(&mirrored));
            assert!((a - b).abs() < 1e-6 * a, "face {face} by {d}: {a} {b}");
        }
    }
}

#[test]
fn a_wedge_run_into_a_notched_block_leaves_no_loose_edge() {
    // 100×60×20 block with a 20×20 notch through its height at x 40..60 on the front.
    let block = k().make_box(DVec3::ZERO, DVec3::new(100.0, 60.0, 20.0)).unwrap();
    let notch = k().make_box(DVec3::new(40.0, 0.0, 0.0), DVec3::new(20.0, 20.0, 20.0)).unwrap();
    let notched = k().boolean(BoolOp::Subtract, &block, &notch).unwrap();
    // A triangle on the notch's right wall pulled 30 mm across the notch and 10 mm into the block: its top edge
    // lies in the block's top face for those 10 mm.
    let tri = [DVec3::new(60.0, 20.0, 20.0), DVec3::new(60.0, 20.0, 0.0), DVec3::new(60.0, 0.0, 0.0)];
    let wedge = k().extrude_polygon(&tri, DVec3::new(-30.0, 0.0, 0.0)).unwrap();
    let joined = k().boolean(BoolOp::Union, &notched, &wedge).unwrap();
    assert!((k().mass_props(&joined).unwrap().volume - 116_000.0).abs() < 1e-3);
    assert_eq!(k().face_count(&joined).unwrap(), 10);
    assert_eq!(k().edge_count(&joined).unwrap(), 22);
}

#[test]
fn offsetting_many_faces_is_not_refused_for_their_number() {
    let block = k().make_box(DVec3::ZERO, DVec3::new(20.0, 20.0, 10.0)).unwrap();
    let top = (0..k().face_count(&block).unwrap()).find(|&f| k().face_plane(&block, f).unwrap().is_some_and(|p| p.normal.z > 0.9)).unwrap();
    let r = k().offset_faces(&block, &vec![top; 300], 1.0);
    assert!(!matches!(&r, Err(e) if e.to_string().contains("256")), "{:?}", r.err());
}

#[test]
fn a_projected_line_survives_a_boolean_elsewhere() {
    let block = k().make_box(DVec3::ZERO, DVec3::new(20.0, 20.0, 10.0)).unwrap();
    let top = (0..k().face_count(&block).unwrap()).find(|&f| k().face_plane(&block, f).unwrap().is_some_and(|p| p.normal.z > 0.9)).unwrap();
    // One 8 mm edge along X above the top, projected: a line inside the top face that splits nothing.
    let above = k().make_box(DVec3::new(4.0, 6.0, 15.0), DVec3::new(8.0, 2.0, 1.0)).unwrap();
    let along_x = (0..k().edge_count(&above).unwrap())
        .find(|&e| matches!(k().edge_curve(&above, e), Ok(EdgeCurve::Line { a, b }) if (b - a).x.abs() > 7.0))
        .unwrap();
    let lined = k().imprint(&block, top, &[(above, Some(along_x))]).unwrap();
    assert_eq!(k().edge_count(&lined).unwrap(), 13);
    let plain = k().make_box(DVec3::ZERO, DVec3::new(20.0, 20.0, 10.0)).unwrap();
    let side = k().make_box(DVec3::new(20.0, 14.0, 0.0), DVec3::new(5.0, 4.0, 4.0)).unwrap();
    let hole = k().extrude_circle(DVec3::new(17.0, 17.0, 0.0), 1.0, DVec3::new(0.0, 0.0, 10.0)).unwrap();
    for (op, tool) in [(BoolOp::Union, &side), (BoolOp::Subtract, &hole)] {
        let with_line = k().boolean(op, &lined, tool).unwrap();
        let without = k().boolean(op, &plain, tool).unwrap();
        assert_eq!(k().edge_count(&with_line).unwrap(), k().edge_count(&without).unwrap() + 1, "{op:?}");
    }
}

#[test]
fn a_cylinder_on_a_box_keeps_its_seam() {
    let body = k().make_box(DVec3::ZERO, DVec3::new(20.0, 20.0, 10.0)).unwrap();
    let cyl = k().extrude_circle(DVec3::new(10.0, 10.0, 10.0), 5.0, DVec3::new(0.0, 0.0, 10.0)).unwrap();
    let joined = k().boolean(BoolOp::Union, &body, &cyl).unwrap();
    // The box's 12 edges plus every edge of the cylinder (its base circle becomes the rim on the box's top).
    assert_eq!(k().edge_count(&joined).unwrap(), 12 + k().edge_count(&cyl).unwrap());
    assert_eq!(k().face_count(&joined).unwrap(), 8);
}

/// Many bodies joined or cut in one operation come out as one after another does; the ones that meet nothing are in the
/// result with the very faces they had (#162).
#[test]
fn many_bodies_at_once_match_one_after_another() {
    let kk = k();
    let pin = |x: f64, y: f64| kk.extrude_circle(DVec3::new(x, y, -1.0), 2.0, DVec3::new(0.0, 0.0, 12.0)).unwrap();
    let plate = kk.make_box(DVec3::ZERO, DVec3::new(60.0, 20.0, 5.0)).unwrap();
    let far = kk.make_box(DVec3::new(200.0, 0.0, 0.0), DVec3::splat(10.0)).unwrap();
    // Flush with the plate's end; two pins that overlap each other; one through the block's corner; one far away.
    let block = kk.make_box(DVec3::new(60.0, 0.0, 0.0), DVec3::new(15.0, 20.0, 5.0)).unwrap();
    let tools = vec![pin(10.0, 10.0), pin(12.0, 10.0), block, pin(75.0, 20.0), far.clone()];
    let volume = |s: &Shape| kk.mass_props(s).unwrap().volume;
    for op in [BoolOp::Union, BoolOp::Subtract] {
        let at_once = kk.boolean_many(op, &plate, &tools).unwrap();
        let in_turn = tools.iter().fold(plate.clone(), |a, t| kk.boolean(op, &a, t).unwrap());
        assert!((volume(&at_once) - volume(&in_turn)).abs() < 1e-6, "{op:?}: {} {}", volume(&at_once), volume(&in_turn));
        assert_eq!(kk.face_count(&at_once).unwrap(), kk.face_count(&in_turn).unwrap(), "{op:?}: no seams");
        let pieces = kk.solids(&at_once).unwrap();
        assert_eq!(pieces.len(), if op == BoolOp::Union { 2 } else { 1 });
        assert_eq!(pieces.iter().filter(|p| kk.same_faces(&far, p).unwrap()).count(), pieces.len() - 1);
        assert!(!pieces.iter().any(|p| kk.same_faces(&plate, p).unwrap()), "the plate was changed");
    }
}

#[test]
fn a_line_in_two_straight_pieces_extrudes_to_one_side_face() {
    let p = |x, y| DVec3::new(x, y, 0.0);
    let curves = vec![
        PlanarCurve::Line { a: p(0.0, 0.0), b: p(-8.0, 0.0) },
        PlanarCurve::Line { a: p(-8.0, 0.0), b: p(-8.0, 4.0) },
        PlanarCurve::Line { a: p(-8.0, 4.0), b: p(8.0, 4.0) },
        PlanarCurve::Line { a: p(8.0, 4.0), b: p(8.0, 0.0) },
        PlanarCurve::Line { a: p(8.0, 0.0), b: p(0.0, 0.0) },
    ];
    let regions = k().planar_regions(frame(), &curves).unwrap();
    let faces = k().merge_faces(&regions).unwrap();
    assert_eq!(faces.len(), 1);
    let block = k().prism(&faces[0], DVec3::new(0.0, 0.0, 5.0)).unwrap();
    assert_eq!(k().face_count(&block).unwrap(), 6);
}

#[test]
fn a_bend_at_a_shared_end_keeps_two_side_faces() {
    let p = |x, y| DVec3::new(x, y, 0.0);
    let curves = vec![
        PlanarCurve::Line { a: p(0.0, 1.0), b: p(-8.0, 0.0) },
        PlanarCurve::Line { a: p(-8.0, 0.0), b: p(-8.0, 4.0) },
        PlanarCurve::Line { a: p(-8.0, 4.0), b: p(8.0, 4.0) },
        PlanarCurve::Line { a: p(8.0, 4.0), b: p(8.0, 0.0) },
        PlanarCurve::Line { a: p(8.0, 0.0), b: p(0.0, 1.0) },
    ];
    let faces = k().merge_faces(&k().planar_regions(frame(), &curves).unwrap()).unwrap();
    let block = k().prism(&faces[0], DVec3::new(0.0, 0.0, 5.0)).unwrap();
    assert_eq!(k().face_count(&block).unwrap(), 7);
}

#[test]
fn touching_regions_merge_into_one_face() {
    let mut curves = rect_lines(0.0, 0.0, 20.0, 10.0);
    curves.push(PlanarCurve::Line { a: DVec3::new(10.0, 0.0, 0.0), b: DVec3::new(10.0, 10.0, 0.0) });
    let regions = k().planar_regions(frame(), &curves).unwrap();
    assert_eq!(regions.len(), 2);
    let faces = k().merge_faces(&regions).unwrap();
    assert_eq!(faces.len(), 1);
    assert!((k().mass_props(&faces[0]).unwrap().area - 200.0).abs() < 1e-6);
}

#[test]
fn a_line_in_two_pieces_off_line_by_solver_noise_extrudes_to_one_side_face() {
    // The far end of one half sits 4e-8 below the other's line, as a solved sketch leaves it.
    let p = |x, y| DVec3::new(x, y, 0.0);
    let curves = vec![
        PlanarCurve::Line { a: p(0.0, 0.0), b: p(-8.0, 2.9e-9) },
        PlanarCurve::Line { a: p(-8.0, 2.9e-9), b: p(-8.0, 4.0) },
        PlanarCurve::Line { a: p(-8.0, 4.0), b: p(8.0, 4.0) },
        PlanarCurve::Line { a: p(8.0, 4.0), b: p(8.0, -4.0e-8) },
        PlanarCurve::Line { a: p(8.0, -4.0e-8), b: p(0.0, 0.0) },
    ];
    let faces = k().merge_faces(&k().planar_regions(frame(), &curves).unwrap()).unwrap();
    let block = k().prism(&faces[0], DVec3::new(0.0, 0.0, 5.0)).unwrap();
    assert_eq!(k().face_count(&block).unwrap(), 6);
}

#[test]
fn a_line_from_the_outside_to_a_hole_leaves_no_wall_in_the_extrude() {
    let p = |x, y| DVec3::new(x, y, 0.0);
    let mut curves = rect_lines(-10.0, -10.0, 10.0, 10.0);
    curves.extend(rect_lines(-3.0, -3.0, 3.0, 3.0));
    curves.push(PlanarCurve::Line { a: p(0.0, -10.0), b: p(0.0, -3.0) });
    let regions = k().planar_regions(frame(), &curves).unwrap();
    let mut counts: Vec<u32> = regions
        .iter()
        .map(|r| {
            k().face_count(&k().prism(&k().merge_faces(std::slice::from_ref(r)).unwrap()[0], DVec3::new(0.0, 0.0, 5.0)).unwrap()).unwrap()
        })
        .collect();
    counts.sort();
    assert_eq!(counts, [6, 10], "the hole's block, and the ring with four walls in and four out");
}

#[test]
fn offset_inward_on_chamfered_and_angled_bodies() {
    let kk = k();
    let bx = kk.make_box(DVec3::ZERO, DVec3::splat(20.0)).unwrap();
    // 1. Box with all 4 top edges chamfered by 3 mm: every face moves both inward and past the chamfer.
    let top_edges: Vec<u32> = (0..kk.edge_count(&bx).unwrap())
        .filter(
            |&e| matches!(kk.edge_curve(&bx, e), Ok(EdgeCurve::Line { a, b }) if (a.z - 20.0).abs() < 1e-6 && (b.z - 20.0).abs() < 1e-6),
        )
        .collect();
    let ch4 = kk.chamfer_edges(&bx, &top_edges, 3.0).unwrap();
    let v0 = kk.mass_props(&ch4).unwrap().volume;
    for f in 0..kk.face_count(&ch4).unwrap() {
        for d in [-1.0, -3.0, -5.0, 1.0] {
            let r = kk.offset_faces(&ch4, &[f], d).unwrap();
            let vr = kk.mass_props(&r).unwrap().volume;
            if d < 0.0 {
                assert!(vr < v0, "ch4 face {f} d={d}: {vr} >= {v0}");
            } else {
                assert!(vr > v0, "ch4 face {f} d={d}: {vr} <= {v0}");
            }
        }
    }
    // 2. Box with all 12 edges chamfered by 2 mm: side, top, edge chamfer, and corner triangle all pull inward.
    let all_edges: Vec<u32> = (0..kk.edge_count(&bx).unwrap()).collect();
    let ch12 = kk.chamfer_edges(&bx, &all_edges, 2.0).unwrap();
    for f in 0..kk.face_count(&ch12).unwrap() {
        let n = kk.face_plane(&ch12, f).unwrap().unwrap().normal;
        if n.x > 0.99 || n.z > 0.99 || (n.x > 0.5 && n.z > 0.5) {
            kk.offset_faces(&ch12, &[f], -1.0).unwrap();
            kk.offset_faces(&ch12, &[f], -3.0).unwrap();
        }
    }
    // 3. All faces of a chamfered box offset outward together.
    let e_tr = (0..kk.edge_count(&bx).unwrap())
        .find(|&e| matches!(kk.edge_curve(&bx, e), Ok(EdgeCurve::Line { a, b }) if (a.x - 20.0).abs() < 1e-6 && (b.x - 20.0).abs() < 1e-6 && (a.z - 20.0).abs() < 1e-6 && (b.z - 20.0).abs() < 1e-6))
        .unwrap();
    let ch1 = kk.chamfer_edges(&bx, &[e_tr], 3.0).unwrap();
    let all_ch1: Vec<u32> = (0..kk.face_count(&ch1).unwrap()).collect();
    let grown = kk.offset_faces(&ch1, &all_ch1, 1.0).unwrap();
    assert!(kk.mass_props(&grown).unwrap().volume > kk.mass_props(&ch1).unwrap().volume);

    // 4. Stepped chamfered box (upper chamfered block on a wider base plate): pulling an upper side face inward
    // trims the upper block and its chamfers without slicing into the base plate below it.
    let base = kk.make_box(DVec3::new(-5.0, -5.0, -10.0), DVec3::new(30.0, 30.0, 10.0)).unwrap();
    let stepped = kk.boolean(BoolOp::Union, &base, &ch4).unwrap();
    let right = (0..kk.face_count(&stepped).unwrap())
        .find(|&f| kk.face_plane(&stepped, f).unwrap().is_some_and(|p| p.normal.x > 0.99 && (p.origin.x - 20.0).abs() < 1e-4))
        .unwrap();
    let trimmed = kk.offset_faces(&stepped, &[right], -5.0).unwrap();
    let b = kk.bounds(&trimmed).unwrap();
    assert!((b.max.x - 25.0).abs() < 1e-4, "base plate stays at x=25: {:?}", b);
    assert!(kk.mass_props(&trimmed).unwrap().volume < kk.mass_props(&stepped).unwrap().volume);

    // 5. U-shape guard: pulling one prong inward leaves the second prong untouched.
    let u_base = kk.make_box(DVec3::ZERO, DVec3::new(10.0, 20.0, 10.0)).unwrap();
    let p1 = kk.make_box(DVec3::new(10.0, 0.0, 0.0), DVec3::new(10.0, 5.0, 10.0)).unwrap();
    let p2 = kk.make_box(DVec3::new(10.0, 15.0, 0.0), DVec3::new(10.0, 5.0, 10.0)).unwrap();
    let u_shape = kk.boolean(BoolOp::Union, &kk.boolean(BoolOp::Union, &u_base, &p1).unwrap(), &p2).unwrap();
    let p1_tip = (0..kk.face_count(&u_shape).unwrap())
        .find(|&f| {
            kk.face_plane(&u_shape, f).unwrap().is_some_and(|p| p.normal.x > 0.99 && (p.origin.x - 20.0).abs() < 1e-4 && p.origin.y < 10.0)
        })
        .unwrap();
    let u_pulled = kk.offset_faces(&u_shape, &[p1_tip], -3.0).unwrap();
    // Only prong 1 lost 3 * 5 * 10 = 150 mm^3; prong 2 still reaches x=20.
    let expected_vol = kk.mass_props(&u_shape).unwrap().volume - 150.0;
    assert!((kk.mass_props(&u_pulled).unwrap().volume - expected_vol).abs() < 1e-3);
    assert!((kk.bounds(&u_pulled).unwrap().max.x - 20.0).abs() < 1e-4);
}

#[test]
fn shell_circle_to_slot_loft_and_duct() {
    let kk = k();
    let f_bot = PlaneFrame { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Y };
    let circle_reg = kk.planar_regions(f_bot, &[PlanarCurve::Circle { center: DVec3::ZERO, radius: 15.0 }]).unwrap().remove(0);
    let f_top = PlaneFrame { origin: DVec3::new(0.0, 0.0, 30.0), x: DVec3::X, y: DVec3::Y };
    let z = 30.0;
    let slot_curves = vec![
        PlanarCurve::Line { a: DVec3::new(-20.0, -8.0, z), b: DVec3::new(20.0, -8.0, z) },
        PlanarCurve::Arc { a: DVec3::new(20.0, -8.0, z), mid: DVec3::new(28.0, 0.0, z), b: DVec3::new(20.0, 8.0, z) },
        PlanarCurve::Line { a: DVec3::new(20.0, 8.0, z), b: DVec3::new(-20.0, 8.0, z) },
        PlanarCurve::Arc { a: DVec3::new(-20.0, 8.0, z), mid: DVec3::new(-28.0, 0.0, z), b: DVec3::new(-20.0, -8.0, z) },
    ];
    let slot_reg = kk.planar_regions(f_top, &slot_curves).unwrap().remove(0);
    let loft = kk.loft(&[circle_reg.clone(), slot_reg.clone()]).unwrap();
    let open_loft: Vec<u32> =
        (0..kk.face_count(&loft).unwrap()).filter(|&f| kk.face_plane(&loft, f).unwrap().is_some_and(|p| p.normal.z.abs() > 0.99)).collect();
    let loft_vol = kk.mass_props(&loft).unwrap().volume;
    let loft_shelled = kk.shell_corners(&loft, &open_loft, 2.0, false).unwrap();
    let loft_after = kk.mass_props(&loft_shelled).unwrap().volume;
    assert!(loft_after > 4000.0 && loft_after < loft_vol * 0.4, "loft shell vol {loft_after} / {loft_vol}");
    // Oversized wall thickness (exceeding the slot's 8 mm half-width) must be refused.
    assert!(kk.shell_corners(&loft, &open_loft, 10.0, false).is_err());

    // Cylinder + circle-to-slot loft + extruded slot unioned into one duct, shelled open at both ends and at one end.
    let bot_cyl = kk.prism(&circle_reg, DVec3::new(0.0, 0.0, -10.0)).unwrap();
    let top_slot = kk.prism(&slot_reg, DVec3::new(0.0, 0.0, 5.0)).unwrap();
    let duct = kk.boolean(BoolOp::Union, &kk.boolean(BoolOp::Union, &loft, &bot_cyl).unwrap(), &top_slot).unwrap();
    let top_face =
        (0..kk.face_count(&duct).unwrap()).find(|&f| kk.face_plane(&duct, f).unwrap().is_some_and(|p| p.normal.z > 0.99)).unwrap();
    let bot_face =
        (0..kk.face_count(&duct).unwrap()).find(|&f| kk.face_plane(&duct, f).unwrap().is_some_and(|p| p.normal.z < -0.99)).unwrap();
    let both = kk.shell_corners(&duct, &[top_face, bot_face], 2.0, false).unwrap();
    let top_only = kk.shell_corners(&duct, &[top_face], 2.0, false).unwrap();
    let v_both = kk.mass_props(&both).unwrap().volume;
    let v_top = kk.mass_props(&top_only).unwrap().volume;
    // Closing the bottom disc adds a 2 mm thick disc of inner radius 13 mm: pi * 13^2 * 2 ≈ 1061.85 mm^3.
    let disc = std::f64::consts::PI * 13.0 * 13.0 * 2.0;
    assert!(((v_top - v_both) - disc).abs() < 20.0, "bottom disc diff={} expected={disc}", v_top - v_both);
}
