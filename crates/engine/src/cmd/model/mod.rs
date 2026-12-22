//! Modeling commands. The registry table is here, with the helpers every feature shares; the features live in
//! submodules by family.

use std::sync::Arc;

use glam::DVec3;
use serde_json::Value;
use shapecraft_doc::{Body, ItemId, Pick};
use shapecraft_kernel::{BoolOp, Shape};

use crate::cmd::CommandSpec;
use crate::{EngineError, Params, Result, Session};
use boolean::{boolean_spec, split_body};
use extrude::extrude;
pub use extrude::{extrude_auto_body, to_object_level};
pub use faces::closest_on_triangle;
use faces::{chamfer, fillet, move_edge, move_faces, offset_face, project_edge, replace_face, shell};
use fill::fill;
pub use fill::{Side as FillSide, fill_sides};
pub use sweep::revolve_auto;
use sweep::{loft, revolve, sweep};
use thread::thread;
pub use thread::{ThreadFace, ThreadSpec, thread_face};
pub use transform::align_target;
use transform::{align, mirror, paste_bodies, pattern, pattern_circular, rotate, scale, translate};
use wrap::wrap_emboss;

mod boolean;
mod extrude;
mod faces;
mod fill;
mod primitive;
mod skin;
mod sweep;
mod thread;
mod transform;
mod unround;
mod wrap;

pub(crate) use extrude::extrude_block;

fn has_bodies(s: &Session) -> bool {
    !s.doc.bodies.is_empty()
}

/// Transforms also work on selected sketch curves.
fn has_bodies_or_curves(s: &Session) -> bool {
    has_bodies(s)
        || !s.doc.planes.is_empty()
        || !s.doc.images.is_empty()
        || s.selection.iter().any(|p| matches!(p, Pick::SketchEntity { .. } | Pick::Region { .. } | Pick::Sketch { .. }))
}

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "extrude",
            label: "Extrude - One-Sided",
            menu: "Tools/Extrude/One-Sided",
            shortcut: Some("E"),
            help: "Pull the arrow or type a distance; negative cuts",
            params: r#"{"distance": mm, "sketch": id, "region": n | "regions": [n, …]} | {"distance": mm, "body": id, "face": n}, "draft": degrees (0; positive leans the walls in), "sides": "one"|"symmetric", "extent": "distance"|"to_object"|"through_all" (distance then only gives the side, default -1), "to": {"body": id, "face": n}|{"plane": id}|{"body": id} (to_object: any face, a plane, or a whole body), "start_offset": mm, "start_plane": {"body", "face"}|{"plane"}? (From Plane), "result": "auto"|"new"|"union"|"subtract"|"intersect", "from": [body ids] (the bodies a union, cut or intersect works on, instead of the ones it finds)  (default: the selected region or face; negative cuts)"#,
            modifies: true,
            enabled: |_| true,
            run: extrude,
        },
        CommandSpec {
            id: "paste_bodies",
            label: "Paste",
            menu: "",
            shortcut: None,
            help: "Bodies back from their geometry as text (what Edit ▸ Cut kept), as an Unlinked Copy",
            params: r#"{"frozen": [[body id, kernel text], ...]}"#,
            modifies: true,
            enabled: |_| true,
            run: paste_bodies,
        },
        CommandSpec {
            id: "primitive",
            label: "Primitives",
            menu: "Tools/Primitives",
            shortcut: None,
            help: "A Box, Sphere, Cone or Cylinder at a point, without a sketch",
            params: r#"{"kind": "box"|"sphere"|"cone"|"cylinder", "at": [x,y,z] (base center; sphere: center), "normal": [x,y,z] (up, default Z), "x": [x,y,z] (box length direction), "length", "width", "height" (box; height signed, not 0), "diameter" (sphere, cylinder), "base_diameter", "top_diameter" (cone; top 0 = pointed), "height" (cylinder, cone; signed), "result": "new"|"union"|"subtract"|"intersect" (default new), "from": [body ids]}"#,
            modifies: true,
            enabled: |_| true,
            run: primitive::primitive,
        },
        boolean_spec("union", "Union", "Tools/Union", "⌘U", "Merge the selected bodies into the first one", BoolOp::Union),
        boolean_spec("subtract", "Subtract", "Tools/Subtract", "⌘B", "Cut the other bodies out of the first one", BoolOp::Subtract),
        boolean_spec("intersect", "Intersect", "Tools/Intersect", "⌘I", "Keep only what the selected bodies share", BoolOp::Intersect),
        CommandSpec {
            id: "fillet",
            label: "Chamfer/Fillet",
            menu: "Tools/Chamfer/Fillet/Auto",
            shortcut: Some("F"),
            help: "Drag the arrow to round the selected edges",
            params: r#"{"radius": mm, "radius2": mm? (variable: radius at each edge's start, radius2 at its end), "continuity": "g1"|"g2"? (tangent, the default, or curvature-continuous: straight outside edges between flat faces), "curvature": -1..1? (profile: -1 flat, 0 round, 1 sharp; straight edges between flat faces), "mode": "radius"|"chordal"?, "corner": "rolling_ball"|"setback"?, "body": id?, "edges": [n]?}  (default: the selected edges; all edges if a body is selected)"#,
            modifies: true,
            enabled: has_bodies,
            run: |s, p| exact_only(s, p, "Fillet", fillet),
        },
        CommandSpec {
            id: "chamfer",
            label: "Chamfer",
            menu: "Tools/Chamfer/Fillet/2-Distance Chamfer",
            shortcut: None,
            help: "Bevel the selected edges by a distance, or by two (2-Distance Chamfer)",
            params: r#"{"distance": mm, "distance2": mm? (the other face's; default the same), "face": n? (the face distance runs along), "body": id?, "edges": [n]?}  (default: the selected edges)"#,
            modifies: true,
            enabled: has_bodies,
            run: |s, p| exact_only(s, p, "Chamfer", chamfer),
        },
        CommandSpec {
            id: "fill",
            label: "Fill (Beta)",
            menu: "Tools/Fill (Beta)",
            shortcut: None,
            help: "Span boundary profiles and guide curves with a smooth solid, or close an opening of the selected edges",
            params: r#"{"profiles": [{"sketch": id, "region": n} | {"body": id, "face": n}], "guides": [{"sketch": id, "entities": [n]}]? (together one closed network), "continuity": "g0"|"g1"|"g2" (how the faces meet what's beside every edge), "sides": [{"at": [x,y,z], "continuity": "g1"}]? (the edge nearest a point), "result": "new"|"union"|"subtract"|"intersect"} | {"body": id?, "edges": [n]?} (a face through a loop of a body's edges)  (default: the selection)"#,
            modifies: true,
            enabled: |_| true,
            run: fill,
        },
        CommandSpec {
            id: "shell",
            label: "Shell",
            menu: "Tools/Shell",
            shortcut: Some("H"),
            help: "Hollow the body, leaving the selected faces open",
            params: r#"{"thickness": mm, "body": id?, "faces": [n]?, "corners": "sharp"|"round"?}  (default: the selected faces; walls grow inwards; corners default sharp)"#,
            modifies: true,
            enabled: has_bodies,
            run: |s, p| exact_only(s, p, "Shell", shell),
        },
        CommandSpec {
            id: "revolve",
            label: "Revolve",
            menu: "Tools/Revolve",
            shortcut: Some("V"),
            help: "Spin a sketch region or a flat face around an axis; give it a height for a helix",
            params: r#"{"sketch": id, "region": n | "body": id, "face": n, "axis": "u"|"v" | {"line": entity} | {"body": id, "edge": n} | {"body": id, "face": n} | {"origin": [x,y,z], "dir": [x,y,z]}, "angle": degrees (360; with a height, 360 per turn, up to 200 turns), "height": mm (0; rises along the axis as it turns: a coil, spring or thread), "result": "auto"|"new"|"union"|"subtract"|"intersect"}"#,
            modifies: true,
            enabled: |_| true,
            run: revolve,
        },
        CommandSpec {
            id: "align",
            label: "Align",
            menu: "Transform/Align",
            shortcut: None,
            help: "Turn and move bodies so one of their faces meets another face or plane, center to center or at the points given",
            params: r#"{"from": {"body": id, "face": n, "at": [x,y,z]?} | {"body": id, "edge": n, "at": [x,y,z]?} | {"point": [x,y,z]}, "to": {"body": id, "face": n, "at": [x,y,z]?} | {"plane": id, "at": [x,y,z]?} | {"world": "xy"|"xz"|"yz", "at": [x,y,z]?} | {"body": id, "edge": n, "at": [x,y,z]?} (straight or round) | {"axis": "x"|"y"|"z"} | {"point": [x,y,z]} (a face, plane, world or straight-edge ref may carry "at": [x,y,z], the point of it that meets, default its middle; a round edge always meets at its center), "items": [ids]? (default: the "from" body), "flip": bool?, "slide": [x,y,z]? (mm, after lining up), "turn": degrees? (about the target face's normal or edge, through the target's point that meets: its "at" when given, else its middle)}"#,
            modifies: true,
            enabled: has_bodies,
            run: align,
        },
        CommandSpec {
            id: "loft",
            label: "Loft",
            menu: "Tools/Loft",
            shortcut: None,
            help: "Blend a solid through the selected profiles, in order",
            params: r#"{"profiles": [{"sketch": id, "region": n} | {"body": id, "face": n}, …], "ruled": false (straight walls between profiles), "guides": [{"sketch": id, "entities": [n]} | {"body": id, "edges": [n]}]? (curves the walls follow, touching every profile), "periodic": false (the last profile runs on into the first), "start_continuity"|"end_continuity": "none"|"g1"|"g2", "start_magnitude"|"end_magnitude": 1 (how strongly the walls leave the end square to a sketch, or on from a face's neighbours), "result": "new"|"union"|"subtract"|"intersect"}  (default: the selected regions and faces, in selection order)"#,
            modifies: true,
            enabled: |_| true,
            run: loft,
        },
        CommandSpec {
            id: "sweep",
            label: "Sweep",
            menu: "Tools/Sweep",
            shortcut: Some("W"),
            help: "Sweep the selected profile along the selected sketch curves or edges",
            params: r#"{"profile": {"sketch": id, "region": n} | {"body": id, "face": n}, "path": {"sketch": id, "entities": [n]?} | {"body": id, "edges": [n]} | a list of those, "position": "auto"|"intersection"|"point"|"endpoint" (which point of the path the profile belongs to: where the path crosses its plane, the nearest point or the nearest end), "result": "new"|"union"|"subtract"|"intersect", "twist": degrees (0), "scale": factor at the end (1), "orientation": "normal"|"parallel", "corners": "mitre"|"round"}  (default: the selected region or face, along the selected sketch curves and edges)"#,
            modifies: true,
            enabled: |_| true,
            run: sweep,
        },
        CommandSpec {
            id: "rotate",
            label: "Rotate Around Axis",
            menu: "Transform/Rotate Around Axis",
            shortcut: None,
            help: "Turn the selected bodies, faces and edges around an axis",
            params: r#"{"origin": [x,y,z], "axis": [x,y,z] | "about": {"body": id, "edge": n} | {"body": id, "face": n}, "angle": degrees, "items": [ids]?, "faces": [{"body": id, "faces": [n]}]?, "edges": [{"body": id, "edge": n}]? (turned with the bodies as one step; an edge can't be copied), "copy": false, "linked": true? (false with copy: an Unlinked Copy step that keeps the copies' geometry)}"#,
            modifies: true,
            enabled: has_bodies_or_curves,
            run: rotate,
        },
        CommandSpec {
            id: "mirror",
            label: "Mirror",
            menu: "Transform/Mirror",
            shortcut: None,
            help: "Mirror the selected bodies, or the faces given in \"faces\", across a plane (as copies by default)",
            params: r#"{"origin": [x,y,z], "normal": [x,y,z] | "plane": {"body": id, "face": n} | {"plane": id} | {"world": "xy"|"xz"|"yz"}, "items": [ids]?, "faces": [{"body": id, "faces": [n]}]? (a whole hole, pocket or boss, mirrored within its body), "copy": true}"#,
            modifies: true,
            enabled: has_bodies_or_curves,
            run: mirror,
        },
        CommandSpec {
            id: "pattern",
            label: "Pattern - Linear",
            menu: "Transform/Pattern/Linear",
            shortcut: None,
            help: "Repeat the selected bodies or faces along X, Y and Z as a grid, or along one direction",
            params: r#"{"directions": [{"distance": mm | "expression", "count": n | "expression" (along it, including the original; 1 or a distance of 0 = none that way), "distance_type": "spacing"|"total"? (distance is the gap between neighbours, or the span from the first to the last)} for X, Y and Z] (the counts multiply to 2-500), "pivot": [x,y,z]? (where the arrows stand; the copies don't depend on it), or one direction instead of directions: "direction": [x,y,z], "spacing": mm, "count": n | "expression" (total, including the original), "items": [ids]?, "result": "new"|"union"|"subtract"|"intersect" ("merge": true = union), "from": [ids]? (the bodies a union, intersect or subtract works on; default: the ones each copy lands on), "distance_type": "spacing"|"total"? (with one direction: shown as; spacing stays the gap between neighbours), "body": id?, "faces": [n]? (faces of one body; not with items or result)}"#,
            modifies: true,
            enabled: has_bodies_or_curves,
            run: pattern,
        },
        CommandSpec {
            id: "pattern_circular",
            label: "Pattern - Circular",
            menu: "Transform/Pattern/Circular",
            shortcut: None,
            help: "Repeat the selected bodies or faces around an axis",
            params: r#"{"origin": [x,y,z], "axis": [x,y,z] | "about": {"body": id, "edge": n} | {"body": id, "face": n}, "count": n | "expression" (total), "angle": degrees (360 = full circle), "orientation": "rotated"|"uniform", "items": [ids]?, "result": "new"|"union"|"subtract"|"intersect" ("merge": true = union), "from": [ids]? (the bodies a union, intersect or subtract works on; default: the ones each copy lands on), "body": id?, "faces": [n]? (faces of one body; not with items or result), "spacing": bool? (shown as Spacing; angle stays the total)}"#,
            modifies: true,
            enabled: has_bodies_or_curves,
            run: pattern_circular,
        },
        CommandSpec {
            id: "scale",
            label: "Scale",
            menu: "Transform/Scale",
            shortcut: None,
            help: "Resize the selected bodies (or sketch curves, one picked flat face or one picked rim edge) around a point",
            params: r#"{"factor": f | "factors": [x,y,z], "center": [x,y,z]? (default: the middle of the selection), "items": [ids]?, "copy": false, "body"+"face"? (one flat face: it scales in place and the faces beside it follow, a cylinder's top grown makes a funnel), "body"+"edge"? (one closed edge: it scales, its flat face with it, the face beside it follows)}  (with no bodies picked: the selected sketch curves, in their plane; one picked face or edge: that face or edge)"#,
            modifies: true,
            enabled: has_bodies_or_curves,
            run: scale,
        },
        CommandSpec {
            id: "offset_face",
            label: "Offset Face",
            menu: "Tools/Offset Face",
            shortcut: None,
            help: "Move the selected faces along their normals; neighbours stretch to follow",
            params: r#"{"distance": mm, "distance_type": "offset"|"radius"? ("radius": round faces get that radius), "body": id?, "faces": [n]?}  (default: the selected faces; negative moves inwards)"#,
            modifies: true,
            enabled: has_bodies,
            run: |s, p| exact_only(s, p, "Offset Face", offset_face),
        },
        CommandSpec {
            id: "move_edge",
            label: "Move Edge",
            menu: "",
            shortcut: None,
            help: "Move or turn one edge, straight or a rim (Move/Rotate with an edge picked); the faces round it follow",
            params: r#"{"by": [dx,dy,dz]} | {"origin": [x,y,z], "axis": [x,y,z], "angle": degrees}, "body": id?, "edge": n?  (default: the selected edge)"#,
            modifies: true,
            enabled: has_bodies,
            run: |s, p| exact_only(s, p, "Move Edge", move_edge),
        },
        CommandSpec {
            id: "move_faces",
            label: "Move Faces",
            menu: "",
            shortcut: None,
            help: "Move or turn the selected faces of a body (Move/Rotate with faces picked); the rest of the body follows",
            params: r#"{"by": [dx,dy,dz]? | "origin": [x,y,z], "axis": [x,y,z], "angle": degrees, "body": id?, "faces": [n]?, "copy": bool?}  (default: the selected faces)"#,
            modifies: true,
            enabled: has_bodies,
            run: |s, p| exact_only(s, p, "Move Faces", move_faces),
        },
        CommandSpec {
            id: "wrap_emboss",
            label: "Wrap & Emboss",
            menu: "Tools/Wrap & Emboss",
            shortcut: None,
            help: "Lay sketch profiles onto a cylindrical or conical face, keeping their size, and raise or engrave them",
            params: r#"{"depth": mm (negative engraves), "sketch": id?, "region": n? | "regions": [n]?, "body": id?, "face": n? (default: the round face nearest the profiles), "rotation": degrees?, "center": [x,y,z]? (the point on the face the profiles' centre goes to)}  (default: the selected regions and face)"#,
            modifies: true,
            enabled: has_bodies,
            run: |s, p| exact_only(s, p, "Wrap/Emboss", wrap_emboss),
        },
        CommandSpec {
            id: "thread",
            label: "Thread",
            menu: "Tools/Thread",
            shortcut: None,
            help: "Cut a screw thread into a hole or onto a cylinder (ISO metric, ANSI inch, ACME), with an optional 3D print clearance",
            params: r#"{"body": id?, "faces": [n]? (default: the selected cylindrical faces), "standard": "iso"|"ansi"|"acme"?, "size": "M10"|"1/2\""? (default: the size nearest the face), "pitch": mm? | "tpi": n? (default: the coarsest), "hand": "right"|"left"?, "extent": "full"|"custom"?, "length": mm? (custom), "flip": bool? (start at the other end), "clearance": mm? (print clearance all round: a bolt shrinks, a nut grows)}"#,
            modifies: true,
            enabled: has_bodies,
            run: |s, p| exact_only(s, p, "Thread", thread),
        },
        CommandSpec {
            id: "replace_face",
            label: "Replace Face",
            menu: "Tools/Replace Face",
            shortcut: None,
            help: "Move faces onto another face or plane; the body grows or shrinks to meet it",
            params: r#"{"to": {"body": id, "face": n} | {"plane": id}, "body": id?, "faces": [n]?, "flip": bool?}  (default: the selected faces)"#,
            modifies: true,
            enabled: has_bodies,
            run: |s, p| exact_only(s, p, "Replace Face", replace_face),
        },
        CommandSpec {
            id: "project_edge",
            label: "Project as Edge",
            menu: "Tools/Project as Edge",
            shortcut: None,
            help: "Project edges, faces or sketch regions onto a face; their outlines become edges on it",
            params: r#"{"to": {"body": id, "face": n}, "items": [{"body": id, "edge": n} | {"body": id, "face": n} | {"sketch": id, "region": n}]?}  (default: the selection)"#,
            modifies: true,
            enabled: has_bodies,
            run: |s, p| exact_only(s, p, "Project as Edge", project_edge),
        },
        CommandSpec {
            id: "split_body",
            label: "Split Body",
            menu: "Tools/Split Body",
            shortcut: None,
            help: "Cut the selected bodies with planes, flat faces or sketch lines",
            params: r#"{"with": [{"origin","normal"} | {"plane"} | {"body","face"} | {"sketch","entity"}] | "origin": [x,y,z], "normal": [x,y,z], "items": [ids]?, "keep": bool?}"#,
            modifies: true,
            enabled: has_bodies,
            run: split_body,
        },
        CommandSpec {
            id: "translate",
            label: "Translate",
            menu: "Transform/Translate",
            shortcut: Some("N"),
            help: "Move the selected bodies by a distance",
            params: r#"{"by": [dx,dy,dz], "items": [ids]?, "copy": false, "copies": n? (with copy: that many, each a step further; may be an expression), "linked": true? (false with copy: an Unlinked Copy step that keeps the copies' geometry)}"#,
            modifies: true,
            enabled: has_bodies_or_curves,
            run: translate,
        },
    ]
}

/// Replaces a body's shape and re-meshes it for display.
pub fn set_body_shape(s: &mut Session, id: ItemId, shape: Shape) -> Result<()> {
    // A change that leaves nothing of an exact body (a cut through all of it) is refused: an empty body has no
    // box, and every later feature that measures the bodies would fail on it (#50).
    if let Some(b) = s.doc.body(id).filter(|b| !b.is_mesh())
        && s.kernel.bounds(&shape).is_err()
    {
        return Err(EngineError::NotAvailable(format!("nothing of {} would be left", b.name)));
    }
    let mesh = Arc::new(s.kernel.tessellate(&shape, shapecraft_doc::project::deflection())?);
    let body = s.doc.body_mut(id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
    body.shape = shape;
    body.mesh = mesh;
    Ok(())
}

/// A new mesh body (an STL, OBJ or .shapr mesh body's triangles): no exact faces, an empty shape.
pub fn add_mesh_body(s: &mut Session, facets: shapecraft_doc::Facets, name: String) -> Result<ItemId> {
    let shape = s.kernel.empty()?;
    let mesh = Arc::new(facets.render_mesh());
    let id = s.doc.alloc_id();
    s.doc.bodies.push(Body {
        id,
        name,
        shape,
        mesh,
        visible: true,
        appearance: None,
        face_colors: Vec::new(),
        facets: Some(Arc::new(facets)),
    });
    Ok(id)
}

/// Replaces a mesh body's triangles (after a move, a mirror, a boolean).
pub fn set_body_facets(s: &mut Session, id: ItemId, facets: shapecraft_doc::Facets) -> Result<()> {
    let mesh = Arc::new(facets.render_mesh());
    let body = s.doc.body_mut(id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
    body.mesh = mesh;
    body.facets = Some(Arc::new(facets));
    Ok(())
}

/// Moves a body by an affine transform: a mesh body's triangles directly, an exact body through `exact`.
pub fn transform_body(s: &mut Session, id: ItemId, m: &glam::DMat4, exact: impl FnOnce(&Session, &Shape) -> Result<Shape>) -> Result<()> {
    let body = s.doc.body(id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
    if let Some(f) = body.facets.clone() {
        return set_body_facets(s, id, f.transformed(m));
    }
    let shape = exact(s, &body.shape.clone())?;
    set_body_shape(s, id, shape)
}

/// What a move, turn, scale or mirror makes of a body: a new exact shape, or its triangles moved.
pub enum Moved {
    Exact(Shape),
    Mesh(shapecraft_doc::Facets),
}

impl Moved {
    /// Body `id` moved by `m`: a mesh body's triangles directly, an exact body's shape through `exact`.
    pub fn of(s: &Session, id: ItemId, m: &glam::DMat4, exact: impl FnOnce(&Shape) -> Result<Shape>) -> Result<Self> {
        let body = s.doc.body(id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
        Ok(match &body.facets {
            Some(f) => Moved::Mesh(f.transformed(m)),
            None => Moved::Exact(exact(&body.shape)?),
        })
    }
}

/// Puts a moved body back in place of `id`.
pub fn put_moved(s: &mut Session, id: ItemId, moved: Moved) -> Result<()> {
    match moved {
        Moved::Exact(shape) => set_body_shape(s, id, shape),
        Moved::Mesh(f) => set_body_facets(s, id, f),
    }
}

/// A new body from a moved one (pattern and mirror copies): the next body name, default looks.
pub fn add_moved(s: &mut Session, moved: Moved) -> Result<ItemId> {
    match moved {
        Moved::Exact(shape) => add_body(s, shape),
        Moved::Mesh(f) => {
            let name = s.doc.next_body_name();
            add_mesh_body(s, f, name)
        }
    }
}

/// A copy of `of`, moved: named "<of> (1)" with its looks.
pub fn add_moved_copy(s: &mut Session, of: ItemId, moved: Moved) -> Result<ItemId> {
    match moved {
        Moved::Exact(shape) => add_copy(s, of, shape),
        Moved::Mesh(f) => {
            let (name, appearance) = match s.doc.body(of) {
                Some(b) => (s.doc.copy_name(&b.name), b.appearance.clone()),
                None => (s.doc.next_body_name(), None),
            };
            let id = add_mesh_body(s, f, name)?;
            if let Some(b) = s.doc.body_mut(id) {
                b.appearance = appearance;
            }
            Ok(id)
        }
    }
}

/// Copies of every item in a folder go into a copy of that folder ("Folder 01 (1)", listed above the original and
/// in the same folder as it), nested as the originals are, as the reference does (#202). `pairs` is (original, copy)
/// for one round of copies; copies of items from folders not copied whole stay where they were put.
pub fn copy_folders(s: &mut Session, pairs: &[(ItemId, ItemId)]) {
    let copied: std::collections::HashMap<ItemId, ItemId> = pairs.iter().copied().collect();
    let full = |doc: &shapecraft_doc::Document, f: ItemId| {
        let deep = doc.folder_items_deep(f);
        !deep.is_empty() && deep.iter().all(|i| copied.contains_key(i))
    };
    // The top-most folders copied whole.
    let tops: Vec<ItemId> = s
        .doc
        .folders
        .iter()
        .map(|f| f.id)
        .filter(|&f| {
            if !full(&s.doc, f) {
                return false;
            }
            let mut up = s.doc.folder_of(f);
            for _ in 0..10_000 {
                match up {
                    Some(u) if full(&s.doc, u) => return false,
                    Some(u) => up = s.doc.folder_of(u),
                    None => break,
                }
            }
            true
        })
        .collect();
    for top in tops {
        let parent = s.doc.folder_of(top);
        let new = clone_folder(s, top, &copied, &full, 0);
        if let Some(p) = parent.and_then(|p| s.doc.folder_mut(p))
            && let Some(i) = p.items.iter().position(|i| *i == top)
        {
            p.items.insert(i, new);
        }
        // Listed just above the original.
        let key = s.doc.item_key(top);
        s.doc.set_item_key(new, key - 0.5);
    }
}

fn clone_folder(
    s: &mut Session,
    folder: ItemId,
    copied: &std::collections::HashMap<ItemId, ItemId>,
    full: &impl Fn(&shapecraft_doc::Document, ItemId) -> bool,
    depth: usize,
) -> ItemId {
    let id = s.doc.alloc_id();
    let Some(src) = s.doc.folder(folder).cloned() else { return id };
    // Each item's copy, in the originals' order.
    let mut made = Vec::new();
    for i in &src.items {
        if s.doc.folder(*i).is_some() {
            if depth < 64 && full(&s.doc, *i) {
                made.push((*i, clone_folder(s, *i, copied, full, depth + 1)));
            }
        } else if let Some(&c) = copied.get(i) {
            for f in &mut s.doc.folders {
                f.items.retain(|x| *x != c);
            }
            made.push((*i, c));
        }
    }
    // Listed in the same order as the originals.
    let key = s.doc.item_keys();
    for (i, c) in &made {
        s.doc.set_item_key(*c, key(*i));
    }
    let items = made.into_iter().map(|(_, c)| c).collect();
    let name = folder_copy_name(&s.doc, &src.name);
    s.doc.folders.push(shapecraft_doc::Folder { id, name, items, visible: src.visible });
    id
}

/// "Folder 01" → "Folder 01 (1)", the first number not taken by another folder.
fn folder_copy_name(doc: &shapecraft_doc::Document, of: &str) -> String {
    let base = match of.rsplit_once(" (") {
        Some((b, n)) if n.strip_suffix(')').is_some_and(|d| d.parse::<u32>().is_ok()) => b,
        _ => of,
    };
    (1..10_000)
        .map(|i| format!("{base} ({i})"))
        .find(|n| !doc.folders.iter().any(|f| f.name == *n))
        .unwrap_or_else(|| format!("{base} (1)"))
}

/// A body as a shape the kernel can cut: an exact body's own, a mesh body's triangles sewn for the one operation.
/// `closed` asks for a solid (booleans take only closed meshes).
pub fn working_shape(s: &Session, id: ItemId, closed: bool) -> Result<Shape> {
    let body = s.doc.body(id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
    match &body.facets {
        None => Ok(body.shape.clone()),
        Some(f) => {
            if closed && !f.is_closed() {
                return Err(EngineError::NotAvailable("booleans need a closed mesh body (this one is open)".into()));
            }
            Ok(s.kernel.shape_from_mesh(&f.points, &f.flat_indices())?)
        }
    }
}

/// A shape's surface as mesh-body triangles (what a boolean or split on a mesh body gives back).
pub fn facets_of(s: &Session, shape: &Shape) -> Result<shapecraft_doc::Facets> {
    let m = s.kernel.tessellate(shape, shapecraft_doc::project::deflection())?;
    let pts: Vec<glam::DVec3> = m.positions.iter().map(|p| glam::DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)).collect();
    let tris: Vec<[u32; 3]> = m.indices.as_chunks::<3>().0.to_vec();
    let (pts, idx) = crate::formats::weld(&pts, &tris);
    shapecraft_doc::Facets::new(pts, &idx).ok_or_else(|| EngineError::NotAvailable("the result has no surface left".into()))
}

/// Puts a result in place of `id`: as a mesh body when `mesh`, else as the exact shape.
pub fn put_result(s: &mut Session, id: ItemId, shape: Shape, mesh: bool) -> Result<()> {
    if mesh {
        let f = facets_of(s, &shape)?;
        let shape = s.kernel.empty()?;
        let body = s.doc.body_mut(id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
        body.shape = shape;
        return set_body_facets(s, id, f);
    }
    if let Some(b) = s.doc.body_mut(id) {
        b.facets = None;
    }
    set_body_shape(s, id, shape)
}

/// A new body from a result, a mesh body when `mesh`.
pub fn add_result(s: &mut Session, shape: Shape, mesh: bool) -> Result<ItemId> {
    if mesh {
        let f = facets_of(s, &shape)?;
        let name = s.doc.next_body_name();
        return add_mesh_body(s, f, name);
    }
    add_body(s, shape)
}

/// Runs a tool that works on exact faces and edges, refusing it when a mesh body is involved (named in the
/// params or selected): these tools aren't offered for mesh bodies.
fn exact_only(s: &mut Session, p: &Params, tool: &str, run: fn(&mut Session, &Params) -> Result<Value>) -> Result<Value> {
    let mut ids: Vec<ItemId> = s.selection.iter().filter_map(Pick::body).collect();
    for key in ["body", "target"] {
        if let Ok(id) = p.id(key) {
            ids.push(id);
        }
    }
    for key in ["items", "bodies", "tools"] {
        if let Ok(list) = p.ids(key) {
            ids.extend(list);
        }
    }
    no_meshes(s, &ids, tool)?;
    run(s, p)
}

/// The matrices of the kernel's moves, for mesh bodies.
pub fn translation(by: glam::DVec3) -> glam::DMat4 {
    glam::DMat4::from_translation(by)
}

pub fn rotation(axis: shapecraft_kernel::Axis, radians: f64) -> glam::DMat4 {
    let q = glam::DQuat::from_axis_angle(axis.dir.normalize_or(glam::DVec3::Z), radians);
    glam::DMat4::from_translation(axis.origin) * glam::DMat4::from_quat(q) * glam::DMat4::from_translation(-axis.origin)
}

pub fn scaling(center: glam::DVec3, factors: glam::DVec3) -> glam::DMat4 {
    glam::DMat4::from_translation(center) * glam::DMat4::from_scale(factors) * glam::DMat4::from_translation(-center)
}

pub fn reflection(origin: glam::DVec3, normal: glam::DVec3) -> glam::DMat4 {
    let n = normal.normalize_or(glam::DVec3::Z);
    let r = glam::DMat3::IDENTITY - 2.0 * glam::DMat3::from_cols(n * n.x, n * n.y, n * n.z);
    glam::DMat4::from_translation(origin) * glam::DMat4::from_mat3(r) * glam::DMat4::from_translation(-origin)
}

/// A body's bounding box, mesh or exact.
pub fn body_bounds(s: &Session, id: ItemId) -> Result<(glam::DVec3, glam::DVec3)> {
    let body = s.doc.body(id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
    match &body.facets {
        Some(f) => f.bounds().ok_or_else(|| EngineError::BadParams("the mesh body is empty".into())),
        None => {
            let b = s.kernel.bounds(&body.shape)?;
            Ok((b.min, b.max))
        }
    }
}

/// A body's box as the kernel gives it, from the triangles for a mesh body (its shape is empty).
pub fn body_box(s: &Session, b: &Body) -> Result<shapecraft_kernel::Aabb> {
    match &b.facets {
        Some(f) => {
            let (min, max) = f.bounds().ok_or_else(|| EngineError::BadParams("the mesh body is empty".into()))?;
            Ok(shapecraft_kernel::Aabb { min, max })
        }
        None => Ok(s.kernel.bounds(&b.shape)?),
    }
}

/// Refuses a tool that needs exact faces when a mesh body is among `ids`: no such tool is offered for one.
pub fn no_meshes(s: &Session, ids: &[ItemId], tool: &str) -> Result<()> {
    if ids.iter().any(|id| s.doc.body(*id).is_some_and(|b| b.is_mesh())) {
        return Err(EngineError::NotAvailable(format!("{tool} isn't available on mesh bodies")));
    }
    Ok(())
}

/// A new body copied from `of`: named "<of> (1)" and with its looks.
fn add_copy(s: &mut Session, of: ItemId, shape: Shape) -> Result<ItemId> {
    let id = add_body(s, shape)?;
    let (name, appearance, colors) = match s.doc.body(of) {
        Some(b) => (s.doc.copy_name(&b.name), b.appearance.clone(), b.face_colors.clone()),
        None => return Ok(id),
    };
    if let Some(b) = s.doc.bodies.iter_mut().find(|b| b.id == id) {
        b.name = name;
        b.appearance = appearance;
        b.face_colors = colors;
    }
    Ok(id)
}

fn add_body(s: &mut Session, shape: Shape) -> Result<ItemId> {
    let mesh = Arc::new(s.kernel.tessellate(&shape, shapecraft_doc::project::deflection())?);
    let id = s.doc.alloc_id();
    let name = s.doc.next_body_name();
    s.doc.bodies.push(Body { id, name, shape, mesh, visible: true, appearance: None, face_colors: Vec::new(), facets: None });
    Ok(id)
}

fn selected_bodies(s: &Session) -> Vec<ItemId> {
    let mut out = Vec::new();
    for b in s.selection.iter().filter_map(Pick::body) {
        if !out.contains(&b) {
            out.push(b);
        }
    }
    out
}

/// Bodies from params or the selection, failing with `missing` when there are none.
fn target_bodies(s: &Session, p: &Params, missing: &str) -> Result<Vec<ItemId>> {
    let ids = if p.has("items") { p.ids("items")? } else { selected_bodies(s) };
    if ids.is_empty() {
        return Err(EngineError::NotAvailable(missing.into()));
    }
    Ok(ids)
}

/// A flat face's center and outward normal, or a construction plane's.
fn face_frame(s: &Session, v: &Value) -> Result<(DVec3, DVec3)> {
    let p = Params::new(v);
    // A world plane: through the origin, facing along its normal.
    if let Some(w) = p.opt_str("world") {
        return match w {
            "xy" => Ok((DVec3::ZERO, DVec3::Z)),
            "xz" => Ok((DVec3::ZERO, DVec3::Y)),
            "yz" => Ok((DVec3::ZERO, DVec3::X)),
            other => Err(EngineError::BadParams(format!("world is \"xy\", \"xz\" or \"yz\", not {other:?}"))),
        };
    }
    if p.has("plane") {
        let id = p.id("plane")?;
        let pl = s.doc.plane(id).ok_or_else(|| EngineError::BadParams(format!("no plane {}", id.0)))?;
        return Ok((pl.plane.origin, pl.plane.normal()));
    }
    let body = p.id("body")?;
    let b = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?;
    let fp = s.kernel.face_plane(&b.shape, p.f64("face")? as u32)?.ok_or_else(|| EngineError::NotAvailable("pick a flat face".into()))?;
    Ok((fp.origin, fp.normal))
}
