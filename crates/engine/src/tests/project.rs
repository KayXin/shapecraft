//! The project as a document: save and reload, appearances, materials, decals, reference images, folders and
//! saved views.

use serde_json::json;
use shapecraft_doc::Pick;

use super::{face_facing, session, volume};
use crate::Session;

#[test]
fn save_and_reload_round_trip() {
    let dir = std::env::temp_dir().join(format!("shapecraft-proj-{}", std::process::id()));
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xz"})).unwrap();
    s.execute("rectangle", &json!({"center": [0, 0], "size": [4, 6]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 3})).unwrap();
    s.execute("save", &json!({"path": dir.to_string_lossy()})).unwrap();
    let kernel = crate::tests::kernel();
    let doc = shapecraft_doc::project::load(kernel.as_ref(), &dir).unwrap();
    assert_eq!(doc.bodies.len(), 1);
    assert_eq!(doc.sketches.len(), 1);
    assert_eq!(doc.bodies[0].name, "Body 01");
    let mut s2 = Session::with_document(kernel, doc, Some(dir.clone()));
    assert!((volume(&mut s2) - 72.0).abs() < 1e-6);
    assert_eq!(s2.doc.next_body_name(), "Body 02");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_save_cut_short_leaves_the_last_project_openable() {
    let dir = std::env::temp_dir().join(format!("shapecraft-cut-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = session();
    let body = |s: &mut Session, x: f64| {
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"center": [x, 0], "size": [4, 4]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 2})).unwrap();
    };
    let save = json!({"path": dir.to_string_lossy()});
    body(&mut s, 0.0);
    s.execute("save", &save).unwrap();
    let kernel = crate::tests::kernel();

    // What a save dying partway leaves: new bodies under the other name, project.json not yet swapped.
    std::fs::write(dir.join("bodies-next.step"), b"half a file").unwrap();
    std::fs::write(dir.join(".~project.json.tmp"), b"{").unwrap();
    assert_eq!(shapecraft_doc::project::load(&*kernel, &dir).unwrap().bodies.len(), 1);

    // The next saves take turns and clean up after themselves.
    body(&mut s, 10.0);
    for name in ["bodies-next.step", "bodies.step"] {
        s.execute("save", &save).unwrap();
        assert!(dir.join(name).exists(), "{name}");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "{name}");
        assert_eq!(shapecraft_doc::project::load(&*kernel, &dir).unwrap().bodies.len(), 2);
    }

    // The name comes from a file, so it can't point anywhere else.
    let json = std::fs::read_to_string(dir.join("project.json")).unwrap();
    std::fs::write(dir.join("project.json"), json.replace("\"bodies_file\": \"bodies.step\"", "\"bodies_file\": \"../secret.step\""))
        .unwrap();
    assert!(shapecraft_doc::project::load(&*kernel, &dir).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn appearances_apply_undo_and_save() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"center": [0, 0], "size": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 3})).unwrap();
    let id = s.doc.bodies[0].id.0;
    s.execute("set_appearance", &json!({"items": [id], "appearance": "brass"})).unwrap();
    assert_eq!(s.doc.bodies[0].appearance.as_ref().unwrap().name, "Brass");
    s.execute("undo", &json!({})).unwrap();
    assert!(s.doc.bodies[0].appearance.is_none());
    s.execute(
        "set_appearance",
        &json!({"items": [id], "appearance": {"name": "Mine", "color": [2.0, 0.5, -1.0], "metal": 0.5, "gloss": 0.5}}),
    )
    .unwrap();
    assert_eq!(s.doc.bodies[0].appearance.as_ref().unwrap().color, [1.0, 0.5, 0.0], "clamped");
    assert!(s.execute("set_appearance", &json!({"items": [id], "appearance": "unobtainium"})).is_err());
    let dir = std::env::temp_dir().join(format!("shapecraft-look-{}", std::process::id()));
    s.execute("save", &json!({"path": dir.to_string_lossy()})).unwrap();
    let doc = shapecraft_doc::project::load(&*crate::tests::kernel(), &dir).unwrap();
    assert_eq!(doc.bodies[0].appearance.as_ref().unwrap().name, "Mine");
    let _ = std::fs::remove_dir_all(dir);
}

/// #105: an inserted picture moves, turns and copies with Move/Rotate, and undo puts it back.
#[test]
fn inserted_images_move_turn_and_copy() {
    let dir = std::env::temp_dir().join(format!("shapecraft-img-move-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pic = dir.join("pic.png");
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(4, 2, image::Rgba([10, 20, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    std::fs::write(&pic, &png).unwrap();
    let mut s = session();
    let id = s.execute("insert_image", &json!({"path": pic, "plane": "xy", "width": 40})).unwrap().value["image"].as_u64().unwrap();
    // The picture is selected after Insert: a move with no items moves it.
    s.execute("translate", &json!({"by": [5, 0, 7]})).unwrap();
    assert!(s.doc.images[0].plane.origin.distance(glam::DVec3::new(5.0, 0.0, 7.0)) < 1e-9);
    s.execute("rotate", &json!({"items": [id], "origin": [5, 0, 7], "axis": [1, 0, 0], "angle": 90})).unwrap();
    assert!(s.doc.images[0].plane.normal().distance(glam::DVec3::new(0.0, -1.0, 0.0)) < 1e-9, "stood up");
    let out = s.execute("translate", &json!({"items": [id], "by": [0, 0, 30], "copy": true})).unwrap();
    assert_eq!(s.doc.images.len(), 2);
    let copy = out.value["copies"][0].as_u64().unwrap();
    assert_eq!(s.selection, vec![Pick::Image { image: shapecraft_doc::ItemId(copy) }]);
    assert!(s.doc.images[1].plane.origin.distance(glam::DVec3::new(5.0, 0.0, 37.0)) < 1e-9);
    assert!(std::sync::Arc::ptr_eq(&s.doc.images[0].file, &s.doc.images[1].file), "the copy shares the picture");
    for _ in 0..3 {
        s.execute("undo", &json!({})).unwrap();
    }
    assert_eq!(s.doc.images.len(), 1);
    assert!(s.doc.images[0].plane.origin.length() < 1e-9, "back where it was inserted");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn reference_images_insert_resize_save_and_undo() {
    let dir = std::env::temp_dir().join(format!("shapecraft-img-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // A tiny 4×2 PNG.
    let pic = dir.join("pic.png");
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(4, 2, image::Rgba([10, 20, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    std::fs::write(&pic, &png).unwrap();
    let mut s = session();
    let out = s.execute("insert_image", &json!({"path": pic, "plane": "xz", "width": 40})).unwrap();
    let id = out.value["image"].as_u64().unwrap();
    assert_eq!(s.doc.images[0].size, glam::DVec2::new(40.0, 20.0));
    assert_eq!(s.selection, vec![Pick::Image { image: shapecraft_doc::ItemId(id) }]);
    s.execute("image_settings", &json!({"image": id, "width": 10, "opacity": 0.5})).unwrap();
    assert_eq!(s.doc.images[0].size, glam::DVec2::new(10.0, 5.0));
    // Its opacity alone isn't a step, and stays through a rebuild.
    let steps = |s: &Session| s.doc.history.iter().filter(|h| !h.quiet).count();
    let before = steps(&s);
    s.execute("image_settings", &json!({"image": id, "opacity": 0.25})).unwrap();
    assert_eq!(steps(&s), before);
    s.execute("image_settings", &json!({"image": id, "opacity": 0.5})).unwrap();
    assert!(s.execute("insert_image", &json!({"path": dir.join("missing.png")})).is_err());
    assert!(s.execute("image_settings", &json!({"image": id, "width": -1})).is_err());
    let proj = dir.join("proj");
    s.execute("save", &json!({"path": proj.to_string_lossy()})).unwrap();
    let doc = shapecraft_doc::project::load(&*crate::tests::kernel(), &proj).unwrap();
    assert_eq!(doc.images.len(), 1);
    assert_eq!(doc.images[0].pixels.0, 4);
    assert_eq!(doc.images[0].opacity, 0.5);
    s.execute("delete", &json!({})).unwrap();
    assert!(s.doc.images.is_empty());
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.doc.images.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saved_views_are_kept_with_the_project() {
    let dir = std::env::temp_dir().join(format!("shapecraft-views-{}", std::process::id()));
    let mut s = session();
    let view = json!({"target": [1, 2, 3], "yaw": 0.5, "pitch": 0.25, "distance": 80, "ortho": 1, "roll": 0});
    s.execute("save_view", &json!({"slot": 3, "view": view})).unwrap();
    assert!(s.doc.saved_views[2].is_some());
    assert!(s.execute("save_view", &json!({"slot": 9, "view": view})).is_err());
    assert!(s.execute("save_view", &json!({"slot": 1, "view": {"target": [0, 0, 0], "yaw": 0, "pitch": 0, "distance": -1}})).is_err());
    // A saved view can be renamed; updating it keeps the name; renaming an empty slot fails.
    s.execute("save_view", &json!({"slot": 3, "name": "  Front detail "})).unwrap();
    s.execute("save_view", &json!({"slot": 3, "view": view})).unwrap();
    assert!(s.execute("save_view", &json!({"slot": 4, "name": "x"})).is_err());
    s.execute("save", &json!({"path": dir.to_string_lossy()})).unwrap();
    let doc = shapecraft_doc::project::load(&*crate::tests::kernel(), &dir).unwrap();
    assert_eq!(doc.saved_views[2].as_ref().map(|v| v.distance), Some(80.0));
    assert_eq!(doc.saved_views[2].as_ref().map(|v| v.name.as_str()), Some("Front detail"));
    // Saving the same view again changed nothing, so the first undo takes the name back.
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.doc.saved_views[2].as_ref().map(|v| v.name.as_str()), Some(""));
    s.execute("undo", &json!({})).unwrap();
    assert!(s.doc.saved_views[2].is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn folders_carry_their_own_visibility_and_leave_items_alone() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let out = s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
    let body = out.value["body"].as_u64().unwrap();
    let folder = s.execute("new_folder", &json!({})).unwrap().value["folder"].as_u64().unwrap();
    assert_eq!(s.doc.folders[0].name, "Folder 01");
    s.execute("move_to_folder", &json!({"items": [body], "folder": folder})).unwrap();
    assert_eq!(s.doc.folder_of(shapecraft_doc::ItemId(body)), Some(shapecraft_doc::ItemId(folder)));
    // Hiding the folder hides what's in it in the view, without touching the items' own flags: showing it
    // brings their own states back, as they were left.
    s.execute("show_hide", &json!({"items": [folder]})).unwrap();
    assert!(!s.doc.folders[0].visible, "the folder carries its own flag");
    assert!(s.doc.bodies[0].visible, "the body keeps its own flag");
    assert!(!s.doc.item_shown(shapecraft_doc::ItemId(body)), "but nothing shows: the folder above it is hidden");
    s.execute("rename", &json!({"item": folder, "name": "Parts"})).unwrap();
    assert_eq!(s.doc.folders[0].name, "Parts");
    assert!(s.doc.history.iter().filter(|h| h.kind.contains("folder")).all(|h| h.quiet), "folders are bookkeeping");
    // Nested: a folder inside the first, never the first inside its own child.
    let inner = s.execute("new_folder", &json!({"parent": folder})).unwrap().value["folder"].as_u64().unwrap();
    assert_eq!(s.doc.folder_of(shapecraft_doc::ItemId(inner)), Some(shapecraft_doc::ItemId(folder)));
    assert!(s.execute("move_to_folder", &json!({"items": [folder], "folder": inner})).is_err());
    assert!(s.execute("place_item", &json!({"item": folder, "folder": inner})).is_err());
    s.execute("place_item", &json!({"item": body, "folder": inner})).unwrap();
    // Showing the folder brings the body's own state back: it was visible all along.
    s.execute("show_hide", &json!({"items": [folder]})).unwrap();
    assert!(s.doc.folders[0].visible, "the folder is shown again");
    assert!(s.doc.bodies[0].visible, "the body kept its own flag the whole time");
    assert!(s.doc.item_shown(shapecraft_doc::ItemId(body)), "shown again with the folder");
    // The body hides and shows on its own, no folder in the way.
    s.execute("show_hide", &json!({"items": [body]})).unwrap();
    assert!(!s.doc.bodies[0].visible && !s.doc.item_shown(shapecraft_doc::ItemId(body)));
    s.execute("show_hide", &json!({"items": [body]})).unwrap();
    assert!(s.doc.bodies[0].visible && s.doc.item_shown(shapecraft_doc::ItemId(body)));
    // Placed between two rows: its key falls between theirs.
    s.execute("place_item", &json!({"item": inner, "folder": null, "after": body, "before": folder})).unwrap();
    let k = |i: u64| s.doc.item_key(shapecraft_doc::ItemId(i));
    assert!(k(inner) > k(body).min(k(folder)) && k(inner) < k(body).max(k(folder)));
    s.execute("delete", &json!({"items": [folder]})).unwrap();
    s.execute("delete", &json!({"items": [inner]})).unwrap();
    assert!(s.doc.bodies.is_empty() && s.doc.folders.is_empty(), "a folder goes with what's in it");
}

#[test]
fn decals_place_move_save_and_stay_out_of_history() {
    let dir = std::env::temp_dir().join(format!("shapecraft-decal-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pic = dir.join("logo.png");
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(4, 2, image::Rgba([200, 20, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    std::fs::write(&pic, &png).unwrap();
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"center": [0, 0], "size": [10, 20]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 3})).unwrap();
    let steps = s.doc.history.len();
    let body = s.doc.bodies[0].id.0;
    let top = face_facing(&s, glam::DVec3::Z);
    let image = s.execute("import_decal", &json!({"path": pic})).unwrap().value["image"].as_u64().unwrap();
    assert_eq!(s.doc.decal_images[0].name, "logo");
    let out = s.execute("place_decal", &json!({"image": image, "body": body, "face": top, "point": [1, 2, 3]})).unwrap();
    let decal = out.value["decal"].as_u64().unwrap();
    let d = &s.doc.decals[0];
    assert!((d.normal - glam::DVec3::Z).length() < 1e-9, "the face's normal");
    assert!((d.up - glam::DVec3::Y).length() < 1e-9, "world Y on a face that looks up");
    assert!((d.size - 20.0).abs() < 1e-9, "1.0x is the body's size");
    assert_eq!(d.extent(s.doc.decal_images[0].aspect()), (20.0, 10.0));
    // Hostile values are clamped or refused.
    s.execute(
        "update_decal",
        &json!({"decal": decal, "scale": 50, "rotate": 30, "opacity": 0.5, "projection": "cylindrical", "extend": true}),
    )
    .unwrap();
    let d = &s.doc.decals[0];
    assert_eq!((d.scale, d.rotate, d.opacity, d.projection, d.extend), (10.0, 30.0, 0.5, shapecraft_doc::Projection::Cylindrical, true));
    assert!(s.execute("update_decal", &json!({"decal": decal, "projection": "spherical"})).is_err());
    assert!(s.execute("place_decal", &json!({"image": image, "body": body, "face": 999, "point": [0, 0, 3]})).is_err());
    assert!(s.execute("place_decal", &json!({"image": 12345, "body": body, "face": top, "point": [0, 0, 3]})).is_err());
    assert!(s.execute("place_decal", &json!({"image": image, "body": body, "face": top, "point": [0, 0, f64::NAN]})).is_err());
    // Moving to the side keeps up as near as it can.
    let side = face_facing(&s, glam::DVec3::X);
    s.execute("update_decal", &json!({"decal": decal, "body": body, "face": side, "point": [5, 0, 1.5]})).unwrap();
    let d = &s.doc.decals[0];
    assert_eq!(d.face, side);
    assert!((d.normal - glam::DVec3::X).length() < 1e-9 && (d.up - glam::DVec3::Z).length() < 1e-9);
    // Environment and camera.
    s.execute(
        "visual_settings",
        &json!({"environment": 2, "light_rotation": 400, "ground": "xy", "background": [1, 0.5, 0], "aperture": 2, "focus": [0, 0, 3]}),
    )
    .unwrap();
    let v = &s.doc.visual;
    assert_eq!(
        (v.environment, v.light_rotation, v.ground, v.background(2), v.aperture),
        (2, 180.0, shapecraft_doc::Ground::Xy, Some([1.0, 0.5, 0.0]), 2.0)
    );
    s.execute("visual_settings", &json!({"light_temperature": 3000, "light_softness": 0.5})).unwrap();
    s.execute("visual_settings", &json!({"sunlight": 1.5})).unwrap();
    assert_eq!(s.doc.visual.sunlight, 1.5);
    assert_eq!((s.doc.visual.light_temperature, s.doc.visual.light_softness), (3000.0, 0.5));
    assert!(s.execute("visual_settings", &json!({"ground": "moon"})).is_err());
    s.execute("visual_settings", &json!({"focus": null})).unwrap();
    assert!(s.doc.visual.focus.is_none());
    assert_eq!(s.doc.history.len(), steps, "Visualization changes aren't history steps");
    // Saved and loaded.
    let proj = dir.join("proj");
    s.execute("save", &json!({"path": proj.to_string_lossy()})).unwrap();
    let doc = shapecraft_doc::project::load(&*crate::tests::kernel(), &proj).unwrap();
    assert_eq!((doc.decal_images.len(), doc.decals.len()), (1, 1));
    assert_eq!(doc.decal_images[0].pixels.0, 4);
    assert_eq!(doc.decals[0], s.doc.decals[0]);
    assert_eq!(doc.visual, s.doc.visual);
    // They survive the model being rebuilt from its history.
    let d = s.doc.history.len() - 1;
    s.execute("edit_step", &json!({"step": d, "params": {"distance": 4}})).unwrap();
    assert_eq!(s.doc.decals.len(), 1);
    assert_eq!(s.doc.visual.environment, 2);
    // Undo, delete, and the library picture taking its decals with it.
    s.execute("delete_decal", &json!({"decal": decal})).unwrap();
    assert!(s.doc.decals.is_empty());
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.doc.decals.len(), 1);
    s.execute("delete_decal_image", &json!({"image": image})).unwrap();
    assert!(s.doc.decals.is_empty() && s.doc.decal_images.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_decal_on_a_cylinder_knows_its_axis() {
    let dir = std::env::temp_dir().join(format!("shapecraft-decal-cyl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pic = dir.join("tag.png");
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 0, 0, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    std::fs::write(&pic, &png).unwrap();
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 5})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 20})).unwrap();
    let body = s.doc.bodies[0].id.0;
    let image = s.execute("import_decal", &json!({"path": pic})).unwrap().value["image"].as_u64().unwrap();
    let wall = s.doc.bodies[0]
        .mesh
        .triangle_faces
        .iter()
        .copied()
        .find(|f| s.kernel.face_plane(&s.doc.bodies[0].shape, *f).ok().flatten().is_none())
        .unwrap();
    s.execute("place_decal", &json!({"image": image, "body": body, "face": wall, "point": [5, 0, 10]})).unwrap();
    let d = &s.doc.decals[0];
    let (foot, r) = d.axis.unwrap();
    assert!((r - 5.0).abs() < 1e-6 && foot.truncate().length() < 1e-6 && (foot.z - 10.0).abs() < 1e-6);
    assert!((d.normal - glam::DVec3::X).length() < 1e-6, "out from the axis");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn custom_materials_from_a_picture() {
    let dir = std::env::temp_dir().join(format!("shapecraft-material-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pic = dir.join("walnut.png");
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([100, 60, 20, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    std::fs::write(&pic, &png).unwrap();
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"center": [0, 0], "size": [10, 20]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 3})).unwrap();
    let body = s.doc.bodies[0].id.0;
    let image = s.execute("import_material", &json!({"path": pic})).unwrap().value["image"].as_u64().unwrap();
    assert!(s.doc.decal_images[0].material && s.doc.decal_images[0].name == "walnut");
    // A material picture isn't a decal.
    let top = face_facing(&s, glam::DVec3::Z);
    assert!(s.execute("place_decal", &json!({"image": image, "body": body, "face": top, "point": [0, 0, 3]})).is_err());
    s.execute("set_appearance", &json!({"items": [body], "custom": image})).unwrap();
    let look = s.doc.bodies[0].appearance.clone().unwrap();
    assert_eq!((look.texture, look.name.as_str(), look.finish.as_str()), (Some(shapecraft_doc::ItemId(image)), "walnut", "Standard"));
    assert!((look.color[0] - 100.0 / 255.0).abs() < 1e-3, "the picture's average color");
    assert!(s.execute("set_appearance", &json!({"items": [body], "custom": 999_999})).is_err());
    assert!(
        s.execute(
            "set_appearance",
            &json!({"items": [body], "appearance": {"name": "x", "color": [1, 1, 1], "metal": 0, "gloss": 0, "texture": 999_999}})
        )
        .is_err()
    );
    // Another size along each axis goes with it, within bounds; the same all round isn't written at all.
    let stretched = json!({"name": "walnut", "color": [1, 1, 1], "metal": 0.4, "gloss": 0, "texture": image, "stretch": [0.5, 1, 1000]});
    s.execute("set_appearance", &json!({"items": [body], "appearance": stretched})).unwrap();
    let look = s.doc.bodies[0].appearance.clone().unwrap();
    assert_eq!((look.stretch, look.metal), ([0.5, 1.0, 20.0], 0.4));
    let even = shapecraft_doc::Appearance { stretch: [1.0; 3], ..look.clone() };
    assert!(!serde_json::to_string(&even).unwrap().contains("stretch"));
    s.execute("rename_decal_image", &json!({"image": image, "name": "Walnut Board"})).unwrap();
    // Saved and loaded with the flag and the picture.
    let proj = dir.join("proj");
    s.execute("save", &json!({"path": proj.to_string_lossy()})).unwrap();
    let doc = shapecraft_doc::project::load(&*crate::tests::kernel(), &proj).unwrap();
    assert!(doc.decal_images[0].material && doc.decal_images[0].pixels.0 == 4);
    assert_eq!(doc.bodies[0].appearance.as_ref().and_then(|a| a.texture), Some(shapecraft_doc::ItemId(image)));
    assert_eq!(doc.bodies[0].appearance.as_ref().map(|a| a.stretch), Some([0.5, 1.0, 20.0]));
    // Deleting the material puts its bodies back to grey.
    s.execute("delete_decal_image", &json!({"image": image})).unwrap();
    assert!(s.doc.bodies[0].appearance.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project whose bodies file is unreadable still opens: the rest loads, the History makes the bodies again,
/// and the broken file is kept beside it.
#[test]
fn an_unreadable_bodies_file_is_rebuilt_from_the_history() {
    let dir = std::env::temp_dir().join(format!("sc-recover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = session();
    s.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &serde_json::json!({"corner": [0, 0], "opposite": [4, 5]})).unwrap();
    s.execute("extrude", &serde_json::json!({"sketch": 1, "region": 0, "distance": 3})).unwrap();
    let id = s.doc.bodies[0].id;
    shapecraft_doc::project::save(&s.doc, s.kernel.as_ref(), &dir).unwrap();
    let step = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "step")).unwrap();
    std::fs::write(&step, b"ISO-10303-21;\nthis is not a step file\n").unwrap();
    assert!(shapecraft_doc::project::load(s.kernel.as_ref(), &dir).is_err());

    let doc = shapecraft_doc::project::load_without_bodies(s.kernel.as_ref(), &dir).unwrap();
    let mut back = crate::Session::with_document(s.kernel.clone(), doc, Some(dir.clone()));
    assert_eq!(back.rebuild_bodies().unwrap(), 0, "no step failed");
    assert_eq!(back.doc.bodies.len(), 1);
    assert_eq!(back.doc.bodies[0].id, id, "the body keeps its id");
    let v = back.kernel.mass_props(&back.doc.bodies[0].shape).unwrap().volume;
    assert!((v - 60.0).abs() < 1e-6, "{v}");
    assert!(dir.join(shapecraft_doc::project::UNREADABLE_BODIES_FILE).exists());
    // Saved again, it opens normally.
    shapecraft_doc::project::save(&back.doc, back.kernel.as_ref(), &dir).unwrap();
    assert_eq!(shapecraft_doc::project::load(back.kernel.as_ref(), &dir).unwrap().bodies.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn copies_of_a_body_save_and_reopen() {
    for (n, by, linked) in
        [(0, [0.0, 0.0, 0.0], false), (1, [6.0, 0.0, 0.0], false), (2, [6.0, 0.0, 0.0], true), (3, [0.0, 0.0, 0.0], true)]
    {
        let dir = std::env::temp_dir().join(format!("shapecraft-copies-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"center": [0, 0], "size": [4, 4]})).unwrap();
        let out = s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 2})).unwrap();
        let body = out.value["body"].as_u64().unwrap();
        s.execute("translate", &json!({"items": [body], "by": by, "copy": true, "linked": linked})).unwrap();
        assert_eq!(s.doc.bodies.len(), 2, "case {n}");
        s.execute("save", &json!({"path": dir.to_string_lossy()})).unwrap();
        let doc = shapecraft_doc::project::load(&*crate::tests::kernel(), &dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(doc.map(|d| d.bodies.len()).map_err(|e| e.to_string()), Ok(2), "case {n}");
    }
}

#[test]
fn a_missing_bodies_file_says_so_and_the_history_can_rebuild_it() {
    let dir = std::env::temp_dir().join(format!("sc-missing-bodies-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [4, 5]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 3})).unwrap();
    shapecraft_doc::project::save(&s.doc, s.kernel.as_ref(), &dir).unwrap();
    // A copy that brought project.json without its bodies file, long ago (a sync that just did is waited for).
    for e in std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "step")) {
        std::fs::remove_file(e.path()).unwrap();
    }
    assert!(matches!(shapecraft_doc::project::load(s.kernel.as_ref(), &dir), Err(shapecraft_doc::project::ProjectError::StillSyncing)));
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    std::fs::File::options().write(true).open(dir.join("project.json")).unwrap().set_modified(old).unwrap();
    match shapecraft_doc::project::load(s.kernel.as_ref(), &dir) {
        Err(shapecraft_doc::project::ProjectError::Bodies(m)) => assert!(m.contains("missing"), "{m}"),
        other => panic!("{:?}", other.map(|d| d.bodies.len())),
    }
    let doc = shapecraft_doc::project::load_without_bodies(s.kernel.as_ref(), &dir).unwrap();
    let mut back = crate::Session::with_document(s.kernel.clone(), doc, Some(dir.clone()));
    assert_eq!(back.rebuild_bodies().unwrap(), 0);
    assert_eq!(back.doc.bodies.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A body inside a hidden folder counts as hidden everywhere the view's visibility matters: Select All, exports
/// and drawings leave it out, and Show Hidden Bodies brings it back (folder included).
#[test]
fn a_hidden_folder_hides_its_bodies_from_select_all_and_exports() {
    let mut s = session();
    let mut ids = Vec::new();
    for x in [0, 20] {
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [x, 0], "opposite": [x + 10, 10]})).unwrap();
        let out = s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
        ids.push(out.value["body"].as_u64().unwrap());
    }
    let folder = s.execute("new_folder", &json!({})).unwrap().value["folder"].as_u64().unwrap();
    s.execute("move_to_folder", &json!({"items": [ids[1]], "folder": folder})).unwrap();
    s.execute("show_hide", &json!({"items": [folder]})).unwrap();
    assert_eq!(s.execute("select_all", &json!({})).unwrap().value["selected"], 1);
    let dir = std::env::temp_dir().join(format!("sc-folder-hidden-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let stl = dir.join("visible.stl");
    s.execute("export_stl", &json!({"path": stl})).unwrap();
    let triangles = |p: &std::path::Path| std::fs::read(p).map(|b| u32::from_le_bytes([b[80], b[81], b[82], b[83]])).unwrap();
    assert_eq!(triangles(&stl), 12, "only the shown box is exported");
    s.execute("show_all", &json!({})).unwrap();
    assert!(s.doc.item_shown(shapecraft_doc::ItemId(ids[1])), "Show Hidden Bodies opens the folder too");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_moved_dimension_survives_saving() {
    use shapecraft_doc::{Along, Constraint, Element, LineSpot};
    let dir = std::env::temp_dir().join(format!("shapecraft-moved-dimension-{}", std::process::id()));
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [10, 0]})).unwrap();
    s.execute("line", &json!({"a": [0, 5], "b": [10, 8]})).unwrap();
    let length =
        |entity, spot| Constraint::Distance { a: Element::Segment { entity, index: 0 }, value: 10.0, along: Along::Horizontal, spot };
    let kept = vec![length(0, Some(LineSpot { along: 0.25, out: -6.5 })), length(1, None)];
    s.doc.sketches[0].constraints = kept.clone();
    s.execute("save", &json!({"path": dir.to_string_lossy()})).unwrap();
    let doc = shapecraft_doc::project::load(&*crate::tests::kernel(), &dir).unwrap();
    assert_eq!(doc.sketches[0].constraints, kept);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A revolved dome (arc or spline), scaled unevenly or not, saved and opened: its mesh stays inside its exact bounds
/// (#157 showed a spike out of one after reopening).
#[test]
fn a_revolved_dome_meshes_inside_itself_after_reopening() {
    for (scale, spline) in [(false, false), (false, true), (true, false), (true, true)] {
        let dir = std::env::temp_dir().join(format!("shapecraft-dome-{}-{scale}-{spline}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        s.execute("sketch", &json!({"plane": "xz"})).unwrap();
        if spline {
            s.execute("spline", &json!({"points": [[0, 20], [8, 18], [15, 10], [20, 0]]})).unwrap();
        } else {
            s.execute("arc", &json!({"a": [0, 20], "mid": [14.142135623730951, 14.142135623730951], "b": [20, 0]})).unwrap();
        }
        s.execute("line", &json!({"a": [20, 0], "b": [0, 0]})).unwrap();
        s.execute("line", &json!({"a": [0, 0], "b": [0, 20]})).unwrap();
        let sk = s.active_sketch.unwrap().0;
        s.execute("revolve", &json!({"sketch": sk, "region": 0, "axis": {"origin": [0, 0, 0], "dir": [0, 0, 1]}, "result": "new"}))
            .unwrap();
        let id = s.doc.bodies[0].id;
        if scale {
            s.execute("scale", &json!({"factors": [1.5, 1.0, 0.5], "items": [id.0], "center": [0, 0, 0]})).unwrap();
        }
        let check = |s: &Session, what: &str| {
            let b = &s.doc.bodies[0];
            let bb = s.kernel.bounds(&b.shape).unwrap();
            let tol = 1e-3 * (bb.max - bb.min).length();
            for p in &b.mesh.positions {
                let p = glam::DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
                assert!(
                    p.cmpge(bb.min - tol).all() && p.cmple(bb.max + tol).all(),
                    "{what} scale={scale} spline={spline}: {p} outside {bb:?}"
                );
            }
        };
        check(&s, "before");
        s.execute("save", &json!({"path": dir.to_string_lossy()})).unwrap();
        let kernel = crate::tests::kernel();
        let doc = shapecraft_doc::project::load(kernel.as_ref(), &dir).unwrap();
        let s2 = Session::with_document(kernel, doc, Some(dir.clone()));
        check(&s2, "after");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A large project's bodies go to files of a few dozen each. Only files whose bodies changed are written again, files no
/// longer used go, and a file that hasn't arrived yet (a sync app) holds the project back instead of losing bodies.
#[test]
fn a_large_projects_bodies_are_saved_in_parts() {
    use shapecraft_doc::project;
    let dir = std::env::temp_dir().join(format!("shapecraft-parts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = session();
    let body = |s: &mut Session, x: f64, h: f64| {
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"center": [x, 0], "size": [4, 4]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": h})).unwrap();
    };
    for i in 0..70 {
        body(&mut s, f64::from(i) * 10.0, 1.0 + f64::from(i));
    }
    let kernel = crate::tests::kernel();
    let files = || {
        let mut v: Vec<(String, std::time::SystemTime)> = std::fs::read_dir(dir.join("bodies"))
            .unwrap()
            .flatten()
            .map(|e| (e.file_name().to_string_lossy().into_owned(), e.metadata().unwrap().modified().unwrap()))
            .collect();
        v.sort();
        v
    };
    let heights = |doc: &shapecraft_doc::Document| -> Vec<f64> {
        doc.bodies.iter().map(|b| (kernel.mass_props(&b.shape).unwrap().volume / 16.0).round()).collect()
    };

    // Small enough for one file: as ever.
    project::save(&s.doc, kernel.as_ref(), &dir).unwrap();
    assert!(dir.join("bodies.step").exists() && !dir.join("bodies").exists());

    project::save_split(&s.doc, kernel.as_ref(), &dir, 100).unwrap();
    assert!(!dir.join("bodies.step").exists() && !dir.join("bodies-next.step").exists(), "the one file goes");
    let first = files();
    assert_eq!(first.len(), 2, "64 bodies and 6");
    let doc = project::load(kernel.as_ref(), &dir).unwrap();
    assert_eq!(heights(&doc), (1..=70).map(f64::from).collect::<Vec<_>>(), "each body is its own again");

    // Opened and changed: only the changed body's file is written again.
    let mut s2 = Session::with_document(crate::tests::kernel(), doc, Some(dir.clone()));
    let last = s2.doc.bodies.last().unwrap().id.0;
    s2.execute("delete", &json!({"items": [last]})).unwrap();
    project::save_split(&s2.doc, kernel.as_ref(), &dir, 100).unwrap();
    let second = files();
    assert_eq!(second.len(), 2);
    assert_eq!(first.iter().filter(|f| second.contains(f)).count(), 1, "the 64 stay as they are: {first:?} {second:?}");
    assert_eq!(heights(&project::load(kernel.as_ref(), &dir).unwrap()), (1..=69).map(f64::from).collect::<Vec<_>>());

    // A copy has its bodies.
    let copy = project::duplicate(&dir).unwrap();
    assert_eq!(project::load(kernel.as_ref(), &copy).unwrap().bodies.len(), 69);
    std::fs::remove_dir_all(&copy).unwrap();

    // A body that is another one somewhere else is noted as that, and comes back sharing its geometry.
    let (which, _) = kernel.place_of(&s2.doc.bodies[2].shape).unwrap();
    let at = shapecraft_kernel::Place { rot: glam::DMat3::from_rotation_z(0.5), shift: glam::DVec3::new(7.0, 300.0, 9.0) };
    s2.doc.bodies[68].shape = kernel.placed(&s2.doc.bodies[2].shape, &at).unwrap().unwrap();
    let there = kernel.bounds(&s2.doc.bodies[68].shape).unwrap();
    assert_eq!(kernel.place_of(&s2.doc.bodies[68].shape).unwrap().0, which);
    project::save_split(&s2.doc, kernel.as_ref(), &dir, 100).unwrap();
    let doc = project::load(kernel.as_ref(), &dir).unwrap();
    let shape = |i: usize| kernel.place_of(&doc.bodies[i].shape).unwrap().0;
    assert_eq!(shape(68), shape(2));
    assert_ne!(shape(67), shape(2));
    let back = kernel.bounds(&doc.bodies[68].shape).unwrap();
    assert!((back.min - there.min).length() < 1e-6 && (back.max - there.max).length() < 1e-6, "{back:?} {there:?}");
    let (lo, hi) = doc.bodies[68].mesh.bounds().unwrap();
    assert!((glam::Vec3::from(lo).as_dvec3() - there.min).length() < 1e-3 && (glam::Vec3::from(hi).as_dvec3() - there.max).length() < 1e-3);
    let second = files();

    // Kept on this computer too, the same bodies and meshes come back without reading the project's files (which have to
    // be there); a damaged one is made again.
    let cache = dir.with_extension("cache");
    shapecraft_doc::part_cache::set_dir(cache.clone());
    let first_time = project::load(kernel.as_ref(), &dir).unwrap();
    let kept = || std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.path()).collect::<Vec<_>>();
    assert_eq!(kept().len(), 2);
    for damaged in [false, true] {
        if damaged {
            for f in kept() {
                let mut bytes = std::fs::read(&f).unwrap();
                let middle = bytes.len() / 2;
                bytes[middle] ^= 1;
                std::fs::write(&f, bytes).unwrap();
            }
        }
        let again = project::load(kernel.as_ref(), &dir).unwrap();
        assert_eq!(heights(&again), heights(&first_time));
        for (a, b) in first_time.bodies.iter().zip(&again.bodies) {
            assert!(
                a.id == b.id
                    && a.mesh.positions == b.mesh.positions
                    && a.mesh.edge_faces == b.mesh.edge_faces
                    && a.mesh.edges == b.mesh.edges
            );
        }
        assert_eq!(kept().len(), 2);
    }
    std::fs::remove_dir_all(&cache).unwrap();

    // One file still on its way.
    let part = dir.join("bodies").join(&second[0].0);
    let bytes = std::fs::read(&part).unwrap();
    std::fs::write(&part, &bytes[..bytes.len() / 2]).unwrap();
    assert!(matches!(project::load(kernel.as_ref(), &dir), Err(project::ProjectError::StillSyncing)));
    std::fs::remove_file(&part).unwrap();
    assert!(matches!(project::load(kernel.as_ref(), &dir), Err(project::ProjectError::StillSyncing)));
    // A name from the file can't point anywhere else.
    let json = std::fs::read_to_string(dir.join("project.json")).unwrap();
    std::fs::write(&part, &bytes).unwrap();
    std::fs::write(dir.join("project.json"), json.replace(&second[0].0, "../../secret.step")).unwrap();
    assert!(project::load(kernel.as_ref(), &dir).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn select_all_in_a_sketch_picks_every_curve() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    assert_eq!(s.execute("select_all", &json!({})).unwrap().value["selected"], 0);
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("circle", &json!({"center": [30, 0], "radius": 5})).unwrap();
    let n = s.active_sketch().unwrap().entities.len();
    assert!(n >= 2);
    assert_eq!(s.execute("select_all", &json!({})).unwrap().value["selected"], n as u64);
    assert!(s.selection.iter().all(|p| matches!(p, Pick::SketchEntity { .. })));
}

#[test]
fn a_point_lock_survives_save_and_open() {
    let dir = std::env::temp_dir().join(format!("shapecraft-pointlock-{}", std::process::id()));
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [1, 2], "b": [5, 2]})).unwrap();
    s.execute("constrain", &json!({"kind": "lock", "elements": [{"kind": "point", "entity": 0, "index": 0}]})).unwrap();
    let kept = s.active_sketch().unwrap().constraints.clone();
    s.execute("save", &json!({"path": dir.to_string_lossy()})).unwrap();
    let doc = shapecraft_doc::project::load(crate::tests::kernel().as_ref(), &dir).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(matches!(kept[..], [shapecraft_doc::Constraint::LockPoint { .. }]));
    assert_eq!(doc.sketches[0].constraints, kept);
}
