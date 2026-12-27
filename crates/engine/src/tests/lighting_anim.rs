//! Tests for Film/Architecture Lighting (#211) and Cameras, Animation & Video (#212):
//! commands, undo/redo, non-destructive CAD History preservation, project persistence,
//! animated glTF 2.0 (.glb) export, and EXR/GIF frame encoders.

use serde_json::json;
use shapecraft_doc::{FogMode, LightKind, project};

use super::{session, volume};

#[test]
fn lighting_commands_presets_and_undo() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [-15, -15], "opposite": [15, 15]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 30})).unwrap();

    // 1-click studio presets.
    s.execute("apply_lighting_preset", &json!({"preset": "three_point"})).unwrap();
    assert_eq!(s.doc.lights.len(), 3);
    assert!(s.doc.lights.iter().all(|l| l.valid()));

    for preset in ["dramatic", "architectural", "softbox", "warm_interior"] {
        s.execute("apply_lighting_preset", &json!({"preset": preset})).unwrap();
        assert!(!s.doc.lights.is_empty(), "preset {preset} created lights");
    }

    // Add, update, duplicate, delete + undo/redo.
    s.execute("apply_lighting_preset", &json!({"preset": "clear"})).unwrap();
    assert!(s.doc.lights.is_empty());

    let added = s.execute("add_light", &json!({"kind": "spot", "intensity": 1800.0, "spread": 35.0})).unwrap().value;
    let id = added["light"].as_u64().unwrap();
    assert_eq!(s.doc.lights.len(), 1);
    assert_eq!(s.doc.lights[0].kind, LightKind::Spot);

    s.execute(
        "update_light",
        &json!({"light": id, "kelvin": 3200.0, "softness": 0.65, "roll": 25.0, "cast_shadows": false, "visible": false}),
    )
    .unwrap();
    let l = &s.doc.lights[0];
    assert_eq!(l.kelvin, Some(3200.0));
    assert!((l.softness - 0.65).abs() < 1e-6);
    assert!(!l.cast_shadows && !l.visible);

    let dup = s.execute("duplicate_light", &json!({"light": id})).unwrap().value;
    let id2 = dup["light"].as_u64().unwrap();
    assert_eq!(s.doc.lights.len(), 2);
    assert_ne!(id, id2);

    s.execute("delete_light", &json!({"light": id2})).unwrap();
    assert_eq!(s.doc.lights.len(), 1);

    // Undo restores the deleted duplicate.
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.doc.lights.len(), 2);
    s.execute("redo", &json!({})).unwrap();
    assert_eq!(s.doc.lights.len(), 1);
}

#[test]
fn animation_commands_are_non_destructive_and_round_trip() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 20})).unwrap();
    let body = s.doc.bodies[0].id;
    let hist_before = s.doc.history.len();
    let vol_before = volume(&mut s);

    // Set fog, bloom, a light, camera animation, and object animation.
    s.execute(
        "visual_settings",
        &json!({
            "bloom": 0.45,
            "fog": { "enabled": true, "mode": "zone", "density": 0.35, "box_size": 1.8, "anisotropy": 0.6 }
        }),
    )
    .unwrap();
    s.execute("add_light", &json!({"kind": "panel", "intensity": 1200.0})).unwrap();
    s.execute("anim_settings", &json!({"duration": 8.0, "fps": 60, "looping": false})).unwrap();
    s.execute("apply_camera_preset", &json!({"preset": "turntable"})).unwrap();
    assert!(s.doc.animation.camera.len() >= 4);

    let k1 = s
        .execute(
            "add_camera_key",
            &json!({
                "time": 2.5,
                "target": [10, 10, 10],
                "yaw": 0.5,
                "pitch": 0.4,
                "distance": 120.0,
                "easing": "ease_in",
                "look_at": {"mode": "body", "body": body.0}
            }),
        )
        .unwrap()
        .value;
    let kid = k1["id"].as_u64().unwrap();
    s.execute("update_camera_key", &json!({"id": kid, "time": 3.0, "easing": "smooth"})).unwrap();
    s.execute("delete_camera_key", &json!({"id": kid})).unwrap();

    s.execute(
        "add_object_key",
        &json!({"item": body.0, "time": 0.0, "translation": [0, 0, 0], "rotation": [0, 0, 0], "scale": [1.0, 1.0, 1.0], "opacity": 1.0}),
    )
    .unwrap();
    s.execute("add_object_key", &json!({"item": body.0, "time": 4.0, "translation": [50, 0, 20], "rotation": [0, 0, 90], "scale": [1.25, 1.25, 1.25], "opacity": 0.5}))
        .unwrap();

    // Non-destructive guarantee: CAD History and solid volume are completely unchanged!
    assert_eq!(s.doc.history.len(), hist_before);
    assert!((volume(&mut s) - vol_before).abs() < 1e-3);

    // Mid-way evaluation interpolates smoothly.
    let pose = s.doc.animation.eval_body(&s.doc, body, 2.0).unwrap();
    let p_mid = pose.matrix.transform_point3(glam::DVec3::new(10.0, 10.0, 10.0));
    assert!((p_mid.x - 35.0).abs() < 1e-3, "mid-way X translated +25 from pivot 10: {p_mid:?}");
    assert!((pose.opacity - 0.75).abs() < 1e-4);

    // Project save + load round-trips lights, fog, bloom, and animation cleanly.
    let dir = std::env::temp_dir().join(format!("sc-vis-anim-rt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    project::save(&s.doc, s.kernel.as_ref(), &dir).unwrap();
    let loaded = project::load(s.kernel.as_ref(), &dir).unwrap();
    assert_eq!(loaded.lights.len(), 1);
    assert!((loaded.visual.bloom - 0.45).abs() < 1e-6);
    assert!(loaded.visual.fog.enabled && loaded.visual.fog.mode == FogMode::Zone);
    assert!((loaded.visual.fog.density - 0.35).abs() < 1e-6);
    assert!((loaded.animation.duration - 8.0).abs() < 1e-6);
    assert_eq!(loaded.animation.fps, 60);
    assert!(!loaded.animation.looping);
    assert_eq!(loaded.animation.camera.len(), s.doc.animation.camera.len());
    assert_eq!(loaded.animation.tracks.len(), 1);
    assert_eq!(loaded.animation.tracks[0].keys.len(), 2);

    s.execute("delete_object_key", &json!({"item": body.0, "time": 4.0})).unwrap();
    assert_eq!(s.doc.animation.tracks[0].keys.len(), 1);
    s.execute("clear_animation", &json!({})).unwrap();
    assert!(s.doc.animation.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_glb_includes_valid_gltf_animations() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [-10, -10], "opposite": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 20})).unwrap();
    let body = s.doc.bodies[0].id;
    s.execute("anim_settings", &json!({"duration": 2.0, "fps": 24})).unwrap();
    s.execute(
        "add_object_key",
        &json!({"item": body.0, "time": 0.0, "translation": [0, 0, 0], "rotation": [0, 0, 0], "scale": [1.0, 1.0, 1.0]}),
    )
    .unwrap();
    s.execute(
        "add_object_key",
        &json!({"item": body.0, "time": 2.0, "translation": [40, 0, 0], "rotation": [0, 0, 180], "scale": [1.5, 1.5, 1.5]}),
    )
    .unwrap();

    let dir = std::env::temp_dir().join(format!("sc-glb-anim-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let glb_path = dir.join("animated.glb");
    s.execute("export_glb", &json!({"path": glb_path})).unwrap();

    let bytes = std::fs::read(&glb_path).unwrap();
    assert!(bytes.len() > 20);
    assert_eq!(&bytes[0..4], b"glTF");
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 2);
    let total_len = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    assert_eq!(total_len, bytes.len());
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(&bytes[16..20], b"JSON");
    let gltf: serde_json::Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
    let anims = gltf["animations"].as_array().expect("animations array present in glTF JSON");
    assert_eq!(anims.len(), 1);
    let channels = anims[0]["channels"].as_array().unwrap();
    assert_eq!(channels.len(), 3, "translation + rotation + scale channels");
    let paths: Vec<&str> = channels.iter().map(|c| c["target"]["path"].as_str().unwrap()).collect();
    assert!(paths.contains(&"translation") && paths.contains(&"rotation") && paths.contains(&"scale"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn exr_and_gif_image_encoders_produce_valid_files() {
    let dir = std::env::temp_dir().join(format!("sc-exr-gif-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let rgba: Vec<u8> = (0..16 * 16).flat_map(|i| [(i % 255) as u8, 128, 200, 255]).collect();
    let rgba_f32: Vec<f32> = rgba.iter().map(|b| f32::from(*b) / 255.0).collect();
    let exr_path = dir.join("frame_0001.exr");
    shapecraft_doc::write_exr_rgba32f(&exr_path, 16, 16, &rgba_f32).unwrap();
    let exr_bytes = std::fs::read(&exr_path).unwrap();
    assert_eq!(&exr_bytes[0..4], &[0x76, 0x2f, 0x31, 0x01], "valid OpenEXR magic");

    let gif_path = dir.join("clip.gif");
    let frame2: Vec<u8> = (0..16 * 16).flat_map(|_| [220u8, 80, 40, 255]).collect();
    shapecraft_doc::write_animated_gif(&gif_path, 16, 16, 15, &[rgba, frame2]).unwrap();
    let gif_bytes = std::fs::read(&gif_path).unwrap();
    assert_eq!(&gif_bytes[0..6], b"GIF89a", "valid animated GIF header");

    let _ = std::fs::remove_dir_all(&dir);
}
