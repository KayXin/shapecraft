//! The command registry.

use serde_json::Value;

use crate::{Params, Result, Session};

mod animate;
mod construct;
mod edit;
pub(crate) mod file;
pub(crate) mod model;
mod print;
mod sketch;
mod visual;

pub use sketch::{body_edge_entities, face_offset, offset_body_edges, offset_entities};
pub(crate) use sketch::{edge_entity, follow_projected, keep_sizes};

pub use model::{
    FillSide, ThreadFace, ThreadSpec, align_target, body_box, closest_on_triangle, extrude_auto_body, fill_sides, revolve_auto,
    set_body_shape, thread_face, to_object_level,
};

pub type RunFn = fn(&mut Session, &Params) -> Result<Value>;
pub type EnabledFn = fn(&Session) -> bool;

pub struct CommandSpec {
    /// Stable id used by scripts, the control channel and MCP.
    pub id: &'static str,
    /// What the user sees ("Extrude - One-Sided").
    pub label: &'static str,
    /// Menu path in the menu bar ("Tools/Extrude").
    pub menu: &'static str,
    /// Shortcut glyphs as shown in menus ("E", "⌘Z", "⇧⌘A").
    pub shortcut: Option<&'static str>,
    /// One-line help, shown in the hint banner and command search.
    pub help: &'static str,
    /// Parameter documentation for agents.
    pub params: &'static str,
    /// Whether a successful run is recorded in undo/history.
    pub modifies: bool,
    pub enabled: EnabledFn,
    pub run: RunFn,
}

pub(crate) fn always(_: &Session) -> bool {
    true
}

pub fn registry() -> &'static [CommandSpec] {
    static ALL: std::sync::OnceLock<Vec<CommandSpec>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut v = Vec::new();
        v.extend(edit::commands());
        v.extend(sketch::commands());
        v.extend(model::commands());
        v.extend(construct::commands());
        v.extend(file::commands());
        v.extend(visual::commands());
        v.extend(animate::commands());
        v.extend(print::commands());
        v
    })
}

/// Whether the command is one of the sketching ones, which change sketches and never bodies.
pub(crate) fn is_sketching(id: &str) -> bool {
    static IDS: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| sketch::commands().iter().map(|c| c.id).collect()).contains(&id)
}

pub fn find(id: &str) -> Option<&'static CommandSpec> {
    registry().iter().find(|c| c.id == id)
}
