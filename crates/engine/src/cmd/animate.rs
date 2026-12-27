//! Non-destructive camera path and object/assembly animation commands.
//! Stored on `Document::animation` so CAD History is never mutated by timeline edits.

use glam::DVec3;
use serde_json::{Value, json};
use shapecraft_doc::{
    ANIM_DURATION, CameraKey, Easing, LookAt, MAX_CAMERA_KEYS, MAX_KEYS_PER_TRACK, MAX_OBJECT_TRACKS, ObjectKey, ObjectTrack,
};

use super::{CommandSpec, always};
use crate::{EngineError, Params, Result, Session};

fn bad(msg: impl Into<String>) -> EngineError {
    EngineError::BadParams(msg.into())
}

fn scene_frame(s: &Session) -> (DVec3, f64) {
    match s.doc.bounds() {
        Some((lo, hi)) => ((lo + hi) * 0.5, (hi - lo).length().max(20.0)),
        None => (DVec3::ZERO, 80.0),
    }
}

fn parse_look_at(p: &Params) -> Result<Option<LookAt>> {
    let Some(raw) = p.raw("look_at") else { return Ok(None) };
    if raw.is_null() {
        return Ok(Some(LookAt::Free));
    }
    let look: LookAt = serde_json::from_value(raw.clone()).map_err(|e| bad(format!("invalid look_at: {e}")))?;
    Ok(Some(look))
}

fn parse_vec3_opt(p: &Params, key: &str) -> Result<Option<[f64; 3]>> {
    if !p.has(key) {
        return Ok(None);
    }
    let v = p.vec3(key)?;
    Ok(Some([v.x, v.y, v.z]))
}

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "anim_settings",
            label: "Animation Settings",
            menu: "",
            shortcut: None,
            help: "Set the animation timeline duration, frame rate and loop setting",
            params: r#"{"duration": 0.5–300?, "fps": 24|30|60?, "looping": bool?}"#,
            modifies: true,
            enabled: always,
            run: |s, p| {
                let mut a = s.doc.animation.clone();
                if p.has("duration") {
                    a.duration = p.f64("duration")?.clamp(ANIM_DURATION.0, ANIM_DURATION.1);
                }
                if p.has("fps") {
                    let fps = p.f64("fps")?.round() as u32;
                    a.fps = match fps {
                        24 | 30 | 60 => fps,
                        _ => return Err(bad("fps must be 24, 30 or 60")),
                    };
                }
                if p.has("looping") {
                    a.looping = p.bool_or("looping", a.looping);
                }
                let doc = &s.doc;
                s.doc.animation = a.sanitized(|id| doc.body(id).is_some() || doc.folder(id).is_some());
                Ok(json!({ "duration": s.doc.animation.duration, "fps": s.doc.animation.fps, "looping": s.doc.animation.looping }))
            },
        },
        CommandSpec {
            id: "add_camera_key",
            label: "Add Camera Shot",
            menu: "",
            shortcut: None,
            help: "Add a camera keyframe along the animation path at a time in seconds",
            params: r#"{"time": s, "target": [x,y,z], "yaw": rad, "pitch": rad, "distance": mm, "fov_y": rad?, "roll": rad?, "ortho": 0–1?, "name": str?, "easing": "smooth"|"linear"|"ease_in"|"ease_out"|"step"?, "look_at": {"mode":"free"}|{"mode":"point","point":[x,y,z]}|{"mode":"body","body":id}?}"#,
            modifies: true,
            enabled: always,
            run: |s, p| {
                if s.doc.animation.camera.len() >= MAX_CAMERA_KEYS {
                    return Err(bad(format!("at most {MAX_CAMERA_KEYS} camera shots per project")));
                }
                let time = p.f64("time")?.clamp(0.0, ANIM_DURATION.1);
                let target = p.vec3("target")?;
                let yaw = p.f64("yaw")?;
                let pitch = p.f64("pitch")?;
                let distance = p.f64("distance")?;
                let fov_y = p.f64_or("fov_y", 30f64.to_radians())?;
                let roll = p.f64_or("roll", 0.0)?;
                let ortho = p.f64_or("ortho", 0.0)?;
                let easing = if p.has("easing") { p.parse::<Easing>("easing")? } else { Easing::Smooth };
                let look_at = parse_look_at(p)?.unwrap_or_default();
                let n = s.doc.animation.camera.len() + 1;
                let name = p.opt_str("name").filter(|n| !n.trim().is_empty()).map_or_else(|| format!("Shot {n}"), ToString::to_string);
                // Replace an existing shot at essentially the same time, keeping its id.
                let existing = s.doc.animation.camera.iter().position(|k| (k.time - time).abs() < 0.01);
                let id = match existing {
                    Some(i) => s.doc.animation.camera[i].id,
                    None => s.doc.alloc_id(),
                };
                let key = CameraKey {
                    id,
                    name,
                    time,
                    target: [target.x, target.y, target.z],
                    yaw,
                    pitch,
                    distance,
                    fov_y,
                    roll,
                    ortho,
                    easing,
                    look_at,
                }
                .sanitized()
                .ok_or_else(|| bad("camera shot values must be finite"))?;
                if let Some(i) = existing {
                    s.doc.animation.camera[i] = key;
                } else {
                    s.doc.animation.camera.push(key);
                }
                if time > s.doc.animation.duration {
                    s.doc.animation.duration = time.clamp(ANIM_DURATION.0, ANIM_DURATION.1);
                }
                s.doc.animation.camera.sort_by(|a, b| a.time.total_cmp(&b.time));
                Ok(json!({ "id": id.0, "shots": s.doc.animation.camera.len() }))
            },
        },
        CommandSpec {
            id: "update_camera_key",
            label: "Update Camera Shot",
            menu: "",
            shortcut: None,
            help: "Change a camera shot's time, position, framing, easing or look-at target",
            params: r#"{"id": id, "time": s?, "name": str?, "target": [x,y,z]?, "yaw": rad?, "pitch": rad?, "distance": mm?, "fov_y": rad?, "roll": rad?, "ortho": 0–1?, "easing": str?, "look_at": obj?}"#,
            modifies: true,
            enabled: |s| !s.doc.animation.camera.is_empty(),
            run: |s, p| {
                let id = p.id("id")?;
                let i = s.doc.animation.camera.iter().position(|k| k.id == id).ok_or_else(|| bad(format!("no camera shot {}", id.0)))?;
                let mut k = s.doc.animation.camera[i].clone();
                if p.has("time") {
                    k.time = p.f64("time")?;
                }
                if let Some(n) = p.opt_str("name") {
                    k.name = n.to_string();
                }
                if let Some(t) = parse_vec3_opt(p, "target")? {
                    k.target = t;
                }
                if p.has("yaw") {
                    k.yaw = p.f64("yaw")?;
                }
                if p.has("pitch") {
                    k.pitch = p.f64("pitch")?;
                }
                if p.has("distance") {
                    k.distance = p.f64("distance")?;
                }
                if p.has("fov_y") {
                    k.fov_y = p.f64("fov_y")?;
                }
                if p.has("roll") {
                    k.roll = p.f64("roll")?;
                }
                if p.has("ortho") {
                    k.ortho = p.f64("ortho")?;
                }
                if p.has("easing") {
                    k.easing = p.parse::<Easing>("easing")?;
                }
                if let Some(la) = parse_look_at(p)? {
                    k.look_at = la;
                }
                let clean = k.sanitized().ok_or_else(|| bad("camera shot values must be finite"))?;
                if clean.time > s.doc.animation.duration {
                    s.doc.animation.duration = clean.time.clamp(ANIM_DURATION.0, ANIM_DURATION.1);
                }
                s.doc.animation.camera[i] = clean;
                s.doc.animation.camera.sort_by(|a, b| a.time.total_cmp(&b.time));
                Ok(json!({ "id": id.0 }))
            },
        },
        CommandSpec {
            id: "delete_camera_key",
            label: "Delete Camera Shot",
            menu: "",
            shortcut: None,
            help: "Remove a camera shot from the animation path",
            params: r#"{"id": id}"#,
            modifies: true,
            enabled: |s| !s.doc.animation.camera.is_empty(),
            run: |s, p| {
                let id = p.id("id")?;
                let before = s.doc.animation.camera.len();
                s.doc.animation.camera.retain(|k| k.id != id);
                if s.doc.animation.camera.len() == before {
                    return Err(bad(format!("no camera shot {}", id.0)));
                }
                Ok(Value::Null)
            },
        },
        CommandSpec {
            id: "add_object_key",
            label: "Add Part Keyframe",
            menu: "",
            shortcut: None,
            help: "Keyframe a body or folder's animated move, spin, scale or opacity at a time in seconds (non-destructive)",
            params: r#"{"item": id, "time": s, "translation": [x,y,z]?, "rotation": [rx,ry,rz]?, "scale": [sx,sy,sz]?, "opacity": 0–1?, "visible": bool?, "easing": str?, "pivot": [x,y,z]|null?}"#,
            modifies: true,
            enabled: |s| !s.doc.bodies.is_empty() || !s.doc.folders.is_empty(),
            run: |s, p| {
                let item = p.id("item")?;
                if s.doc.body(item).is_none() && s.doc.folder(item).is_none() {
                    return Err(bad(format!("no body or folder {}", item.0)));
                }
                let time = p.f64("time")?.clamp(0.0, ANIM_DURATION.1);
                let base = s
                    .doc
                    .animation
                    .tracks
                    .iter()
                    .find(|t| t.item == item)
                    .and_then(|t| shapecraft_doc::Animation::eval_track(t, time))
                    .unwrap_or_default();
                let mut key = ObjectKey { time, ..base };
                if let Some(tr) = parse_vec3_opt(p, "translation")? {
                    key.translation = tr;
                }
                if let Some(rot) = parse_vec3_opt(p, "rotation")? {
                    key.rotation = rot;
                }
                if let Some(sc) = parse_vec3_opt(p, "scale")? {
                    key.scale = sc;
                }
                if p.has("opacity") {
                    key.opacity = p.f64("opacity")? as f32;
                }
                if p.has("visible") {
                    key.visible = p.bool_or("visible", key.visible);
                }
                if p.has("easing") {
                    key.easing = p.parse::<Easing>("easing")?;
                }
                let key = key.sanitized().ok_or_else(|| bad("keyframe values must be finite"))?;
                let pivot_update = if let Some(raw) = p.raw("pivot") {
                    if raw.is_null() { Some(None) } else { Some(Some(parse_vec3_opt(p, "pivot")?.unwrap_or([0.0; 3]))) }
                } else {
                    None
                };
                if let Some(track) = s.doc.animation.tracks.iter_mut().find(|t| t.item == item) {
                    if let Some(pv) = pivot_update {
                        track.pivot = pv;
                    }
                    if let Some(k) = track.keys.iter_mut().find(|k| (k.time - time).abs() < 0.01) {
                        *k = key;
                    } else {
                        if track.keys.len() >= MAX_KEYS_PER_TRACK {
                            return Err(bad(format!("at most {MAX_KEYS_PER_TRACK} keyframes per item")));
                        }
                        track.keys.push(key);
                        track.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
                    }
                } else {
                    if s.doc.animation.tracks.len() >= MAX_OBJECT_TRACKS {
                        return Err(bad(format!("at most {MAX_OBJECT_TRACKS} animated items per project")));
                    }
                    // If the user places the first keyframe after t=0 with a non-identity pose,
                    // automatically anchor a resting keyframe at t=0 so the motion plays smoothly from rest!
                    let mut keys = Vec::new();
                    if time > 0.05 && !key.is_identity() {
                        keys.push(ObjectKey { time: 0.0, ..ObjectKey::default() });
                    }
                    keys.push(key);
                    s.doc.animation.tracks.push(ObjectTrack { item, pivot: pivot_update.flatten(), keys });
                }
                if time > s.doc.animation.duration {
                    s.doc.animation.duration = time.clamp(ANIM_DURATION.0, ANIM_DURATION.1);
                }
                Ok(json!({ "item": item.0, "time": time }))
            },
        },
        CommandSpec {
            id: "delete_object_key",
            label: "Delete Part Keyframe",
            menu: "",
            shortcut: None,
            help: "Remove a keyframe (or the whole track if no time is given) from an animated body or folder",
            params: r#"{"item": id, "time": s?}"#,
            modifies: true,
            enabled: |s| !s.doc.animation.tracks.is_empty(),
            run: |s, p| {
                let item = p.id("item")?;
                let i =
                    s.doc.animation.tracks.iter().position(|t| t.item == item).ok_or_else(|| bad(format!("no track for {}", item.0)))?;
                if p.has("time") {
                    let time = p.f64("time")?;
                    let before = s.doc.animation.tracks[i].keys.len();
                    s.doc.animation.tracks[i].keys.retain(|k| (k.time - time).abs() > 0.02);
                    if s.doc.animation.tracks[i].keys.len() == before {
                        return Err(bad("no keyframe at that time"));
                    }
                    if s.doc.animation.tracks[i].keys.is_empty() {
                        s.doc.animation.tracks.remove(i);
                    }
                } else {
                    s.doc.animation.tracks.remove(i);
                }
                Ok(Value::Null)
            },
        },
        CommandSpec {
            id: "apply_camera_preset",
            label: "Camera Preset",
            menu: "",
            shortcut: None,
            help: "Build a ready-to-play camera path from a preset (turntable, push_in, orbit_reveal, from_saved_views)",
            params: r#"{"preset": "turntable"|"push_in"|"orbit_reveal"|"from_saved_views", "duration": s?, "pitch": rad?, "distance": mm?, "yaw": rad?}"#,
            modifies: true,
            enabled: always,
            run: |s, p| {
                let preset = p.str("preset")?;
                let (center, extent) = scene_frame(s);
                let dist = p.f64_or("distance", (extent * 1.85).clamp(25.0, 1e6))?;
                let base_yaw = p.f64_or("yaw", -std::f64::consts::FRAC_PI_4)?;
                let base_pitch = p.f64_or("pitch", 0.48)?;
                let mut shots: Vec<CameraKey> = Vec::new();
                let mut push =
                    |name: String, time: f64, target: DVec3, yaw: f64, pitch: f64, distance: f64, fov_deg: f64, easing: Easing| {
                        let id = s.doc.alloc_id();
                        if let Some(k) = (CameraKey {
                            id,
                            name,
                            time,
                            target: [target.x, target.y, target.z],
                            yaw,
                            pitch,
                            distance,
                            fov_y: fov_deg.to_radians(),
                            roll: 0.0,
                            ortho: 0.0,
                            easing,
                            look_at: LookAt::Free,
                        })
                        .sanitized()
                        {
                            shots.push(k);
                        }
                    };
                match preset {
                    "turntable" => {
                        let dur = p.f64_or("duration", 8.0)?.clamp(ANIM_DURATION.0, ANIM_DURATION.1);
                        // 5 points at 0, 90, 180, 270, 360° with Linear orbit easing for perfectly circular spin.
                        for step in 0..=4 {
                            let frac = step as f64 / 4.0;
                            push(
                                format!("Turn {}", step + 1),
                                dur * frac,
                                center,
                                base_yaw + frac * std::f64::consts::TAU,
                                base_pitch,
                                dist,
                                32.0,
                                Easing::Linear,
                            );
                        }
                        s.doc.animation.duration = dur;
                    }
                    "push_in" => {
                        let dur = p.f64_or("duration", 5.0)?.clamp(ANIM_DURATION.0, ANIM_DURATION.1);
                        push("Wide".into(), 0.0, center, base_yaw - 0.18, base_pitch + 0.08, dist * 1.55, 34.0, Easing::Smooth);
                        push("Hero".into(), dur, center, base_yaw + 0.12, base_pitch - 0.06, dist * 0.82, 28.0, Easing::Smooth);
                        s.doc.animation.duration = dur;
                    }
                    "orbit_reveal" => {
                        let dur = p.f64_or("duration", 7.0)?.clamp(ANIM_DURATION.0, ANIM_DURATION.1);
                        push("Low".into(), 0.0, center, base_yaw - 0.8, 0.14, dist * 1.15, 34.0, Easing::Smooth);
                        push("Sweep".into(), dur * 0.5, center, base_yaw + 0.25, 0.45, dist * 0.95, 30.0, Easing::Smooth);
                        push("Overview".into(), dur, center, base_yaw + 1.25, 0.72, dist * 1.25, 30.0, Easing::Smooth);
                        s.doc.animation.duration = dur;
                    }
                    "from_saved_views" => {
                        let saved: Vec<_> = s.doc.saved_views.iter().flatten().cloned().collect();
                        if saved.len() < 2 {
                            return Err(bad("save at least two views first"));
                        }
                        let leg = 2.5;
                        let dur = (saved.len().saturating_sub(1) as f64 * leg).clamp(ANIM_DURATION.0, ANIM_DURATION.1);
                        for (i, v) in saved.into_iter().enumerate() {
                            let id = s.doc.alloc_id();
                            let name = if v.name.trim().is_empty() { format!("View {}", i + 1) } else { v.name };
                            if let Some(k) = (CameraKey {
                                id,
                                name,
                                time: i as f64 * leg,
                                target: v.target,
                                yaw: v.yaw,
                                pitch: v.pitch,
                                distance: v.distance,
                                fov_y: 30f64.to_radians(),
                                roll: v.roll,
                                ortho: v.ortho,
                                easing: Easing::Smooth,
                                look_at: LookAt::Free,
                            })
                            .sanitized()
                            {
                                shots.push(k);
                            }
                        }
                        s.doc.animation.duration = dur;
                    }
                    _ => return Err(bad("unknown preset (use turntable, push_in, orbit_reveal, or from_saved_views)")),
                }
                s.doc.animation.camera = shots;
                Ok(json!({ "shots": s.doc.animation.camera.len(), "duration": s.doc.animation.duration }))
            },
        },
        CommandSpec {
            id: "clear_animation",
            label: "Clear Animation",
            menu: "",
            shortcut: None,
            help: "Clear camera shots, animated object tracks, or the whole timeline",
            params: r#"{"what": "all"|"camera"|"objects"?}"#,
            modifies: true,
            enabled: |s| !s.doc.animation.is_empty(),
            run: |s, p| {
                match p.opt_str("what").unwrap_or("all") {
                    "all" => {
                        s.doc.animation.camera.clear();
                        s.doc.animation.tracks.clear();
                    }
                    "camera" => s.doc.animation.camera.clear(),
                    "objects" => s.doc.animation.tracks.clear(),
                    _ => return Err(bad("what must be all, camera, or objects")),
                }
                Ok(Value::Null)
            },
        },
    ]
}
