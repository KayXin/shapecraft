//! What floats over the viewport each frame: hint banner, tool options, flyouts, the Items row menu,
//! toasts, and the Replace Face card.

use crate::workspace::tools::PointShape;
use egui::{Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::json;
use shapecraft_engine::SelectionKind;

use super::command_search::command_search;
use super::context_menu::{context_menu, distance_menu, select_through, variant_menu};
use super::left_toolbar::{is_active, tool_options};
use super::right_popover::right_popover;
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens, radius};
use crate::workspace::Workspace;
use crate::workspace::toolbar::{self, Action, ToolDef};
use crate::workspace::tools::Tool;

/// A quick measurement's chip under the view: where it is, its label for the view, and the two ends of a distance.
type QuickTarget = (Rect, crate::workspace::measure::Measured, Option<(glam::DVec3, glam::DVec3)>);

/// A tool's banner words. Center and Diagonal rectangles are the same tool, so the picked type tells them apart.
pub(in crate::workspace) fn sketch_hint(ws: &Workspace, tool: &Tool) -> Option<(&'static str, &'static str)> {
    match tool {
        Tool::Idle if ws.held_note == Some(ws.session.revision) && ws.session.active_sketch.is_some() => {
            Some(("Held by its dimensions", "Its dimensions or a lock keep it in place. Change or delete a dimension to resize it"))
        }
        Tool::Rectangle { .. } if ws.variant("Rectangle") == 0 => {
            Some(("Rectangle (R)", "Click the center, then a corner. Type to set the size"))
        }
        t => t.hint(),
    }
}

pub(in crate::workspace) fn popups(ws: &mut Workspace, ui: &mut Ui) {
    let vp = ws.viewport_rect;
    let p = ui.painter().clone();

    // Hint banner: the running tool, or the one the selection suggests.
    let predicted = match (&ws.tool, ws.session.selection_kind()) {
        _ if ws.creating_drawing => Some(("Create Drawing", "Select the bodies to include in the drawing, then Next")),
        _ if ws.section_pick.is_some() => Some(("Pick a plane or a flat face to cut along", "")),
        // Editing a section: plain words over the view, no banner (as observed).
        (Tool::Idle, _) if ws.section.is_some_and(|s| s.editing) => {
            p.text(
                pos2(vp.center().x, ws.banner_y() + 10.0),
                Align2::CENTER_CENTER,
                crate::i18n::tr_s("Section View ON"),
                theme::body(12.5),
                Tokens::text_strong(),
            );
            None
        }
        (Tool::Idle, _) if ws.measuring => Some(match ws.variant("Measure mode") {
            1 => ("Point-to-Point Distance", "Pick two points to measure the distance between them"),
            2 => ("3-Point Angle", "Pick an end, the corner, then the other end"),
            _ => ("Object Measurements", "Select something to see what it measures"),
        }),
        (Tool::Idle, SelectionKind::Regions | SelectionKind::Faces) => {
            Some(("Extrude - One-Sided (E)", "Press E or pick Extrude to pull it into a solid"))
        }
        (Tool::Idle, SelectionKind::Edges) if ws.session.active_sketch.is_none() => {
            Some(("Chamfer/Fillet (F)", "Press F to round the selected edges"))
        }
        // Waiting for a plane, the banner already explains the tool that will start on it; after the
        // Sketch button no tool waits and there is no banner (s23 L-flyout).
        (Tool::PickPlane { .. }, _) => ws.pending_tool.and_then(|k| sketch_hint(ws, &ws.sketch_tool(k))),
        (t, _) => sketch_hint(ws, t),
    };
    // A tutorial's instruction pill takes the banner's place.
    let predicted = if ws.tutorial.is_some() { None } else { predicted };
    // A touch screen with no keyboard: the pencil's words, and no keys to press (as on iPad).
    let touch_words: Option<(String, String)> = (!crate::tablet::shows_shortcuts())
        .then(|| predicted.map(|(t, b)| (t.to_string(), translated_touch_hint(&ws.tool, ws.pending_tool, b))))
        .flatten();
    let predicted: Option<(&str, &str)> = match &touch_words {
        Some((t, b)) => Some((t.as_str(), b.as_str())),
        None => predicted,
    };
    // The running tool's options (behind its ≡).
    if ws.options_menu.is_some() && matches!(ws.tool, Tool::Onto(_)) {
        replace_face_card(ws, ui);
    } else if ws.card_tool() {
        // Extrude's, Fillet's and Split Body's ≡ open their cards (step_card.rs).
    } else if let Some(at) = ws.options_menu {
        let opts = tool_options(ws);
        if opts.is_empty() {
            ws.options_menu = None;
        } else {
            let labels: Vec<String> = opts
                .iter()
                .map(|(d, on)| match d.sub {
                    Some(sub) if d.label == "Pattern Type" || d.label.contains("Type") => format!("{} — {sub}", d.label),
                    _ => format!("{}{}", d.label, if *on { " (On)" } else { "" }),
                })
                .collect();
            let rows: Vec<(&str, Option<Icon>, bool)> = labels.iter().zip(&opts).map(|(l, (_, on))| (l.as_str(), None, *on)).collect();
            let (hit, rect) = crate::workspace::popover::pull_down(ui, "tool-options", at, 190.0, &rows);
            let outside = ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p)))
                && ws.now - ws.popup_opened_at > 0.2;
            if let Some(i) = hit
                && let Some((d, _)) = opts.get(i)
            {
                ws.options_menu = None;
                ws.act(d.action, d.label);
            } else if outside {
                ws.options_menu = None;
            }
        }
    }
    let mut banner_bottom = vp.top();
    ws.numpad(ui);
    ws.paint_area_banner(ui);
    // Under the Area Selection banner, not over it.
    if ws.area.is_some() && !crate::tablet::touch_ui() {
        banner_bottom = vp.top() + 8.0 + 102.0;
    }
    // A cycled option's bubble takes the banner's place for a moment.
    let bubble = crate::workspace::badges::cycle_bubble(ws, ui);
    let held = ws.pen_input && ws.pen_held.is_some() && ws.area_open();
    let predicted = if ws.area.is_some() || held || bubble { None } else { predicted };
    // Loft, Sweep and Fill with picks that make nothing: why, in the banner's place (as a refusal is), while the
    // card is shut (the card has its own red bar).
    let failed: Option<String> = (matches!(ws.tool, Tool::Loft(_) | Tool::Sweep(_) | Tool::Fill(_)) && ws.options_menu.is_none())
        .then(|| ws.preview.as_ref().and_then(|p| p.error.clone()))
        .flatten()
        .map(|e| sentence(&e));
    let notice: Option<String> = ws.notice.as_ref().map(|(t, _)| t.clone()).or(failed);
    ws.seen_banner = match (&notice, predicted) {
        (Some(text), _) => text.clone(),
        (None, Some((title, body))) => if body.is_empty() { title } else { body }.to_string(),
        (None, None) => String::new(),
    };
    if let Some(text) = &notice {
        // A refusal takes the banner's place: a dark chip, the message centred on up to two lines.
        let mut job = egui::text::LayoutJob::simple(crate::i18n::tr_s(text), theme::body(13.0), Tokens::text_strong(), 280.0);
        job.halign = egui::Align::Center;
        let g = p.layout_job(job);
        // A one-word notice ("Visualized") is a small pill; a refusal a wider chip.
        let short = !text.contains(' ') && text.len() <= 20;
        let size = if short { vec2(g.size().x + 20.0, g.size().y + 8.0) } else { vec2(g.size().x.max(200.0) + 28.0, g.size().y + 12.0) };
        let r = Rect::from_center_size(pos2(vp.center().x, ws.banner_y() - 8.0 + if short { 18.0 } else { 28.0 }), size);
        banner_bottom = r.bottom();
        p.rect_filled(r, radius(8), theme::c(0x171616));
        p.galley(pos2(r.center().x, r.top() + if short { 4.0 } else { 6.0 }), g, Tokens::text_strong());
    } else if let Some((title, body)) = predicted {
        let title_g = p.layout_no_wrap(crate::i18n::tr_s(title), theme::strong(12.0), Tokens::text_strong());
        let body_g = p.layout_no_wrap(crate::i18n::tr_s(body), theme::body(11.0), Tokens::text_dim());
        // 26.200: no title, the hint as a paragraph in white beside the picture, wrapped at about 250 px (s11-024).
        let para = p.layout(crate::i18n::tr_s(body), theme::body(13.5), Tokens::text_strong(), 268.0);
        // Measured (L05): 62 px tall, no border, the picture 56×42 at (12, 10), text from x 77, 30 px for the
        // chevron after it.
        // Measure's banner has no picture (as observed, L24): 46 px, text 12 px in.
        let plain = ws.measuring && matches!(ws.tool, Tool::Idle)
            || matches!(ws.tool, Tool::Text { at: Some(_), .. })
            || ws.section_pick.is_some()
            || ws.section.is_some_and(|s| s.editing) && matches!(ws.tool, Tool::Idle);
        let w = if plain { title_g.size().x.max(body_g.size().x) + 44.0 } else { para.size().x + 112.0 };
        let collapsed = ws.hint_collapsed;
        let h = if collapsed || plain && body.is_empty() {
            30.0
        } else if plain {
            46.0
        } else {
            (para.size().y + 20.0).max(64.0)
        };
        let r = Rect::from_min_size(pos2(vp.center().x - w / 2.0, ws.banner_y()), vec2(w, h));
        banner_bottom = r.bottom();
        ui.interact(r, ui.scope_id().with("hint-under"), Sense::click_and_drag());
        p.rect_filled(r, radius(8), Tokens::banner());
        if plain && !collapsed && body.is_empty() {
            p.text(
                pos2(r.left() + 12.0, r.center().y),
                Align2::LEFT_CENTER,
                crate::i18n::tr_s(title),
                theme::body(13.0),
                Tokens::text_strong(),
            );
        } else if plain && !collapsed {
            p.text(
                pos2(r.left() + 12.0, r.top() + 15.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr_s(title),
                theme::strong(12.0),
                Tokens::text_strong(),
            );
            p.text(
                pos2(r.left() + 12.0, r.top() + 31.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr_s(body),
                theme::body(11.0),
                Tokens::text_dim(),
            );
        } else if !collapsed {
            // The picture: a dark 56×41 tile, 11 px in, centred (s11-024).
            let thumb = Rect::from_min_size(pos2(r.left() + 11.0, r.center().y - 20.5), vec2(56.0, 41.0));
            p.rect_filled(thumb, radius(6), theme::c(0x1a1a1a));
            let icon = match &ws.tool {
                Tool::Rectangle { .. } | Tool::Rect3 { .. } => {
                    toolbar::variant_icon("Rectangle", ws.variant("Rectangle")).unwrap_or(Icon::Rectangle)
                }
                Tool::Circle { .. } => Icon::Circle,
                Tool::ByPoints { shape: PointShape::Circle2, .. } => Icon::Circle2,
                Tool::ByPoints { shape: PointShape::Circle3, .. } => Icon::Circle3,
                Tool::ByPoints { shape: PointShape::EllipseBox, .. } => Icon::EllipseBox,
                Tool::Polygon { .. } => toolbar::variant_icon("Polygon", ws.variant("Polygon")).unwrap_or(Icon::Polygon),
                Tool::Slot { middle: true, .. } => Icon::SlotCenter,
                Tool::Slot { .. } => Icon::Slot,
                Tool::Extend { .. } => Icon::Extend,
                Tool::Arc { .. } => Icon::Arc,
                Tool::Ellipse { .. } => Icon::Ellipse,
                Tool::Spline { control: true, .. } => Icon::SplineControl,
                Tool::Spline { .. } => Icon::Spline,
                Tool::Line { .. } => Icon::Line,
                Tool::PickPlane { .. } => match ws.pending_tool {
                    Some(crate::workspace::toolbar::ToolKind::Rectangle) => Icon::Rectangle,
                    Some(crate::workspace::toolbar::ToolKind::Circle) => Icon::Circle,
                    Some(crate::workspace::toolbar::ToolKind::Polygon) => Icon::Polygon,
                    Some(crate::workspace::toolbar::ToolKind::Slot) => Icon::Slot,
                    Some(crate::workspace::toolbar::ToolKind::Arc) => Icon::Arc,
                    Some(crate::workspace::toolbar::ToolKind::Ellipse) => Icon::Ellipse,
                    Some(crate::workspace::toolbar::ToolKind::Spline) => Icon::Spline,
                    _ => Icon::Line,
                },
                Tool::Fillet(_) | Tool::SketchFillet { .. } => Icon::Fillet,
                Tool::Move(t) if t.align.is_some() => Icon::Align,
                Tool::Move(t) if t.items.is_empty() => Icon::SketchMove,
                Tool::Move(_) => Icon::MoveRotate,
                Tool::Mirror(t) if t.split => Icon::SplitBody,
                Tool::Mirror(_) | Tool::BodyMirror(_) => Icon::Mirror,
                Tool::OffsetFace(_) => Icon::OffsetFace,
                Tool::Scale(_) => Icon::Scale,
                Tool::Pattern(_) | Tool::CircularPattern(_) => Icon::Pattern,
                Tool::Loft(_) => Icon::Loft,
                Tool::Sweep(_) => Icon::Sweep,
                Tool::Fill(_) => Icon::Fill,
                Tool::Trim { .. } => Icon::Trim,
                Tool::Project => Icon::Project,
                Tool::Text { .. } => Icon::Text,
                Tool::OffsetEdge(_) => Icon::OffsetEdge,
                Tool::RotateAxis(_) => Icon::RotateAxis,
                Tool::OffsetPlane(_) | Tool::Plane3 { .. } | Tool::EdgePlane(_) => Icon::Plane,
                Tool::BodyEdgeOffset(_) => Icon::OffsetEdge,
                Tool::Boolean(t) if t.op == "subtract" => Icon::Subtract,
                Tool::Boolean(t) if t.op == "intersect" => Icon::Intersect,
                Tool::Boolean(_) => Icon::Union,
                Tool::Axis2 { .. } => Icon::Axis,
                Tool::PointPlane { .. } => Icon::Plane,
                Tool::Align { .. } => Icon::Align,
                Tool::Onto(_) => Icon::ReplaceFace,
                Tool::Translate { .. } => Icon::Translate,
                Tool::Revolve(_) => Icon::Revolve,
                // The shape being placed, as its running button shows it.
                Tool::Primitive(t) => [Icon::Body, Icon::PrimSphere, Icon::PrimCone, Icon::PrimCylinder][t.kind.min(3)],
                _ if title.starts_with("Chamfer") => Icon::Fillet,
                _ => Icon::Extrude,
            };
            icons::paint(&p, thumb.shrink(7.0), icon, Tokens::icon());
            p.galley(pos2(r.left() + 75.0, r.center().y - para.size().y / 2.0), para, Tokens::text_strong());
        } else {
            p.text(
                pos2(r.left() + 12.0, r.center().y),
                Align2::LEFT_CENTER,
                crate::i18n::tr_s(title),
                theme::strong(12.0),
                Tokens::text_strong(),
            );
        }
        let chev = Rect::from_center_size(pos2(r.right() - 13.0, r.center().y), vec2(12.0, 12.0));
        icons::paint(&p, chev, if collapsed { Icon::ChevronDown } else { Icon::ChevronUp }, Tokens::text_dim());
        if ui.interact(chev.expand(6.0), ui.scope_id().with("hint-collapse"), Sense::click()).clicked() {
            ws.hint_collapsed = !collapsed;
        }
    }

    // As observed: while sketching on a plane the view isn't square to, a "Normal to Sketch" pill under the
    // banner turns the camera to face it.
    if let Some(plane) = ws.session.active_sketch().map(|s| s.plane)
        && ws.camera.back().dot(plane.normal()).abs() < 0.995
        && !ws.animating()
    {
        let ink = theme::c(0x1c1c1e);
        let g = p.layout_no_wrap(crate::i18n::tr_s("Normal to Sketch"), theme::strong(12.0), ink);
        // With no banner: under the title on a touch screen, and under a tutorial's card.
        let card = ws.tutorial.as_deref().and_then(|t| t.spots.get("card")).map_or(f32::MIN, |r| r.bottom());
        let title = if crate::tablet::touch_ui() && banner_bottom == vp.top() { ws.banner_y() - 8.0 } else { f32::MIN };
        let under = banner_bottom.max(card).max(title);
        let r = Rect::from_center_size(pos2(vp.center().x, under + 10.0 + 14.0), vec2(g.size().x + 52.0, 28.0));
        let resp = ui.interact(r, ui.scope_id().with("normal-to-sketch"), Sense::click());
        p.rect_filled(r, radius(9), if resp.hovered() { theme::c(0xe6e6ea) } else { theme::c(0xffffff) });
        // A plane seen at an angle with an arrow coming down onto it.
        let c = pos2(r.left() + 20.0, r.center().y + 3.0);
        let grey = theme::c(0x8e8e93);
        p.add(egui::Shape::convex_polygon(
            vec![c + vec2(-7.0, 0.0), c + vec2(0.0, -3.5), c + vec2(7.0, 0.0), c + vec2(0.0, 3.5)],
            grey,
            Stroke::NONE,
        ));
        p.line_segment([c + vec2(0.0, -12.0), c + vec2(0.0, -3.0)], Stroke::new(1.6, ink));
        p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -1.5), c + vec2(-3.0, -5.0), c + vec2(3.0, -5.0)], ink, Stroke::NONE));
        p.galley(pos2(r.left() + 36.0, r.center().y - g.size().y / 2.0), g, ink);
        if resp.clicked() {
            ws.focus_plane_public(plane);
        }
    }

    // As observed (L14): Zebra names itself at the top of the view when no banner is up.
    if banner_bottom == vp.top()
        && matches!(ws.display, shapecraft_render::DisplayMode::Zebra { .. })
        && !ws.visualizing
        && ws.drawings.is_none()
    {
        p.text(
            pos2(vp.center().x, vp.top() + 15.0),
            Align2::CENTER_CENTER,
            crate::i18n::tr("Zebra Analysis"),
            theme::strong(12.0),
            Tokens::text_strong(),
        );
    }

    // As observed (L09): with something selected that runs out of the view, a white "Zoom to Selection" pill under
    // the banner frames it, and goes away once it shows.
    if ws.session.active_sketch.is_none()
        && ws.drawings.is_none()
        && !ws.animating()
        && let Some((lo, hi)) = ws.selection_bounds()
        && !ws.box_in_view(lo, hi)
    {
        let ink = theme::c(0x1c1c1e);
        let g = p.layout_no_wrap(crate::i18n::tr_s("Zoom to Selection"), theme::strong(12.5), ink);
        let r = Rect::from_center_size(pos2(vp.center().x, banner_bottom + 13.0 + 15.0), vec2(g.size().x + 54.0, 30.0));
        let resp = ui.interact(r, ui.scope_id().with("zoom-to-selection"), Sense::click());
        p.rect_filled(r, radius(10), if resp.hovered() { theme::c(0xe6e6ea) } else { theme::c(0xffffff) });
        // A dashed frame with a magnifier over its corner.
        let c = pos2(r.left() + 17.0, r.center().y);
        let frame = Rect::from_center_size(c, vec2(14.0, 14.0));
        let corners = [frame.left_top(), frame.right_top(), frame.right_bottom(), frame.left_bottom(), frame.left_top()];
        p.add(egui::Shape::dashed_line(&corners, Stroke::new(1.3, ink), 3.0, 2.0));
        let lens = c + vec2(1.0, 1.0);
        p.circle_filled(lens, 4.2, theme::c(0xffffff));
        p.circle_stroke(lens, 4.2, Stroke::new(1.4, ink));
        p.line_segment([lens + vec2(-2.0, 0.0), lens + vec2(2.0, 0.0)], Stroke::new(1.2, ink));
        p.line_segment([lens + vec2(0.0, -2.0), lens + vec2(0.0, 2.0)], Stroke::new(1.2, ink));
        p.line_segment([lens + vec2(3.0, 3.0), lens + vec2(6.0, 6.0)], Stroke::new(1.6, ink));
        p.galley(pos2(r.left() + 38.0, r.center().y - g.size().y / 2.0), g, ink);
        if resp.clicked() {
            ws.zoom_to_selection();
        }
    }

    // A camera tour says how to end it (moving the view does too).
    if ws.touring().is_some() {
        let ink = theme::c(0x1c1c1e);
        let g = p.layout_no_wrap(crate::i18n::tr_s("Stop"), theme::strong(12.5), ink);
        let r = Rect::from_center_size(pos2(vp.center().x, banner_bottom + 13.0 + 15.0), vec2(g.size().x + 48.0, 30.0));
        let resp = ui.interact(r, ui.scope_id().with("stop-tour"), Sense::click());
        p.rect_filled(r, radius(10), if resp.hovered() { theme::c(0xe6e6ea) } else { theme::c(0xffffff) });
        p.rect_filled(Rect::from_center_size(pos2(r.left() + 19.0, r.center().y), vec2(9.0, 9.0)), radius(2), ink);
        p.galley(pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0), g, ink);
        if resp.clicked() {
            ws.stop_tour();
        }
    }

    // Selection pill.
    // Tools with Cancel / Done down there take the pill's place.
    let sketch_move = ws.sketch_transform().is_some()
        || matches!(ws.tool, Tool::SketchFillet { .. } | Tool::Project | Tool::Await { .. })
        || ws.is_live() && !matches!(ws.tool, Tool::Idle)
        || ws.picked_modify_tool();
    let free = !matches!(ws.tool, Tool::OffsetEdge(_)) && !sketch_move && !matches!(ws.tool, Tool::Text { .. });
    if free && ws.offset_selected() {
        let g = p.layout_no_wrap(crate::i18n::tr_s("Offset constraint"), theme::body(11.0), Tokens::text_strong());
        let at = pos2(vp.center().x, crate::tablet::above_home_strip(ui.ctx(), vp.bottom()) - 28.0);
        let r = Rect::from_center_size(at, g.size() + vec2(16.0, 8.0));
        p.rect_filled(r, radius(6), theme::c(0x2c2c2f));
        p.galley(r.center() - g.size() / 2.0, g, Tokens::text_strong());
    } else if let Some(text) = ws.session.selection_summary().filter(|_| free) {
        // Edges and sketch curves add their total length in an inner chip, and a round button that opens Measure
        // (as observed: "1 edge | ∿ 7.4 mm | ‹").
        // A single round face shows its diameter in the same chip instead ("1 face | ⌀ 10 mm | ‹" for a 10 mm
        // cylinder, 26.202 s37).
        let units = ws.session.doc.units;
        let (length, round) = match ws.session.selection_length() {
            Some(l) => (Some(shapecraft_doc::format_length(l, units)), false),
            None => (ws.session.selection_radius().map(|r| shapecraft_doc::format_length(2.0 * r, units)), true),
        };
        // The quick measurements: a couple of faces or edges measured as the Measure card would, for where each value's
        // label hangs and, for two picks, the shortest distance between them and its X, Y, Z parts (as observed: "2 faces
        // | ∠ 90° | min 10.07 mm | x … | y … | z …").
        let quick = crate::workspace::measure::quick_value(ws);
        let point = |v: &serde_json::Value| -> Option<glam::DVec3> {
            let a = v.as_array()?;
            Some(glam::DVec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?))
        };
        let first_center = quick.as_ref().and_then(|v| v["items"].get(0)).and_then(|it| point(&it["center"]));
        let span = quick
            .as_ref()
            .and_then(|v| v["distance"].as_object())
            .and_then(|d| Some((d.get("mm")?.as_f64()?, point(d.get("from")?)?, point(d.get("to")?)?)))
            .filter(|_| ws.session.selection.len() == 2)
            // Touching picks (two faces meeting at an edge) have no distance to show (as observed).
            .filter(|(mm, ..)| *mm > 1e-6);
        let mins: Vec<(&'static str, f64)> = span
            .map(|(mm, a, b)| {
                let d = b - a;
                vec![("min", mm), ("x", d.x.abs()), ("y", d.y.abs()), ("z", d.z.abs())]
            })
            .unwrap_or_default();
        let min_g: Vec<_> = mins
            .iter()
            .map(|(k, v)| {
                p.layout_no_wrap(format!("{k} {}", shapecraft_doc::format_length(*v, units)), theme::body(11.0), Tokens::text_strong())
            })
            .collect();
        let mins_w: f32 = min_g.iter().map(|g| g.size().x + 16.0 + 6.0).sum();
        let g = p.layout_no_wrap(crate::i18n::tr_s(text.clone()), theme::body(11.0), Tokens::text());
        // In a sketch the length reads grey ("5 edges ∿ 50.3115 mm").
        let length_ink = if ws.session.active_sketch.is_some() { Tokens::text_dim() } else { Tokens::text_strong() };
        let lg = length.as_ref().map(|l| p.layout_no_wrap(crate::i18n::tr_s(l.clone()), theme::body(11.0), length_ink));
        // Two lines meeting at a corner add their angle before the length (s15-006: "2 edges | ∠ 120.9638° | ∿ …").
        let ag = ws
            .picked_angle()
            .map(|d| p.layout_no_wrap(crate::workspace::viewport::format_degrees(d), theme::body(11.0), Tokens::text_strong()));
        let angle_w = ag.as_ref().map_or(0.0, |a| a.size().x + 24.0 + 6.0);
        // A round face also says how tall it is, after its diameter (#35: "1 face | ⌀ 10 mm | ↕ 18 mm | ‹").
        // A whole circle (a sketch's or a round edge) adds its diameter after its length.
        let circle = ws.session.selection_circle_radius().filter(|_| !round && lg.is_some());
        let hg = ws
            .session
            .selection_height()
            .filter(|_| round && lg.is_some())
            .or(circle.map(|r| 2.0 * r))
            .map(|v| p.layout_no_wrap(shapecraft_doc::format_length(v, units), theme::body(11.0), Tokens::text_strong()));
        let height_w = hg.as_ref().map_or(0.0, |h| h.size().x + 24.0 + 6.0);
        let length_w = lg.as_ref().map_or(0.0, |l| l.size().x + 24.0 + 6.0);
        let any = ag.is_some() || lg.is_some() || !min_g.is_empty();
        let extra = length_w + angle_w + height_w + mins_w;
        let h = if any { 26.0 } else { 22.0 };
        let r = Rect::from_center_size(
            pos2(vp.center().x, crate::tablet::above_home_strip(ui.ctx(), vp.bottom()) - 28.0),
            vec2(g.size().x + 16.0 + extra, h),
        );
        // Plain words and values over the view, no pill or chips (as observed); a value lights up under the pointer.
        p.text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, crate::i18n::tr_s(text), theme::body(11.0), Tokens::text());
        // Each value's chip: hovering it shows its label in the view, a click pins it there (as observed).
        let mut targets: Vec<QuickTarget> = Vec::new();
        let angle_at = first_center;
        if let (Some(ag), Some(d), Some(at)) = (&ag, ws.picked_angle(), angle_at) {
            let chip = Rect::from_min_size(pos2(r.left() + g.size().x + 14.0, r.top() + 4.0), vec2(ag.size().x + 24.0, 18.0));
            targets.push((
                chip,
                crate::workspace::measure::Measured {
                    icon: Icon::MAngle,
                    value: crate::workspace::viewport::format_degrees(d),
                    sub: "Angle".into(),
                    anchor: at,
                },
                None,
            ));
        }
        if let (Some(l), Some(at)) = (&length, first_center) {
            let w = lg.as_ref().map_or(0.0, |g| g.size().x + 24.0);
            let chip = Rect::from_min_size(pos2(r.left() + g.size().x + 14.0 + angle_w, r.top() + 4.0), vec2(w, 18.0));
            let (icon, sub) = if round { (Icon::MDistance, "Diameter") } else { (Icon::MLength, "Length") };
            targets.push((chip, crate::workspace::measure::Measured { icon, value: l.clone(), sub: sub.into(), anchor: at }, None));
        }
        let mut mx = r.left() + g.size().x + 14.0 + angle_w + length_w + height_w;
        for (k, mg) in min_g.into_iter().enumerate() {
            let chip = Rect::from_min_size(pos2(mx, r.top() + 4.0), vec2(mg.size().x + 16.0, 18.0));
            mx += chip.width() + 6.0;
            p.galley(pos2(chip.left() + 8.0, chip.center().y - mg.size().y / 2.0), mg, Tokens::text_strong());
            if let (Some((_, a, b)), Some((key, v))) = (span, mins.get(k)) {
                let sub = match *key {
                    "min" => "Min distance".to_string(),
                    axis => format!("{} Delta", axis.to_uppercase()),
                };
                let m = crate::workspace::measure::Measured {
                    icon: Icon::MDistance,
                    value: shapecraft_doc::format_length(*v, units),
                    sub,
                    anchor: (a + b) / 2.0,
                };
                targets.push((chip, m, Some((a, b))));
            }
        }
        if let Some(ag) = ag {
            let chip = Rect::from_min_size(pos2(r.left() + g.size().x + 14.0, r.top() + 4.0), vec2(ag.size().x + 24.0, 18.0));
            // The angle mark, as observed: a corner of two strokes closed by a quarter arc.
            let v = pos2(chip.left() + 6.0, chip.center().y + 4.5);
            let ink = Stroke::new(1.1, Tokens::text());
            p.line_segment([v, v + vec2(9.0, 0.0)], ink);
            p.line_segment([v, v + vec2(0.0, -9.0)], ink);
            let arc: Vec<Pos2> =
                (0..=8).map(|k| v + egui::Vec2::angled(-std::f32::consts::FRAC_PI_2 * (1.0 - k as f32 / 8.0)) * 9.0).collect();
            p.add(Shape::line(arc, ink));
            p.galley(pos2(chip.left() + 19.0, chip.center().y - ag.size().y / 2.0), ag, Tokens::text_strong());
        }
        if let Some(lg) = lg {
            let chip = Rect::from_min_size(pos2(r.left() + g.size().x + 14.0 + angle_w, r.top() + 4.0), vec2(lg.size().x + 24.0, 18.0));
            if round {
                // A diameter mark: a circle struck through corner to corner.
                let c = pos2(chip.left() + 10.0, chip.center().y);
                p.circle_stroke(c, 5.0, Stroke::new(1.1, Tokens::text()));
                p.line_segment([c + vec2(-6.0, 6.0), c + vec2(6.0, -6.0)], Stroke::new(1.1, Tokens::text()));
            } else {
                // A small wave for "length".
                let w0 = pos2(chip.left() + 5.0, chip.center().y);
                let wave: Vec<Pos2> = (0..=12).map(|k| w0 + vec2(k as f32 * 0.85, -(k as f32 * 0.52).sin() * 2.2)).collect();
                p.add(Shape::line(wave, Stroke::new(1.1, Tokens::text())));
            }
            let lw = lg.size().x;
            p.galley(pos2(chip.left() + 19.0, chip.center().y - lg.size().y / 2.0), lg, length_ink);
            if let Some(hg) = hg {
                let chip = Rect::from_min_size(
                    pos2(r.left() + g.size().x + 14.0 + angle_w + lw + 24.0 + 6.0, r.top() + 4.0),
                    vec2(hg.size().x + 24.0, 18.0),
                );
                let (x, y) = (chip.left() + 10.0, chip.center().y);
                let ink = Stroke::new(1.1, Tokens::text());
                if circle.is_some() {
                    // A diameter mark, as for a round face.
                    p.circle_stroke(pos2(x, y), 5.0, ink);
                    p.line_segment([pos2(x - 6.0, y + 6.0), pos2(x + 6.0, y - 6.0)], ink);
                } else {
                    // A height mark: a short upright line with an arrowhead at each end.
                    p.line_segment([pos2(x, y - 5.5), pos2(x, y + 5.5)], ink);
                    for (tip, s) in [(y - 5.5, 1.0f32), (y + 5.5, -1.0)] {
                        p.line_segment([pos2(x, tip), pos2(x - 2.5, tip + 2.8 * s)], ink);
                        p.line_segment([pos2(x, tip), pos2(x + 2.5, tip + 2.8 * s)], ink);
                    }
                }
                p.galley(pos2(chip.left() + 19.0, chip.center().y - hg.size().y / 2.0), hg, Tokens::text_strong());
            }
        }
        for (k, (chip, m, ends)) in targets.into_iter().enumerate() {
            let resp = ui.interact(chip, ui.scope_id().with(("quick-measure", k)), Sense::click());
            if resp.hovered() {
                p.rect_stroke(chip, radius(9), Stroke::new(1.0, Tokens::text_dim()), StrokeKind::Inside);
                let vp = ui.painter_at(ws.view_rect);
                if let Some((a, b)) = ends
                    && let (Some(sa), Some(sb)) = (ws.to_screen(a), ws.to_screen(b))
                {
                    vp.add(Shape::dashed_line(&[sa, sb], Stroke::new(1.3, Color32::WHITE), 6.0, 4.0));
                    vp.circle_filled(sa, 3.0, Color32::WHITE);
                    vp.circle_filled(sb, 3.0, Color32::WHITE);
                }
                if let Some(at) = ws.to_screen(m.anchor) {
                    crate::workspace::measure::label(&vp, at, &m);
                }
            }
            if resp.clicked() && !ws.pinned.contains(&m) {
                ws.pinned.push(m);
                ws.settings.show_pinned = true;
            }
        }
    }

    // Flyout from a category button (it grows out of the button, crate::motion).
    let flyout_begin = crate::motion::popup_begin(ui);
    let flyout_shown = ws.flyout.is_some();
    if let Some((cat, at)) = ws.flyout {
        // A second toolbar column (and a third for a cascade), as observed; kept inside the viewport.
        let vp = ws.viewport_rect;
        let column = |defs: &[ToolDef], at: Pos2| {
            let h = toolbar::group_height(defs.len());
            pos2(at.x, at.y.min(vp.bottom() - 12.0 - h).max(vp.top() + 8.0))
        };
        let defs: Vec<ToolDef> = if cat == toolbar::Category::Overflow { ws.overflow.clone() } else { toolbar::flyout(cat).to_vec() };
        let defs = &defs[..];
        // A list taller than the viewport (Tools on a 1280×800 tablet) goes on in a second column beside it.
        let fits = (((vp.height() - 20.0 - 2.0) / Tokens::tool_pitch()).floor() as usize).max(4);
        let split = (defs.len() > fits).then(|| defs.len().div_ceil(2).max(defs.len() - fits));
        let first = split.unwrap_or(defs.len());
        let top = column(&defs[..first], at);
        let mut sub_begin = None;
        let active: Vec<bool> = defs.iter().map(|d| is_active(ws, d)).collect();
        let mut hit = Rect::from_min_size(top, vec2(Tokens::tool_button() + 290.0, toolbar::group_height(first)));
        let picked = if let Some(k) = split {
            let next = pos2(top.x + Tokens::tool_button() + 200.0, top.y);
            hit = hit.union(Rect::from_min_size(next, vec2(Tokens::tool_button() + 290.0, toolbar::group_height(defs.len() - k))));
            let a = toolbar::group(ui, top, &defs[..k], &active[..k], ws.flyout_sub.is_none(), "flyout");
            let b = toolbar::group(ui, next, &defs[k..], &active[k..], ws.flyout_sub.is_none(), "flyout-2");
            a.or(b.map(|i| i + k))
        } else {
            toolbar::group(ui, top, defs, &active, ws.flyout_sub.is_none(), "flyout")
        };
        if let Some(i) = picked {
            let d = defs[i];
            if let Action::Flyout(sub) = d.action {
                let (cx, row) = match split {
                    Some(k) if i >= k => (top.x + Tokens::tool_button() + 200.0, i - k),
                    _ => (top.x, i),
                };
                let sat = pos2(cx + Tokens::tool_button() + 5.0, top.y + row as f32 * Tokens::tool_pitch());
                ws.flyout_sub = if ws.flyout_sub.is_some_and(|(c, _)| c == sub) { None } else { Some((sub, sat)) };
                ws.popup_opened_at = ws.now;
            } else {
                ws.act(d.action, d.label);
            }
        } else if let Some((sub, sat)) = ws.flyout_sub {
            sub_begin = Some(crate::motion::popup_begin(ui));
            let sdefs = toolbar::flyout(sub);
            let stop = column(sdefs, sat);
            hit = hit.union(Rect::from_min_size(stop, vec2(Tokens::tool_button() + 330.0, toolbar::group_height(sdefs.len()))));
            let sactive: Vec<bool> = sdefs.iter().map(|d| is_active(ws, d)).collect();
            if let Some(i) = toolbar::group(ui, stop, sdefs, &sactive, true, "flyout-sub") {
                let d = sdefs[i];
                ws.act(d.action, d.label);
            }
        }
        let sub_shown = sub_begin.is_some();
        crate::motion::popup_end(ui, "flyout-sub", sub_begin.unwrap_or_else(|| crate::motion::popup_begin(ui)), sub_shown);
        let outside = !ws.just_opened()
            && ui.input(|i| {
                i.pointer.any_click()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !hit.contains(p) && p.x > ws.viewport_rect.left() + 8.0 + Tokens::tool_button())
            });
        if outside {
            ws.flyout = None;
            ws.flyout_sub = None;
        }
    }
    crate::motion::popup_end(ui, "flyout", flyout_begin, flyout_shown);

    if let Some((at, under, opened)) = ws.context_menu {
        context_menu(ws, ui, at, under, opened);
    }
    if let Some(at) = ws.distance_menu {
        distance_menu(ws, ui, at);
    }
    if let Some(at) = ws.var_menu {
        super::variables::variable_menu(ws, ui, at);
    }
    if ws.var_create.is_some() {
        super::variables::create_variable(ws, ui);
    }
    if let Some((b, at)) = ws.badge_menu {
        crate::workspace::badges::menu(ws, ui, b, at);
    }
    if let Some((label, at)) = ws.variant_menu {
        variant_menu(ws, ui, label, at);
    }

    if let Some((pop, at, opened)) = ws.right_pop {
        right_popover(ws, ui, pop, at, opened);
    }

    crate::workspace::measure::pinned_labels(ws, ui);
    if ws.measuring {
        crate::workspace::measure::card(ws, ui);
    }

    super::items::image_opacity(ws, ui);
    if let Some((id, at)) = ws.item_menu {
        let is_sketch = ws.session.doc.sketch(id).is_some();
        let is_body = ws.session.doc.body(id).is_some();
        let is_folder = ws.session.doc.folder(id).is_some();
        // A body's row: New Folder with Item, Show/Hide, Isolate, Rename | Delete | Zoom to |
        // New Drawing...; "" is a divider.
        let isolate = if ws.isolated.is_some() { "Exit Isolation" } else { "Isolate" };
        let mut entries: Vec<&str> = vec!["New Folder with Item", "Show/Hide", isolate, "Rename"];
        if is_sketch {
            entries.push("Edit Sketch");
        }
        entries.extend(["", if is_folder { "Delete Folder & Content" } else { "Delete" }, "", "Zoom to"]);
        if is_body {
            entries.extend(["", "Export Selection…", "Send Selection to Slicer", "", "New Drawing..."]);
        }
        let rows: Vec<(&str, Option<crate::icons::Icon>, bool)> = entries.iter().map(|l| (*l, None, false)).collect();
        let (picked, menu_rect) = crate::workspace::popover::pull_down(ui, "item-menu", at + vec2(0.0, -5.0), 160.0, &rows);
        let chosen = picked.and_then(|i| entries.get(i).copied());
        let outside =
            !ws.just_opened() && ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| !menu_rect.contains(p)));
        match chosen {
            Some("Rename") => {
                let name = ws.session.doc.item_name(id).unwrap_or_default().to_string();
                ws.renaming = Some((Some(id), name, true));
                ws.item_menu = None;
            }
            Some("Show/Hide") => {
                ws.show_hide_items(vec![id]);
                ws.item_menu = None;
            }
            Some("Edit Sketch") => {
                ws.item_menu = None;
                if ws.session.active_sketch == Some(id) {
                    if let Some(sk) = ws.session.doc.sketch(id) {
                        ws.focus_plane(sk.plane);
                    }
                } else if ws.session.active_sketch.is_none() || ws.run("exit_sketching", json!({})).is_some() {
                    let doc = &ws.session.doc;
                    let step = doc.history.iter().chain(&doc.future).position(|step| step.kind == "sketch" && step.sketch == Some(id));
                    if let Some(step) = step {
                        ws.edit_sketch_step(step);
                    } else if let Some(sk) = ws.session.doc.sketch_mut(id) {
                        sk.visible = true;
                        let plane = sk.plane;
                        ws.session.active_sketch = Some(id);
                        ws.focus_plane(plane);
                    }
                }
            }
            Some("New Folder with Item") => {
                ws.new_folder_with_selection(Some(id));
                ws.item_menu = None;
            }
            Some("Delete" | "Delete Folder & Content") => {
                let _ = ws.run("delete", json!({ "items": [id.0] }));
                ws.item_menu = None;
            }
            Some("Zoom to") => {
                ws.zoom_to(Some(id));
                ws.item_menu = None;
            }
            Some("Isolate") => {
                // The picked rows together when this is one of them, else the row alone.
                let mut rows = super::items::picked_rows(ws);
                if !rows.iter().any(|r| *r == id || ws.session.doc.is_within(id, *r)) {
                    rows = vec![id];
                }
                ws.isolate(rows);
                ws.item_menu = None;
            }
            Some("Exit Isolation") => {
                ws.isolated = None;
                ws.item_menu = None;
            }
            Some(label @ ("Export Selection…" | "Send Selection to Slicer")) => {
                // The row's body, with the others picked in the list when it's one of them.
                if !ws.session.selection.iter().any(|p| p.body() == Some(id)) {
                    ws.session.selection = vec![shapecraft_doc::Pick::Body { body: id }];
                }
                ws.app_request = Some(if label == "Export Selection…" {
                    crate::menubar::AppAction::ExportSelection
                } else {
                    crate::menubar::AppAction::SlicerSelection
                });
                ws.item_menu = None;
            }
            Some("New Drawing...") => {
                ws.session.selection = vec![shapecraft_doc::Pick::Body { body: id }];
                ws.ui_action(crate::workspace::toolbar::UiAction::CreateDrawing);
                ws.item_menu = None;
            }
            _ if outside => ws.item_menu = None,
            _ => {}
        }
    }

    if ws.show_shortcuts {
        crate::workspace::shortcuts::window(ws, ui);
    }
    crate::workspace::calibrate::card(ws, ui);
    select_through(ws, ui);

    command_search(ws, ui);

    // Toasts, bottom center above the pill.
    let mut y = crate::tablet::above_home_strip(ui.ctx(), vp.bottom()) - 64.0;
    let mut report = None;
    let mut hold = false;
    for (k, t) in ws.toasts.iter().enumerate().rev() {
        let g = p.layout_no_wrap(crate::i18n::tr_s(&t.text), theme::body(12.0), Tokens::text());
        // A failed step's message ends with Report…, set off by a hairline.
        let extra = if t.failure.is_some() { 74.0 } else { 0.0 };
        // A new message pushes the older ones up: they glide to their new places (crate::motion).
        let shown_y = crate::motion::tween(ui.ctx(), &format!("toast-{}", t.since.to_bits()), y, 0.24);
        let r = Rect::from_center_size(pos2(vp.center().x, shown_y), vec2(g.size().x + 24.0 + extra, 30.0));
        y -= 36.0;
        // Each in an area of its own, so it grows in and shrinks away like any popup (crate::motion).
        let area = egui::Area::new(ui.scope_id().with(("toast", &t.text, t.since.to_bits())))
            .order(egui::Order::Foreground)
            .fixed_pos(r.min)
            .interactable(t.failure.is_some());
        area.show(ui.ctx(), |ui| {
            let p = ui.painter().clone();
            let _ = ui.allocate_rect(r, Sense::hover());
            p.rect_filled(r, radius(8), Tokens::banner());
            p.rect_stroke(r, radius(8), Stroke::new(1.0, Tokens::chip_border()), StrokeKind::Inside);
            p.text(
                pos2(r.left() + 12.0 + g.size().x / 2.0, r.center().y),
                Align2::CENTER_CENTER,
                crate::i18n::tr_s(&t.text),
                theme::body(12.0),
                Tokens::text(),
            );
            if let Some(f) = &t.failure {
                let b = Rect::from_min_max(pos2(r.right() - extra, r.top()), r.max);
                p.vline(b.left(), (b.top() + 7.0)..=(b.bottom() - 7.0), Stroke::new(1.0, Tokens::chip_border()));
                let resp = ui.interact(b, ui.scope_id().with(("toast-report", k)), Sense::click());
                if resp.hovered() {
                    hold = true;
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                p.text(b.center(), Align2::CENTER_CENTER, crate::i18n::tr_s("Report…"), theme::strong(12.0), Tokens::icon_blue());
                if resp.clicked() {
                    report = Some((k, f.clone()));
                }
            }
        });
    }
    // A message under the pointer stays until the pointer leaves it.
    if hold {
        let until = ws.now + 1.0;
        for t in ws.toasts.iter_mut().filter(|t| t.failure.is_some()) {
            t.until = t.until.max(until);
        }
    }
    if let Some((k, f)) = report {
        ws.toasts.remove(k);
        ws.report_request = Some(f);
    }
}

/// Replace Face's options, a card over the foot of the Items sidebar (s11-124/126): the faces to replace as chips,
/// the replacing face, Flip Alignment, and a red bar when the pick was refused. It stays up while picking.
fn replace_face_card(ws: &mut Workspace, ui: &mut Ui) {
    let Tool::Onto(t) = &ws.tool else { return };
    let mut t = t.clone();
    let error = t.error.clone();
    let bounds = ui.ctx().content_rect();
    let h = if t.project { 195.0 } else { 237.0 } + if error.is_some() { 43.0 } else { 0.0 };
    let card = Rect::from_min_max(pos2(bounds.left() + 4.0, bounds.bottom() - 5.0 - h), pos2(bounds.left() + 324.0, bounds.bottom() - 5.0));
    let mut changed = false;
    egui::Area::new(ui.scope_id().with("replace-face-card")).fixed_pos(card.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        let (rect, _) = ui.allocate_exact_size(card.size(), Sense::click());
        let p = ui.painter();
        p.rect_filled(rect, radius(10), theme::c(0x2a2727));
        p.rect_stroke(rect, radius(10), Stroke::new(1.0, theme::c(0x6f6d6d)), StrokeKind::Inside);
        let head = pos2(rect.left() + 16.0, rect.top() + 19.0);
        let title = p.text(head, Align2::LEFT_CENTER, crate::i18n::tr_s(t.title()), theme::strong(13.0), Tokens::text_strong());
        if error.is_some() {
            warning(p, pos2(title.right() + 12.0, head.y));
        }
        // ⋯ in a ring at the right.
        let more = pos2(rect.right() - 22.0, head.y);
        p.circle_stroke(more, 6.0, Stroke::new(1.2, theme::c(0x5b7cf9)));
        for dx in [-2.6, 0.0, 2.6] {
            p.circle_filled(more + vec2(dx, 0.0), 0.9, theme::c(0x5b7cf9));
        }
        p.hline(rect.x_range(), rect.top() + 37.0, Stroke::new(1.0, theme::c(0x4d4a4a)));
        let mut y = rect.top() + 42.0;
        if let Some(e) = &error {
            let bar = Rect::from_min_size(pos2(rect.left() + 5.0, y), vec2(rect.width() - 10.0, 37.0));
            p.rect_filled(bar, radius(6), theme::c(0x58302f));
            warning(p, pos2(bar.left() + 17.0, bar.center().y));
            p.text(
                pos2(bar.left() + 33.0, bar.center().y),
                Align2::LEFT_CENTER,
                crate::i18n::tr_s(e),
                theme::body(12.5),
                Tokens::text_strong(),
            );
            y = bar.bottom() + 6.0;
        }
        let inner = Rect::from_min_max(pos2(rect.left() + 5.0, y), pos2(rect.right() - 5.0, rect.bottom() - 5.0));
        p.rect_filled(inner, radius(7), theme::c(0x2d2a2a));
        p.rect_stroke(inner, radius(7), Stroke::new(1.0, theme::c(0x322f2f)), StrokeKind::Inside);
        let rules = inner.left() + 11.0..=inner.right() - 11.0;
        let rule = Stroke::new(1.0, theme::c(0x413f3f));
        let dot = |p: &egui::Painter, cy: f32| {
            let c = pos2(inner.right() - 18.0, cy);
            p.circle_filled(c, 8.0, theme::c(0x313c67));
            p.circle_filled(c, 3.5, Tokens::accent());
        };
        // Faces to Replace: one chip per face, its ⓧ takes it out.
        let (first, second) = if t.project { ("Items to Project", "Project Onto") } else { ("Faces to Replace", "Replacing Face") };
        p.text(
            pos2(inner.left() + 11.0, inner.top() + 18.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr_s(first),
            theme::body(13.0),
            Tokens::text(),
        );
        let mut x = inner.left() + 11.0;
        let cy = inner.top() + 49.0;
        let mut remove = None;
        for (i, (pick, _)) in t.items.iter().enumerate() {
            let g = p.layout_no_wrap(crate::i18n::tr_s(t.chip(pick)), theme::strong(10.5), Tokens::text_strong());
            let chip = Rect::from_min_size(pos2(x, cy - 9.0), vec2(g.size().x + 27.0, 18.0));
            p.rect_filled(chip, radius(9), Tokens::accent());
            p.galley(pos2(chip.left() + 6.0, cy - g.size().y / 2.0), g, Tokens::text_strong());
            let xc = pos2(chip.right() - 9.0, cy);
            p.circle_filled(xc, 5.0, Color32::from_white_alpha(200));
            p.text(xc, Align2::CENTER_CENTER, "×", theme::strong(8.0), Tokens::accent());
            if ui.interact(Rect::from_center_size(xc, vec2(14.0, 14.0)), ui.scope_id().with(("rf-chip", i)), Sense::click()).clicked() {
                remove = Some(i);
            }
            x = chip.right() + 4.0;
        }
        dot(p, cy);
        p.hline(rules.clone(), inner.top() + 73.0, rule);
        // Replacing Face.
        p.text(
            pos2(inner.left() + 11.0, inner.top() + 92.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr_s(second),
            theme::body(13.0),
            Tokens::text(),
        );
        let cy2 = inner.top() + 125.0;
        if t.to.is_some() {
            let g = p.layout_no_wrap(crate::i18n::tr_s("1 face"), theme::strong(10.5), Tokens::text_strong());
            let chip = Rect::from_min_size(pos2(inner.left() + 11.0, cy2 - 9.0), vec2(g.size().x + 27.0, 18.0));
            p.rect_filled(chip, radius(9), Tokens::accent());
            p.galley(pos2(chip.left() + 6.0, cy2 - g.size().y / 2.0), g, Tokens::text_strong());
            let xc = pos2(chip.right() - 9.0, cy2);
            p.circle_filled(xc, 5.0, Color32::from_white_alpha(200));
            p.text(xc, Align2::CENTER_CENTER, "×", theme::strong(8.0), Tokens::accent());
            if ui.interact(Rect::from_center_size(xc, vec2(14.0, 14.0)), ui.scope_id().with("rf-to"), Sense::click()).clicked() {
                t.to = None;
                changed = true;
            }
        } else {
            let ask = if t.project { "Select a face..." } else { "Select a face or a plane..." };
            p.text(pos2(inner.left() + 11.0, cy2), Align2::LEFT_CENTER, crate::i18n::tr_s(ask), theme::body(12.5), Tokens::text_dim());
        }
        dot(p, cy2);
        if let Some(i) = remove {
            t.items.remove(i);
            changed = true;
        }
        if t.project {
            return;
        }
        p.hline(rules, inner.top() + 146.0, rule);
        // Flip Alignment switch.
        let cy3 = inner.top() + 168.0;
        p.text(pos2(inner.left() + 11.0, cy3), Align2::LEFT_CENTER, crate::i18n::tr("Flip Alignment"), theme::body(13.0), Tokens::text());
        let sw = Rect::from_center_size(pos2(inner.right() - 26.0, cy3), vec2(40.0, 24.0));
        p.rect_filled(sw, radius(12), if t.flip { theme::c(0x2443c4) } else { theme::c(0x4a4747) });
        let knob = if t.flip { sw.right() - 12.0 } else { sw.left() + 12.0 };
        p.circle_filled(pos2(knob, cy3), 10.0, theme::c(0xcacaca));
        if ui.interact(sw.expand(4.0), ui.scope_id().with("rf-flip"), Sense::click()).clicked() {
            t.flip = !t.flip;
            changed = true;
        }
    });
    if changed {
        ws.apply_onto(t);
    }
}

/// A red warning triangle with a "!".
fn warning(p: &egui::Painter, c: Pos2) {
    let red = theme::c(0xff453a);
    p.add(Shape::convex_polygon(vec![c + vec2(0.0, -6.5), c + vec2(7.0, 5.5), c + vec2(-7.0, 5.5)], red, Stroke::NONE));
    p.text(c + vec2(0.0, 1.0), Align2::CENTER_CENTER, "!", theme::strong(9.0), Color32::WHITE);
}

/// A hint reworded for a touch screen with no keyboard: taps instead of clicks, and the sentences about keys left out.
/// Line says what the pencil does (a round stroke draws a circle, a wiggle switches to an arc).
pub(crate) fn touch_hint(tool: &Tool, pending: Option<crate::workspace::toolbar::ToolKind>, body: &str) -> String {
    use crate::workspace::toolbar::ToolKind;
    let line = matches!(tool, Tool::Line { .. }) || matches!(tool, Tool::PickPlane { .. }) && pending == Some(ToolKind::Line);
    if line {
        return "Draw lines with the pen. A round stroke draws a circle; a quick back and forth makes an arc.".to_string();
    }
    let kept: Vec<String> = sentences(body).into_iter().filter(|s| !names_keys(s)).map(full_stop).collect();
    let out = if kept.is_empty() { body.to_string() } else { kept.join(" ") };
    out.replace("Click", "Tap").replace("click", "tap")
}

fn names_keys(sentence: &str) -> bool {
    let keys = ["Return", "Escape", "Esc ", "Tab", "Shift", "⌘", "⌥", "Space", "Press ", "press ", "Delete key", "arrow keys"];
    keys.iter().any(|k| sentence.contains(k))
}

fn sentences(body: &str) -> Vec<&str> {
    body.split_inclusive(['.', ';', '。', '；']).map(str::trim).filter(|s| !s.is_empty()).collect()
}

fn full_stop(sentence: &str) -> String {
    let s = sentence.trim_end_matches([';', '；']);
    if s.ends_with(['.', '!', '?', '。']) { s.to_string() } else { format!("{s}.") }
}

/// [`touch_hint`] in the interface's language. Where the reworded hint has no translation of its own, the whole
/// hint's is used, with the same sentences about keys left out (all of it when the sentences don't line up).
fn translated_touch_hint(tool: &Tool, pending: Option<crate::workspace::toolbar::ToolKind>, body: &str) -> String {
    let hint = touch_hint(tool, pending, body);
    let local = crate::i18n::tr(body);
    if crate::i18n::tr(&hint) != hint || local == body {
        return hint;
    }
    let (en, theirs) = (sentences(body), sentences(local));
    if en.len() != theirs.len() || en.iter().all(|s| names_keys(s)) {
        return local.to_string();
    }
    en.iter().zip(theirs).filter(|(e, _)| !names_keys(e)).map(|(_, t)| full_stop(t)).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod touch_hint_tests {
    use super::*;

    #[test]
    fn touch_hints_tap_and_leave_out_keys() {
        let line = Tool::Line { first: None, last: None };
        assert_eq!(
            touch_hint(&line, None, "Click to place the ends."),
            "Draw lines with the pen. A round stroke draws a circle; a quick back and forth makes an arc."
        );
        let idle = Tool::Idle;
        assert_eq!(touch_hint(&idle, None, "Click a face to start. Return finishes; Escape cancels."), "Tap a face to start.");
        assert_eq!(touch_hint(&idle, None, "Press E to extrude"), "Press E to extrude", "nothing left: the original stays");
    }

    #[test]
    fn sentences_and_keys() {
        assert_eq!(sentences("Click a face. Return ends; Escape cancels."), ["Click a face.", "Return ends;", "Escape cancels."]);
        assert!(names_keys("Return ends;") && !names_keys("Click a face."));
        assert_eq!(full_stop("Click a face;"), "Click a face.");
        // No translation (English): the same as the reworded hint.
        let idle = Tool::Idle;
        assert_eq!(translated_touch_hint(&idle, None, "Click a face to start. Return finishes; Escape cancels."), "Tap a face to start.");
    }
}

/// An engine message as a banner sentence: a capital first letter and a full stop.
fn sentence(text: &str) -> String {
    let mut chars = text.trim().chars();
    let mut out: String = chars.next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    out.push_str(chars.as_str());
    if !out.is_empty() && !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}
