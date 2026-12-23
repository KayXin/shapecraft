//! The right column's popovers (display, snapping, units, view) and Constraint Settings.

use egui::{Pos2, Rect, Ui, pos2, vec2};
use serde_json::json;

use crate::theme::{Tokens, radius};
use crate::workspace::toolbar::UiAction;
use crate::workspace::{RightPop, TourKind, Workspace};

/// The right column's popovers, with what each row does.
pub(super) fn right_popover(ws: &mut Workspace, ui: &mut Ui, pop: RightPop, at: Pos2, opened: f64) {
    use crate::workspace::popover::Row;
    use shapecraft_render::DisplayMode as D;
    let bounds = ui.ctx().content_rect();
    // The arrow's tip ends 5 short of the button.
    let top_right = pos2(at.x - 5.0, at.y + 21.0);
    let (clicked, rect) = match pop {
        RightPop::Display => {
            let d = ws.display;
            let rows = [
                Row::Header("Shaders"),
                Row::Choice { label: "Wireframe", checked: d == D::Wireframe && !ws.visualizing, enabled: true },
                Row::Choice { label: "X-Ray", checked: d == D::XRay && !ws.visualizing, enabled: true },
                Row::Choice { label: "Shaded", checked: d == D::Shaded && !ws.visualizing, enabled: true },
                Row::Choice { label: "Visualized", checked: ws.visualizing || d == D::Visualized, enabled: true },
                Row::Separator,
                Row::Header("Surface Analysis"),
                Row::Choice { label: "Zebra", checked: matches!(d, D::Zebra { .. }) && !ws.visualizing, enabled: true },
                Row::Choice { label: "Curvature Map", checked: matches!(d, D::Curvature { .. }) && !ws.visualizing, enabled: true },
                Row::Separator,
            ];
            // The last section follows the shader, as observed (L14): Zebra's direction and scale, the curvature
            // scale, or the edge and decal switches.
            let scale = std::cell::Cell::new(match d {
                D::Zebra { scale, .. } | D::Curvature { scale } => scale as f64 / 100.0,
                D::XRay => ws.xray_opacity as f64,
                _ => 1.0,
            });
            let mut rows = rows.to_vec();
            // With combs on, their Scale and Density follow the switch (as observed); the rows after move down.
            let comb_scale = std::cell::Cell::new(ws.view_opts.comb_scale);
            let comb_density = std::cell::Cell::new(ws.view_opts.comb_density);
            let combs = ws.view_opts.combs;
            let k = if combs { 2 } else { 0 };
            match d {
                D::Zebra { vertical, .. } if !ws.visualizing => rows.extend([
                    Row::Header("Zebra Analysis"),
                    Row::Select { label: "Direction", options: &["Horizontal", "Vertical"], current: usize::from(vertical) },
                    Row::Scale { label: "Scale", value: &scale, min: 0.2, max: 2.0 },
                ]),
                D::Curvature { .. } if !ws.visualizing => {
                    rows.extend([Row::Header("Curvature Map Analysis"), Row::Scale { label: "Scale", value: &scale, min: 0.2, max: 2.0 }])
                }
                _ => {
                    rows.extend([Row::Header("Curve Analysis"), Row::Switch { label: "Show Curvature Combs", on: combs }]);
                    if combs {
                        rows.extend([
                            Row::Scale { label: "Scale", value: &comb_scale, min: 0.1, max: 3.0 },
                            Row::Scale { label: "Density", value: &comb_density, min: 0.1, max: 3.0 },
                        ]);
                    }
                    rows.extend([
                        Row::Separator,
                        Row::Header("Options"),
                        Row::Switch { label: "Show Edges", on: ws.view_opts.edges },
                        Row::Switch { label: "Show Hidden Edges", on: ws.view_opts.hidden_edges },
                        Row::Switch { label: "Show Decals", on: ws.view_opts.decals },
                    ]);
                    // X-Ray: how see-through the bodies are.
                    if d == D::XRay && !ws.visualizing {
                        rows.extend([
                            Row::Separator,
                            Row::Header("X-Ray"),
                            Row::Scale { label: "Opacity", value: &scale, min: 0.05, max: 0.9 },
                        ]);
                    }
                }
            }
            let (c, r) = crate::workspace::popover::show(ui, "pop-display", top_right, bounds, &rows);
            let pct = (scale.get() * 100.0).round().clamp(10.0, 500.0) as u16;
            let analysis = matches!(d, D::Zebra { .. } | D::Curvature { .. }) && !ws.visualizing;
            match (c, analysis) {
                (Some((1, _)), _) => (ws.display, ws.visualizing) = (D::Wireframe, false),
                (Some((2, _)), _) => (ws.display, ws.visualizing) = (D::XRay, false),
                (Some((3, _)), _) => (ws.display, ws.visualizing) = (D::Shaded, false),
                (Some((4, _)), _) if !ws.visualizing => {
                    if d != D::Visualized {
                        ws.toggle_visualized();
                    }
                }
                (Some((7, _)), _) => (ws.display, ws.visualizing) = (D::Zebra { vertical: false, scale: 100 }, false),
                (Some((8, _)), _) => (ws.display, ws.visualizing) = (D::Curvature { scale: 100 }, false),
                (Some((11, k)), true) if matches!(d, D::Zebra { .. }) => {
                    if let D::Zebra { scale, .. } = d {
                        ws.display = D::Zebra { vertical: k == 1, scale };
                    }
                }
                (Some((_, _)), true) => {
                    ws.display = match d {
                        D::Zebra { vertical, .. } => D::Zebra { vertical, scale: pct },
                        _ => D::Curvature { scale: pct },
                    };
                }
                (Some((i, _)), false) if i == 19 + k && d == D::XRay => ws.xray_opacity = scale.get().clamp(0.05, 0.9) as f32,
                (Some((11, _)), false) => ws.view_opts.combs = !ws.view_opts.combs,
                (Some((12, _)), false) if combs => ws.view_opts.comb_scale = comb_scale.get().clamp(0.1, 3.0),
                (Some((13, _)), false) if combs => ws.view_opts.comb_density = comb_density.get().clamp(0.1, 3.0),
                (Some((i, _)), false) if i == 14 + k => ws.view_opts.edges = !ws.view_opts.edges,
                (Some((i, _)), false) if i == 15 + k => ws.view_opts.hidden_edges = !ws.view_opts.hidden_edges,
                (Some((i, _)), false) if i == 16 + k => ws.view_opts.decals = !ws.view_opts.decals,
                _ => {}
            }
            (c, r)
        }
        RightPop::Snap => {
            let o = ws.snap_opts;
            use crate::workspace::popover::SnapIcon as I;
            // Bold titles, a picture before each switch, a rule under every row.
            let rows = [
                Row::Group("Snap to"),
                Row::IconSwitch { label: "Grid", on: o.grid, icon: I::Grid },
                Row::IconSwitch { label: "Sketch Guide Lines", on: o.guide_lines, icon: I::GuideLines },
                Row::IconSwitch { label: "Sketch Guide Points", on: o.guide_points, icon: I::GuidePoints },
                Row::IconSwitch { label: "3D Guide Points", on: o.points_3d, icon: I::Points3d },
                Row::IconSwitch { label: "Distant Edges", on: o.distant_edges, icon: I::DistantEdges },
                Row::Paragraph("", 0),
                Row::Group("Show"),
                Row::IconSwitch { label: "Guide Points", on: o.show_guide_points, icon: I::ShowGuidePoints },
                Row::IconSwitch { label: "Snapping Hints", on: o.hints, icon: I::Hints },
                Row::Paragraph("", 1),
            ];
            let (c, r) = crate::workspace::popover::show(ui, "pop-snap", top_right, bounds, &rows);
            let s = &mut ws.snap_opts;
            match c.map(|c| c.0) {
                Some(1) => s.grid = !s.grid,
                Some(2) => s.guide_lines = !s.guide_lines,
                Some(3) => s.guide_points = !s.guide_points,
                Some(4) => s.points_3d = !s.points_3d,
                Some(5) => s.distant_edges = !s.distant_edges,
                Some(8) => s.show_guide_points = !s.show_guide_points,
                Some(9) => s.hints = !s.hints,
                _ => {}
            }
            (c, r)
        }
        RightPop::Units => {
            use shapecraft_doc::Units as U;
            let u = ws.session.doc.units;
            let step = shapecraft_render::grid_step_in(ws.camera.world_per_pixel(ws.viewport_rect.height() as f64), u.scale());
            let lock = format!("Lock Grid Size ({})", shapecraft_doc::format_length(ws.grid_locked.unwrap_or(step), u));
            let rows = [
                Row::Header("Units"),
                Row::Choice { label: "Millimeter", checked: u == U::Millimeter, enabled: true },
                Row::Choice { label: "Centimeter", checked: u == U::Centimeter, enabled: true },
                Row::Choice { label: "Meter", checked: u == U::Meter, enabled: true },
                Row::Choice { label: "Inch", checked: u == U::Inch, enabled: true },
                Row::Choice { label: "Foot", checked: u == U::Foot, enabled: true },
                Row::Separator,
                Row::Header("Grid"),
                Row::Switch { label: &lock, on: ws.grid_locked.is_some() },
                Row::Tip("Tip: the grid size follows the zoom level"),
            ];
            // Foot & Inch Format only for inches or feet, before Degree Format; inches read
            // Fractional / Decimal, feet Architectural / Decimal.
            let mut rows = rows.to_vec();
            let feet_inches = matches!(u, U::Inch | U::Foot);
            let fraction = if u == U::Inch { "Fractional (e.g. 16 1/2)" } else { "Architectural (e.g. 1' - 4 1/2\")" };
            let decimal = if u == U::Inch { "Decimal (e.g. 16.5\")" } else { "Decimal (e.g. 1.375')" };
            if feet_inches {
                rows.extend([
                    Row::Separator,
                    Row::Header("Foot & Inch Format"),
                    Row::Choice { label: fraction, checked: ws.feet_architectural, enabled: true },
                    Row::Choice { label: decimal, checked: !ws.feet_architectural, enabled: true },
                ]);
            }
            let degrees = rows.len() + 2;
            rows.extend([
                Row::Separator,
                Row::Header("Degree Format"),
                Row::Choice { label: "Decimal (e.g. 27.25°)", checked: !ws.degrees_fractional, enabled: true },
                Row::Choice { label: "Fractional (e.g. 27°15')", checked: ws.degrees_fractional, enabled: true },
            ]);
            let (c, r) = crate::workspace::popover::show(ui, "pop-units", top_right, bounds, &rows);
            let unit = |i: usize| ["Millimeter", "Centimeter", "Meter", "Inch", "Foot"].get(i.wrapping_sub(1)).copied();
            match c.map(|c| c.0) {
                Some(i @ 1..=5) => {
                    if let Some(name) = unit(i) {
                        let _ = ws.run("set_units", json!({ "units": name }));
                    }
                }
                Some(8) => ws.grid_locked = if ws.grid_locked.is_some() { None } else { Some(step) },
                Some(12) if feet_inches => ws.feet_architectural = true,
                Some(13) if feet_inches => ws.feet_architectural = false,
                Some(i) if i == degrees => ws.degrees_fractional = false,
                Some(i) if i == degrees + 1 => ws.degrees_fractional = true,
                _ => {}
            }
            (c, r)
        }
        RightPop::View if ws.view_tab == 1 => {
            let fov = std::cell::Cell::new(ws.settings.field_of_view);
            let rows = [
                Row::Segments(&["Views", "Appearance"], 1),
                Row::Switch { label: "Animate Camera", on: ws.settings.animate_camera },
                Row::Slider { left: "Orthographic", right: "Perspective", value: &fov, min: 0.0, max: 90.0 },
                Row::Tip("Tip: 0° gives an orthographic view"),
                Row::Separator,
                Row::Switch { label: "Show Grid", on: ws.settings.show_grid },
                Row::Switch { label: "Show World Axes", on: ws.settings.show_axes },
                // The pinned measurements' switch, under its own rule.
                Row::Separator,
                Row::Switch { label: "Show Pinned Measurements", on: ws.settings.show_pinned },
            ];
            let (c, r) = crate::workspace::popover::show(ui, "pop-view", top_right, bounds, &rows);
            match c {
                Some((0, 0)) => ws.view_tab = 0,
                Some((1, _)) => ws.settings.animate_camera = !ws.settings.animate_camera,
                Some((2, _)) => {
                    ws.settings.field_of_view = fov.get();
                    let s = ws.settings.clone();
                    s.apply_view(&mut ws.camera);
                }
                Some((5, _)) => ws.settings.show_grid = !ws.settings.show_grid,
                Some((6, _)) => ws.settings.show_axes = !ws.settings.show_axes,
                Some((8, _)) => ws.settings.show_pinned = !ws.settings.show_pinned,
                _ => {}
            }
            (c, r)
        }
        RightPop::View => {
            use shapecraft_render::StandardView as V;
            let cur = ws.current_view();
            let view = |label, v: V| Row::Choice { label, checked: cur == Some(v), enabled: true };
            const SLOTS: [&str; 8] = ["View 1", "View 2", "View 3", "View 4", "View 5", "View 6", "View 7", "View 8"];
            let saved = ws.session.doc.saved_views.clone();
            // The saved views, then one empty slot to save the next into (while there's room).
            let mut slots: Vec<usize> = (0..8).filter(|k| saved[*k].is_some()).collect();
            if let Some(free) = (0..8).find(|k| saved[*k].is_none()) {
                slots.push(free);
            }
            let here = ws.saved_view_here();
            let mut rows = vec![
                Row::Segments(&["Views", "Appearance"], 0),
                Row::Button("Default View"),
                Row::Tip(if crate::tablet::touch_ui() {
                    "Tip: double-tap the view cube to reset quickly"
                } else {
                    "Tip: double-click the view cube to reset quickly"
                }),
                Row::Separator,
                view("Front", V::Front),
                view("Back", V::Back),
                view("Top", V::Top),
                view("Bottom", V::Bottom),
                view("Right", V::Right),
                view("Left", V::Left),
                Row::Choice { label: "Nearest Ortho View", checked: false, enabled: true },
                Row::Separator,
                Row::Header("Saved Views"),
            ];
            const FIRST_SLOT: usize = 13;
            for &k in &slots {
                rows.push(Row::Saved {
                    label: saved[k].as_ref().map(|v| v.name.as_str()).filter(|n| !n.is_empty()).unwrap_or(SLOTS[k]),
                    saved: saved[k].is_some(),
                    current: here == Some(k + 1),
                });
            }
            let tours = FIRST_SLOT + slots.len() + 1;
            let grid = tours + 4;
            let in_grid = |i: usize| (grid..grid + 3).contains(&i);
            rows.extend([
                Row::Tip("Saves the camera view with the project"),
                Row::Choice {
                    label: "Play Saved Views",
                    checked: ws.touring() == Some(TourKind::SavedViews),
                    enabled: ws.can_tour_views(),
                },
                Row::Choice { label: "Turntable", checked: ws.touring() == Some(TourKind::Turntable), enabled: true },
                Row::Separator,
                Row::Header("Grid Position"),
                Row::Choice { label: "XY Plane", checked: ws.grid_plane == 0, enabled: true },
                Row::Choice { label: "YZ Plane", checked: ws.grid_plane == 1, enabled: true },
                Row::Choice { label: "ZX Plane", checked: ws.grid_plane == 2, enabled: true },
            ]);
            let (c, r) = crate::workspace::popover::show(ui, "pop-view", top_right, bounds, &rows);
            // The row under the pointer, for a name field laid over it.
            let row_at = |ui: &Ui| {
                let y = ui.input(|inp| inp.pointer.interact_pos()).map_or(r.center().y, |q| q.y);
                Rect::from_min_size(pos2(r.left() + 8.0, y - 12.0), vec2(r.width() - 16.0, 24.0))
            };
            let slot_of = |i: usize| i.checked_sub(FIRST_SLOT).and_then(|j| slots.get(j)).map(|k| k + 1);
            match c {
                Some((0, 1)) => ws.view_tab = 1,
                Some((1, _)) => ws.standard_view(V::Default),
                Some((4, _)) => ws.standard_view(V::Front),
                Some((5, _)) => ws.standard_view(V::Back),
                Some((6, _)) => ws.standard_view(V::Top),
                Some((7, _)) => ws.standard_view(V::Bottom),
                Some((8, _)) => ws.standard_view(V::Right),
                Some((9, _)) => ws.standard_view(V::Left),
                Some((10, _)) => ws.nearest_ortho_view(),
                // Save goes straight on to naming it, the default name picked to type over.
                Some((i, 1)) if let Some(slot) = slot_of(i) => {
                    ws.save_view(slot);
                    ws.view_rename = Some((slot, format!("{} {slot}", crate::i18n::tr("View")), true, row_at(ui)));
                    ws.view_menu = None;
                }
                Some((i, 2)) if let Some(slot) = slot_of(i) => {
                    let at = ui.input(|inp| inp.pointer.interact_pos()).unwrap_or(top_right);
                    ws.view_menu = Some((slot, at, row_at(ui)));
                    ws.view_rename = None;
                }
                Some((i, _)) if let Some(slot) = slot_of(i) => ws.go_to_saved_view(slot),
                Some((i, _)) if i == tours => ws.toggle_tour(TourKind::SavedViews),
                Some((i, _)) if i == tours + 1 => ws.toggle_tour(TourKind::Turntable),
                Some((i, _)) if in_grid(i) => ws.ui_action(UiAction::GridPosition((i - grid) as u8)),
                _ => {}
            }
            // A Grid Position keeps the popover open, as observed: no click to close it on.
            (c.filter(|(i, _)| !in_grid(*i)), r)
        }
    };
    let extra = match pop {
        RightPop::View => saved_view_menus(ws, ui),
        _ => None,
    };
    // Shader choices close the popover; the surface analyses (they bring their own options, as observed), switches,
    // tabs and sliders keep it open. A saved view's right-click (its menu) and a rename keep it open too.
    let choice_closes = match pop {
        RightPop::Display => clicked.is_some_and(|c| (1..=4).contains(&c.0)),
        // Saving a view (it goes on to naming it) and a saved view's right-click keep it open.
        RightPop::View => ws.view_tab == 0 && clicked.is_some_and(|c| c.0 != 0 && c.1 == 0),
        _ => false,
    };
    let outside = ws.now - opened > 0.15
        && ui.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer.interact_pos().is_some_and(|q| {
                    !rect.contains(q)
                        && !extra.is_some_and(|e| e.contains(q))
                        && !Rect::from_min_size(at, vec2(Tokens::tool_button(), Tokens::tool_pitch())).contains(q)
                })
        });
    if choice_closes || outside {
        ws.right_pop = None;
    }
    if ws.right_pop.is_none() {
        ws.view_menu = None;
        ws.view_rename = None;
    }
}

/// A saved view's right-click menu (Rename / Update / Delete) and the name field laid over its row. Returns the area
/// they cover, so a click there doesn't close the View popover.
fn saved_view_menus(ws: &mut Workspace, ui: &mut Ui) -> Option<Rect> {
    if let Some((slot, at, row)) = ws.view_menu {
        let rows = [("Rename", None, false), ("Update", None, false), ("Delete", None, false)];
        let (chosen, rect) = crate::workspace::popover::pull_down(ui, "saved-view-menu", at, 120.0, &rows);
        // The row stays outlined while its menu is up.
        ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("saved-view-outline"))).rect_stroke(
            row,
            radius(5),
            egui::Stroke::new(1.5, Tokens::accent()),
            egui::StrokeKind::Inside,
        );
        let outside = ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q)));
        match chosen {
            Some(0) => {
                let name = ws.session.doc.saved_views.get(slot - 1).and_then(|v| v.as_ref()).map(|v| v.name.clone()).unwrap_or_default();
                let name = if name.is_empty() { format!("{} {slot}", crate::i18n::tr("View")) } else { name };
                ws.view_rename = Some((slot, name, true, row));
            }
            Some(1) => ws.save_view(slot),
            Some(_) => ws.delete_view(slot),
            None => {}
        }
        if chosen.is_some() || outside {
            ws.view_menu = None;
        }
        return Some(rect);
    }
    let (slot, row) = ws.view_rename.as_ref().map(|(s, _, _, row)| (*s, *row))?;
    let mut done = None;
    let shown =
        egui::Area::new(ui.scope_id().with("saved-view-rename")).fixed_pos(row.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            let Some((_, text, focus, _)) = ws.view_rename.as_mut() else { return };
            let id = ui.scope_id().with("saved-view-rename-field");
            let resp = ui.add_sized(row.size(), egui::TextEdit::singleline(text).id(id).font(crate::theme::body(13.5)));
            ui.painter().rect_stroke(row.expand(1.0), radius(5), egui::Stroke::new(1.5, Tokens::accent()), egui::StrokeKind::Outside);
            if *focus {
                resp.request_focus();
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(text.chars().count()),
                    )));
                    state.store(ui.ctx(), id);
                }
                *focus = false;
            }
            let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
            if esc {
                done = Some((None, false));
            } else if enter {
                done = Some((Some(text.clone()), true));
            } else if resp.lost_focus() {
                done = Some((Some(text.clone()), false));
            }
        });
    match done {
        Some((Some(name), close)) => {
            // Typing the slot's own default name back clears the custom one.
            let default = format!("{} {slot}", crate::i18n::tr("View"));
            ws.rename_view(slot, if name.trim() == default { "" } else { name.trim() });
            ws.view_rename = None;
            // Return names it and closes the popover, as Save-then-name does.
            if close {
                ws.right_pop = None;
            }
        }
        Some((None, _)) => ws.view_rename = None,
        None => {}
    }
    Some(shown.response.rect)
}

/// The line under the visibility switches, by Always Show Dimensions.
fn dimensions_caption(always: bool) -> &'static str {
    if always {
        "Both logical constraints and locked dimensions are always shown."
    } else {
        "Locked dimensions are shown based on your current selection."
    }
}

/// Constraint Settings, as observed (L19): auto-constraining, what shows, and which element stays put.
pub(super) fn constraint_settings(ws: &mut Workspace, ui: &mut Ui, at: Pos2, opened: f64) {
    use crate::workspace::popover::Row;
    let st = &ws.settings;
    let rows = [
        Row::Switch { label: "Auto-constraining", on: st.auto_constrain },
        Row::Separator,
        Row::Header("Constraint & Locked Dimension Visibility"),
        Row::Switch { label: "Always Show Constraints", on: st.always_show_constraints },
        Row::Switch { label: "Always Show Dimensions", on: st.always_show_dimensions },
        Row::Paragraph(dimensions_caption(st.always_show_dimensions), 2),
        Row::Separator,
        Row::Header("Anchored Sketch Entity"),
        Row::Choice { label: "First Selected", checked: !st.anchor_last, enabled: true },
        Row::Choice { label: "Last Selected", checked: st.anchor_last, enabled: true },
        Row::Paragraph("Constraining several elements moves the others to meet this one (constraints already there win).", 2),
    ];
    let bounds = ui.ctx().content_rect();
    let (clicked, rect) = crate::workspace::popover::show(ui, "constraint-settings", pos2(at.x - 10.0, at.y + 21.0), bounds, &rows);
    let st = &mut ws.settings;
    match clicked.map(|c| c.0) {
        Some(0) => st.auto_constrain = !st.auto_constrain,
        Some(3) => st.always_show_constraints = !st.always_show_constraints,
        Some(4) => st.always_show_dimensions = !st.always_show_dimensions,
        Some(8) => st.anchor_last = false,
        Some(9) => st.anchor_last = true,
        _ => {}
    }
    let button = Rect::from_min_size(at, vec2(Tokens::tool_button(), Tokens::tool_pitch() + 2.0));
    if ws.now - opened > 0.15
        && ui.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q) && !button.contains(q)))
    {
        ws.constraint_pop = None;
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use egui::{Event, Shape};

    fn frame(ctx: &egui::Context, ws: &mut Workspace, time: f64, events: Vec<Event>) -> Vec<egui::epaint::ClippedShape> {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0)));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect, time: Some(time), events, ..Default::default() }, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
        out.shapes
    }

    /// Where this text is drawn.
    fn find(shape: &Shape, text: &str) -> Option<Pos2> {
        match shape {
            Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center()),
            Shape::Vec(v) => v.iter().find_map(|s| find(s, text)),
            _ => None,
        }
    }

    #[test]
    fn dimensions_caption_follows_the_switch() {
        assert_eq!(dimensions_caption(true), "Both logical constraints and locked dimensions are always shown.");
        assert_eq!(dimensions_caption(false), "Locked dimensions are shown based on your current selection.");
    }

    /// Clicking Always Show Dimensions changes the setting, and the change is what the saved preferences hold.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn always_show_dimensions_switch_is_saved() {
        use crate::settings::Settings;
        let kernel = std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let mut ws = Workspace::new(shapecraft_engine::Session::new(kernel, "View"), Settings::default());
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.constraint_pop = Some((pos2(1300.0, 100.0), 0.0));
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("shapecraft-always-show-dimensions-{}", std::process::id()));
        let path = dir.join("settings.json");
        let mut time = 0.0;
        for want in [false, true] {
            let mut shapes = Vec::new();
            for _ in 0..60 {
                time += 1.0 / 60.0;
                shapes = frame(&ctx, &mut ws, time, Vec::new());
            }
            let at = shapes.iter().find_map(|s| find(&s.shape, "Always Show Dimensions")).expect("the Always Show Dimensions row");
            let button =
                |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
            for events in [vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)], Vec::new()] {
                time += 1.0 / 60.0;
                frame(&ctx, &mut ws, time, events);
            }
            assert_eq!(ws.settings.always_show_dimensions, want);
            ws.settings.save(&path).unwrap();
            assert_eq!(Settings::load(&path).always_show_dimensions, want);
            let kernel = std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new());
            let next = Workspace::new(shapecraft_engine::Session::new(kernel, "Next"), Settings::load(&path));
            assert_eq!(next.settings.always_show_dimensions, want);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A Grid Position picked with the grid off only shows it briefly: Show Grid stays off and the popover open, as observed.
    #[test]
    fn picking_a_grid_position_keeps_the_popover_and_the_switch() {
        let kernel = std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let mut ws = Workspace::new(shapecraft_engine::Session::new(kernel, "View"), crate::settings::Settings::default());
        ws.view_tab = 0;
        ws.right_pop = Some((RightPop::View, pos2(1300.0, 100.0), 0.0));
        let ctx = egui::Context::default();
        let mut shapes = Vec::new();
        for k in 0..60 {
            shapes = frame(&ctx, &mut ws, f64::from(k) / 60.0, Vec::new());
        }
        let at = shapes.iter().find_map(|s| find(&s.shape, "ZX Plane")).expect("the ZX Plane row");
        let button =
            |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        for (k, events) in [vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)], Vec::new()].into_iter().enumerate() {
            frame(&ctx, &mut ws, 1.0 + k as f64 / 60.0, events);
        }
        assert_eq!(ws.grid_plane, 2);
        assert!(ws.grid_flashing());
        assert!(!ws.settings.show_grid);
        assert!(ws.right_pop.is_some());
    }
}
