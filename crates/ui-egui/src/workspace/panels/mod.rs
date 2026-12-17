//! Title bar, sidebars, the floating toolbar and right-hand column, and the HUD pieces.
//!
//! This file holds the frosted-glass `panel` every sidebar sits on. The pieces live in:
//! - `titlebar`: the title bar.
//! - `items`: the Items sidebar.
//! - `left_toolbar`: the floating toolbar column on the left and which tools it shows.
//! - `right_column`: the right-hand column and the view cube.
//! - `right_popover`: the right column's popovers and Constraint Settings.
//! - `popups`: everything drawn over the viewport each frame (hint banner, menus, toasts).
//! - `context_menu`: the right-click menu, Select Through, and the variant and distance menus.
//! - `command_search`: ⌘F command search and running a command by id.

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2};

use crate::theme::{Tokens, radius};

mod command_search;
mod context_menu;
mod items;
mod left_toolbar;
pub(super) use left_toolbar::context_tools;
pub(super) use left_toolbar::is_active as tool_is_active;
mod popups;
mod right_column;
mod right_popover;
mod titlebar;
mod variables;

pub(super) use self::search_field as sidebar_search;
pub(super) use command_search::run_command_id;
pub(crate) use command_search::select_all;
pub(super) use items::{icon_button, items_sidebar, picked_folder};
pub(super) use popups::popups;
#[cfg(test)]
pub(super) use popups::sketch_hint;
pub(super) use titlebar::{titlebar, touch_title, viewer_welcome};

/// A sidebar's search field ("Search Items", "Search Steps"): a dark rounded box with a magnifier, the
/// hint while empty, and a clear button once something is typed. Escape empties it and lets the keyboard go.
pub(super) fn search_field(ui: &mut Ui, r: Rect, text: &mut String, hint: &str, id: &str) {
    use egui::vec2;
    let p = ui.painter().clone();
    let field_id = ui.scope_id().with(("search-field", id));
    let focused = ui.memory(|m| m.has_focus(field_id));
    // #343334 inside a #403f40 edge, a #666566 hint.
    p.rect_filled(r, radius(5), crate::theme::c(0x343334));
    let edge = if focused { Tokens::accent() } else { crate::theme::c(0x403f40) };
    p.rect_stroke(r, radius(5), Stroke::new(1.0, edge), StrokeKind::Inside);
    crate::icons::paint(
        &p,
        Rect::from_center_size(pos2(r.left() + 13.0, r.center().y), vec2(12.5, 12.5)),
        crate::icons::Icon::Search,
        crate::theme::c(0x8a898a),
    );
    let clear = Rect::from_center_size(pos2(r.right() - 10.0, r.center().y), vec2(14.0, 14.0));
    let edit_r = Rect::from_min_max(
        pos2(r.left() + 22.0, r.top()),
        pos2(if text.is_empty() { r.right() - 4.0 } else { clear.left() - 2.0 }, r.bottom()),
    );
    let resp = ui.put(
        edit_r,
        egui::TextEdit::singleline(text)
            .id(field_id)
            .frame(egui::Frame::NONE)
            .margin(vec2(2.0, 1.0))
            .font(crate::theme::body(13.0))
            .text_color(Tokens::text_strong())
            .align(egui::Align2::LEFT_CENTER),
    );
    // The hint, painted here: the text field's style would recolour its own.
    if text.is_empty() {
        p.text(
            pos2(edit_r.left() + 2.0, r.center().y),
            egui::Align2::LEFT_CENTER,
            crate::i18n::tr(hint),
            crate::theme::body(13.0),
            crate::theme::c(0x666566),
        );
    }
    if !text.is_empty() {
        let hit = ui.interact(clear, ui.scope_id().with(("search-clear", id)), Sense::click());
        p.circle_filled(clear.center(), 6.0, if hit.hovered() { Tokens::text() } else { Tokens::text_dim() });
        let k = 2.2;
        for d in [vec2(k, k), vec2(k, -k)] {
            p.line_segment([clear.center() - d, clear.center() + d], Stroke::new(1.3, crate::theme::c(0x343334)));
        }
        if hit.clicked() {
            text.clear();
        }
    }
    // Escape in the field (egui lets the field go on it) empties it and goes no further: it doesn't also leave the
    // sketch or drop the selection.
    if (resp.has_focus() || resp.lost_focus()) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        text.clear();
        resp.surrender_focus();
    }
}

/// Whether `name` matches a sidebar search (`query` trimmed, any case, anywhere in the name).
pub(super) fn search_matches(name: &str, query: &str) -> bool {
    let q = query.trim();
    q.is_empty() || name.to_lowercase().contains(&q.to_lowercase())
}

/// How much of the blurred view shows through a sidebar; the rest is the tint. Measured: over the empty view a
/// sidebar is PANEL, over a light grey body it brightens by about a third of the difference.
const GLASS: f32 = 0.35;

/// A sidebar: frosted glass over the 3D view (`glass` is the blurred view and the rect it covers), and it takes
/// the pointer so clicks and scrolls on it never reach the view underneath.
/// Paints a sidebar's plate and rim; true when it has the focus (it was clicked in last).
pub(super) fn panel(ui: &Ui, r: Rect, glass: Option<(egui::TextureId, Rect)>) -> bool {
    let _ = ui.interact(r, ui.scope_id().with(("panel", r.left() as i32)), Sense::click_and_drag());
    // A soft shadow around it: 13 levels darker at the edge, gone 22 px out over the light view (s23, L-idle);
    // the same shadow is a level or two over the dark one.
    let shadow = egui::epaint::Shadow { offset: [0, 0], blur: 22, spread: 0, color: Color32::from_black_alpha(30) };
    ui.painter().add(shadow.as_shape(r, radius(Tokens::PANEL_RADIUS)));
    let fill = match glass {
        Some((tex, view)) if view.width() > 1.0 && view.height() > 1.0 => {
            let uv = Rect::from_min_max(
                pos2((r.left() - view.left()) / view.width(), (r.top() - view.top()) / view.height()),
                pos2((r.right() - view.left()) / view.width(), (r.bottom() - view.top()) / view.height()),
            );
            ui.painter().add(egui::epaint::RectShape::filled(r, radius(Tokens::PANEL_RADIUS), Color32::WHITE).with_texture(tex, uv));
            // The tint that gives exactly PANEL over the empty viewport colour.
            let mix = |p: u8, v: u8| ((p as f32 - GLASS * v as f32) / (1.0 - GLASS)).round().clamp(0.0, 255.0) as u8;
            let (p, v) = (Tokens::panel(), Tokens::viewport());
            Color32::from_rgba_unmultiplied(mix(p.r(), v.r()), mix(p.g(), v.g()), mix(p.b(), v.b()), ((1.0 - GLASS) * 255.0).round() as u8)
        }
        _ => Tokens::panel(),
    };
    ui.painter().rect_filled(r, radius(Tokens::PANEL_RADIUS), fill);
    // The sidebar last clicked in has the focus: its rim turns blue until a click lands elsewhere (Items after a
    // click on an eye or a right-click, History while a step is dragged).
    let key = egui::Id::unique("panel-focus");
    let side = ui.scope_id().with(("panel-side", r.center().x < ui.ctx().content_rect().center().x));
    if let Some(at) = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten()) {
        let mine = r.contains(at);
        ui.ctx().data_mut(|d| {
            if mine {
                d.insert_temp(key, side);
            } else if d.get_temp::<egui::Id>(key) == Some(side) {
                d.remove::<egui::Id>(key);
            }
        });
    }
    let focused = ui.ctx().data(|d| d.get_temp::<egui::Id>(key)) == Some(side);
    let rim = if focused { Stroke::new(1.0, Tokens::accent()) } else { Stroke::new(1.0, Tokens::panel_border()) };
    ui.painter().rect_stroke(r, radius(Tokens::PANEL_RADIUS), rim, StrokeKind::Inside);
    focused
}
