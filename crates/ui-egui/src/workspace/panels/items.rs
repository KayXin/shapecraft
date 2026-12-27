//! The Items sidebar: bodies, sketches, planes, axes, images and folders, with its filter and more menus.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::json;
use shapecraft_doc::Pick;

/// A picked row's fill (measured, the window focused) and how far the fills sit in from the panel's sides. Bright
/// blue while the list has the focus (a row was clicked); grey once the pick came from the view: a whole item
/// #454548, a face, edge or region of it #373639 (measured).
const PICKED_FILL: Color32 = Color32::from_rgb(0x38, 0x70, 0xff);
const PICKED_FILL_AWAY: Color32 = Color32::from_rgb(0x45, 0x45, 0x48);
const FILL_INSET: f32 = 8.0;

use super::left_toolbar::tool_mode;
use super::{panel, select_all};
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens, radius};
use crate::workspace::Workspace;
use crate::workspace::tools::Tool;

pub(in crate::workspace) fn icon_button(ui: &mut Ui, r: Rect, icon: Icon, id: &str) -> bool {
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click());
    let lit = crate::motion::lit(ui.ctx(), resp.id, resp.hovered());
    let from = crate::motion::press_begin(ui);
    if lit > 0.0 {
        ui.painter().rect_filled(r, radius(6), Tokens::button_hover().gamma_multiply(lit));
    }
    icons::paint(ui.painter(), r.shrink(r.width() * 0.18), icon, Tokens::icon());
    crate::motion::press_end(ui, resp.id, resp.is_pointer_button_down_on(), r.center(), from);
    resp.clicked()
}

pub(in crate::workspace) fn items_sidebar(ws: &mut Workspace, ui: &mut Ui, r: Rect) {
    let list_focused = panel(ui, r, ws.glass());
    let p = ui.painter().clone();
    let touch = crate::tablet::touch_ui();
    // Rows: 44 pt on a touch screen (iPad, measured), as tall as a finger needs.
    let row_h = if touch { TOUCH_ROW_H } else { Tokens::ROW_H };
    let name_px = if touch { 17.0 } else { 14.0 };
    let rows_top = r.top() + if touch { 48.0 } else { 71.0 };
    let (filter, filter_resp) = if touch {
        // iPad: the filter is the header itself, "All Items ⌃⌄" centred (New Folder at the right, below).
        let (label, _) = ITEM_FILTERS[ws.items_filter.min(ITEM_FILTERS.len() - 1)];
        let g = p.layout_no_wrap(crate::i18n::tr_s(label), theme::strong(17.0), Tokens::text_strong());
        let c = pos2(r.center().x - 8.0, r.top() + 24.0);
        let hit = Rect::from_center_size(c + vec2(8.0, 0.0), vec2(g.size().x + 34.0, 36.0));
        let resp = ui.interact(hit, ui.scope_id().with("items-filter"), Sense::click());
        p.galley(c - g.size() / 2.0, g.clone(), Tokens::text_strong());
        let chev = pos2(c.x + g.size().x / 2.0 + 10.0, c.y);
        icons::paint(&p, Rect::from_center_size(chev - vec2(0.0, 3.5), vec2(9.0, 9.0)), Icon::ChevronUp, Tokens::text_strong());
        icons::paint(&p, Rect::from_center_size(chev + vec2(0.0, 3.5), vec2(9.0, 9.0)), Icon::ChevronDown, Tokens::text_strong());
        (Rect::from_min_size(pos2(r.left() + 10.0, hit.bottom() - 24.0), vec2(r.width() - 20.0, 24.0)), resp)
    } else {
        // A grey title 10 pt in, as History's.
        p.text(
            pos2(r.left() + 10.0, r.top() + 18.5),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Items"),
            theme::strong(13.5),
            theme::c(0x9f9e9f),
        );
        // A "Search Items" field 10 px in, and the filter as a round icon button at its right; a rule
        // under them.
        let field = Rect::from_min_max(pos2(r.left() + 11.0, r.top() + 37.5), pos2(r.right() - 53.0, r.top() + 56.5));
        super::sidebar_search(ui, field, &mut ws.items_search, "Search Items", "items");
        let filter = Rect::from_center_size(pos2(r.right() - 27.0, field.center().y), vec2(22.0, 22.0));
        let filter_resp = ui.interact(filter, ui.scope_id().with("items-filter"), Sense::click());
        (filter, filter_resp)
    };
    if !touch {
        if filter_resp.hovered() {
            p.circle_filled(filter.center(), 11.0, Tokens::button_hover());
        }
        // Lit blue while it narrows the list to one kind.
        let ink = if ws.items_filter == 0 { Tokens::text() } else { Tokens::accent() };
        icons::paint(&p, Rect::from_center_size(filter.center(), vec2(14.0, 14.0)), Icon::Filter, ink);
        p.line_segment([pos2(r.left() + 1.0, r.top() + 66.5), pos2(r.right() - 1.0, r.top() + 66.5)], Stroke::new(1.0, Tokens::divider()));
    }

    // The footer's icons sit 20.5 above the panel's foot, its rule 42 above it.
    let footer_y = r.bottom() - 20.5;
    p.line_segment([pos2(r.left(), footer_y - 21.5 + 0.5), pos2(r.right(), footer_y - 21.5 + 0.5)], Stroke::new(1.0, Tokens::divider()));
    if crate::tablet::touch_ui() {
        // On a touch screen (as on iPad): New Folder sits in the header, and the footer acts on the selection.
        // iPad: the panel is outlined in blue while it holds the selection; New Folder is a blue icon.
        if ws.items_focus && ws.session.selection.iter().any(|p| p.item().is_some()) {
            p.rect_stroke(r, radius(Tokens::PANEL_RADIUS), Stroke::new(1.5, Tokens::icon_blue()), StrokeKind::Inside);
        }
        let new_folder = Rect::from_center_size(pos2(r.right() - 28.0, r.top() + 24.0), vec2(30.0, 30.0));
        let resp = ui.interact(new_folder.expand(7.0), ui.scope_id().with("items-folder"), Sense::click());
        icons::paint(&p, new_folder.shrink(3.0), Icon::NewFolder, Tokens::icon_blue());
        if resp.clicked() {
            let parent = picked_folder(ws);
            let _ = ws.run("new_folder", json!({ "parent": parent.map(|f| f.0) }));
        }
        touch_footer(ws, ui, r, footer_y);
    } else {
        let new_folder = Rect::from_center_size(pos2(r.left() + 20.0, footer_y), vec2(20.0, 20.0));
        if icon_button(ui, new_folder, Icon::NewFolder, "items-folder") {
            // With a folder picked (its row), the new one goes inside it.
            let parent = picked_folder(ws);
            let _ = ws.run("new_folder", json!({ "parent": parent.map(|f| f.0) }));
        }
        let more = Rect::from_center_size(pos2(r.right() - 20.0, footer_y), vec2(20.0, 20.0));
        let more_clicked = icon_button(ui, more, Icon::Ellipsis, "items-more");
        items_menus(ws, ui, filter, filter_resp.clicked(), more, more_clicked);
    }
    if crate::tablet::touch_ui() {
        items_menus(ws, ui, filter, filter_resp.clicked(), Rect::NOTHING, false);
    }

    // As observed, a sketch with nothing drawn in it isn't listed yet.
    let doc = &ws.session.doc;
    let listed_sketches = doc.sketches.iter().any(|s| !s.entities.is_empty());
    if doc.bodies.is_empty()
        && !listed_sketches
        && doc.planes.is_empty()
        && doc.axes.is_empty()
        && doc.images.is_empty()
        && doc.lights.is_empty()
        && doc.folders.is_empty()
    {
        let c = pos2(r.center().x, r.center().y - 10.0);
        p.text(c, Align2::CENTER_CENTER, crate::i18n::tr("Workspace is empty"), theme::strong(12.5), Tokens::text_strong());
        if matches!(ws.renaming, Some((Some(_), ..))) {
            ws.renaming = None;
        }
        p.text(
            c + vec2(0.0, 20.0),
            Align2::CENTER_CENTER,
            crate::i18n::tr("Start modeling to see your items here"),
            theme::body(11.0),
            Tokens::text_dim(),
        );
        return;
    }

    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mut rows: Vec<(shapecraft_doc::ItemId, String, bool, ItemKind)> = Vec::new();
    let shown = |k: ItemKind| match ws.items_filter {
        0 => true,
        1 => k == ItemKind::Body,
        2 => k == ItemKind::Sketch,
        3 => matches!(k, ItemKind::Plane | ItemKind::Axis),
        4 => k == ItemKind::Image,
        _ => false,
    };
    // A primitive still being placed isn't listed until it's applied: bodies the live step made
    // have ids from the step before it on.
    let placing = matches!(ws.tool, crate::workspace::tools::Tool::Primitive(_)) && ws.is_live();
    let hist = &ws.session.doc.history;
    let fresh_from = match hist.len() {
        n if placing && n >= 2 && hist[n - 2].ids > 0 => Some(hist[n - 2].ids),
        1 if placing => Some(0),
        _ => None,
    };
    for b in ws.session.doc.bodies.iter().rev().filter(|b| fresh_from.is_none_or(|f| b.id.0 < f)) {
        rows.push((b.id, b.name.clone(), b.visible, ItemKind::Body));
    }
    for s in ws.session.doc.sketches.iter().rev().filter(|s| !s.entities.is_empty()) {
        let active = ws.session.active_sketch == Some(s.id);
        rows.push((s.id, s.name.clone(), s.visible || active, ItemKind::Sketch));
    }
    for pl in ws.session.doc.planes.iter().rev() {
        rows.push((pl.id, pl.name.clone(), pl.visible, ItemKind::Plane));
    }
    for ax in ws.session.doc.axes.iter().rev() {
        rows.push((ax.id, ax.name.clone(), ax.visible, ItemKind::Axis));
    }
    for im in ws.session.doc.images.iter().rev() {
        rows.push((im.id, im.name.clone(), im.visible, ItemKind::Image));
    }
    for l in ws.session.doc.lights.iter().rev() {
        rows.push((l.id, l.name.clone(), l.visible, ItemKind::Light));
    }
    rows.retain(|row| shown(row.3));
    // A search lists every matching item on its own, out of its folders.
    let searching = !touch && !ws.items_search.trim().is_empty();
    if searching {
        rows.retain(|row| super::search_matches(&row.1, &ws.items_search));
    }
    // Newest first whatever the kind, as observed (Plane 01 above Body 01 above Sketch 01), unless dragged elsewhere.
    let doc = &ws.session.doc;
    let key = doc.item_keys();
    rows.sort_by(|a, b| key(a.0).total_cmp(&key(b.0)));
    // Folders (with All Items): their items under them when open, 13 px further in per level (as observed, L23).
    let rows: Vec<Row> = if ws.items_filter == 0 && !doc.folders.is_empty() && !searching {
        let mut all: Vec<Row> = rows.iter().map(|r| (r.0, r.1.clone(), r.2, r.3, 0)).collect();
        let showing: std::collections::HashSet<shapecraft_doc::ItemId> = rows.iter().filter(|r| r.2).map(|r| r.0).collect();
        for f in &doc.folders {
            let inside = doc.folder_items_deep(f.id);
            let shows = inside.is_empty() || inside.iter().any(|i| showing.contains(i));
            all.push((f.id, f.name.clone(), shows, ItemKind::Folder, 0));
        }
        all.sort_by(|a, b| key(a.0).total_cmp(&key(b.0)));
        let mut parent = std::collections::HashMap::new();
        for f in &doc.folders {
            for i in &f.items {
                parent.entry(*i).or_insert(f.id);
            }
        }
        let mut inside: Inside = Default::default();
        for row in &all {
            inside.entry(parent.get(&row.0).copied()).or_default().push(row);
        }
        let mut out = Vec::new();
        tree(&inside, &ws.items_expanded, None, 0, &mut out);
        out
    } else {
        rows.into_iter().map(|r| (r.0, r.1, r.2, r.3, 0)).collect()
    };
    // The list scrolls with the wheel when it overflows; the wheel over it never reaches the camera (the
    // viewport only reads the wheel while it is hovered). The deltas go straight from the events: the rows
    // follow the wheel at once, with no smoothing tail piling them up at the edges.
    let view = Rect::from_min_max(pos2(r.left(), rows_top), pos2(r.right(), footer_y - 21.5));
    let max_scroll = (rows.len() as f32 * row_h - view.height()).max(0.0);
    let mut wheel_y = 0.0_f32;
    ui.input(|i| {
        for ev in &i.events {
            if let egui::Event::MouseWheel { delta, unit, modifiers, .. } = ev {
                if modifiers.command || modifiers.ctrl {
                    continue; // pinch / ctrl-scroll is a zoom, not a list scroll
                }
                wheel_y += if *unit == egui::MouseWheelUnit::Point { delta.y } else { delta.y * row_h };
            }
        }
    });
    if max_scroll > 0.0 && wheel_y != 0.0 && pointer.is_some_and(|q| view.contains(q)) {
        ws.items_scroll = (ws.items_scroll - wheel_y).clamp(0.0, max_scroll);
    } else {
        ws.items_scroll = ws.items_scroll.clamp(0.0, max_scroll);
    }
    // The row being renamed stays in sight: out of it, it would have no field and the typing nowhere to go. One with
    // no row at all (filtered out, its folder closed, deleted) isn't renamed any more.
    let order: Vec<shapecraft_doc::ItemId> = rows.iter().map(|r| r.0).collect();
    if let Some((Some(id), ..)) = ws.renaming {
        match order.iter().position(|r| *r == id) {
            Some(i) => {
                let y = i as f32 * row_h;
                let low = (y + row_h - view.height()).max(0.0);
                ws.items_scroll = ws.items_scroll.clamp(low.min(y), y).clamp(0.0, max_scroll);
            }
            None => ws.renaming = None,
        }
    }
    if !touch {
        items_keys(ws, ui, &rows, row_h, view.height(), max_scroll);
    }
    // Where a dragged row would land, from the pointer over the (evenly spaced, scrolled) rows.
    let top = rows_top - ws.items_scroll;
    let drop = ws
        .items_dragging
        .zip(pointer.filter(|q| view.contains(*q)))
        .and_then(|(item, q)| drop_at(&ws.session.doc, &rows, item, top, q.y, row_h));
    let n_rows = rows.len();
    let mut row_hover = None;
    let waiting = tool_mode(ws).is_some();
    // Folders on the way to anything picked, filled dark blue: the whole containing chain
    // lights up when an item inside is picked, at any depth.
    let mut containing = std::collections::BTreeSet::new();
    let mut parents = std::collections::BTreeMap::new();
    for f in &ws.session.doc.folders {
        for i in &f.items {
            parents.insert(*i, f.id);
        }
    }
    let picked_items: Vec<shapecraft_doc::ItemId> = ws
        .session
        .selection
        .iter()
        .filter_map(|p| match p {
            Pick::Body { body } => Some(*body),
            Pick::Sketch { sketch } => Some(*sketch),
            Pick::Face { body, .. } => Some(*body),
            Pick::Light { light } => Some(*light),
            _ => None,
        })
        .collect();
    for item in &picked_items {
        let mut up = parents.get(item).copied();
        while let Some(f) = up {
            if !containing.insert(f) {
                break;
            }
            up = parents.get(&f).copied();
        }
    }
    let partly = partly_hidden(&ws.session.doc, &parents);
    let mut dragged_row: Option<(String, Icon)> = None;
    // The rows paint through a clip on the list area; a row takes clicks only where it shows.
    let lp = p.clone().with_clip_rect(view);
    // Each row's fill: its reserved place under the row's text, the row, and the colour (painted after the loop).
    let mut fills: Vec<(egui::layers::ShapeIdx, Rect, Option<Color32>)> = Vec::new();
    for (idx, (id, name, visible, kind, depth)) in rows.into_iter().enumerate() {
        let y = rows_top + idx as f32 * row_h - ws.items_scroll;
        // Rows glide when items come, go or move (their place in the whole list, so scrolling doesn't).
        let row_key = egui::Id::unique(("item-row", id.0));
        let list_y = idx as f32 * row_h;
        if y + row_h <= rows_top || y >= view.bottom() {
            crate::motion::row_seen(ui.ctx(), "items", row_key, list_y);
            continue;
        }
        let row_from = crate::motion::row_begin(ui);
        let indent = 13.0 * depth as f32;
        let row = Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), row_h)).intersect(view);
        let resp = ui.interact(row, ui.scope_id().with(("item", id.0)), Sense::click_and_drag());
        // Dragging a row onto another lights it up blue (a folder takes it in, an item makes a folder with it);
        // between rows a blue line shows where it goes (s24-022, s24-025).
        if resp.drag_started() {
            ws.items_dragging = Some(id);
        }
        let dragging_this = ws.items_dragging == Some(id);
        let drop_on_this = matches!(drop, Some(Drop::Onto(t)) if t == id);
        if drop_on_this {
            lp.rect_filled(row, radius(0), Tokens::accent());
            lp.rect_stroke(row, radius(0), Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
        }
        let selected = ws.item_selected(id);
        // A folder with everything in it picked fills like a picked item, and a folder on the way to something
        // picked fills dark blue.
        let folder_full = if kind == ItemKind::Folder {
            let deep = ws.session.doc.folder_items_deep(id);
            let picked_n = deep.iter().filter(|i| ws.item_selected(**i)).count();
            !deep.is_empty() && picked_n == deep.len()
        } else {
            false
        };
        // The row's own flag drives its eye; the effective one (own flag and the folders above it) drives the
        // dimming — a visible item inside a hidden folder shows through neither.
        // While isolating, an item left out of it goes dim too (as observed); its eye keeps its own flag.
        let shown = ws.session.doc.item_shown(id) && ws.isolation_shows(id);
        let contains_picked = containing.contains(&id);
        // The whole item picked (from the list or the view, a tool running or not) fills its row bright blue; a
        // part of it picked (a face or edge, a region, a curve or point) a dim blue-grey (the
        // same whether the sketch is open or not); and every folder containing a picked item fills dark blue.
        let whole = ws.session.selection.iter().any(|p| {
            matches!(*p, Pick::Body { body } if body == id)
                || matches!(*p, Pick::Sketch { sketch } if sketch == id)
                || *p == Pick::Plane { plane: id }
                || *p == Pick::Axis { axis: id }
                || *p == Pick::Image { image: id }
                || *p == Pick::Light { light: id }
        });
        let part = !whole && selected;
        // Hovering a row lights its item up in the view.
        if resp.hovered() {
            row_hover = match kind {
                ItemKind::Body => Some(Pick::Body { body: id }),
                ItemKind::Sketch => Some(Pick::Sketch { sketch: id }),
                ItemKind::Plane => Some(Pick::Plane { plane: id }),
                ItemKind::Axis => Some(Pick::Axis { axis: id }),
                ItemKind::Image => Some(Pick::Image { image: id }),
                ItemKind::Light => Some(Pick::Light { light: id }),
                ItemKind::Folder => None,
            };
        }
        // A picked row fills bright blue, and a folder on the way to a picked row a dim blue: the whole containing
        // chain lights up, at any depth. Painted once the rows below are known, so neighbours join into one block.
        let fill = if whole || folder_full {
            Some(if list_focused { PICKED_FILL } else { PICKED_FILL_AWAY })
        } else if part {
            Some(if list_focused { theme::c(0x292e3e) } else { theme::c(0x373639) })
        } else if contains_picked {
            Some(theme::c(0x2b3b66))
        } else {
            None
        };
        fills.push((lp.add(egui::Shape::Noop), row, fill));
        let row_bg = fill.unwrap_or_else(Tokens::panel);
        // The pointer lays a white veil (alpha 18, fading in and out) over whatever the row already shows: over
        // nothing it reads as a grey, over a picked row as a lighter blue.
        let hover_t = if drop_on_this || dragging_this {
            0.0
        } else {
            ui.ctx().animate_value_with_time(ui.scope_id().with(("row-hover", id.0)), if resp.hovered() { 1.0 } else { 0.0 }, 0.12)
        };
        if hover_t > 0.0 {
            lp.rect_filled(row.shrink2(vec2(FILL_INSET, 0.0)), radius(6), Color32::from_white_alpha((18.0 * hover_t) as u8));
        }
        // While a tool waits for picks in the view, the list goes dim except what it can still take: Mirror and
        // Split Body take more bodies (as observed, 324–334).
        let takes = kind == ItemKind::Body && matches!(ws.tool, Tool::Mirror(_) | Tool::BodyMirror(_) | Tool::Boolean(_));
        // Measured (s22-002): names #DFDFDF, hidden ones #818181; icons a grey hairline, #9D9D9F or #5F5F5F hidden.
        let lit = shown && (!waiting || takes) && !dragging_this;
        // Hidden names stay dim when picked, as a half-strength white the blue leaves readable, and so does a row a
        // tool can't take right now — a visible row under a hidden folder dims too.
        let color = if (whole || folder_full || drop_on_this) && shown {
            Color32::WHITE
        } else if part && shown {
            theme::c(0xffffff)
        } else if whole || folder_full {
            Color32::from_white_alpha(140)
        } else if lit {
            Tokens::text()
        } else {
            theme::c(0x818181)
        };
        // The icon wears the same colour as the name, in every state — white when visible and picked, grey when
        // hidden.
        let icon_color = color;
        let icon = match kind {
            ItemKind::Body if ws.session.doc.body(id).is_some_and(|b| b.is_mesh()) => Icon::MeshBody,
            ItemKind::Body => Icon::Body,
            ItemKind::Sketch => Icon::SketchItem,
            ItemKind::Plane => Icon::Plane,
            ItemKind::Axis => Icon::Axis,
            ItemKind::Image => Icon::Insert,
            ItemKind::Light => Icon::Light,
            ItemKind::Folder => Icon::Folder,
        };
        if dragging_this {
            dragged_row = Some((name.clone(), icon));
        }
        // A folder's chevron, left of its icon (as observed, L23).
        let open = kind == ItemKind::Folder && ws.items_expanded.contains(&id);
        if kind == ItemKind::Folder {
            icons::paint(
                &lp,
                Rect::from_center_size(pos2(r.left() + 25.0 + indent, row.center().y), vec2(10.0, 10.0)),
                if open { Icon::ChevronDown } else { Icon::ChevronRight },
                if dragging_this || whole || folder_full { color.to_opaque() } else { theme::c(0xffffff) },
            );
        }
        // 19 px icons centred 49 px in, names from 66 px, with the folder chevron (10 px) centred at 25.
        // A picture is its own icon, a little larger.
        let middle = pos2(r.left() + 49.0 + indent, row.center().y);
        match (kind == ItemKind::Image).then(|| picture_icon(ws, ui.ctx(), id)).flatten() {
            Some(tex) => {
                let tint = if lit { Color32::WHITE } else { Color32::from_white_alpha(128) };
                egui::Image::new((tex, vec2(22.0, 22.0)))
                    .corner_radius(radius(3))
                    .tint(tint)
                    .paint_at(ui, Rect::from_center_size(middle, vec2(22.0, 22.0)));
            }
            None => icons::paint(&lp, Rect::from_center_size(middle, vec2(19.0, 19.0)), icon, icon_color),
        }
        let editing = matches!(&ws.renaming, Some((Some(rid), ..)) if *rid == id);
        let mut name_w = 0.0;
        if editing {
            if let Some((_, text, focus)) = &mut ws.renaming {
                let field = Rect::from_min_max(pos2(row.left() + 48.0, row.top() + 1.0), pos2(row.right() - 30.0, row.bottom() - 1.0));
                let edit_id = ui.scope_id().with(("rename-item", id.0));
                // Tab keeps the name and goes on to the next row's, ⇧Tab to the one above.
                let step = ui.input_mut(|i| {
                    if i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab) {
                        -1
                    } else {
                        isize::from(i.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
                    }
                });
                let resp = ui.put(field, egui::TextEdit::singleline(text).id(edit_id).font(theme::body(12.0)).lock_focus(true));
                if *focus {
                    resp.request_focus();
                    select_all(ui.ctx(), edit_id, text.chars().count());
                    *focus = false;
                }
                // The key that ends the rename is used up here: the workspace reads keys later in the frame, and would take
                // Return for Search Commands and Escape for deselecting.
                let (enter, esc) = ui.input_mut(|i| {
                    (i.consume_key(egui::Modifiers::NONE, egui::Key::Enter), i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
                });
                if enter || step != 0 || resp.lost_focus() && !esc {
                    let new = text.clone();
                    ws.renaming = None;
                    let _ = ws.run("rename", json!({ "item": id.0, "name": new }));
                    if step != 0
                        && let Some(next) = idx.checked_add_signed(step).and_then(|i| order.get(i)).copied()
                    {
                        let name = ws.session.doc.item_name(next).unwrap_or_default().to_string();
                        ws.renaming = Some((Some(next), name, true));
                    }
                    ui.ctx().request_discard("an item was renamed");
                } else if esc {
                    ws.renaming = None;
                }
            }
        } else {
            // Long names end in "…" before the eye, as in the reference (s36), instead of running into the viewport.
            let x = r.left() + 66.0 + indent;
            let eye_room = if touch { 52.0 } else { 42.0 };
            let shown = theme::elide(&p, &name, theme::body(name_px), row.right() - eye_room - x);
            name_w = lp.text(pos2(x, row.center().y), Align2::LEFT_CENTER, shown, theme::body(name_px), color).width();
        }
        if resp.secondary_clicked() {
            ws.item_menu = resp.interact_pointer_pos().map(|pos| (id, pos));
            ws.popup_opened_at = ws.now;
        }
        // On a touch screen the eye is always shown (no hover), with a 44 pt target (iPad, measured).
        let (eye, eye_hit) = if touch {
            let e = Rect::from_center_size(pos2(row.right() - 30.0, row.center().y), vec2(24.0, 24.0));
            (e, e.expand(10.0))
        } else {
            let e = Rect::from_center_size(pos2(row.right() - 27.0, row.center().y), vec2(20.0, 20.0));
            (e, e)
        };
        let eye_resp = ui.interact(eye_hit, ui.scope_id().with(("eye", id.0)), Sense::click());
        // A picture's opacity, left of its eye: a click opens the slider.
        if let Some(opacity) = ws.session.doc.image(id).map(|i| i.opacity) {
            let hit = Rect::from_min_max(pos2(eye.left() - 40.0, row.top()), pos2(eye.left() - 1.0, row.bottom()));
            let open = ws.image_opacity.is_some_and(|(i, ..)| i == id);
            let of = ui.interact(hit, ui.scope_id().with(("opacity", id.0)), Sense::click());
            if (touch || open || resp.hovered() || of.hovered() || eye_resp.hovered()) && !editing {
                let text = format!("{:.0}%", opacity * 100.0);
                lp.text(pos2(eye.left() - 2.0, row.center().y), Align2::RIGHT_CENTER, text, theme::body(name_px), theme::c(0x9d9d9f));
            }
            if of.clicked() {
                ws.image_opacity = if open { None } else { Some((id, pos2(eye.left() - 19.0, row.top() - 6.0), None)) };
                ws.popup_opened_at = ws.now;
            }
        }
        // The eye is the row's own flag — a folder's too, never what its children decide. Hidden rows always
        // carry it; a visible row shows it on hover, to hide.
        let own_visible = if kind == ItemKind::Folder { ws.session.doc.folder(id).is_some_and(|f| f.visible) } else { visible };
        // A shown folder with anything hidden inside it, at any depth, always carries a half-open eye (observed); a click
        // still hides or shows the folder alone.
        let half = own_visible && partly.contains(&id);
        if touch || !own_visible || half || resp.hovered() || eye_resp.hovered() {
            // The eye pairs with the name's grey when the row is hidden, so it reads at a glance (s20-030, dimmed).
            let (icon, tint) = match (own_visible, half) {
                (true, true) => (Icon::EyeHalf, if whole || folder_full { color } else { theme::c(0x8b8b8b) }),
                (true, false) => (Icon::Eye, color),
                (false, _) if whole || folder_full => (Icon::EyeOff, color),
                (false, _) => (Icon::EyeOff, theme::c(0x818181)),
            };
            icons::paint_on(&lp, eye, icon, tint, row_bg);
        }
        let on_chevron = kind == ItemKind::Folder && resp.interact_pointer_pos().is_some_and(|q| q.x < r.left() + 36.0 + indent);
        if eye_resp.clicked() {
            let _ = ws.run("show_hide", json!({ "items": [id.0] }));
            // show_hide toggles, so it must not re-fire on a discarded pass; one repaint paints it in.
            ui.ctx().request_repaint();
        } else if resp.clicked() && on_chevron {
            if !ws.items_expanded.remove(&id) {
                ws.items_expanded.insert(id);
            }
        } else if resp.clicked() {
            // A folder picks everything in it.
            let picks = row_picks(&ws.session.doc, id);
            if let Tool::Mirror(t) = &ws.tool && t.split {
                if let [pick] = picks.as_slice() {
                    ws.split_pick(t.clone(), *pick, None);
                }
                continue;
            }
            let (shift, command) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
            let modified = shift || command;
            // A sketch's row opens it in place with all its curves picked, ready for Move/Rotate and the rest.
            let sketch =
                ws.session.doc.sketch(id).filter(|_| !modified && !ws.visualizing && ws.drawings.is_none()).map(|k| k.entities.len());
            let opened = sketch.is_some_and(|n| {
                ws.end_model_tool();
                if ws.session.active_sketch != Some(id) && ws.session.active_sketch.is_some() {
                    let _ = ws.run("exit_sketching", json!({}));
                }
                let open = ws.session.active_sketch == Some(id) || ws.open_sketch_in_place(id);
                if open {
                    let all: Vec<Pick> = (0..n as u32).map(|entity| Pick::SketchEntity { sketch: id, entity }).collect();
                    let _ = ws.run("select", json!({ "picks": all }));
                    ui.ctx().request_repaint();
                }
                open
            });
            if !opened {
                let picks = if modified { with_row(ws, &order, id, shift) } else { picks };
                let _ = ws.run("select", json!({ "picks": picks }));
                ws.predict_tool();
                // The rows above the picked one were painted before the pick landed; one repaint brings the whole
                // list in with the pick (discarding the pass would run the scene's UI pass twice per click).
                ui.ctx().request_repaint();
            }
            ws.items_focus = true;
            ws.items_cursor = Some(id);
        }
        // Two clicks on a row rename it; so does one on the name of the row that's picked already.
        let on_name = resp.interact_pointer_pos().is_some_and(|q| (66.0 + indent..72.0 + indent + name_w).contains(&(q.x - r.left())));
        let again = resp.clicked() && list_focused && whole && on_name && !touch && !ui.input(|i| i.modifiers.any());
        if resp.double_clicked() || again {
            ws.renaming = Some((Some(id), name.clone(), true));
            ui.ctx().request_discard("a row switched to renaming");
        }
        let (dy, a) = crate::motion::row_end(ui, "items", row_key, list_y, row_from);
        if let Some(f) = fills.last_mut().filter(|f| f.1 == row) {
            f.1 = row.translate(vec2(0.0, dy));
            f.2 = f.2.map(|c| c.gamma_multiply(a));
        }
    }
    // Fills join with the rows above and below of the same colour into one block, rounded only at its ends.
    for (i, (slot, row, fill)) in fills.iter().enumerate() {
        let Some(fill) = *fill else { continue };
        let same = |j: Option<usize>| {
            j.and_then(|j| fills.get(j)).is_some_and(|(_, other, f)| {
                *f == Some(fill) && (other.top() - row.bottom()).abs().min((row.top() - other.bottom()).abs()) < 1.0
            })
        };
        let (up, down) = (same(i.checked_sub(1)), same(Some(i + 1)));
        let r = |joined: bool| if joined { 0 } else { 6 };
        let corners = egui::CornerRadius { nw: r(up), ne: r(up), sw: r(down), se: r(down) };
        lp.set(*slot, egui::epaint::RectShape::filled(row.shrink2(vec2(FILL_INSET, 0.0)), corners, fill));
    }
    // A click on the empty space under the rows deselects, like a click on nothing in the view.
    let y_end = rows_top + n_rows as f32 * row_h - ws.items_scroll;
    let empty = Rect::from_min_max(pos2(r.left() + 4.0, y_end.min(footer_y - 21.5)), pos2(r.right() - 4.0, footer_y - 21.5));
    if empty.height() > 0.0 && ws.items_dragging.is_none() {
        let resp = ui.interact(empty, ui.scope_id().with("items-empty"), Sense::click());
        if resp.clicked() {
            ws.session.selection.clear();
            ui.ctx().request_repaint();
        }
    }
    // The dragged row follows the pointer, see-through; letting go puts it in the folder under it, or takes it out of
    // its folder anywhere else in the list.
    if let Some(item) = ws.items_dragging {
        if let (Some((name, icon)), Some(q)) = (dragged_row, pointer) {
            let ghost = Rect::from_min_size(pos2(r.left() + 9.0, q.y - (row_h - 2.0) / 2.0), vec2(r.width() - 18.0, row_h - 2.0));
            let fg = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("items-ghost")));
            icons::paint(
                &fg,
                Rect::from_center_size(pos2(r.left() + 47.5, ghost.center().y), vec2(19.0, 19.0)),
                icon,
                Color32::from_white_alpha(150),
            );
            fg.text(pos2(r.left() + 66.0, ghost.center().y), Align2::LEFT_CENTER, name, theme::body(14.0), Color32::from_white_alpha(150));
        }
        if let Some(Drop::Between { y, depth, .. }) = drop {
            let a = pos2(r.left() + 9.0 + 13.0 * depth as f32, y);
            lp.line_segment([a, pos2(r.right() - 9.0, y)], Stroke::new(2.0, Tokens::accent()));
        }
        if ui.input(|i| i.pointer.any_released()) {
            ws.items_dragging = None;
            // A picked row takes every picked row along (#109); any other row goes alone.
            let picked = picked_rows(ws);
            let doc = &ws.session.doc;
            let mut items: Vec<shapecraft_doc::ItemId> = if picked.contains(&item) { picked } else { vec![item] };
            // Never into itself: a folder dropped among its own contents stays out of the move.
            if let Some(Drop::Onto(t) | Drop::Between { folder: Some(t), .. }) = drop {
                items.retain(|i| *i != t && !doc.is_within(t, *i));
            }
            let ids: Vec<u64> = items.iter().map(|i| i.0).collect();
            let moved = drop.is_some() && !items.is_empty();
            match drop.filter(|_| moved) {
                // The folder stays as it was (closed, as observed).
                Some(Drop::Onto(t)) if doc.folder(t).is_some() => {
                    let _ = ws.run("move_to_folder", json!({ "items": ids, "folder": t.0 }));
                }
                // Onto another item: a new folder holding both, where that item was (s24-023/024).
                Some(Drop::Onto(t)) => {
                    let parent = doc.folder_of(t);
                    let mut with = ids.clone();
                    with.push(t.0);
                    let _ = ws.run("new_folder", json!({ "items": with, "parent": parent.map(|f| f.0), "at": t.0 }));
                }
                Some(Drop::Between { folder, after, before, .. }) => {
                    let id = |i: Option<shapecraft_doc::ItemId>| i.map(|i| i.0);
                    // One after another, each after the one placed before it.
                    let mut after = id(after);
                    for (k, i) in ids.iter().enumerate() {
                        if ws.run("place_item", json!({ "item": i, "folder": id(folder), "after": after, "before": id(before) })).is_some()
                            && k > 0
                        {
                            // One undo takes the whole drop back.
                            ws.session.join_last_step();
                        }
                        after = Some(*i);
                    }
                }
                None => {}
            }
            // Moving an item makes or reorders folders; those runs aren't safe to re-fire on a discarded pass, so
            // one repaint paints the new tree in.
            if moved {
                ui.ctx().request_repaint();
            }
        }
    }
    if ws.items_hover != row_hover {
        ws.items_hover = row_hover;
        ui.ctx().request_repaint();
    }
}

/// The Items sidebar's filter choices, as observed.
/// The Items footer's ⋯ menu, in groups ("" = a divider).
const ITEMS_MORE: &[&str] = &[
    "New Folder",
    "",
    "Show Hidden Bodies",
    "Invert Body Visibility",
    "Show Hidden Sketches",
    "Invert Sketch Visibility",
    "",
    "Collapse All Folders",
    "Expand All Folders",
];

const ITEM_FILTERS: &[(&str, Icon)] = &[
    ("All Items", Icon::AllItems),
    ("Bodies", Icon::Body),
    ("Sketches", Icon::SketchItem),
    ("Planes and Axes", Icon::Plane),
    ("Images", Icon::Insert),
];

/// The Items filter and the footer's ⋯ menu.
fn items_menus(ws: &mut Workspace, ui: &mut Ui, filter: Rect, filter_clicked: bool, more: Rect, more_clicked: bool) {
    if filter_clicked {
        ws.items_menu = if ws.items_menu == Some("filter") { None } else { Some("filter") };
    }
    if more_clicked {
        ws.items_menu = if ws.items_menu == Some("more") { None } else { Some("more") };
    }
    let (clicked, rect) = match ws.items_menu {
        Some("filter") => {
            let rows: Vec<(&str, Option<Icon>, bool)> =
                ITEM_FILTERS.iter().enumerate().map(|(i, (l, icon))| (*l, Some(*icon), i == ws.items_filter)).collect();
            // It opens rightward from the button, out over the view.
            crate::workspace::popover::pull_down(ui, "items-filter-menu", pos2(filter.left() - 4.0, filter.bottom() + 2.0), 160.0, &rows)
        }
        // Three groups, opening upward from the button, out over the view.
        Some("more") => {
            let h = ITEMS_MORE.iter().map(|l| if l.is_empty() { 9.0 } else { 24.0 }).sum::<f32>() + 10.0;
            let rows: Vec<(&str, Option<Icon>, bool)> = ITEMS_MORE.iter().map(|l| (*l, None, false)).collect();
            crate::workspace::popover::pull_down(ui, "items-more-menu", pos2(more.left() - 6.0, more.top() - h - 4.0), 172.0, &rows)
        }
        _ => return,
    };
    let outside = ui.input(|i| {
        i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p) && !filter.contains(p) && !more.contains(p))
    });
    match (ws.items_menu, clicked) {
        (Some("filter"), Some(i)) => {
            ws.items_filter = i;
            ws.items_menu = None;
        }
        (Some("more"), Some(i)) => {
            match ITEMS_MORE.get(i).copied().unwrap_or("") {
                "New Folder" => {
                    let parent = picked_folder(ws);
                    let _ = ws.run("new_folder", json!({ "parent": parent.map(|f| f.0) }));
                }
                "Show Hidden Bodies" => ws.show_hidden_bodies(),
                "Invert Body Visibility" => ws.invert_body_visibility(),
                "Show Hidden Sketches" => ws.show_hidden_sketches(),
                "Invert Sketch Visibility" => ws.invert_sketch_visibility(),
                "Collapse All Folders" => ws.items_expanded.clear(),
                "Expand All Folders" => {
                    let all: Vec<_> = ws.session.doc.folders.iter().map(|f| f.id).collect();
                    ws.items_expanded.extend(all);
                }
                _ => return,
            }
            ws.items_menu = None;
        }
        _ if outside => ws.items_menu = None,
        _ => {}
    }
}

/// A listed row: id, name, shown, kind, depth (folder levels in).
type Row = (shapecraft_doc::ItemId, String, bool, ItemKind, usize);

/// The rows of each folder (`None` for the top level), in order.
type Inside<'a> = std::collections::HashMap<Option<shapecraft_doc::ItemId>, Vec<&'a Row>>;

/// The folders above anything that's hidden itself (a body, a sketch, a folder, …), at any depth.
fn partly_hidden(
    doc: &shapecraft_doc::Document,
    parents: &std::collections::BTreeMap<shapecraft_doc::ItemId, shapecraft_doc::ItemId>,
) -> std::collections::BTreeSet<shapecraft_doc::ItemId> {
    let hidden = (doc.bodies.iter().map(|b| (b.id, b.visible)))
        .chain(doc.sketches.iter().map(|k| (k.id, k.visible)))
        .chain(doc.planes.iter().map(|p| (p.id, p.visible)))
        .chain(doc.axes.iter().map(|a| (a.id, a.visible)))
        .chain(doc.images.iter().map(|i| (i.id, i.visible)))
        .chain(doc.folders.iter().map(|f| (f.id, f.visible)))
        .filter(|(_, visible)| !visible);
    let mut out = std::collections::BTreeSet::new();
    for (id, _) in hidden {
        let mut up = parents.get(&id).copied();
        while let Some(f) = up {
            if !out.insert(f) {
                break;
            }
            up = parents.get(&f).copied();
        }
    }
    out
}

/// The rows of one folder (or the top level), each open folder followed by its own.
fn tree(
    inside: &Inside,
    open: &std::collections::HashSet<shapecraft_doc::ItemId>,
    parent: Option<shapecraft_doc::ItemId>,
    depth: usize,
    out: &mut Vec<Row>,
) {
    if depth > 64 {
        return;
    }
    for row in inside.get(&parent).into_iter().flatten() {
        out.push((row.0, row.1.clone(), row.2, row.3, depth));
        if row.3 == ItemKind::Folder && open.contains(&row.0) {
            tree(inside, open, Some(row.0), depth + 1, out);
        }
    }
}

/// Where a dragged Items row lands.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Drop {
    /// On a row: into a folder, or into a new folder with an item.
    Onto(shapecraft_doc::ItemId),
    /// Between two rows: in `folder`, after and before those items; the line at `y`, `depth` levels in.
    Between {
        folder: Option<shapecraft_doc::ItemId>,
        after: Option<shapecraft_doc::ItemId>,
        before: Option<shapecraft_doc::ItemId>,
        y: f32,
        depth: usize,
    },
}

/// The middle half of a row is "onto" it, the edges "between"; between rows it goes in at the level of the row above
/// (inside that row when it's an open folder), as observed (s24-025/026).
fn drop_at(doc: &shapecraft_doc::Document, rows: &[Row], item: shapecraft_doc::ItemId, top: f32, y: f32, h: f32) -> Option<Drop> {
    let f = (y - top) / h;
    if f < -0.5 || rows.is_empty() {
        return None;
    }
    let k = f.floor().max(0.0) as usize;
    let frac = f - f.floor();
    if k < rows.len() && (0.25..0.75).contains(&frac) {
        let t = rows[k].0;
        return (t != item && !doc.is_within(t, item)).then_some(Drop::Onto(t));
    }
    // The gap: rows[g - 1] above, rows[g] below.
    let g = if frac >= 0.75 { k + 1 } else { k }.min(rows.len());
    let above = g.checked_sub(1).and_then(|i| rows.get(i));
    let below = rows.get(g);
    let (folder, after, depth) = match above {
        Some(u) if u.3 == ItemKind::Folder && doc.folder(u.0).is_some() && below.is_some_and(|d| d.4 > u.4) => (Some(u.0), None, u.4 + 1),
        Some(u) => (doc.folder_of(u.0), Some(u.0), u.4),
        None => (None, None, 0),
    };
    let before = below.filter(|d| doc.folder_of(d.0) == folder).map(|d| d.0);
    if folder.is_some_and(|f| doc.is_within(f, item)) || after == Some(item) || before == Some(item) {
        return None;
    }
    Some(Drop::Between { folder, after, before, y: top + g as f32 * h - 1.0, depth })
}

/// The Items rows the selection covers whole, top-most first: a folder whose every item is picked stands for them.
/// A picked face or edge doesn't count (its body isn't picked).
pub(in crate::workspace) fn picked_rows(ws: &Workspace) -> Vec<shapecraft_doc::ItemId> {
    let doc = &ws.session.doc;
    let picked: std::collections::BTreeSet<u64> = ws.session.selection.iter().filter_map(|p| p.item()).map(|i| i.0).collect();
    if picked.is_empty() {
        return Vec::new();
    }
    let full = |f: shapecraft_doc::ItemId| {
        let deep = doc.folder_items_deep(f);
        !deep.is_empty() && deep.iter().all(|i| picked.contains(&i.0))
    };
    // A row is taken when it's picked (or a full folder) and no folder above it is taken already.
    let taken = |i: shapecraft_doc::ItemId| picked.contains(&i.0) || (doc.folder(i).is_some() && full(i));
    let mut rows: Vec<shapecraft_doc::ItemId> = ws.session.selection.iter().filter_map(|p| p.item()).collect();
    rows.extend(doc.folders.iter().map(|f| f.id).filter(|f| full(*f)));
    let mut out: Vec<shapecraft_doc::ItemId> = Vec::new();
    for r in rows {
        let mut up = doc.folder_of(r);
        let mut depth = 0;
        let mut inside_taken = false;
        while let Some(f) = up.filter(|_| depth < 64) {
            inside_taken |= taken(f);
            up = doc.folder_of(f);
            depth += 1;
        }
        if !inside_taken && !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

impl Workspace {
    /// New Folder with Selection (#109): the picked rows (or `extra` alone, a row right-clicked outside the selection)
    /// move into a new folder, put where the first of them was. With nothing picked it's a plain new folder.
    pub(in crate::workspace) fn new_folder_with_selection(&mut self, extra: Option<shapecraft_doc::ItemId>) {
        let mut rows = picked_rows(self);
        let doc = &self.session.doc;
        if let Some(e) = extra.filter(|e| !rows.iter().any(|r| r == e || doc.is_within(*e, *r))) {
            rows = vec![e];
        }
        let parent = rows.first().and_then(|r| doc.folder_of(*r)).filter(|p| rows.iter().all(|r| doc.folder_of(*r) == Some(*p)));
        let ids: Vec<u64> = rows.iter().map(|r| r.0).collect();
        let _ = self.run("new_folder", json!({ "items": ids, "parent": parent.map(|f| f.0), "at": rows.first().map(|r| r.0) }));
    }
}

/// The folder whose whole contents are what's picked (a click on its row picks them), if any.
pub(in crate::workspace) fn picked_folder(ws: &Workspace) -> Option<shapecraft_doc::ItemId> {
    let picked: std::collections::BTreeSet<u64> = ws.session.selection.iter().filter_map(|p| p.item()).map(|i| i.0).collect();
    if picked.is_empty() {
        return None;
    }
    let doc = &ws.session.doc;
    doc.folders
        .iter()
        .map(|f| f.id)
        .find(|f| doc.folder_items_deep(*f).iter().map(|i| i.0).collect::<std::collections::BTreeSet<_>>() == picked)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ItemKind {
    Body,
    Sketch,
    Plane,
    Axis,
    Image,
    Light,
    Folder,
}

/// Items rows on a touch screen (iPad, measured: 44 pt pitch).
const TOUCH_ROW_H: f32 = 44.0;

/// The touch footer (iPad, measured): blue text buttons Rename | Delete | More... along the panel's bottom edge, 44 pt
/// tall. Rename and Delete act on the selection and grey out without one or while a tool runs; More... opens the
/// grouped menu above it.
fn touch_footer(ws: &mut Workspace, ui: &mut Ui, r: Rect, footer_y: f32) {
    let picked = ws.session.selection.iter().any(|p| p.item().is_some());
    let idle = tool_mode(ws).is_none();
    let blue = Tokens::icon_blue();
    let grey = Tokens::text_ghost();
    let slots: [(&str, Align2, bool); 3] = [
        ("Rename", Align2::LEFT_CENTER, picked && idle),
        ("Delete", Align2::CENTER_CENTER, picked && idle),
        ("More...", Align2::RIGHT_CENTER, true),
    ];
    // As large as fits: in some languages the three words are wider than the panel.
    let words = |size: f32| -> f32 {
        let w = |l: &str| ui.painter().layout_no_wrap(crate::i18n::tr_s(l), theme::body(size), blue).size().x + 16.0;
        // (Delete is centered, so the longer of its neighbours counts twice.)
        w(slots[1].0) + 2.0 * w(slots[0].0).max(w(slots[2].0))
    };
    let mut size = 15.0;
    while size > 10.5 && words(size) > r.width() - 8.0 {
        size -= 0.5;
    }
    let font = theme::body(size);
    let mut more_rect = Rect::NOTHING;
    for (i, (label, align, on)) in slots.iter().enumerate() {
        let w = ui.painter().layout_no_wrap(crate::i18n::tr_s(label), font.clone(), blue).size().x + 16.0;
        let x = match i {
            0 => r.left() + 4.0,
            1 => r.center().x - w / 2.0,
            _ => r.right() - 4.0 - w,
        };
        let hit = Rect::from_min_size(pos2(x, footer_y - 22.0), vec2(w, 44.0));
        let resp = ui.interact(hit, ui.scope_id().with(("items-touch-footer", i)), Sense::click());
        let at = match i {
            0 => hit.left_center() + vec2(8.0, 0.0),
            1 => hit.center(),
            _ => hit.right_center() - vec2(8.0, 0.0),
        };
        let open = i == 2 && ws.items_menu == Some("touch-more");
        ui.painter().text(at, *align, crate::i18n::tr_s(*label), font.clone(), if *on && !open { blue } else { grey });
        if i == 2 {
            more_rect = hit;
        }
        if !*on || !resp.clicked() {
            continue;
        }
        match i {
            0 => ws.ui_action(crate::workspace::toolbar::UiAction::Rename),
            1 => ws.delete_selection(),
            _ => ws.items_menu = if open { None } else { Some("touch-more") },
        }
    }
    if ws.items_menu == Some("touch-more") {
        touch_more_menu(ws, ui, r, more_rect);
    }
}

/// Keyboard navigation of the list, while it has the focus (a row was clicked last): ↑/↓ go to the row above
/// or below and pick it, → opens a folder and ← closes it (or goes up to its folder), Return or F2 renames the row.
fn items_keys(ws: &mut Workspace, ui: &mut Ui, rows: &[Row], row_h: f32, view_h: f32, max_scroll: f32) {
    use egui::{Key, Modifiers};
    if !ws.items_focus
        || rows.is_empty()
        || ws.renaming.is_some()
        || ws.popup_takes_keys()
        || ui.ctx().egui_wants_keyboard_input()
        // A tool only offered for the selection (its arrow showing) doesn't hold the keys; one at work does.
        || !(matches!(ws.tool, crate::workspace::tools::Tool::Idle) || ws.predicted)
        || ws.numeric.is_some()
    {
        return;
    }
    let order: Vec<shapecraft_doc::ItemId> = rows.iter().map(|r| r.0).collect();
    let picked = picked_rows(ws);
    let at = ws.items_cursor.and_then(|c| order.iter().position(|r| *r == c)).or_else(|| order.iter().position(|r| picked.contains(r)));
    let pressed = |k: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    let to = if pressed(Key::ArrowDown) {
        Some(at.map_or(0, |i| (i + 1).min(order.len() - 1)))
    } else if pressed(Key::ArrowUp) {
        Some(at.map_or(0, |i| i.saturating_sub(1)))
    } else {
        None
    };
    let doc = &ws.session.doc;
    let cur = at.map(|i| order[i]);
    let is_folder = |id: shapecraft_doc::ItemId| doc.folder(id).is_some();
    if let Some(id) = cur.filter(|id| is_folder(*id)) {
        if pressed(Key::ArrowRight) {
            ws.items_expanded.insert(id);
        } else if ws.items_expanded.contains(&id) && pressed(Key::ArrowLeft) {
            ws.items_expanded.remove(&id);
        }
    }
    // ← on a row inside a folder goes up to the folder.
    if let Some(id) = cur
        && let Some(parent) = ws.session.doc.folder_of(id)
        && !(is_folder_open(ws, id))
        && order.contains(&parent)
        && pressed(Key::ArrowLeft)
    {
        pick_row(ws, parent);
        return;
    }
    if let Some(id) = cur
        && (pressed(Key::Enter) || pressed(Key::F2))
    {
        let name = rows.iter().find(|r| r.0 == id).map(|r| r.1.clone()).unwrap_or_default();
        ws.renaming = Some((Some(id), name, true));
        return;
    }
    if let Some(i) = to {
        pick_row(ws, order[i]);
        // Keep it in sight.
        let y = i as f32 * row_h;
        let low = (y + row_h - view_h).max(0.0);
        ws.items_scroll = ws.items_scroll.clamp(low.min(y), y).clamp(0.0, max_scroll);
    }
}

fn is_folder_open(ws: &Workspace, id: shapecraft_doc::ItemId) -> bool {
    ws.session.doc.folder(id).is_some() && ws.items_expanded.contains(&id)
}

/// Picks an Items row from the keyboard: its item (a folder: everything in it), without opening a sketch.
fn pick_row(ws: &mut Workspace, id: shapecraft_doc::ItemId) {
    let doc = &ws.session.doc;
    let pick_of = |item: shapecraft_doc::ItemId| -> Option<Pick> {
        if doc.body(item).is_some() {
            Some(Pick::Body { body: item })
        } else if doc.sketch(item).is_some() {
            Some(Pick::Sketch { sketch: item })
        } else if doc.plane(item).is_some() {
            Some(Pick::Plane { plane: item })
        } else if doc.axes.iter().any(|a| a.id == item) {
            Some(Pick::Axis { axis: item })
        } else if doc.image(item).is_some() {
            Some(Pick::Image { image: item })
        } else {
            doc.light(item).map(|_| Pick::Light { light: item })
        }
    };
    let picks: Vec<Pick> = match doc.folder(id) {
        Some(_) => doc.folder_items_deep(id).iter().filter_map(|i| pick_of(*i)).collect(),
        None => pick_of(id).into_iter().collect(),
    };
    ws.items_cursor = Some(id);
    if let Tool::Mirror(t) = &ws.tool && t.split {
        if let [pick] = picks.as_slice() {
            ws.split_pick(t.clone(), *pick, None);
        }
        return;
    }
    let _ = ws.run("select", json!({ "picks": picks }));
    ws.predict_tool();
    // Offering the selection's tool takes the focus off the list; the keys stay with it.
    ws.items_focus = true;
}

/// Items ▸ More... on a touch screen, grouped as on iPad.
const TOUCH_MORE: &[&[&str]] =
    &[&["Invert Body Visibility", "Show Hidden Bodies"], &["New Drawing..."], &["Reveal Selection", "Zoom to"], &["Isolate", "Show/Hide"]];

fn touch_more_menu(ws: &mut Workspace, ui: &mut Ui, r: Rect, more: Rect) {
    use crate::workspace::toolbar::UiAction;
    const ROW: f32 = 38.0;
    const GAP: f32 = 17.0;
    let rows: usize = TOUCH_MORE.iter().map(|g| g.len()).sum();
    let h = 12.0 + rows as f32 * ROW + (TOUCH_MORE.len() - 1) as f32 * GAP + 4.0;
    let w = 222.0;
    let menu = Rect::from_min_size(pos2((r.right() - w - 6.0).max(r.left() + 6.0), more.top() - 4.0 - h), vec2(w, h));
    let has_items = ws.session.selection.iter().any(|p| p.item().is_some());
    let isolating = ws.isolated.is_some();
    let mut chosen = None;
    egui::Area::new(ui.scope_id().with("items-touch-more")).fixed_pos(menu.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        let p = ui.painter();
        p.rect_filled(menu.translate(vec2(0.0, 6.0)), radius(18), Color32::from_black_alpha(80));
        p.rect_filled(menu, radius(18), theme::c(0x2f2f31));
        let mut y = menu.top() + 8.0;
        for (g, group) in TOUCH_MORE.iter().enumerate() {
            if g > 0 {
                p.line_segment(
                    [pos2(menu.left() + 18.0, y + GAP / 2.0), pos2(menu.right() - 18.0, y + GAP / 2.0)],
                    Stroke::new(1.0, theme::c(0x48484a)),
                );
                y += GAP;
            }
            for label in group.iter() {
                let row = Rect::from_min_size(pos2(menu.left() + 6.0, y), vec2(w - 12.0, ROW));
                let needs_pick = matches!(*label, "Reveal Selection" | "Isolate" | "Show/Hide");
                let on = !needs_pick || has_items;
                let resp = ui.interact(row, ui.scope_id().with(("items-touch-more-row", *label)), Sense::click());
                if on && resp.hovered() {
                    p.rect_filled(row, radius(10), Tokens::button_hover());
                }
                let ink = if on { Tokens::text_strong() } else { Tokens::text_dim() };
                let shown = if *label == "Isolate" && isolating { "Exit Isolation" } else { *label };
                p.text(row.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, crate::i18n::tr_s(shown), theme::body(15.0), ink);
                if on && resp.clicked() {
                    chosen = Some(*label);
                }
                y += ROW;
            }
        }
    });
    let outside = ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|q| !menu.contains(q) && !more.contains(q)));
    if chosen.is_some() || outside {
        ws.items_menu = None;
    }
    let body = ws.session.selection.iter().find_map(|p| p.body());
    match chosen {
        Some("Invert Body Visibility") => ws.invert_body_visibility(),
        Some("Show Hidden Bodies") => ws.show_hidden_bodies(),
        Some("New Drawing...") => ws.ui_action(UiAction::CreateDrawing),
        Some("Reveal Selection") => ws.ui_action(UiAction::RevealInItems),
        Some("Zoom to") => ws.zoom_to(body),
        Some("Isolate") => ws.ui_action(UiAction::Isolate),
        Some("Show/Hide") => {
            let items: Vec<shapecraft_doc::ItemId> = ws.session.selection.iter().filter_map(|p| p.item()).collect();
            ws.show_hide_items(items);
        }
        _ => {}
    }
}

/// The opacity slider over a picture's row, its point at the number it opened from.
pub(super) fn image_opacity(ws: &mut Workspace, ui: &mut Ui) {
    let Some((id, tip, before)) = ws.image_opacity else { return };
    let Some(now) = ws.session.doc.image(id).map(|i| i.opacity) else {
        ws.image_opacity = None;
        return;
    };
    let card = Rect::from_min_size(pos2((tip.x - 100.0).max(4.0), tip.y - 85.0), vec2(200.0, 76.0));
    let mut to = None;
    let mut let_go = false;
    egui::Area::new(ui.scope_id().with("image-opacity")).fixed_pos(card.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        ui.allocate_rect(card, Sense::click());
        let p = ui.painter().clone().with_clip_rect(card.expand(24.0));
        let fill = theme::c(0x5c5a5c);
        p.rect_filled(card.translate(vec2(0.0, 5.0)), radius(10), Color32::from_black_alpha(70));
        p.rect_filled(card, radius(9), fill);
        let foot = [pos2(tip.x - 11.0, card.bottom() - 0.5), pos2(tip.x + 11.0, card.bottom() - 0.5), tip];
        p.add(egui::Shape::convex_polygon(foot.to_vec(), fill, Stroke::NONE));
        p.text(card.min + vec2(16.0, 29.0), Align2::LEFT_CENTER, crate::i18n::tr_s("Opacity"), theme::body(15.0), Tokens::text_strong());
        let (left, right, y) = (card.left() + 16.0, card.right() - 16.0, card.top() + 50.0);
        let resp = ui.interact(
            Rect::from_min_max(pos2(left - 8.0, y - 14.0), pos2(right + 8.0, y + 14.0)),
            ui.scope_id().with("image-opacity-slider"),
            Sense::click_and_drag(),
        );
        // The knob stays whole on the track.
        let (lo, hi) = (left + 10.0, right - 10.0);
        let knob = pos2(lo + (hi - lo) * now, y);
        p.line_segment([pos2(left, y), pos2(right, y)], Stroke::new(4.0, theme::c(0x6f6d6f)));
        p.line_segment([pos2(left, y), knob], Stroke::new(4.0, Tokens::accent()));
        p.circle_filled(knob + vec2(0.0, 1.0), 10.5, Color32::from_black_alpha(60));
        p.circle_filled(knob, 10.0, Color32::WHITE);
        if (resp.is_pointer_button_down_on() || resp.dragged() || resp.clicked())
            && let Some(q) = resp.interact_pointer_pos()
        {
            to = Some(((q.x - lo) / (hi - lo)).clamp(0.0, 1.0));
        }
        let_go = resp.drag_stopped() || resp.clicked();
    });
    // The picture follows the slider; letting go makes it one step.
    if let (Some(to), Some(i)) = (to, ws.session.doc.image_mut(id)) {
        i.opacity = to;
        ws.image_opacity = Some((id, tip, before.or(Some(now))));
    }
    if let_go && let Some((.., Some(was))) = ws.image_opacity {
        let to = ws.session.doc.image(id).map_or(was, |i| i.opacity);
        if let Some(i) = ws.session.doc.image_mut(id) {
            i.opacity = was;
        }
        ws.image_opacity = Some((id, tip, None));
        let _ = ws.run("image_settings", json!({ "image": id.0, "opacity": to }));
    }
    let outside = !ws.just_opened()
        && ui.input(|i| {
            i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !card.contains(q)) || i.key_pressed(egui::Key::Escape)
        });
    if outside {
        ws.image_opacity = None;
    }
}

/// What a row of the Items list picks: its item, or everything in a folder.
fn row_picks(doc: &shapecraft_doc::Document, id: shapecraft_doc::ItemId) -> Vec<Pick> {
    let pick_of = |item: shapecraft_doc::ItemId| -> Option<Pick> {
        if doc.body(item).is_some() {
            Some(Pick::Body { body: item })
        } else if doc.sketch(item).is_some() {
            Some(Pick::Sketch { sketch: item })
        } else if doc.plane(item).is_some() {
            Some(Pick::Plane { plane: item })
        } else if doc.axes.iter().any(|a| a.id == item) {
            Some(Pick::Axis { axis: item })
        } else if doc.image(item).is_some() {
            Some(Pick::Image { image: item })
        } else {
            doc.light(item).map(|_| Pick::Light { light: item })
        }
    };
    match doc.folder(id) {
        Some(_) => doc.folder_items_deep(id).into_iter().filter_map(pick_of).collect(),
        None => pick_of(id).into_iter().collect(),
    }
}

/// The selection after a click on a row with ⇧ (every row from the nearest picked one to this one joins it) or ⌘ (the
/// row joins it, or leaves it).
fn with_row(ws: &Workspace, order: &[shapecraft_doc::ItemId], id: shapecraft_doc::ItemId, range: bool) -> Vec<Pick> {
    let doc = &ws.session.doc;
    let mut all = ws.session.selection.clone();
    let picked = |row: shapecraft_doc::ItemId, all: &[Pick]| {
        let of = row_picks(doc, row);
        !of.is_empty() && of.iter().all(|p| all.contains(p))
    };
    if !range && picked(id, &all) {
        let gone = row_picks(doc, id);
        all.retain(|p| !gone.contains(p));
        return all;
    }
    // Of two picked rows as near, the one above.
    let to = order.iter().position(|row| *row == id);
    let from = to.filter(|_| range).and_then(|to| (0..order.len()).filter(|i| picked(order[*i], &all)).min_by_key(|i| i.abs_diff(to)));
    let rows = match (from, to) {
        (Some(a), Some(b)) => order.get(a.min(b)..=a.max(b)).unwrap_or(&[]),
        _ => &[id][..],
    };
    for p in rows.iter().flat_map(|row| row_picks(doc, *row)) {
        if !all.contains(&p) {
            all.push(p);
        }
    }
    all
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod rename_tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, Pos2};
    use shapecraft_doc::ItemId;
    use std::sync::Arc;

    fn frame(ctx: &egui::Context, ws: &mut Workspace, events: Vec<Event>) {
        let input =
            egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
    }

    fn click(ctx: &egui::Context, ws: &mut Workspace, at: Pos2, button: PointerButton) {
        frame(ctx, ws, vec![Event::PointerMoved(at)]);
        frame(ctx, ws, vec![Event::PointerButton { pos: at, button, pressed: true, modifiers: Modifiers::NONE }]);
        frame(ctx, ws, vec![Event::PointerButton { pos: at, button, pressed: false, modifiers: Modifiers::NONE }]);
    }

    fn type_name(ctx: &egui::Context, ws: &mut Workspace, name: &str) {
        frame(ctx, ws, Vec::new());
        frame(ctx, ws, vec![Event::Text(name.into())]);
        let enter = |pressed| Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        frame(ctx, ws, vec![enter(true), enter(false)]);
        frame(ctx, ws, Vec::new());
    }

    /// A workspace with Body 01 and its sketch, the Items list open, and where row `i` (newest first) sits.
    fn setup() -> (egui::Context, Workspace, impl Fn(&Workspace, usize) -> Pos2) {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "M");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.session.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
        ws.session.execute("circle", &json!({"center": [30, 0], "radius": 4})).unwrap();
        let k = ws.session.active_sketch.unwrap().0;
        ws.session.execute("extrude", &json!({"sketch": k, "region": 0, "distance": 5})).unwrap();
        ws.session.selection.clear();
        ws.show_items = true;
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, &mut ws, Vec::new());
        }
        let row = |ws: &Workspace, i: usize| pos2(Tokens::GAP + 90.0, ws.left_top - 1.0 + 74.0 + Tokens::ROW_H * (i as f32 + 0.5));
        (ctx, ws, row)
    }

    fn names(ws: &Workspace) -> Vec<String> {
        let d = &ws.session.doc;
        d.bodies
            .iter()
            .map(|b| d.item_name(b.id).unwrap_or_default().to_string())
            .chain(d.sketches.iter().map(|s| d.item_name(s.id).unwrap_or_default().to_string()))
            .collect()
    }

    /// #109: with rows picked, ⌘G (Item ▸ New Folder with Selection) puts them in a new folder, where they were.
    #[test]
    fn folders_above_a_hidden_item_count_as_partly_hidden() {
        let (_, mut ws, _) = setup();
        let body = ws.session.doc.bodies[0].id;
        let (inner, outer, empty) = (ws.session.doc.alloc_id(), ws.session.doc.alloc_id(), ws.session.doc.alloc_id());
        for (id, items) in [(inner, vec![body]), (outer, vec![inner]), (empty, vec![])] {
            ws.session.doc.folders.push(shapecraft_doc::Folder { id, name: "F".into(), items, visible: true });
        }
        let parents = std::collections::BTreeMap::from([(body, inner), (inner, outer)]);
        assert!(partly_hidden(&ws.session.doc, &parents).is_empty());
        ws.session.doc.bodies[0].visible = false;
        assert_eq!(partly_hidden(&ws.session.doc, &parents), [inner, outer].into());
        // A hidden folder marks those above it, not itself.
        ws.session.doc.bodies[0].visible = true;
        ws.session.doc.folders.iter_mut().find(|f| f.id == inner).unwrap().visible = false;
        assert_eq!(partly_hidden(&ws.session.doc, &parents), [outer].into());
    }

    #[test]
    fn new_folder_with_selection_takes_the_picked_rows() {
        let (ctx, mut ws, _) = setup();
        let body = ws.session.doc.bodies[0].id;
        let sketch = ws.session.doc.sketches[0].id;
        ws.session.selection = vec![Pick::Body { body }, Pick::Sketch { sketch }];
        ws.ui_action(crate::workspace::toolbar::UiAction::NewFolderWithSelection);
        frame(&ctx, &mut ws, Vec::new());
        let doc = &ws.session.doc;
        assert_eq!(doc.folders.len(), 1, "one new folder");
        let f = doc.folders[0].id;
        assert_eq!(doc.folder_of(body), Some(f));
        assert_eq!(doc.folder_of(sketch), Some(f));
        // A row right-clicked outside the selection goes in alone; the folder as a whole is one row now.
        ws.session.selection = vec![Pick::Body { body }, Pick::Sketch { sketch }];
        assert_eq!(picked_rows(&ws), vec![f]);
        ws.new_folder_with_selection(Some(body));
        assert_eq!(ws.session.doc.folders.len(), 2);
        assert_eq!(ws.session.doc.folder_of(f), Some(ws.session.doc.folders[1].id));
    }

    /// #109: dragging one of several picked rows onto a folder takes them all in.
    #[test]
    fn dragging_picked_rows_moves_them_all() {
        let (ctx, mut ws, row) = setup();
        let body = ws.session.doc.bodies[0].id;
        let sketch = ws.session.doc.sketches[0].id;
        let folder = ws.session.execute("new_folder", &json!({})).unwrap().value["folder"].as_u64().unwrap();
        frame(&ctx, &mut ws, Vec::new());
        ws.session.selection = vec![Pick::Body { body }, Pick::Sketch { sketch }];
        // Rows (newest first): the folder at the top, then the body and the sketch.
        let rows: Vec<Pos2> = (0..3).map(|i| row(&ws, i)).collect();
        let (from, to) = (rows[1], rows[0]);
        frame(&ctx, &mut ws, vec![Event::PointerMoved(from)]);
        frame(
            &ctx,
            &mut ws,
            vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }],
        );
        for k in 1..=8 {
            frame(&ctx, &mut ws, vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
        }
        frame(
            &ctx,
            &mut ws,
            vec![Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }],
        );
        frame(&ctx, &mut ws, Vec::new());
        let doc = &ws.session.doc;
        let f = Some(shapecraft_doc::ItemId(folder));
        assert_eq!((doc.folder_of(body), doc.folder_of(sketch)), (f, f), "{:?}", doc.folders);
        // One undo takes the drop back.
        ws.session.execute("undo", &json!({})).unwrap();
        assert_eq!(ws.session.doc.folder_of(body), None);
    }

    /// #46: right-click a row, Rename, type, Return: the item takes the new name.
    #[test]
    fn right_click_rename_renames_each_row() {
        for i in 0..2 {
            let (ctx, mut ws, row) = setup();
            let at = row(&ws, i);
            click(&ctx, &mut ws, at, PointerButton::Secondary);
            assert!(ws.item_menu.is_some(), "row {i}: the row's menu opens");
            // Rename follows New Folder with Item, Show/Hide and Isolate: 24 px rows from the pointer.
            click(&ctx, &mut ws, at + vec2(20.0, 24.0 * 3.0 + 12.0), PointerButton::Primary);
            assert!(ws.renaming.is_some(), "row {i}: renaming started");
            type_name(&ctx, &mut ws, "Lid");
            assert!(names(&ws).iter().any(|n| n == "Lid"), "row {i}: renamed, names now {:?}", names(&ws));
        }
    }

    /// #232: Isolate in a row's menu keeps every picked row, a sketch and a body here; from a row that isn't picked, only
    /// that one.
    #[test]
    fn right_click_isolate_takes_the_picked_rows() {
        let (ctx, mut ws, row) = setup();
        let (body, sketch) = (ws.session.doc.bodies[0].id, ws.session.doc.sketches[0].id);
        let shown = |ws: &Workspace| (ws.isolation_shows(body), ws.isolation_shows(sketch));
        for i in 0..2 {
            for picks in [vec![Pick::Body { body }, Pick::Sketch { sketch }], Vec::new()] {
                let both = !picks.is_empty();
                ws.isolated = None;
                ws.session.selection = picks;
                frame(&ctx, &mut ws, Vec::new());
                let at = row(&ws, i);
                click(&ctx, &mut ws, at, PointerButton::Secondary);
                let (on, _) = ws.item_menu.unwrap();
                click(&ctx, &mut ws, at + vec2(20.0, 24.0 * 2.0 + 12.0), PointerButton::Primary);
                assert!(ws.isolated.is_some(), "Isolate is on");
                assert_eq!(shown(&ws), (both || on == body, both || on == sketch), "row {i}");
            }
        }
    }

    fn edit_sketch_from_items(ctx: &egui::Context, ws: &mut Workspace, row: Pos2, sketch: ItemId) {
        click(ctx, ws, row, PointerButton::Secondary);
        let (id, at) = ws.item_menu.unwrap();
        assert_eq!(id, sketch);
        // Edit Sketch follows the first four menu entries.
        click(ctx, ws, at + vec2(20.0, 24.0 * 4.0 + 12.0), PointerButton::Primary);
        assert!(ws.item_menu.is_none());
    }

    #[test]
    fn items_edit_sketch_rebuilds_the_existing_extrusion() {
        let (ctx, mut ws, row) = setup();
        let sketch = ws.session.doc.sketches[0].id;
        let body = ws.session.doc.bodies[0].id;
        let volume = |ws: &Workspace| {
            let body = ws.session.doc.body(body).unwrap();
            ws.session.kernel.mass_props(&body.shape).unwrap().volume
        };
        assert!((volume(&ws) - 500.0).abs() < 1e-6);

        let at = row(&ws, 1);
        edit_sketch_from_items(&ctx, &mut ws, at, sketch);
        assert_eq!(ws.session.active_sketch, Some(sketch));
        assert!(ws.session.doc.body(body).is_some());
        assert_eq!(
            ws.session.doc.future.first().map(|step| step.kind.as_str()),
            Some("extrude"),
            "the original extrusion should wait for the sketch edit"
        );
        ws.run("set_entity", json!({"sketch": sketch.0, "entity": 0, "value": {"type": "rectangle", "min": [0, 0], "max": [20, 10]}}))
            .unwrap();
        assert!((volume(&ws) - 1000.0).abs() < 1e-6);

        edit_sketch_from_items(&ctx, &mut ws, at, sketch);
        assert!(ws.session.editing_past());
        assert!((volume(&ws) - 1000.0).abs() < 1e-6);
        ws.run("exit_sketching", json!({})).unwrap();
        assert!(ws.session.doc.future.is_empty());
        let kinds: Vec<_> = ws.session.doc.history.iter().filter(|step| !step.quiet).map(|step| step.kind.as_str()).collect();
        assert_eq!(kinds, ["sketch", "extrude"]);
        assert!((volume(&ws) - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn items_edit_sketch_finishes_the_previous_sketch() {
        let (ctx, mut ws, row) = setup();
        let first = ws.session.doc.sketches[0].id;
        ws.run("sketch", json!({"plane": "xy"})).unwrap();
        let second = ws.session.active_sketch.unwrap();
        ws.run("rectangle", json!({"corner": [40, 0], "opposite": [50, 10]})).unwrap();
        ws.run("exit_sketching", json!({})).unwrap();

        let second_row = row(&ws, 0);
        edit_sketch_from_items(&ctx, &mut ws, second_row, second);
        ws.run("circle", json!({"center": [70, 0], "radius": 2})).unwrap();
        let first_row = row(&ws, 2);
        edit_sketch_from_items(&ctx, &mut ws, first_row, first);
        assert_eq!(ws.session.active_sketch, Some(first));
        assert_eq!(ws.session.doc.future.first().map(|step| step.kind.as_str()), Some("extrude"));
        ws.run("exit_sketching", json!({})).unwrap();
        assert!(ws.session.doc.sketch(second).unwrap().entities.iter().any(|entity| {
            matches!(entity, shapecraft_doc::SketchEntity::Circle { center, radius } if *center == glam::DVec2::new(70.0, 0.0) && *radius == 2.0)
        }));
    }

    #[test]
    fn items_edit_sketch_opens_a_sketch_kept_after_merging_steps() {
        let (ctx, mut ws, row) = setup();
        let sketch = ws.session.doc.sketches[0].id;
        ws.run("merge_steps", json!({"keep_sketches": true})).unwrap();
        let at = row(&ws, 1);
        edit_sketch_from_items(&ctx, &mut ws, at, sketch);
        assert_eq!(ws.session.active_sketch, Some(sketch));
        assert!(ws.session.doc.future.is_empty());
    }

    #[test]
    fn items_edit_sketch_respects_a_breakpoint() {
        let (ctx, mut ws, row) = setup();
        let sketch = ws.session.doc.sketches[0].id;
        let doc = &mut ws.session.doc;
        let sketch_step = doc.history.remove(0);
        doc.future =
            vec![shapecraft_doc::HistoryStep { kind: shapecraft_engine::history::BREAKPOINT.into(), ..Default::default() }, sketch_step];

        let at = row(&ws, 1);
        edit_sketch_from_items(&ctx, &mut ws, at, sketch);
        assert_eq!(ws.session.active_sketch, None);
        assert!(ws.session.at_breakpoint());
    }

    #[test]
    fn items_edit_sketch_opens_the_first_step_for_the_same_sketch() {
        let (ctx, mut ws, row) = setup();
        let sketch = ws.session.doc.sketches[0].id;
        ws.session.active_sketch = Some(sketch);
        ws.run("circle", json!({"center": [50, 0], "radius": 2})).unwrap();
        ws.run("exit_sketching", json!({})).unwrap();
        assert_eq!(ws.session.doc.history.last().unwrap().sketch, Some(sketch));

        let at = row(&ws, 1);
        edit_sketch_from_items(&ctx, &mut ws, at, sketch);
        assert_eq!(ws.session.active_sketch, Some(sketch));
        assert_eq!(ws.session.doc.future.first().map(|step| step.kind.as_str()), Some("extrude"));
    }

    fn press(ctx: &egui::Context, ws: &mut Workspace, key: Key, modifiers: Modifiers) {
        let ev = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        frame(ctx, ws, vec![ev(true), ev(false)]);
        frame(ctx, ws, Vec::new());
    }

    /// Once a row was clicked, ↑/↓ walk the rows picking each (a sketch is picked, not opened), and Return
    /// renames the row the keys are on. A search narrows the list by name.
    #[test]
    fn arrow_keys_walk_the_rows_and_return_renames() {
        let (ctx, mut ws, row) = setup();
        let at = row(&ws, 0);
        click(&ctx, &mut ws, at, PointerButton::Primary);
        let first = ws.items_cursor.unwrap();
        press(&ctx, &mut ws, Key::ArrowDown, Modifiers::NONE);
        let second = ws.items_cursor.unwrap();
        assert_ne!(first, second);
        assert!(ws.session.selection.iter().any(|p| p.item() == Some(second)), "{:?}", ws.session.selection);
        assert!(ws.session.active_sketch.is_none() || ws.session.doc.sketch(second).is_none(), "a sketch isn't opened");
        press(&ctx, &mut ws, Key::ArrowUp, Modifiers::NONE);
        assert_eq!(ws.items_cursor, Some(first));
        press(&ctx, &mut ws, Key::Enter, Modifiers::NONE);
        assert!(matches!(ws.renaming, Some((Some(id), ..)) if id == first));
        type_name(&ctx, &mut ws, "Base");
        assert_eq!(ws.session.doc.item_name(first), Some("Base"));
        // Searching keeps the matching rows only.
        ws.items_search = "bas".into();
        frame(&ctx, &mut ws, Vec::new());
        ws.items_cursor = None;
        click(&ctx, &mut ws, at, PointerButton::Primary);
        assert_eq!(ws.items_cursor, Some(first));
        press(&ctx, &mut ws, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(ws.items_cursor, Some(first), "it's the only row");
    }

    /// ⇧ picks every row from the nearest picked one, ⌘ adds a row or takes it out, whatever was picked before staying.
    #[test]
    fn shift_picks_a_range_and_command_toggles_a_row() {
        let mut ws = Workspace::new(
            shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "M"),
            crate::settings::Settings::default(),
        );
        for i in 0..5 {
            let at =
                json!({"kind": "box", "at": [i * 20, 0, 0], "normal": [0, 0, 1], "x": [1, 0, 0], "length": 10, "width": 10, "height": 10});
            ws.session.execute("primitive", &at).unwrap();
        }
        let order: Vec<shapecraft_doc::ItemId> = ws.session.doc.bodies.iter().map(|b| b.id).collect();
        let picked = |ws: &Workspace| -> Vec<usize> {
            let mut at: Vec<usize> =
                ws.session.selection.iter().filter_map(|p| order.iter().position(|id| *p == Pick::Body { body: *id })).collect();
            at.sort_unstable();
            at
        };
        ws.session.selection = row_picks(&ws.session.doc, order[0]);
        let steps: [(usize, bool, &[usize]); 5] = [
            (4, false, &[0, 4]),
            (2, true, &[0, 1, 2, 4]), // as near to both: from the one above
            (1, false, &[0, 2, 4]),
            (4, false, &[0, 2]),
            (4, true, &[0, 2, 3, 4]),
        ];
        for (row, range, then) in steps {
            ws.session.selection = with_row(&ws, &order, order[row], range);
            assert_eq!(picked(&ws), then, "row {row}");
        }
    }

    /// Typing in "Search Items" filters; Escape there empties the field and goes no further (the open sketch stays).
    #[test]
    fn escape_in_the_search_field_only_clears_it() {
        let (ctx, mut ws, _) = setup();
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.session.execute("line", &json!({"a": [-30, -30], "b": [-10, -30]})).unwrap();
        frame(&ctx, &mut ws, Vec::new());
        let open = ws.session.active_sketch;
        assert!(open.is_some());
        let field = pos2(Tokens::GAP + 90.0, ws.left_top - 1.0 + 45.5);
        click(&ctx, &mut ws, field, PointerButton::Primary);
        frame(&ctx, &mut ws, vec![Event::Text("body".into())]);
        frame(&ctx, &mut ws, Vec::new());
        assert_eq!(ws.items_search, "body");
        press(&ctx, &mut ws, Key::Escape, Modifiers::NONE);
        assert_eq!(ws.items_search, "");
        assert_eq!(ws.session.active_sketch, open, "the sketch stays open");
    }

    /// F2 renames what's picked; with nothing picked it renames nothing, the project least of all.
    #[test]
    fn f2_renames_the_picked_item_and_never_the_project() {
        let (ctx, mut ws, _) = setup();
        press(&ctx, &mut ws, Key::F2, Modifiers::NONE);
        assert!(ws.renaming.is_none());
        assert_eq!(ws.toasts.last().map(|t| t.text.as_str()), Some("Select something to rename"));
        let body = ws.session.doc.bodies[0].id;
        // A face picked in the view stands for its body.
        ws.session.selection = vec![Pick::Face { body, face: 0 }];
        ws.show_items = false;
        press(&ctx, &mut ws, Key::F2, Modifiers::NONE);
        assert!(matches!(ws.renaming, Some((Some(id), ..)) if id == body));
        type_name(&ctx, &mut ws, "Lid");
        assert_eq!(ws.session.doc.item_name(body), Some("Lid"));
        assert_eq!(ws.session.doc.name, "M");
    }

    /// The row's folders open for it, however deep; a name being typed for something with no row lets the keyboard go.
    #[test]
    fn renaming_inside_closed_folders_opens_them() {
        let (ctx, mut ws, _) = setup();
        let body = ws.session.doc.bodies[0].id;
        let inner = ws.session.execute("new_folder", &json!({"items": [body.0]})).unwrap().value["folder"].as_u64().unwrap();
        ws.session.execute("new_folder", &json!({"items": [inner]})).unwrap();
        ws.session.selection = vec![Pick::Body { body }];
        ws.items_expanded.clear();
        ws.items_filter = 2;
        frame(&ctx, &mut ws, Vec::new());
        press(&ctx, &mut ws, Key::F2, Modifiers::NONE);
        assert!(matches!(ws.renaming, Some((Some(id), ..)) if id == body), "the body, not the folder it's alone in");
        frame(&ctx, &mut ws, Vec::new());
        assert!(ws.renaming.is_some(), "its row is there to type in");
        type_name(&ctx, &mut ws, "Deep");
        assert_eq!(ws.session.doc.item_name(body), Some("Deep"));

        ws.items_expanded.clear();
        ws.renaming = Some((Some(body), "Deep".into(), true));
        frame(&ctx, &mut ws, Vec::new());
        assert!(ws.renaming.is_none(), "no row, no rename holding the keys");
        ws.renaming = Some((Some(body), "Deep".into(), true));
        ws.show_items = false;
        frame(&ctx, &mut ws, Vec::new());
        assert!(ws.renaming.is_none(), "no list either");
    }

    /// Tab keeps the name and goes on to the row below, ⇧Tab to the one above; the last row's Tab just ends it.
    #[test]
    fn tab_goes_on_to_the_next_name() {
        let (ctx, mut ws, row) = setup();
        let at = row(&ws, 0);
        click(&ctx, &mut ws, at, PointerButton::Primary);
        press(&ctx, &mut ws, Key::F2, Modifiers::NONE);
        let Some((Some(first), ..)) = ws.renaming.clone() else { panic!("renaming") };
        frame(&ctx, &mut ws, vec![Event::Text("One".into())]);
        press(&ctx, &mut ws, Key::Tab, Modifiers::NONE);
        let Some((Some(second), ..)) = ws.renaming.clone() else { panic!("the next row's") };
        assert_ne!(first, second);
        frame(&ctx, &mut ws, vec![Event::Text("Two".into())]);
        press(&ctx, &mut ws, Key::Tab, Modifiers::SHIFT);
        assert!(matches!(ws.renaming, Some((Some(id), ..)) if id == first), "back up");
        type_name(&ctx, &mut ws, "Uno");
        assert_eq!(ws.session.doc.item_name(first), Some("Uno"));
        assert_eq!(ws.session.doc.item_name(second), Some("Two"));
        assert!(ws.renaming.is_none());
    }

    /// A click on the empty space under the rows clears the selection, like a click on nothing in the view.
    #[test]
    fn click_below_the_rows_clears_the_selection() {
        let (ctx, mut ws, row) = setup();
        let at = row(&ws, 0);
        click(&ctx, &mut ws, at, PointerButton::Primary);
        assert!(ws.session.selection.iter().any(|p| p.item().is_some()), "a row's click picks its item");
        let empty_at = row(&ws, 5);
        click(&ctx, &mut ws, empty_at, PointerButton::Primary);
        assert!(ws.session.selection.iter().all(|p| p.item().is_none()), "the empty space below the rows clears the selection");
    }

    /// #46: a double click on a body's row renames it; on a sketch's row it opens the sketch, and renaming stays
    /// in the row's menu.
    #[test]
    fn double_click_renames_a_body_and_opens_a_sketch() {
        let (ctx, mut ws, row) = setup();
        let body = ws.session.doc.bodies[0].id;
        let rows = [row(&ws, 0), row(&ws, 1)];
        for at in rows {
            click(&ctx, &mut ws, at, PointerButton::Primary);
            click(&ctx, &mut ws, at, PointerButton::Primary);
            if matches!(ws.renaming, Some((Some(id), ..)) if id == body) {
                type_name(&ctx, &mut ws, "Lid");
                assert_eq!(ws.session.doc.item_name(body), Some("Lid"));
            } else {
                assert!(ws.session.active_sketch.is_some(), "a sketch row's double click opens the sketch");
                let _ = ws.run("exit_sketching", json!({}));
                ws.session.selection.clear();
                ws.end_model_tool();
                frame(&ctx, &mut ws, Vec::new());
            }
        }
        assert_eq!(ws.session.doc.item_name(body), Some("Lid"), "the body's row was renamed");
    }
}

/// A picture's row icon: its middle square, scaled down once per picture (they can be tens of megapixels).
fn picture_icon(ws: &mut Workspace, ctx: &egui::Context, id: shapecraft_doc::ItemId) -> Option<egui::TextureId> {
    const SIDE: u32 = 66; // 22 pt on a 3x screen
    let pixels = &ws.session.doc.images.iter().find(|i| i.id == id)?.pixels;
    if let Some((_, tex)) = ws.picture_icons.get(&id.0).filter(|(px, _)| std::sync::Arc::ptr_eq(px, pixels)) {
        return Some(tex.id());
    }
    let (w, h, ref px) = **pixels;
    let side = w.min(h);
    if side == 0 || px.len() != w as usize * h as usize * 4 {
        return None;
    }
    let (left, top) = ((w - side) / 2, (h - side) / 2);
    let span = |at: u32| {
        let a = (u64::from(at) * u64::from(side) / u64::from(SIDE)) as u32;
        let b = (u64::from(at + 1) * u64::from(side) / u64::from(SIDE)) as u32;
        a..b.max(a + 1)
    };
    let mut small = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            // Colours weighted by their opacity, so a see-through edge doesn't darken.
            let (mut sum, mut alpha, mut n) = ([0u64; 3], 0u64, 0u64);
            for row in span(y) {
                for col in span(x) {
                    let at = ((top + row) as usize * w as usize + (left + col) as usize) * 4;
                    let a = u64::from(px[at + 3]);
                    for (s, c) in sum.iter_mut().zip(&px[at..at + 3]) {
                        *s += u64::from(*c) * a;
                    }
                    alpha += a;
                    n += 1;
                }
            }
            small.extend(sum.map(|s| (s / alpha.max(1)) as u8));
            small.push((alpha / n.max(1)) as u8);
        }
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([SIDE as usize, SIDE as usize], &small);
    let tex = ctx.load_texture(format!("picture-{}", id.0), image, egui::TextureOptions::LINEAR);
    let shown = tex.id();
    ws.picture_icons.insert(id.0, (pixels.clone(), tex));
    Some(shown)
}
