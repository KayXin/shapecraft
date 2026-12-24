//! App preferences (the Preferences window and Navigation Presets), saved as JSON in the user's config folder.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Name of the navigation preset (see [`PRESETS`]).
    pub nav_preset: String,
    pub reverse_scroll: bool,
    /// Orbiting turns about the screen's own axes, past straight up and down (#99).
    #[serde(default)]
    pub free_orbit: bool,
    /// Preferences ▸ ShapeCraft ▸ ShapeCraft Extras: tool options beyond what a .shapr file holds (a Two-Sided
    /// extrude, a Fillet or Chamfer on a round's side edge replacing that round); ShapeCraft projects keep them, a .shapr
    /// export takes such a body as it is. Off = only what a .shapr can hold.
    #[serde(default, alias = "visual_extras")]
    pub extras: bool,
    /// Adding to the selection needs Shift held (otherwise every click adds).
    pub extend_needs_shift: bool,
    /// Preferences ▸ Theme: "System", "Light" or "Dark".
    pub theme: String,
    pub start_with: String,
    pub menu_labels: String,
    /// Preferences ▸ Accent Color (a name in theme::ACCENTS).
    pub accent: String,
    /// Preferences ▸ Menu Icon Size: "Large" (as before) or "Small" (the left and right columns at 0.85).
    pub menu_icons: String,
    pub circular_annotations: String,
    pub single_key_action: String,
    /// Where a running tool's Done / Cancel show: "Bottom of View", "Toolbar" (the classic ✓ / ✕ cells
    /// in the left column, 26.142 and earlier) or "Both".
    pub confirm_buttons: String,
    /// Preferences ▸ ShapeCraft ▸ Graphics: a name from [`crate::graphics::choices`]. Read at startup.
    pub graphics: String,
    /// Preferences ▸ ShapeCraft ▸ GPU: [`crate::graphics::BEST_GPU`] or a GPU's name. Read at startup.
    pub gpu: String,
    /// Preferences ▸ ShapeCraft: flip each direction of orbiting and panning, for every input device.
    pub orbit_invert_x: bool,
    pub orbit_invert_y: bool,
    pub pan_invert_x: bool,
    pub pan_invert_y: bool,
    /// Preferences ▸ Input ▸ SpaceMouse (#191): a name from [`PUCK_SPEEDS`], each kind of movement turned round, and
    /// the horizon kept level (off: the view leans with the puck).
    pub puck_speed: String,
    pub puck_invert_pan: bool,
    pub puck_invert_zoom: bool,
    pub puck_invert_turn: bool,
    pub puck_level: bool,
    pub rendering_quality: String,
    pub tessellation_quality: String,
    /// Coarser While Moving: one of `viewport::detail::CHOICES`.
    pub coarse_moving: String,
    pub always_advanced_import: bool,
    pub tutorial_clicks: bool,
    pub tutorial_keys: bool,
    /// The View popover's Appearance tab: camera animations, and the field of view (0° = always orthographic).
    pub animate_camera: bool,
    pub field_of_view: f64,
    /// Preferences ▸ General ▸ Animations: popups that grow and bounce, sliding columns, pressed buttons, gliding
    /// rows and fades (`crate::motion`). Off, things just appear, for the slowest machines.
    pub fancy_animations: bool,
    /// Preferences ▸ General ▸ Lines and Points (#107): sketch curves, body edges and points drawn thicker than usual.
    /// Off by default.
    #[serde(default)]
    pub thick_lines: bool,
    /// Preferences ▸ User Interface on touch screens (#130): the interface's size against the size picked for the
    /// screen, as "70%"…"125%".
    pub interface_size: String,
    /// The same size held upright and sideways: the smaller of the two (#130).
    pub same_size_both_ways: bool,
    /// Preferences ▸ History (#118): ⌘⌫ (Ctrl+Backspace) deletes the step whose card is open. Off by default.
    pub delete_step_key: bool,
    /// Preferences ▸ Move/Rotate (#51): arrow keys nudge what Move holds, 1 mm or 1° (⇧ 10). Off by default.
    pub arrow_nudge: bool,
    /// Preferences ▸ Sketching: a Select button on top of the sketch column puts the tool down. Off by default.
    pub sketch_select_button: bool,
    /// Preferences ▸ Sketching: picking the plane for a waiting sketch tool turns the view to face it. Off by default.
    pub sketch_turns_view: bool,
    /// Preferences ▸ Tutorials (#48): the lessons show the whole tool column, not only the step's tools. Off by default.
    #[serde(default)]
    pub tutorial_full_column: bool,
    /// Points on this screen per real millimetre, from View ▸ Calibrate Actual Size (0 = not calibrated yet).
    pub screen_points_per_mm: f64,
    /// The Items sidebar's width; its right edge drags between 200 and 500 (as observed).
    pub items_width: f32,
    /// Constraint Settings (sketching): auto-constraining, the badges of every constraint (not just the selected
    /// elements'), locked dimensions, and which picked element stays put when constraining (the first or last).
    pub auto_constrain: bool,
    pub always_show_constraints: bool,
    pub always_show_dimensions: bool,
    pub anchor_last: bool,
    /// The Parameter Card's ⋯ menu (s29-013): open it when a tool starts, and when a History step is edited; and
    /// where it was last dragged (its top-left corner, points), kept for every card.
    pub card_on_tool_start: bool,
    pub card_on_history_edit: bool,
    pub card_at: Option<[f32; 2]>,
    /// Preferences ▸ Language: a name from [`crate::i18n::LANGUAGES`].
    pub language: String,
    pub ui_font: String,
    /// Keyboard Shortcuts' customised keys: (command label, keys as shown, e.g. "⌃⌥D").
    pub custom_keys: Vec<(String, String)>,
    /// File ▸ Export to ▸ Quick Export to Favorite Formats: the formats of the last export (their list names) and
    /// the folder they went to.
    pub favorite_formats: Vec<String>,
    /// The first run's answer (onboarding): "mouse" or "trackpad"; empty until asked.
    pub device: String,
    /// The same question on a tablet (its own answer): "pencil" or "keyboard" ("touch" from before 0.7.7, when fingers were a choice); empty until asked.
    pub tablet_device: String,
    /// The first run's second question (navigation style) has been answered or skipped.
    pub nav_asked: bool,
    /// A view-only phone's first project showed what it can do ("View and share here").
    pub view_only_seen: bool,
    pub last_export_dir: Option<String>,
    /// Show Grid, Show World Axes and Show Pinned Measurements: one choice for every project, as observed.
    pub show_grid: bool,
    pub show_axes: bool,
    pub show_pinned: bool,
    /// Screenshot mode's last switches: the grid, a see-through background, body edges (its size is the
    /// "Resolution" tool variant).
    pub shot_grid: bool,
    pub shot_transparent: bool,
    pub shot_edges: bool,
    /// Each tool's picked variant (Rectangle ▸ 3 Points, Fillet ▸ G2 …), by its label.
    pub tool_variants: std::collections::BTreeMap<String, usize>,
    /// Export ▸ Slicer: the slicer last opened (its name).
    pub slicer: String,
    /// The Print workspace: printer, limits, what it shows.
    pub print: PrintPrefs,
    /// Export ▸ SVG: join connected curves into one shape, keep true curves, pixels per inch, curve resolution (0–100).
    pub svg_join: bool,
    pub svg_curves: bool,
    pub svg_dpi: f64,
    pub svg_resolution: f64,
    /// The in-app tutorials finished (their ids), ticked on their cards.
    pub tutorials_done: Vec<String>,
    /// The units last picked in a project: new projects start in them (#123), as the units popover's choice carries
    /// over. Empty = millimeters.
    pub new_project_units: Option<shapecraft_doc::Units>,
    /// The projects screen shows the folders as a tree down its left side (Sort menu ▸ Folder Tree).
    pub home_tree: bool,
    /// Preferences ▸ ShapeCraft ▸ Updates: look for a new version at start and once a day, download it in the
    /// background, and what closing ShapeCraft does with a downloaded update ("Ask" or "Always Update").
    pub update_check: bool,
    pub update_download: bool,
    pub update_on_close: String,
    /// A version passed over with Skip This Version (`0.4.1`); a newer one is offered again.
    pub update_skip: String,
    /// Import Preferences: "Quality", "Speed" or "Custom", Custom's switches (simplify, healing, edges, sewing), and
    /// "Don't show this again".
    pub import_mode: String,
    pub import_custom: [bool; 4],
    /// Import Preferences ▸ Custom ▸ Import Planar Curves as Sketches.
    pub import_curves: bool,
    pub import_skip_prefs: bool,
    /// Preferences ▸ Tablet: serve ShapeCraft to a browser (iPad, iPhone, another computer), on this port, to the
    /// whole network or this computer only, with this pairing key (made the first time it's turned on).
    pub tablet_serve: bool,
    pub tablet_port: u16,
    pub tablet_network: bool,
    pub tablet_key: String,
    /// Preferences ▸ Sync: the Work Folder projects save to (empty: Documents/ShapeCraft), and the backups, first
    /// first: a cloud app's key (`cloud::Cloud::key`, so it follows that app's folder wherever it's moved) or
    /// "folder:<path>" (a NAS, a drive, any folder). See `backup`.
    pub work_folder: String,
    pub backups: Vec<String>,
    /// Each computer backs up into a folder of its own (off: computers sharing a Work Folder through a cloud app
    /// share one backup too); how many older copies of each project a backup keeps; back up after every save
    /// (otherwise on Save ⌘S, closing a project and quitting, which leaves a gap to go back to).
    pub backup_per_computer: bool,
    pub backup_versions: u32,
    pub backup_after_change: bool,
    /// The first-run setup (look, Work Folder, backups) was answered.
    pub setup_done: bool,
    /// Preferences ▸ Tablet: a quick round pen stroke with Line draws a circle.
    pub pen_circles: bool,
    /// A quick back and forth of the pen while drawing with Line switches to an arc, and back.
    pub pen_arcs: bool,
    /// Holding the pen still and letting go opens the right-click menu (for a pen without a button). Saved under a new
    /// name when it became the default, so the old "off" that nobody chose doesn't stick.
    #[serde(rename = "pen_hold_opens_menu")]
    pub pen_hold_menu: bool,
    /// Preferences ▸ General: in a sketch with no tool on and nothing picked, a click on nothing leaves the sketch.
    pub sketch_tap_leaves: bool,
    /// Preferences ▸ General: a sketch stays shown until every one of its regions has been used, not just every curve.
    pub keep_sketches: bool,
    /// Preferences ▸ General: edges between faces that run on smoothly into each other aren't drawn. Off by default.
    pub hide_smooth_edges: bool,
    /// Preferences ▸ General: what a picked flat face starts, "Offset Face" (as observed) or "Extrude".
    pub face_starts: String,
    /// Preferences ▸ General: a fillet or chamfer pulled farther than the part can take stays at the biggest that works
    /// (off: the edge goes sharp while it's too big, and letting go there leaves it so).
    pub fillet_limit: bool,
    /// Preferences ▸ Tablet: on a touch screen, starting a sketch also shows the plane squares, as with a mouse
    /// (off: the pen's first stroke picks the floor or the face under it).
    pub touch_plane_squares: bool,
    /// Preferences ▸ Advanced ▸ Geometry Kernel: "occt" or "rust". Read at startup.
    pub kernel: String,
}

/// Preferences ▸ Input ▸ SpaceMouse ▸ Speed.
pub const PUCK_SPEEDS: [&str; 7] = ["25%", "50%", "75%", "100%", "150%", "200%", "300%"];

/// The geometry kernel this run is using (set once at startup), so Preferences can say when a restart is needed.
pub static RUNNING_KERNEL: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

impl Default for Settings {
    fn default() -> Self {
        Self {
            nav_preset: "Blender".into(),
            reverse_scroll: true,
            free_orbit: false,
            extras: false,
            extend_needs_shift: true,
            theme: "System".into(),
            start_with: "Recents".into(),
            show_grid: false,
            show_axes: true,
            show_pinned: true,
            shot_grid: true,
            shot_transparent: false,
            shot_edges: true,
            menu_labels: "Always".into(),
            accent: "Blue".into(),
            menu_icons: "Large".into(),
            circular_annotations: "Radius and Diameter".into(),
            single_key_action: "Hotkeys".into(),
            confirm_buttons: "Bottom of View".into(),
            graphics: crate::graphics::AUTOMATIC.into(),
            gpu: crate::graphics::BEST_GPU.into(),
            orbit_invert_x: false,
            orbit_invert_y: false,
            pan_invert_x: false,
            pan_invert_y: false,
            puck_speed: "100%".into(),
            puck_invert_pan: false,
            puck_invert_zoom: false,
            puck_invert_turn: false,
            puck_level: true,
            rendering_quality: "High".into(),
            tessellation_quality: "High (Default)".into(),
            coarse_moving: "Automatic".into(),
            always_advanced_import: true,
            tutorial_clicks: false,
            tutorial_keys: false,
            animate_camera: true,
            field_of_view: 45.0,
            fancy_animations: true,
            thick_lines: false,
            interface_size: "100%".into(),
            same_size_both_ways: false,
            delete_step_key: false,
            arrow_nudge: false,
            sketch_select_button: false,
            sketch_turns_view: false,
            tutorial_full_column: false,
            screen_points_per_mm: 0.0,
            items_width: 300.0,
            auto_constrain: true,
            always_show_constraints: false,
            always_show_dimensions: true,
            anchor_last: false,
            card_on_tool_start: false,
            card_on_history_edit: true,
            card_at: None,
            language: "English".into(),
            ui_font: String::new(),
            favorite_formats: Vec::new(),
            device: String::new(),
            tablet_device: String::new(),
            nav_asked: false,
            view_only_seen: false,
            last_export_dir: None,
            slicer: String::new(),
            print: PrintPrefs::default(),
            svg_join: true,
            svg_curves: true,
            svg_dpi: 96.0,
            svg_resolution: 100.0,
            tool_variants: Default::default(),
            custom_keys: Vec::new(),
            tutorials_done: Vec::new(),
            new_project_units: None,
            home_tree: false,
            update_check: true,
            update_download: true,
            update_on_close: "Ask".into(),
            update_skip: String::new(),
            work_folder: String::new(),
            backups: Vec::new(),
            backup_per_computer: true,
            backup_versions: 10,
            backup_after_change: false,
            setup_done: false,
            pen_circles: true,
            pen_arcs: true,
            pen_hold_menu: true,
            sketch_tap_leaves: false,
            keep_sketches: false,
            hide_smooth_edges: false,
            face_starts: "Offset Face".into(),
            fillet_limit: false,
            touch_plane_squares: false,
            kernel: "occt".into(),
            import_mode: "Quality".into(),
            import_custom: [true; 4],
            import_curves: true,
            import_skip_prefs: false,
            tablet_serve: false,
            tablet_port: crate::tablet::DEFAULT_PORT,
            tablet_network: true,
            tablet_key: String::new(),
        }
    }
}

impl Settings {
    /// Multipliers for an orbit's x and y movement.
    pub fn orbit_signs(&self) -> (f64, f64) {
        (if self.orbit_invert_x { -1.0 } else { 1.0 }, if self.orbit_invert_y { -1.0 } else { 1.0 })
    }

    /// Multipliers for a pan's x and y movement.
    pub fn pan_signs(&self) -> (f64, f64) {
        (if self.pan_invert_x { -1.0 } else { 1.0 }, if self.pan_invert_y { -1.0 } else { 1.0 })
    }

    /// The 3D mouse's speed, 1 = 100%.
    pub fn puck_speed(&self) -> f64 {
        let v = self.puck_speed.trim_end_matches('%').parse::<f64>().unwrap_or(100.0);
        if v.is_finite() { v.clamp(10.0, 500.0) / 100.0 } else { 1.0 }
    }

    pub fn default_path() -> Option<PathBuf> {
        // A test copy can keep its Preferences apart from the installed app's.
        if let Some(own) = std::env::var_os("SHAPECRAFT_SETTINGS").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(own));
        }
        let dir = dirs::config_dir()?;
        let path = dir.join("ShapeCraft").join("settings.json");
        // Settings saved before the rename (as Shayper3D) are copied over once.
        let old = dir.join("Shayper3D").join("settings.json");
        if !path.exists() && old.exists() && std::fs::create_dir_all(dir.join("ShapeCraft")).is_ok() {
            let _ = std::fs::copy(&old, &path);
        }
        Some(path)
    }

    /// Reads the settings, falling back to the defaults when the file is missing or unreadable.
    pub fn load(path: &Path) -> Self {
        let mut s: Self = std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        // Our own presets were named after the app before the rename ("Shayper3D Default").
        if let Some(rest) = s.nav_preset.strip_prefix("Shayper3D ") {
            s.nav_preset = format!("ShapeCraft {rest}");
        }
        s
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        // Through a second file: being cut short here would otherwise reset every preference on the next start.
        let next = path.with_extension("json.tmp");
        std::fs::write(&next, text)?;
        shapecraft_doc::project::replace(&next, path)
    }

    /// Applies the field of view to a camera, what it looks at staying as big on screen.
    pub fn apply_view(&self, camera: &mut shapecraft_render::Camera) {
        let lens = self.lens();
        camera.always_ortho = lens.is_none();
        if let Some(fov) = lens {
            camera.set_fov(fov);
        }
    }

    /// The field of view in radians, none for an orthographic view. The slider's 45° (the reference's default) is drawn as
    /// our tuned 30° vertical view (a guess: the reference doesn't say which angle the slider measures).
    pub fn lens(&self) -> Option<f64> {
        let fov = if self.field_of_view.is_finite() { self.field_of_view.clamp(0.0, 90.0) } else { 45.0 };
        (fov >= 0.5).then(|| (fov * 2.0 / 3.0).to_radians())
    }

    pub fn preset(&self) -> &'static Preset {
        PRESETS.iter().find(|p| p.name == self.nav_preset).unwrap_or(&BLENDER)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavAction {
    Orbit,
    Pan,
    Zoom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mods {
    None,
    Shift,
    Ctrl,
    Alt,
    AltShift,
}

/// One mouse gesture: a button dragged with modifiers held.
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    pub button: Button,
    pub mods: Mods,
    pub action: NavAction,
}

#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub name: &'static str,
    /// The devices it covers, as listed under the name.
    pub devices: &'static str,
    /// Listed under "ShapeCraft Presets" (else "Popular Presets").
    pub own: bool,
    pub recommended: bool,
    pub mouse: &'static [Binding],
    /// Holding Space turns a left drag into a pan (Figma's hand tool, #31); a Space tap keeps its own job.
    pub space_pan: bool,
    /// A two-finger drag on a trackpad (or a Magic Mouse swipe): the keys that make it pan and those that make it
    /// orbit, as the presets' diagrams show them; `None` is the drag with no key held (#206).
    pub trackpad: Trackpad,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trackpad {
    /// A two-finger drag orbits; Shift, ⌘ or Option with it pans (the default preset).
    OrbitsShiftCmdOptionPans,
    /// A two-finger drag orbits; Shift with it pans.
    OrbitsShiftPans,
    /// A two-finger drag pans; Shift with it orbits (Classic, Fusion 360).
    PansShiftOrbits,
}

impl Trackpad {
    /// Whether a two-finger drag with these keys held pans (else it orbits).
    pub fn pans(self, shift: bool, alt: bool) -> bool {
        match self {
            Self::OrbitsShiftCmdOptionPans => shift || alt,
            Self::OrbitsShiftPans => shift,
            Self::PansShiftOrbits => !shift,
        }
    }

    /// The keys under the Pan and Orbit pictures of the presets' diagram.
    pub fn labels(self) -> (Option<&'static str>, Option<&'static str>) {
        match self {
            Self::OrbitsShiftCmdOptionPans => (Some("SHIFT / CMD / OPTION"), None),
            Self::OrbitsShiftPans => (Some("SHIFT"), None),
            Self::PansShiftOrbits => (None, Some("SHIFT")),
        }
    }
}

const fn b(button: Button, mods: Mods, action: NavAction) -> Binding {
    Binding { button, mods, action }
}

use Button::{Left, Middle, Right};
use Mods::{Alt, AltShift, Ctrl, Shift};
use NavAction::{Orbit, Pan, Zoom};

const BLENDER: Preset = Preset {
    name: "Blender",
    devices: "Standard Mouse, Trackpad",
    own: false,
    recommended: false,
    mouse: &[b(Middle, Mods::None, Orbit), b(Middle, Shift, Pan), b(Middle, Ctrl, Zoom), b(Right, Mods::None, Orbit), b(Right, Shift, Pan)],
    space_pan: false,
    trackpad: Trackpad::OrbitsShiftPans,
};

/// The presets in the reference's order. Mouse bindings follow each source app's own conventions (Blender's was
/// observed in the reference's diagram; our own two are a guess until observed).
pub const PRESETS: &[Preset] = &[
    Preset {
        name: "ShapeCraft Default",
        devices: "Standard Mouse, Magic Mouse, Trackpad",
        own: true,
        recommended: true,
        mouse: &[b(Right, Mods::None, Orbit), b(Middle, Mods::None, Pan), b(Right, Shift, Pan)],
        space_pan: false,
        trackpad: Trackpad::OrbitsShiftCmdOptionPans,
    },
    Preset {
        name: "ShapeCraft Classic",
        devices: "Standard Mouse, Magic Mouse, Trackpad",
        own: true,
        recommended: false,
        mouse: &[b(Right, Mods::None, Orbit), b(Middle, Mods::None, Pan)],
        space_pan: false,
        trackpad: Trackpad::PansShiftOrbits,
    },
    Preset {
        name: "Alias",
        devices: "Standard Mouse",
        own: false,
        recommended: false,
        mouse: &[b(Left, AltShift, Orbit), b(Middle, AltShift, Pan), b(Right, AltShift, Zoom)],
        space_pan: false,
        trackpad: Trackpad::OrbitsShiftPans,
    },
    Preset {
        name: "Catia",
        devices: "Standard Mouse",
        own: false,
        recommended: false,
        mouse: &[b(Middle, Mods::None, Pan), b(Middle, Ctrl, Orbit), b(Right, Ctrl, Zoom)],
        space_pan: false,
        trackpad: Trackpad::OrbitsShiftPans,
    },
    Preset {
        name: "NX",
        devices: "Standard Mouse",
        own: false,
        recommended: false,
        mouse: &[b(Middle, Mods::None, Orbit), b(Middle, Shift, Pan), b(Middle, Ctrl, Zoom)],
        space_pan: false,
        trackpad: Trackpad::OrbitsShiftPans,
    },
    BLENDER,
    Preset {
        name: "Plasticity",
        devices: "Standard Mouse",
        own: false,
        recommended: false,
        mouse: &[b(Right, Mods::None, Orbit), b(Right, Shift, Pan), b(Right, Ctrl, Zoom)],
        space_pan: false,
        trackpad: Trackpad::OrbitsShiftPans,
    },
    Preset {
        name: "Fusion 360",
        devices: "Standard Mouse, Trackpad",
        own: false,
        recommended: false,
        mouse: &[b(Middle, Mods::None, Pan), b(Middle, Shift, Orbit)],
        space_pan: false,
        trackpad: Trackpad::PansShiftOrbits,
    },
    Preset {
        name: "SolidWorks",
        devices: "Standard Mouse",
        own: false,
        recommended: false,
        mouse: &[b(Middle, Mods::None, Orbit), b(Middle, Ctrl, Pan), b(Middle, Shift, Zoom)],
        space_pan: false,
        trackpad: Trackpad::OrbitsShiftPans,
    },
    Preset {
        name: "Onshape",
        devices: "Standard Mouse",
        own: false,
        recommended: false,
        mouse: &[b(Right, Mods::None, Orbit), b(Middle, Mods::None, Pan)],
        space_pan: false,
        trackpad: Trackpad::OrbitsShiftPans,
    },
    Preset {
        name: "Rhino",
        devices: "Standard Mouse",
        own: false,
        recommended: false,
        mouse: &[b(Right, Mods::None, Orbit), b(Right, Shift, Pan), b(Right, Ctrl, Zoom)],
        space_pan: false,
        trackpad: Trackpad::OrbitsShiftPans,
    },
    Preset {
        name: "SketchUp",
        devices: "Standard Mouse",
        own: false,
        recommended: false,
        mouse: &[b(Middle, Mods::None, Orbit), b(Middle, Shift, Pan)],
        space_pan: false,
        trackpad: Trackpad::OrbitsShiftPans,
    },
    // #31: Figma's hand (Space + drag) and middle-drag pan; the wheel zooms as everywhere. Figma has no orbit, so the
    // right button turns the view.
    Preset {
        name: "Figma",
        devices: "Standard Mouse, Trackpad",
        own: false,
        recommended: false,
        mouse: &[b(Right, Mods::None, Orbit), b(Middle, Mods::None, Pan), b(Right, Shift, Pan)],
        space_pan: true,
        trackpad: Trackpad::PansShiftOrbits,
    },
];

impl Preset {
    /// What a drag with this button and these modifiers does, if anything.
    pub fn action(&self, button: Button, shift: bool, ctrl: bool, alt: bool) -> Option<NavAction> {
        let mods = match (shift, ctrl, alt) {
            (true, false, true) => AltShift,
            (_, _, true) => Alt,
            (_, true, _) => Ctrl,
            (true, _, _) => Shift,
            _ => Mods::None,
        };
        self.mouse.iter().find(|m| m.button == button && m.mods == mods).map(|m| m.action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A two-finger drag as each preset's diagram shows it (#206): Fusion 360 and Classic pan with no key and orbit
    /// with Shift; the default orbits, and Shift, ⌘ or Option pan; Blender pans with Shift only.
    #[test]
    fn trackpad_drags_follow_the_preset() {
        let preset = |name: &str| Settings { nav_preset: name.into(), ..Settings::default() }.preset().trackpad;
        for name in ["Fusion 360", "ShapeCraft Classic"] {
            assert!(preset(name).pans(false, false) && !preset(name).pans(true, false), "{name}");
        }
        let d = preset("ShapeCraft Default");
        assert!(!d.pans(false, false) && d.pans(true, false) && d.pans(false, true));
        let b = preset("Blender");
        assert!(!b.pans(false, false) && b.pans(true, false) && !b.pans(false, true));
        assert_eq!(Settings::default().preset().trackpad, Trackpad::OrbitsShiftPans, "the app's default (Blender) is unchanged");
    }

    #[test]
    fn blender_is_the_default_and_maps_like_the_reference() {
        let s = Settings::default();
        let p = s.preset();
        assert_eq!(p.name, "Blender");
        assert_eq!(p.action(Button::Middle, false, false, false), Some(NavAction::Orbit));
        assert_eq!(p.action(Button::Middle, true, false, false), Some(NavAction::Pan));
        assert_eq!(p.action(Button::Middle, false, true, false), Some(NavAction::Zoom));
        assert_eq!(p.action(Button::Left, false, false, false), None);
    }

    #[test]
    fn settings_round_trip_and_tolerate_missing_fields() {
        let s: Settings = serde_json::from_str(r#"{"nav_preset": "Fusion 360"}"#).unwrap_or_default();
        assert_eq!(s.preset().name, "Fusion 360");
        assert!(s.reverse_scroll);
        assert_eq!(s.orbit_signs(), (1.0, 1.0));
        assert_eq!(Settings { orbit_invert_y: true, pan_invert_x: true, ..s.clone() }.orbit_signs(), (1.0, -1.0));
        assert_eq!(Settings { orbit_invert_y: true, pan_invert_x: true, ..s.clone() }.pan_signs(), (-1.0, 1.0));
    }

    #[test]
    fn view_switches_missing_from_an_older_file_get_the_defaults() {
        let s: Settings = serde_json::from_str(r#"{"nav_preset": "Fusion 360"}"#).unwrap_or_default();
        assert_eq!(s.preset().name, "Fusion 360");
        assert!(!s.show_grid);
        assert!(s.show_axes);
        assert!(s.show_pinned);
    }

    #[test]
    fn presets_saved_under_the_old_app_name_still_load() {
        let dir = std::env::temp_dir().join(format!("shapecraft-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(&path, r#"{"nav_preset": "Shayper3D Classic"}"#);
        assert_eq!(Settings::load(&path).preset().name, "ShapeCraft Classic");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The Print workspace's choices, kept between projects: the printer last picked (a custom one's size), the limits
/// the checks use, the filament for estimates, and what the view shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintPrefs {
    pub printer: String,
    pub custom_size: [f64; 3],
    pub overhang: f64,
    pub bridge: f64,
    pub wall: f64,
    pub gap: f64,
    pub layer: f64,
    /// Filament slots a plate may use (one AMS holds 4; 0: any number): more colours than this go on more plates.
    pub slots: usize,
    /// Filament for the estimates: its name, density (g/cm³) and price per kg; infill 0..1.
    pub material: String,
    pub density: f64,
    pub price: f64,
    pub infill: f64,
    /// The plate, the printer's name on it, layer lines on the bodies.
    pub plate: bool,
    pub brand: bool,
    pub layers: bool,
    /// Which checks paint the bodies.
    pub overhangs: bool,
    pub bridges: bool,
    pub islands: bool,
    pub thin: bool,
    pub gaps: bool,
    pub clearances: bool,
}

impl Default for PrintPrefs {
    fn default() -> Self {
        Self {
            printer: "bambu-h2s".into(),
            custom_size: [256.0, 256.0, 256.0],
            overhang: 45.0,
            bridge: 15.0,
            wall: 0.8,
            gap: 0.2,
            layer: 0.2,
            slots: 4,
            material: "PLA".into(),
            density: 1.24,
            price: 20.0,
            infill: 0.15,
            plate: true,
            brand: true,
            layers: true,
            overhangs: true,
            bridges: true,
            islands: true,
            thin: true,
            gaps: true,
            clearances: true,
        }
    }
}
