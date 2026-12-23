//! Undo and redo, failures that leave the document alone, and the parametric history: editing, deleting,
//! suppressing and merging steps.

use serde_json::json;
use shapecraft_doc::Pick;

use super::transform::{add_holed_plate, bossed_plate, faces_where, holed_plate};
use super::{session, top_face, volume};
use crate::{EngineError, Session};

#[test]
fn undo_redo_walks_history() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 5})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 2})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    s.execute("undo", &json!({})).unwrap();
    assert!(s.doc.bodies.is_empty());
    assert!(s.active_sketch.is_some(), "undo returns to the sketch");
    s.execute("redo", &json!({})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert_eq!(s.doc.history.len(), 2, "the sketch and its circle are one step");
}

#[test]
fn failures_leave_the_document_alone() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
    let id = s.doc.bodies[0].id;
    let history = s.doc.history.len();
    assert!(s.execute("fillet", &json!({"body": id.0, "radius": 100})).is_err());
    assert_eq!(s.doc.history.len(), history);
    assert!((volume(&mut s) - 1000.0).abs() < 1e-6);
    assert!(matches!(s.execute("nope", &json!({})), Err(EngineError::UnknownCommand(_))));
    assert!(matches!(s.execute("line", &json!({"a": [0, 0], "b": [1, 1]})), Err(EngineError::NotAvailable(_))));
}

#[test]
fn hostile_params_never_panic() {
    let mut s = session();
    let junk = [
        json!(null),
        json!([]),
        json!({"distance": "x"}),
        json!({"corner": [1e308, -1e308], "opposite": [f64::MAX, 0]}),
        json!({"picks": [{"kind": "face", "body": 99, "face": 4294967295u64}]}),
        json!({"plane": "zz"}),
        json!({"path": ""}),
        json!({"items": [1, 2, 3], "by": [1, 2]}),
        json!({"radius": -1, "edges": [1, 2]}),
    ];
    for c in crate::registry() {
        for j in &junk {
            let _ = s.execute(c.id, j);
        }
    }
}

#[test]
fn preview_changes_nothing() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let history = s.doc.history.len();
    let doc = s.preview("extrude", &json!({"sketch": 1, "region": 0, "distance": 3})).unwrap();
    assert_eq!(doc.bodies.len(), 1);
    assert!(s.doc.bodies.is_empty());
    assert_eq!(s.doc.history.len(), history);
    assert!(s.active_sketch.is_some());
    assert!(s.preview("extrude", &json!({"sketch": 1, "region": 0, "distance": 0})).is_err());
}

#[test]
fn parametric_history_rebuilds_from_edited_steps() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    let sketch = s.active_sketch.unwrap();
    s.execute("select", &json!({"picks": [{"kind": "region", "sketch": sketch.0, "region": 0}]})).unwrap();
    s.execute("extrude", &json!({"distance": 5})).unwrap();
    s.execute("extrude", &json!({"distance": 5})).unwrap();
    s.execute("rename", &json!({"item": s.doc.bodies[0].id.0, "name": "Block"})).unwrap();
    let labels: Vec<&str> = s.doc.history.iter().filter(|h| !h.quiet).map(|h| h.label.as_str()).collect();
    assert_eq!(labels, ["Sketch 01", "Extrude 01", "Extrude 02"]);
    assert_eq!(crate::history::profile_count(&s.doc.history[1]), Some(1));

    // A longer first extrusion: the second one (on the cap face) still follows.
    s.execute("edit_step", &json!({"step": 1, "params": {"distance": 8}})).unwrap();
    assert!((volume(&mut s) - 2600.0).abs() < 1e-6);
    assert_eq!(s.doc.bodies[0].name, "Block", "quiet steps replay too");
    assert_eq!(s.doc.history.len(), 4);

    // A step that can't be rebuilt changes nothing.
    assert!(s.execute("edit_step", &json!({"step": 1, "params": {"distance": 0}})).is_err());
    assert!((volume(&mut s) - 2600.0).abs() < 1e-6);

    s.execute("undo", &json!({})).unwrap();
    assert!((volume(&mut s) - 2000.0).abs() < 1e-6);

    // The history survives a save and load and can still be rebuilt.
    let dir = std::env::temp_dir().join(format!("shapecraft-history-{}", std::process::id()));
    s.execute("save", &json!({"path": dir.to_string_lossy()})).unwrap();
    let doc = shapecraft_doc::project::load(s.kernel.as_ref(), &dir).unwrap();
    let mut t = Session::with_document(s.kernel.clone(), doc, Some(dir.clone()));
    t.execute("edit_step", &json!({"step": 2, "params": {"distance": 1}})).unwrap();
    assert!((volume(&mut t) - 1200.0).abs() < 1e-6);
    let _ = std::fs::remove_dir_all(dir);
}

/// The project saved and opened again. The body must come back valid, as full and with every face as big as it was, and
/// still be good to cut, join and export.
fn reopened(steps: Vec<(&str, serde_json::Value)>) -> Session {
    let mut s = session();
    for (id, params) in steps {
        s.execute(id, &params).unwrap();
    }
    let areas = |s: &Session| {
        let m = s.doc.bodies[0].mesh.clone();
        let at = |i: u32| glam::DVec3::from_array(m.positions[i as usize].map(f64::from));
        let mut areas = vec![0.0; s.kernel.face_count(&s.doc.bodies[0].shape).unwrap() as usize];
        for (t, f) in m.indices.chunks(3).zip(&m.triangle_faces) {
            areas[*f as usize] += (at(t[1]) - at(t[0])).cross(at(t[2]) - at(t[0])).length() / 2.0;
        }
        areas
    };
    let sound = |s: &Session, shape: &shapecraft_kernel::Shape, what: &str| {
        assert!(s.kernel.is_valid(shape).unwrap(), "{what}");
        s.kernel.mass_props(shape).unwrap().volume
    };
    let before = areas(&s);
    let was = s.kernel.mass_props(&s.doc.bodies[0].shape).unwrap().volume;
    static OPENED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("shapecraft-dome-{}-{n}", std::process::id()));
    s.execute("save", &json!({"path": dir.to_string_lossy()})).unwrap();
    let doc = shapecraft_doc::project::load(s.kernel.as_ref(), &dir).unwrap();
    let mut back = Session::with_document(s.kernel.clone(), doc, None);
    let after = areas(&back);
    assert_eq!(before.len(), after.len());
    for (a, b) in before.iter().zip(&after) {
        assert!((a - b).abs() < 0.01 * a, "{before:?} {after:?}");
    }
    let now = sound(&back, &back.doc.bodies[0].shape, "reopened");
    assert!((was - now).abs() < 1e-3 * was, "{was} {now}");

    let step = dir.join("out.step");
    back.execute("export_step", &json!({"path": step.to_string_lossy()})).unwrap();
    let read = back.kernel.read_step(&step).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(read.len(), 1);
    let exported = sound(&back, &read[0], "exported");
    assert!((exported - now).abs() < 1e-3 * now, "{now} {exported}");

    // A pin through it: what the cut takes away and the union adds is the pin.
    let b = back.kernel.bounds(&back.doc.bodies[0].shape).unwrap();
    let (size, mid) = (b.max - b.min, (b.min + b.max) / 2.0);
    let (d, h) = (0.2 * size.min_element(), 1.2 * size.z);
    let at = [mid.x + 0.13 * size.x, mid.y + 0.07 * size.y, b.min.z - 0.1 * size.z];
    let with = |result: &str| {
        let mut s = back.fork();
        let id = s.doc.bodies[0].id.0;
        s.execute("primitive", &json!({"kind": "cylinder", "at": at, "diameter": d, "height": h, "result": result, "from": [id]})).unwrap();
        s.doc.bodies.iter().map(|b| sound(&s, &b.shape, result)).sum::<f64>()
    };
    let (cut, joined) = (with("subtract"), with("union"));
    let pin = std::f64::consts::PI * d * d / 4.0 * h;
    assert!(cut < now && now < joined && (joined - cut - pin).abs() < 5e-3 * now, "{cut} {now} {joined} {pin}");

    // As a closed hollow in a block, and each face by itself.
    let k = &s.kernel;
    let dome = &s.doc.bodies[0].shape;
    let block = k.make_box(b.min - 10.0, size + 20.0).unwrap();
    let hollow = k.boolean(shapecraft_kernel::BoolOp::Subtract, &block, dome).unwrap();
    let mut shapes = vec![hollow];
    shapes.extend((0..k.face_count(dome).unwrap()).map(|f| k.face(dome, f).unwrap()));
    std::fs::create_dir_all(&dir).unwrap();
    let read: Vec<_> = shapes
        .iter()
        .map(|shape| {
            k.write_step(std::slice::from_ref(shape), &step).unwrap();
            k.read_step_roots(&step).unwrap().remove(0)
        })
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    let left = sound(&s, &read[0], "hollow");
    let block = k.mass_props(&block).unwrap().volume;
    assert!((block - left - was).abs() < 5e-3 * was, "{block} less {was}: {left}");
    for (a, b) in shapes.iter().zip(&read).skip(1) {
        let (a, b) = (k.mass_props(a).unwrap().area, k.mass_props(b).unwrap().area);
        assert!((a - b).abs() < 0.01 * a, "sheet {a} {b}");
    }
    back
}

/// #157: a dome scaled out of round keeps its rim when the project is opened again.
#[test]
fn a_scaled_domes_rim_comes_back_whole() {
    reopened(vec![
        ("sketch", json!({"plane": "yz"})),
        ("arc", json!({"a": [0, 20], "b": [45, 0], "mid": [25, 14]})),
        ("arc", json!({"a": [0, 17], "b": [45, -3], "mid": [25, 11]})),
        ("line", json!({"a": [45, 0], "b": [45, -3]})),
        ("line", json!({"a": [0, 20], "b": [0, 17]})),
        ("revolve", json!({"sketch": 1, "region": 0, "angle": 180, "axis": {"origin": [0, 0, 0], "dir": [0, 0, 1]}, "result": "new"})),
        ("revolve", json!({"sketch": 1, "region": 0, "angle": -180, "axis": {"origin": [0, 0, 0], "dir": [0, 0, 1]}, "result": "union"})),
        ("translate", json!({"items": [2], "by": [47.4, -11.3, -0.9]})),
        ("scale", json!({"items": [2], "factors": [0.6, 0.6, 0.7]})),
    ]);
}

/// #157: one whose surface doesn't quite meet at the seam keeps its seam and tip, and is still a solid to cut.
#[test]
fn a_scaled_domes_tip_comes_back_whole() {
    let mut s = reopened(vec![
        ("sketch", json!({"plane": "xz"})),
        ("arc", json!({"a": [0, 16.07049576936298], "b": [82.07109776539941, 0], "mid": [45.13910377096968, 11.249347038554086]})),
        (
            "arc",
            json!({"a": [0, 13.917046239178148], "b": [82.07109776539941, -2.153449530184833], "mid": [45.13910377096968, 9.095897508369253]}),
        ),
        ("line", json!({"a": [82.07109776539941, 0], "b": [82.07109776539941, -2.153449530184833]})),
        ("line", json!({"a": [0, 16.07049576936298], "b": [0, 13.917046239178148]})),
        ("revolve", json!({"sketch": 1, "region": 0, "angle": 360, "axis": {"origin": [0, 0, 0], "dir": [0, 0, 1]}, "result": "new"})),
        ("offset_face", json!({"body": 2, "faces": [0], "distance": -0.3034568250367431})),
        ("translate", json!({"items": [2], "by": [41.4578639045896, -16.83060497732022, 5.469454648685282]})),
        ("scale", json!({"items": [2], "factors": [1.5549858976662996, 1.5549858976662996, 1.4439044197294069]})),
        ("scale", json!({"items": [2], "factors": [0.6506122091776191, 0.6506122091776191, 0.6506122091776191]})),
        ("rotate", json!({"items": [2], "origin": [0, 0, 0], "axis": [1, 0, 0], "angle": 90})),
        ("translate", json!({"items": [2], "by": [39.69504659062591, 0, 12.440717847853826]})),
    ]);
    let volume = |s: &Session| s.kernel.mass_props(&s.doc.bodies[0].shape).unwrap().volume;
    let whole = volume(&s);
    let bb = s.kernel.bounds(&s.doc.bodies[0].shape).unwrap();
    // A hole through the tip, along the dome's axis (Y).
    let mid = (bb.min + bb.max) / 2.0;
    s.execute("sketch", &json!({"plane": "xz"})).unwrap();
    s.execute("circle", &json!({"center": [mid.x, mid.z], "radius": 5})).unwrap();
    let sketch = s.active_sketch.unwrap().0;
    s.execute("extrude", &json!({"sketch": sketch, "region": 0, "distance": 200, "symmetric": true, "result": "subtract"})).unwrap();
    let cut = whole - volume(&s);
    // About 2 mm of wall, stretched: the disc's area times the thickness there.
    assert!(cut > 60.0 && cut < 300.0, "{whole} less {cut}");
}

/// #157: a dome's rim band keeps its seam on both sides of its surface.
#[test]
fn a_scaled_domes_band_comes_back_whole() {
    reopened(vec![
        ("sketch", json!({"plane":"yz"})),
        (
            "spline",
            json!({"points":[[0,61.298657779929485],[27.878567334732146,53.94281884633795],[55.75713466946429,24.519463111971795],[69.69641833683036,0]]}),
        ),
        (
            "spline",
            json!({"points":[[0,57.50551067959112],[27.878567334732146,50.14967174599958],[55.75713466946429,20.726316011633433],[69.69641833683036,-3.7931471003383637]]}),
        ),
        ("line", json!({"a":[69.69641833683036,0],"b":[69.69641833683036,-3.7931471003383637]})),
        ("line", json!({"a":[0,61.298657779929485],"b":[0,57.50551067959112]})),
        ("revolve", json!({"angle":360.0,"axis":{"dir":[0,0,1],"origin":[0,0,0]},"region":0,"result":"new","sketch":1})),
        ("offset_face", json!({"body":2,"distance":1.8174855493262765,"faces":[1]})),
        ("translate", json!({"by":[47.04493638020229,14.544933700616767,3.6101386404832283],"items":[2]})),
        ("scale", json!({"factors":[1.445940204310177,0.8489530451448313,0.5336532247649384],"items":[2]})),
        ("scale", json!({"factors":[1.1367184658412328,1.1367184658412328,0.35475527264070794],"items":[2]})),
        ("rotate", json!({"angle":90.0,"axis":[1,0,0],"items":[2],"origin":[0,0,0]})),
        ("translate", json!({"by":[21.55295625676672,0.0,14.77884334252402],"items":[2]})),
    ]);
}

/// #157: a dome that was offset can close to its tip before its surface ends.
#[test]
fn an_offset_domes_tip_comes_back_whole() {
    reopened(vec![
        ("sketch", json!({"plane":"yz"})),
        ("arc", json!({"a":[0,78.02078807539867],"b":[88.72322678155086,0],"mid":[48.79777472985298,54.61455165277906]})),
        ("line", json!({"a":[88.72322678155086,0],"b":[0,0]})),
        ("line", json!({"a":[0,0],"b":[0,78.02078807539867]})),
        ("revolve", json!({"angle":360.0,"axis":{"dir":[0,0,1],"origin":[0,0,0]},"region":0,"result":"new","sketch":1})),
        ("offset_face", json!({"body":2,"distance":-1.5222687660184997,"faces":[0]})),
        ("translate", json!({"by":[-15.323027811506705,32.562838861460904,15.92933660743985],"items":[2]})),
        ("scale", json!({"factors":[0.9841939042515058,0.9841939042515058,0.56152351474659],"items":[2]})),
        ("scale", json!({"factors":[0.9476994436289267,0.9476994436289267,0.9476994436289267],"items":[2]})),
        ("rotate", json!({"angle":94.40982695250284,"axis":[1,0,0],"items":[2],"origin":[0,0,0]})),
        ("translate", json!({"by":[36.859929091785574,0.0,-11.425889432596392],"items":[2]})),
    ]);
}

/// #157: a rim band that is read back the wrong way round is turned right again.
#[test]
fn a_scaled_domes_band_comes_back_the_right_way_round() {
    reopened(vec![
        ("sketch", json!({"plane":"xz"})),
        ("arc", json!({"a":[0,12.42892090910053],"b":[29.5046273344231,0],"mid":[16.227545033932707,8.70024463637037]})),
        ("arc", json!({"a":[0,9.575741601659677],"b":[29.5046273344231,-2.853179307440852],"mid":[16.227545033932707,5.847065328929517]})),
        ("line", json!({"a":[29.5046273344231,0],"b":[29.5046273344231,-2.853179307440852]})),
        ("line", json!({"a":[0,12.42892090910053],"b":[0,9.575741601659677]})),
        ("revolve", json!({"angle":360.0,"axis":{"dir":[0,0,1],"origin":[0,0,0]},"region":0,"result":"new","sketch":1})),
        ("offset_face", json!({"body":2,"distance":2.529252867870566,"faces":[1]})),
        ("translate", json!({"by":[-5.040764922535345,32.02560181269581,-17.526223023173007],"items":[2]})),
        ("scale", json!({"factors":[1.261857172087038,1.261857172087038,1.1860285006255153],"items":[2]})),
        ("scale", json!({"factors":[0.8946208416621796,0.8946208416621796,0.8946208416621796],"items":[2]})),
        ("rotate", json!({"angle":90.0,"axis":[0,1,0],"items":[2],"origin":[0,0,0]})),
        ("translate", json!({"by":[10.32438580594831,0.0,9.649373584589746],"items":[2]})),
    ]);
}

/// #157: one whose band had its seam laid across its surface, both curves of it.
#[test]
fn a_scaled_domes_slanted_seam_is_put_straight() {
    reopened(vec![
        ("sketch", json!({"plane":"yz"})),
        (
            "spline",
            json!({"points":[[0,45.11428448787418],[19.975180892555326,39.700570349329276],[39.95036178511065,18.045713795149673],[49.93795223138831,0]]}),
        ),
        (
            "spline",
            json!({"points":[[0,43.31274825732409],[19.975180892555326,37.899034118779184],[39.95036178511065,16.244177564599582],[49.93795223138831,-1.8015362305500917]]}),
        ),
        ("line", json!({"a":[49.93795223138831,0],"b":[49.93795223138831,-1.8015362305500917]})),
        ("line", json!({"a":[0,45.11428448787418],"b":[0,43.31274825732409]})),
        ("revolve", json!({"angle":360.0,"axis":{"dir":[0,0,1],"origin":[0,0,0]},"region":0,"result":"new","sketch":1})),
        ("offset_face", json!({"body":2,"distance":2.4304340034593332,"faces":[1]})),
        ("translate", json!({"by":[-9.726710314221208,-40.833067007873545,15.678829214237844],"items":[2]})),
        ("scale", json!({"factors":[0.7078507814203334,1.5397189467647565,0.7651168449684216],"items":[2]})),
        ("scale", json!({"factors":[1.5061175133762386,1.5061175133762386,1.5061175133762386],"items":[2]})),
        ("rotate", json!({"angle":90.0,"axis":[1,0,0],"items":[2],"origin":[0,0,0]})),
        ("translate", json!({"by":[-13.280943756126831,0.0,11.70271441170253],"items":[2]})),
    ]);
}

/// #157: a solid one whose wire was turned round, but not the tip in it.
#[test]
fn a_solid_domes_tip_goes_with_its_wire() {
    reopened(vec![
        ("sketch", json!({"plane":"yz"})),
        ("arc", json!({"a":[0,22.63270530628624],"b":[23.647957535779224,0],"mid":[13.006376644678573,15.842893714400367]})),
        ("line", json!({"a":[23.647957535779224,0],"b":[0,0]})),
        ("line", json!({"a":[0,0],"b":[0,22.63270530628624]})),
        ("revolve", json!({"angle":360.0,"axis":{"dir":[0,0,1],"origin":[0,0,0]},"region":0,"result":"new","sketch":1})),
        ("translate", json!({"by":[14.171914767128044,-15.297603859191724,-0.5874246124877338],"items":[2]})),
        ("scale", json!({"factors":[1.3227795399281008,1.3227795399281008,0.45582804437776325],"items":[2]})),
        ("scale", json!({"factors":[1.0126107768797292,1.0126107768797292,1.4668065560469405],"items":[2]})),
        ("rotate", json!({"angle":90.0,"axis":[1,0,0],"items":[2],"origin":[0,0,0]})),
        ("translate", json!({"by":[-32.17104721683573,0.0,13.641665080631697],"items":[2]})),
    ]);
}

/// #157: one that only lost its seam the second time it was read, on a surface that runs past its whole turn.
#[test]
fn a_reopened_dome_can_be_saved_again() {
    reopened(vec![
        ("sketch", json!({"plane":"xz"})),
        ("arc", json!({"a":[0,63.201212441953196],"b":[105.28227847192575,0],"mid":[57.905253159559166,44.240848709367235]})),
        ("line", json!({"a":[105.28227847192575,0],"b":[0,0]})),
        ("line", json!({"a":[0,0],"b":[0,63.201212441953196]})),
        ("revolve", json!({"angle":360.0,"axis":{"dir":[0,0,1],"origin":[0,0,0]},"region":0,"result":"new","sketch":1})),
        ("translate", json!({"by":[-32.970818923785814,5.87614005223346,-10.971318970237203],"items":[2]})),
        ("scale", json!({"factors":[1.3631135923620332,1.3631135923620332,0.6862952953266239],"items":[2]})),
        ("scale", json!({"factors":[1.5222131076113428,1.5222131076113428,0.7383802986380814],"items":[2]})),
        ("rotate", json!({"angle":90.0,"axis":[0,1,0],"items":[2],"origin":[0,0,0]})),
        ("translate", json!({"by":[-45.91904372544573,0.0,-8.273202903819357],"items":[2]})),
    ]);
}

/// #157: one whose rim swung back across its surface in the last few points.
#[test]
fn a_domes_rim_swinging_back_is_drawn_again() {
    reopened(vec![
        ("sketch", json!({"plane":"yz"})),
        (
            "spline",
            json!({"points":[[0,36.059343355229785],[29.64426171851468,31.732222152602212],[59.28852343702936,14.423737342091915],[74.1106542962867,0]]}),
        ),
        ("line", json!({"a":[74.1106542962867,0],"b":[0,0]})),
        ("line", json!({"a":[0,0],"b":[0,36.059343355229785]})),
        ("revolve", json!({"angle":360.0,"axis":{"dir":[0,0,1],"origin":[0,0,0]},"region":0,"result":"new","sketch":1})),
        ("translate", json!({"by":[-4.027378943803129,21.202228958630258,-8.413040273540284],"items":[2]})),
        ("scale", json!({"factors":[0.7187679963829684,0.7187679963829684,0.37501625715823345],"items":[2]})),
        ("scale", json!({"factors":[0.8984285754480077,1.0813656136412577,0.5530961444564118],"items":[2]})),
        ("rotate", json!({"angle":31.99848775090942,"axis":[0,0,1],"items":[2],"origin":[0,0,0]})),
        ("translate", json!({"by":[-46.78936869493888,0.0,8.096368715864692],"items":[2]})),
    ]);
}

/// #157: cuts of one whose rim and seam end a hair apart on its surface took away all of it.
#[test]
fn a_reopened_domes_corners_reach_its_curves() {
    reopened(vec![
        ("sketch", json!({"plane":"xz"})),
        ("arc", json!({"a":[0,10.171440523171553],"b":[42.84083507976354,0],"mid":[23.56245929386995,7.120008366220087]})),
        ("line", json!({"a":[42.84083507976354,0],"b":[0,0]})),
        ("line", json!({"a":[0,0],"b":[0,10.171440523171553]})),
        ("revolve", json!({"angle":360.0,"axis":{"dir":[0,0,1],"origin":[0,0,0]},"region":0,"result":"new","sketch":1})),
        ("offset_face", json!({"body":2,"distance":-0.5845841467090902,"faces":[0]})),
        ("translate", json!({"by":[-14.908140963107272,-38.472978928328175,-10.109197032211386],"items":[2]})),
        ("scale", json!({"factors":[1.2378454122393814,1.2378454122393814,1.2378454122393814],"items":[2]})),
        ("scale", json!({"factors":[1.5406534915385013,1.5248234309517543,0.4574019688733292],"items":[2]})),
        ("rotate", json!({"angle":90.0,"axis":[0,0,1],"items":[2],"origin":[0,0,0]})),
        ("translate", json!({"by":[-42.35375811134803,0.0,-1.5058852836955552],"items":[2]})),
    ]);
}

/// #157: the same with an offset surface.
#[test]
fn a_reopened_offset_domes_corners_reach_its_curves() {
    reopened(vec![
        ("sketch", json!({"plane":"xz"})),
        (
            "spline",
            json!({"points":[[0,48.3394448380346],[23.828658865426966,42.53871145747045],[47.65731773085393,19.33577793521384],[59.57164716356741,0]]}),
        ),
        (
            "spline",
            json!({"points":[[0,46.79548685050406],[23.828658865426966,40.99475346993991],[47.65731773085393,17.791819947683297],[59.57164716356741,-1.5439579875305418]]}),
        ),
        ("line", json!({"a":[59.57164716356741,0],"b":[59.57164716356741,-1.5439579875305418]})),
        ("line", json!({"a":[0,48.3394448380346],"b":[0,46.79548685050406]})),
        ("revolve", json!({"angle":360.0,"axis":{"dir":[0,0,1],"origin":[0,0,0]},"region":0,"result":"new","sketch":1})),
        ("offset_face", json!({"body":2,"distance":1.7933779524611717,"faces":[2]})),
        ("translate", json!({"by":[43.619220149262716,45.51425504670448,-11.96030968839207],"items":[2]})),
        ("scale", json!({"factors":[0.9084540126515704,0.9084540126515704,0.9084540126515704],"items":[2]})),
        ("scale", json!({"factors":[1.2682822651825871,1.2682822651825871,1.2682822651825871],"items":[2]})),
        ("rotate", json!({"angle":-69.31488877421964,"axis":[1,0,0],"items":[2],"origin":[0,0,0]})),
        ("translate", json!({"by":[-3.923186419175728,0.0,-14.038734900495156],"items":[2]})),
    ]);
}

/// #157: an offset surface whose seam was dropped gets it back.
#[test]
fn an_offset_surface_gets_its_seam_back() {
    reopened(vec![
        ("sketch", json!({"plane":"yz"})),
        (
            "spline",
            json!({"points":[[0,128.01359428600705],[51.6174939509997,112.6519629716862],[103.2349879019994,51.20543771440282],[129.04373487749925,0]]}),
        ),
        ("line", json!({"a":[129.04373487749925,0],"b":[0,0]})),
        ("line", json!({"a":[0,0],"b":[0,128.01359428600705]})),
        ("revolve", json!({"angle":360.0,"axis":{"dir":[0,0,1],"origin":[0,0,0]},"region":0,"result":"new","sketch":1})),
        ("offset_face", json!({"body":2,"distance":-1.0337782169991727,"faces":[0]})),
        ("translate", json!({"by":[-11.624821876410593,46.196210637437574,-4.704024188896096],"items":[2]})),
        ("scale", json!({"factors":[1.208544179493694,1.208544179493694,1.208544179493694],"items":[2]})),
        ("scale", json!({"factors":[0.8046073095850986,0.8046073095850986,0.8046073095850986],"items":[2]})),
        ("rotate", json!({"angle":-102.37948353882223,"axis":[0,0,1],"items":[2],"origin":[0,0,0]})),
        ("translate", json!({"by":[-21.340133935904593,0.0,4.60057882753987],"items":[2]})),
    ]);
}

#[test]
fn editing_a_sketch_in_the_past_rebuilds_later_steps() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    let sketch = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": sketch.0, "region": 0, "distance": 5})).unwrap();
    assert!((volume(&mut s) - 1000.0).abs() < 1e-6);

    s.execute("edit_sketch_step", &json!({"step": 0})).unwrap();
    assert_eq!(s.active_sketch, Some(sketch));
    // The model stays as it stands (#108, as observed): the extrusion is shown while its sketch is open.
    assert_eq!(s.doc.bodies.len(), 1, "the later steps stay applied");
    assert_eq!(s.doc.future.len(), 1);
    s.execute("circle", &json!({"center": [10, 5], "radius": 2})).unwrap();
    assert_eq!(s.doc.history.len(), 1, "the new curve joins the sketch step");
    assert!((volume(&mut s) - 1000.0).abs() > 1e-6, "the extrusion follows the sketch while it's open");
    s.execute("exit_sketching", &json!({})).unwrap();
    assert!(s.doc.future.is_empty());
    assert_eq!(s.doc.bodies.len(), 1, "the extrusion came back");
    assert!((volume(&mut s) - 1000.0).abs() > 1e-6, "and follows the edited sketch");
    let labels: Vec<&str> = s.doc.history.iter().filter(|h| !h.quiet).map(|h| h.label.as_str()).collect();
    assert_eq!(labels, ["Sketch 01", "Extrude 01"]);

    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.doc.future.len(), 1, "undo goes back into the sketch");
    assert_eq!(s.active_sketch, Some(sketch));
}

#[test]
fn leaving_a_sketch_unchanged_does_not_run_the_later_steps_again() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    let sketch = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": sketch.0, "region": 0, "distance": 5})).unwrap();
    // The first rebuild keeps what each step made (a plain command keeps the latest).
    s.execute("edit_step", &json!({"step": 1, "params": {"distance": 6}})).unwrap();
    let made = s.doc.bodies[0].mesh.clone();

    s.execute("edit_sketch_step", &json!({"step": 0})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!(std::sync::Arc::ptr_eq(&made, &s.doc.bodies[0].mesh), "the extrusion was taken from the last rebuild, not made again");
}

#[test]
fn a_change_in_a_past_sketch_runs_only_the_later_steps() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    let sketch = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": sketch.0, "region": 0, "distance": 5})).unwrap();
    s.execute("edit_sketch_step", &json!({"step": 0})).unwrap();
    crate::history::steps_run();
    s.execute("circle", &json!({"center": [10, 5], "radius": 2})).unwrap();
    assert_eq!(crate::history::steps_run(), 1, "the extrusion, not the sketch's own step");
    assert!((volume(&mut s) - 1000.0).abs() > 1e-6, "the extrusion follows the sketch");
}

#[test]
fn bodies_shown_while_a_past_sketch_is_edited_are_the_ones_leaving_it_makes() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let base = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": base.0, "region": 0, "distance": 10})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [40, 0], "opposite": [60, 20]})).unwrap();
    let second = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": second.0, "region": 0, "distance": 5})).unwrap();
    let step = s.doc.history.iter().rposition(|h| h.kind == "sketch").unwrap();
    s.execute("edit_sketch_step", &json!({"step": step})).unwrap();
    crate::history::steps_run();
    s.execute("circle", &json!({"center": [50, 10], "radius": 2})).unwrap();
    assert_eq!(crate::history::steps_run(), 1);
    let (count, shown) = (s.doc.bodies.len(), volume(&mut s));
    s.execute("exit_sketching", &json!({})).unwrap();
    assert_eq!(s.doc.bodies.len(), count);
    assert!((volume(&mut s) - shown).abs() < 1e-6);
}

/// A block, then a second sketch with its own extrusion: the session, the block's id and the second sketch's step.
fn two_parts() -> (Session, shapecraft_doc::ItemId, usize) {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let base = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": base.0, "region": 0, "distance": 10})).unwrap();
    let block = s.doc.bodies[0].id;
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [40, 0], "opposite": [60, 20]})).unwrap();
    let second = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": second.0, "region": 0, "distance": 5})).unwrap();
    let step = s.doc.history.iter().rposition(|h| h.kind == "sketch").unwrap();
    (s, block, step)
}

#[test]
fn a_body_deleted_while_a_past_sketch_is_open_is_gone_from_the_bodies_shown() {
    let (mut s, block, step) = two_parts();
    s.execute("edit_sketch_step", &json!({"step": step})).unwrap();
    s.execute("circle", &json!({"center": [50, 10], "radius": 2})).unwrap();
    s.execute("delete", &json!({"items": [block.0]})).unwrap();
    assert!(s.doc.body(block).is_none(), "right after the delete");
    s.execute("circle", &json!({"center": [45, 5], "radius": 1})).unwrap();
    assert!(s.doc.body(block).is_none(), "and after the next change to the sketch");
}

#[test]
fn a_primitive_added_while_a_past_sketch_is_open_is_among_the_bodies_shown() {
    let (mut s, _, step) = two_parts();
    s.execute("edit_sketch_step", &json!({"step": step})).unwrap();
    s.execute("circle", &json!({"center": [50, 10], "radius": 2})).unwrap();
    s.execute("primitive", &json!({"kind": "box", "at": [100, 0, 0]})).unwrap();
    assert_eq!(s.doc.bodies.len(), 3);
    s.execute("circle", &json!({"center": [45, 5], "radius": 1})).unwrap();
    assert_eq!(s.doc.bodies.len(), 3, "after the next change to the sketch");
}

#[test]
fn a_body_hidden_while_a_past_sketch_is_open_is_shown_hidden() {
    let (mut s, block, step) = two_parts();
    s.execute("edit_sketch_step", &json!({"step": step})).unwrap();
    s.execute("show_hide", &json!({"items": [block.0], "visible": false})).unwrap();
    assert_eq!(s.doc.body(block).map(|b| b.visible), Some(false));
}

#[test]
fn a_body_moved_while_a_past_sketch_is_open_is_shown_moved() {
    let (mut s, block, step) = two_parts();
    s.execute("edit_sketch_step", &json!({"step": step})).unwrap();
    s.execute("translate", &json!({"items": [block.0], "by": [0, 0, 30]})).unwrap();
    let top = s.doc.body(block).and_then(|b| b.mesh.bounds()).map(|b| b.1[2].round());
    assert_eq!(top, Some(40.0));
}

#[test]
fn deleting_a_history_step_rebuilds_without_it() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    let sk = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": sk.0, "region": 0, "distance": 5})).unwrap();
    s.execute("fillet", &json!({"radius": 1, "body": s.doc.bodies[0].id.0})).unwrap();
    let filleted = volume(&mut s);
    assert!(filleted < 1000.0);
    // Without the fillet: the plain block.
    s.execute("delete_step", &json!({"step": 2})).unwrap();
    assert!((volume(&mut s) - 1000.0).abs() < 1e-6);
    assert_eq!(s.doc.history.len(), 2);
    // Without the sketch the extrusion can't be rebuilt: it stays in the History marked as failing, as the
    // reference marks steps that lost what they were built on, and undo brings everything back.
    s.execute("delete_step", &json!({"step": 0})).unwrap();
    assert_eq!(s.doc.history.len(), 1);
    assert!(s.doc.history[0].error.is_some());
    assert!(s.doc.bodies.is_empty());
    s.execute("undo", &json!({})).unwrap();
    assert!((volume(&mut s) - 1000.0).abs() < 1e-6);
    s.execute("undo", &json!({})).unwrap();
    assert!((volume(&mut s) - filleted).abs() < 1e-6);
}

#[test]
fn variables_drive_history_steps() {
    let mut s = session();
    s.execute("set_variable", &json!({"name": "depth", "value": "2 cm"})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let sk = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": sk.0, "region": 0, "distance": "depth / 2"})).unwrap();
    assert!((volume(&mut s) - 1000.0).abs() < 1e-6);
    // Changing the variable rebuilds the extrusion.
    s.execute("set_variable", &json!({"name": "depth", "value": 40})).unwrap();
    assert!((volume(&mut s) - 2000.0).abs() < 1e-6);
    // Renaming breaks the step that uses the old name, so it's refused; so is deleting it.
    assert!(s.execute("set_variable", &json!({"name": "depth", "value": 40, "rename": "d"})).is_err());
    assert!(s.execute("delete_variable", &json!({"name": "depth"})).is_err());
    assert!(s.execute("set_variable", &json!({"name": "2bad", "value": 1})).is_err());
    assert!(s.execute("set_variable", &json!({"name": "x", "value": "x + 1"})).is_err());
    // History edits can use variables too.
    s.execute("set_variable", &json!({"name": "tall", "value": "depth * 1.5"})).unwrap();
    s.execute("edit_step", &json!({"step": 1, "params": {"distance": "tall"}})).unwrap();
    assert!((volume(&mut s) - 6000.0).abs() < 1e-6);
    s.execute("undo", &json!({})).unwrap();
    assert!((volume(&mut s) - 2000.0).abs() < 1e-6);
}

#[test]
fn amend_replaces_the_last_step() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"center": [0, 0], "size": [4, 5]})).unwrap();
    let sk = s.active_sketch.unwrap().0;
    s.execute("exit_sketching", &json!({})).unwrap();
    let pull = |d: f64| json!({"sketch": sk, "region": 0, "distance": d});
    s.execute("extrude", &pull(2.0)).unwrap();
    // Pulled again: the same step, now 3 mm; the preview shows it without changing anything.
    let shown = s.preview_amend("extrude", &pull(1.0)).unwrap();
    assert_eq!(shown.bodies.len(), 1);
    assert!((volume(&mut s) - 40.0).abs() < 1e-6);
    let steps = s.doc.history.len();
    s.amend("extrude", &pull(3.0)).unwrap();
    assert_eq!(s.doc.history.len(), steps);
    assert!((volume(&mut s) - 60.0).abs() < 1e-6);
    // A failing amend leaves the step alone; one undo takes the whole pull back.
    assert!(s.amend("extrude", &pull(f64::NAN)).is_err());
    assert!((volume(&mut s) - 60.0).abs() < 1e-6);
    s.execute("undo", &json!({})).unwrap();
    assert!(s.doc.bodies.is_empty());
    // Dragged back to nothing: the step goes without a redo.
    s.execute("extrude", &pull(2.0)).unwrap();
    assert!(s.drop_last_step());
    assert!(s.doc.bodies.is_empty());
}

#[test]
fn a_step_taken_back_leaves_redo_as_it_was() {
    let mut s = session();
    let block = |x: f64| json!({"kind": "box", "at": [x, 0, 0], "length": 5, "width": 5, "height": 5});
    for x in [0.0, 20.0, 40.0] {
        s.execute("primitive", &block(x)).unwrap();
    }
    s.execute("undo", &json!({})).unwrap();
    let depth = s.undo_depth();
    // Taken back and made again, as often as it likes, also on a copy.
    for _ in 0..2 {
        s.execute("set_breakpoint", &json!({"before": 1})).unwrap();
        assert!(!s.can_redo());
        s = s.fork();
        assert!(s.take_back_last_step());
        assert_eq!((s.can_redo(), s.undo_depth(), s.doc.bodies.len()), (true, depth, 2));
    }
    s.execute("redo", &json!({})).unwrap();
    assert_eq!((s.doc.bodies.len(), s.can_redo()), (3, false));
    // Something done since: what was cleared doesn't belong there any more.
    s.execute("undo", &json!({})).unwrap();
    s.execute("set_breakpoint", &json!({"before": 1})).unwrap();
    s.execute("primitive", &block(60.0)).unwrap();
    assert!(s.take_back_last_step() && s.take_back_last_step());
    assert_eq!((s.can_redo(), s.doc.bodies.len()), (false, 2));
}

/// The models kept after each step come back too: a step's look needs no rebuild.
#[test]
fn a_step_taken_back_or_refused_leaves_the_models_kept() {
    let (mut s, step) = mirrored_box(true);
    assert!(s.step_mirrored(step).is_some());
    s.execute("set_breakpoint", &json!({"before": 1})).unwrap();
    assert!(s.take_back_last_step());
    assert!(s.step_mirrored(step).is_some(), "taken back");
    let nothing = json!({"step": step, "params": {"items": []}});
    assert!(s.execute("edit_step", &nothing).is_err());
    assert!(s.step_mirrored(step).is_some(), "refused");
}

/// A project just opened keeps no models: those made since the step stay when it is taken back or refused.
#[test]
fn a_step_taken_back_or_refused_leaves_the_models_made_since() {
    let (s, step) = mirrored_box(true);
    let opened = || Session::with_document(s.kernel.clone(), s.doc.clone(), None);
    let mut taken_back = opened();
    taken_back.execute("set_breakpoint", &json!({"before": step})).unwrap();
    assert!(taken_back.take_back_last_step());
    assert!(taken_back.model_before(step).is_some(), "taken back");
    let mut refused = opened();
    assert!(refused.execute("edit_step", &json!({"step": step, "params": {"items": []}})).is_err());
    assert!(refused.model_before(step).is_some(), "refused");
}

#[test]
fn undo_steps_back_selections() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let out = s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
    let body = shapecraft_doc::ItemId(out.value["body"].as_u64().unwrap());
    let cap = s.selection.clone();
    assert!(!cap.is_empty(), "the extrusion leaves its cap selected");
    // Selecting the body (a selection-only step), then undoing it brings the cap back.
    let before = s.selection.clone();
    s.selection = vec![Pick::Body { body }];
    s.record_selection(before, s.active_sketch);
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.selection, cap);
    s.execute("redo", &json!({})).unwrap();
    assert_eq!(s.selection, vec![Pick::Body { body }]);
    // Undoing a model step brings back what was selected before it.
    let face = Pick::Face { body, face: 0 };
    s.selection = vec![face];
    s.record_selection(vec![Pick::Body { body }], s.active_sketch);
    s.execute("fillet", &json!({"body": body.0, "edges": [0], "radius": 1})).unwrap();
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.selection, vec![face]);
}

#[test]
fn history_steps_related_to_a_body() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [30, 0], "opposite": [40, 10]})).unwrap();
    let out = s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
    let second = shapecraft_doc::ItemId(out.value["body"].as_u64().unwrap());
    let first = s.doc.bodies.iter().find(|b| b.id != second).unwrap().id;
    s.execute("fillet", &json!({"body": first.0, "edges": [0], "radius": 1})).unwrap();
    let labels = |rel: Vec<bool>, s: &crate::Session| {
        s.doc.history.iter().zip(rel).filter(|(_, r)| *r).map(|(h, _)| h.label.clone()).collect::<Vec<_>>()
    };
    assert_eq!(labels(s.related_steps(&[second], &[]).unwrap(), &s), ["Sketch 02", "Extrude 02"]);
    assert_eq!(labels(s.related_steps(&[first], &[]).unwrap(), &s), ["Sketch 01", "Extrude 01", "Fillet 01"]);
}

#[test]
fn undo_after_leaving_a_sketch_goes_back_into_it() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let sketch = s.active_sketch;
    let selection = s.selection.clone();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.selection.clear();
    // What the workspace records when the sketch is left with no command changing the document.
    s.record_selection(selection.clone(), sketch);
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.active_sketch, sketch);
    assert_eq!(s.selection, selection);
    assert_eq!(s.active_sketch().map(|k| k.entities.len()), Some(4), "the rectangle is still there");
}

#[test]
fn merged_steps_replay_and_undo() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let out = s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
    let body = out.value["body"].as_u64().unwrap();
    assert!(s.execute("merge_steps", &json!({})).unwrap().changed);
    assert_eq!(s.doc.history.len(), 1);
    assert_eq!(s.doc.history[0].label, "Merged Steps");
    assert!(s.doc.sketches.is_empty(), "sketches go by default");
    assert!((volume(&mut s) - 1000.0).abs() < 1e-3);
    // Later steps build on the merged model, and editing them replays through it.
    let top = top_face(&mut s);
    s.execute("extrude", &json!({"body": body, "face": top, "distance": 5})).unwrap();
    assert!((volume(&mut s) - 1500.0).abs() < 1e-3);
    s.execute("edit_step", &json!({"step": 1, "params": {"distance": 2}})).unwrap();
    assert!((volume(&mut s) - 1200.0).abs() < 1e-3, "{}", volume(&mut s));
    assert_eq!(s.doc.bodies[0].id.0, body, "ids survive the merge");
    s.execute("undo", &json!({})).unwrap();
    s.execute("undo", &json!({})).unwrap();
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.doc.history.len(), 2, "undo brings the steps back");
    assert_eq!(s.doc.sketches.len(), 1);
}

#[test]
fn suppress_breakpoint_and_failing_steps() {
    let mut s = session();
    // Steps: 0 sketch A, 1 extrude A, 2 fillet A, 3 sketch B (apart), 4 extrude B.
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    let a = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": a.0, "region": 0, "distance": 5})).unwrap();
    let body_a = s.doc.bodies[0].id;
    s.execute("fillet", &json!({"radius": 1, "body": body_a.0})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [50, 0], "opposite": [60, 10]})).unwrap();
    let b = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": b.0, "region": 0, "distance": 10})).unwrap();
    assert_eq!(s.doc.history.len(), 5);
    let full = volume(&mut s);

    // Suppressing the first extrusion: the fillet on its body fails, the other body still builds (ids stay put).
    s.execute("suppress_step", &json!({"step": 1})).unwrap();
    assert!(s.doc.history[1].suppressed);
    assert!(s.doc.history[2].error.is_some(), "the fillet lost its body");
    assert!(s.doc.history[4].error.is_none(), "{:?}", s.doc.history[4].error);
    assert_eq!(s.doc.bodies.len(), 1);
    assert!((volume(&mut s) - 1000.0).abs() < 1e-6);
    // Back again: everything works.
    s.execute("suppress_step", &json!({"step": 1})).unwrap();
    assert!(s.doc.history.iter().all(|h| h.error.is_none() && !h.suppressed));
    assert!((volume(&mut s) - full).abs() < 1e-6);

    // A breakpoint after the fillet: the second body waits; a new step goes in before the breakpoint.
    s.execute("set_breakpoint", &json!({"before": 3})).unwrap();
    assert!(s.at_breakpoint() && !s.editing_past());
    assert_eq!(s.doc.history.len(), 3);
    assert_eq!(s.doc.bodies.len(), 1);
    s.execute("rename", &json!({"item": body_a.0, "name": "Part"})).unwrap();
    assert_eq!(s.doc.history.len(), 4, "the rename is logged before the breakpoint");
    s.execute("rename_step", &json!({"step": 1, "name": "Base"})).unwrap();
    assert_eq!(s.doc.history[1].label, "Base");
    assert!(s.execute("rename_step", &json!({"step": 1, "name": "  "})).is_err());
    // Removing it brings the held steps back.
    s.execute("set_breakpoint", &json!({})).unwrap();
    assert!(s.doc.future.is_empty());
    assert_eq!(s.doc.history.len(), 6);
    assert!((volume(&mut s) - full).abs() < 1e-6);
    s.execute("undo", &json!({})).unwrap();
    assert!(s.at_breakpoint());
}

#[test]
fn a_steps_profile_can_be_picked_again() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 10})).unwrap();
    s.execute("line", &json!({"a": [-12, 0], "b": [12, 0]})).unwrap();
    let sk = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": sk.0, "region": 0, "distance": 5})).unwrap();
    let half = s.kernel.mass_props(&s.doc.bodies[0].shape).unwrap().volume;
    let step = s.all_steps().iter().position(|h| h.kind == "extrude").unwrap();
    s.execute("edit_step", &json!({"step": step, "params": {"sketch": sk.0, "region": 0, "regions": [0, 1]}})).unwrap();
    let whole = s.kernel.mass_props(&s.doc.bodies[0].shape).unwrap().volume;
    assert!((whole - 2.0 * half).abs() < 1e-3, "{half} → {whole}");
    // Variables with a type and the new functions drive steps too.
    s.execute("set_variable", &json!({"name": "depth", "value": "max(3, 2) * 2 mm", "kind": "length"})).unwrap();
    s.execute("set_variable", &json!({"name": "turn", "value": "atan2(1, 1)", "kind": "angle"})).unwrap();
    assert_eq!(s.doc.variables[1].kind, shapecraft_doc::VarKind::Angle);
    s.execute("edit_step", &json!({"step": step, "params": {"distance": "depth"}})).unwrap();
    let bb = s.kernel.bounds(&s.doc.bodies[0].shape).unwrap();
    assert!((bb.max.z - 6.0).abs() < 1e-6);
    assert!(s.execute("set_variable", &json!({"name": "x", "value": "1", "kind": "volume"})).is_err());
}

/// Changing a late step rebuilds from the step before it, not from an empty document: an import's file isn't read
/// again (here it's gone by then, and the import still stands), while changing the import itself does read it.
#[test]
fn editing_a_late_step_leaves_the_steps_before_it_alone() {
    let dir = std::env::temp_dir().join(format!("sc-replay-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("block.step");
    let mut a = session();
    a.execute("sketch", &json!({"plane": "xy"})).unwrap();
    a.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    a.execute("extrude", &json!({"sketch": a.active_sketch.unwrap().0, "region": 0, "distance": 4})).unwrap();
    a.execute("export_step", &json!({"path": file})).unwrap();

    let mut s = session();
    s.execute("import_file", &json!({"path": file})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [20, 0], "opposite": [30, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 2})).unwrap();
    let last = s.doc.history.len() - 1;
    // The model after each step was kept as the steps were made: even the first change doesn't read the file.
    std::fs::remove_file(&file).unwrap();
    s.execute("edit_step", &json!({"step": last, "params": {"distance": 3}})).unwrap();
    s.execute("edit_step", &json!({"step": last, "params": {"distance": 5}})).unwrap();
    assert!(s.doc.history.iter().all(|h| h.error.is_none()), "{:?}", s.doc.history.iter().map(|h| &h.error).collect::<Vec<_>>());
    assert_eq!(s.doc.bodies.len(), 2);
    assert!((volume(&mut s) - (400.0 + 500.0)).abs() < 1e-6);
    // The import changed: it runs again and its file is gone, so the change is refused and the model stays.
    assert!(s.execute("edit_step", &json!({"step": 0, "params": {"heal": "speed"}})).is_err());
    assert_eq!(s.doc.bodies.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn history_groups_hold_steps_through_rebuilds() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let sk = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": sk.0, "region": 0, "distance": 5})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [30, 0], "radius": 3})).unwrap();
    let sk2 = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": sk2.0, "region": 0, "distance": 4})).unwrap();
    let n = s.all_steps().len();
    let g = s.execute("group_steps", &json!({"steps": [n - 2, n - 1]})).unwrap().value["group"].as_u64().unwrap();
    assert_eq!(g, 1);
    let named = |s: &Session| s.all_steps().iter().filter_map(|h| h.group.as_ref().map(|g| g.name.clone())).collect::<Vec<_>>();
    assert_eq!(named(&s), ["Group 01", "Group 01"]);
    // A rebuild (suppress and back) keeps the group; renaming renames every member.
    s.execute("suppress_step", &json!({"step": 1})).unwrap();
    s.execute("suppress_step", &json!({"step": 1})).unwrap();
    s.execute("rename_group", &json!({"group": g, "name": "Peg"})).unwrap();
    assert_eq!(named(&s), ["Peg", "Peg"]);
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(named(&s), ["Group 01", "Group 01"]);
    // Ungroup keeps the steps; delete takes them with it.
    s.execute("ungroup_steps", &json!({"group": g})).unwrap();
    assert!(named(&s).is_empty() && s.all_steps().len() == n);
    s.execute("undo", &json!({})).unwrap();
    s.execute("delete_group", &json!({"group": g})).unwrap();
    assert_eq!(s.all_steps().len(), n - 2);
    assert_eq!(s.doc.bodies.len(), 1);
    assert!(s.execute("group_steps", &json!({"steps": []})).is_err());
}

#[test]
fn a_step_shows_what_it_added_and_what_it_took() {
    // #118: a block extruded onto a body is what that step added; a shell is what it took away.
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [5, 5], "opposite": [9, 8]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 15, "result": "union"})).unwrap();
    s.rebuild_bodies().unwrap();
    let step = s.all_steps().len() - 1;
    let bounds = |ms: &[std::sync::Arc<shapecraft_kernel::Mesh>]| {
        ms.iter().flat_map(|m| m.positions.iter()).fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| {
            ([lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])], [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])])
        })
    };
    let added = s.step_added(step).expect("kept");
    let (lo, hi) = bounds(&added);
    assert!(lo.iter().zip([5.0, 5.0, 10.0]).all(|(a, b)| (a - b).abs() < 1e-3), "only the part above the box: {lo:?}");
    assert!(hi.iter().zip([9.0, 8.0, 15.0]).all(|(a, b)| (a - b).abs() < 1e-3), "{hi:?}");
    assert!(s.step_removed(step).unwrap().is_empty(), "the block took nothing");
}

/// #108: a body moved after a sketch stays where it was moved while that sketch is open again (as observed: the
/// later steps stay applied), and new curves still go into the sketch's own step.
#[test]
fn an_older_sketch_opens_with_the_later_moves_applied() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let base = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": base.0, "region": 0, "distance": 10})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [40, 0], "opposite": [60, 20]})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    let body = s.doc.bodies[0].id;
    s.execute("translate", &json!({"items": [body.0], "by": [0, 50, 0]})).unwrap();
    let y = |s: &Session| s.doc.body(body).and_then(|b| b.mesh.bounds()).map(|b| b.0[1] as f64);
    assert_eq!(y(&s).map(f64::round), Some(50.0));
    let step = s.doc.history.iter().rposition(|h| h.kind == "sketch").unwrap();
    s.execute("edit_sketch_step", &json!({"step": step})).unwrap();
    assert_eq!(y(&s).map(f64::round), Some(50.0), "the body stays moved while the older sketch is open");
    s.execute("line", &json!({"a": [40, 0], "b": [60, 20]})).unwrap();
    assert_eq!(y(&s).map(f64::round), Some(50.0), "and after drawing in it");
    assert_eq!(s.doc.history.len(), step + 1, "the line went into the sketch's step");
    s.execute("exit_sketching", &json!({})).unwrap();
    assert_eq!(y(&s).map(f64::round), Some(50.0));
    assert!(s.doc.future.is_empty());
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(y(&s).map(f64::round), Some(50.0), "undo back into the sketch keeps it moved too");
}

/// #110: a renamed sketch opened again (Edit Sketch) kept its name: the Items row and the sketch's header showed the
/// name it was made with ("Sketch 01"), as if the rename hadn't happened, until the sketch was closed.
#[test]
fn a_renamed_sketch_keeps_its_name_while_it_is_edited() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    let sketch = s.active_sketch.unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("rename", &json!({"item": sketch.0, "name": "Piso-Debajo-Fondo"})).unwrap();
    assert_eq!(s.doc.item_name(sketch), Some("Piso-Debajo-Fondo"));
    s.execute("edit_sketch_step", &json!({"step": 0})).unwrap();
    assert_eq!(s.active_sketch, Some(sketch));
    assert_eq!(s.doc.item_name(sketch), Some("Piso-Debajo-Fondo"), "while the sketch is open");
    s.execute("circle", &json!({"center": [10, 5], "radius": 2})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    assert_eq!(s.doc.item_name(sketch), Some("Piso-Debajo-Fondo"), "after it closes");
}

/// A 20 × 10 rectangle whose bottom keeps its length, moved out of the way, pulled up 5.
fn pulled_up_with_a_moved_dimension() -> Session {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    s.execute("constrain", &json!({"kind": "distance", "entities": [0], "value": 20})).unwrap();
    let side = json!([{"kind": "segment", "entity": 0, "index": 0}]);
    s.execute("place_dimension", &json!({"kind": "distance", "elements": side, "along": 0.25, "out": -8})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
    s
}

fn moved_dimensions(s: &Session) -> Vec<shapecraft_doc::LineSpot> {
    let spot = |c: &shapecraft_doc::Constraint| if let shapecraft_doc::Constraint::Distance { spot, .. } = c { *spot } else { None };
    s.doc.sketches[0].constraints.iter().filter_map(spot).collect()
}

#[test]
fn a_moved_dimension_survives_a_rebuild() {
    let mut s = pulled_up_with_a_moved_dimension();
    s.execute("edit_step", &json!({"step": 1, "params": {"distance": 8}})).unwrap();
    assert!((volume(&mut s) - 1600.0).abs() < 1e-6);
    assert_eq!(moved_dimensions(&s), [shapecraft_doc::LineSpot { along: 0.25, out: -8.0 }]);
    assert_eq!(s.doc.history.iter().map(|h| (h.kind.as_str(), &h.error)).collect::<Vec<_>>(), [("sketch", &None), ("extrude", &None)]);
}

#[test]
fn a_moved_dimension_that_is_gone_fails_no_step() {
    let mut s = pulled_up_with_a_moved_dimension();
    let entry = s.doc.history[0].entries.iter_mut().find(|e| e.command == "place_dimension").unwrap();
    entry.params["elements"] = json!([{"kind": "segment", "entity": 1, "index": 0}]);
    s.execute("edit_step", &json!({"step": 1, "params": {"distance": 8}})).unwrap();
    assert!((volume(&mut s) - 1600.0).abs() < 1e-6);
    assert_eq!(moved_dimensions(&s), [], "nothing else moved instead");
    assert!(s.doc.history.iter().all(|h| h.error.is_none()));
}

fn deleted_length() -> Session {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [1, 1], "b": [21, 1]})).unwrap();
    s.execute("line", &json!({"a": [1, 10], "b": [31, 10]})).unwrap();
    s.execute("circle", &json!({"center": [50, 50], "radius": 5})).unwrap();
    s.execute("constrain", &json!({"kind": "parallel", "entities": [0, 1]})).unwrap();
    s.execute("constrain", &json!({"kind": "distance", "entities": [0], "value": 20})).unwrap();
    s.execute("constrain", &json!({"kind": "distance", "entities": [1], "value": 30})).unwrap();
    delete_first_length(&mut s);
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 5})).unwrap();
    s
}

fn delete_first_length(s: &mut Session) {
    s.execute("delete_constraint", &json!({"kind": "distance", "elements": [{"kind": "segment", "entity": 0, "index": 0}]})).unwrap();
}

fn assert_only_second_length(s: &Session) {
    use shapecraft_doc::{Constraint, Element};
    let lengths: Vec<_> = s.doc.sketches[0]
        .constraints
        .iter()
        .filter_map(|c| match c {
            Constraint::Distance { a: Element::Segment { entity, .. }, value, .. } => Some((*entity, *value)),
            _ => None,
        })
        .collect();
    assert_eq!(lengths, [(1, 30.0)]);
    assert!(s.doc.history.iter().all(|h| h.error.is_none()));
}

#[test]
fn a_deleted_dimension_stays_deleted_after_a_rebuild() {
    let mut s = deleted_length();
    s.doc.history[0].entries.retain(|e| e.params["kind"] != "parallel");
    s.execute("edit_step", &json!({"step": 1, "params": {"distance": 8}})).unwrap();
    assert_only_second_length(&s);
}

#[test]
fn a_rebuild_skips_deleting_a_dimension_that_is_gone() {
    let mut s = deleted_length();
    s.doc.history[0].entries.retain(|e| !(e.command == "constrain" && e.params["value"] == 20));
    s.execute("edit_step", &json!({"step": 1, "params": {"distance": 8}})).unwrap();
    assert_only_second_length(&s);
}

#[test]
fn a_dimension_deleted_in_an_older_sketch_stays_deleted() {
    let mut s = pulled_up_with_a_moved_dimension();
    s.execute("edit_sketch_step", &json!({"step": 0})).unwrap();
    delete_first_length(&mut s);
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("edit_sketch_step", &json!({"step": 0})).unwrap();
    assert!(moved_dimensions(&s).is_empty());
    s.execute("exit_sketching", &json!({})).unwrap();
    let dir = std::env::temp_dir().join(format!("sc-deleted-dimension-{}", std::process::id()));
    s.execute("save", &json!({"path": dir})).unwrap();
    let doc = shapecraft_doc::project::load(s.kernel.as_ref(), &dir).unwrap();
    let mut s = Session::with_document(s.kernel.clone(), doc, Some(dir.clone()));
    s.execute("edit_sketch_step", &json!({"step": 0})).unwrap();
    assert!(!s.active_sketch().unwrap().constraints.iter().any(|c| matches!(c, shapecraft_doc::Constraint::Distance { .. })));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A project just opened keeps no models after each step; made again in a fork and kept, what a step added is
/// known again.
#[test]
fn models_made_again_show_what_a_step_added_after_reopening() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [15, 2], "opposite": [30, 8]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 6, "result": "union"})).unwrap();
    let mut opened = Session::with_document(s.kernel.clone(), s.doc.clone(), None);
    let step = opened.all_steps().len() - 1;
    assert!(opened.step_added(step).is_none(), "nothing kept yet");
    let kept = opened.models_rebuilt().expect("replays");
    opened.keep_models(kept);
    let added = opened.step_added(step).expect("kept now");
    let lo_x = added.iter().flat_map(|m| m.positions.iter()).fold(f32::MAX, |l, p| l.min(p[0]));
    assert!((lo_x - 20.0).abs() < 1e-3, "only the part outside the box: {lo_x}");
}

/// An extrude joined through a body made all of its length, the part inside the body too.
#[test]
fn a_joined_extrude_made_its_whole_length() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [15, 2], "opposite": [30, 8]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 6, "result": "union"})).unwrap();
    let step = s.all_steps().len() - 1;
    let made = s.step_made(step).expect("models kept");
    let xs = made.iter().flat_map(|m| m.positions.iter()).map(|p| p[0]);
    let (lo, hi) = xs.fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(x), h.max(x)));
    assert!((lo - 15.0).abs() < 1e-3 && (hi - 30.0).abs() < 1e-3, "the whole block: {lo}..{hi}");
    assert_eq!(s.doc.bodies.len(), 1, "the model itself is left alone");
}

/// A 4 × 4 × 10 block patterned 4 times round Z, one of its copies landing in a 20 × 20 × 10 post: the session
/// and the pattern's step.
fn patterned(result: Option<&str>) -> (Session, usize) {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [30, 0, 0], "length": 4, "width": 4, "height": 10})).unwrap();
    let block = s.doc.bodies[0].id;
    s.execute("primitive", &json!({"kind": "box", "at": [0, 20, 0], "length": 20, "width": 20, "height": 10})).unwrap();
    let mut p = json!({"items": [block.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 4});
    if let Some(r) = result {
        p["result"] = json!(r);
    }
    s.execute("pattern_circular", &p).unwrap();
    let step = s.all_steps().len() - 1;
    (s, step)
}

#[test]
fn a_circular_pattern_step_made_its_copies_whatever_the_result() {
    for result in ["new", "union", "subtract", "intersect"] {
        let (s, step) = patterned(Some(result));
        let bodies = s.doc.bodies.len();
        assert_eq!(s.step_made(step).expect("models kept").len(), 3, "{result}: one mesh per copy");
        assert_eq!(s.step_sources(step).expect("models kept").len(), 1, "{result}: the block");
        // Only the post is changed, and only by a combining result.
        assert_eq!(s.step_changed_before(step).expect("models kept").len(), usize::from(result != "new"), "{result}");
        assert_eq!(s.doc.bodies.len(), bodies, "{result}: the model itself is left alone");
    }
}

#[test]
fn a_circular_pattern_step_took_only_what_subtract_or_intersect_took() {
    for (result, takes) in [("new", false), ("union", false), ("subtract", true), ("intersect", true)] {
        let (s, step) = patterned(Some(result));
        assert_eq!(!s.step_removed(step).expect("models kept").is_empty(), takes, "{result}");
    }
    // Union added the copy that reached the post.
    let (s, step) = patterned(Some("union"));
    assert!(!s.step_added(step).expect("models kept").is_empty());
}

#[test]
fn a_circular_pattern_of_the_selection_names_its_sources() {
    // No "items": the bodies come from the selection recorded with the step.
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [30, 0, 0], "length": 4, "width": 4, "height": 10})).unwrap();
    s.selection = vec![Pick::Body { body: s.doc.bodies[0].id }];
    s.execute("pattern_circular", &json!({"origin": [0, 0, 0], "axis": [0, 0, 1], "count": 4})).unwrap();
    let step = s.all_steps().len() - 1;
    assert_eq!(s.step_sources(step).expect("models kept").len(), 1);
}

/// A 4 × 4 × 10 block at the origin patterned 4 times 10 mm apart along X, its last copy (x 28..32) landing in a
/// 20 × 20 × 10 post at x 30..50: the session and the pattern's step.
fn lined(result: Option<&str>) -> (Session, usize) {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 4, "width": 4, "height": 10})).unwrap();
    let block = s.doc.bodies[0].id;
    s.execute("primitive", &json!({"kind": "box", "at": [40, 0, 0], "length": 20, "width": 20, "height": 10})).unwrap();
    let mut p = json!({"items": [block.0], "direction": [1, 0, 0], "spacing": 10, "count": 4});
    if let Some(r) = result {
        p["result"] = json!(r);
    }
    s.execute("pattern", &p).unwrap();
    let step = s.all_steps().len() - 1;
    (s, step)
}

#[test]
fn a_linear_pattern_step_made_its_copies_whatever_the_result() {
    for result in ["new", "union", "subtract", "intersect"] {
        let (s, step) = lined(Some(result));
        let bodies = s.doc.bodies.len();
        assert_eq!(s.step_made(step).expect("models kept").len(), 3, "{result}: one mesh per copy");
        assert_eq!(s.step_sources(step).expect("models kept").len(), 1, "{result}: the block");
        // Only the post is changed, and only by a combining result.
        assert_eq!(s.step_changed_before(step).expect("models kept").len(), usize::from(result != "new"), "{result}");
        assert_eq!(s.doc.bodies.len(), bodies, "{result}: the model itself is left alone");
    }
}

#[test]
fn a_linear_pattern_step_took_only_what_subtract_or_intersect_took() {
    for (result, takes) in [("new", false), ("union", false), ("subtract", true), ("intersect", true)] {
        let (s, step) = lined(Some(result));
        assert_eq!(!s.step_removed(step).expect("models kept").is_empty(), takes, "{result}");
    }
    // Union added the copy that reached the post.
    let (s, step) = lined(Some("union"));
    assert!(!s.step_added(step).expect("models kept").is_empty());
}

#[test]
fn a_linear_pattern_of_the_selection_names_its_sources() {
    // No "items": the bodies come from the selection recorded with the step.
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 4, "width": 4, "height": 10})).unwrap();
    s.selection = vec![Pick::Body { body: s.doc.bodies[0].id }];
    s.execute("pattern", &json!({"direction": [1, 0, 0], "spacing": 10, "count": 4})).unwrap();
    let step = s.all_steps().len() - 1;
    assert_eq!(s.step_sources(step).expect("models kept").len(), 1);
}

#[test]
fn a_circular_pattern_of_faces_added_to_its_body_and_made_no_body() {
    // A Ø40 × 30 cylinder with a 3 × 2 × 20 rib on its +X side, the rib repeated 6 times round Z.
    let mut s = session();
    s.execute("primitive", &json!({"kind": "cylinder", "diameter": 40, "height": 30})).unwrap();
    s.execute("primitive", &json!({"kind": "box", "at": [20.5, 0, 5], "length": 3, "width": 2, "height": 20})).unwrap();
    let (a, b) = (s.doc.bodies[0].id.0, s.doc.bodies[1].id.0);
    s.execute("union", &json!({"target": a, "tools": [b]})).unwrap();
    let v = s.execute("inspect", &json!({})).unwrap().value;
    let rib: Vec<u64> = v["bodies"][0]["faces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["center"][0].as_f64().is_some_and(|x| x > 19.0))
        .map(|f| f["face"].as_u64().unwrap())
        .collect();
    let body = s.doc.bodies[0].id;
    s.execute("pattern_circular", &json!({"body": body.0, "faces": rib, "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6})).unwrap();
    let step = s.all_steps().len() - 1;
    assert!(s.step_made(step).expect("models kept").is_empty());
    assert!(s.step_sources(step).expect("models kept").is_empty());
    assert!(!s.step_added(step).expect("models kept").is_empty(), "the five new ribs");
    assert!(s.step_removed(step).expect("models kept").is_empty());
}

/// Models made for the history before a step was deleted don't replace the ones kept for the history as it is, even
/// when there are more of them.
#[test]
fn models_for_an_older_history_dont_replace_valid_ones() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [40, 0], "opposite": [50, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5, "result": "new"})).unwrap();
    let mut opened = Session::with_document(s.kernel.clone(), s.doc.clone(), None);
    let stale = opened.models_rebuilt().expect("replays");
    opened.execute("delete_step", &json!({"step": 1})).unwrap();
    let last = opened.all_steps().len() - 1;
    assert!(opened.step_result(last).is_some(), "kept by the delete's own rebuild");
    assert!(!opened.keep_models(stale), "the older history's models aren't taken");
    assert!(opened.step_result(last).is_some(), "the valid ones stay");
}

#[test]
fn circular_pattern_steps_are_named_pattern_circular() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
    let id = s.doc.bodies[0].id;
    s.execute("pattern_circular", &json!({"items": [id.0], "origin": [-20, 0, 0], "axis": [0, 0, 1], "count": 3})).unwrap();
    assert_eq!(s.doc.history.last().unwrap().label, "Pattern - Circular 01");
}

#[test]
fn a_variable_inside_a_grid_pattern_rebuilds_it() {
    let mut s = session();
    // No other step holds text, so only the count inside `directions` uses the variable.
    s.execute("sketch", &json!({"origin": [0, 0, 0], "normal": [0, 0, 1]})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [2, 2]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 2})).unwrap();
    let id = s.doc.bodies[0].id;
    s.execute("set_variable", &json!({"name": "n", "value": 2})).unwrap();
    let dirs = json!([{"distance": 5, "count": "n"}, {"distance": 0, "count": 1}, {"distance": 0, "count": 1}]);
    s.execute("pattern", &json!({"items": [id.0], "directions": dirs})).unwrap();
    assert_eq!(s.doc.bodies.len(), 2);
    s.execute("set_variable", &json!({"name": "n", "value": 4})).unwrap();
    assert_eq!(s.doc.bodies.len(), 4);
}

/// Three closed sketches and an extrusion of the last one (steps 0 to 3), the second sketch's step holding a radius for
/// a line, which is always refused: it fails when it's run again, though nothing shows it yet.
fn second_sketch_no_longer_rebuilds() -> Session {
    let mut s = session();
    for x in [0, 40, 80] {
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [x, 0], "opposite": [x + 20, 10]})).unwrap();
        s.execute("exit_sketching", &json!({})).unwrap();
    }
    let last = s.doc.sketches[2].id;
    s.execute("extrude", &json!({"sketch": last.0, "region": 0, "distance": 5})).unwrap();
    let mut bad = s.doc.history[1].entries[1].clone();
    bad.command = "constrain".into();
    bad.params = json!({"sketch": s.doc.sketches[1].id.0, "entities": [0], "kind": "radius", "value": 5});
    s.doc.history[1].entries.push(bad);
    s
}

/// Runs a command that must be refused with `message` and leave everything as it was.
fn assert_refused(s: &mut Session, id: &str, params: serde_json::Value, message: &str) {
    let (doc, open, picked, kept, undo) = (s.doc.clone(), s.active_sketch, s.selection.clone(), s.replayed.clone(), s.undo_depth());
    let err = s.execute(id, &params).unwrap_err();
    assert_eq!(err.to_string(), message);
    assert_eq!(s.doc.history, doc.history);
    assert_eq!(s.doc.future, doc.future);
    assert_eq!(s.doc.sketches, doc.sketches);
    assert!(std::sync::Arc::ptr_eq(&s.doc.bodies[0].mesh, &doc.bodies[0].mesh));
    assert_eq!((s.active_sketch, &s.selection, s.undo_depth()), (open, &picked, undo));
    assert!(std::sync::Arc::ptr_eq(&s.replayed, &kept), "the models kept after each step stay kept");
}

/// Why the second sketch of [`second_sketch_no_longer_rebuilds`] is refused.
const NOT_ROUND: &str = "can't be rebuilt: a radius needs a circle or an arc";

#[test]
fn a_sketch_that_no_longer_rebuilds_does_not_open() {
    let mut s = second_sketch_no_longer_rebuilds();
    s.execute("rename_step", &json!({"step": 1, "name": "Slot"})).unwrap();
    s.selection = vec![Pick::Body { body: s.doc.bodies[0].id }];
    assert_refused(&mut s, "edit_sketch_step", json!({"step": 1}), &format!("Slot {NOT_ROUND}"));
}

#[test]
fn a_later_sketch_names_the_earlier_step_that_fails() {
    let mut s = second_sketch_no_longer_rebuilds();
    let held = s.doc.history[3].clone();
    s.doc.future = vec![shapecraft_doc::HistoryStep { label: "Breakpoint".into(), kind: "breakpoint".into(), ..Default::default() }, held];
    assert_refused(&mut s, "edit_sketch_step", json!({"step": 2}), &format!("Sketch 02 {NOT_ROUND}"));
}

#[test]
fn a_sketch_before_the_failing_step_still_opens() {
    let mut s = second_sketch_no_longer_rebuilds();
    let first = s.doc.sketches[0].id;
    s.execute("edit_sketch_step", &json!({"step": 1})).unwrap_err();
    s.execute("edit_sketch_step", &json!({"step": 0})).unwrap();
    assert_eq!(s.active_sketch, Some(first));
    s.execute("exit_sketching", &json!({})).unwrap();
    assert!(s.doc.future.is_empty());
    assert!(s.doc.history[1].error.is_some(), "leaving the sketch marks the later step that fails");
}

#[test]
fn a_step_already_marked_as_failing_does_not_block_other_sketches() {
    let mut s = second_sketch_no_longer_rebuilds();
    let third = s.doc.sketches[2].id;
    assert_eq!(s.rebuild_bodies().unwrap(), 1);
    s.execute("edit_sketch_step", &json!({"step": 2})).unwrap();
    assert_eq!(s.active_sketch, Some(third));
    s.execute("exit_sketching", &json!({})).unwrap();
}

#[test]
fn moving_a_curve_of_a_sketch_that_no_longer_rebuilds_is_refused() {
    let mut s = second_sketch_no_longer_rebuilds();
    s.selection = vec![Pick::SketchEntity { sketch: s.doc.sketches[1].id, entity: 0 }];
    assert_refused(&mut s, "translate", json!({"by": [1, 0, 0]}), &format!("Sketch 02 {NOT_ROUND}"));
}

#[test]
fn a_turn_by_the_axis_tool_has_its_own_name_and_count() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let out = s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
    let body = out.value["body"].as_u64().unwrap();
    let turn = json!({"items": [body], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 10});
    let by_tool = json!({"items": [body], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 10, "tool": "axis"});
    for params in [&turn, &by_tool, &turn, &by_tool] {
        s.execute("rotate", params).unwrap();
    }
    let turns = &s.doc.history[s.doc.history.len() - 4..];
    let labels: Vec<_> = turns.iter().map(|h| h.label.as_str()).collect();
    assert_eq!(labels, ["Rotate 01", "Rotate Around Axis 01", "Rotate 02", "Rotate Around Axis 02"]);
    assert!(turns.iter().all(|h| h.kind == "rotate"));
}

/// Two 10 mm boxes at x 0..10 and 30..40, and a turn of 20° about the line along Y through (0, 0, 10) with `extra`
/// merged into its parameters: a function of the boxes and the first one's top face gives it. The second box is
/// selected when it runs. Returns the turn's step.
fn axis_turned(extra: impl Fn(u64, u64, u64) -> serde_json::Value) -> (Session, usize) {
    let mut s = session();
    for x in [5, 35] {
        s.execute("primitive", &json!({"kind": "box", "at": [x, 5, 0], "length": 10, "width": 10, "height": 10})).unwrap();
    }
    let (first, second) = (s.doc.bodies[0].id, s.doc.bodies[1].id);
    let top = top_face(&mut s);
    let mut p = json!({"origin": [0, 0, 10], "axis": [0, 1, 0], "angle": 20, "tool": "axis"});
    for (k, v) in extra(first.0, second.0, top).as_object().unwrap() {
        p[k] = v.clone();
    }
    s.selection = vec![Pick::Body { body: second }];
    s.execute("rotate", &p).unwrap();
    let step = s.all_steps().len() - 1;
    (s, step)
}

/// Where a mesh starts and ends along X and Z.
fn span_xz(m: &shapecraft_kernel::Mesh) -> [f32; 4] {
    m.positions
        .iter()
        .fold([f32::MAX, f32::MIN, f32::MAX, f32::MIN], |[x0, x1, z0, z1], p| [x0.min(p[0]), x1.max(p[0]), z0.min(p[2]), z1.max(p[2])])
}

fn assert_span(m: &shapecraft_kernel::Mesh, want: [f32; 4]) {
    assert_span_within(m, want, 1e-3);
}

fn assert_span_within(m: &shapecraft_kernel::Mesh, want: [f32; 4], tol: f32) {
    let got = span_xz(m);
    assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < tol), "{got:?}, not {want:?}");
}

/// A round hole's mesh is made of flat strips, which can stop just short of its widest place.
fn assert_hole_span(m: &shapecraft_kernel::Mesh, want: [f32; 4]) {
    assert_span_within(m, want, 1e-2);
}

/// The second box where it stood.
const BOX_WAS: [f32; 4] = [30.0, 40.0, 0.0, 10.0];
/// The wedge the first box loses as its top tilts 20° about its edge at x 0: 10 − 10·tan 20° at its thick end.
const WEDGE_WAS: [f32; 4] = [0.0, 10.0, 6.3603, 10.0];

#[test]
fn a_turned_body_was_whole_where_it_stood() {
    // (At 5° the body still overlaps where it was.)
    for angle in [20, 5] {
        let (s, step) = axis_turned(|_, second, _| json!({"items": [second], "angle": angle}));
        let was = s.step_turned_from(step).expect("models kept");
        assert_eq!(was.len(), 1, "{angle}°");
        assert_span(&was[0], BOX_WAS);
    }
}

#[test]
fn a_turned_face_left_only_what_moved_away() {
    let (s, step) = axis_turned(|first, _, top| json!({"faces": [{"body": first, "faces": [top]}]}));
    let was = s.step_turned_from(step).expect("models kept");
    assert_eq!(was.len(), 1);
    assert_span(&was[0], WEDGE_WAS);
}

#[test]
fn a_turn_of_a_face_and_a_body_left_both() {
    let (s, step) = axis_turned(|first, second, top| json!({"items": [second], "faces": [{"body": first, "faces": [top]}]}));
    let was = s.step_turned_from(step).expect("models kept");
    assert_eq!(was.len(), 2);
    assert_span(&was[0], WEDGE_WAS);
    assert_span(&was[1], BOX_WAS);
}

#[test]
fn a_turn_of_the_selection_was_whole_too() {
    let (s, step) = axis_turned(|_, _, _| json!({}));
    let was = s.step_turned_from(step).expect("models kept");
    assert_eq!(was.len(), 1);
    assert_span(&was[0], BOX_WAS);
}

#[test]
fn only_an_axis_tool_turn_has_what_it_left() {
    let (s, step) = axis_turned(|_, second, _| json!({"items": [second], "tool": null}));
    assert!(s.step_turned_from(step).is_none(), "another turn");
    assert!(s.step_turned_from(step - 1).is_none(), "a box");
}

/// Two squares side by side in one sketch, the first pulled up to a 10 mm cube; the Extrude step's index with it.
fn cube_beside_a_square() -> (Session, usize) {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("rectangle", &json!({"corner": [20, 0], "opposite": [30, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
    let step = s.all_steps().len() - 1;
    (s, step)
}

#[test]
fn an_extrude_step_can_lose_its_last_profile_and_get_one_back() {
    let (mut s, step) = cube_beside_a_square();
    s.execute("edit_step", &json!({"step": step, "params": {"region": null, "regions": []}})).unwrap();
    assert!(s.doc.bodies.is_empty());
    let why = s.all_steps()[step].error.clone().unwrap();
    assert!(why.contains("Pick at least one sketch profile"), "{why}");
    s.execute("edit_step", &json!({"step": step, "params": {"region": 1, "regions": [1]}})).unwrap();
    assert!(s.all_steps()[step].error.is_none());
    assert_eq!(s.doc.bodies.len(), 1);
}

#[test]
fn a_fillet_after_an_emptied_extrude_comes_back_with_its_profile() {
    let (mut s, step) = cube_beside_a_square();
    let body = s.doc.bodies[0].id;
    s.execute("fillet", &json!({"body": body.0, "edges": [0], "radius": 1})).unwrap();
    let was = volume(&mut s);
    s.execute("edit_step", &json!({"step": step, "params": {"region": null, "regions": []}})).unwrap();
    assert!(s.all_steps()[step..].iter().all(|h| h.error.is_some()));
    s.execute("edit_step", &json!({"step": step, "params": {"region": 0, "regions": [0]}})).unwrap();
    assert!(s.all_steps().iter().all(|h| h.error.is_none()));
    assert!((volume(&mut s) - was).abs() < 1e-6);
}

#[test]
fn other_failing_step_edits_are_still_refused() {
    let (mut s, step) = cube_beside_a_square();
    assert!(s.execute("edit_step", &json!({"step": step, "params": {"regions": [99]}})).is_err());
    assert!(s.execute("edit_step", &json!({"step": step, "params": {"distance": 0}})).is_err());
    assert!(s.all_steps()[step].error.is_none());
    assert_eq!(s.doc.bodies.len(), 1);
}

/// Mirrors across the plane x = 20 with `params` merged in; the step it makes.
fn mirror_across_20(s: &mut Session, mut params: serde_json::Value) -> usize {
    params["origin"] = json!([20, 0, 0]);
    params["normal"] = json!([1, 0, 0]);
    s.execute("mirror", &params).unwrap();
    s.all_steps().len() - 1
}

/// Two 10 mm boxes at x 0..10 and 30..40, the second mirrored across x = 20, onto the first. The mirror's step.
fn mirrored_box(copy: bool) -> (Session, usize) {
    let mut s = session();
    for x in [5, 35] {
        s.execute("primitive", &json!({"kind": "box", "at": [x, 5, 0], "length": 10, "width": 10, "height": 10})).unwrap();
    }
    let second = s.doc.bodies[1].id;
    let step = mirror_across_20(&mut s, json!({"items": [second.0], "copy": copy}));
    (s, step)
}

/// The second box mirrored, where the first one stands.
const BOX_MADE: [f32; 4] = [0.0, 10.0, 0.0, 10.0];
/// The block's hole where it was, and mirrored.
const HOLE_WAS: [f32; 4] = [6.0, 14.0, 0.0, 10.0];
const HOLE_MADE: [f32; 4] = [26.0, 34.0, 0.0, 10.0];

#[test]
fn a_mirrored_body_is_what_the_step_made() {
    let (s, step) = mirrored_box(true);
    let m = s.step_mirrored(step).expect("models kept");
    assert_eq!((m.made.len(), m.was.len()), (1, 0));
    assert_span(&m.made[0], BOX_MADE);
}

#[test]
fn a_body_mirrored_without_a_copy_was_where_it_stood() {
    let (s, step) = mirrored_box(false);
    let m = s.step_mirrored(step).expect("models kept");
    assert_eq!((m.made.len(), m.was.len()), (1, 1));
    assert_span(&m.made[0], BOX_MADE);
    assert_span(&m.was[0], BOX_WAS);
}

#[test]
fn a_mirror_of_the_selection_made_its_copy_too() {
    let (mut s, _) = mirrored_box(true);
    s.selection = vec![Pick::Body { body: s.doc.bodies[1].id }];
    let step = mirror_across_20(&mut s, json!({}));
    let m = s.step_mirrored(step).expect("models kept");
    assert_eq!((m.made.len(), m.was.len()), (1, 0));
    assert_span(&m.made[0], BOX_MADE);
}

#[test]
fn a_mirrored_hole_is_only_the_new_hole() {
    let (mut s, body, wall) = holed_plate();
    let step = mirror_across_20(&mut s, json!({"faces": [{"body": body, "faces": [wall]}]}));
    let m = s.step_mirrored(step).expect("models kept");
    assert_eq!((m.made.len(), m.was.len()), (1, 0));
    assert_hole_span(&m.made[0], HOLE_MADE);
}

#[test]
fn a_hole_mirrored_without_a_copy_left_its_place() {
    let (mut s, body, wall) = holed_plate();
    let step = mirror_across_20(&mut s, json!({"faces": [{"body": body, "faces": [wall]}], "copy": false}));
    let m = s.step_mirrored(step).expect("models kept");
    assert_eq!((m.made.len(), m.was.len()), (1, 1));
    assert_hole_span(&m.made[0], HOLE_MADE);
    assert_hole_span(&m.was[0], HOLE_WAS);
}

#[test]
fn a_mirror_of_a_body_and_a_hole_made_both() {
    let (mut s, body, wall) = holed_plate();
    let (second, second_wall) = add_holed_plate(&mut s, 60.0, 0.0);
    // (The second one's hole goes with its body.)
    let faces = json!([{"body": body, "faces": [wall]}, {"body": second, "faces": [second_wall]}]);
    let step = mirror_across_20(&mut s, json!({"items": [second], "faces": faces, "copy": false}));
    let m = s.step_mirrored(step).expect("models kept");
    assert_eq!((m.made.len(), m.was.len()), (2, 2));
    assert_span(&m.made[0], [-60.0, -20.0, 0.0, 10.0]);
    assert_span(&m.was[0], [60.0, 100.0, 0.0, 10.0]);
    assert_hole_span(&m.made[1], HOLE_MADE);
    assert_hole_span(&m.was[1], HOLE_WAS);
}

#[test]
fn a_mirrored_boss_is_only_the_boss() {
    for copy in [true, false] {
        let (mut s, body, boss) = bossed_plate();
        let step = mirror_across_20(&mut s, json!({"faces": [{"body": body, "faces": boss}], "copy": copy}));
        let m = s.step_mirrored(step).expect("models kept");
        assert_eq!((m.made.len(), m.was.len()), (1, usize::from(!copy)), "copy {copy}");
        assert_span(&m.made[0], [27.0, 33.0, 10.0, 15.0]);
        if !copy {
            assert_span(&m.was[0], [7.0, 13.0, 10.0, 15.0]);
        }
    }
}

/// A slot from one end past the middle of a block: a second one from the other end would cut the block in two, so it
/// can be moved but not copied.
#[test]
fn a_slot_that_can_only_be_moved_shows_what_changed() {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [20, 20, 0], "length": 40, "width": 40, "height": 10})).unwrap();
    let body = s.doc.bodies[0].id.0;
    let slot = json!({"kind": "box", "at": [11, 20, 0], "length": 22, "width": 20, "height": 10, "result": "subtract", "from": [body]});
    s.execute("primitive", &slot).unwrap();
    let walls = faces_where(&s, body, |lo, hi| lo.y > 9.9 && hi.y < 30.1 && hi.x < 22.1);
    assert_eq!(walls.len(), 3, "two sides and the end");
    let faces = json!([{"body": body, "faces": walls}]);
    let copied = json!({"faces": faces, "origin": [20, 0, 0], "normal": [1, 0, 0], "copy": true});
    assert!(s.execute("mirror", &copied).is_err(), "a copy cuts the block in two");
    let step = mirror_across_20(&mut s, json!({"faces": faces, "copy": false}));
    let m = s.step_mirrored(step).expect("models kept");
    assert_eq!((m.made.len(), m.was.len()), (2, 0));
    assert_span(&m.made[0], [22.0, 40.0, 0.0, 10.0]);
    assert_span(&m.made[1], [0.0, 18.0, 0.0, 10.0]);
}

#[test]
fn only_a_mirror_has_a_mirrored_look() {
    let (s, step) = mirrored_box(true);
    assert!(s.step_result(step - 1).is_some() && s.step_mirrored(step - 1).is_none(), "a box");
    let (mut s, ..) = holed_plate();
    let extrude = s.all_steps().len() - 1;
    assert_eq!(s.doc.history[extrude].kind, "extrude");
    assert!(s.step_result(extrude).is_some() && s.step_mirrored(extrude).is_none(), "an extrude");
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [100, 0], "radius": 5})).unwrap();
    s.selection = vec![Pick::SketchEntity { sketch: s.active_sketch.unwrap(), entity: 0 }];
    let step = mirror_across_20(&mut s, json!({}));
    assert!(s.doc.history[step].entries.iter().any(|e| e.command == "mirror"));
    assert!(s.step_result(step).is_some() && s.step_mirrored(step).is_none(), "curves of a sketch");
}
