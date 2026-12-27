//! The Help popover, the Preferences window and the Navigation Presets modal, laid out as observed.

use egui::{Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use super::Workspace;
use super::drawings::{button, dialog};
use super::toolbar::UiAction;
use crate::graphics;
use crate::icons::{self, Icon};
use crate::settings::{Button, Mods, NavAction, PRESETS, Settings};
use crate::theme::{self, Tokens, radius};

/// A saved variable's text as the Variables window shows it. Saved bare lengths are millimeters; in a project
/// whose unit isn't, they get "mm" written after them so they keep their meaning where a bare number now means
/// the project's unit (#13).
pub(super) fn shown_expr(doc: &shapecraft_doc::Document, v: &shapecraft_doc::Variable) -> String {
    if doc.units.scale() == 1.0 {
        return v.expr.clone();
    }
    shapecraft_doc::expr::spell_units(&v.expr, &doc.variables, v.kind, 1.0, "mm").unwrap_or_else(|_| v.expr.clone())
}

/// What a row's text means saved: bare lengths in the project's unit become millimeters.
fn stored_expr(doc: &shapecraft_doc::Document, text: &str, rows: &[shapecraft_doc::Variable], kind: shapecraft_doc::VarKind) -> String {
    shapecraft_doc::expr::with_units(text, rows, kind, doc.units.scale(), doc.units.suffix()).unwrap_or_else(|_| text.to_string())
}

/// The Variables dialog: named values with their expressions and what they come to. Rows read like a value box:
/// a bare length is in the project's unit.
fn variables(ws: &mut Workspace, ui: &mut Ui, full: Rect) {
    let Some(mut rows) = ws.variables_dialog.take() else { return };
    let h = 150.0 + rows.len() as f32 * 34.0;
    let r = dialog(ui, full, vec2(600.0, h), "Variables");
    let p = ui.painter().clone();
    let (cn, ck, cv, cr) = (r.left() + 18.0, r.left() + 166.0, r.left() + 244.0, r.right() - 70.0);
    let mut y = r.top() + 50.0;
    for (x, t) in [(cn, "Name"), (ck, "Type"), (cv, "Value"), (cr - 40.0, "=")] {
        p.text(pos2(x, y), Align2::LEFT_CENTER, crate::i18n::tr_s(t), theme::body(11.0), Tokens::text_dim());
    }
    y += 22.0;
    // What the rows come to, with every row's current text, as it would be saved (another row is used as saved).
    let typed: Vec<shapecraft_doc::Variable> = rows
        .iter()
        .map(|(n, e, _, k)| shapecraft_doc::Variable { name: n.trim().to_string(), expr: e.trim().to_string(), kind: *k })
        .collect();
    let vars: Vec<shapecraft_doc::Variable> = typed
        .iter()
        .map(|v| shapecraft_doc::Variable { expr: stored_expr(&ws.session.doc, &v.expr, &typed, v.kind), ..v.clone() })
        .collect();
    let mut remove = None;
    for (i, (name, expr, _, kind)) in rows.iter_mut().enumerate() {
        let _ = ui.put(
            Rect::from_min_size(pos2(cn, y - 11.0), vec2(140.0, 22.0)),
            egui::TextEdit::singleline(name).hint_text(crate::i18n::tr("name")).font(theme::body(12.5)),
        );
        // The type: a small pill that turns Length → Angle → Number.
        let pill = Rect::from_min_size(pos2(ck, y - 10.0), vec2(66.0, 20.0));
        let pr = ui.interact(pill, ui.scope_id().with(("var-kind", i)), Sense::click());
        p.rect_filled(pill, radius(5), if pr.hovered() { theme::c(0x4a4a4e) } else { theme::c(0x3a3a3c) });
        p.text(pill.center(), Align2::CENTER_CENTER, crate::i18n::tr_s(kind.label()), theme::body(11.5), Tokens::text_strong());
        if pr.clicked() {
            use shapecraft_doc::VarKind as K;
            *kind = match *kind {
                K::Length => K::Angle,
                K::Angle => K::Number,
                K::Number => K::Length,
            };
        }
        let _ = ui.put(
            Rect::from_min_size(pos2(cv, y - 11.0), vec2(cr - cv - 50.0, 22.0)),
            egui::TextEdit::singleline(expr).hint_text(crate::i18n::tr("10 mm")).font(theme::body(12.5)),
        );
        let result = shapecraft_doc::expr::eval_as(expr, &vars, *kind, ws.session.doc.units.scale());
        let (text, col) = match result {
            Ok(v) => (
                match kind {
                    shapecraft_doc::VarKind::Length => shapecraft_doc::format_length(v, ws.session.doc.units),
                    shapecraft_doc::VarKind::Angle => format!("{}°", (v * 1e4).round() / 1e4),
                    shapecraft_doc::VarKind::Number => format!("{}", (v * 1e6).round() / 1e6),
                },
                Tokens::text(),
            ),
            Err(_) if expr.trim().is_empty() => (String::new(), Tokens::text_dim()),
            Err(_) => ("?".to_string(), Tokens::danger()),
        };
        p.text(pos2(cr - 40.0, y), Align2::LEFT_CENTER, text, theme::body(12.0), col);
        let x = Rect::from_center_size(pos2(r.right() - 22.0, y), vec2(18.0, 18.0));
        let xr = ui.interact(x, ui.scope_id().with(("var-del", i)), Sense::click());
        icons::paint(&p, x.shrink(3.0), Icon::Close, if xr.hovered() { Tokens::text() } else { Tokens::text_dim() });
        if xr.clicked() {
            remove = Some(i);
        }
        y += 34.0;
    }
    if let Some(i) = remove {
        rows.remove(i);
    }
    let add = Rect::from_min_size(pos2(cn, y - 12.0), vec2(130.0, 24.0));
    let add_resp = ui.interact(add, ui.scope_id().with("var-add"), Sense::click());
    icons::paint(&p, Rect::from_center_size(pos2(add.left() + 8.0, add.center().y), vec2(12.0, 12.0)), Icon::Plus, Tokens::icon_blue());
    p.text(
        pos2(add.left() + 20.0, add.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tr("Add Variable"),
        theme::body(12.5),
        if add_resp.hovered() { Tokens::text_strong() } else { Tokens::icon_blue() },
    );
    if add_resp.clicked() {
        let mut n = rows.len() + 1;
        while rows.iter().any(|(name, ..)| *name == format!("var{n}")) {
            n += 1;
        }
        rows.push((format!("var{n}"), "10 mm".into(), None, shapecraft_doc::VarKind::Length));
    }
    let cancel =
        button(ui, Rect::from_min_size(pos2(r.right() - 166.0, r.bottom() - 36.0), vec2(70.0, 20.0)), "Cancel", false, "var-cancel");
    let done = button(ui, Rect::from_min_size(pos2(r.right() - 86.0, r.bottom() - 36.0), vec2(70.0, 20.0)), "Done", true, "var-done");
    if cancel || close_on_escape(ui) {
        return;
    }
    if done {
        // Deleted rows first, then changed and new ones; stop at the first refusal so it can be fixed.
        let keep: Vec<String> = rows.iter().filter_map(|(_, _, o, _)| o.clone()).collect();
        let gone: Vec<String> = ws.session.doc.variables.iter().map(|v| v.name.clone()).filter(|n| !keep.contains(n)).collect();
        let mut ok = true;
        for name in gone {
            ok &= ws.run("delete_variable", serde_json::json!({ "name": name })).is_some();
        }
        for (name, expr, orig, kind) in &rows {
            if !ok {
                break;
            }
            let (name, expr) = (name.trim(), expr.trim());
            let doc = &ws.session.doc;
            let current = orig.as_ref().and_then(|o| doc.variables.iter().find(|v| v.name == *o)).map(|v| (shown_expr(doc, v), v.kind));
            let k = kind.label().to_lowercase();
            let value = stored_expr(doc, expr, &vars, *kind);
            match orig {
                Some(o) if o == name && current == Some((expr.to_string(), *kind)) => {}
                Some(o) => {
                    ok &= ws.run("set_variable", serde_json::json!({ "name": o, "value": value, "rename": name, "kind": k })).is_some()
                }
                None => ok &= ws.run("set_variable", serde_json::json!({ "name": name, "value": value, "kind": k })).is_some(),
            }
        }
        if ok {
            return;
        }
        // Keep the dialog open, now matching what was applied.
        let doc = &ws.session.doc;
        rows = doc
            .variables
            .iter()
            .map(|v| (v.name.clone(), shown_expr(doc, v), Some(v.name.clone()), v.kind))
            .chain(rows.into_iter().filter(|(n, ..)| !ws.session.doc.variables.iter().any(|v| v.name == n.trim())))
            .collect();
    }
    ws.variables_dialog = Some(rows);
}

pub(super) fn modals(ws: &mut Workspace, ui: &mut Ui, full: Rect) {
    use crate::motion::nested;
    nested(ui, "variables", ws.variables_dialog.is_some(), |ui| variables(ws, ui, full));
    nested(ui, "preferences", ws.prefs_open, |ui| preferences(ws, ui, full));
    nested(ui, "nav-presets", ws.nav_presets.is_some(), |ui| nav_presets(ws, ui, full));
}

/// Escape closes the window, and only the window: the key is used up, so the workspace behind (a sketch, a tool)
/// doesn't take the same press too.
fn close_on_escape(ui: &Ui) -> bool {
    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// The ? popover under the title bar: What's New, the manual (shortcuts, navigation) and command search.
pub(super) fn help(ws: &mut Workspace, ui: &mut Ui, full: Rect) {
    let w = 300.0;
    let r = Rect::from_min_size(pos2(full.right() - w - 8.0, full.top() + Tokens::TITLEBAR_H + 2.0), vec2(w, 318.0));
    let mut action = None;
    let shown = egui::Area::new(ui.scope_id().with("help-pop")).fixed_pos(r.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        let (r, _) = ui.allocate_exact_size(r.size(), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(r.translate(vec2(0.0, 4.0)), radius(12), Color32::from_black_alpha(70));
        p.rect_filled(r, radius(11), Tokens::banner());
        p.rect_stroke(r, radius(11), Stroke::new(1.0, Tokens::chip_border()), StrokeKind::Inside);
        let left = r.left() + 14.0;
        let mut y = r.top() + 22.0;
        p.text(pos2(left, y), Align2::LEFT_CENTER, crate::i18n::tr("Help"), theme::strong(14.0), Tokens::text_strong());
        y += 26.0;
        p.text(pos2(left, y), Align2::LEFT_CENTER, crate::i18n::tr("What's New?"), theme::body(12.0), Tokens::text_dim());
        y += 22.0;
        // The newest features, as the home screen's What's new cards name them.
        for e in crate::whats_new::ENTRIES.iter().take(3) {
            let chip = Rect::from_min_size(pos2(left, y - 8.0), vec2(40.0, 16.0));
            p.rect_filled(chip, radius(8), theme::c(0x48484b));
            p.text(chip.center(), Align2::CENTER_CENTER, e.version, theme::body(10.0), Tokens::text());
            p.text(pos2(chip.right() + 10.0, y), Align2::LEFT_CENTER, crate::i18n::tr_s(e.title), theme::body(11.5), Tokens::text_strong());
            y += 21.0;
        }
        y += 6.0;
        p.line_segment([pos2(left, y), pos2(r.right() - 14.0, y)], Stroke::new(1.0, Tokens::chip_border()));
        y += 18.0;
        p.text(pos2(left, y), Align2::LEFT_CENTER, crate::i18n::tr("Manual"), theme::body(12.0), Tokens::text_dim());
        y += 14.0;
        let tile_w = (w - 28.0 - 10.0) / 2.0;
        for (k, (label, glyph, act)) in
            [("Keyboard\nShortcuts", "⌘", UiAction::Shortcuts), ("Navigation\nPresets", "", UiAction::NavPresets)].into_iter().enumerate()
        {
            let t = Rect::from_min_size(pos2(left + k as f32 * (tile_w + 10.0), y), vec2(tile_w, 70.0));
            let resp = ui.interact(t, ui.scope_id().with(("help-tile", k)), Sense::click());
            p.rect_filled(t, radius(8), if resp.hovered() { theme::c(0x48484b) } else { theme::c(0x3a3a3d) });
            if glyph.is_empty() {
                mouse_glyph(&p, pos2(t.center().x, t.top() + 20.0), 0.55, None, false);
            } else {
                p.text(
                    pos2(t.center().x, t.top() + 20.0),
                    Align2::CENTER_CENTER,
                    theme::key_text(glyph),
                    theme::body(20.0),
                    Tokens::text_strong(),
                );
            }
            p.text(
                pos2(t.center().x, t.top() + 49.0),
                Align2::CENTER_CENTER,
                crate::i18n::tr_s(label),
                theme::body(11.5),
                Tokens::text_strong(),
            );
            if resp.clicked() {
                action = Some(act);
            }
        }
        y += 82.0;
        let search = Rect::from_min_size(pos2(left, y), vec2(w - 28.0, 30.0));
        let resp = ui.interact(search, ui.scope_id().with("help-search"), Sense::click());
        p.rect_filled(search, radius(7), if resp.hovered() { theme::c(0x48484b) } else { theme::c(0x3a3a3d) });
        icons::paint(
            &p,
            Rect::from_center_size(pos2(search.left() + 16.0, search.center().y), vec2(13.0, 13.0)),
            Icon::Search,
            Tokens::text(),
        );
        p.text(
            pos2(search.left() + 32.0, search.center().y),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Search Commands"),
            theme::body(12.0),
            Tokens::text_strong(),
        );
        if resp.clicked() {
            action = Some(UiAction::Search);
        }
        y += 46.0;
        let _ = y;
    });
    let outside = !ws.just_opened()
        && ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| !shown.response.rect.contains(p)));
    if let Some(a) = action {
        ws.help_open = false;
        ws.ui_action(a);
    } else if outside || close_on_escape(ui) {
        ws.help_open = false;
    }
}

/// A label on the left, right-aligned at the column, as the Preferences window lays its rows out.
/// The room a row's label has, left of its setting.
const LABEL_W: f32 = 150.0;

/// A row's label, ending at `col`. A long one (a translation) wraps rather than run out of the window.
fn row_label(p: &egui::Painter, col: f32, y: f32, text: &str) {
    let text = crate::i18n::tr_s(text);
    let g = p.layout_no_wrap(text.clone(), theme::body(12.5), Tokens::text_strong());
    if g.size().x <= LABEL_W + 16.0 {
        p.galley(pos2(col - 8.0 - g.size().x, y - g.size().y / 2.0), g, Tokens::text_strong());
        return;
    }
    let mut job = egui::text::LayoutJob::simple(text, theme::body(11.5), Tokens::text_strong(), LABEL_W);
    job.halign = egui::Align::Max;
    let g = p.layout_job(job);
    p.galley(pos2(col - 8.0, y - g.size().y / 2.0), g, Tokens::text_strong());
}

fn popup(ui: &mut Ui, at: Pos2, width: f32, id: &str, current: &mut String, options: &[&str]) {
    let names: Vec<String> = options.iter().map(|o| (*o).to_string()).collect();
    let now = names.iter().position(|n| n == current);
    // It grows to the right, away from its label.
    let shown = now.and_then(|i| names.get(i)).map(crate::i18n::tr_s).unwrap_or_default();
    let width = width.max(ui.painter().layout_no_wrap(shown, theme::body(12.0), Tokens::text_strong()).size().x + 32.0);
    if let Some(i) = super::popover::pill_select(ui, id, pos2(at.x + width, at.y), width, &names, now)
        && let Some(n) = names.get(i)
    {
        *current = n.clone();
    }
}

fn check(ui: &mut Ui, at: Pos2, id: &str, value: &mut bool, text: &str) {
    let p = ui.painter().clone();
    // A long text (a translation) gets smaller, then wraps, rather than run out of the window.
    let room = (ui.max_rect().center().x + 280.0 - 24.0 - at.x - 20.0).clamp(180.0, 360.0);
    let text = crate::i18n::tr_s(text);
    let mut g = p.layout_no_wrap(text.clone(), theme::body(12.5), Tokens::text_strong());
    if g.size().x > room {
        g = p.layout(text, theme::body(11.5), Tokens::text_strong(), room);
    }
    let hit = Rect::from_min_size(pos2(at.x, at.y - 9.0), vec2(22.0 + g.size().x, 18.0));
    let resp = ui.interact(hit, ui.scope_id().with(id), Sense::click());
    let bx = Rect::from_min_size(pos2(at.x, at.y - 7.0), vec2(14.0, 14.0));
    if *value {
        p.rect_filled(bx, radius(3), Tokens::accent());
        p.add(Shape::line(
            vec![bx.left_center() + vec2(3.0, 0.0), bx.center_bottom() + vec2(-1.0, -3.5), bx.right_top() + vec2(-3.0, 3.5)],
            Stroke::new(1.8, Color32::WHITE),
        ));
    } else {
        p.rect_filled(bx, radius(3), theme::c(0x58585c));
    }
    p.galley(pos2(at.x + 20.0, at.y - g.size().y / 2.0), g, Tokens::text_strong());
    if resp.clicked() {
        *value = !*value;
    }
}

fn small_button(ui: &mut Ui, at: Pos2, id: &str, text: &str) -> bool {
    let p = ui.painter().clone();
    let g = p.layout_no_wrap(crate::i18n::tr_s(text), theme::body(13.0), Tokens::text_strong());
    let r = Rect::from_min_size(pos2(at.x, at.y - 10.5), vec2(g.size().x + 22.0, 21.0));
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click());
    p.rect_filled(r, radius(5), if resp.hovered() { theme::c(0x68686c) } else { theme::c(0x58585c) });
    p.galley(pos2(r.left() + 11.0, at.y - g.size().y / 2.0), g, Tokens::text_strong());
    resp.clicked()
}

/// Where buttons in a row start so the last one ends at `right`, whatever their words come to in the language.
fn ends(ui: &Ui, right: f32, texts: &[&str]) -> Vec<f32> {
    let width = |t: &&str| ui.painter().layout_no_wrap(crate::i18n::tr_s(*t), theme::body(13.0), Tokens::text_strong()).size().x + 22.0;
    let mut x = right;
    let mut out: Vec<f32> = texts
        .iter()
        .rev()
        .map(|t| {
            x -= width(t);
            let at = x;
            x -= 8.0;
            at
        })
        .collect();
    out.reverse();
    out
}

/// Preferences (⌘,). General is as observed; ShapeCraft, Tablet, Plugins and Sync are ours (no Account tab: there are
/// no accounts). Changes apply at once and are saved by the app.
fn preferences(ws: &mut Workspace, ui: &mut Ui, full: Rect) {
    let mut s = ws.settings.clone();
    let glass = ws.glass();
    let out = window(ui, full, &mut ws.prefs_tab, &mut s, true, &mut ws.prefs_picks, glass);
    if s != ws.settings {
        ws.settings = s;
    }
    if out.customize {
        ws.ui_action(UiAction::Shortcuts);
    }
    if out.presets {
        ws.ui_action(UiAction::NavPresets);
    }
    if out.report {
        ws.prefs_open = false;
        ws.report_problem = true;
    }
    if out.done && ws.nav_presets.is_none() {
        ws.prefs_open = false;
    }
}

/// What a frame of the Preferences window asked for.
pub(crate) struct PrefsOut {
    pub done: bool,
    pub customize: bool,
    pub presets: bool,
    /// Advanced's Report a Problem…: the window closes and the report sheet opens.
    pub report: bool,
}

/// The Preferences window itself, with no Workspace behind it, so the projects screen can show it too.
/// `shortcuts` is false where the Keyboard Shortcuts window can't open (projects screen). `glass` is the blurred view
/// behind it: with Rendering Quality on High the window is frosted glass over the model.
pub(crate) fn window(
    ui: &mut Ui,
    full: Rect,
    tab: &mut usize,
    s: &mut Settings,
    shortcuts: bool,
    picks: &mut SyncPicks,
    glass: Option<(egui::TextureId, Rect)>,
) -> PrefsOut {
    if full.height() >= PREFS_H + 2.0 * PREFS_MARGIN {
        return window_in(ui, full, tab, s, shortcuts, picks, glass);
    }
    // A short screen (a phone held sideways): the whole window scrolls, so every setting and Done stay in reach.
    let mut out = PrefsOut { done: false, customize: false, presets: false, report: false };
    ui.painter().rect_filled(full, 0.0, Color32::from_black_alpha(90));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(full));
    egui::ScrollArea::vertical().id_salt("prefs-scroll").auto_shrink([false, false]).show(&mut child, |ui| {
        let (tall, _) = ui.allocate_exact_size(vec2(full.width(), PREFS_H + 2.0 * PREFS_MARGIN), Sense::hover());
        out = window_in(ui, tall, tab, s, shortcuts, picks, None);
    });
    out
}

/// The window: 800 × 680, a 240 pt list of pages on the left, the page
/// on the right in grouped cards of 40 pt rows, Done in a 60 pt footer.
const PREFS_W: f32 = 800.0;
const PREFS_H: f32 = 680.0;
const PREFS_MARGIN: f32 = 12.0;
const SIDE_W: f32 = 240.0;
const FOOT_H: f32 = 60.0;
/// The old pages (ShapeCraft, Tablet, Plugins, Sync, Advanced) were laid out for a 560 pt window whose content
/// started 92 pt down; they scroll inside the page area at that size.
const OLD_PAGE_H: f32 = 930.0;

/// The pages in the list: (tab index, name), under their group headings; the indices stay as before (scripts,
/// plugins and `ui.toggle` open a page by number).
const GROUPS: &[(&str, &[(usize, &str)])] = &[
    ("Application", &[(0, "General"), (1, "User Interface"), (2, "Input"), (3, "Graphics"), (6, "Tablet")]),
    ("Files & Sync", &[(4, "Import"), (8, "Sync")]),
    ("Add-ons", &[(7, "Plugins")]),
    ("ShapeCraft", &[(5, "ShapeCraft"), (9, "Advanced")]),
];

/// What the search box finds on each page, besides its name.
const PAGE_WORDS: &[(usize, &str)] = &[
    (
        0,
        "language start recents projects sketches fillet chamfer history move rotate arrow tutorials version smooth edges picked face offset extrude select button plane view click leave",
    ),
    (1, "theme dark light menu button labels icon size accent color circular annotations radius diameter animations lines points thicker"),
    (
        2,
        "single key action hotkeys command search keyboard shortcuts navigation presets input device mouse trackpad zoom scroll orbit spacemouse 3d mouse 3dconnexion speed invert horizon selection extension shift tutorial clicks",
    ),
    (3, "rendering quality tessellation coarser moving level of detail"),
    (4, "import advanced"),
    (5, "graphics gpu metal vulkan opengl kernel"),
    (6, "tablet ipad iphone pen pencil browser touch"),
    (7, "plugins generative render"),
    (8, "sync cloud icloud dropbox drive onedrive work folder backup"),
    (9, "advanced kernel arris occt report problem log"),
];

fn tile_color(tab: usize) -> Color32 {
    theme::fixed(match tab {
        0 | 9 => 0x8e8e93,
        4 | 8 => 0x30b74a,
        5 => 0xf08a24,
        7 => 0x9a5cf0,
        _ => 0x2e68ff,
    })
}

/// A page's little square icon: a white glyph on its colour, 16 pt.
fn tile(p: &egui::Painter, c: Pos2, tab: usize, alpha: f32) {
    let r = Rect::from_center_size(c, vec2(16.0, 16.0));
    p.rect_filled(r, radius(4), tile_color(tab).gamma_multiply(alpha));
    let w = Color32::WHITE.gamma_multiply(alpha);
    let s = Stroke::new(1.1, w);
    let g = r.shrink(3.5);
    match tab {
        // User Interface: a window with a sidebar.
        1 => {
            p.rect_stroke(g, radius(1), s, StrokeKind::Inside);
            p.line_segment([pos2(g.left() + 3.2, g.top()), pos2(g.left() + 3.2, g.bottom())], s);
        }
        // Input: a mouse.
        2 => {
            let m = Rect::from_center_size(c, vec2(6.0, 9.5));
            p.rect_stroke(m, radius(3), s, StrokeKind::Inside);
            p.line_segment([pos2(c.x, m.top() + 1.5), pos2(c.x, m.top() + 3.5)], s);
        }
        // Graphics: a screen on a stand.
        3 => {
            let m = Rect::from_min_max(pos2(g.left(), g.top() + 0.5), pos2(g.right(), g.bottom() - 2.5));
            p.rect_stroke(m, radius(1), s, StrokeKind::Inside);
            p.line_segment([pos2(c.x - 2.0, g.bottom()), pos2(c.x + 2.0, g.bottom())], s);
        }
        _ => {
            let icon = match tab {
                0 => Icon::Gear,
                4 => Icon::Import,
                5 => Icon::Primitives,
                6 => Icon::Tablet,
                7 => Icon::Insert,
                8 => Icon::Cloud,
                _ => Icon::Construct,
            };
            icons::paint(p, r.shrink(2.5), icon, w);
        }
    }
}

fn window_in(
    ui: &mut Ui,
    full: Rect,
    tab: &mut usize,
    s: &mut Settings,
    shortcuts: bool,
    picks: &mut SyncPicks,
    glass: Option<(egui::TextureId, Rect)>,
) -> PrefsOut {
    let p = ui.painter().clone();
    p.rect_filled(full, 0.0, Color32::from_black_alpha(90));
    // Narrow screens shrink the window (and its list) to fit.
    let w = PREFS_W.min(full.width() - 2.0 * PREFS_MARGIN);
    let side_w = SIDE_W.min(w * 0.34);
    // It moves when dragged by any part that isn't a control, and stays where it was put while the app runs.
    let at_key = egui::Id::unique("prefs-window-offset");
    let offset: egui::Vec2 = ui.ctx().data(|d| d.get_temp(at_key)).unwrap_or_default();
    let home = Rect::from_center_size(full.center(), vec2(w, PREFS_H));
    let keep_in = |o: egui::Vec2| {
        let room = ((full.size() - home.size()) / 2.0).max(egui::Vec2::ZERO);
        vec2(o.x.clamp(-room.x, room.x), o.y.clamp(-room.y, room.y))
    };
    let r = home.translate(keep_in(offset));
    // Not on touch screens: there it stays put, so a slow tap on a page or switch is never taken for a drag.
    if !crate::tablet::touch_ui() {
        let grab = ui.interact(r, ui.scope_id().with("prefs-move"), Sense::drag());
        if grab.dragged() {
            // Read the drag before taking the data lock: drag_delta() reads the context too, and inside data_mut
            // that deadlocks (every click on the page list hung the app).
            let moved = keep_in(offset + grab.drag_delta());
            ui.ctx().data_mut(|d| d.insert_temp(at_key, moved));
        }
        if grab.hovered() && ui.input(|i| i.pointer.primary_down()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }
    let rad = radius(12);
    p.add(egui::epaint::Shadow { offset: [0, 10], blur: 40, spread: 0, color: Color32::from_black_alpha(120) }.as_shape(r, rad));
    let side = Rect::from_min_max(r.min, pos2(r.left() + side_w, r.bottom() - FOOT_H));
    let pane = Rect::from_min_max(pos2(side.right() + 1.0, r.top()), pos2(r.right(), r.bottom() - FOOT_H));
    let glassy = glass.filter(|(_, v)| v.width() > 1.0 && v.height() > 1.0 && s.rendering_quality == "High");
    // Frosted: the blurred view shows through, tinted so the text stays easy to read.
    let (side_fill, pane_fill, card_fill, card_rim, sel_fill) = match glassy {
        Some((tex, view)) => {
            let uv = Rect::from_min_max(
                pos2((r.left() - view.left()) / view.width(), (r.top() - view.top()) / view.height()),
                pos2((r.right() - view.left()) / view.width(), (r.bottom() - view.top()) / view.height()),
            );
            p.add(egui::epaint::RectShape::filled(r, rad, Color32::WHITE).with_texture(tex, uv));
            let dark = !theme::is_light();
            (
                if dark { Color32::from_rgba_unmultiplied(30, 31, 36, 150) } else { Color32::from_rgba_unmultiplied(236, 236, 240, 170) },
                if dark { Color32::from_rgba_unmultiplied(22, 23, 27, 185) } else { Color32::from_rgba_unmultiplied(246, 246, 248, 200) },
                if dark { Color32::from_white_alpha(10) } else { Color32::from_white_alpha(120) },
                if dark { Color32::from_white_alpha(22) } else { Color32::from_black_alpha(18) },
                if dark { Color32::from_white_alpha(34) } else { Color32::from_black_alpha(22) },
            )
        }
        None => (theme::c(0x2b2a2a), theme::c(0x1e1e1e), theme::c(0x212121), theme::c(0x262626), Tokens::accent()),
    };
    p.rect_filled(r, rad, pane_fill);
    p.rect_filled(side, egui::CornerRadius { nw: 12, ne: 0, sw: 0, se: 0 }, side_fill);
    p.line_segment(
        [pos2(side.right() + 0.5, r.top()), pos2(side.right() + 0.5, side.bottom())],
        Stroke::new(1.0, Color32::from_black_alpha(200)),
    );
    p.line_segment([pos2(r.left(), side.bottom() + 0.5), pos2(r.right(), side.bottom() + 0.5)], Stroke::new(1.0, theme::c(0x343434)));
    // Touch screens: a round ✕ in the top corner closes it, as on iPad.
    let closed = crate::tablet::touch_ui() && {
        let c = pos2(r.right() - 26.0, r.top() + 26.0);
        let resp = ui.interact(Rect::from_center_size(c, vec2(43.0, 44.0)), ui.scope_id().with("prefs-close"), Sense::click());
        p.circle_filled(c, 15.0, if resp.hovered() { theme::c(0x4a4a4c) } else { theme::c(0x3a3a3c) });
        p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], Stroke::new(2.0, theme::c(0xb0b0b4)));
        p.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], Stroke::new(2.0, theme::c(0xb0b0b4)));
        resp.clicked()
    };
    // The list: a search box, then the pages under their headings.
    let query_key = egui::Id::unique("prefs-search");
    let mut query: String = ui.ctx().data(|d| d.get_temp(query_key)).unwrap_or_default();
    let field = Rect::from_min_size(side.min + vec2(10.0, 10.0), vec2(side_w - 20.0, 28.0));
    p.rect_filled(field, radius(7), if glassy.is_some() { Color32::from_black_alpha(60) } else { theme::c(0x1f1f1f) });
    p.rect_stroke(field, radius(7), Stroke::new(1.0, card_rim), StrokeKind::Inside);
    icons::paint(
        &p,
        Rect::from_center_size(pos2(field.left() + 15.0, field.center().y), vec2(13.0, 13.0)),
        Icon::Search,
        Tokens::text_dim(),
    );
    let edit = egui::TextEdit::singleline(&mut query)
        .frame(egui::Frame::NONE)
        .hint_text(crate::i18n::tr("Search settings"))
        .font(theme::body(13.0))
        .align(egui::Align2::LEFT_CENTER);
    ui.put(Rect::from_min_max(pos2(field.left() + 28.0, field.top()), pos2(field.right() - 6.0, field.bottom())), edit);
    let q = query.trim().to_lowercase();
    let matches = |k: usize, name: &str| {
        q.is_empty()
            || crate::i18n::tr_s(name).to_lowercase().contains(&q)
            || PAGE_WORDS.iter().any(|(t, words)| *t == k && words.contains(q.as_str()))
    };
    let mut y = field.bottom() + 10.0;
    let mut shown = Vec::new();
    let mut lit_at = None;
    for (heading, pages) in GROUPS {
        let pages: Vec<_> = pages.iter().filter(|(k, name)| matches(*k, name)).collect();
        if pages.is_empty() {
            continue;
        }
        p.text(
            pos2(side.left() + 20.0, y + 11.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr_s(*heading).to_uppercase(),
            theme::strong(10.5),
            Tokens::text_faint(),
        );
        y += 24.0;
        for (k, _) in pages {
            let row = Rect::from_min_size(pos2(side.left() + 10.0, y), vec2(side_w - 20.0, 32.0));
            shown.push(*k);
            if *k == *tab {
                lit_at = Some(row.top());
            }
            let resp = ui.interact(row, ui.scope_id().with(("pref-tab", *k)), Sense::click());
            if resp.clicked() {
                *tab = *k;
            }
            if resp.hovered() && *k != *tab {
                p.rect_filled(row, radius(6), Color32::from_white_alpha(8));
            }
            y += 32.0;
        }
        y += 6.0;
    }
    // A search that leaves the page off the list opens the first page it found.
    if !q.is_empty()
        && !shown.contains(tab)
        && let Some(first) = shown.first()
    {
        *tab = *first;
    }
    ui.ctx().data_mut(|d| d.insert_temp(query_key, query.clone()));
    // The highlight glides to a newly picked page (crate::motion); names and tiles go over it.
    if let Some(top) = lit_at {
        let at = crate::motion::tween(ui.ctx(), "prefs-tab", top - r.top(), 0.2);
        let row = Rect::from_min_size(pos2(side.left() + 10.0, r.top() + at), vec2(side_w - 20.0, 32.0));
        p.rect_filled(row, radius(6), sel_fill);
        if glassy.is_some() {
            p.rect_stroke(row, radius(6), Stroke::new(1.0, Color32::from_white_alpha(40)), StrokeKind::Inside);
        }
    }
    let mut y = field.bottom() + 10.0;
    for (heading, pages) in GROUPS {
        let pages: Vec<_> = pages.iter().filter(|(k, name)| matches(*k, name)).collect();
        if pages.is_empty() {
            continue;
        }
        let _ = heading;
        y += 24.0;
        for (k, name) in pages {
            let c = pos2(side.left() + 31.0, y + 16.0);
            tile(&p, c, *k, 1.0);
            let col = if *k == *tab && glassy.is_none() { Color32::WHITE } else { Tokens::text_strong() };
            let g = super::drawings::fit_text(&p, &crate::i18n::tr_s(*name), 13.0, side_w - 66.0, col);
            p.galley(pos2(side.left() + 46.0, c.y - g.size().y / 2.0), g, col);
            y += 32.0;
        }
        y += 6.0;
    }
    if shown.is_empty() {
        p.text(
            pos2(side.center().x, field.bottom() + 40.0),
            Align2::CENTER_CENTER,
            crate::i18n::tr("No results"),
            theme::body(12.0),
            Tokens::text_dim(),
        );
    }
    // The page: its name, then its settings.
    let name = GROUPS.iter().flat_map(|g| g.1.iter()).find(|(k, _)| k == tab).map_or("General", |(_, n)| *n);
    let (mut customize, mut presets, mut report) = (false, false, false);
    let page = crate::motion::swap_begin(ui);
    p.text(
        pos2(pane.left() + 30.0, r.top() + 30.0),
        Align2::LEFT_CENTER,
        crate::i18n::tr_s(name),
        theme::strong(15.0),
        Tokens::text_strong(),
    );
    let body = Rect::from_min_max(pos2(pane.left(), r.top() + 48.0), pane.max);
    let look = CardLook { fill: card_fill, rim: card_rim };
    match *tab {
        0 | 2 => {
            // Longer than the window: General's own switches, and Input with a 3D mouse's settings in it.
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
            let key = egui::Id::unique(("prefs-height", *tab));
            let tall: f32 = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(body.height());
            egui::ScrollArea::vertical().id_salt(("prefs-page", *tab)).auto_shrink([false, false]).show(&mut child, |ui| {
                let (page, _) = ui.allocate_exact_size(vec2(body.width(), tall), Sense::hover());
                let end;
                (customize, presets, end) = card_pages(ui, page, s, shortcuts, *tab, look);
                ui.ctx().data_mut(|d| d.insert_temp(key, end - page.top()));
            });
        }
        1 | 3 | 4 => (customize, presets, _) = card_pages(ui, body, s, shortcuts, *tab, look),
        _ => {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
            egui::ScrollArea::vertical().id_salt(("prefs-page", *tab)).auto_shrink([false, false]).show(&mut child, |ui| {
                let (room, _) = ui.allocate_exact_size(vec2(body.width(), OLD_PAGE_H - 92.0 + 8.0), Sense::hover());
                // The old page's own rect: its first row lands 8 pt under the page name.
                let old = Rect::from_min_size(room.min - vec2(0.0, 84.0), vec2(body.width(), OLD_PAGE_H));
                match *tab {
                    5 => shapecraft_tab(ui, old, s),
                    6 => tablet_tab(ui, old, s),
                    7 => plugins_tab(ui, old),
                    8 => sync_tab(ui, old, s, picks),
                    _ => report = advanced_tab(ui, old, s),
                }
            });
        }
    }
    crate::motion::swap_end(ui, "prefs-tab", page, *tab as u64);
    // The rim: a dark edge with a faint light line inside; brighter on glass.
    p.rect_stroke(r, rad, Stroke::new(1.0, Color32::from_black_alpha(230)), StrokeKind::Outside);
    p.rect_stroke(
        r,
        rad,
        Stroke::new(1.0, if glassy.is_some() { Color32::from_white_alpha(46) } else { theme::c(0x4b4b4b) }),
        StrokeKind::Inside,
    );
    let done_r = Rect::from_min_size(pos2(r.right() - 68.0, r.bottom() - FOOT_H / 2.0 - 10.0), vec2(52.0, 20.0));
    if glassy.is_some() {
        p.add(
            egui::epaint::Shadow { offset: [0, 0], blur: 14, spread: 0, color: Tokens::accent().gamma_multiply(0.55) }
                .as_shape(done_r, radius(6)),
        );
    }
    let done = button(ui, done_r, "Done", true, "pref-done");
    PrefsOut { done: done || closed || close_on_escape(ui), customize, presets, report }
}

#[derive(Clone, Copy)]
struct CardLook {
    fill: Color32,
    rim: Color32,
}

/// Grouped rows for the pages: optional small headings, and cards of 40 pt rows with the
/// name on the left and the control on the right.
struct Cards {
    left: f32,
    right: f32,
    y: f32,
    look: CardLook,
    open: Option<(egui::layers::ShapeIdx, f32)>,
    rows: usize,
}

impl Cards {
    fn new(body: Rect, look: CardLook) -> Self {
        Cards { left: body.left() + 19.0, right: body.right() - 16.0, y: body.top() + 1.0, look, open: None, rows: 0 }
    }

    fn heading(&mut self, p: &egui::Painter, text: &str) {
        self.y += 2.0;
        p.text(
            pos2(self.left + 11.0, self.y + 13.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr_s(text),
            theme::strong(13.0),
            Tokens::text_strong(),
        );
        self.y += 28.0;
    }

    fn begin(&mut self, p: &egui::Painter) {
        self.open = Some((p.add(Shape::Noop), self.y));
        self.rows = 0;
    }

    /// A row; returns its middle height. `detail` is a line or two of grey text under the name.
    fn row(&mut self, p: &egui::Painter, name: &str, detail: Option<&str>, control_w: f32) -> f32 {
        if self.open.is_none() {
            self.begin(p);
        }
        if self.rows > 0 {
            p.line_segment([pos2(self.left, self.y), pos2(self.right, self.y)], Stroke::new(1.0, theme::c(0x373737)));
        }
        self.rows += 1;
        let name = p.layout_no_wrap(crate::i18n::tr_s(name), theme::body(13.0), Tokens::text_strong());
        let h = match detail {
            None => 41.0,
            Some(d) => {
                let room = (self.right - self.left - 22.0 - control_w - 16.0).max(120.0);
                let g = p.layout(crate::i18n::tr_s(d), theme::body(10.5), Tokens::text_dim(), room);
                let h = (name.size().y + g.size().y + 16.0).max(41.0);
                let top = self.y + (h - name.size().y - g.size().y) / 2.0;
                p.galley(pos2(self.left + 11.0, top + name.size().y), g, Tokens::text_dim());
                p.galley(pos2(self.left + 11.0, top), name, Tokens::text_strong());
                self.y += h;
                return self.y - h / 2.0;
            }
        };
        let c = self.y + h / 2.0;
        p.galley(pos2(self.left + 11.0, c - name.size().y / 2.0), name, Tokens::text_strong());
        self.y += h;
        c
    }

    /// A row of grey text only (a note at a card's end).
    fn note(&mut self, p: &egui::Painter, text: &str) {
        if self.rows > 0 {
            p.line_segment([pos2(self.left, self.y), pos2(self.right, self.y)], Stroke::new(1.0, theme::c(0x373737)));
        }
        self.rows += 1;
        p.text(pos2(self.left + 11.0, self.y + 20.5), Align2::LEFT_CENTER, crate::i18n::tr_s(text), theme::body(11.5), Tokens::text_dim());
        self.y += 41.0;
    }

    fn end(&mut self, p: &egui::Painter) {
        if let Some((idx, top)) = self.open.take() {
            let r = Rect::from_min_max(pos2(self.left, top), pos2(self.right, self.y));
            p.set(idx, egui::epaint::RectShape::new(r, radius(7), self.look.fill, Stroke::new(1.0, self.look.rim), StrokeKind::Inside));
            self.y += 9.0;
        }
    }

    /// Where controls end: the card's right edge less its padding.
    fn ctl(&self) -> f32 {
        self.right - 10.0
    }
}

/// How wide a card row's pop-up comes out for its shown choice (it grows to fit the language's words).
fn pill_w(p: &egui::Painter, current: &str, min: f32) -> f32 {
    (p.layout_no_wrap(crate::i18n::tr_s(current), theme::body(13.0), Tokens::text_strong()).size().x + 32.0).max(min)
}

/// A pop-up at the right of a card row.
fn pick(ui: &mut Ui, right: f32, y: f32, width: f32, id: &str, current: &mut String, options: &[&str]) {
    let names: Vec<String> = options.iter().map(|o| (*o).to_string()).collect();
    let now = names.iter().position(|n| n == current);
    if let Some(i) = super::popover::pill_select(ui, id, pos2(right, y), width, &names, now)
        && let Some(n) = names.get(i)
    {
        *current = n.clone();
    }
}

/// A push button at the right of a card row.
fn push(ui: &mut Ui, right: f32, y: f32, id: &str, text: &str) -> bool {
    let x = ends(ui, right, &[text]).first().copied().unwrap_or(right);
    small_button(ui, pos2(x, y), id, text)
}

/// A switch at the right of a card row.
fn toggle(ui: &Ui, right: f32, y: f32, id: &str, on: &mut bool) {
    crate::report::switch(ui, right, y, (id, 0), on);
}

/// A radio row: the name, and a line of detail under it. Disabled rows are shown but can't be picked.
fn radio(ui: &mut Ui, at: Pos2, id: &str, on: bool, enabled: bool, name: &str, detail: &str) -> bool {
    let p = ui.painter().clone();
    let hit = Rect::from_min_size(pos2(at.x, at.y - 10.0), vec2(320.0, 34.0));
    let resp = ui.interact(hit, ui.scope_id().with(id), if enabled { Sense::click() } else { Sense::hover() });
    let dot = pos2(at.x + 7.0, at.y);
    let (fill, text) = if enabled { (theme::c(0x58585c), Tokens::text_strong()) } else { (theme::c(0x3a3a3c), Tokens::text_faint()) };
    p.circle_filled(dot, 7.0, if on { Tokens::accent() } else { fill });
    if on {
        p.circle_filled(dot, 2.5, Color32::WHITE);
    }
    p.text(
        pos2(at.x + 22.0, at.y),
        Align2::LEFT_CENTER,
        if name == "Metal" { name } else { crate::i18n::tr(name) },
        theme::body(12.5),
        text,
    );
    let dim = if enabled { Tokens::text_dim() } else { Tokens::text_faint() };
    p.text(pos2(at.x + 22.0, at.y + 15.0), Align2::LEFT_CENTER, crate::i18n::tr_s(detail), theme::body(10.0), dim);
    enabled && resp.clicked()
}

/// What each graphics choice would use here, and whether it can be picked.
fn graphics_row(status: &graphics::Status, choice: &str, gpu: &str) -> (bool, String) {
    let mut on_path = status.found.iter().filter(|f| f.path == choice);
    let found = on_path.clone().find(|f| f.name == gpu).or_else(|| on_path.next());
    let warning = match choice {
        graphics::CPU => " · slower, works almost anywhere",
        graphics::OPENGL => " · older GPUs, some effects may be off",
        _ => "",
    };
    match (choice, found) {
        (graphics::AUTOMATIC, _) if !status.skipped.is_empty() => {
            (true, crate::i18n::tr_s(format!("Recommended: the best path this computer has, except {}", status.skipped.join(", "))))
        }
        (graphics::AUTOMATIC, _) => (true, "Recommended: the best path this computer has".to_string()),
        (_, None) if status.skipped.contains(&choice) => {
            (true, crate::i18n::tr("Crashed ShapeCraft at start · pick it to try again").to_string())
        }
        (_, None) if status.unchecked(choice) => {
            (true, format!("{}{}", crate::i18n::tr("Not checked in this run"), crate::i18n::tr(warning)))
        }
        (_, Some(f)) => (true, format!("{}{}", f.name, crate::i18n::tr(warning))),
        (_, None) => (false, "Not available on this computer".to_string()),
    }
}

/// Everything ShapeCraft adds that the reference doesn't have.
fn shapecraft_tab(ui: &mut Ui, r: Rect, s: &mut Settings) {
    let p = ui.painter().clone();
    let col = r.left() + 170.0;
    let sep = |y: f32| p.line_segment([pos2(r.left() + 20.0, y), pos2(r.right() - 20.0, y)], Stroke::new(1.0, Tokens::chip_border()));
    let mut y = r.top() + 92.0;
    p.text(
        pos2(r.center().x, y),
        Align2::CENTER_CENTER,
        crate::i18n::tr("Options you'll only find in ShapeCraft."),
        theme::body(11.0),
        Tokens::text_dim(),
    );
    y += 22.0;
    sep(y);
    y += 24.0;
    row_label(&p, col, y, "Graphics:");
    let status = graphics::status();
    for choice in graphics::choices() {
        let (enabled, detail) = graphics_row(&status, choice, &s.gpu);
        if radio(ui, pos2(col, y), &format!("pref-gfx-{choice}"), s.graphics == *choice, enabled, choice, &detail) {
            if status.skipped.contains(choice) {
                graphics::try_again(choice);
            }
            s.graphics = (*choice).to_string();
        }
        y += 38.0;
    }
    // Only worth a row on a machine with more than one.
    let gpus = status.gpus();
    if gpus.len() > 1 {
        y += 6.0;
        row_label(&p, col, y, "GPU:");
        let names: Vec<&str> = std::iter::once(graphics::BEST_GPU).chain(gpus.iter().map(String::as_str)).collect();
        popup(ui, pos2(col, y), 280.0, "pref-gpu", &mut s.gpu, &names);
        y += 30.0;
    }
    if let Some(a) = &status.active {
        p.text(
            pos2(col, y - 4.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr_s(format!("In use: {} ({})", a.path, a.name)),
            theme::body(10.0),
            Tokens::text_dim(),
        );
        y += 16.0;
    }
    if !status.choice.is_empty() && (s.graphics != status.choice || s.gpu != status.gpu) {
        p.text(
            pos2(col, y - 4.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Restart ShapeCraft to apply."),
            theme::body(10.0),
            Tokens::text_strong(),
        );
        y += 16.0;
    }
    y += 6.0;
    sep(y);
    y += 24.0;
    row_label(&p, col, y, "Orbit:");
    check(ui, pos2(col, y), "pref-orbit-x", &mut s.orbit_invert_x, "Invert X");
    check(ui, pos2(col + 110.0, y), "pref-orbit-y", &mut s.orbit_invert_y, "Invert Y");
    y += 30.0;
    row_label(&p, col, y, "Pan:");
    check(ui, pos2(col, y), "pref-pan-x", &mut s.pan_invert_x, "Invert X");
    check(ui, pos2(col + 110.0, y), "pref-pan-y", &mut s.pan_invert_y, "Invert Y");
    y += 24.0;
    sep(y);
    y += 24.0;
    row_label(&p, col, y, "Extras:");
    check(ui, pos2(col, y), "pref-extras", &mut s.extras, "ShapeCraft Extras");
    p.text(
        pos2(col, y + 18.0),
        Align2::LEFT_CENTER,
        crate::i18n::tr("Tool options beyond the .shapr format, like a Two-Sided extrude"),
        theme::body(10.0),
        Tokens::text_dim(),
    );
    y += 30.0;
    sep(y);
    y += 24.0;
    // The classic left-column ✓ / ✕ for those used to earlier versions of the reference.
    row_label(&p, col, y, "Done / Cancel Buttons:");
    popup(ui, pos2(col, y), 140.0, "pref-confirm", &mut s.confirm_buttons, &["Bottom of View", "Toolbar", "Both"]);
    y += 26.0;
    sep(y);
    y += 24.0;
    y += crate::updates::prefs_section(ui, col, y, s, |p, y, t| row_label(p, col, y, t));
    row_label(&p, col, y, "When Closing:");
    popup(ui, pos2(col, y), 140.0, "pref-upd-close", &mut s.update_on_close, &crate::updates::ON_CLOSE);
    p.text(pos2(col + 150.0, y), Align2::LEFT_CENTER, crate::i18n::tr("with an update downloaded"), theme::body(10.5), Tokens::text_dim());
}

/// How many of the engine's modeling checks (crates/engine/src/tests) pass on the pure-Rust kernel, out of all of
/// them: `SHAPECRAFT_TEST_KERNEL=rust cargo test -p shapecraft-engine`. Kept current when the kernel grows.
pub(crate) const RUST_KERNEL_CHECKS: (u32, u32) = (194, 215);

/// Settings for those who want to look under the hood: which geometry kernel models, why someone would pick either,
/// and how close Arris is. True when its Report a Problem… button was clicked.
fn advanced_tab(ui: &mut Ui, r: Rect, s: &mut Settings) -> bool {
    let p = ui.painter().clone();
    let (left, right) = (r.left() + 24.0, r.right() - 24.0);
    let mut y = r.top() + 88.0;
    p.text(pos2(left, y), Align2::LEFT_TOP, crate::i18n::tr_s("Geometry Kernel"), theme::strong(15.0), Tokens::text_strong());
    let running = crate::settings::RUNNING_KERNEL.get().copied().unwrap_or("occt");
    if s.kernel != running {
        p.text(
            pos2(right, y + 2.0),
            Align2::RIGHT_TOP,
            crate::i18n::tr_s("Restart ShapeCraft to apply"),
            theme::strong(12.0),
            Tokens::accent(),
        );
    }
    p.text(
        pos2(left, y + 21.0),
        Align2::LEFT_TOP,
        crate::i18n::tr_s("The engine under every shape you make. Both open source; restart to switch."),
        theme::body(11.5),
        Tokens::text_dim(),
    );
    y += 46.0;
    let (pass, all) = RUST_KERNEL_CHECKS;
    let arris_status = format!("In testing: {pass} of {all} modeling checks pass");
    let cards = [
        KernelCard {
            key: "occt",
            name: "Open CASCADE",
            status: "Recommended for real work",
            reasons: &[
                "Every tool and option, nothing greyed out",
                "Decades of industrial use behind it",
                "The kernel every release is checked on",
            ],
        },
        KernelCard {
            key: "rust",
            name: "Arris (Rust)",
            status: &arris_status,
            reasons: &[
                "Pure Rust: no C++ underneath to crash",
                "Small and portable: the road to the browser",
                "Ours to fix: your report becomes a test",
            ],
        },
    ];
    let gap = 12.0;
    let w = (right - left - gap) / 2.0;
    let mut tallest: f32 = 0.0;
    for (i, card) in cards.iter().enumerate() {
        let x = left + i as f32 * (w + gap);
        let h = kernel_card(ui, Rect::from_min_size(pos2(x, y), vec2(w, 0.0)), card, s);
        tallest = tallest.max(h);
    }
    y += tallest + 12.0;
    // Why a second kernel at all (and, while trying Arris, where its projects live).
    let mut why = "Why a choice? No single point of failure: if one kernel stalls, breaks or changes course, ShapeCraft \
                   carries on with the other. And no one library decides what ShapeCraft can become."
        .to_string();
    if running == "rust" {
        why.push_str(" Arris keeps its projects in a folder of their own, so your Open CASCADE work stays put.");
    }
    let g = p.layout(crate::i18n::tr_s(why), theme::body(11.0), Tokens::text_dim(), right - left);
    let gh = g.size().y;
    p.galley(pos2(left, y), g, Tokens::text_dim());
    y += gh + 14.0;
    p.line_segment([pos2(r.left() + 20.0, y), pos2(r.right() - 20.0, y)], Stroke::new(1.0, Tokens::chip_border()));
    arris_parity(ui, r, y + 18.0)
}

/// One kernel on the Advanced tab: what it is, where it stands, and what it's the better pick for.
struct KernelCard<'a> {
    key: &'static str,
    name: &'static str,
    status: &'a str,
    reasons: &'static [&'static str],
}

/// A kernel as a card that picks it when clicked (the whole card is the radio button). `at` gives the top-left and
/// width; returns the card's height.
fn kernel_card(ui: &mut Ui, at: Rect, card: &KernelCard, s: &mut Settings) -> f32 {
    let p = ui.painter().clone();
    let on = s.kernel == card.key;
    let pad = 14.0;
    let inner = at.width() - 2.0 * pad;
    let reasons: Vec<_> =
        card.reasons.iter().map(|t| p.layout(crate::i18n::tr_s(t), theme::body(11.0), Tokens::text_strong(), inner - 14.0)).collect();
    let status = p.layout(crate::i18n::tr_s(card.status), theme::body(10.5), Tokens::text_dim(), inner - 22.0);
    let head = 16.0 + status.size().y + 12.0;
    let body: f32 = reasons.iter().map(|g| g.size().y + 5.0).sum();
    let rect = Rect::from_min_size(at.min, vec2(at.width(), pad + head + 14.0 + body + pad - 5.0));
    let resp = ui.interact(rect, ui.scope_id().with(("pref-kernel", card.key)), Sense::click());
    if resp.clicked() {
        s.kernel = card.key.to_string();
    }
    let (fill, border) = if on {
        (Tokens::accent().gamma_multiply(0.10), Tokens::accent().gamma_multiply(0.8))
    } else if resp.hovered() {
        (Tokens::chip_hover(), Tokens::chip_border())
    } else {
        (Tokens::chip(), Tokens::chip_border())
    };
    p.rect(rect, radius(8), fill, Stroke::new(1.0, border), StrokeKind::Inside);
    // Radio dot, name, status.
    let (x, mut y) = (rect.left() + pad, rect.top() + pad);
    let dot = pos2(x + 7.0, y + 8.0);
    p.circle_filled(dot, 7.0, if on { Tokens::accent() } else { theme::c(0x58585c) });
    if on {
        p.circle_filled(dot, 2.5, Color32::WHITE);
    }
    p.text(pos2(x + 22.0, y + 8.0), Align2::LEFT_CENTER, crate::i18n::tr_s(card.name), theme::strong(13.0), Tokens::text_strong());
    y += 18.0;
    p.galley(pos2(x + 22.0, y), status, Tokens::text_dim());
    y = rect.top() + pad + head;
    p.text(pos2(x, y), Align2::LEFT_TOP, crate::i18n::tr_s("PICK IT FOR"), theme::strong(9.5), Tokens::text_faint());
    y += 14.0;
    for g in reasons {
        let gh = g.size().y;
        p.circle_filled(pos2(x + 3.0, y + 7.0), 2.0, Tokens::accent());
        p.galley(pos2(x + 14.0, y), g, Tokens::text_strong());
        y += gh + 5.0;
    }
    if !on {
        resp.on_hover_text(crate::i18n::tr("Click to pick this kernel (takes effect after a restart)"));
    }
    rect.height()
}

/// How close Arris is to Open CASCADE, from its own table ([`shapecraft_kernel::Kernel::support`]): a score and a
/// bar, every feature as a chip (✓ the same, ~ with limits, ✕ not yet; hover for why), and a way to help.
/// True when Report a Problem… was clicked.
fn arris_parity(ui: &mut Ui, r: Rect, mut y: f32) -> bool {
    use shapecraft_kernel::{Feature, Support};
    let Ok(rust) = shapecraft_kernels::make("rust") else { return false };
    let p = ui.painter().clone();
    let (left, right) = (r.left() + 24.0, r.right() - 24.0);
    let support: Vec<(Feature, Support)> = Feature::ALL.into_iter().map(|f| (f, rust.support(f))).collect();
    let full = support.iter().filter(|(_, s)| *s == Support::Full).count();
    let limited = support.iter().filter(|(_, s)| matches!(s, Support::Limited(_))).count();
    let missing = support.len() - full - limited;
    let total = support.len().max(1) as f32;
    // A feature with limits counts half.
    let score = (full as f32 + 0.5 * limited as f32) / total;

    // Heading and score.
    p.text(pos2(left, y), Align2::LEFT_TOP, crate::i18n::tr_s("Arris parity"), theme::strong(15.0), Tokens::text_strong());
    p.text(
        pos2(left, y + 21.0),
        Align2::LEFT_TOP,
        crate::i18n::tr_s("How close our Rust kernel is to Open CASCADE"),
        theme::body(11.5),
        Tokens::text_dim(),
    );
    p.text(
        pos2(right, y - 4.0),
        Align2::RIGHT_TOP,
        crate::i18n::tr_s(format!("{:.0}%", score * 100.0)),
        theme::strong(28.0),
        Tokens::text_strong(),
    );
    y += 46.0;

    // The bar: green for the same, amber (at half) for with limits.
    let bar = Rect::from_min_max(pos2(left, y), pos2(right, y + 8.0));
    p.rect_filled(bar, radius(4), Tokens::field());
    let w = bar.width();
    let green_end = bar.left() + w * full as f32 / total;
    let amber_end = bar.left() + w * score;
    let r4 = 4;
    if amber_end > green_end {
        let cr = egui::CornerRadius { nw: 0, sw: 0, ne: r4, se: r4 };
        p.rect_filled(Rect::from_min_max(pos2(green_end - 1.0, bar.top()), pos2(amber_end, bar.bottom())), cr, Tokens::partial());
    }
    let cr = egui::CornerRadius { nw: r4, sw: r4, ne: 0, se: 0 };
    p.rect_filled(Rect::from_min_max(bar.min, pos2(green_end, bar.bottom())), cr, Tokens::good());
    y += 22.0;

    // Legend, and the engine's checks on the right.
    let mut x = left;
    for (n, what, color) in
        [(full, "match", Tokens::good()), (limited, "with limits", Tokens::partial()), (missing, "not yet", Tokens::danger())]
    {
        p.circle_filled(pos2(x + 4.0, y), 4.0, color);
        let g = p.layout_no_wrap(crate::i18n::tr_s(format!("{n} {what}")), theme::body(11.5), Tokens::text_dim());
        let gw = g.size().x;
        p.galley(pos2(x + 13.0, y - g.size().y / 2.0), g, Tokens::text_dim());
        x += 13.0 + gw + 16.0;
    }
    let (pass, all) = RUST_KERNEL_CHECKS;
    p.text(
        pos2(right, y),
        Align2::RIGHT_CENTER,
        crate::i18n::tr_s(format!("{pass} of {all} modeling checks pass")),
        theme::body(11.5),
        Tokens::text_dim(),
    );
    y += 22.0;

    // Every feature as a chip, in the order the app goes through them.
    // (Smaller where the names in the language take more rows than there's room for.)
    let chip_w = |f: &shapecraft_kernel::Feature, size: f32| {
        40.0 + p.layout_no_wrap(crate::i18n::tr_s(f.label()), theme::body(size), Tokens::text()).size().x
    };
    let rows = |size: f32, gap: f32| {
        support.iter().fold((1, left), |(n, x), (f, _)| {
            let w = chip_w(f, size);
            if x + w > right && x > left { (n + 1, left + w + gap) } else { (n, x + w + gap) }
        })
    };
    let (h, gap, size) = if rows(12.0, 6.0).0 > 8 { (22.0, 4.0, 10.5) } else { (26.0, 6.0, 12.0) };
    let mut x = left;
    for (i, (f, s)) in support.iter().enumerate() {
        let (color, text, tip) = match s {
            Support::Full => (Tokens::good(), Tokens::text_strong(), "The same as Open CASCADE".to_string()),
            Support::Limited(why) => (Tokens::partial(), Tokens::text_strong(), format!("Works, with limits: {why}")),
            Support::Missing => (Tokens::danger(), Tokens::text_dim(), "Not yet: needs Open CASCADE for now".to_string()),
        };
        let g = p.layout_no_wrap(crate::i18n::tr_s(f.label()), theme::body(size), text);
        let cw = 10.0 + 12.0 + 7.0 + g.size().x + 11.0;
        if x + cw > right && x > left {
            x = left;
            y += h + gap;
        }
        let chip = Rect::from_min_size(pos2(x, y), vec2(cw, h));
        let resp = ui.interact(chip, ui.scope_id().with(("arris-chip", i)), Sense::hover());
        let fill = if resp.hovered() { Tokens::chip_hover() } else { Tokens::chip() };
        p.rect(chip, radius(6), fill, Stroke::new(1.0, color.gamma_multiply(0.35)), egui::StrokeKind::Inside);
        status_mark(&p, pos2(chip.left() + 16.0, chip.center().y), s, color);
        p.galley(pos2(chip.left() + 29.0, chip.center().y - g.size().y / 2.0), g, text);
        resp.on_hover_text(crate::i18n::tr_s(tip));
        x += cw + gap;
    }
    y += h + 18.0;

    // How to help: the words on the left, the button on the right, so the card stays short.
    let body = "Switch to Arris above and model the way you always do. When something is refused, comes out wrong \
                or feels slow, send it in: every report becomes a test, and every test moves this bar.";
    let bw = 150.0;
    let g = p.layout(crate::i18n::tr_s(body), theme::body(11.0), Tokens::text_dim(), right - left - 32.0 - bw - 16.0);
    let gh = g.size().y;
    let card = Rect::from_min_max(pos2(left, y), pos2(right, y + 14.0 + 20.0 + gh + 14.0));
    p.rect(
        card,
        radius(8),
        Tokens::accent().gamma_multiply(0.10),
        Stroke::new(1.0, Tokens::accent().gamma_multiply(0.45)),
        egui::StrokeKind::Inside,
    );
    p.text(
        pos2(left + 16.0, y + 14.0),
        Align2::LEFT_TOP,
        crate::i18n::tr_s("Help Arris get to 100%"),
        theme::strong(13.0),
        Tokens::text_strong(),
    );
    p.galley(pos2(left + 16.0, y + 34.0), g, Tokens::text_dim());
    let b = Rect::from_center_size(pos2(right - 16.0 - bw / 2.0, card.center().y), vec2(bw, 24.0));
    button(ui, b, "Report a Problem…", true, "arris-report")
}

/// ✓, ~ or ✕ centred on `c`, in `color`.
fn status_mark(p: &egui::Painter, c: Pos2, s: &shapecraft_kernel::Support, color: Color32) {
    use shapecraft_kernel::Support;
    p.circle_filled(c, 7.0, color.gamma_multiply(0.18));
    let st = Stroke::new(1.6, color);
    match s {
        Support::Full => {
            p.line(vec![c + vec2(-3.2, 0.2), c + vec2(-0.9, 2.5), c + vec2(3.4, -2.4)], st);
        }
        Support::Limited(_) => {
            p.line_segment([c + vec2(-3.0, 0.0), c + vec2(3.0, 0.0)], st);
        }
        Support::Missing => {
            p.line_segment([c + vec2(-2.6, -2.6), c + vec2(2.6, 2.6)], st);
            p.line_segment([c + vec2(-2.6, 2.6), c + vec2(2.6, -2.6)], st);
        }
    }
}

/// Tablet access is early: said plainly so nobody takes it for finished.
const IN_TESTING: &str = "In testing: an early look, not finished. Rough edges are expected.";

/// Serving ShapeCraft to a browser on the network (see `crate::tablet`): the switch, where to point the tablet (with a
/// QR code for its camera), and who's connected.
fn tablet_tab(ui: &mut Ui, r: Rect, s: &mut Settings) {
    let p = ui.painter().clone();
    let col = r.left() + 170.0;
    let sep = |y: f32| p.line_segment([pos2(r.left() + 20.0, y), pos2(r.right() - 20.0, y)], Stroke::new(1.0, Tokens::chip_border()));
    let mut y = r.top() + 92.0;
    p.text(
        pos2(r.center().x, y),
        Align2::CENTER_CENTER,
        crate::i18n::tr("Use ShapeCraft on an iPad, iPhone or another computer, in its browser."),
        theme::body(11.0),
        Tokens::text_dim(),
    );
    y += 18.0;
    p.text(pos2(r.center().x, y), Align2::CENTER_CENTER, crate::i18n::tr_s(IN_TESTING), theme::body(11.0), Tokens::accent());
    y += 22.0;
    sep(y);
    y += 24.0;
    // How the pen draws, wherever there is one (a browser on a tablet, an Android tablet).
    row_label(&p, col, y, "Pen:");
    check(ui, pos2(col, y), "pref-pen-circles", &mut s.pen_circles, "A quick round stroke with Line draws a circle");
    y += 22.0;
    check(ui, pos2(col, y), "pref-pen-arcs", &mut s.pen_arcs, "A quick back and forth with Line switches to an arc, and back");
    y += 22.0;
    check(ui, pos2(col, y), "pref-pen-hold", &mut s.pen_hold_menu, "Hold still, then lift, for more options (like a right-click)");
    y += 22.0;
    check(ui, pos2(col, y), "pref-plane-squares", &mut s.touch_plane_squares, "Show the plane squares when starting a sketch");
    y += 22.0;
    sep(y);
    y += 24.0;
    if crate::tablet::on_tablet() {
        p.text(
            pos2(r.center().x, y + 10.0),
            Align2::CENTER_CENTER,
            crate::i18n::tr("You're using ShapeCraft from a browser."),
            theme::body(12.5),
            Tokens::text_strong(),
        );
        p.text(
            pos2(r.center().x, y + 30.0),
            Align2::CENTER_CENTER,
            crate::i18n::tr("Turn tablet access on or off on the computer that runs it."),
            theme::body(11.0),
            Tokens::text_dim(),
        );
        p.text(pos2(r.center().x, y + 50.0), Align2::CENTER_CENTER, crate::i18n::tr_s(IN_TESTING), theme::body(11.0), Tokens::accent());
        return;
    }
    row_label(&p, col, y, "Tablet Access:");
    check(ui, pos2(col, y), "pref-tablet-on", &mut s.tablet_serve, "Serve ShapeCraft to browsers");
    y += 26.0;
    row_label(&p, col, y, "Reachable From:");
    let mut reach = if s.tablet_network { "This Network" } else { "This Computer Only" }.to_string();
    popup(ui, pos2(col, y), 170.0, "pref-tablet-net", &mut reach, &["This Network", "This Computer Only"]);
    s.tablet_network = reach == "This Network";
    y += 28.0;
    row_label(&p, col, y, "Port:");
    let ports = ["8780", "8781", "8782", "8790", "8080"];
    let mut port = s.tablet_port.to_string();
    let mut names: Vec<&str> = ports.to_vec();
    if !ports.contains(&port.as_str()) {
        names.insert(0, port.as_str());
    }
    let names: Vec<String> = names.iter().map(|n| (*n).to_string()).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    popup(ui, pos2(col, y), 90.0, "pref-tablet-port", &mut port, &refs);
    if let Ok(n) = port.parse() {
        s.tablet_port = n;
    }
    y += 22.0;
    sep(y);
    y += 22.0;
    let status = crate::tablet::status();
    let Some(st) = status.filter(|_| s.tablet_serve) else {
        let lines = [
            "Turn it on, then open the address it shows in Safari on your iPad,",
            "or scan the code with its camera. Add it to the Home Screen to use",
            "it full screen, like an app. Your projects stay on this computer.",
        ];
        for l in lines {
            p.text(pos2(col - 120.0, y), Align2::LEFT_CENTER, crate::i18n::tr_s(l), theme::body(11.0), Tokens::text_dim());
            y += 16.0;
        }
        return;
    };
    if let Some(e) = &st.error {
        p.text(pos2(col - 120.0, y), Align2::LEFT_CENTER, crate::i18n::tr_s(e), theme::body(11.0), Tokens::text_strong());
        y += 20.0;
    }
    let Some(url) = st.urls.first().cloned() else {
        p.text(pos2(col - 120.0, y), Align2::LEFT_CENTER, crate::i18n::tr("Starting…"), theme::body(11.0), Tokens::text_dim());
        return;
    };
    // The code a tablet's camera opens, the first address under it, the others below.
    let qr_side = 176.0;
    let qr = Rect::from_min_size(pos2(r.center().x - qr_side / 2.0, y), vec2(qr_side, qr_side));
    qr_code(&p, qr, &url);
    y = qr.bottom() + 18.0;
    for (i, u) in st.urls.iter().enumerate() {
        let font = if i == 0 { theme::strong(12.0) } else { theme::body(11.5) };
        let resp = ui.interact(
            Rect::from_center_size(pos2(r.center().x, y), vec2(r.width() - 40.0, 16.0)),
            ui.scope_id().with(("tablet-url", i)),
            Sense::click(),
        );
        if resp.clicked() {
            ui.ctx().copy_text(u.clone());
        }
        p.text(pos2(r.center().x, y), Align2::CENTER_CENTER, u, font, if i == 0 { Tokens::text_strong() } else { Tokens::text_dim() });
        y += 18.0;
    }
    p.text(
        pos2(r.center().x, y),
        Align2::CENTER_CENTER,
        crate::i18n::tr("Click an address to copy it."),
        theme::body(10.0),
        Tokens::text_faint(),
    );
    y += 24.0;
    let who = if st.clients.is_empty() { "No browser connected".to_string() } else { format!("Connected: {}", st.clients.join(", ")) };
    p.text(pos2(r.center().x, y), Align2::CENTER_CENTER, who, theme::body(11.5), Tokens::text_strong());
    y += 26.0;
    if small_button(ui, pos2(r.center().x - 60.0, y), "pref-tablet-key", "New Pairing Key") {
        // Devices paired with the old key have to scan again; the host restarts with the new one.
        s.tablet_key = crate::tablet::new_token();
    }
}

/// A QR code for `text`, black on white with its quiet zone, filling `r`.
fn qr_code(p: &egui::Painter, r: Rect, text: &str) {
    let Ok(code) = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M) else { return };
    let n = code.width();
    let colors = code.to_colors();
    p.rect_filled(r, radius(8), Color32::WHITE);
    let quiet = 3.0;
    let cell = r.width() / (n as f32 + 2.0 * quiet);
    let o = r.min + vec2(quiet * cell, quiet * cell);
    for (i, c) in colors.iter().enumerate() {
        if *c == qrcode::Color::Dark {
            let (x, y) = ((i % n) as f32, (i / n) as f32);
            // A hair over a cell, so neighbours join without seams.
            p.rect_filled(Rect::from_min_size(o + vec2(x * cell, y * cell), vec2(cell + 0.35, cell + 0.35)), 0.0, Color32::BLACK);
        }
    }
}

/// Preferences ▸ Plugins: installed plugins and their settings, and Browse (see `crate::plugins`).
fn plugins_tab(ui: &mut Ui, r: Rect) {
    crate::plugins::prefs_tab(ui, r);
}

/// Preferences ▸ Sync: the cloud storage apps on this computer (see `crate::cloud`). ShapeCraft saves into their
/// folders and they do the syncing; this shows which are set up, which locations the projects screen lists, any
/// folders added by hand, and where new projects go.
/// The Sync tab's Work Folder and backup folders being asked for: their dialogs are open while the window keeps
/// answering, so their buttons wait and their answers land here.
#[derive(Default)]
pub struct SyncPicks {
    work: crate::dialogs::Pick,
    backup: crate::dialogs::Pick,
}

fn sync_tab(ui: &mut Ui, r: Rect, s: &mut Settings, picks: &mut SyncPicks) {
    use crate::backup::{self, Target};
    use crate::cloud::{self, State};
    let p = ui.painter().clone();
    let sep = |y: f32| p.line_segment([pos2(r.left() + 20.0, y), pos2(r.right() - 20.0, y)], Stroke::new(1.0, Tokens::chip_border()));
    let heading = |y: f32, text: &str| {
        p.text(pos2(r.left() + 28.0, y), Align2::LEFT_CENTER, crate::i18n::tr_s(text), theme::strong(11.0), Tokens::text_faint())
    };
    // One line of small grey text, cut short with … when it doesn't fit.
    let detail = |ui: &mut Ui, at: Pos2, text: String, width: f32, color: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(crate::i18n::tr_s(&text), theme::body(10.5), color);
        job.wrap = egui::text::TextWrapping { max_width: width, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        let g = ui.fonts_mut(|f| f.layout_job(job));
        ui.painter().galley(at, g, color);
    };
    let detector = cloud::detector();
    let found = detector.found();
    if found.is_none() && !detector.busy() {
        let ctx = ui.ctx().clone();
        detector.refresh(move || ctx.request_repaint());
    }
    let mut y = r.top() + 92.0;
    for line in [
        "Projects save to your Work Folder as you go. Backups keep a copy",
        "in your cloud storage, a NAS or another drive, kept up to date.",
    ] {
        p.text(pos2(r.center().x, y), Align2::CENTER_CENTER, crate::i18n::tr_s(line), theme::body(11.0), Tokens::text_dim());
        y += 16.0;
    }
    y += 6.0;
    sep(y);
    y += 24.0;
    if crate::tablet::on_tablet() {
        p.text(
            pos2(r.center().x, y + 10.0),
            Align2::CENTER_CENTER,
            crate::i18n::tr("Set up the Work Folder and backups on the computer that runs ShapeCraft."),
            theme::body(12.0),
            Tokens::text_strong(),
        );
        return;
    }
    let left = r.left() + 40.0;
    let right = r.right() - 30.0;
    let found = found.unwrap_or_default();

    // The Work Folder: where autosave writes. Usually on this computer; a network folder works, more slowly.
    heading(y, "WORK FOLDER");
    y += 24.0;
    let work = backup::work().unwrap_or_else(|| {
        if s.work_folder.is_empty() { crate::app::Options::default_root() } else { std::path::PathBuf::from(&s.work_folder) }
    });
    icons::paint(&p, Rect::from_center_size(pos2(left - 12.0, y), vec2(15.0, 15.0)), Icon::Folder, Tokens::icon_blue());
    let name = work.file_name().map_or_else(|| work.display().to_string(), |n| n.to_string_lossy().into_owned());
    p.text(pos2(left + 4.0, y), Align2::LEFT_CENTER, crate::i18n::tr_s(name), theme::strong(12.5), Tokens::text_strong());
    detail(ui, pos2(left + 4.0, y + 9.0), crate::landing::shorten_home(&work), right - left - 150.0, Tokens::text_dim());
    let pending_id = ui.scope_id().with("sync-work-pending");
    let mut pending: Option<std::path::PathBuf> = ui.data(|d| d.get_temp(pending_id)).flatten();
    if picks.work.is_open() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
    }
    if let Some(Some(dir)) = picks.work.taken()
        && dir != work
    {
        pending = Some(dir);
    }
    let at = ends(ui, right, &["Change…", "Show"]);
    if small_button(ui, pos2(at[0], y + 2.0), "sync-work-change", "Change…") && !picks.work.is_open() {
        let work = work.clone();
        picks.work.start(move || crate::dialogs::FileDialog::new().set_title("Choose your Work Folder").set_directory(&work).pick_folder());
    }
    if small_button(ui, pos2(at[1], y + 2.0), "sync-work-show", "Show") {
        crate::landing::reveal(&work);
    }
    y += 34.0;
    // Where it is says something worth knowing: synced by a cloud app already, or across the network.
    let in_cloud = found.ready().find(|c| work.starts_with(&c.root)).map(|c| c.provider);
    let documents = found.documents_synced_by.filter(|_| dirs::document_dir().is_some_and(|d| work.starts_with(d)));
    let note = if let Some(by) = in_cloud {
        Some(format!(
            "In {}: every computer that uses this folder has the same projects and Recents. You're warned before opening a project \
             that's open on another computer.",
            by.name()
        ))
    } else if let Some(by) = documents {
        Some(format!("{} syncs this folder too. Projects open fastest when it keeps them downloaded on this computer.", by.name()))
    } else if on_network(&work) {
        Some("A network folder: saving waits on the network, and projects can't open while it's away.".to_string())
    } else {
        None
    };
    if let Some(n) = note {
        let g = p.layout(crate::i18n::tr_s(n), theme::body(10.5), Tokens::text_dim(), right - left);
        let h = g.size().y;
        p.galley(pos2(left + 4.0, y - 8.0), g, Tokens::text_dim());
        y += h + 6.0;
    }
    if let Some(to) = pending.clone() {
        let ask = format!("Bring your projects to {}?", crate::landing::shorten_home(&to));
        detail(ui, pos2(left + 4.0, y - 6.0), ask, right - left - 250.0, Tokens::accent());
        let at = ends(ui, right, &["Move Them", "Leave Them", "Cancel"]);
        if small_button(ui, pos2(at[0], y + 2.0), "sync-work-move", "Move Them") {
            backup::request_switch(to.clone(), true);
            pending = None;
        } else if small_button(ui, pos2(at[1], y + 2.0), "sync-work-leave", "Leave Them") {
            backup::request_switch(to.clone(), false);
            pending = None;
        } else if small_button(ui, pos2(at[2], y + 2.0), "sync-work-cancel", "Cancel") {
            pending = None;
        }
        y += 30.0;
    } else {
        let note = backup::note();
        if !note.is_empty() {
            detail(ui, pos2(left + 4.0, y - 8.0), note, right - left, Tokens::accent());
            y += 18.0;
        }
    }
    ui.data_mut(|d| d.insert_temp(pending_id, pending));
    y += 4.0;
    sep(y);
    y += 24.0;

    // The backups, first first: the first is brought up to date first, and is where Restore looks first.
    heading(y, &crate::i18n::tr("Backups").to_uppercase());
    y += 24.0;
    let jobs = backup::backups();
    let mut action: Option<(usize, i32)> = None;
    if s.backups.is_empty() {
        detail(ui, pos2(left + 4.0, y - 6.0), "None yet. Add one below.".into(), right - left, Tokens::text_dim());
        y += 26.0;
    }
    for (k, b) in s.backups.iter().enumerate() {
        let t = Target::parse(b);
        let root = t.root(&found);
        p.text(
            pos2(left - 26.0, y),
            Align2::CENTER_CENTER,
            crate::i18n::tr_s(format!("{}", k + 1)),
            theme::strong(11.0),
            Tokens::text_faint(),
        );
        let icon = if t.is_cloud() { Icon::Cloud } else { Icon::Folder };
        icons::paint(&p, Rect::from_center_size(pos2(left - 6.0, y), vec2(15.0, 15.0)), icon, Tokens::icon_blue());
        p.text(pos2(left + 8.0, y), Align2::LEFT_CENTER, crate::i18n::tr_s(t.label(&found)), theme::strong(12.5), Tokens::text_strong());
        let st = jobs.status(b);
        let (line, col) = match (&root, &st) {
            (None, _) if detector.busy() => ("Looking for it…".to_string(), Tokens::text_dim()),
            (None, _) => ("Its app isn't signed in on this computer.".to_string(), Tokens::danger()),
            (_, backup::Status { busy: Some((d, n)), .. }) if *n > 0 => (format!("Backing up… {d} of {n}"), Tokens::accent()),
            (_, backup::Status { busy: Some(_), .. }) => ("Backing up…".to_string(), Tokens::accent()),
            (_, backup::Status { problem: Some(e), .. }) => (e.clone(), Tokens::danger()),
            (Some(_), backup::Status { done: Some(t), .. }) => (format!("Up to date · backed up {}", backup::ago(*t)), Tokens::text_dim()),
            (Some(root), _) => (crate::landing::shorten_home(&backup::dest(root, s.backup_per_computer)), Tokens::text_dim()),
        };
        detail(ui, pos2(left + 8.0, y + 9.0), line, right - left - 200.0, col);
        let at = ends(ui, right, &["Up", "Down", "Remove"]);
        if k > 0 && small_button(ui, pos2(at[0], y + 2.0), &format!("sync-up-{k}"), "Up") {
            action = Some((k, -1));
        }
        if k + 1 < s.backups.len() && small_button(ui, pos2(at[1], y + 2.0), &format!("sync-down-{k}"), "Down") {
            action = Some((k, 1));
        }
        if small_button(ui, pos2(at[2], y + 2.0), &format!("sync-remove-{k}"), "Remove") {
            action = Some((k, 0));
        }
        y += 44.0;
    }
    match action {
        Some((k, 0)) => {
            s.backups.remove(k);
        }
        Some((k, d)) => s.backups.swap(k, (k as i32 + d) as usize),
        None => {}
    }
    if jobs.busy() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    // Add: each signed-in cloud not in the list yet, or any folder (a NAS share, another drive).
    let adding_id = ui.scope_id().with("sync-adding");
    let mut adding: bool = ui.data(|d| d.get_temp(adding_id)).unwrap_or(false);
    if small_button(ui, pos2(left - 20.0, y - 4.0), "sync-add", if adding { "Done Adding" } else { "Add Backup…" }) {
        adding = !adding;
    }
    if !s.backups.is_empty() && small_button(ui, pos2(ends(ui, right, &["Back Up Now"])[0], y - 4.0), "sync-now", "Back Up Now") {
        jobs.now();
    }
    y += 26.0;
    if adding {
        let mut x = left - 20.0;
        let free: Vec<(String, String)> = found.ready().filter(|c| !s.backups.contains(&c.key())).map(|c| (c.key(), c.label())).collect();
        for (key, label) in free {
            let text = format!("+ {label}");
            let w = p.layout_no_wrap(crate::i18n::tr_s(text.clone()), theme::body(12.0), Tokens::text_strong()).size().x + 26.0;
            if x + w > right {
                x = left - 20.0;
                y += 26.0;
            }
            if small_button(ui, pos2(x, y), &format!("sync-add-{key}"), &text) {
                s.backups.push(key);
            }
            x += w;
        }
        if x + 150.0 > right {
            x = left - 20.0;
            y += 26.0;
        }
        if picks.backup.is_open() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
        }
        if let Some(Some(dir)) = picks.backup.taken() {
            let setting = Target::Folder(dir.clone()).setting();
            if dir.starts_with(&work) || work.starts_with(&dir) {
                backup::set_note("A backup can't be inside the Work Folder (or hold it).".into());
            } else if !s.backups.contains(&setting) {
                s.backups.push(setting);
            }
        }
        if small_button(ui, pos2(x, y), "sync-add-folder", "+ Folder or NAS…") && !picks.backup.is_open() {
            picks.backup.start(|| crate::dialogs::FileDialog::new().set_title("Choose a folder to back up to").pick_folder());
        }
        y += 28.0;
    }
    ui.data_mut(|d| d.insert_temp(adding_id, adding));
    // When, how far back, and whose: how the backups are made.
    let col = r.left() + 210.0;
    row_label(&p, col, y, "Back Up:");
    let whens = ["When I Save, Close or Quit", "After Every Change"];
    let mut when = whens[s.backup_after_change as usize].to_string();
    popup(ui, pos2(col, y), 220.0, "pref-sync-when", &mut when, &whens);
    s.backup_after_change = when == whens[1];
    y += 28.0;
    row_label(&p, col, y, "Keep Older Versions:");
    let keeps = ["Off", "5", "10", "25", "50"];
    let mut keep = if s.backup_versions == 0 { "Off".to_string() } else { s.backup_versions.to_string() };
    if !keeps.contains(&keep.as_str()) {
        keep = "10".into();
    }
    popup(ui, pos2(col, y), 80.0, "pref-sync-keep", &mut keep, &keeps);
    s.backup_versions = keep.parse().unwrap_or(0);
    y += 28.0;
    check(ui, pos2(col, y), "pref-sync-per-pc", &mut s.backup_per_computer, "A Folder for Each Computer");
    y += 16.0;
    let why = if s.backup_per_computer {
        format!("This computer backs up into ShapeCraft Backups/{}.", backup::computer_name())
    } else {
        "Computers sharing a Work Folder share one backup too.".to_string()
    };
    detail(ui, pos2(col + 22.0, y - 4.0), why, right - col - 22.0, Tokens::text_dim());
    y += 18.0;
    sep(y);
    y += 24.0;

    // What's on this computer: each cloud storage app and whether it can take a backup.
    heading(y, "CLOUD STORAGE ON THIS COMPUTER");
    y += 22.0;
    if found.clouds.is_empty() {
        p.text(pos2(left + 4.0, y), Align2::LEFT_CENTER, crate::i18n::tr("Looking…"), theme::body(12.0), Tokens::text_dim());
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        return;
    }
    let mut refresh = false;
    for (k, c) in found.clouds.iter().enumerate() {
        let ready = c.state == State::Ready;
        icons::paint(
            &p,
            Rect::from_center_size(pos2(left - 12.0, y), vec2(15.0, 15.0)),
            Icon::Cloud,
            if ready { Tokens::icon_blue() } else { Tokens::text_faint() },
        );
        p.text(
            pos2(left + 4.0, y),
            Align2::LEFT_CENTER,
            crate::i18n::tr_s(c.label()),
            theme::strong(12.0),
            if ready { Tokens::text_strong() } else { Tokens::text() },
        );
        let text = match c.state {
            State::Ready => crate::landing::shorten_home(&c.root),
            State::NotSignedIn if c.provider == cloud::Provider::ICloud && cfg!(target_os = "macos") => {
                "Turn on iCloud Drive in System Settings ▸ Apple Account ▸ iCloud.".to_string()
            }
            State::NotSignedIn => format!("Installed. Open {} and sign in.", c.provider.name()),
            State::NotInstalled => "Not on this computer.".to_string(),
            State::Unsupported => "No official app for Linux. Its folder from rclone or Insync can be added as a folder.".to_string(),
        };
        detail(ui, pos2(left + 4.0, y + 8.0), text, right - left - 250.0, Tokens::text_dim());
        let id = format!("sync-cloud-{k}");
        match c.state {
            State::Ready if work.starts_with(&c.root) => tag(&p, right, y, "Work Folder"),
            State::Ready => {
                if s.backups.contains(&c.key()) {
                    tag(&p, right, y, "Backing Up");
                } else if small_button(ui, pos2(ends(ui, right, &["Back Up Here"])[0], y + 2.0), &id, "Back Up Here") {
                    s.backups.push(c.key());
                }
                // Same projects on every computer: the Work Folder in this app's folder.
                if small_button(ui, pos2(ends(ui, right, &["Work Here", "Back Up Here"])[0], y + 2.0), &format!("{id}-work"), "Work Here") {
                    s.backups.retain(|b| *b != c.key());
                    let to = c.root.join("ShapeCraft");
                    ui.data_mut(|d| d.insert_temp(pending_id, Some(to)));
                }
            }
            State::NotInstalled => {
                let label = format!("Get {}", c.provider.name());
                let w = p.layout_no_wrap(crate::i18n::tr_s(label.clone()), theme::body(12.0), Tokens::text_strong()).size().x + 18.0;
                if small_button(ui, pos2(right - w, y + 2.0), &id, &label) {
                    crate::landing::open_link(c.provider.download_url());
                }
            }
            State::NotSignedIn => {
                if small_button(ui, pos2(ends(ui, right, &["Check Again"])[0], y + 2.0), &id, "Check Again") {
                    refresh = true;
                }
            }
            // A tag, not a button: there's nothing to get for this system.
            State::Unsupported => tag(&p, right, y, "Not Supported"),
        }
        y += 34.0;
    }
    if small_button(ui, pos2(ends(ui, right, &["Check Again"])[0], y - 2.0), "sync-refresh", "Check Again") {
        refresh = true;
    }
    if refresh && !detector.busy() {
        let ctx = ui.ctx().clone();
        detector.refresh(move || ctx.request_repaint());
    }
}

/// A small outlined label at the right of a row ("Not Supported", "Backing Up").
fn tag(p: &egui::Painter, right: f32, y: f32, text: &str) {
    let g = p.layout_no_wrap(crate::i18n::tr_s(text), theme::body(11.0), Tokens::text_dim());
    let r = Rect::from_min_size(pos2(right - g.size().x - 16.0, y - 7.0), vec2(g.size().x + 16.0, 20.0));
    p.rect_stroke(r, 10.0, Stroke::new(1.0, Tokens::text_dim().gamma_multiply(0.5)), egui::StrokeKind::Inside);
    p.galley(pos2(r.left() + 8.0, r.center().y - g.size().y / 2.0), g, Tokens::text_dim());
}

/// Whether a folder is on another computer (a mounted share, a \\server\share path, an SMB/NFS mount).
fn on_network(dir: &std::path::Path) -> bool {
    let s = dir.to_string_lossy();
    if s.starts_with(r"\\") || s.starts_with("//") {
        return true;
    }
    #[cfg(target_os = "macos")]
    {
        // Mounted shares sit in /Volumes; local drives there say so in their mount table entry.
        if let Ok(out) = std::process::Command::new("/sbin/mount").output() {
            let text = String::from_utf8_lossy(&out.stdout);
            return text.lines().any(|l| {
                let Some((_, rest)) = l.split_once(" on ") else { return false };
                let Some((point, kind)) = rest.split_once(" (") else { return false };
                point != "/" && dir.starts_with(point) && ["smbfs", "nfs", "afpfs", "webdav"].iter().any(|k| kind.starts_with(k))
            });
        }
    }
    #[cfg(target_os = "linux")]
    if let Ok(text) = std::fs::read_to_string("/proc/mounts") {
        return text.lines().any(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            f.len() > 2 && f[1] != "/" && dir.starts_with(f[1]) && ["cifs", "smb3", "nfs", "nfs4", "sshfs", "fuse.sshfs"].contains(&f[2])
        });
    }
    false
}

/// The General, User Interface, Input, Graphics and Import pages (`section` 0-4) in grouped cards;
/// ShapeCraft's own switches get a card of their own under the others. Returns whether Keyboard Shortcuts or
/// Navigation Presets was pressed, and where the page ends.
fn card_pages(ui: &mut Ui, body: Rect, s: &mut Settings, shortcuts: bool, section: usize, look: CardLook) -> (bool, bool, f32) {
    let p = ui.painter().clone();
    let mut c = Cards::new(body, look);
    let x = c.ctl();
    let (mut customize, mut presets) = (false, false);
    match section {
        1 => {
            let y = c.row(&p, "Theme", None, 120.0);
            pick(ui, x, y, 120.0, "pref-theme", &mut s.theme, &["System", "Light", "Dark"]);
            let y = c.row(&p, "Show Menu Button Labels", None, 183.0);
            pick(
                ui,
                x,
                y,
                183.0,
                "pref-labels",
                &mut s.menu_labels,
                &["Always", "On Hover, On All Buttons", "Only for Hovered Buttons", "Never"],
            );
            let y = c.row(&p, "Menu Icon Size", None, 120.0);
            pick(ui, x, y, 120.0, "pref-icon-size", &mut s.menu_icons, &["Small", "Large"]);
            let y = c.row(&p, "Accent Color", None, 120.0);
            let accents: Vec<&str> = crate::theme::ACCENTS.iter().map(|a| a.0).collect();
            pick(ui, x, y, 120.0, "pref-accent", &mut s.accent, &accents);
            c.end(&p);
            let tip = "Set to Radius and Diameter to define circles and periodic cylinders by diameter. Choose Always Radius to use radius only for any kind of geometry.";
            let y = c.row(&p, "Circular Annotations", Some(tip), pill_w(&p, &s.circular_annotations, 158.0));
            pick(ui, x, y, 158.0, "pref-circ", &mut s.circular_annotations, &["Radius and Diameter", "Always Radius"]);
            c.end(&p);
            // Ours: everything in `crate::motion`, and heavier lines (#107).
            let y = c.row(&p, "Fancy Animations", Some("Popups, panels and pages move into place."), 38.0);
            toggle(ui, x, y, "pref-fancy", &mut s.fancy_animations);
            let y = c.row(&p, "Draw Lines and Points Thicker", None, 38.0);
            toggle(ui, x, y, "pref-thick-lines", &mut s.thick_lines);
            c.end(&p);
            // Touch screens size the interface to fit; these change that size (#130).
            if crate::tablet::touch_ui() || cfg!(any(target_os = "android", target_os = "ios")) {
                let y =
                    c.row(&p, "Interface Size", Some("How big buttons and panels are, against the size picked for this screen."), 120.0);
                pick(ui, x, y, 120.0, "pref-ui-size", &mut s.interface_size, &["70%", "80%", "90%", "100%", "110%", "125%"]);
                let y = c.row(&p, "Same Size Upright and Sideways", None, 38.0);
                toggle(ui, x, y, "pref-same-size", &mut s.same_size_both_ways);
                c.end(&p);
            }
        }
        2 => {
            c.heading(&p, "Preferences");
            let y = c.row(&p, "Single Key Action", None, 120.0);
            pick(ui, x, y, 120.0, "pref-single", &mut s.single_key_action, &["Command Search", "Hotkeys", "Off"]);
            let y = c.row(&p, "Keyboard Shortcuts", None, 90.0);
            if shortcuts {
                customize = push(ui, x, y, "pref-keys", "Customize…");
            } else {
                p.text(
                    pos2(x, y),
                    Align2::RIGHT_CENTER,
                    crate::i18n::tr("Open a project to customize"),
                    theme::body(12.0),
                    Tokens::text_dim(),
                );
            }
            c.end(&p);
            c.heading(&p, "Navigation");
            let y = c.row(&p, "View Navigation", None, 140.0);
            presets = push(ui, x, y, "pref-nav", "Navigation Presets…");
            // The first run's device question (onboarding); changing it picks that device's navigation preset.
            let y = c.row(&p, "Input Device", None, 170.0);
            let names: Vec<&str> = crate::onboarding::DEVICES.iter().map(|d| d.0).collect();
            let mut device = crate::onboarding::DEVICES.iter().find(|d| d.1 == s.device).map_or("Mouse and Keyboard", |d| d.0).to_string();
            let before = device.clone();
            pick(ui, x, y, 170.0, "pref-device", &mut device, &names);
            if device != before
                && let Some(d) = crate::onboarding::DEVICES.iter().find(|d| d.0 == device)
            {
                s.device = d.1.to_string();
                s.nav_preset = d.2.to_string();
            }
            let y = c.row(&p, "Reverse Zoom Scroll Direction", None, 38.0);
            toggle(ui, x, y, "pref-zoom", &mut s.reverse_scroll);
            let y = c.row(&p, "Require holding shift", None, 38.0);
            toggle(ui, x, y, "pref-ext", &mut s.extend_needs_shift);
            let y = c.row(&p, "Turn freely in every direction", None, 38.0);
            toggle(ui, x, y, "pref-free-orbit", &mut s.free_orbit);
            c.end(&p);
            if crate::spacemouse::supported() {
                use shapecraft_spacemouse::Status;
                c.heading(&p, "SpaceMouse");
                let status = crate::spacemouse::status(ui.ctx());
                let (text, detail) = match &status {
                    Status::Connected(name) => (crate::i18n::tr_s(format!("Connected: {name}")), None),
                    Status::NotFound => (crate::i18n::tr_s("No SpaceMouse found"), None),
                    Status::NoAccess(_, why) => {
                        let (label, detail) = crate::spacemouse::no_access_copy(*why);
                        (crate::i18n::tr_s(label), Some(detail))
                    }
                };
                let room = 250.0;
                let y = c.row(&p, "Device", detail, if detail.is_some() { 110.0 } else { room });
                let g = super::drawings::fit_text(&p, &text, 13.0, room, Tokens::text_dim());
                p.galley(pos2(x - g.size().x, y - g.size().y / 2.0), g, Tokens::text_dim());
                let y = c.row(&p, "Speed", None, 120.0);
                pick(ui, x, y, 120.0, "pref-puck-speed", &mut s.puck_speed, &crate::settings::PUCK_SPEEDS);
                let y = c.row(&p, "Keep the horizon level", None, 38.0);
                toggle(ui, x, y, "pref-puck-level", &mut s.puck_level);
                let y = c.row(&p, "Invert Pan", None, 38.0);
                toggle(ui, x, y, "pref-puck-pan", &mut s.puck_invert_pan);
                let y = c.row(&p, "Invert Zoom", None, 38.0);
                toggle(ui, x, y, "pref-puck-zoom", &mut s.puck_invert_zoom);
                let y = c.row(&p, "Invert Rotation", None, 38.0);
                toggle(ui, x, y, "pref-puck-turn", &mut s.puck_invert_turn);
                c.end(&p);
            }
            c.heading(&p, "Tutorial Mode");
            let y = c.row(&p, "Display clicks", None, 38.0);
            toggle(ui, x, y, "pref-clicks", &mut s.tutorial_clicks);
            let y = c.row(&p, "Display keyboard presses", None, 38.0);
            toggle(ui, x, y, "pref-keyshow", &mut s.tutorial_keys);
            c.note(&p, "Restart the app to apply these settings.");
            c.end(&p);
        }
        3 => {
            let y = c.row(&p, "Rendering Quality", None, 120.0);
            pick(ui, x, y, 120.0, "pref-render", &mut s.rendering_quality, &["High", "Medium", "Low"]);
            let y = c.row(&p, "Tessellation Quality", None, 120.0);
            pick(ui, x, y, 120.0, "pref-tess", &mut s.tessellation_quality, &["Very High", "High (Default)", "Medium", "Low"]);
            // Heavy bodies drawn coarser while the view turns, pans or zooms (a plain Level of Detail would be a
            // switch; ours picks how much).
            let detail = "Improves performance on large designs by drawing them with less detail while the view moves.";
            let y = c.row(&p, "Coarser While Moving", Some(detail), pill_w(&p, &s.coarse_moving, 120.0));
            pick(ui, x, y, 120.0, "pref-coarse", &mut s.coarse_moving, &super::viewport::detail::CHOICES);
            c.end(&p);
        }
        4 => {
            let y = c.row(&p, "Always show advanced preferences", None, 38.0);
            toggle(ui, x, y, "pref-import", &mut s.always_advanced_import);
            c.end(&p);
        }
        _ => {
            let y = c.row(&p, "Language", None, 120.0);
            pick(ui, x, y, 120.0, "pref-lang", &mut s.language, crate::i18n::LANGUAGES);
            #[cfg(windows)]
            {
                let (label, automatic) = match crate::i18n::current() {
                    "简体中文" => ("界面字体", "自动"),
                    "繁體中文" => ("介面字型", "自動"),
                    _ => ("Interface font", "Automatic"),
                };
                let y = c.row(&p, label, None, 120.0);
                let families = shapecraft_doc::text::families();
                let selected = families.iter().position(|name| name == &s.ui_font).map_or(0, |i| i + 1);
                let name = |i: usize| if i == 0 { automatic } else { families[i - 1].as_str() };
                if let Some(i) = super::popover::font_select(ui, pos2(x, y), name(selected), families, automatic, selected) {
                    s.ui_font = if i == 0 { String::new() } else { name(i).to_owned() };
                }
            }
            let y = c.row(&p, "Start ShapeCraft with", None, 120.0);
            pick(ui, x, y, 120.0, "pref-start", &mut s.start_with, &["Recents", "Projects"]);
            c.end(&p);
            let y = c.row(&p, "App Version", None, 160.0);
            p.text(pos2(x, y), Align2::RIGHT_CENTER, env!("CARGO_PKG_VERSION"), theme::body(13.0), Tokens::text_dim());
            c.end(&p);
            // ShapeCraft's own switches (asked for in #118, #51 and #48; off by default).
            c.heading(&p, "Modeling");
            let y = c.row(&p, "Sketches stay shown until every region is used", None, 38.0);
            toggle(ui, x, y, "pref-keep-sketches", &mut s.keep_sketches);
            let y = c.row(&p, "A picked flat face starts", None, 120.0);
            pick(ui, x, y, 120.0, "pref-face-starts", &mut s.face_starts, &["Offset Face", "Extrude"]);
            let y = c.row(&p, "Hide edges where faces join smoothly", None, 38.0);
            toggle(ui, x, y, "pref-smooth-edges", &mut s.hide_smooth_edges);
            let y = c.row(&p, "A click on nothing leaves the sketch", None, 38.0);
            toggle(ui, x, y, "pref-sketch-tap-leaves", &mut s.sketch_tap_leaves);
            let y = c.row(&p, "Fillet and Chamfer stop at the biggest size that fits", None, 38.0);
            toggle(ui, x, y, "pref-fillet-limit", &mut s.fillet_limit);
            let del = if cfg!(target_os = "macos") {
                "⌘⌫ deletes the open History step"
            } else {
                "Ctrl+Backspace deletes the open History step"
            };
            let y = c.row(&p, del, None, 38.0);
            toggle(ui, x, y, "pref-delete-step", &mut s.delete_step_key);
            let y = c.row(&p, "Arrow keys nudge Move/Rotate 1 mm or 1° (⇧ 10)", None, 38.0);
            toggle(ui, x, y, "pref-arrow-nudge", &mut s.arrow_nudge);
            let y = c.row(&p, "Select button in the sketch column puts the tool down", None, 38.0);
            toggle(ui, x, y, "pref-sketch-select", &mut s.sketch_select_button);
            let y = c.row(&p, "Picking a plane for a sketch tool turns the view to it", None, 38.0);
            toggle(ui, x, y, "pref-sketch-turn", &mut s.sketch_turns_view);
            let y = c.row(&p, "Tutorials show every tool in the column", None, 38.0);
            toggle(ui, x, y, "pref-tutorial-column", &mut s.tutorial_full_column);
            c.end(&p);
        }
    }
    (customize, presets, c.y)
}

fn mouse_glyph(p: &egui::Painter, c: Pos2, scale: f32, lit: Option<Button>, wheel: bool) {
    let body = Rect::from_center_size(c, vec2(22.0, 34.0) * scale);
    p.rect_filled(body, radius((11.0 * scale) as u8), theme::c(0x6e6e72));
    p.line_segment(
        [pos2(body.left(), body.top() + 13.0 * scale), pos2(body.right(), body.top() + 13.0 * scale)],
        Stroke::new(1.0, theme::c(0x4a4a4e)),
    );
    p.line_segment([pos2(c.x, body.top()), pos2(c.x, body.top() + 13.0 * scale)], Stroke::new(1.0, theme::c(0x4a4a4e)));
    let half = |left: bool| {
        Rect::from_min_max(
            pos2(if left { body.left() + 2.0 } else { c.x + 1.0 }, body.top() + 2.0),
            pos2(if left { c.x - 1.0 } else { body.right() - 2.0 }, body.top() + 12.0 * scale),
        )
    };
    if let Some(b @ (Button::Left | Button::Right)) = lit {
        p.rect_filled(half(b == Button::Left), radius(3), Tokens::accent());
    }
    let wheel_r = Rect::from_center_size(pos2(c.x, body.top() + 8.0 * scale), vec2(4.0, 9.0) * scale.max(0.6));
    p.rect_filled(wheel_r, radius(2), if lit == Some(Button::Middle) || wheel { Tokens::accent() } else { theme::c(0x3a3a3e) });
}

fn arrow(p: &egui::Painter, from: Pos2, to: Pos2) {
    let col = theme::c(0x3f7bff);
    p.line_segment([from, to], Stroke::new(1.6, col));
    let d = (to - from).normalized();
    let n = vec2(-d.y, d.x);
    p.add(Shape::convex_polygon(vec![to + d * 2.0, to - d * 5.0 + n * 4.0, to - d * 5.0 - n * 4.0], col, Stroke::NONE));
}

fn keycap(p: &egui::Painter, c: Pos2, text: &str) {
    let g = p.layout_no_wrap(crate::i18n::tr_s(text), theme::body(8.0), Tokens::text());
    let r = Rect::from_center_size(c, vec2(g.size().x + 8.0, 11.0));
    p.rect_stroke(r, radius(2), Stroke::new(1.0, Tokens::text_dim()), StrokeKind::Inside);
    p.galley(pos2(r.left() + 4.0, c.y - g.size().y / 2.0), g, Tokens::text());
    p.text(pos2(r.left() - 5.0, c.y), Align2::CENTER_CENTER, "+", theme::body(9.0), Tokens::text_dim());
}

fn mods_label(m: Mods) -> Option<&'static str> {
    match m {
        Mods::None => None,
        Mods::Shift => Some("SHIFT"),
        Mods::Ctrl => Some("CTRL"),
        Mods::Alt => Some("ALT"),
        Mods::AltShift => Some("ALT+SHIFT"),
    }
}

/// One gesture in the diagram: the device, arrows for the motion, and the keys to hold.
fn gesture(p: &egui::Painter, c: Pos2, action: NavAction, button: Option<Button>, mods: Option<&str>, trackpad: bool) {
    if trackpad {
        let pad = Rect::from_center_size(c, vec2(36.0, 26.0));
        p.rect_filled(pad, radius(4), theme::c(0x6e6e72));
        p.rect_stroke(pad, radius(4), Stroke::new(1.0, theme::c(0x8a8a8e)), StrokeKind::Inside);
        let fingers =
            if action == NavAction::Zoom { [c + vec2(-6.0, 4.0), c + vec2(6.0, -4.0)] } else { [c + vec2(-3.0, 2.0), c + vec2(3.0, 2.0)] };
        for f in fingers {
            p.circle_filled(f, 3.5, Color32::WHITE);
        }
    } else {
        mouse_glyph(p, c, 1.0, button, button.is_none());
    }
    match action {
        NavAction::Zoom if !trackpad && button.is_none() => arrow(p, c + vec2(-22.0, 0.0), c + vec2(-22.0, -18.0)),
        NavAction::Zoom if trackpad => {
            arrow(p, c + vec2(8.0, -6.0), c + vec2(18.0, -16.0));
            arrow(p, c + vec2(-8.0, 6.0), c + vec2(-18.0, 16.0));
        }
        _ => {
            arrow(p, c + vec2(-22.0, 4.0), c + vec2(-34.0, 4.0));
            arrow(p, c + vec2(22.0, 4.0), c + vec2(34.0, 4.0));
            arrow(p, c + vec2(0.0, -22.0), c + vec2(0.0, -34.0));
            arrow(p, c + vec2(0.0, 22.0), c + vec2(0.0, 34.0));
        }
    }
    if let Some(m) = mods {
        keycap(p, c + vec2(4.0, 48.0), m);
    }
}

/// The Navigation Presets modal: presets on the left, how the chosen one pans, orbits and zooms on the right.
fn nav_presets(ws: &mut Workspace, ui: &mut Ui, full: Rect) {
    presets_window(ui, full, &mut ws.nav_presets, &mut ws.settings, false);
}

/// The Navigation Presets modal with no Workspace behind it. `chosen` is None once it closes.
///
/// `welcome` is the first run's second question (ours, the reference stops at the device): the same window, asked
/// as "which app do your hands already know", with Skip (keep the device's preset) and Use This.
pub(crate) fn presets_window(ui: &mut Ui, full: Rect, nav: &mut Option<&'static str>, settings: &mut Settings, welcome: bool) {
    let Some(chosen) = *nav else { return };
    // Tall enough for all twelve presets when the window allows it (at 644 the last three were cut off).
    let r = dialog(ui, full, vec2(742.0, (full.height() - 40.0).clamp(560.0, 720.0)), "");
    let p = ui.painter().clone();
    if welcome {
        p.text(
            pos2(r.left() + 19.0, r.top() + 27.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Make yourself at home"),
            theme::strong(21.0),
            Tokens::text_strong(),
        );
        p.text(
            pos2(r.left() + 19.0, r.top() + 52.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr_s(
                "Pick the app your hands already know, and orbit, pan and zoom work the way they do there. \
             Change it any time in Preferences.",
            ),
            theme::body(12.0),
            Tokens::text_dim(),
        );
    } else {
        p.text(
            pos2(r.left() + 19.0, r.top() + 36.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Navigation Presets"),
            theme::strong(21.0),
            Tokens::text_strong(),
        );
    }
    let body = Rect::from_min_max(pos2(r.left(), r.top() + 70.0), pos2(r.right(), r.bottom() - 60.0));
    p.line_segment([body.left_top(), body.right_top()], Stroke::new(1.0, Tokens::chip_border()));
    let list = Rect::from_min_max(body.min, pos2(body.left() + 238.0, body.bottom()));
    p.line_segment([list.right_top(), list.right_bottom()], Stroke::new(1.0, Tokens::chip_border()));
    let mut y = list.top() + 20.0;
    let mut picked = None;
    for (group, own) in [("ShapeCraft Presets", true), ("Popular Presets", false)] {
        p.text(pos2(list.left() + 12.0, y), Align2::LEFT_CENTER, crate::i18n::tr_s(group), theme::strong(11.5), Tokens::text_dim());
        y += 16.0;
        for preset in PRESETS.iter().filter(|p| p.own == own) {
            let h = if preset.recommended { 52.0 } else { 40.0 };
            if y + h > list.bottom() {
                break;
            }
            let row = Rect::from_min_size(pos2(list.left() + 8.0, y), vec2(list.width() - 16.0, h));
            let resp = ui.interact(row, ui.scope_id().with(("preset", preset.name)), Sense::click());
            let on = preset.name == chosen;
            if on {
                p.rect_filled(row, radius(5), theme::c(0x2453c9));
            } else if resp.hovered() {
                p.rect_filled(row, radius(5), Tokens::row_hover());
            }
            let mut ty = row.center().y - 6.0;
            if preset.recommended {
                p.text(
                    pos2(row.left() + 36.0, row.top() + 10.0),
                    Align2::LEFT_CENTER,
                    crate::i18n::tr("Recommended"),
                    theme::body(9.5),
                    Tokens::text_dim(),
                );
                ty += 6.0;
            }
            let tile = Rect::from_center_size(pos2(row.left() + 18.0, ty + 6.0), vec2(18.0, 18.0));
            p.rect_filled(tile, radius(4), if on { Color32::WHITE } else { Tokens::button() });
            let initial: String = preset.name.chars().take(1).collect();
            p.text(
                tile.center(),
                Align2::CENTER_CENTER,
                initial,
                theme::strong(11.0),
                if on { theme::c(0x2453c9) } else { Tokens::text_strong() },
            );
            p.text(pos2(row.left() + 36.0, ty), Align2::LEFT_CENTER, preset.name, theme::strong(12.5), Tokens::text_strong());
            p.text(
                pos2(row.left() + 36.0, ty + 14.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr_s(preset.devices),
                theme::body(10.0),
                Tokens::text_strong(),
            );
            if on {
                p.text(pos2(row.right() - 12.0, row.center().y), Align2::CENTER_CENTER, "✓", theme::body(12.5), Color32::WHITE);
            }
            if resp.clicked() {
                picked = Some(preset.name);
            }
            y += h + 2.0;
        }
        y += 10.0;
    }
    // The diagram.
    let preset = PRESETS.iter().find(|p| p.name == chosen).unwrap_or_else(|| settings.preset());
    let dx = list.right();
    let cols = [("Pan", NavAction::Pan), ("Orbit", NavAction::Orbit), ("Zoom", NavAction::Zoom)];
    let col_x = |k: usize| dx + 82.0 + k as f32 * 152.0;
    for (k, (label, _)) in cols.iter().enumerate() {
        p.text(
            pos2(col_x(k), body.top() + 34.0),
            Align2::CENTER_CENTER,
            crate::i18n::tr_s(*label),
            theme::body(12.0),
            Tokens::text_strong(),
        );
    }
    let mut lowest: f32 = body.top() + 140.0;
    for (k, (_, action)) in cols.iter().enumerate() {
        let mut gy = body.top() + 104.0;
        let mut any = false;
        for b in preset.mouse.iter().filter(|b| b.action == *action) {
            gesture(&p, pos2(col_x(k), gy), *action, Some(b.button), mods_label(b.mods), false);
            gy += 126.0;
            any = true;
        }
        // Figma's hand: Space held, left drag (#31).
        if *action == NavAction::Pan && preset.space_pan {
            gesture(&p, pos2(col_x(k), gy), NavAction::Pan, Some(Button::Left), Some("SPACE"), false);
            gy += 126.0;
            any = true;
        }
        if *action == NavAction::Zoom {
            gesture(&p, pos2(col_x(k), gy), NavAction::Zoom, None, None, false);
            gy += 126.0;
            any = true;
        }
        if !any {
            p.text(pos2(col_x(k), gy), Align2::CENTER_CENTER, "—", theme::body(12.0), Tokens::text_dim());
        }
        lowest = lowest.max(gy - 50.0);
    }
    if preset.devices.contains("Trackpad") {
        p.line_segment([pos2(dx + 16.0, lowest), pos2(body.right() - 16.0, lowest)], Stroke::new(1.0, Tokens::chip_border()));
        let ty = lowest + 70.0;
        if ty + 40.0 < body.bottom() {
            let (pan, orbit) = preset.trackpad.labels();
            gesture(&p, pos2(col_x(0), ty), NavAction::Pan, None, pan, true);
            gesture(&p, pos2(col_x(1), ty), NavAction::Orbit, None, orbit, true);
            gesture(&p, pos2(col_x(2), ty), NavAction::Zoom, None, None, true);
        }
    }
    let footer = Rect::from_min_max(pos2(r.left(), body.bottom()), r.max);
    p.rect_filled(footer, egui::CornerRadius { nw: 0, ne: 0, sw: 11, se: 11 }, theme::c(0x232325));
    let (no, yes) = if welcome { ("Skip", "Use This") } else { ("Cancel", "Apply") };
    let cancel = button(ui, Rect::from_min_size(pos2(r.right() - 166.0, r.bottom() - 36.0), vec2(70.0, 20.0)), no, false, "nav-cancel");
    let apply = button(ui, Rect::from_min_size(pos2(r.right() - 86.0, r.bottom() - 36.0), vec2(70.0, 20.0)), yes, true, "nav-apply");
    if let Some(name) = picked {
        *nav = Some(name);
    }
    if apply {
        settings.nav_preset = chosen.to_string();
        *nav = None;
    } else if cancel || close_on_escape(ui) {
        *nav = None;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use shapecraft_doc::{Document, Units, VarKind, Variable, expr};

    /// #13: in an inch project the window reads a bare number as inches, and a saved bare length (mm) shows
    /// with its "mm" so it keeps its meaning.
    #[test]
    fn the_variables_window_reads_bare_numbers_in_the_project_unit() {
        let mut doc = Document::default();
        doc.units = Units::Inch;
        doc.variables.push(Variable { name: "old".into(), expr: "2".into(), kind: VarKind::Length });
        doc.variables.push(Variable { name: "n".into(), expr: "4".into(), kind: VarKind::Number });
        assert_eq!(shown_expr(&doc, &doc.variables[0]), "2 mm");
        assert_eq!(shown_expr(&doc, &doc.variables[1]), "4");
        let rows = vec![Variable { name: "w".into(), expr: "2".into(), kind: VarKind::Length }];
        let saved = stored_expr(&doc, "2", &rows, VarKind::Length);
        assert!((expr::eval(&saved, &[]).unwrap() - 50.8).abs() < 1e-9, "{saved} is 2 in");
        let saved_rows = vec![Variable { expr: saved, ..rows[0].clone() }];
        let twice = stored_expr(&doc, "w * 2", &saved_rows, VarKind::Length);
        assert_eq!(twice, "w * 2", "a variable carries its own unit");
        assert!((expr::eval_as(&twice, &saved_rows, VarKind::Length, 25.4).unwrap() - 101.6).abs() < 1e-9);
        doc.units = Units::Millimeter;
        assert_eq!(shown_expr(&doc, &doc.variables[0]), "2", "millimeter projects show what's saved");
    }
}
