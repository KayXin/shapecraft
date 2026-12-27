//! The 3D viewport. Nothing here depends on the UI toolkit: the app hands us a wgpu device and shows the
//! texture we draw into, and the CLI/MCP use the same renderer headless for PNGs and thumbnails.

#![forbid(unsafe_code)]

mod blur;
mod camera;
mod colors;
mod decal;
mod display_copy;
mod dof;
mod envmap;
mod gpu;
mod lod;
mod pick;
mod post;
mod scene;
mod shadow;

pub use camera::{Camera, StandardView};
pub use colors::{Rgba, SceneColors};
pub use gpu::{Detail, Drawn, Frame, RenderError, Renderer, closed_outward};
pub use pick::{PickContext, first_that_shows, pick, pick_edge, pick_through, pick_to_project, pick_with_sketch_edges};
pub use scene::{
    Dash, DisplayMode, Overlay, PlaneTile, SceneInput, Segment, grid_step, grid_step_in, line_scale, set_dot_scale, set_hide_smooth_edges,
    set_line_scale, set_pixel_scale,
};
