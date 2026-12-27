//! Film & Architecture Lighting UI (Visualization ▸ Lights tab, Light Properties, and direct 3D viewport gizmo).

use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::{DVec2, DVec3};
use serde_json::json;
use shapecraft_doc::{ItemId, LIGHT_KELVIN, LIGHT_LUMENS, LIGHT_SIZE_MM, LIGHT_SPREAD, LightKind, Pick, SceneLight, kelvin_to_srgb};

use super::Workspace;
use super::visual::{Slider, checkbox, color_picker, done_button, slider};
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens, radius};

/// Active drag state for direct manipulation of a selected light in the viewport.
#[derive(Clone, Copy, Debug)]
pub(crate) enum LightDrag {
    /// Moving light position along world axis (0=X, 1=Y, 2=Z), keeping original `start_pos` and drag ray anchor.
    Axis { id: ItemId, axis: usize, start_pos: DVec3, start_t: f64, move_target: bool },
    /// Dragging light position freely on the camera's screen plane.
    Free { id: ItemId, start_pos: DVec3, start_target: DVec3, start_plane_pt: DVec3, move_target: bool },
    /// Dragging the aim target point (snaps onto visible model surfaces under cursor!).
    Target { id: ItemId, start_target: DVec3, start_plane_pt: DVec3 },
}

fn srgb(c: [f32; 3]) -> Color32 {
    Color32::from_rgb(
        (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

fn kind_icon(kind: LightKind) -> Icon {
    match kind {
        LightKind::Panel => Icon::LightPanel,
        LightKind::Spot => Icon::LightSpot,
        LightKind::Tube => Icon::LightTube,
        LightKind::Bulb => Icon::Light,
    }
}

/// The Lights tab inside Visualization's sidebar: 1-click studio setups, 4 light shapes to add, and the scene's light list.
pub(super) fn lights_tab(ws: &mut Workspace, ui: &mut Ui) {
    let w = ui.available_width() - 8.0;
    ui.add_space(4.0);
    ui.label(egui::RichText::new(crate::i18n::tr("Quick Studio Setups")).font(theme::strong(13.0)).color(Tokens::text_strong()));
    ui.add_space(4.0);

    let presets: [(&str, &str); 6] = [
        ("3-Point Studio", "three_point"),
        ("Dramatic Rim", "dramatic"),
        ("Arch Daylight", "architectural"),
        ("Product Softbox", "softbox"),
        ("Warm Interior", "warm_interior"),
        ("Clear Lights", "clear"),
    ];
    let cw = (w - 6.0) / 2.0;
    for pair in presets.chunks(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (label, id) in pair {
                let (rect, resp) = ui.allocate_exact_size(vec2(cw, 28.0), Sense::click());
                let p = ui.painter();
                let (bg, fg) = if *id == "clear" {
                    let bg = if theme::is_light() {
                        if resp.hovered() { Color32::from_rgb(245, 206, 206) } else { Color32::from_rgb(250, 224, 224) }
                    } else if resp.hovered() {
                        Color32::from_rgb(88, 48, 48)
                    } else {
                        Color32::from_rgb(64, 38, 38)
                    };
                    let fg = if theme::is_light() { Color32::from_rgb(175, 36, 32) } else { Color32::from_rgb(255, 168, 164) };
                    (bg, fg)
                } else {
                    (if resp.hovered() { Tokens::button_hover() } else { Tokens::button() }, Tokens::text_strong())
                };
                p.rect_filled(rect, radius(6), bg);
                p.rect_stroke(rect, radius(6), Stroke::new(1.0, Tokens::panel_border()), StrokeKind::Inside);
                p.text(rect.center(), Align2::CENTER_CENTER, crate::i18n::tr_s(*label), theme::body(11.5), fg);
                if resp.clicked() {
                    let _ = ws.run("apply_lighting_preset", json!({ "preset": id }));
                    ws.session.selection.clear();
                }
            }
        });
        ui.add_space(4.0);
    }

    ui.add_space(8.0);
    ui.label(egui::RichText::new(crate::i18n::tr("Add Light")).font(theme::strong(13.0)).color(Tokens::text_strong()));
    ui.add_space(4.0);

    let shapes = [
        (LightKind::Panel, "panel", "Panel"),
        (LightKind::Spot, "spot", "Spot"),
        (LightKind::Tube, "tube", "Tube"),
        (LightKind::Bulb, "bulb", "Bulb"),
    ];
    let bw = (w - 12.0) / 4.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (kind, code, label) in shapes {
            let (rect, resp) = ui.allocate_exact_size(vec2(bw, 48.0), Sense::click());
            let p = ui.painter();
            p.rect_filled(rect, radius(6), if resp.hovered() { Tokens::button_hover() } else { Tokens::button() });
            p.rect_stroke(
                rect,
                radius(6),
                Stroke::new(1.0, if resp.hovered() { Tokens::accent() } else { Tokens::panel_border() }),
                StrokeKind::Inside,
            );
            icons::paint(
                p,
                Rect::from_center_size(pos2(rect.center().x, rect.top() + 18.0), vec2(18.0, 18.0)),
                kind_icon(kind),
                Tokens::text_strong(),
            );
            p.text(
                pos2(rect.center().x, rect.bottom() - 10.0),
                Align2::CENTER_CENTER,
                crate::i18n::tr_s(label),
                theme::body(10.5),
                Tokens::text(),
            );
            if resp.clicked()
                && let Some(out) = ws.run("add_light", json!({ "kind": code }))
                && let Some(id) = out["light"].as_u64().map(ItemId)
            {
                ws.session.selection = vec![Pick::Light { light: id }];
                ws.vis_changing = false;
            }
        }
    });

    ui.add_space(10.0);
    let lights: Vec<SceneLight> = ws.session.doc.lights.clone();
    ui.label(
        egui::RichText::new(format!("{} ({})", crate::i18n::tr("Scene Lights"), lights.len()))
            .font(theme::strong(13.0))
            .color(Tokens::text_strong()),
    );
    ui.add_space(4.0);
    if lights.is_empty() {
        ui.label(
            egui::RichText::new(crate::i18n::tr("Pick a studio preset or add a light above to illuminate your model."))
                .font(theme::body(11.0))
                .color(Tokens::text_dim()),
        );
        return;
    }

    for light in lights {
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 42.0), Sense::click());
        if resp.hovered() {
            ws.items_hover = Some(Pick::Light { light: light.id });
        }
        let p = ui.painter().clone();
        let selected = ws.session.selection.contains(&Pick::Light { light: light.id });
        let bg = if selected {
            Tokens::accent().gamma_multiply(0.28)
        } else if resp.hovered() {
            Tokens::button_hover()
        } else {
            Tokens::button()
        };
        p.rect_filled(rect, radius(6), bg);
        if selected {
            p.rect_stroke(rect, radius(6), Stroke::new(1.2, Tokens::accent()), StrokeKind::Inside);
        }
        let icon_col = if light.visible { srgb(light.color) } else { Tokens::text_dim() };
        icons::paint(
            &p,
            Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0)),
            kind_icon(light.kind),
            icon_col,
        );
        p.text(
            pos2(rect.left() + 34.0, rect.top() + 14.0),
            Align2::LEFT_CENTER,
            &light.name,
            theme::strong(12.0),
            if light.visible { Tokens::text_strong() } else { Tokens::text_dim() },
        );
        let sub = format!("{} · {:.0} lm", light.kind.short_label(), light.intensity);
        p.text(pos2(rect.left() + 34.0, rect.bottom() - 12.0), Align2::LEFT_CENTER, sub, theme::body(10.0), Tokens::text_dim());

        // On/Off eye toggle + delete button.
        let eye_r = Rect::from_center_size(pos2(rect.right() - 40.0, rect.center().y), vec2(22.0, 22.0));
        let eye_resp = ui.interact(eye_r, ui.scope_id().with(("light-eye", light.id.0)), Sense::click());
        icons::paint(
            &p,
            eye_r.shrink(4.0),
            if light.visible { Icon::Eye } else { Icon::EyeOff },
            if eye_resp.hovered() { Tokens::text_strong() } else { Tokens::text_dim() },
        );
        let del_r = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(20.0, 20.0));
        let del_resp = ui.interact(del_r, ui.scope_id().with(("light-del", light.id.0)), Sense::click());
        icons::paint(&p, del_r.shrink(4.0), Icon::Close, if del_resp.hovered() { theme::c(0xff6b6b) } else { Tokens::text_dim() });

        if eye_resp.clicked() {
            let _ = ws.run("update_light", json!({ "light": light.id.0, "visible": !light.visible }));
        } else if del_resp.clicked() {
            let _ = ws.run("delete_light", json!({ "light": light.id.0 }));
        } else if resp.clicked() {
            ws.session.selection = vec![Pick::Light { light: light.id }];
            ws.vis_changing = false;
        }
        ui.add_space(4.0);
    }
}

/// Returns the single selected light id if one is selected.
pub(super) fn selected_light(ws: &Workspace) -> Option<ItemId> {
    ws.session.selection.iter().find_map(|p| match *p {
        Pick::Light { light } if ws.session.doc.light(light).is_some() => Some(light),
        _ => None,
    })
}

/// Light Properties sidebar shown when a scene light is selected in Visualization.
pub(super) fn properties(ws: &mut Workspace, ui: &mut Ui, r: Rect, light_id: ItemId) {
    let shown = Rect::from_min_max(r.min + vec2(0.0, 4.0), pos2(r.right(), r.bottom() - 42.0));
    let key = ui.scope_id().with(("light-props-h", light_id.0));
    let tall = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(620.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(shown));
    egui::ScrollArea::vertical().id_salt(("light-props", light_id.0)).show(&mut child, |ui| {
        let (all, _) = ui.allocate_exact_size(vec2(shown.width(), tall.max(1.0)), Sense::hover());
        let end = light_rows(ws, ui, Rect::from_min_size(all.min - vec2(0.0, 4.0), r.size()), light_id);
        ui.data_mut(|d| d.insert_temp(key, end - all.top()));
    });
    if done_button(ui, r, "light-done") {
        ws.session.selection.clear();
        ws.vis_tab = 3;
    }
}

fn light_slider(ws: &mut Workspace, ui: &mut Ui, light_id: ItemId, s: Slider<&str>, key: &str) {
    let out = slider(ui, s);
    if out.started {
        ws.live_step = None;
    }
    if let Some(v) = out.value {
        ws.live_run("update_light", json!({ "light": light_id.0, key: v }));
    }
    if out.stopped {
        ws.live_step = None;
    }
}

fn light_rows(ws: &mut Workspace, ui: &mut Ui, r: Rect, light_id: ItemId) -> f32 {
    let Some(l) = ws.session.doc.light(light_id).cloned() else { return r.top() + 40.0 };
    let p = ui.painter().clone();
    let left = r.left() + 14.0;
    let w = r.width() - 28.0;
    p.text(pos2(r.center().x, r.top() + 18.0), Align2::CENTER_CENTER, &l.name, theme::strong(12.5), Tokens::text_strong());

    // Shape switcher strip.
    let mut y = r.top() + 36.0;
    let kinds = [
        (LightKind::Panel, "panel", "Panel"),
        (LightKind::Spot, "spot", "Spot"),
        (LightKind::Tube, "tube", "Tube"),
        (LightKind::Bulb, "bulb", "Bulb"),
    ];
    let sw = w / 4.0;
    let bar = Rect::from_min_size(pos2(left, y), vec2(w, 24.0));
    p.rect_filled(bar, radius(6), theme::c(0x2b2b2e));
    for (i, (k, code, lbl)) in kinds.into_iter().enumerate() {
        let seg = Rect::from_min_size(pos2(left + sw * i as f32, y), vec2(sw, 24.0)).shrink(1.0);
        if l.kind == k {
            p.rect_filled(seg, radius(5), theme::c(0x5a5a60));
        }
        p.text(seg.center(), Align2::CENTER_CENTER, crate::i18n::tr_s(lbl), theme::body(11.0), Tokens::text_strong());
        if ui.interact(seg, ui.scope_id().with(("lkind", i)), Sense::click()).clicked() && l.kind != k {
            let _ = ws.run("update_light", json!({ "light": light_id.0, "kind": code }));
        }
    }
    y += 38.0;

    // On/Off + Cast Shadows checkboxes.
    if checkbox(ui, pos2(left, y), "Light On", l.visible, "light-on") {
        let _ = ws.run("update_light", json!({ "light": light_id.0, "visible": !l.visible }));
    }
    if matches!(l.kind, LightKind::Spot | LightKind::Panel)
        && checkbox(ui, pos2(left + w * 0.5, y), "Cast Shadows", l.cast_shadows, "light-shadows")
    {
        let _ = ws.run("update_light", json!({ "light": light_id.0, "cast_shadows": !l.cast_shadows }));
    }
    y += 28.0;

    // Power (Lumens) — log-ish feel via linear up to 15000 (typing supports up to 50000).
    light_slider(
        ws,
        ui,
        light_id,
        Slider {
            left,
            top: y,
            width: w,
            label: "Intensity",
            value: l.intensity.clamp(LIGHT_LUMENS.0, 15_000.0),
            range: (0.0, 15_000.0),
            log: false,
            text: &format!("{:.0} lm", l.intensity),
            id: "l-int",
        },
        "intensity",
    );
    y += 48.0;

    // Color Temperature (Kelvin)
    let kv = l.kelvin.unwrap_or(5600.0);
    light_slider(
        ws,
        ui,
        light_id,
        Slider {
            left,
            top: y,
            width: w,
            label: "Temperature",
            value: kv,
            range: LIGHT_KELVIN,
            log: false,
            text: &format!("{kv:.0} K"),
            id: "l-kelvin",
        },
        "kelvin",
    );
    y += 48.0;

    // Softness / Diffusion
    light_slider(
        ws,
        ui,
        light_id,
        Slider {
            left,
            top: y,
            width: w,
            label: "Softness",
            value: l.softness,
            range: (0.0, 1.0),
            log: false,
            text: &format!("{:.0}%", l.softness * 100.0),
            id: "l-soft",
        },
        "softness",
    );
    y += 48.0;

    // Spread Angle (directional lights)
    if l.kind.directional() {
        light_slider(
            ws,
            ui,
            light_id,
            Slider {
                left,
                top: y,
                width: w,
                label: "Spread Angle",
                value: l.spread,
                range: LIGHT_SPREAD,
                log: false,
                text: &format!("{:.0}°", l.spread),
                id: "l-spread",
            },
            "spread",
        );
        y += 48.0;
    }

    // Emitter Dimensions
    let w_label = match l.kind {
        LightKind::Panel => "Width",
        LightKind::Spot | LightKind::Bulb => "Diameter",
        LightKind::Tube => "Length",
    };
    light_slider(
        ws,
        ui,
        light_id,
        Slider {
            left,
            top: y,
            width: w,
            label: w_label,
            value: l.width.clamp(LIGHT_SIZE_MM.0, 2000.0),
            range: (2.0, 500.0),
            log: true,
            text: &format!("{:.0} mm", l.width),
            id: "l-width",
        },
        "width",
    );
    y += 48.0;

    if matches!(l.kind, LightKind::Panel | LightKind::Tube) {
        let h_label = if l.kind == LightKind::Panel { "Height" } else { "Diameter" };
        light_slider(
            ws,
            ui,
            light_id,
            Slider {
                left,
                top: y,
                width: w,
                label: h_label,
                value: l.height.clamp(LIGHT_SIZE_MM.0, 2000.0),
                range: (2.0, 500.0),
                log: true,
                text: &format!("{:.0} mm", l.height),
                id: "l-height",
            },
            "height",
        );
        y += 48.0;

        light_slider(
            ws,
            ui,
            light_id,
            Slider {
                left,
                top: y,
                width: w,
                label: "Roll",
                value: l.roll,
                range: (-180.0, 180.0),
                log: false,
                text: &format!("{:.0}°", l.roll),
                id: "l-roll",
            },
            "roll",
        );
        y += 48.0;
    }

    // Max Distance (0 = Auto)
    let md_text = if l.max_distance <= 1.0 { "Auto".into() } else { format!("{:.0} mm", l.max_distance) };
    light_slider(
        ws,
        ui,
        light_id,
        Slider {
            left,
            top: y,
            width: w,
            label: "Max Distance",
            value: l.max_distance.clamp(0.0, 5000.0),
            range: (0.0, 5000.0),
            log: false,
            text: &md_text,
            id: "l-maxd",
        },
        "max_distance",
    );
    y += 50.0;

    // Color Swatches + Picker
    p.text(pos2(left, y), Align2::LEFT_CENTER, crate::i18n::tr("Light Color"), theme::strong(12.5), Tokens::text_strong());
    y += 14.0;
    let presets = [
        kelvin_to_srgb(2400.0),
        kelvin_to_srgb(3200.0),
        kelvin_to_srgb(5600.0),
        kelvin_to_srgb(8500.0),
        [1.0, 0.35, 0.28],
        [0.32, 0.72, 1.0],
        [0.72, 0.42, 1.0],
        [0.35, 0.95, 0.58],
    ];
    for (i, rgb) in presets.iter().enumerate() {
        let rr = Rect::from_center_size(pos2(left + 10.0 + i as f32 * 28.0, y + 6.0), vec2(18.0, 18.0));
        let sr = ui.interact(rr, ui.scope_id().with(("lsw", i)), Sense::click());
        p.rect_filled(rr, radius(4), srgb(*rgb));
        if sr.hovered() {
            p.rect_stroke(rr.expand(2.0), radius(5), Stroke::new(1.5, Tokens::accent()), StrokeKind::Inside);
        }
        if sr.clicked() {
            let _ = ws.run("update_light", json!({ "light": light_id.0, "color": [rgb[0], rgb[1], rgb[2]] }));
        }
    }
    y += 24.0;
    let cur_col = ws.vis_draft.unwrap_or_else(|| srgb(l.color));
    let (picked, used) = color_picker(ui, left, y, w, cur_col, "backdrop");
    if let Some(c) = picked {
        if ws.vis_draft.is_none() {
            ws.live_step = None;
        }
        if ws.vis_draft != Some(c) {
            let rgb = [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0];
            ws.live_run("update_light", json!({ "light": light_id.0, "color": rgb }));
        }
        ws.vis_draft = Some(c);
    }
    if ws.vis_draft.is_some() && !ui.input(|i| i.pointer.any_down()) {
        ws.vis_draft = None;
        ws.live_step = None;
    }
    y = used + 14.0;

    // Action buttons: Aim at Model, Duplicate, Delete
    let bw = (w - 8.0) / 2.0;
    let aim_r = Rect::from_min_size(pos2(left, y), vec2(w, 26.0));
    let aim_resp = ui.interact(aim_r, ui.scope_id().with("l-aim"), Sense::click());
    p.rect_filled(aim_r, radius(6), if aim_resp.hovered() { Tokens::button_hover() } else { Tokens::button() });
    p.text(aim_r.center(), Align2::CENTER_CENTER, crate::i18n::tr("Aim at Model Center"), theme::body(11.5), Tokens::text_strong());
    if aim_resp.clicked() {
        let center = ws.session.doc.bounds().map_or(DVec3::ZERO, |(lo, hi)| (lo + hi) * 0.5);
        let _ = ws.run("update_light", json!({ "light": light_id.0, "target": [center.x, center.y, center.z] }));
    }
    y += 32.0;

    let dup_r = Rect::from_min_size(pos2(left, y), vec2(bw, 26.0));
    let dup_resp = ui.interact(dup_r, ui.scope_id().with("l-dup"), Sense::click());
    p.rect_filled(dup_r, radius(6), if dup_resp.hovered() { Tokens::button_hover() } else { Tokens::button() });
    p.text(dup_r.center(), Align2::CENTER_CENTER, crate::i18n::tr("Duplicate"), theme::body(11.5), Tokens::text_strong());
    if dup_resp.clicked()
        && let Some(out) = ws.run("duplicate_light", json!({ "light": light_id.0 }))
        && let Some(nid) = out["light"].as_u64().map(ItemId)
    {
        ws.session.selection = vec![Pick::Light { light: nid }];
    }

    let del_r = Rect::from_min_size(pos2(left + bw + 8.0, y), vec2(bw, 26.0));
    let del_resp = ui.interact(del_r, ui.scope_id().with("l-del"), Sense::click());
    let del_bg = if theme::is_light() {
        if del_resp.hovered() { Color32::from_rgb(245, 206, 206) } else { Color32::from_rgb(250, 224, 224) }
    } else if del_resp.hovered() {
        Color32::from_rgb(107, 44, 44)
    } else {
        Color32::from_rgb(74, 38, 38)
    };
    let del_fg = if theme::is_light() { Color32::from_rgb(180, 34, 30) } else { Color32::from_rgb(255, 168, 164) };
    p.rect_filled(del_r, radius(6), del_bg);
    p.text(del_r.center(), Align2::CENTER_CENTER, crate::i18n::tr("Delete"), theme::strong(11.5), del_fg);
    if del_resp.clicked() {
        let _ = ws.run("delete_light", json!({ "light": light_id.0 }));
        ws.session.selection.clear();
    }
    y + 38.0
}

/// Interactive 3D move & aim-target gizmo drawn over the viewport for a selected light.
/// Dragging X/Y/Z arrows slides the light along that axis; dragging the center orb moves freely;
/// dragging the amber aim diamond points the light directly onto any surface of your model!
pub(crate) fn paint_and_drag_light_gizmo(ws: &mut Workspace, ui: &mut Ui) {
    let Some(id) = selected_light(ws) else {
        ws.light_drag = None;
        return;
    };
    let Some(light) = ws.session.doc.light(id).cloned() else {
        ws.light_drag = None;
        return;
    };
    let size = ws.size();
    let project = |p: DVec3| -> Option<Pos2> {
        let (s, _) = ws.camera.project(p, size)?;
        Some(ws.view_rect.min + vec2(s.x as f32, s.y as f32))
    };
    let Some(origin_px) = project(light.position) else { return };
    let layer = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Middle, ui.scope_id().with("light-gizmo")));

    // Screen-consistent arrow length (~58 pt on screen).
    let depth = (light.position - ws.camera.eye()).dot(-ws.camera.back()).max(1.0);
    let wpp = if ws.camera.is_ortho() {
        ws.camera.world_per_pixel(size.y)
    } else {
        2.0 * depth * (ws.camera.fov_y * 0.5).tan() / size.y.max(1.0)
    };
    let arm = (58.0 * wpp).max(1.0);

    let axes = [
        (0usize, DVec3::X, Color32::from_rgb(235, 80, 80)),
        (1usize, DVec3::Y, Color32::from_rgb(80, 215, 110)),
        (2usize, DVec3::Z, Color32::from_rgb(80, 145, 250)),
    ];
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let pressed = ui.input(|i| i.pointer.primary_pressed());
    let down = ui.input(|i| i.pointer.primary_down());
    let shift = ui.input(|i| i.modifiers.shift);

    // Draw & hit-test X/Y/Z axis arrows.
    let mut tip_hits: [(usize, Option<Pos2>); 3] = [(0, None), (1, None), (2, None)];
    for (idx, dir, col) in axes {
        if let Some(tip) = project(light.position + dir * arm) {
            tip_hits[idx] = (idx, Some(tip));
            let hot = matches!(ws.light_drag, Some(LightDrag::Axis { axis, .. }) if axis == idx)
                || pointer.is_some_and(|q| q.distance(tip) < 13.0);
            let w = if hot { 3.2 } else { 2.0 };
            layer.line_segment([origin_px, tip], Stroke::new(w, col));
            layer.circle_filled(tip, if hot { 6.5 } else { 4.5 }, col);
            layer.circle_stroke(tip, if hot { 6.5 } else { 4.5 }, Stroke::new(1.0, Color32::WHITE));
        }
    }

    // Center orb (free move in screen plane).
    let center_hot = matches!(ws.light_drag, Some(LightDrag::Free { .. })) || pointer.is_some_and(|q| q.distance(origin_px) < 12.0);
    layer.circle_filled(origin_px, if center_hot { 7.5 } else { 5.5 }, Color32::WHITE);
    layer.circle_stroke(origin_px, if center_hot { 7.5 } else { 5.5 }, Stroke::new(1.8, Tokens::accent()));

    // Aim target handle (for directional lights).
    let target_px = light.kind.directional().then(|| project(light.target)).flatten();
    if let Some(tpx) = target_px {
        let thot = matches!(ws.light_drag, Some(LightDrag::Target { .. })) || pointer.is_some_and(|q| q.distance(tpx) < 14.0);
        let r = if thot { 8.5 } else { 6.5 };
        let pts = vec![tpx + vec2(0.0, -r), tpx + vec2(r, 0.0), tpx + vec2(0.0, r), tpx + vec2(-r, 0.0)];
        layer.add(egui::Shape::convex_polygon(pts, Color32::from_rgb(255, 200, 70), Stroke::new(1.5, Color32::WHITE)));
    }

    // Start drag on primary press over any handle.
    if pressed
        && ws.light_drag.is_none()
        && let Some(q) = pointer
        && ws.view_rect.contains(q)
    {
        if let Some(tpx) = target_px
            && q.distance(tpx) < 14.0
            && let Some(pt) = ray_screen_plane(ws, q, light.target)
        {
            ws.live_step = None;
            ws.light_drag = Some(LightDrag::Target { id, start_target: light.target, start_plane_pt: pt });
            return;
        }
        for (idx, tip_opt) in tip_hits {
            if let Some(tip) = tip_opt
                && q.distance(tip) < 13.0
            {
                let dir = axes[idx].1;
                if let Some(t) = ray_axis_t(ws, q, light.position, dir) {
                    ws.live_step = None;
                    ws.light_drag = Some(LightDrag::Axis { id, axis: idx, start_pos: light.position, start_t: t, move_target: shift });
                    return;
                }
            }
        }
        if q.distance(origin_px) < 12.0
            && let Some(pt) = ray_screen_plane(ws, q, light.position)
        {
            ws.live_step = None;
            ws.light_drag =
                Some(LightDrag::Free { id, start_pos: light.position, start_target: light.target, start_plane_pt: pt, move_target: shift });
            return;
        }
    }

    // Continue active drag.
    if down && let (Some(drag), Some(q)) = (ws.light_drag, pointer) {
        match drag {
            LightDrag::Axis { id, axis, start_pos, start_t, move_target } => {
                let dir = axes[axis].1;
                if let Some(t) = ray_axis_t(ws, q, start_pos, dir) {
                    let delta = dir * (t - start_t);
                    let np = start_pos + delta;
                    if move_target {
                        let nt = light.target + (np - light.position);
                        ws.live_run("update_light", json!({ "light": id.0, "position": [np.x, np.y, np.z], "target": [nt.x, nt.y, nt.z] }));
                    } else {
                        ws.live_run("update_light", json!({ "light": id.0, "position": [np.x, np.y, np.z] }));
                    }
                }
            }
            LightDrag::Free { id, start_pos, start_target, start_plane_pt, move_target } => {
                if let Some(pt) = ray_screen_plane(ws, q, start_pos) {
                    let delta = pt - start_plane_pt;
                    let np = start_pos + delta;
                    if move_target {
                        let nt = start_target + delta;
                        ws.live_run("update_light", json!({ "light": id.0, "position": [np.x, np.y, np.z], "target": [nt.x, nt.y, nt.z] }));
                    } else {
                        ws.live_run("update_light", json!({ "light": id.0, "position": [np.x, np.y, np.z] }));
                    }
                }
            }
            LightDrag::Target { id, start_target, start_plane_pt } => {
                // Snap aim target straight onto any visible body surface under the pointer, else screen plane!
                let nt = if let Some((_, hit)) = ws.pick_at(q) {
                    hit
                } else if let Some(pt) = ray_screen_plane(ws, q, start_target) {
                    start_target + (pt - start_plane_pt)
                } else {
                    start_target
                };
                ws.live_run("update_light", json!({ "light": id.0, "target": [nt.x, nt.y, nt.z] }));
            }
        }
    } else if !down && ws.light_drag.is_some() {
        ws.light_drag = None;
        ws.live_step = None;
    }
}

/// Checks if a viewport click landed near a visible light's center dot (in Modeling mode or selected light).
pub(crate) fn hit_light_at(ws: &Workspace, cursor: Pos2) -> Option<ItemId> {
    if ws.session.doc.lights.is_empty() {
        return None;
    }
    let size = ws.size();
    let mut best: Option<(f32, ItemId)> = None;
    for l in &ws.session.doc.lights {
        if ws.visualized_look() && !ws.session.selection.contains(&Pick::Light { light: l.id }) {
            continue;
        }
        let Some((s, _)) = ws.camera.project(l.position, size) else { continue };
        let px = ws.view_rect.min + vec2(s.x as f32, s.y as f32);
        let d = px.distance(cursor);
        if d < 14.0 && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, l.id));
        }
    }
    best.map(|(_, id)| id)
}

fn ray_screen_plane(ws: &Workspace, cursor: Pos2, anchor: DVec3) -> Option<DVec3> {
    let local = DVec2::new((cursor.x - ws.view_rect.left()) as f64, (cursor.y - ws.view_rect.top()) as f64);
    let (o, d) = ws.camera.ray(local, ws.size());
    let n = ws.camera.back();
    let denom = d.dot(n);
    (denom.abs() > 1e-9).then(|| o + d * ((anchor - o).dot(n) / denom))
}

fn ray_axis_t(ws: &Workspace, cursor: Pos2, origin: DVec3, axis: DVec3) -> Option<f64> {
    let local = DVec2::new((cursor.x - ws.view_rect.left()) as f64, (cursor.y - ws.view_rect.top()) as f64);
    let (o, d) = ws.camera.ray(local, ws.size());
    let w0 = origin - o;
    let b = axis.dot(d);
    let denom = 1.0 - b * b;
    if denom.abs() < 1e-7 {
        return None;
    }
    let c = axis.dot(w0);
    let e = d.dot(w0);
    Some((b * e - c) / denom)
}
