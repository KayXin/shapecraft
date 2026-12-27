//! Collapsible bottom Animation Timeline dock & 3D Camera Path overlay.
//! Non-destructive: animates cameras, bodies and folders cleanly without touching CAD History.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::DVec3;
use serde_json::json;
use shapecraft_doc::{Animation, CameraPose, Easing, ItemId, ObjectKey, Pick};
use shapecraft_render::{Camera, Overlay, Rgba};

use super::Workspace;
use crate::theme::{self, Tokens, radius};

/// Converts a `CameraPose` from `doc::animation` into a `shapecraft_render::Camera`.
pub(crate) fn camera_from_pose(base: &Camera, p: CameraPose) -> Camera {
    Camera { target: p.target, yaw: p.yaw, pitch: p.pitch, distance: p.distance, fov_y: p.fov_y, ortho: p.ortho, roll: p.roll, ..*base }
}

impl Workspace {
    /// Toggles the bottom Animation Timeline dock.
    pub fn toggle_timeline(&mut self) {
        self.timeline_open = !self.timeline_open;
        if self.timeline_open {
            self.anim_preview = true;
            self.anim_last_tick = self.now;
        } else {
            self.reset_animation_preview();
        }
    }

    /// One-click Reset: stops playback, returns parts to their resting CAD pose, and exits timeline preview.
    pub fn reset_animation_preview(&mut self) {
        self.anim_playing = false;
        self.anim_preview = false;
        self.anim_time = 0.0;
        self.anim_key_editor = None;
    }

    /// Evaluates current frame's non-destructive body poses when timeline preview or playback is active.
    pub(crate) fn current_anim_poses(&self) -> Vec<(ItemId, glam::Mat4, f32, bool)> {
        if !self.anim_preview || !self.session.doc.animation.has_objects() {
            return Vec::new();
        }
        self.session.doc.animation.eval_bodies(&self.session.doc, self.anim_time)
    }

    /// Advances timeline playback each frame when playing.
    pub(crate) fn step_timeline(&mut self, ctx: &egui::Context) {
        if !self.anim_playing {
            self.anim_last_tick = self.now;
            return;
        }
        let dt = (self.now - self.anim_last_tick).clamp(0.0, 0.1);
        self.anim_last_tick = self.now;
        let dur = self.session.doc.animation.duration.max(0.5);
        self.anim_time += dt;
        if self.anim_time >= dur {
            if self.session.doc.animation.looping {
                self.anim_time %= dur;
            } else {
                self.anim_time = dur;
                self.anim_playing = false;
            }
        }
        self.apply_timeline_camera();
        ctx.request_repaint();
    }

    /// Moves the viewport camera to the evaluated camera path pose at `self.anim_time` (if camera shots exist).
    pub(crate) fn apply_timeline_camera(&mut self) {
        if let Some(pose) = self.session.doc.animation.eval_camera(&self.session.doc, self.anim_time) {
            self.anim = None;
            self.stop_tour();
            self.camera = camera_from_pose(&self.camera, pose);
        }
    }

    /// 3D spline camera path and waypoint dots drawn in the viewport while the Timeline is open (never during playback/capture).
    pub(crate) fn camera_path_overlays(&self, out: &mut Vec<Overlay>) {
        if !self.timeline_open || self.anim_playing || self.session.doc.animation.camera.is_empty() {
            return;
        }
        let path = self.session.doc.animation.sample_path(&self.session.doc, 16);
        let col = Rgba(90, 175, 255, 220);
        for w in path.windows(2) {
            out.push(Overlay::Line { a: w[0], b: w[1], color: col, width: 2.0 });
        }
        for k in &self.session.doc.animation.camera {
            let eye = k.eye();
            let sel = self.anim_sel_shot == Some(k.id);
            let dot_col = if sel { Rgba(255, 195, 65, 255) } else { Rgba(70, 155, 255, 255) };
            out.push(Overlay::Dot { p: eye, color: dot_col, size: if sel { 11.0 } else { 8.5 } });
            // Short look direction tick from each camera dot toward its aim target.
            let fwd = (DVec3::from_array(k.target) - eye).normalize_or(-DVec3::Z);
            let tick = (k.distance * 0.14).clamp(4.0, 40.0);
            out.push(Overlay::Line { a: eye, b: eye + fwd * tick, color: dot_col.with_alpha(175), width: 1.4 });
        }
    }

    /// Renders clickable numbered labels over camera waypoints in the viewport while the Timeline is open.
    pub(crate) fn paint_camera_waypoints(&mut self, ui: &mut Ui) {
        if !self.timeline_open || self.anim_playing || self.session.doc.animation.camera.is_empty() {
            return;
        }
        let size = self.size();
        let shots = self.session.doc.animation.camera.clone();
        let layer = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Middle, ui.scope_id().with("cam-path-pts")));
        for (i, k) in shots.iter().enumerate() {
            let Some((s, _)) = self.camera.project(k.eye(), size) else { continue };
            let px = self.view_rect.min + vec2(s.x as f32, s.y as f32);
            if !self.view_rect.contains(px) {
                continue;
            }
            let badge = Rect::from_center_size(px + vec2(0.0, -16.0), vec2(22.0, 16.0));
            let sel = self.anim_sel_shot == Some(k.id);
            layer.rect_filled(badge, radius(8), if sel { theme::c(0xd9941e) } else { theme::c(0x2856c5) });
            layer.text(badge.center(), Align2::CENTER_CENTER, format!("{}", i + 1), theme::strong(10.0), Color32::WHITE);
            let hit = Rect::from_center_size(px, vec2(22.0, 22.0)).union(badge);
            if ui.interact(hit, ui.scope_id().with(("cam-wp", k.id.0)), Sense::click()).clicked() {
                self.anim_sel_shot = Some(k.id);
                self.anim_time = k.time;
                self.anim_preview = true;
                self.apply_timeline_camera();
            }
        }
    }

    /// Draws the sleek frosted Animation Timeline dock at the bottom of the viewport.
    pub(crate) fn timeline_dock(&mut self, ui: &mut Ui) {
        if !self.timeline_open || self.drawings.is_some() || self.printing {
            return;
        }
        let vp = self.viewport_rect;
        let max_w = (vp.width() - 28.0).clamp(420.0, 1020.0);
        let h = 132.0;
        let dock = Rect::from_min_size(pos2(vp.center().x - max_w * 0.5, vp.bottom() - h - 10.0), vec2(max_w, h));
        let p = ui.painter().clone();

        // Frosted panel matching ShapeCraft's sidebars (both Light & Dark themes).
        let _ = ui.interact(dock, ui.scope_id().with("timeline-dock"), Sense::click_and_drag());
        p.rect_filled(dock, radius(12), Tokens::panel());
        p.rect_stroke(dock, radius(12), Stroke::new(1.0, Tokens::panel_border()), StrokeKind::Inside);

        let head = Rect::from_min_size(dock.min, vec2(dock.width(), 34.0));
        p.hline(dock.x_range(), head.bottom(), Stroke::new(1.0, Tokens::divider()));

        let mut x = head.left() + 10.0;
        let cy = head.center().y;
        let anim = self.session.doc.animation.clone();

        // Transport buttons: Rewind, Play/Pause, Loop (vector-drawn so they look crisp on every OS).
        let icon_btn = |ui: &mut Ui, x: &mut f32, w: f32, active: bool, id: &str, draw: &dyn Fn(&egui::Painter, Rect, Color32)| -> bool {
            let r = Rect::from_min_size(pos2(*x, cy - 11.0), vec2(w, 22.0));
            let resp = ui.interact(r, ui.scope_id().with(("tl", id)), Sense::click());
            let bg = if active {
                Tokens::accent()
            } else if resp.hovered() {
                Tokens::button_hover()
            } else {
                Tokens::button()
            };
            let fg = if active { Color32::WHITE } else { Tokens::text_strong() };
            ui.painter().rect_filled(r, radius(5), bg);
            draw(ui.painter(), r, fg);
            *x += w + 4.0;
            resp.clicked()
        };
        let btn = |ui: &mut Ui, x: &mut f32, w: f32, label: &str, active: bool, id: &str| -> bool {
            let r = Rect::from_min_size(pos2(*x, cy - 11.0), vec2(w, 22.0));
            let resp = ui.interact(r, ui.scope_id().with(("tl", id)), Sense::click());
            let bg = if active {
                Tokens::accent()
            } else if resp.hovered() {
                Tokens::button_hover()
            } else {
                Tokens::button()
            };
            ui.painter().rect_filled(r, radius(5), bg);
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                label,
                theme::strong(11.0),
                if active { Color32::WHITE } else { Tokens::text_strong() },
            );
            *x += w + 4.0;
            resp.clicked()
        };

        if icon_btn(ui, &mut x, 26.0, false, "rewind", &|p, r, fg| {
            let c = r.center();
            p.line_segment([pos2(c.x - 5.0, c.y - 4.5), pos2(c.x - 5.0, c.y + 4.5)], Stroke::new(1.8, fg));
            p.add(egui::Shape::convex_polygon(
                vec![pos2(c.x - 3.0, c.y), pos2(c.x + 4.5, c.y - 4.5), pos2(c.x + 4.5, c.y + 4.5)],
                fg,
                Stroke::NONE,
            ));
        }) {
            self.anim_playing = false;
            self.anim_time = 0.0;
            self.anim_preview = true;
            self.apply_timeline_camera();
        }
        let playing = self.anim_playing;
        if icon_btn(ui, &mut x, 28.0, playing, "play", &move |p, r, fg| {
            let c = r.center();
            if playing {
                p.rect_filled(Rect::from_center_size(pos2(c.x - 2.8, c.y), vec2(2.6, 9.0)), 1.0, fg);
                p.rect_filled(Rect::from_center_size(pos2(c.x + 2.8, c.y), vec2(2.6, 9.0)), 1.0, fg);
            } else {
                p.add(egui::Shape::convex_polygon(
                    vec![pos2(c.x - 3.5, c.y - 5.0), pos2(c.x + 5.0, c.y), pos2(c.x - 3.5, c.y + 5.0)],
                    fg,
                    Stroke::NONE,
                ));
            }
        }) {
            self.anim_playing = !self.anim_playing;
            if self.anim_playing {
                self.anim_preview = true;
                self.anim_last_tick = self.now;
                if self.anim_time >= anim.duration - 0.02 {
                    self.anim_time = 0.0;
                }
            }
        }
        if icon_btn(ui, &mut x, 26.0, anim.looping, "loop", &|p, r, fg| {
            let c = r.center();
            let rad = 4.6;
            let pts: Vec<egui::Pos2> = (0..=14)
                .map(|i| {
                    let a = -0.35 + (i as f32 / 14.0) * std::f32::consts::TAU * 0.78;
                    pos2(c.x + a.cos() * rad, c.y + a.sin() * rad)
                })
                .collect();
            p.add(egui::Shape::line(pts, Stroke::new(1.6, fg)));
            let tip = pos2(c.x + (-0.35f32).cos() * rad, c.y + (-0.35f32).sin() * rad);
            p.add(egui::Shape::convex_polygon(vec![tip + vec2(1.5, 2.5), tip + vec2(2.5, -2.5), tip + vec2(-2.5, -0.5)], fg, Stroke::NONE));
        }) {
            let _ = self.run("anim_settings", json!({ "looping": !anim.looping }));
        }

        // Time readout + Duration cycle + FPS cycle
        x += 4.0;
        let readout = format!("{:.2}s / {:.1}s", self.anim_time, anim.duration);
        let tr = Rect::from_min_size(pos2(x, cy - 11.0), vec2(84.0, 22.0));
        let tr_resp =
            ui.interact(tr, ui.scope_id().with("tl-dur"), Sense::click()).on_hover_text("Click to cycle duration (4s / 6s / 10s / 15s)");
        p.rect_filled(tr, radius(5), if tr_resp.hovered() { Tokens::button_hover() } else { Tokens::field() });
        p.text(tr.center(), Align2::CENTER_CENTER, readout, theme::body(10.5), Tokens::text_strong());
        if tr_resp.clicked() {
            let next = if anim.duration < 5.0 {
                6.0
            } else if anim.duration < 8.5 {
                10.0
            } else if anim.duration < 13.0 {
                15.0
            } else {
                4.0
            };
            let _ = self.run("anim_settings", json!({ "duration": next }));
        }
        x += 88.0;

        let fps_txt = format!("{} fps", anim.fps);
        if btn(ui, &mut x, 46.0, &fps_txt, false, "fps") {
            let next = match anim.fps {
                24 => 30,
                30 => 60,
                _ => 24,
            };
            let _ = self.run("anim_settings", json!({ "fps": next }));
        }

        x += 6.0;
        // + Shot (records current camera view at playhead)
        if btn(ui, &mut x, 64.0, "+ Shot", false, "add-shot") {
            let c = self.camera;
            let look_at = if let Some(b) = self.session.selection.iter().find_map(Pick::body) {
                json!({ "mode": "body", "body": b.0 })
            } else {
                json!({ "mode": "free" })
            };
            if let Some(out) = self.run(
                "add_camera_key",
                json!({
                    "time": self.anim_time,
                    "target": c.target.to_array(),
                    "yaw": c.yaw,
                    "pitch": c.pitch,
                    "distance": c.distance,
                    "fov_y": c.fov_y,
                    "roll": c.roll,
                    "ortho": c.ortho_amount(),
                    "look_at": look_at,
                }),
            ) {
                self.anim_sel_shot = out["id"].as_u64().map(ItemId);
                self.anim_preview = true;
            }
        }

        // + Part Key (opens or adds animated keyframe for selected body/folder)
        let picked_item = self.session.selection.iter().find_map(Pick::body);
        if btn(ui, &mut x, 72.0, "+ Part Key", self.anim_key_editor.is_some(), "add-part") {
            if let Some(item) = picked_item.or_else(|| self.session.doc.bodies.first().map(|b| b.id)) {
                self.anim_preview = true;
                self.anim_key_editor = if self.anim_key_editor == Some(item) { None } else { Some(item) };
                // Ensure a key exists at playhead so the user sees it on the track right away.
                let cur = self
                    .session
                    .doc
                    .animation
                    .tracks
                    .iter()
                    .find(|t| t.item == item)
                    .and_then(|t| Animation::eval_track(t, self.anim_time))
                    .unwrap_or_default();
                let _ = self.run(
                    "add_object_key",
                    json!({
                        "item": item.0,
                        "time": self.anim_time,
                        "translation": cur.translation,
                        "rotation": cur.rotation,
                        "scale": cur.scale,
                        "opacity": cur.opacity,
                    }),
                );
            } else {
                self.toast("Add a body first to animate it");
            }
        }

        // Right-aligned buttons: Reset, Export Video…, Close
        let close_r = Rect::from_min_size(pos2(head.right() - 28.0, cy - 11.0), vec2(22.0, 22.0));
        let close_resp = ui.interact(close_r, ui.scope_id().with("tl-close"), Sense::click());
        p.rect_filled(close_r, radius(5), if close_resp.hovered() { Tokens::button_hover() } else { Color32::TRANSPARENT });
        crate::icons::paint(&p, close_r.shrink(5.5), crate::icons::Icon::Close, Tokens::text_dim());
        if close_resp.clicked() {
            self.toggle_timeline();
            return;
        }

        let exp_r = Rect::from_min_size(pos2(close_r.left() - 94.0, cy - 11.0), vec2(88.0, 22.0));
        let exp_resp = ui.interact(exp_r, ui.scope_id().with("tl-export"), Sense::click());
        p.rect_filled(exp_r, radius(5), if exp_resp.hovered() { theme::c(0x3c67f0) } else { Tokens::accent() });
        p.text(exp_r.center(), Align2::CENTER_CENTER, crate::i18n::tr("Export Video…"), theme::strong(11.0), Color32::WHITE);
        if exp_resp.clicked() {
            self.open_video_dialog();
        }

        let rst_r = Rect::from_min_size(pos2(exp_r.left() - 56.0, cy - 11.0), vec2(50.0, 22.0));
        let rst_resp = ui.interact(rst_r, ui.scope_id().with("tl-reset"), Sense::click()).on_hover_text("Return parts to resting CAD pose");
        p.rect_filled(rst_r, radius(5), if rst_resp.hovered() { Tokens::button_hover() } else { Tokens::button() });
        p.text(rst_r.center(), Align2::CENTER_CENTER, crate::i18n::tr("Reset"), theme::body(11.0), Tokens::text_strong());
        if rst_resp.clicked() {
            self.reset_animation_preview();
        }

        // ---- Ruler & Tracks ----
        let label_w = 104.0;
        let track_left = dock.left() + label_w;
        let track_right = dock.right() - 14.0;
        let track_w = (track_right - track_left).max(40.0);
        let dur = anim.duration.max(0.5);
        let time_to_x = |t: f64| track_left + ((t / dur).clamp(0.0, 1.0) as f32) * track_w;
        let x_to_time = |px: f32| (((px - track_left) / track_w).clamp(0.0, 1.0) as f64) * dur;

        // Time ruler (20 pt tall)
        let ruler = Rect::from_min_max(pos2(track_left, head.bottom() + 2.0), pos2(track_right, head.bottom() + 22.0));
        let ruler_resp = ui.interact(ruler.expand2(vec2(6.0, 0.0)), ui.scope_id().with("tl-ruler"), Sense::click_and_drag());
        if (ruler_resp.dragged() || ruler_resp.clicked())
            && let Some(pos) = ruler_resp.interact_pointer_pos()
        {
            self.anim_playing = false;
            self.anim_preview = true;
            self.anim_time = x_to_time(pos.x);
            self.apply_timeline_camera();
        }
        let step_s = if dur <= 5.0 {
            0.5
        } else if dur <= 15.0 {
            1.0
        } else {
            2.0
        };
        let mut tick = 0.0;
        while tick <= dur + 1e-6 {
            let tx = time_to_x(tick);
            p.line_segment([pos2(tx, ruler.bottom() - 6.0), pos2(tx, ruler.bottom())], Stroke::new(1.0, theme::c(0x5a5a60)));
            p.text(pos2(tx, ruler.top() + 7.0), Align2::CENTER_CENTER, format!("{tick:.0}s"), theme::body(9.5), Tokens::text_dim());
            tick += step_s;
        }
        p.hline(dock.x_range(), ruler.bottom(), Stroke::new(1.0, theme::c(0x323238)));

        // Camera track row (24 pt)
        let cam_row = Rect::from_min_max(pos2(dock.left() + 10.0, ruler.bottom() + 3.0), pos2(track_right, ruler.bottom() + 27.0));
        p.text(
            pos2(cam_row.left(), cam_row.center().y),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Camera Path"),
            theme::strong(10.5),
            theme::c(0x7ab2ff),
        );
        p.line_segment([pos2(track_left, cam_row.center().y), pos2(track_right, cam_row.center().y)], Stroke::new(1.0, theme::c(0x343a48)));
        for k in &anim.camera {
            let kx = time_to_x(k.time);
            let kc = pos2(kx, cam_row.center().y);
            let sel = self.anim_sel_shot == Some(k.id);
            let d = 5.5;
            let pts = vec![kc + vec2(0.0, -d), kc + vec2(d, 0.0), kc + vec2(0.0, d), kc + vec2(-d, 0.0)];
            let kr = Rect::from_center_size(kc, vec2(14.0, 16.0));
            let kresp = ui.interact(kr, ui.scope_id().with(("tl-cam", k.id.0)), Sense::click_and_drag());
            p.add(egui::Shape::convex_polygon(
                pts,
                if sel { theme::c(0xf5b841) } else { theme::c(0x4c8dff) },
                Stroke::new(1.0, Color32::WHITE),
            ));
            if kresp.clicked() {
                self.anim_sel_shot = Some(k.id);
                self.anim_time = k.time;
                self.anim_preview = true;
                self.apply_timeline_camera();
            }
            if kresp.dragged()
                && let Some(pos) = kresp.interact_pointer_pos()
            {
                let nt = x_to_time(pos.x);
                self.anim_time = nt;
                self.live_run("update_camera_key", json!({ "id": k.id.0, "time": nt }));
                self.apply_timeline_camera();
            }
            if kresp.drag_stopped() {
                self.live_step = None;
            }
            kresp.context_menu(|ui| {
                ui.label(&k.name);
                for ease in [Easing::Smooth, Easing::Linear, Easing::EaseIn, Easing::EaseOut] {
                    if ui.selectable_label(k.easing == ease, ease.label()).clicked() {
                        let _ = self.run("update_camera_key", json!({ "id": k.id.0, "easing": ease }));
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Free Aim").clicked() {
                    let _ = self.run("update_camera_key", json!({ "id": k.id.0, "look_at": { "mode": "free" } }));
                    ui.close();
                }
                if let Some(b) = self.session.selection.iter().find_map(Pick::body)
                    && ui.button("Lock onto Selected Body").clicked()
                {
                    let _ = self.run("update_camera_key", json!({ "id": k.id.0, "look_at": { "mode": "body", "body": b.0 } }));
                    ui.close();
                }
                ui.separator();
                if ui.button("Delete Shot").clicked() {
                    let _ = self.run("delete_camera_key", json!({ "id": k.id.0 }));
                    ui.close();
                }
            });
        }

        // Object / Folder tracks (up to 2 rows directly visible, scrollable if more)
        let tracks_top = cam_row.bottom() + 2.0;
        let tracks_rect = Rect::from_min_max(pos2(dock.left() + 10.0, tracks_top), pos2(dock.right() - 6.0, dock.bottom() - 4.0));
        if anim.tracks.is_empty() {
            p.text(
                pos2(tracks_rect.left(), tracks_rect.center().y),
                Align2::LEFT_CENTER,
                crate::i18n::tr("Select a body and click + Part Key to animate move, spin, scale or fade."),
                theme::body(10.5),
                Tokens::text_dim(),
            );
        } else {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(tracks_rect));
            egui::ScrollArea::vertical().id_salt("tl-tracks").show(&mut child, |ui| {
                for track in &anim.tracks {
                    let (row, _) = ui.allocate_exact_size(vec2(tracks_rect.width(), 22.0), Sense::hover());
                    let rp = ui.painter().clone();
                    let name = self.session.doc.item_name(track.item).unwrap_or("Part").to_string();
                    let active = self.anim_key_editor == Some(track.item);
                    let lbl_r = Rect::from_min_size(row.min, vec2(label_w - 14.0, row.height()));
                    let lresp = ui.interact(lbl_r, ui.scope_id().with(("tl-trk-lbl", track.item.0)), Sense::click());
                    rp.text(
                        pos2(lbl_r.left(), lbl_r.center().y),
                        Align2::LEFT_CENTER,
                        &name,
                        theme::body(10.5),
                        if active { theme::c(0xffbe55) } else { Tokens::text() },
                    );
                    if lresp.clicked() {
                        self.anim_key_editor = if active { None } else { Some(track.item) };
                        self.anim_preview = true;
                    }
                    rp.line_segment(
                        [pos2(track_left, row.center().y), pos2(track_right, row.center().y)],
                        Stroke::new(1.0, theme::c(0x3a3630)),
                    );
                    for (ki, k) in track.keys.iter().enumerate() {
                        let kx = time_to_x(k.time);
                        let kc = pos2(kx, row.center().y);
                        let d = 5.0;
                        let pts = vec![kc + vec2(0.0, -d), kc + vec2(d, 0.0), kc + vec2(0.0, d), kc + vec2(-d, 0.0)];
                        let kr = Rect::from_center_size(kc, vec2(14.0, 16.0));
                        let kresp = ui.interact(kr, ui.scope_id().with(("tl-ok", track.item.0, ki)), Sense::click_and_drag());
                        rp.add(egui::Shape::convex_polygon(pts, theme::c(0xf2a13c), Stroke::new(1.0, Color32::WHITE)));
                        if kresp.clicked() {
                            self.anim_time = k.time;
                            self.anim_preview = true;
                            self.anim_key_editor = Some(track.item);
                        }
                        if kresp.dragged()
                            && let Some(pos) = kresp.interact_pointer_pos()
                        {
                            let nt = x_to_time(pos.x);
                            self.anim_time = nt;
                            let _ = self.run("delete_object_key", json!({ "item": track.item.0, "time": k.time }));
                            let _ = self.run(
                                "add_object_key",
                                json!({
                                    "item": track.item.0,
                                    "time": nt,
                                    "translation": k.translation,
                                    "rotation": k.rotation,
                                    "scale": k.scale,
                                    "opacity": k.opacity,
                                    "visible": k.visible,
                                    "easing": k.easing,
                                }),
                            );
                        }
                        kresp.context_menu(|ui| {
                            if ui.button("Delete Keyframe").clicked() {
                                let _ = self.run("delete_object_key", json!({ "item": track.item.0, "time": k.time }));
                                ui.close();
                            }
                            if ui.button("Clear Track").clicked() {
                                let _ = self.run("delete_object_key", json!({ "item": track.item.0 }));
                                ui.close();
                            }
                        });
                    }
                }
            });
        }

        // Playhead needle across ruler & tracks
        let px = time_to_x(self.anim_time);
        p.line_segment([pos2(px, ruler.top()), pos2(px, dock.bottom() - 4.0)], Stroke::new(1.5, theme::c(0x4c8dff)));
        p.add(egui::Shape::convex_polygon(
            vec![pos2(px - 5.0, ruler.top()), pos2(px + 5.0, ruler.top()), pos2(px, ruler.top() + 7.0)],
            theme::c(0x4c8dff),
            Stroke::NONE,
        ));

        // Floating compact pose editor card directly above the timeline when editing an animated part!
        if let Some(item) = self.anim_key_editor {
            self.part_key_popover(ui, dock, item);
        }
    }

    /// Compact, super-intuitive Move / Spin / Scale / Fade keyframe editor floating above the timeline bar.
    fn part_key_popover(&mut self, ui: &mut Ui, dock: Rect, item: ItemId) {
        let name = match self.session.doc.item_name(item) {
            Some(n) => n.to_string(),
            None => {
                self.anim_key_editor = None;
                return;
            }
        };
        let cur = self
            .session
            .doc
            .animation
            .tracks
            .iter()
            .find(|t| t.item == item)
            .and_then(|t| Animation::eval_track(t, self.anim_time))
            .unwrap_or_else(|| ObjectKey { time: self.anim_time, ..ObjectKey::default() });
        let card = Rect::from_min_size(pos2(dock.left() + 120.0, dock.top() - 156.0), vec2(330.0, 148.0));
        egui::Area::new(ui.scope_id().with("part-key-card")).fixed_pos(card.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(card.size(), Sense::click());
            let p = ui.painter();
            p.rect_filled(rect, radius(10), theme::themed(Color32::from_rgba_unmultiplied(30, 30, 34, 246)));
            p.rect_stroke(rect, radius(10), Stroke::new(1.0, theme::c(0x4a4a52)), StrokeKind::Inside);
            p.text(
                pos2(rect.left() + 12.0, rect.top() + 14.0),
                Align2::LEFT_CENTER,
                format!("{name} @ {:.2}s", self.anim_time),
                theme::strong(11.5),
                theme::c(0xffbe55),
            );
            let close = Rect::from_center_size(pos2(rect.right() - 14.0, rect.top() + 14.0), vec2(18.0, 18.0));
            p.text(close.center(), Align2::CENTER_CENTER, "✕", theme::body(10.5), Tokens::text_dim());
            if ui.interact(close, ui.scope_id().with("pk-close"), Sense::click()).clicked() {
                self.anim_key_editor = None;
                return;
            }

            let mut next = cur.clone();
            let mut changed = false;
            let inner = Rect::from_min_max(rect.min + vec2(12.0, 28.0), rect.max - vec2(12.0, 8.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            child.spacing_mut().item_spacing.y = 4.0;
            child.horizontal(|ui| {
                ui.label(egui::RichText::new("Move mm").font(theme::body(10.5)).color(Tokens::text_dim()));
                for (axis, lbl) in [(0, "X"), (1, "Y"), (2, "Z")] {
                    ui.label(lbl);
                    let r = ui.add(egui::DragValue::new(&mut next.translation[axis]).speed(1.0).range(-100_000.0..=100_000.0));
                    changed |= r.changed();
                }
            });
            child.horizontal(|ui| {
                ui.label(egui::RichText::new("Spin deg ").font(theme::body(10.5)).color(Tokens::text_dim()));
                for (axis, lbl) in [(0, "X"), (1, "Y"), (2, "Z")] {
                    ui.label(lbl);
                    let r = ui.add(egui::DragValue::new(&mut next.rotation[axis]).speed(1.5).range(-3600.0..=3600.0));
                    changed |= r.changed();
                }
            });
            child.horizontal(|ui| {
                ui.label(egui::RichText::new("Scale     ").font(theme::body(10.5)).color(Tokens::text_dim()));
                let mut uni = next.scale[0];
                if ui.add(egui::DragValue::new(&mut uni).speed(0.02).range(0.01..=100.0)).changed() {
                    next.scale = [uni, uni, uni];
                    changed = true;
                }
                ui.add_space(10.0);
                ui.label(egui::RichText::new("Opacity").font(theme::body(10.5)).color(Tokens::text_dim()));
                let mut op = next.opacity * 100.0;
                if ui.add(egui::DragValue::new(&mut op).speed(1.0).range(0.0..=100.0).suffix("%")).changed() {
                    next.opacity = (op / 100.0).clamp(0.0, 1.0);
                    changed = true;
                }
            });
            child.horizontal(|ui| {
                if ui.button("Reset Pose").clicked() {
                    next = ObjectKey { time: self.anim_time, ..ObjectKey::default() };
                    changed = true;
                }
                if ui.button("Hide").clicked() {
                    next.opacity = 0.0;
                    changed = true;
                }
                if ui.button("Show").clicked() {
                    next.opacity = 1.0;
                    next.visible = true;
                    changed = true;
                }
            });

            if changed {
                self.live_run(
                    "add_object_key",
                    json!({
                        "item": item.0,
                        "time": self.anim_time,
                        "translation": next.translation,
                        "rotation": next.rotation,
                        "scale": next.scale,
                        "opacity": next.opacity,
                        "visible": next.visible,
                        "easing": next.easing,
                    }),
                );
            }
        });
    }
}
