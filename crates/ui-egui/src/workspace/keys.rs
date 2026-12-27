//! Keyboard handling: typed values, custom shortcuts, and every key the workspace answers.

use serde_json::json;
use shapecraft_doc::Pick;
use shapecraft_render::StandardView;

use super::toolbar::{Action, ToolKind, UiAction};
use super::tools::{self, Tool};
use super::{Workspace, area, shortcuts};

impl Workspace {
    /// Whether a popup or window that takes the keyboard is open.
    pub(super) fn popup_takes_keys(&self) -> bool {
        self.keys_blocked
            || self.importing.is_some()
            || self.working.is_some()
            || self.search.is_some()
            || self.renaming.is_some()
            || self.view_rename.is_some()
            || self.variables_dialog.is_some()
            || self.var_menu.is_some()
            || self.var_create.is_some()
            || self.prefs_open
            || self.nav_presets.is_some()
            || self.help_open
            || self.badge_menu.is_some()
            || self.print.menu.is_some()
            || self.video_dialog.is_some()
            || self.video_job.is_some()
    }

    pub(super) fn keyboard(&mut self, ui: &mut egui::Ui) {
        // Tab while typing a value goes to the tool's next field (a rectangle's height), not to egui's focus
        // traversal, which would hand the keyboard to some text field and swallow the rest of the value. Before
        // anything is typed it would swallow the value to come.
        // So does Tab while a selection box is dragged: it cycles the box's filter (#119), and egui moving the focus to
        // a search field would swallow the filter keys after it.
        if (self.numeric.is_some() || self.takes_values() || self.area.is_some())
            && ui.input(|i| i.key_pressed(egui::Key::Tab))
            && let Some(id) = ui.memory(|m| m.focused())
        {
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        // (A popup open when the frame began had this frame's keys, even if one of them just closed it: the Escape
        // that closes Search doesn't also leave the sketch.)
        if self.popup_had_keys || self.field_had_keys || self.popup_takes_keys() || ui.ctx().egui_wants_keyboard_input() {
            if let Some(t) = self.clip_out.take() {
                ui.ctx().copy_text(t);
            }
            return;
        }
        let events = ui.input(|i| i.events.clone());
        // A Space that went up where we didn't see it (focus left the window) lets the hand go.
        if self.space_pan.is_some()
            && !ui.input(|i| i.key_down(egui::Key::Space))
            && !events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Space, .. }))
        {
            self.space_pan = None;
        }
        for ev in events {
            match ev {
                // Figma's hand (#31): Space held pans with a left drag; let go without a drag, it's a Space tap.
                egui::Event::Key { key: egui::Key::Space, pressed: true, modifiers, .. }
                    if self.settings.preset().space_pan && modifiers.is_none() && self.numeric.is_none() =>
                {
                    if self.space_pan.is_none() {
                        self.space_pan = Some(false);
                    }
                }
                egui::Event::Key { key: egui::Key::Space, pressed: false, .. } if self.space_pan.is_some() => {
                    if self.space_pan.take() == Some(false) {
                        self.key(egui::Key::Space, egui::Modifiers::NONE);
                    }
                }
                // An open value field has the clipboard, as any text field.
                egui::Event::Copy | egui::Event::Cut if self.numeric.is_some() => {
                    let text = self.field_selected();
                    if !text.is_empty() {
                        self.clip_out = Some(text);
                        if matches!(ev, egui::Event::Cut) {
                            self.type_at_caret("");
                        }
                    }
                }
                egui::Event::Paste(text) if self.numeric.is_some() => self.paste_value(&text),
                // ⌘C / ⌘V reach us as Copy / Paste (text fields have had their turn above).
                egui::Event::Cut
                    if self.drawings.is_none() && !self.visualizing && !self.printing && !self.session.selection.is_empty() =>
                {
                    self.cut_items()
                }
                egui::Event::Copy
                    if self.drawings.is_none() && !self.visualizing && !self.printing && !self.session.selection.is_empty() =>
                {
                    self.copy_items()
                }
                egui::Event::Paste(text) if self.drawings.is_none() && !self.visualizing && !self.printing => {
                    self.paste_text(&text);
                }
                egui::Event::Text(text) if self.takes_values() || self.dim_edit.is_some() => {
                    for ch in text.chars() {
                        self.type_numeric(ch);
                    }
                }
                // Held down, a sketch tool's key doesn't run through the tool's types.
                egui::Event::Key {
                    key: egui::Key::R | egui::Key::C | egui::Key::G | egui::Key::I,
                    pressed: true,
                    repeat: true,
                    modifiers: egui::Modifiers::NONE,
                    ..
                } => {}
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    // A customised key runs its command first (Keyboard Shortcuts ▸ Save Changes).
                    let combo = shortcuts::combo(key, modifiers);
                    let custom = self.settings.custom_keys.iter().find(|(_, k)| *k == combo).map(|(label, _)| label.clone());
                    match custom {
                        Some(label) if !self.show_shortcuts => shortcuts::run_label(self, &label),
                        _ => self.key(key, modifiers),
                    }
                }
                _ => {}
            }
        }
        if let Some(t) = self.clip_out.take() {
            ui.ctx().copy_text(t);
        }
    }

    /// One typed character into the value field. A digit, point, minus or "(" opens it (a letter alone doesn't, as
    /// observed: letters are shortcuts); once open it takes anything an expression holds: variable names, units,
    /// operators, brackets, feet ' and inches ". A value filled from a clicked pill is replaced by the first key;
    /// otherwise the character goes in at the caret.
    pub(super) fn type_numeric(&mut self, ch: char) {
        let opens = ch.is_ascii_digit() || matches!(ch, '.' | '-' | ',' | '(');
        let open = self.numeric.is_some();
        let more = open && (ch.is_ascii_alphanumeric() || " +-*/^()_.,'\"°×÷−".contains(ch));
        if opens || more {
            // A leading space does nothing.
            let (a, b) = self.field_caret();
            let blank = ch == ' ' && a.min(b) == 0;
            let mut buf = [0; 4];
            self.type_at_caret(if blank { "" } else { ch.encode_utf8(&mut buf) });
        }
    }

    /// The variable picked in the value box's list goes in where the typing is (a value filled from a pill is
    /// replaced) (#11).
    pub(super) fn insert_variable(&mut self, name: &str) {
        self.type_at_caret(name);
    }

    /// Pasted text goes into the open value field at the caret, leaving out what a value can't hold.
    fn paste_value(&mut self, text: &str) {
        for ch in text.trim().chars() {
            self.type_numeric(ch);
        }
    }

    /// Makes the variable the value box named before it existed, its value read like a value box's (a bare
    /// length in the project's unit), then applies the box as Return would (#12).
    pub(super) fn create_variable(&mut self, name: &str, value: &str, kind: shapecraft_doc::VarKind) -> Result<(), String> {
        let doc = &self.session.doc;
        let stored = shapecraft_doc::expr::with_units(value, &doc.variables, kind, doc.units.scale(), doc.units.suffix())?;
        let k = kind.label().to_lowercase();
        self.session.execute("set_variable", &json!({ "name": name, "value": stored, "kind": k })).map_err(|e| e.to_string())?;
        self.numeric_error = None;
        self.key(egui::Key::Enter, egui::Modifiers::NONE);
        Ok(())
    }

    /// A sketch tool's key: starts the tool as its last picked type; pressed again while it's armed, goes on to the next
    /// type and around.
    fn start_or_cycle(&mut self, kind: ToolKind) {
        use tools::PointShape::{Circle2, Circle3};
        let (label, armed) = match kind {
            ToolKind::Rectangle => ("Rectangle", matches!(self.tool, Tool::Rectangle { .. } | Tool::Rect3 { .. })),
            ToolKind::Circle => ("Circle", matches!(self.tool, Tool::Circle { .. } | Tool::ByPoints { shape: Circle2 | Circle3, .. })),
            ToolKind::Polygon => ("Polygon", matches!(self.tool, Tool::Polygon { .. })),
            ToolKind::Spline => ("Spline", matches!(self.tool, Tool::Spline { .. })),
            _ => return self.start_tool(kind),
        };
        // (A lesson stays on the default types, and its instructions cover the banner.)
        if armed && self.tutorial.is_none() {
            let count = super::toolbar::variants(label).0.len();
            self.start_variant(kind, label, (self.variant(label) + 1) % count);
        } else {
            self.start_tool(kind);
        }
    }

    pub(super) fn key(&mut self, key: egui::Key, m: egui::Modifiers) {
        use egui::Key;
        // While a box is dragged, Tab cycles its filter and B / F / E pick one, as the banner shows.
        if self.area.is_some() {
            match key {
                Key::Tab => self.area_filter = (self.area_filter + 1) % area::FILTERS.len(),
                Key::B => self.area_filter_key("B"),
                Key::F => self.area_filter_key("F"),
                Key::E => self.area_filter_key("E"),
                Key::P => self.area_filter_key("P"),
                Key::C => self.area_filter_key("C"),
                _ => {}
            }
            return;
        }
        let cmd = m.command;
        let typing = self.numeric.is_some();
        if !typing {
            self.numeric_error = None;
        }
        // The Drawings sheet takes no modeling keys: Escape (or ⇧⌘\) goes back, ⌘ shortcuts still work.
        if let Some(d) = &mut self.drawings
            && !cmd
        {
            match key {
                // Escape steps back: the tool, then the selected annotation or view, then out of the drawing.
                Key::Escape | Key::Enter if d.view_tool.is_some() => {
                    d.view_tool = None;
                    d.preview = None;
                }
                Key::Escape if d.tool.is_some() => {
                    d.tool = None;
                    d.picks.clear();
                }
                Key::Escape if d.selected.is_some() => d.selected = None,
                Key::Escape if d.view_sel.is_some() => d.view_sel = None,
                Key::Escape => self.drawings = None,
                Key::Delete | Key::Backspace => {
                    let id = d.id;
                    if let Some(i) = d.selected.take() {
                        let _ = self.run("delete_annotation", json!({ "drawing": id.0, "index": i }));
                    } else if let Some(v) = d.view_sel.take() {
                        let _ = self.run("delete_drawing_view", json!({ "drawing": id.0, "view": v }));
                    }
                }
                _ => {}
            }
            return;
        }
        if key == Key::Escape && self.touring().is_some() {
            self.stop_tour();
            return;
        }
        // Walkthrough mode claims WASD/Q/E/Arrows and Escape.
        if self.walkthrough.active && !cmd {
            if key == Key::Escape {
                self.exit_walkthrough(false);
            }
            return;
        }
        // Space toggles animation playback when the Timeline dock is open and idle.
        if self.timeline_open
            && !cmd
            && !typing
            && key == Key::Space
            && self.session.active_sketch.is_none()
            && matches!(self.tool, Tool::Idle)
        {
            self.anim_playing = !self.anim_playing;
            if self.anim_playing {
                self.anim_preview = true;
                self.anim_last_tick = self.now;
            }
            return;
        }
        // Print: no tools here. Escape stops laying a body on a face, else lets go of the selection.
        if self.printing && !cmd {
            if key == Key::Escape {
                if self.print.lay_on_face {
                    self.print.lay_on_face = false;
                } else {
                    self.session.selection.clear();
                }
            }
            return;
        }
        // Visualization: Escape closes the environment settings or lets go of the decal; Delete takes it off.
        if self.visualizing && !cmd {
            match key {
                Key::Escape if self.env_settings => {
                    self.env_settings = false;
                    return;
                }
                Key::Escape if self.decal_sel.is_some() => {
                    self.decal_sel = None;
                    return;
                }
                Key::Delete | Key::Backspace if self.decal_sel.is_some() => {
                    if let Some(d) = self.decal_sel.take() {
                        let _ = self.run("delete_decal", json!({ "decal": d.0 }));
                    }
                    return;
                }
                Key::Delete | Key::Backspace
                    if let Some(lid) = self.session.selection.iter().find_map(|p| match *p {
                        Pick::Light { light } => Some(light),
                        _ => None,
                    }) =>
                {
                    let _ = self.run("delete_light", json!({ "light": lid.0 }));
                    return;
                }
                _ => {}
            }
        }
        // ⇧ + letter in a sketch adds a constraint (the chips' shortcuts).
        if m.shift && !cmd && !m.alt && !m.ctrl && !typing && self.session.active_sketch.is_some() {
            let kind = match key {
                Key::A => Some("parallel"),
                Key::P => Some("perpendicular"),
                Key::T => Some("tangent"),
                Key::N => Some("coincident"),
                Key::M => Some("midpoint"),
                Key::C => Some("concentric"),
                Key::V => Some("horizontal_vertical"),
                Key::E => Some("equal"),
                Key::S => Some("symmetry"),
                Key::L => Some("lock"),
                _ => None,
            };
            if let Some(kind) = kind {
                self.apply_constraint(kind);
                return;
            }
        }
        if typing && self.field_key(key, m) {
            return;
        }
        match key {
            Key::Escape if self.show_shortcuts => self.show_shortcuts = false,
            Key::Escape if self.dim_edit.is_some() => {
                self.dim_edit = None;
                self.numeric = None;
            }
            // A value that doesn't work keeps the box open with the reason under it.
            Key::Enter | Key::Tab if typing && !self.typed_ok() => {}
            Key::Enter if self.dim_edit.is_some() => self.commit_dim_edit(),
            Key::Enter if typing && self.section_typing() => self.commit_section_value(),
            Key::Escape => self.escape(),
            // A step's profiles being picked and nothing typed: Return is the row's Done.
            Key::Enter if !typing && self.profile_edit.is_some() => self.profile_edit = None,
            // A History step's card open and nothing typed: Return keeps its edits and closes it.
            Key::Enter if !typing && self.open_step_alone() => self.accept_open_step(),
            // Align picking its bodies: Return is Next.
            Key::Enter if !typing && matches!(self.tool, Tool::Align { chosen: false, .. }) => self.align_next(),
            // Return with nothing to finish opens Search Commands at the pointer (26.202, s36).
            Key::Enter if !typing && !self.is_live() && self.nothing_to_finish() => {
                let at = self.cursor.filter(|c| self.viewport_rect.contains(*c)).unwrap_or(self.viewport_rect.center());
                self.search = Some(super::Search {
                    query: String::new(),
                    at: at - egui::vec2(20.0, 20.0),
                    selected: 0,
                    opened_frame: true,
                    at_pointer: true,
                });
            }
            // A result already applied and nothing typed: Return is Done (the button's ↵; 26.202, s40-004).
            Key::Enter if !typing && self.numeric.is_none() && self.is_live() && !matches!(self.tool, Tool::Idle) => self.finish_live(),
            // A pattern's open field takes its value and the pattern goes on; the next Return applies it (#96).
            Key::Enter if self.take_pattern_value() => {}
            Key::Enter => self.commit_tool(),
            Key::Tab if typing || matches!(self.tool, Tool::Pattern(_) | Tool::CircularPattern(_)) => self.next_numeric_field(),
            Key::Backspace | Key::Delete if matches!(&self.tool, Tool::Spline { points, .. } if !points.is_empty()) => self.escape(),
            // A History step opened (its card up, nothing picked): Backspace suppresses it, as observed (#118).
            // An Extrude, Fillet, Chamfer or Shell step comes up as its tool on the canvas, with its own picks (#138).
            Key::Backspace | Key::Delete
                if !cmd
                    && (self.step_tool_open()
                        || (matches!(self.tool, Tool::Idle)
                            && self.session.selection.is_empty()
                            && self.selected_constraint.is_none()))
                    && self.history.open.is_some_and(|i| self.session.all_steps().get(i).is_some_and(|h| !h.suppressed)) =>
            {
                self.close_step_tool();
                if let Some(i) = self.history.open.take() {
                    let _ = self.run("suppress_step", json!({ "step": i }));
                }
            }
            // Preferences ▸ History (#118): ⌘⌫ deletes the open step (off by default).
            Key::Backspace | Key::Delete
                if cmd
                    && self.settings.delete_step_key
                    && (matches!(self.tool, Tool::Idle) || self.step_tool_open())
                    && self.history.open.is_some() =>
            {
                let open = self.history.open;
                self.close_step_tool();
                if let Some(i) = open {
                    self.history.open = None;
                    let _ = self.run("delete_step", json!({ "step": i }));
                }
            }
            Key::Backspace | Key::Delete => self.delete_selection(),
            // Preferences ▸ Move/Rotate (#51): arrow keys nudge (off by default).
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
                if !cmd && !typing && self.settings.arrow_nudge && matches!(self.tool, Tool::Move(_)) =>
            {
                let screen = match key {
                    Key::ArrowLeft => egui::vec2(-1.0, 0.0),
                    Key::ArrowRight => egui::vec2(1.0, 0.0),
                    Key::ArrowUp => egui::vec2(0.0, -1.0),
                    _ => egui::vec2(0.0, 1.0),
                };
                self.nudge_move(screen, if m.shift { 10.0 } else { 1.0 });
            }
            Key::Z if cmd && m.shift => self.act(Action::Command("redo"), "Redo"),
            Key::Z if cmd => self.act(Action::Command("undo"), "Undo"),
            Key::Backslash if cmd && m.shift => self.ui_action(UiAction::Drawings),
            Key::F if cmd => self.ui_action(UiAction::Search),
            Key::V if cmd && m.shift => self.ui_action(UiAction::Variables),
            Key::A if cmd && m.shift => self.ui_action(UiAction::DeselectAll),
            Key::A if cmd => {
                let _ = self.run("select_all", json!({}));
            }
            Key::P if cmd && m.alt => self.show_history = !self.show_history,
            Key::R if cmd && m.alt => self.renaming = Some((None, self.session.doc.name.clone(), true)),
            Key::R if cmd => self.ui_action(UiAction::Rename),
            // F2 renames what's picked, as in a file browser (never the project).
            Key::F2 if self.session.selection.iter().all(|p| p.item().is_none()) => self.toast("Select something to rename"),
            Key::F2 => self.ui_action(UiAction::Rename),
            Key::C if cmd && m.shift => self.copy_shot = true,
            Key::Z if m.alt && !cmd => self.display = shapecraft_render::DisplayMode::Zebra { vertical: false, scale: 100 },
            Key::C if m.alt && !cmd => self.display = shapecraft_render::DisplayMode::Curvature { scale: 100 },
            Key::W if m.alt && !cmd => self.display = shapecraft_render::DisplayMode::Wireframe,
            Key::X if m.alt && !cmd => self.display = shapecraft_render::DisplayMode::XRay,
            Key::S if m.alt && !cmd => self.display = shapecraft_render::DisplayMode::Shaded,
            Key::S if cmd && m.alt => self.show_items = !self.show_items,
            Key::U if cmd => self.start_tool(ToolKind::Union),
            Key::B if cmd => self.start_tool(ToolKind::Subtract),
            Key::I if cmd && !m.shift => self.start_tool(ToolKind::Intersect),
            Key::Num1 if cmd => self.standard_view(StandardView::Default),
            Key::Num2 if cmd => self.standard_view(StandardView::Front),
            Key::Num3 if cmd => self.standard_view(StandardView::Back),
            Key::Num4 if cmd => self.standard_view(StandardView::Top),
            Key::Num5 if cmd => self.standard_view(StandardView::Bottom),
            Key::Num6 if cmd => self.standard_view(StandardView::Right),
            Key::Num7 if cmd => self.standard_view(StandardView::Left),
            Key::Num8 if cmd => self.nearest_ortho_view(),
            // ⌘ arrows turn the view 15°, ⇧⌘ arrows 45° (the reference's shortcut list).
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown if cmd => {
                let dir = match key {
                    Key::ArrowLeft => 0,
                    Key::ArrowRight => 1,
                    Key::ArrowUp => 2,
                    _ => 3,
                };
                self.rotate_view(dir, m.shift);
            }
            Key::H if cmd && m.alt => self.show_history = !self.show_history,
            Key::H if cmd && m.shift => {
                let bodies: Vec<u64> = self
                    .session
                    .selection
                    .iter()
                    .filter_map(|p| p.body())
                    .map(|b| b.0)
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect();
                if !bodies.is_empty() {
                    let _ = self.run("show_hide", json!({ "items": bodies }));
                }
            }
            Key::H if m.alt && m.shift => self.invert_body_visibility(),
            Key::H if m.alt => {
                let _ = self.run("show_all", json!({}));
            }
            Key::I if m.alt && m.shift => self.show_items = true,
            Key::L if m.alt && !cmd && !m.shift => self.items_expanded.clear(),
            // Merge Modeling Steps opens under the History title.
            Key::M if m.alt && m.shift && !cmd => {
                self.show_history = true;
                self.history.merge = Some((false, true, self.now));
            }
            Key::S if cmd && m.shift => {
                if let Some(c) = self.cursor {
                    let through = self.picks_through(c);
                    if through.len() > 1 {
                        self.through = Some((c, through));
                        self.popup_opened_at = self.now;
                    }
                }
            }
            Key::V if m.alt && !cmd => self.toggle_visualized(),
            _ if cmd || m.alt || m.ctrl => {}
            // While a value is typed, letters and Space go into it (as observed), not to their shortcuts.
            _ if typing => {}
            // Space starts a sketch on the face (or construction plane) under the pointer, else on the ground plane,
            // even while a tool the pick started on its own (Offset Face, Move) waits to be pulled (s24-011/012).
            Key::Space
                if matches!(self.tool, Tool::Idle | Tool::Await { .. })
                    || self.tool.is_sketch_tool()
                    || (self.predicted && self.live_step.is_none()) =>
            {
                // Over a sidebar (no pointer in the view) Space does nothing (s24 matrix).
                if !self.cursor.is_some_and(|c| self.viewport_rect.contains(c)) {
                    return;
                }
                // An explicit plane takes precedence over a profile under the pointer.
                let target = match self.session.selection.as_slice() {
                    [p @ (Pick::Face { .. } | Pick::Plane { .. } | Pick::Region { .. })] if self.session.active_sketch.is_none() => {
                        Some(*p)
                    }
                    _ => self.hover,
                };
                if self.predicted {
                    self.tool = Tool::Idle;
                    self.predicted = false;
                    self.preview = None;
                }
                if let Some(Pick::Region { sketch, .. }) = target {
                    if self.session.active_sketch != Some(sketch) {
                        self.sketch_on_region(sketch);
                    }
                    return;
                }
                let (params, on) = match target {
                    Some(Pick::Face { body, face }) => self.sketch_on_face_params(body, face),
                    Some(Pick::Plane { plane }) => {
                        let pl = self.session.doc.plane(plane).map(|p| (p.plane.origin, p.plane.normal()));
                        (json!({ "construction": plane.0 }), pl)
                    }
                    None if self.session.active_sketch.is_none() => (json!({ "plane": "xy" }), Some((glam::DVec3::ZERO, glam::DVec3::Z))),
                    _ => return,
                };
                if self.session.active_sketch.is_some_and(|id| on.and_then(|(o, n)| self.shown_sketch_on(o, n)) == Some(id)) {
                    return;
                }
                self.start_sketch_on(params);
            }
            // Hotkey mode: X opens command search.
            Key::X if !typing => self.ui_action(UiAction::Search),
            // Preferences ▸ Single Key Action: Command Search opens Search with the letter typed in it.
            _ if self.settings.single_key_action == "Command Search" && !typing && key.symbol_or_name().len() == 1 => {
                self.ui_action(UiAction::Search);
                if let Some(s) = self.search.as_mut() {
                    s.query = key.symbol_or_name().to_lowercase();
                }
            }
            // Off leaves letters alone.
            _ if self.settings.single_key_action == "Off" && !matches!(key, Key::Minus | Key::Plus | Key::Equals) => {}
            Key::L => self.start_tool(ToolKind::Line),
            Key::R => self.start_or_cycle(ToolKind::Rectangle),
            Key::C => self.start_or_cycle(ToolKind::Circle),
            Key::G => self.start_or_cycle(ToolKind::Polygon),
            Key::A => self.start_tool(ToolKind::Arc),
            Key::I => self.start_or_cycle(ToolKind::Spline),
            // Modeling tools from inside a sketch leave it first and wait for their pick (s24 matrix); a region picked in
            // the sketch stays a profile for Extrude.
            Key::E | Key::F | Key::H | Key::N | Key::V | Key::W
                if self.session.active_sketch.is_some() && self.session.selection_kind() != shapecraft_engine::SelectionKind::Regions =>
            {
                self.ui_action(UiAction::ExitSketching);
                self.session.selection.clear();
                self.start_tool(match key {
                    Key::E => ToolKind::Extrude,
                    Key::F => ToolKind::Fillet,
                    Key::H => ToolKind::Shell,
                    Key::N => ToolKind::Translate,
                    Key::V => ToolKind::Revolve,
                    _ => ToolKind::Sweep,
                });
            }
            Key::E => self.start_tool(ToolKind::Extrude),
            Key::F => self.start_tool(ToolKind::Fillet),
            Key::H => self.start_tool(ToolKind::Shell),
            // With nothing picked it waits for a pick, in a sketch too (as observed).
            Key::M => self.start_tool(ToolKind::Move),
            Key::N => self.start_tool(ToolKind::Translate),
            Key::Minus | Key::Plus | Key::Equals
                if matches!(self.tool, Tool::Pattern(_) | Tool::CircularPattern(_)) && self.numeric.is_none() =>
            {
                let step = |c: u32| if key == Key::Minus { c.saturating_sub(1).max(2) } else { (c + 1).min(tools::PATTERN_MAX_COUNT) };
                let mut refused = None;
                match &mut self.tool {
                    Tool::Pattern(t) => {
                        let c = t.active_dir().count;
                        let n = if key == Key::Minus { c.saturating_sub(1).max(t.least_count()) } else { c.saturating_add(1) };
                        if n != c {
                            refused = t.set_count(t.active, n).err();
                        }
                    }
                    Tool::CircularPattern(t) => t.count = step(t.count),
                    _ => {}
                }
                if let Some(why) = refused {
                    self.toast(why);
                }
                self.preview = None;
            }
            // + and - zoom in and out, about the pointer when it's over the view (as the wheel does), else the view's
            // middle (#34). Not while a value is being typed or a tool takes one: there "-" starts a negative number.
            Key::Minus | Key::Plus | Key::Equals if !cmd && !typing && !self.takes_values() && self.dim_edit.is_none() => {
                let at = self.cursor.filter(|c| self.viewport_rect.contains(*c)).unwrap_or(self.viewport_rect.center());
                self.anim = None;
                let size = self.size();
                self.camera.zoom_at(if key == Key::Minus { 1.25 } else { 0.8 }, self.local(at), size);
            }
            Key::V
                if self.session.active_sketch.is_none() || self.session.selection_kind() == shapecraft_engine::SelectionKind::Regions =>
            {
                self.start_tool(ToolKind::Revolve)
            }
            // S starts Scale in the variant last picked (Non-uniform until then), as observed.
            Key::S => self.start_tool(if self.variant("Scale") == 0 { ToolKind::Scale } else { ToolKind::ScaleNonUniform }),
            // Trim, Project and Offset Edge answer anywhere: outside a sketch they wait for their pick (s24 matrix).
            Key::T => self.start_tool(ToolKind::Trim),
            Key::P => self.start_tool(ToolKind::Project),
            Key::O => self.start_tool(ToolKind::OffsetEdge),
            Key::W => self.start_tool(ToolKind::Sweep),
            _ => {}
        }
    }

    /// No tool running, or a sketch tool armed with nothing drawn yet: Return has nothing to apply.
    /// Whether the running tool is the History step that's open, brought up on the canvas.
    fn step_tool_open(&self) -> bool {
        self.tool.opened_step().is_some_and(|(i, _)| self.history.open == Some(i))
    }

    /// A History step is open with nothing else under way (no sketch, none of its card's picking): Return or a click off
    /// the step ends it, whether its card shows or is put away. Not with History hidden, in Visualize or on a drawing.
    pub(in crate::workspace) fn open_step_alone(&self) -> bool {
        self.history.open.is_some()
            && self.show_history
            && !self.visualizing
            && self.drawings.is_none()
            && self.session.active_sketch.is_none()
            && self.edge_edit.is_none()
            && self.pick_edit.is_none()
            && self.profile_edit.is_none()
            && self.cut_edit.is_none()
            && (matches!(self.tool, Tool::Idle) || self.step_tool_open())
    }

    /// Puts down the open step's tool, taking back what it changed, before the step itself is suppressed or deleted.
    fn close_step_tool(&mut self) {
        if self.step_tool_open() {
            let open = self.history.open;
            self.ui_action(super::toolbar::UiAction::ToolCancel);
            self.history.open = open;
        }
    }

    fn nothing_to_finish(&self) -> bool {
        match &self.tool {
            Tool::Idle => self.drawings.is_none() && !self.visualizing && !self.printing,
            Tool::Line { first: None, last: None }
            | Tool::Rectangle { first: None }
            | Tool::Circle { center: None }
            | Tool::Polygon { center: None }
            | Tool::Arc { a: None, b: None }
            | Tool::Ellipse { center: None, major: None }
            | Tool::Slot { a: None, .. }
            | Tool::Rect3 { a: None, b: None } => true,
            Tool::Spline { points, .. } | Tool::ByPoints { pts: points, .. } => points.is_empty(),
            _ => false,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use shapecraft_doc::{Units, VarKind, Variable};
    use std::sync::Arc;

    fn workspace() -> Workspace {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Typed values");
        Workspace::new(session, crate::settings::Settings::default())
    }

    fn type_text(ws: &mut Workspace, text: &str) {
        for ch in text.chars() {
            ws.type_numeric(ch);
        }
    }

    /// #5: once the value box is open it takes a variable name and operators, and their letters don't run
    /// shortcuts; a letter alone doesn't open it.
    #[test]
    fn the_value_box_takes_variables_and_letters_stay_out_of_shortcuts() {
        let mut ws = workspace();
        ws.session.doc.variables.push(Variable { name: "box_width".into(), expr: "50 mm".into(), kind: VarKind::Length });
        type_text(&mut ws, "w");
        assert_eq!(ws.numeric, None, "a letter alone is a shortcut, not a value");
        type_text(&mut ws, "2*box_width + 1' 6\"");
        assert_eq!(ws.numeric.as_deref(), Some("2*box_width + 1' 6\""));
        let tool = format!("{:?}", ws.tool);
        ws.key(egui::Key::L, egui::Modifiers::NONE);
        ws.key(egui::Key::Space, egui::Modifiers::NONE);
        assert_eq!(format!("{:?}", ws.tool), tool, "L and Space went into the value, not to Line or Sketch");
        assert!((ws.eval_typed(ws.numeric.as_deref().unwrap()).unwrap() - (100.0 + 457.2)).abs() < 1e-9);
    }

    /// A face picked, the pointer moved off the model, Space: the sketch starts on that face, not the ground.
    #[test]
    fn space_sketches_on_the_picked_face_with_the_pointer_elsewhere() {
        let mut ws = workspace();
        ws.session.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
        ws.session.execute("rectangle", &serde_json::json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        let sk = ws.session.active_sketch.unwrap().0;
        ws.session.execute("extrude", &serde_json::json!({"sketch": sk, "region": 0, "distance": 10})).unwrap();
        ws.session.execute("exit_sketching", &serde_json::json!({})).ok();
        let b = &ws.session.doc.bodies[0];
        let top = (0..6).find(|&f| ws.session.kernel.face_plane(&b.shape, f).unwrap().is_some_and(|p| p.origin.z > 9.9)).unwrap();
        ws.session.selection = vec![Pick::Face { body: b.id, face: top }];
        ws.viewport_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        ws.cursor = Some(egui::pos2(20.0, 20.0));
        ws.hover = None;
        ws.key(egui::Key::Space, egui::Modifiers::NONE);
        let plane = ws.session.active_sketch().expect("a sketch started").plane;
        assert!((plane.origin.z - 10.0).abs() < 1e-9 && plane.normal().z > 0.99, "{plane:?}");
    }

    #[test]
    fn face_and_profile_entries_turn_to_the_visible_sketch() {
        let mut ws = workspace();
        ws.settings.animate_camera = false;
        ws.session.execute("primitive", &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 10})).unwrap();
        let b = &ws.session.doc.bodies[0];
        let top = (0..3).find(|&f| ws.session.kernel.face_plane(&b.shape, f).unwrap().is_some_and(|p| p.origin.z > 9.9)).unwrap();
        let face = Pick::Face { body: b.id, face: top };
        let oblique = ws.camera;
        ws.viewport_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        ws.view_rect = ws.viewport_rect;
        ws.cursor = Some(egui::pos2(20.0, 20.0));
        ws.session.selection = vec![face];
        ws.start_tool(ToolKind::Sketch);
        let first = ws.session.active_sketch.unwrap();
        ws.run("circle", json!({"center": [0, 0], "radius": 4})).unwrap();
        ws.run("exit_sketching", json!({})).unwrap();
        let profile = Pick::Region { sketch: first, region: 0 };
        for (pick, key) in [(face, None), (face, Some(egui::Key::C)), (profile, Some(egui::Key::R)), (face, Some(egui::Key::Space))] {
            ws.camera = oblique;
            ws.tool = Tool::Idle;
            ws.session.selection = vec![pick];
            if let Some(k) = key {
                ws.key(k, egui::Modifiers::NONE);
            } else {
                ws.start_tool(ToolKind::Sketch);
            }
            assert_eq!(ws.session.active_sketch, Some(first));
            assert!(ws.camera.back().z.abs() > 0.999);
            if key == Some(egui::Key::R) {
                assert!(matches!(ws.tool, Tool::Rectangle { .. }));
                ws.camera = oblique;
                ws.key(egui::Key::L, egui::Modifiers::NONE);
                assert_eq!(ws.camera.back(), oblique.back());
            }
            ws.run("exit_sketching", json!({})).unwrap();
        }
        ws.run("show_hide", json!({"items": [first.0], "visible": false})).unwrap();
        ws.session.selection = vec![face];
        ws.key(egui::Key::C, egui::Modifiers::NONE);
        assert_ne!(ws.session.active_sketch.unwrap(), first);
        assert!(!ws.session.doc.item_shown(first));
        assert!(matches!(ws.tool, Tool::Circle { .. }));
    }

    /// #118: Backspace with a History step opened suppresses that step; again does nothing.
    #[test]
    fn backspace_suppresses_the_opened_step() {
        let mut ws = workspace();
        ws.session.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
        ws.session.execute("rectangle", &serde_json::json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        let sk = ws.session.active_sketch.unwrap().0;
        ws.session.execute("extrude", &serde_json::json!({"sketch": sk, "region": 0, "distance": 10, "result": "new"})).unwrap();
        let body = ws.session.doc.bodies[0].id.0;
        ws.session.execute("fillet", &serde_json::json!({"body": body, "edges": [0], "radius": 2})).unwrap();
        ws.session.selection.clear();
        let step = ws.session.all_steps().len() - 1;
        ws.open_history_step(step);
        ws.key(egui::Key::Backspace, egui::Modifiers::NONE);
        assert!(ws.session.all_steps()[step].suppressed);
        assert_eq!(ws.history.open, None);
        assert_eq!(ws.session.doc.bodies.len(), 1, "the body stays");
    }

    /// A step that opens only as its card: Return closes the card rather than opening Search Commands.
    #[test]
    fn return_closes_a_card_only_step_without_opening_search() {
        let mut ws = workspace();
        ws.session.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
        ws.session.execute("rectangle", &serde_json::json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        let sk = ws.session.active_sketch.unwrap().0;
        ws.session.execute("extrude", &serde_json::json!({"sketch": sk, "region": 0, "distance": 10, "result": "new"})).unwrap();
        let body = ws.session.doc.bodies[0].id.0;
        ws.session.execute("fillet", &serde_json::json!({"body": body, "edges": [0], "radius": 2})).unwrap();
        ws.session.selection.clear();
        let step = ws.session.all_steps().len() - 1;
        ws.open_history_step(step);
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(ws.history.open, None);
        assert!(ws.search.is_none());
        assert!(!ws.session.all_steps()[step].suppressed);
    }

    #[test]
    fn a_value_that_doesnt_work_keeps_the_box_open_with_the_reason() {
        let mut ws = workspace();
        type_text(&mut ws, "20+w");
        assert!(!ws.typed_ok());
        assert_eq!(ws.numeric.as_deref(), Some("20+w"));
        assert!(ws.numeric_error.as_deref().unwrap().contains("'w'"));
        ws.key(egui::Key::Backspace, egui::Modifiers::NONE);
        type_text(&mut ws, "5");
        assert_eq!(ws.numeric_error, None, "typing again clears the reason");
        assert!(ws.typed_ok());
    }

    #[test]
    fn a_bare_length_takes_the_project_unit_but_angles_and_factors_dont() {
        let mut ws = workspace();
        ws.session.doc.units = Units::Inch;
        assert!((ws.eval_typed("2").unwrap() - 50.8).abs() < 1e-9);
        assert!((ws.eval_typed("2 + 1 cm").unwrap() - 60.8).abs() < 1e-9);
        assert!((ws.eval_angle("90 / 2").unwrap() - 45.0).abs() < 1e-9);
        assert!((ws.eval_field("1.5 * 2", VarKind::Number).unwrap() - 3.0).abs() < 1e-9);
        assert_eq!(ws.typed_kind(), VarKind::Length);
    }

    /// A workspace with one 10 × 10 × 5 box, picked, and Linear Pattern running on it.
    fn patterning() -> Workspace {
        let mut ws = workspace();
        let s = &mut ws.session;
        s.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &serde_json::json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
        s.execute("extrude", &serde_json::json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
        s.active_sketch = None;
        let body = s.doc.bodies[0].id;
        s.selection = vec![Pick::Body { body }];
        ws.start_tool(super::super::toolbar::ToolKind::Pattern);
        assert!(matches!(ws.tool, Tool::Pattern(_)));
        ws
    }

    /// Takes hold of arrow `k` and lets it go `to` mm out.
    fn pull(ws: &mut Workspace, k: usize, to: f64) {
        ws.pull_pattern_arrow(k, egui::pos2(0.0, 0.0));
        let Tool::Pattern(t) = &mut ws.tool else { panic!("the pull ended the tool: {:?}", ws.tool) };
        (t.dirs[k].distance, t.dragging) = (to, None);
    }

    /// [`patterning`] with the X arrow taken hold of: three along X, no distance yet.
    fn patterning_x() -> Workspace {
        let mut ws = patterning();
        pull(&mut ws, 0, 0.0);
        ws
    }

    fn linear(ws: &Workspace) -> &tools::PatternTool {
        let Tool::Pattern(t) = &ws.tool else { panic!("no linear pattern: {:?}", ws.tool) };
        t
    }

    #[test]
    fn a_fresh_linear_pattern_starts_on_x_at_one() {
        let ws = patterning();
        let t = linear(&ws);
        assert_eq!(t.active, 0);
        assert_eq!(t.dirs, [tools::LinearDir::OFF; 3]);
        assert_eq!(tools::LinearDir::OFF, tools::LinearDir { distance: 0.0, count: 1, total: false });
        assert_eq!(t.product(), 1);
        assert!(!t.pulled(), "nothing to make");
    }

    /// A Linear Pattern that was made leaves nothing picked.
    #[test]
    fn a_made_linear_pattern_leaves_nothing_picked() {
        let mut ws = patterning();
        pull(&mut ws, 0, 20.0);
        assert!(!ws.session.selection.is_empty());
        ws.commit_tool();
        assert!(matches!(ws.tool, Tool::Idle), "the pattern was made: {:?}", ws.tool);
        assert_eq!(ws.session.doc.bodies.len(), 3);
        assert!(ws.session.selection.is_empty(), "{:?}", ws.session.selection);
    }

    #[test]
    fn typing_before_a_pull_makes_nothing() {
        let mut ws = patterning();
        type_text(&mut ws, "200");
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(ws.session.doc.bodies.len(), 1, "no new body");
        assert_eq!(linear(&ws).dirs[0], tools::LinearDir::OFF, "the arrow stays at rest");
        type_text(&mut ws, "200");
        ws.commit_tool();
        assert_eq!(ws.session.doc.bodies.len(), 1, "Done makes nothing either");
        assert_eq!(linear(&ws).dirs[0], tools::LinearDir::OFF);
    }

    #[test]
    fn pulling_y_after_x_keeps_x() {
        let mut ws = patterning();
        pull(&mut ws, 0, 20.0);
        assert_eq!(linear(&ws).dirs[0].count, 3, "a first pull starts at three");
        pull(&mut ws, 1, 30.0);
        let t = linear(&ws);
        assert_eq!(t.dirs[0], tools::LinearDir { distance: 20.0, count: 3, total: false });
        assert_eq!(t.dirs[1], tools::LinearDir { distance: 30.0, count: 3, total: false });
        assert_eq!(t.active, 1);
        ws.commit_tool();
        assert_eq!(ws.session.doc.bodies.len(), 9, "eight new bodies beside the original");
        let at: Vec<(f64, f64)> = (ws.session.doc.bodies.iter())
            .map(|b| ws.session.kernel.bounds(&b.shape).unwrap().min)
            .map(|p| (p.x.round(), p.y.round()))
            .collect();
        for cell in [(0.0, 0.0), (40.0, 0.0), (0.0, 60.0), (40.0, 60.0), (20.0, 30.0)] {
            assert!(at.contains(&cell), "{cell:?} of {at:?}");
        }
    }

    #[test]
    fn a_pull_clamps_its_count_to_fit_the_grid() {
        let mut ws = patterning();
        let Tool::Pattern(t) = &mut ws.tool else { panic!() };
        t.dirs[0].count = 200;
        pull(&mut ws, 1, 30.0);
        assert_eq!(linear(&ws).dirs[1].count, 2, "500 / 200");
        let Tool::Pattern(t) = &mut ws.tool else { panic!() };
        t.dirs[0].count = 500;
        pull(&mut ws, 2, 10.0);
        assert_eq!(
            linear(&ws).dirs[2],
            tools::LinearDir { distance: 10.0, count: 1, total: false },
            "no room: the distance is still taken"
        );
    }

    #[test]
    fn the_active_direction_stays_inside_the_three() {
        let mut ws = patterning();
        let Tool::Pattern(t) = &mut ws.tool else { panic!() };
        (t.dirs[2].distance, t.active) = (7.0, 9);
        assert_eq!(t.active_dir().distance, 7.0);
        t.active_dir_mut().count = 4;
        assert_eq!(t.dirs[2].count, 4);
        assert!(ws.tool.step_edit().is_none());
        let Tool::Pattern(t) = &mut ws.tool else { panic!() };
        t.step = Some((0, 0));
        assert_eq!(ws.tool.step_edit().map(|(_, p)| p["directions"][2]["distance"].clone()), Some(serde_json::json!(7.0)));
    }

    #[test]
    fn a_typed_quantity_past_the_grid_cap_is_refused() {
        let mut ws = patterning();
        let Tool::Pattern(t) = &mut ws.tool else { panic!() };
        (t.dirs[0].count, t.active) = (200, 1);
        ws.key(egui::Key::Tab, egui::Modifiers::NONE);
        assert!(linear(&ws).count_field);
        type_text(&mut ws, "3");
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(ws.toasts.len(), 1, "the reason is shown");
        assert_eq!(linear(&ws).dirs[1].count, 1);
        let mut t = linear(&ws).clone();
        assert!(t.set_count(1, 2).is_ok() && t.set_count(1, 0).is_err() && t.set_count(3, 2).is_err());
        assert_eq!(t.product(), 400);
    }

    /// A circle in an XY sketch, picked, with Linear Pattern running on it.
    fn patterning_a_curve() -> Workspace {
        let mut ws = workspace();
        let s = &mut ws.session;
        s.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
        s.execute("circle", &serde_json::json!({"center": [10, 10], "radius": 3})).unwrap();
        s.selection = vec![Pick::SketchEntity { sketch: s.doc.sketches[0].id, entity: 0 }];
        ws.start_tool(super::super::toolbar::ToolKind::Pattern);
        ws
    }

    /// Sketch curves repeat along one direction and start at three: a spacing typed before any pull makes them.
    #[test]
    fn a_typed_spacing_on_a_fresh_curve_pattern_makes_three() {
        let mut ws = patterning_a_curve();
        assert_eq!(linear(&ws).dirs[0], tools::LinearDir { distance: 0.0, count: 3, total: false });
        type_text(&mut ws, "20");
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(ws.session.doc.sketches[0].entities.len(), 3);
    }

    /// Another arrow of a curve pattern takes over: the first one's distance goes, the quantity stays.
    #[test]
    fn another_arrow_of_a_curve_pattern_starts_over() {
        let mut ws = patterning_a_curve();
        pull(&mut ws, 0, 20.0);
        let Tool::Pattern(t) = &mut ws.tool else { panic!() };
        t.dirs[0].count = 5;
        t.activate(1);
        assert_eq!((t.active, t.dirs[0]), (1, tools::LinearDir::OFF));
        assert_eq!(t.dirs[1], tools::LinearDir { distance: 0.0, count: 5, total: false });
        assert!(!t.pulled() && t.set_count(1, 1).is_err(), "nothing to make; a curve pattern holds two or more");
        pull(&mut ws, 0, 15.0);
        assert_eq!(
            linear(&ws).dirs,
            [tools::LinearDir { distance: 15.0, count: 5, total: false }, tools::LinearDir::OFF, tools::LinearDir::OFF]
        );
    }

    /// Bodies and faces go as three directions along X, Y and Z with the gizmo's spot; curves as one direction.
    #[test]
    fn a_linear_pattern_of_bodies_sends_three_directions() {
        let mut ws = patterning();
        pull(&mut ws, 1, 30.0);
        let Tool::Pattern(t) = &mut ws.tool else { panic!() };
        t.dirs[1].total = true;
        // A quantity with no distance repeats nothing.
        t.dirs[2].count = 4;
        let (id, v) = t.request(-12.0);
        assert_eq!(id, "pattern");
        let dirs = serde_json::json!([
            {"distance": 0.0, "count": 1},
            {"distance": -12.0, "count": 3, "distance_type": "total"},
            {"distance": 0.0, "count": 1},
        ]);
        assert_eq!(v["directions"], dirs);
        assert_eq!(v["pivot"], serde_json::json!([t.pivot.x, t.pivot.y, t.pivot.z]));
        assert!(v.get("direction").is_none() && v.get("spacing").is_none() && v.get("count").is_none(), "{v}");
        let mut ws = patterning_a_curve();
        pull(&mut ws, 1, 30.0);
        let t = linear(&ws);
        let (_, v) = t.request(30.0);
        let d = t.frame.axes[1];
        assert_eq!(v["direction"], serde_json::json!([d.x, d.y, d.z]));
        assert_eq!((&v["spacing"], &v["count"]), (&serde_json::json!(30.0), &serde_json::json!(3)));
        assert!(v.get("directions").is_none() && v.get("pivot").is_none(), "{v}");
    }

    /// #6: Tab goes from the spacing to Quantity instead of finishing; Return applies both.
    #[test]
    fn tab_moves_a_pattern_from_spacing_to_quantity() {
        let mut ws = patterning_x();
        type_text(&mut ws, "20");
        ws.key(egui::Key::Tab, egui::Modifiers::NONE);
        let Tool::Pattern(t) = &ws.tool else { panic!("Tab finished the pattern: {:?}", ws.tool) };
        assert!(t.count_field);
        assert!((t.dirs[0].distance - 20.0).abs() < 1e-9, "the typed spacing is kept");
        assert_eq!(ws.numeric.as_deref(), Some("3"), "Quantity opens with the count");
        assert_eq!(ws.typed_kind(), VarKind::Number);
        type_text(&mut ws, "5");
        assert_eq!(ws.numeric.as_deref(), Some("5"), "the first key replaces the count");
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        let Tool::Pattern(t) = &ws.tool else { panic!("Return on the field only takes the value (#96)") };
        assert_eq!((t.dirs[0].count, t.count_field), (5, false));
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(matches!(ws.tool, Tool::Idle), "Return applied the pattern");
        assert_eq!(ws.session.doc.bodies.len(), 5, "five copies, the original included");
    }

    /// #6: Tab again goes back to the spacing, keeping the count; Escape closes Quantity.
    #[test]
    fn tab_cycles_back_to_the_spacing_and_escape_closes_quantity() {
        let mut ws = patterning_x();
        type_text(&mut ws, "15");
        ws.key(egui::Key::Tab, egui::Modifiers::NONE);
        type_text(&mut ws, "4");
        ws.key(egui::Key::Tab, egui::Modifiers::NONE);
        let Tool::Pattern(t) = &ws.tool else { panic!() };
        assert!(!t.count_field);
        assert_eq!(t.dirs[0].count, 4);
        assert_eq!(ws.typed_kind(), VarKind::Length);
        ws.key(egui::Key::Tab, egui::Modifiers::NONE);
        ws.key(egui::Key::Escape, egui::Modifiers::NONE);
        let Tool::Pattern(t) = &ws.tool else { panic!("Escape on the field keeps the tool") };
        assert!(!t.count_field, "digits typed next go to the spacing");
        assert_eq!(t.dirs[0].count, 4);
    }

    /// #96: pulling an arrow with the Quantity field open keeps the typed count (it went back to 3).
    #[test]
    fn pulling_an_arrow_keeps_the_typed_quantity() {
        let mut ws = patterning();
        let Tool::Pattern(t) = &mut ws.tool else { panic!() };
        t.active = 1;
        ws.open_pattern_count();
        type_text(&mut ws, "8");
        ws.pull_pattern_arrow(1, egui::pos2(0.0, 0.0));
        let Tool::Pattern(t) = &ws.tool else { panic!("the pull ended the tool") };
        assert_eq!((t.dirs[1].count, t.active, t.count_field), (8, 1, false));
        assert!(ws.numeric.is_none());
        type_text(&mut ws, "20");
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(ws.session.doc.bodies.len(), 8, "digits after the pull are the spacing");
    }

    /// #96: Done (a click, no Return) takes the Quantity being typed; it went in as the spacing.
    #[test]
    fn done_takes_the_typed_quantity() {
        let mut ws = patterning_x();
        type_text(&mut ws, "20");
        ws.open_pattern_count();
        type_text(&mut ws, "5");
        ws.commit_tool();
        assert_eq!(ws.session.doc.bodies.len(), 5);
        let xs: Vec<f64> = (ws.session.doc.bodies.iter()).map(|b| ws.session.kernel.bounds(&b.shape).unwrap().min.x).collect();
        assert!(xs.iter().any(|x| (x - 80.0).abs() < 1e-6), "20 apart, not 5: {xs:?}");
    }

    /// Done takes a typed angle too (only Return did).
    #[test]
    fn done_takes_the_typed_angle_of_a_circular_pattern() {
        let mut ws = patterning();
        ws.start_tool(super::super::toolbar::ToolKind::CircularPattern);
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!() };
        t.pivot = glam::DVec3::new(-30.0, 0.0, 0.0);
        t.set_axis(glam::DVec3::Z, glam::DVec3::X);
        type_text(&mut ws, "90");
        ws.open_pattern_count();
        type_text(&mut ws, "2");
        ws.commit_tool();
        assert_eq!(ws.session.doc.bodies.len(), 2);
        let turned = ws.session.doc.bodies.iter().any(|b| ws.session.kernel.bounds(&b.shape).unwrap().min.y > 20.0);
        assert!(turned, "a quarter turn puts the copy up the Y axis");
        let mut ws = patterning();
        ws.start_tool(super::super::toolbar::ToolKind::CircularPattern);
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!() };
        t.pivot = glam::DVec3::new(-30.0, 0.0, 0.0);
        t.set_axis(glam::DVec3::Z, glam::DVec3::X);
        t.count = 2;
        type_text(&mut ws, "90");
        ws.commit_tool();
        assert!(ws.session.doc.bodies.iter().any(|b| ws.session.kernel.bounds(&b.shape).unwrap().min.y > 20.0));
    }

    /// Done takes a typed angle in Revolve too.
    #[test]
    fn done_takes_the_typed_angle_of_a_revolve() {
        let mut ws = workspace();
        let s = &mut ws.session;
        s.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &serde_json::json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
        let sketch = s.active_sketch.take().unwrap();
        s.selection = vec![Pick::Region { sketch, region: 0 }];
        ws.start_tool(super::super::toolbar::ToolKind::Revolve);
        let Tool::Revolve(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.axis = Some(tools::AxisPick::Line(0));
        type_text(&mut ws, "90");
        ws.commit_tool();
        let v = ws.session.doc.bodies[0].shape.clone();
        let v = ws.session.kernel.mass_props(&v).unwrap().volume;
        assert!((v - std::f64::consts::PI * 1000.0 / 4.0).abs() < 1.0, "a quarter turn: {v}");
    }

    /// #96: Circular Pattern has arrows from the start; a clicked edge is gone around, filling the circle.
    #[test]
    fn a_circular_pattern_goes_around_a_clicked_edge_or_a_pulled_arrow() {
        let mut ws = patterning();
        ws.start_tool(super::super::toolbar::ToolKind::CircularPattern);
        let Tool::CircularPattern(t) = &ws.tool else { panic!() };
        assert!(t.about.is_none() && !t.ready());
        assert!((t.pivot - glam::DVec3::new(5.0, 5.0, 2.5)).length() < 1e-6, "the dot stands in the body's middle");
        assert!(t.request(360.0).is_none(), "nothing to make before an axis");
        let body = t.items[0];
        let n = ws.session.kernel.edge_count(&ws.session.doc.body(body).unwrap().shape).unwrap() as u32;
        let mut t = t.clone();
        let edge = (0..n).find(|e| t.set_about(&ws.session, tools::CircularAxis::Topo(Pick::Edge { body, edge: *e }))).unwrap();
        assert_eq!((t.count, t.angle), (6, 360.0), "a full circle (edge {edge})");
        assert!(t.request(t.angle).is_some() && t.ready());
        // Pulled back to nothing it asks for nothing.
        t.angle = 0.0;
        assert!(t.request(t.angle).is_none() && !t.ready());
    }

    /// Picked faces of one body go around on their own: the request names the body and faces, never items.
    #[test]
    fn a_circular_pattern_of_picked_faces_sends_the_faces() {
        let mut ws = patterning();
        let body = ws.session.doc.bodies[0].id;
        ws.session.selection = vec![Pick::Face { body, face: 0 }, Pick::Face { body, face: 1 }];
        ws.start_tool(super::super::toolbar::ToolKind::CircularPattern);
        let Tool::CircularPattern(t) = &ws.tool else { panic!() };
        assert!(t.items.is_empty());
        assert_eq!(t.faces, Some((body, vec![0, 1])));
        let mut t = t.clone();
        let n = ws.session.kernel.edge_count(&ws.session.doc.body(body).unwrap().shape).unwrap() as u32;
        assert!((0..n).any(|e| t.set_about(&ws.session, tools::CircularAxis::Topo(Pick::Edge { body, edge: e }))));
        let (_, v) = t.request(360.0).unwrap();
        assert_eq!(v["body"], serde_json::json!(body.0));
        assert_eq!(v["faces"], serde_json::json!([0, 1]));
        assert!(v.get("items").is_none() && v.get("result").is_none(), "{v}");
    }

    /// A Circular Pattern that was made leaves nothing picked.
    #[test]
    fn a_made_circular_pattern_leaves_nothing_picked() {
        let mut ws = patterning();
        ws.start_tool(super::super::toolbar::ToolKind::CircularPattern);
        let Tool::CircularPattern(t) = &ws.tool else { panic!() };
        let body = t.items[0];
        let n = ws.session.kernel.edge_count(&ws.session.doc.body(body).unwrap().shape).unwrap();
        let mut t = t.clone();
        assert!((0..n).any(|e| t.set_about(&ws.session, tools::CircularAxis::Topo(Pick::Edge { body, edge: e }))));
        ws.tool = Tool::CircularPattern(t);
        assert!(!ws.session.selection.is_empty());
        ws.commit_tool();
        assert!(matches!(ws.tool, Tool::Idle), "the pattern was made: {:?}", ws.tool);
        assert!(ws.session.selection.is_empty(), "{:?}", ws.session.selection);
    }

    /// Spacing is logged with the step, with the whole spread as the angle.
    #[test]
    fn spacing_is_logged_with_the_pattern() {
        let mut ws = patterning();
        ws.start_tool(super::super::toolbar::ToolKind::CircularPattern);
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!() };
        t.set_axis(glam::DVec3::Z, glam::DVec3::X);
        t.spacing = true;
        let (_, v) = t.request(40.0).unwrap();
        assert_eq!(v["spacing"], serde_json::json!(true));
        assert_eq!(v["angle"], serde_json::json!(t.total_angle(40.0)));
    }

    /// #6: a direction's quantity must be a whole number of 1 to 500; a bad one keeps the box open with the reason.
    #[test]
    fn a_bad_quantity_keeps_the_box_open() {
        let mut ws = patterning();
        ws.open_pattern_count();
        for bad in ["0", "2.5", "501"] {
            ws.numeric = Some(bad.into());
            ws.key(egui::Key::Enter, egui::Modifiers::NONE);
            assert_eq!(ws.numeric.as_deref(), Some(bad), "{bad} was taken");
            assert!(ws.numeric_error.as_deref().unwrap().contains("quantity"));
        }
        ws.session.doc.variables.push(Variable { name: "n".into(), expr: "3".into(), kind: VarKind::Number });
        ws.numeric = Some("n * 2".into());
        ws.key(egui::Key::Tab, egui::Modifiers::NONE);
        let Tool::Pattern(t) = &ws.tool else { panic!() };
        assert_eq!(t.dirs[0].count, 6, "a variable works in Quantity too");
    }

    /// #11: a variable picked from the box's list goes in after what's typed, or replaces a value taken from a pill.
    #[test]
    fn a_picked_variable_goes_into_the_value_box() {
        let mut ws = workspace();
        type_text(&mut ws, "20+");
        ws.insert_variable("wall");
        assert_eq!(ws.numeric.as_deref(), Some("20+wall"));
        ws.numeric = Some("15".into());
        ws.numeric_fresh = true;
        ws.insert_variable("wall");
        assert_eq!(ws.numeric.as_deref(), Some("wall"), "a value filled from a pill is replaced");
    }

    /// #12: a name that isn't a variable yet is offered for creating; creating it applies the box.
    #[test]
    fn a_missing_variable_is_created_from_the_box_and_the_value_applies() {
        let mut ws = patterning_x();
        ws.session.doc.units = Units::Inch;
        type_text(&mut ws, "2*w");
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(ws.numeric.as_deref(), Some("2*w"), "the box stays open");
        let doc = &ws.session.doc;
        let missing = shapecraft_doc::expr::missing_variable("2*w", &doc.variables, ws.typed_kind(), doc.units.scale());
        assert_eq!(missing.as_deref(), Some("w"));
        assert!(ws.create_variable("w", "x", VarKind::Length).is_err(), "a value that doesn't work is refused");
        assert!(ws.session.doc.variables.is_empty());
        ws.create_variable("w", "1", VarKind::Length).unwrap();
        let w = &ws.session.doc.variables[0];
        assert!((shapecraft_doc::expr::eval(&w.expr, &[]).unwrap() - 25.4).abs() < 1e-9, "a bare 1 is an inch: {}", w.expr);
        let Tool::Pattern(t) = &ws.tool else { panic!("the pattern goes on with the value") };
        assert!((t.dirs[0].distance - 50.8).abs() < 1e-9, "2 × 1 inch: {}", t.dirs[0].distance);
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(matches!(ws.tool, Tool::Idle), "the pattern applied");
        assert_eq!(ws.session.doc.bodies.len(), 3);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod undo_in_visualization {
    use super::*;
    use egui::{Rect, pos2, vec2};
    use std::sync::Arc;

    fn frame(ctx: &egui::Context, ws: &mut Workspace, events: Vec<egui::Event>) {
        let input =
            egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
    }

    fn undo_key(pressed: bool) -> egui::Event {
        egui::Event::Key { key: egui::Key::Z, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::COMMAND }
    }

    /// ⌘Z in Visualization takes the last modeling step back and stays in Visualization, the window still drawing
    /// (#38: the body went, every panel stayed hidden and the window stopped answering).
    #[test]
    fn undo_in_visualization_keeps_working() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Vis");
            let mut ws = Workspace::new(session, crate::settings::Settings::default());
            ws.session.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
            ws.session.execute("circle", &serde_json::json!({"center": [0, 0], "radius": 5})).unwrap();
            let k = ws.session.active_sketch.unwrap().0;
            ws.session.execute("extrude", &serde_json::json!({"sketch": k, "region": 0, "distance": 10})).unwrap();
            let ctx = egui::Context::default();
            frame(&ctx, &mut ws, Vec::new());
            ws.visualizing = true;
            for _ in 0..3 {
                frame(&ctx, &mut ws, Vec::new());
            }
            let bodies = ws.session.doc.bodies.len();
            frame(&ctx, &mut ws, vec![undo_key(true), undo_key(false)]);
            for _ in 0..5 {
                frame(&ctx, &mut ws, Vec::new());
            }
            let _ = tx.send((bodies, ws.session.doc.bodies.len(), ws.visualizing, matches!(ws.tool, Tool::Idle)));
        });
        let (before, after, still, idle) =
            rx.recv_timeout(std::time::Duration::from_secs(60)).expect("the window kept drawing frames after ⌘Z in Visualization");
        assert_eq!((before, after), (1, 0), "⌘Z took the extrude back");
        assert!(still, "and stayed in Visualization");
        assert!(idle);
    }
    fn tap(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
        [true, false].map(|pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }).to_vec()
    }

    /// #138: an opened Fillet step comes up as the Fillet tool on the canvas; Backspace still suppresses it and ⌘⌫
    /// (Preferences ▸ History) still deletes it, its tool put down.
    #[test]
    fn backspace_and_cmd_backspace_reach_a_step_opened_as_its_tool() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Steps");
            let mut ws = Workspace::new(session, crate::settings::Settings::default());
            ws.settings.delete_step_key = true;
            ws.session.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
            ws.session.execute("rectangle", &serde_json::json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
            let k = ws.session.active_sketch.unwrap().0;
            ws.session.execute("extrude", &serde_json::json!({"sketch": k, "region": 0, "distance": 10})).unwrap();
            ws.session.active_sketch = None;
            let body = ws.session.doc.bodies[0].id.0;
            ws.session.execute("fillet", &serde_json::json!({"body": body, "edges": [0], "radius": 2})).unwrap();
            ws.session.selection.clear();
            let ctx = egui::Context::default();
            frame(&ctx, &mut ws, Vec::new());
            let step = ws.session.all_steps().len() - 1;
            ws.open_history_step(step);
            for _ in 0..3 {
                frame(&ctx, &mut ws, Vec::new());
            }
            let as_tool = matches!(ws.tool, Tool::Fillet(_));
            frame(&ctx, &mut ws, tap(egui::Key::Backspace, egui::Modifiers::NONE));
            let suppressed = ws.session.all_steps()[step].suppressed;
            let idle = matches!(ws.tool, Tool::Idle);
            let _ = ws.run("suppress_step", serde_json::json!({ "step": step }));
            ws.open_history_step(step);
            for _ in 0..3 {
                frame(&ctx, &mut ws, Vec::new());
            }
            let again = matches!(ws.tool, Tool::Fillet(_));
            frame(&ctx, &mut ws, tap(egui::Key::Backspace, egui::Modifiers::COMMAND));
            for _ in 0..2 {
                frame(&ctx, &mut ws, Vec::new());
            }
            let _ = tx.send((as_tool, suppressed, idle, again, ws.session.all_steps().len(), step, matches!(ws.tool, Tool::Idle)));
        });
        let (as_tool, suppressed, idle, again, steps, step, idle_after) =
            rx.recv_timeout(std::time::Duration::from_secs(60)).expect("frames kept running");
        assert!(as_tool && again, "the Fillet step came up as its tool");
        assert!(suppressed, "Backspace suppressed it");
        assert!(idle && idle_after, "and put its tool down");
        assert_eq!(steps, step, "⌘⌫ deleted it");
    }

    /// #138: a widget given the keyboard focus while a tool runs (Tab, an accessibility client) doesn't keep it:
    /// Return after a pull still finishes the tool instead of clicking that widget.
    #[test]
    fn return_finishes_a_pull_even_with_a_widget_focused() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Focus");
            let mut ws = Workspace::new(session, crate::settings::Settings::default());
            ws.session.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
            ws.session.execute("rectangle", &serde_json::json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
            let k = ws.session.active_sketch.unwrap().0;
            ws.session.execute("extrude", &serde_json::json!({"sketch": k, "region": 0, "distance": 10})).unwrap();
            ws.session.active_sketch = None;
            let body = ws.session.doc.bodies[0].id;
            let top = ws.session.kernel.face_count(&ws.session.doc.bodies[0].shape).unwrap();
            let top = (0..top)
                .find(|f| ws.session.kernel.face_plane(&ws.session.doc.bodies[0].shape, *f).unwrap().is_some_and(|p| p.normal.z > 0.9))
                .unwrap();
            ws.session.selection = vec![Pick::Face { body, face: top }];
            ws.start_tool(super::super::toolbar::ToolKind::Extrude);
            let ctx = egui::Context::default();
            let clicked = std::cell::Cell::new(0);
            let run = |ws: &mut Workspace, events: Vec<egui::Event>, focus: bool| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    ws.ui(ui, None);
                    let b = ui.button("elsewhere");
                    if focus {
                        b.request_focus();
                    }
                    if b.clicked() {
                        clicked.set(clicked.get() + 1);
                    }
                });
                out.textures_delta.clear();
            };
            run(&mut ws, Vec::new(), false);
            let _ = ws.run_live("extrude", serde_json::json!({"body": body.0, "face": top, "distance": 5}), false);
            run(&mut ws, Vec::new(), true);
            run(&mut ws, Vec::new(), false);
            let enter = [true, false]
                .map(|pressed| egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                })
                .to_vec();
            run(&mut ws, enter, false);
            run(&mut ws, Vec::new(), false);
            let _ = tx.send((matches!(ws.tool, Tool::Idle), clicked.get(), ws.session.doc.history.len()));
        });
        let (idle, clicked, steps) = rx.recv_timeout(std::time::Duration::from_secs(60)).expect("frames kept running");
        assert_eq!(clicked, 0, "Return didn't click the focused widget");
        assert!(idle, "Return finished the pull");
        assert_eq!(steps, 3, "and kept it");
    }

    /// #38, as the reporter did it: a material on the body in Visualization, then Ctrl+Z (window menu) twice and
    /// ⌘Z once: the material, then the pick, then the extrude go back, and the window keeps drawing.
    #[test]
    fn undo_after_a_material_in_visualization() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Vis");
            let mut ws = Workspace::new(session, crate::settings::Settings::default());
            ws.session.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
            ws.session.execute("circle", &serde_json::json!({"center": [0, 0], "radius": 5})).unwrap();
            ws.session.execute("circle", &serde_json::json!({"center": [0, 0], "radius": 3})).unwrap();
            let k = ws.session.active_sketch.unwrap().0;
            ws.session.execute("extrude", &serde_json::json!({"sketch": k, "region": 0, "distance": 10})).unwrap();
            let body = ws.session.doc.bodies[0].id;
            let ctx = egui::Context::default();
            frame(&ctx, &mut ws, Vec::new());
            ws.visualizing = true;
            frame(&ctx, &mut ws, Vec::new());
            let _ = ws.run("select", serde_json::json!({ "picks": [{"kind": "body", "body": body.0}] }));
            let _ = ws.run("set_appearance", serde_json::json!({ "items": [body.0], "appearance": "Aluminum" }));
            let had = ws.session.doc.bodies[0].appearance.is_some();
            for _ in 0..3 {
                frame(&ctx, &mut ws, Vec::new());
            }
            for _ in 0..2 {
                ws.act(Action::Command("undo"), "Undo");
                frame(&ctx, &mut ws, Vec::new());
            }
            frame(&ctx, &mut ws, vec![undo_key(true), undo_key(false)]);
            for _ in 0..5 {
                frame(&ctx, &mut ws, Vec::new());
            }
            let _ = tx.send((had, ws.session.doc.bodies.len(), ws.visualizing));
        });
        let (had, after, still) = rx.recv_timeout(std::time::Duration::from_secs(60)).expect("the window kept drawing frames");
        assert!(had, "the material went on");
        assert_eq!(after, 0, "three undos: material, pick, extrude");
        assert!(still);
    }

    /// The same through the window menu's Ctrl+Z (Linux and Windows have no native menu), with the body picked as
    /// when giving it a color: the menu's undo goes through `run`, not the key handler.
    #[test]
    fn menu_undo_in_visualization_with_the_body_picked() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Vis");
            let mut ws = Workspace::new(session, crate::settings::Settings::default());
            ws.session.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
            ws.session.execute("circle", &serde_json::json!({"center": [0, 0], "radius": 5})).unwrap();
            let k = ws.session.active_sketch.unwrap().0;
            ws.session.execute("extrude", &serde_json::json!({"sketch": k, "region": 0, "distance": 10})).unwrap();
            let body = ws.session.doc.bodies[0].id;
            let ctx = egui::Context::default();
            frame(&ctx, &mut ws, Vec::new());
            ws.visualizing = true;
            ws.session.selection = vec![shapecraft_doc::Pick::Body { body }];
            for _ in 0..3 {
                frame(&ctx, &mut ws, Vec::new());
            }
            // The first takes the pick back (a change of selection is a step of its own), the second the extrude.
            ws.act(Action::Command("undo"), "Undo");
            frame(&ctx, &mut ws, Vec::new());
            ws.act(Action::Command("undo"), "Undo");
            for _ in 0..5 {
                frame(&ctx, &mut ws, Vec::new());
            }
            let _ = tx.send((ws.session.doc.bodies.len(), ws.visualizing));
        });
        let (after, still) = rx.recv_timeout(std::time::Duration::from_secs(60)).expect("the window kept drawing frames");
        assert_eq!(after, 0);
        assert!(still);
    }

    fn key(k: egui::Key) -> [egui::Event; 2] {
        let e = |pressed| egui::Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        [e(true), e(false)]
    }

    /// The banner says how each Rectangle type is drawn, in a sketch and while its plane is still to be picked (Center
    /// had Diagonal's words).
    #[test]
    fn each_rectangle_type_has_its_own_banner() {
        let texts = [
            "Click the center, then a corner. Type to set the size",
            "Click one corner, then the opposite one. Type to set the size",
            "Click both ends of one side, then pull out the width. Type to set it",
        ];
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Banner");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        let ctx = egui::Context::default();
        for sketching in [false, true] {
            if sketching {
                ws.session.execute("sketch", &serde_json::json!({"plane": "xy", "look": false})).unwrap();
            }
            for (i, text) in texts.iter().enumerate() {
                ws.start_variant(ToolKind::Rectangle, "Rectangle", i);
                assert_eq!(matches!(ws.tool, Tool::PickPlane { .. }), !sketching);
                frame(&ctx, &mut ws, Vec::new());
                assert_eq!(ws.seen_banner, *text);
            }
        }
    }

    /// A new workspace, with a sketch open on the ground plane or none.
    fn sketching(open: bool) -> (egui::Context, Workspace) {
        let mut session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Types");
        if open {
            session.execute("sketch", &serde_json::json!({"plane": "xy", "look": false})).unwrap();
        }
        (egui::Context::default(), Workspace::new(session, crate::settings::Settings::default()))
    }

    /// The type the armed sketch tool draws, read from the tool rather than from the remembered type's name.
    fn armed_type(ws: &Workspace) -> &'static str {
        use crate::workspace::tools::PointShape;
        match &ws.tool {
            Tool::Rectangle { .. } if ws.rect_corner(glam::DVec2::ZERO, glam::DVec2::ONE) != glam::DVec2::ZERO => "Center",
            Tool::Rectangle { .. } => "Diagonal",
            Tool::Circle { .. } => "Center",
            Tool::ByPoints { shape: PointShape::Circle2, .. } => "2 Points",
            Tool::Rect3 { .. } | Tool::ByPoints { shape: PointShape::Circle3, .. } => "3 Points",
            Tool::Polygon { .. } => match ws.polygon_sides() {
                3 => "Triangle",
                5 => "Pentagon",
                6 => "Hexagon",
                8 => "Octagon",
                _ => "another polygon",
            },
            Tool::Spline { control: true, .. } => "Control",
            Tool::Spline { .. } => "Fit",
            _ => "another tool",
        }
    }

    /// R, C, G and I on the tool they armed go on to its next type and around.
    #[test]
    fn a_sketch_tools_key_cycles_its_types() {
        use egui::Key;
        let presses: [(Key, &str, &[&str]); 4] = [
            (Key::R, "Rectangle", &["Diagonal", "3 Points", "Center", "Diagonal"]),
            (Key::C, "Circle", &["Center", "2 Points", "3 Points", "Center"]),
            (Key::G, "Polygon", &["Pentagon", "Hexagon", "Octagon", "Triangle", "Pentagon"]),
            (Key::I, "Spline", &["Fit", "Control", "Fit"]),
        ];
        let (ctx, mut ws) = sketching(true);
        for (k, label, types) in presses {
            for (i, want) in types.iter().enumerate() {
                frame(&ctx, &mut ws, key(k).to_vec());
                assert_eq!(armed_type(&ws), *want, "{label}, press {}: the tool", i + 1);
                let shown = crate::workspace::toolbar::variants(label).0[ws.variant(label)];
                assert_eq!(shown, *want, "{label}, press {}: the toolbar's label", i + 1);
                assert!(ws.cycled.is_none(), "the banner and the toolbar say it, no bubble");
            }
        }
    }

    #[test]
    fn holding_a_sketch_tools_key_cycles_once() {
        let (ctx, mut ws) = sketching(true);
        frame(&ctx, &mut ws, key(egui::Key::R).to_vec());
        for repeat in [false, true, true, true, true, true] {
            let held = egui::Event::Key { key: egui::Key::R, physical_key: None, pressed: true, repeat, modifiers: egui::Modifiers::NONE };
            frame(&ctx, &mut ws, vec![held]);
        }
        assert_eq!(ws.variant("Rectangle"), 2);
    }

    /// An ellipse by its box is the same kind of tool as a circle by points, but C isn't its key.
    #[test]
    fn c_over_a_boxed_ellipse_arms_circle() {
        let (ctx, mut ws) = sketching(true);
        ws.start_variant(ToolKind::Ellipse, "Ellipse", 1);
        frame(&ctx, &mut ws, key(egui::Key::C).to_vec());
        assert_eq!(ws.variant("Circle"), 0);
        assert!(matches!(ws.tool, Tool::Circle { center: None }));
    }

    #[test]
    fn a_sketch_tools_key_waits_while_typing() {
        let (ctx, mut ws) = sketching(true);
        ws.tool = Tool::Rectangle { first: Some(glam::DVec2::ZERO) };
        ws.numeric = Some("10".into());
        frame(&ctx, &mut ws, key(egui::Key::R).to_vec());
        assert_eq!(ws.variant("Rectangle"), 1);
        assert!(matches!(ws.tool, Tool::Rectangle { first: Some(_) }));
    }

    #[test]
    fn cycling_drops_the_half_drawn_shape() {
        let (ctx, mut ws) = sketching(true);
        ws.tool = Tool::Rectangle { first: Some(glam::DVec2::ZERO) };
        frame(&ctx, &mut ws, key(egui::Key::R).to_vec());
        assert!(matches!(ws.tool, Tool::Rect3 { a: None, b: None }));
        assert!(ws.session.active_sketch().unwrap().entities.is_empty());
    }

    /// A lesson runs on the default types, and its instructions cover the banner that would say one changed.
    #[test]
    fn no_cycling_in_a_tutorial() {
        let (ctx, mut ws) = sketching(true);
        let lesson = crate::tutorials::lesson("coaster").unwrap();
        let base = crate::tutorials::snapshot(&ws.session);
        ws.tutorial = Some(Box::new(crate::workspace::tutorial::TutorialRun::new(lesson, 0, base)));
        for _ in 0..2 {
            frame(&ctx, &mut ws, key(egui::Key::C).to_vec());
        }
        assert_eq!(ws.variant("Circle"), 0);
        assert!(matches!(ws.tool, Tool::Circle { center: None }));
    }

    #[test]
    fn no_cycling_while_picking_a_plane() {
        let (ctx, mut ws) = sketching(false);
        for _ in 0..2 {
            frame(&ctx, &mut ws, key(egui::Key::R).to_vec());
        }
        assert_eq!(ws.variant("Rectangle"), 1);
        assert!(matches!(ws.tool, Tool::PickPlane { .. }));
    }

    /// + and - zoom the view in and out (#34); while a circle waits for its size, "-" is the start of a typed value
    /// and leaves the view alone.
    #[test]
    fn plus_and_minus_zoom() {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Zoom");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        let d0 = ws.camera.distance;
        frame(&ctx, &mut ws, key(egui::Key::Plus).to_vec());
        let d1 = ws.camera.distance;
        assert!(d1 < d0 * 0.95, "+ zooms in: {d0} -> {d1}");
        frame(&ctx, &mut ws, key(egui::Key::Minus).to_vec());
        frame(&ctx, &mut ws, key(egui::Key::Minus).to_vec());
        let d2 = ws.camera.distance;
        assert!(d2 > d1 * 1.2, "- zooms out: {d1} -> {d2}");
        ws.session.execute("sketch", &serde_json::json!({"plane": "xy", "look": false})).unwrap();
        ws.tool = Tool::Circle { center: Some(glam::DVec2::ZERO) };
        let d3 = ws.camera.distance;
        frame(&ctx, &mut ws, key(egui::Key::Minus).to_vec());
        assert_eq!(ws.camera.distance, d3, "a circle waiting for its size keeps the view");
    }

    /// #128, #129: a circle by two or three points, an ellipse by its box; points in a line wait for another.
    #[test]
    fn circles_by_points_and_an_ellipse_by_its_box() {
        use crate::workspace::tools::{PointShape, Tool};
        use glam::DVec2;
        use shapecraft_doc::SketchEntity;
        let mut s = shapecraft_engine::Session::new(std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Points");
        s.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
        let mut ws = crate::workspace::Workspace::new(s, crate::settings::Settings::default());
        let last = |ws: &crate::workspace::Workspace| ws.session.active_sketch().unwrap().entities.last().cloned();
        ws.add_by_points(PointShape::Circle2, &[DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0)]);
        assert!(
            matches!(last(&ws), Some(SketchEntity::Circle { center, radius }) if center.distance(DVec2::new(5.0, 0.0)) < 1e-9 && (radius - 5.0).abs() < 1e-9)
        );
        assert!(matches!(&ws.tool, Tool::ByPoints { shape: PointShape::Circle2, pts } if pts.is_empty()));
        ws.add_by_points(PointShape::Circle3, &[DVec2::new(20.0, 0.0), DVec2::new(30.0, 0.0), DVec2::new(25.0, 5.0)]);
        assert!(
            matches!(last(&ws), Some(SketchEntity::Circle { center, radius }) if center.distance(DVec2::new(25.0, 0.0)) < 1e-9 && (radius - 5.0).abs() < 1e-9)
        );
        ws.add_by_points(PointShape::EllipseBox, &[DVec2::new(0.0, 20.0), DVec2::new(8.0, 26.0)]);
        assert!(matches!(last(&ws), Some(SketchEntity::Ellipse { center, rx, ry, .. })
            if center.distance(DVec2::new(4.0, 23.0)) < 1e-9 && (rx - 4.0).abs() < 1e-9 && (ry - 3.0).abs() < 1e-9));
        let n = ws.session.active_sketch().unwrap().entities.len();
        ws.add_by_points(PointShape::Circle3, &[DVec2::new(0.0, 50.0), DVec2::new(5.0, 50.0), DVec2::new(10.0, 50.0)]);
        assert_eq!(ws.session.active_sketch().unwrap().entities.len(), n, "three points in a line make no circle");
        assert!(matches!(&ws.tool, Tool::ByPoints { pts, .. } if pts.len() == 2));
    }

    /// Slot: the typed length and radius stay as dimensions and nothing is left picked; Escape in Extend takes back all it
    /// grew, Return keeps it.
    #[test]
    fn slot_keeps_typed_sizes_and_extend_goes_back() {
        use crate::workspace::tools::Tool;
        use glam::DVec2;
        use serde_json::json;
        let mut s = shapecraft_engine::Session::new(std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Slot");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        let mut ws = crate::workspace::Workspace::new(s, crate::settings::Settings::default());
        ws.add_slot(false, DVec2::new(2.0, 3.0), DVec2::new(12.0, 3.0), 2.5, Some(10.0), true);
        assert!(matches!(ws.tool, Tool::Slot { middle: false, a: None, b: None, length: None, radius: None }), "ready for the next one");
        assert!(ws.session.selection.is_empty());
        let sk = ws.session.active_sketch().unwrap();
        assert!(
            sk.constraints.iter().any(
                |c| matches!(c, shapecraft_doc::Constraint::Distance { a, value, .. } if a.entity() == 4 && (value - 10.0).abs() < 1e-9)
            )
        );
        assert!(sk.constraints.iter().any(|c| matches!(c, shapecraft_doc::Constraint::Radius { value, .. } if (value - 2.5).abs() < 1e-9)));
        // One undo takes the slot with both its sizes.
        let depth = ws.session.undo_depth();
        ws.add_slot(true, DVec2::new(40.0, 3.0), DVec2::new(45.0, 3.0), 2.5, Some(10.0), true);
        assert_eq!(ws.session.undo_depth(), depth + 1);
        assert!(ws.run("undo", json!({})).is_some());
        assert_eq!(ws.session.active_sketch().unwrap().entities.len(), 5);
        // Return fixes a typed length and radius one by one; Return alone then finishes.
        let typed = |ws: &mut crate::workspace::Workspace, v: &str| {
            ws.numeric = (!v.is_empty()).then(|| v.to_string());
            ws.commit_tool();
        };
        ws.tool = Tool::Slot { middle: false, a: Some(DVec2::new(0.0, 50.0)), b: Some(DVec2::new(9.0, 50.0)), length: None, radius: None };
        typed(&mut ws, "2");
        assert!(matches!(ws.tool, Tool::Slot { radius: Some(r), .. } if (r - 2.0).abs() < 1e-9));
        typed(&mut ws, "12");
        assert!(matches!(ws.tool, Tool::Slot { b: Some(b), length: Some(_), .. } if (b.x - 12.0).abs() < 1e-9));
        typed(&mut ws, "");
        assert_eq!(ws.session.active_sketch().unwrap().entities.len(), 10);
        assert!(ws.run("undo", json!({})).is_some());
        // ⌘Z with a drawing tool: mid-shape nothing, else the last step, and the tool stays armed.
        ws.session.execute("line", &json!({"a": [-50, 3], "b": [-40, 3]})).unwrap();
        let depth = ws.session.undo_depth();
        for (first, left) in [(Some(DVec2::ZERO), depth), (None, depth - 1)] {
            ws.tool = Tool::Rectangle { first };
            ws.act(Action::Command("undo"), "Undo");
            assert_eq!(ws.session.undo_depth(), left);
            assert!(matches!(ws.tool, Tool::Rectangle { first: f } if f == first));
        }
        // A rectangle's typed width is fixed the same way, and the height is next.
        ws.tool = Tool::Rectangle { first: Some(DVec2::ZERO) };
        typed(&mut ws, "12");
        assert_eq!(ws.rect_width, Some(12.0));
        assert!(matches!(ws.tool, Tool::Rectangle { first: Some(_) }));
        ws.rect_width = None;
        ws.tool = Tool::Idle;
        ws.session.execute("line", &json!({"a": [-5, 3], "b": [-3, 3]})).unwrap();
        for keep in [false, true] {
            ws.start_tool(crate::workspace::toolbar::ToolKind::Extend);
            let before = ws.session.active_sketch().unwrap().entities.clone();
            let depth = ws.session.undo_depth();
            for _ in 0..2 {
                let _ = ws.run("extend", json!({"entity": 5, "at": [-3, 3]}));
            }
            assert_eq!(ws.session.undo_depth(), depth + 2);
            if keep {
                ws.commit_tool();
                assert_ne!(ws.session.active_sketch().unwrap().entities, before);
            } else {
                ws.escape();
                assert_eq!(ws.session.active_sketch().unwrap().entities, before);
            }
            assert!(matches!(ws.tool, Tool::Idle));
            assert!(ws.session.active_sketch().is_some(), "still in the sketch");
        }
    }
}
