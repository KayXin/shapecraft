//! Mesh exports: OBJ (+ MTL), 3MF and binary glTF. Model units are millimetres.

use std::fmt::Write as _;

use glam::DVec3;
use serde_json::{Map, Value, json};
use std::sync::Arc;

use shapecraft_kernel::Mesh;

/// One body as it goes into a mesh file.
pub struct ExportBody<'a> {
    pub name: &'a str,
    pub mesh: Arc<Mesh>,
    /// sRGB 0..1.
    pub color: [f32; 3],
    pub metal: f32,
    pub gloss: f32,
    /// How solid it is (1), how much light passes and bends (glass), how much it glows.
    pub opacity: f32,
    pub transmission: f32,
    pub ior: f32,
    pub emission: f32,
    /// Each vertex's color (sRGB), when some faces are painted; else empty.
    pub paint: Vec<[f32; 3]>,
    /// The print object it's a part of (an index into [`PrintGroups::objects`]), when laid out for printing.
    pub group: Option<usize>,
    /// The filament type it prints in ("PETG"), when it was chosen; PLA otherwise. Bodies of one colour and one
    /// material share a filament slot.
    pub material: Option<String>,
}

/// Bodies laid out for printing: the objects they make up (name, plate) and the plates' names.
#[derive(Clone, Debug, Default)]
pub struct PrintGroups {
    pub objects: Vec<(String, usize)>,
    pub plates: Vec<String>,
    /// Going to Bambu Studio for one of its printers: written as a Bambu Studio project, so it opens on that
    /// printer with its plates, filaments and prime towers (a plain 3MF opens there as geometry only).
    pub bambu: Option<BambuProject>,
}

/// The Bambu Studio side of a print layout: which system presets it opens on, and each plate's prime tower spot.
#[derive(Clone, Debug, Default)]
pub struct BambuProject {
    pub machine: String,
    pub model: String,
    pub process: String,
    pub filament: String,
    pub extruders: Vec<String>,
    pub variants: Vec<String>,
    /// Per plate, the prime tower's corner on that plate (mm from the plate's own origin).
    pub towers: Vec<[f64; 2]>,
    /// A prime tower at all: off when some plate has no room left for one (Bambu Studio can't turn it off for one
    /// plate, and its printers flush colour changes into their purge chute without it).
    pub prime_tower: bool,
    /// The build volume (mm), written as the printable area when the printer's own settings aren't at hand.
    pub bed: [f64; 3],
    /// For two nozzles: where each reaches and how high (Bambu's outline text, mm), for the same case.
    pub reach: Vec<(String, String)>,
    /// Every setting of the printer and process presets, flattened from the Bambu Studio installed here; `None`
    /// when it isn't installed (then only the preset names go in, and Bambu Studio fills in the rest).
    pub machine_settings: Option<Map<String, Value>>,
    pub process_settings: Option<Map<String, Value>>,
    /// The filament preset for each material used ("PETG" → Generic PETG for this printer).
    pub filaments: Vec<(String, BambuFilament)>,
}

/// A filament preset of Bambu Studio: its name, Bambu's id, and (from an installed Bambu Studio) its settings.
#[derive(Clone, Debug, Default)]
pub struct BambuFilament {
    pub name: String,
    pub id: String,
    pub settings: Option<Map<String, Value>>,
}

/// The Bambu Studio version the project says it's from: the 2.0 format (per-nozzle filament variants), old enough
/// that any 2.x opens it without asking about a newer file.
const BAMBU_VERSION: &str = "02.00.00.00";

/// One filament a print uses: its material ("PLA", "PETG" …) and colour ("#RRGGBB").
#[derive(Clone, Debug, PartialEq, Eq)]
struct Slot {
    material: String,
    colour: String,
}

fn material_of(b: &ExportBody) -> String {
    b.material.as_deref().map(crate::print::bambu::filament_type).unwrap_or_else(|| "PLA".into())
}

/// The filaments a print uses: each distinct material and colour, the bodies' in the order they come, then painted
/// ones (a painted face is the body's material in its own colour).
fn filament_colours(bodies: &[ExportBody]) -> Vec<Slot> {
    let mut out: Vec<Slot> = Vec::new();
    let mut add = |material: String, colour: String| {
        let s = Slot { material, colour };
        if !out.contains(&s) {
            out.push(s);
        }
    };
    for b in bodies {
        add(material_of(b), hex(b.color));
    }
    for b in bodies.iter().filter(|b| b.paint.len() == b.mesh.positions.len()) {
        for c in &b.paint {
            add(material_of(b), hex(*c));
        }
    }
    out
}

/// The slot (1-based) a body's own colour prints from.
fn slot_of(slots: &[Slot], b: &ExportBody, colour: &str) -> Option<usize> {
    let m = material_of(b);
    slots.iter().position(|s| s.material == m && s.colour == colour).map(|k| k + 1)
}

/// A whole triangle painted with filament `slot` (1-based), in the slicers' triangle-selector code: two split bits
/// and the state, four bits more past state 2, written as hex from the last nibble ("4", "8", "0C", "1C" …).
fn paint_code(slot: usize) -> Option<String> {
    match slot {
        0 => None,
        1 | 2 => Some(format!("{:X}", slot << 2)),
        s if s - 3 < 15 => Some(format!("{:X}C", s - 3)),
        _ => None,
    }
}

/// How much to purge going from one filament colour to another (mm³): Bambu Studio's colour rule (a hue and
/// saturation step and a brightness step, light after dark costing most), on the generous side, plus what's in the
/// nozzle, at most 900. Clean colours over saved filament; its Purging Volumes button can work it out again.
fn flush_volume(from: &str, to: &str) -> f64 {
    let rgb = |h: &str| -> [f64; 3] {
        let v = |i: usize| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).map_or(1.0, |b| b as f64 / 255.0);
        [v(1), v(3), v(5)]
    };
    let hsv = |c: [f64; 3]| {
        let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let d = mx - mn;
        let h = if d <= 0.0 {
            0.0
        } else if mx == c[0] {
            60.0 * ((c[1] - c[2]) / d).rem_euclid(6.0)
        } else if mx == c[1] {
            60.0 * ((c[2] - c[0]) / d + 2.0)
        } else {
            60.0 * ((c[0] - c[1]) / d + 4.0)
        };
        (h.to_radians(), if mx > 0.0 { d / mx } else { 0.0 }, mx)
    };
    let lum = |c: [f64; 3]| c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
    let (a, b) = (rgb(from), rgb(to));
    let ((ha, sa, va), (hb, sb, vb)) = (hsv(a), hsv(b));
    let mut hs = ((ha.cos() * sa * va - hb.cos() * sb * vb).powi(2) + (ha.sin() * sa * va - hb.sin() * sb * vb).powi(2)).sqrt().min(1.2);
    let (la, lb) = (lum(a), lum(b));
    let lumi = if lb >= la {
        (lb - la).powf(0.7) * 560.0
    } else {
        hs = hs.min(0.67 * vb + 0.33 * va);
        (la - lb) * 80.0
    };
    let h = 230.0 * hs;
    let v = (h * h + lumi * lumi + h * lumi).sqrt().max(60.0);
    (v * 1.3 + 107.0).min(900.0).round()
}

/// Bambu's id for its generic filament of a type, for when Bambu Studio isn't installed to say.
fn generic_id(material: &str) -> &'static str {
    match material {
        "PETG" => "GFG99",
        "ABS" => "GFB99",
        "ASA" => "GFB98",
        "TPU" => "GFU99",
        "PA" => "GFN99",
        "PC" => "GFC99",
        "PLA-CF" => "GFL98",
        _ => "GFL99",
    }
}

/// Filament settings Bambu Studio's slicer needs in a project even when they only say "as the printer has it"
/// (each per filament variant): without them, Bambu Studio 2.6 crashes slicing.
const FILAMENT_OVERRIDES: &[(&str, &str)] = &[
    ("filament_deretraction_speed", "nil"),
    ("filament_long_retractions_when_cut", "nil"),
    ("filament_retract_before_wipe", "nil"),
    ("filament_retract_restart_extra", "nil"),
    ("filament_retract_when_changing_layer", "nil"),
    ("filament_retraction_distances_when_cut", "nil"),
    ("filament_retraction_length", "nil"),
    ("filament_retraction_minimum_travel", "nil"),
    ("filament_retraction_speed", "nil"),
    ("filament_wipe", "nil"),
    ("filament_wipe_distance", "nil"),
    ("filament_z_hop", "nil"),
    ("filament_z_hop_types", "nil"),
];

/// `Metadata/project_settings.config` for Bambu Studio, as Bambu Studio writes it: every printer and process setting,
/// each slot's filament settings (per filament, and per nozzle variant where Bambu keeps them so), then ShapeCraft's
/// own on top: the slots' presets, colours and purge volumes, the prime tower. `different_settings_to_system` names
/// per preset (process, each filament, printer) what differs from it, `;`-joined, as Bambu Studio keeps it.
///
/// Without an installed Bambu Studio to read the presets from, only their names go in with the few settings its
/// slicer can't do without (the printable area, the filament overrides), and each preset names one setting as
/// changed, which makes Bambu Studio take every other one from that preset rather than its built-in defaults.
fn bambu_settings(bp: &BambuProject, slots: &[Slot]) -> String {
    let n = slots.len().max(1);
    let slots: Vec<Slot> = if slots.is_empty() { vec![Slot { material: "PLA".into(), colour: "#FFFFFF".into() }] } else { slots.to_vec() };
    let colours: Vec<String> = slots.iter().map(|s| s.colour.clone()).collect();
    let preset = |m: &str| -> BambuFilament {
        bp.filaments.iter().find(|(k, _)| k == m).map(|(_, f)| f.clone()).unwrap_or_else(|| {
            if m == "PLA" {
                BambuFilament { name: bp.filament.clone(), id: "GFA00".into(), settings: None }
            } else {
                // Bambu's generic one by its usual name ("Generic PETG @BBL A1M").
                let at = bp.filament.split_once(" @").map_or(String::new(), |(_, r)| format!(" @{r}"));
                BambuFilament { name: format!("Generic {m}{at}"), id: generic_id(m).into(), settings: None }
            }
        })
    };
    let presets: Vec<BambuFilament> = slots.iter().map(|s| preset(&s.material)).collect();
    let first: Vec<&str> = bp.variants.first().map_or(vec!["Direct Drive Standard"], |v| v.split(',').collect());
    let full = bp.machine_settings.is_some() && bp.process_settings.is_some() && presets.iter().all(|p| p.settings.is_some());
    let mut cfg = Map::new();
    if full {
        if let Some(m) = &bp.machine_settings {
            cfg.extend(m.clone());
        }
        if let Some(p) = &bp.process_settings {
            cfg.extend(p.clone());
        }
        // Each slot's filament settings one after the other (a list per slot: one value, one per nozzle variant, or
        // one per AMS kind). A setting only some slots' presets have is left to Bambu Studio's own default: an
        // empty value there ("nil") is only allowed for settings that mean "as the printer has it".
        let mut keys: Vec<String> = Vec::new();
        for p in &presets {
            for k in p.settings.iter().flat_map(|s| s.keys()) {
                if !keys.contains(k) {
                    keys.push(k.clone());
                }
            }
        }
        for k in keys {
            let mut list: Vec<Value> = Vec::new();
            let mut scalar = None;
            let mut everywhere = true;
            for p in &presets {
                match p.settings.as_ref().and_then(|s| s.get(&k)) {
                    Some(Value::Array(a)) => list.extend(a.iter().cloned()),
                    Some(v) => {
                        scalar.get_or_insert_with(|| v.clone());
                    }
                    None => everywhere = false,
                }
            }
            match scalar {
                Some(v) if list.is_empty() => {
                    cfg.insert(k, v);
                }
                _ if everywhere && !list.is_empty() => {
                    cfg.insert(k, Value::Array(list));
                }
                _ => {}
            }
        }
    } else {
        let [x, y, z] = bp.bed;
        let num = |v: f64| format!("{}", (v * 1000.0).round() / 1000.0);
        cfg.insert(
            "printable_area".into(),
            json!(["0x0", format!("{}x0", num(x)), format!("{}x{}", num(x), num(y)), format!("0x{}", num(y))]),
        );
        cfg.insert("printable_height".into(), json!(num(z)));
        if !bp.reach.is_empty() {
            cfg.insert("extruder_printable_area".into(), json!(bp.reach.iter().map(|r| r.0.clone()).collect::<Vec<_>>()));
            cfg.insert("extruder_printable_height".into(), json!(bp.reach.iter().map(|r| r.1.clone()).collect::<Vec<_>>()));
        }
        for (k, v) in FILAMENT_OVERRIDES {
            cfg.insert((*k).into(), json!(vec![*v; n * first.len()]));
        }
        let mut inherits = vec![String::new()];
        inherits.extend(presets.iter().map(|p| p.name.clone()));
        inherits.push(String::new());
        cfg.insert("inherits_group".into(), json!(inherits));
        cfg.insert("printer_model".into(), json!(bp.model));
        cfg.insert("printer_variant".into(), json!("0.4"));
        cfg.insert("nozzle_diameter".into(), json!(vec!["0.4"; bp.extruders.len().max(1)]));
        cfg.insert("extruder_type".into(), json!(bp.extruders));
        cfg.insert("extruder_variant_list".into(), json!(bp.variants));
    }
    let mut variant = Vec::new();
    let mut self_index = Vec::new();
    for (k, p) in presets.iter().enumerate() {
        let own: Vec<String> = p
            .settings
            .as_ref()
            .and_then(|s| s.get("filament_extruder_variant"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .filter(|v: &Vec<String>| !v.is_empty())
            .unwrap_or_else(|| first.iter().map(|v| v.to_string()).collect());
        for v in own {
            variant.push(v);
            self_index.push((k + 1).to_string());
        }
    }
    let towers: Vec<[f64; 2]> = if bp.towers.is_empty() { vec![[0.0, 0.0]] } else { bp.towers.clone() };
    let num = |v: f64| format!("{}", (v * 1000.0).round() / 1000.0);
    let nozzles = bp.extruders.len().max(1);
    let mut flush = Vec::with_capacity(n * n * nozzles);
    // Nothing to purge into the same slot; between two slots (even of one colour, in two materials) at least what
    // the colour rule asks.
    for _ in 0..nozzles {
        for (i, a) in colours.iter().enumerate() {
            for (j, b) in colours.iter().enumerate() {
                flush.push(if i == j { "0".to_string() } else { format!("{}", flush_volume(a, b)) });
            }
        }
    }
    let tower = if bp.prime_tower { "1" } else { "0" };
    // What differs from each preset: the process's prime tower when ShapeCraft turned it off; nothing else.
    let tower_changed = match &bp.process_settings {
        Some(p) if full => p.get("enable_prime_tower").and_then(Value::as_str) != Some(tower),
        _ => true,
    };
    let mut different = vec![if tower_changed { "enable_prime_tower".to_string() } else { String::new() }];
    if full {
        different.extend(std::iter::repeat_n(String::new(), n));
        different.push(String::new());
    } else {
        different.extend(std::iter::repeat_n("filament_type".to_string(), n));
        different.push("printer_model".into());
    }
    let ours = json!({
        "flush_volumes_matrix": flush,
        "flush_volumes_vector": vec!["140"; 2 * n],
        "flush_multiplier": vec!["1"; nozzles],
        "flush_multiplier_fast": vec!["1.2"; nozzles],
        "from": "project",
        "name": "project_settings",
        "version": BAMBU_VERSION,
        "printer_settings_id": bp.machine,
        "print_settings_id": bp.process,
        "filament_settings_id": presets.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
        "filament_ids": presets.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
        "filament_type": slots.iter().map(|s| s.material.clone()).collect::<Vec<_>>(),
        "filament_colour": colours,
        "filament_extruder_variant": variant,
        "filament_self_index": self_index,
        "filament_map": vec!["1"; n],
        "filament_map_mode": "Auto For Flush",
        "different_settings_to_system": different,
        "enable_prime_tower": tower,
        // The plate every Bambu Lab printer comes with (Bambu Studio's default for them, and what the Print view
        // shows); its default otherwise is the Cool Plate, which PETG, ABS, TPU and the rest won't slice on.
        "curr_bed_type": "Textured PEI Plate",
        "wipe_tower_x": towers.iter().map(|t| num(t[0])).collect::<Vec<_>>(),
        "wipe_tower_y": towers.iter().map(|t| num(t[1])).collect::<Vec<_>>(),
    });
    if let Value::Object(o) = ours {
        cfg.extend(o);
    }
    serde_json::to_string_pretty(&Value::Object(cfg)).unwrap_or_default()
}

fn clean(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect();
    if s.is_empty() { "Body".into() } else { s }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn hex(c: [f32; 3]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", b(c[0]), b(c[1]), b(c[2]))
}

fn to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Wavefront OBJ with normals, one object per body, and the MTL text it references by `mtl_name`.
pub fn write_obj(bodies: &[ExportBody], mtl_name: &str) -> (String, String) {
    let mut obj = format!("# ShapeCraft\nmtllib {mtl_name}\n");
    let mut mtl = String::from("# ShapeCraft\n");
    let (mut vbase, mut nbase) = (1usize, 1usize);
    for (i, b) in bodies.iter().enumerate() {
        let mat = format!("{}_{}", clean(b.name), i + 1);
        let [r, g, bl] = b.color;
        let _ = write!(
            mtl,
            "newmtl {mat}\nKd {r:.4} {g:.4} {bl:.4}\nKs {s:.3} {s:.3} {s:.3}\nNs {ns:.1}\nd 1\nillum 2\n\n",
            s = b.gloss * 0.5,
            ns = 10.0 + b.gloss * 240.0
        );
        let _ = writeln!(obj, "o {}\nusemtl {mat}", clean(b.name));
        let painted = b.paint.len() == b.mesh.positions.len() && !b.paint.is_empty();
        for (k, p) in b.mesh.positions.iter().enumerate() {
            // Painted vertices carry their color after the position, as most readers understand.
            let _ = if painted {
                let c = b.paint[k];
                writeln!(obj, "v {} {} {} {:.4} {:.4} {:.4}", p[0], p[1], p[2], c[0], c[1], c[2])
            } else {
                writeln!(obj, "v {} {} {}", p[0], p[1], p[2])
            };
        }
        let has_normals = b.mesh.normals.len() == b.mesh.positions.len();
        if has_normals {
            for n in &b.mesh.normals {
                let _ = writeln!(obj, "vn {} {} {}", n[0], n[1], n[2]);
            }
        }
        for t in b.mesh.indices.as_chunks::<3>().0 {
            let [a, bb, c] = t.map(|i| i as usize);
            if has_normals {
                let _ = writeln!(obj, "f {}//{} {}//{} {}//{}", a + vbase, a + nbase, bb + vbase, bb + nbase, c + vbase, c + nbase);
            } else {
                let _ = writeln!(obj, "f {} {} {}", a + vbase, bb + vbase, c + vbase);
            }
        }
        vbase += b.mesh.positions.len();
        if has_normals {
            nbase += b.mesh.normals.len();
        }
    }
    (obj, mtl)
}

/// A 3MF package: one welded mesh object per body, coloured from its appearance, in millimetres.
///
/// Colours go in a Materials-extension colour group (Bambu Studio and OrcaSlicer read those from other apps and put
/// each colour on its own filament), and `Metadata/model_settings.config` names that filament per object (OrcaSlicer
/// only keeps it from there). Faces painted their own colour carry it per triangle from the same group, which those
/// slicers offer to match to filaments when the file opens. The core `basematerials` list stays for readers without
/// the extension. No project settings are written: a partial one makes OrcaSlicer crash.
pub fn write_3mf(bodies: &[ExportBody]) -> Option<Vec<u8>> {
    write_3mf_print(bodies, None)
}

/// [`write_3mf`], laid out for printing when `print` is given: the bodies of one print object become the parts of
/// one object (a component object, as Bambu Studio and OrcaSlicer write their multi-part objects; each part keeps its
/// own colour, so its own filament), and the slicer settings name the objects, their parts and the plates.
pub fn write_3mf_print(bodies: &[ExportBody], print: Option<&PrintGroups>) -> Option<Vec<u8>> {
    let group = bodies.len() + 2;
    // The print objects that hold more than one body (one body prints as itself), with their object ids.
    let objects: Vec<(usize, Vec<usize>)> = match print {
        Some(pg) => (0..pg.objects.len())
            .map(|g| (g, (0..bodies.len()).filter(|i| bodies[*i].group == Some(g)).collect::<Vec<_>>()))
            .filter(|(_, parts)| !parts.is_empty())
            .collect(),
        None => Vec::new(),
    };
    let component_id = |k: usize| group + 1 + k;
    let bambu = print.and_then(|pg| pg.bambu.as_ref());
    let filaments = filament_colours(bodies);
    // Bambu Studio only reads plates, filaments and parts from a file it made, and paint from its own triangle code.
    let app = match bambu {
        Some(_) => format!("BambuStudio-{BAMBU_VERSION}</metadata>\n <metadata name=\"BambuStudio:3mfVersion\">1"),
        None => "ShapeCraft".to_string(),
    };
    let mut model = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\" xmlns:m=\"http://schemas.microsoft.com/3dmanufacturing/material/2015/02\">\n <metadata name=\"Application\">{app}</metadata>\n <resources>\n  <basematerials id=\"1\">\n",
    );
    for b in bodies {
        let _ = writeln!(model, "   <base name=\"{}\" displaycolor=\"{}\" />", xml_escape(b.name), hex(b.color));
    }
    model.push_str("  </basematerials>\n");
    // The group: each body's colour (index = body), then every painted colour not already in it.
    let mut colours: Vec<String> = bodies.iter().map(|b| hex(b.color)).collect();
    let painted: Vec<Vec<Option<usize>>> = bodies
        .iter()
        .map(|b| {
            let n = b.mesh.indices.len() / 3;
            if b.paint.len() != b.mesh.positions.len() || b.paint.is_empty() {
                return vec![None; n];
            }
            let own = hex(b.color);
            b.mesh
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| {
                    let c = hex(*b.paint.get(t[0] as usize)?);
                    if c == own {
                        return None;
                    }
                    Some(colours.iter().position(|x| *x == c).unwrap_or_else(|| {
                        colours.push(c);
                        colours.len() - 1
                    }))
                })
                .collect()
        })
        .collect();
    let _ = writeln!(model, "  <m:colorgroup id=\"{group}\">");
    for c in &colours {
        let _ = writeln!(model, "   <m:color color=\"{c}FF\" />");
    }
    model.push_str("  </m:colorgroup>\n");
    for (i, b) in bodies.iter().enumerate() {
        let pts: Vec<DVec3> = b.mesh.positions.iter().map(|p| DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))).collect();
        let tris: Vec<[u32; 3]> = b.mesh.indices.as_chunks::<3>().0.to_vec();
        let (pts, idx) = super::weld_each(&pts, &tris);
        let _ = write!(
            model,
            "  <object id=\"{}\" name=\"{}\" type=\"model\" pid=\"{group}\" pindex=\"{i}\">\n   <mesh>\n    <vertices>\n",
            i + 2,
            xml_escape(b.name)
        );
        for p in &pts {
            let _ = writeln!(model, "     <vertex x=\"{}\" y=\"{}\" z=\"{}\" />", p.x as f32, p.y as f32, p.z as f32);
        }
        model.push_str("    </vertices>\n    <triangles>\n");
        for (k, t) in idx.iter().enumerate() {
            let Some(t) = t else { continue };
            match painted.get(i).and_then(|v| v.get(k)).copied().flatten() {
                Some(c) if bambu.is_some() => {
                    let slot = colours.get(c).and_then(|h| slot_of(&filaments, b, h)).unwrap_or(0);
                    match paint_code(slot) {
                        Some(code) => {
                            let _ =
                                writeln!(model, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\" paint_color=\"{code}\" />", t[0], t[1], t[2]);
                        }
                        None => {
                            let _ = writeln!(model, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\" />", t[0], t[1], t[2]);
                        }
                    }
                }
                Some(c) => {
                    let _ = writeln!(model, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\" pid=\"{group}\" p1=\"{c}\" />", t[0], t[1], t[2]);
                }
                None => {
                    let _ = writeln!(model, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\" />", t[0], t[1], t[2]);
                }
            }
        }
        model.push_str("    </triangles>\n   </mesh>\n  </object>\n");
    }
    for (k, (_, parts)) in objects.iter().enumerate() {
        if parts.len() < 2 {
            continue;
        }
        let name = print.and_then(|pg| pg.objects.get(objects[k].0)).map_or("", |o| o.0.as_str());
        let _ = writeln!(model, "  <object id=\"{}\" name=\"{}\" type=\"model\">\n   <components>", component_id(k), xml_escape(name));
        for i in parts {
            let _ = writeln!(model, "    <component objectid=\"{}\" />", i + 2);
        }
        model.push_str("   </components>\n  </object>\n");
    }
    model.push_str(" </resources>\n <build>\n");
    let in_group = |i: usize| objects.iter().any(|(_, parts)| parts.len() > 1 && parts.contains(&i));
    for (k, (_, parts)) in objects.iter().enumerate() {
        if parts.len() > 1 {
            let _ = writeln!(model, "  <item objectid=\"{}\" />", component_id(k));
        }
    }
    for i in (0..bodies.len()).filter(|i| !in_group(*i)) {
        let _ = writeln!(model, "  <item objectid=\"{}\" />", i + 2);
    }
    model.push_str(" </build>\n</model>\n");
    let types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\" /><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\" /><Default Extension=\"config\" ContentType=\"text/xml\" /></Types>\n";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\" /></Relationships>\n";
    let mut files = vec![
        ("[Content_Types].xml", types.as_bytes().to_vec()),
        ("_rels/.rels", rels.as_bytes().to_vec()),
        ("3D/3dmodel.model", model.into_bytes()),
        ("Metadata/model_settings.config", filament_slots(bodies, &filaments, print, &objects, &|k| component_id(k)).into_bytes()),
    ];
    if let Some(bp) = bambu {
        files.push(("Metadata/project_settings.config", bambu_settings(bp, &filaments).into_bytes()));
    }
    super::zip::store(&files)
}

/// The slicer's settings per object: its name and filament (1-based, one per distinct body colour in the order they
/// first appear); a multi-part object's parts each with theirs; the plates with their names and objects.
fn filament_slots(
    bodies: &[ExportBody],
    filaments: &[Slot],
    print: Option<&PrintGroups>,
    objects: &[(usize, Vec<usize>)],
    component_id: &dyn Fn(usize) -> usize,
) -> String {
    let slots: Vec<usize> = bodies.iter().map(|b| slot_of(filaments, b, &hex(b.color)).unwrap_or(1)).collect();
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n");
    let in_group = |i: usize| objects.iter().any(|(_, parts)| parts.len() > 1 && parts.contains(&i));
    // The file object each print object went out as, for the plates below.
    let mut file_object: Vec<(usize, usize)> = Vec::new();
    for (k, (g, parts)) in objects.iter().enumerate() {
        if parts.len() < 2 {
            if let Some(i) = parts.first() {
                file_object.push((*g, i + 2));
            }
            continue;
        }
        let name = print.and_then(|pg| pg.objects.get(*g)).map_or("", |o| o.0.as_str());
        let _ = write!(
            out,
            "  <object id=\"{}\">\n    <metadata key=\"name\" value=\"{}\"/>\n    <metadata key=\"extruder\" value=\"{}\"/>\n",
            component_id(k),
            xml_escape(name),
            slots[parts[0]]
        );
        for i in parts {
            let _ = write!(
                out,
                "    <part id=\"{}\" subtype=\"normal_part\">\n      <metadata key=\"name\" value=\"{}\"/>\n      <metadata key=\"extruder\" value=\"{}\"/>\n    </part>\n",
                i + 2,
                xml_escape(bodies[*i].name),
                slots[*i]
            );
        }
        out.push_str("  </object>\n");
        file_object.push((*g, component_id(k)));
    }
    for (i, b) in bodies.iter().enumerate().filter(|(i, _)| !in_group(*i)) {
        let _ = write!(
            out,
            "  <object id=\"{}\">\n    <metadata key=\"name\" value=\"{}\"/>\n    <metadata key=\"extruder\" value=\"{}\"/>\n  </object>\n",
            i + 2,
            xml_escape(b.name),
            slots[i]
        );
    }
    if let Some(pg) = print {
        for (p, name) in pg.plates.iter().enumerate() {
            let _ = write!(
                out,
                "  <plate>\n    <metadata key=\"plater_id\" value=\"{}\"/>\n    <metadata key=\"plater_name\" value=\"{}\"/>\n    <metadata key=\"locked\" value=\"false\"/>\n",
                p + 1,
                xml_escape(name)
            );
            for (g, id) in &file_object {
                if pg.objects.get(*g).is_some_and(|o| o.1 == p) {
                    let _ = write!(
                        out,
                        "    <model_instance>\n      <metadata key=\"object_id\" value=\"{id}\"/>\n      <metadata key=\"instance_id\" value=\"0\"/>\n    </model_instance>\n"
                    );
                }
            }
            out.push_str("  </plate>\n");
        }
    }
    out.push_str("</config>\n");
    out
}

/// One body's sampled glTF animation channel (times in seconds, plus per-sample translation/rotation/scale
/// in ShapeCraft's Z-up millimetre space, directly under the glTF root node).
#[derive(Clone, Debug)]
pub struct GlbAnimation {
    /// Index into the exported `bodies` slice.
    pub body_index: usize,
    pub times: Vec<f32>,
    pub translations: Vec<[f32; 3]>,
    /// Unit quaternions `[x, y, z, w]`.
    pub rotations: Vec<[f32; 4]>,
    pub scales: Vec<[f32; 3]>,
}

/// Binary glTF 2.0: one node per body under a root that turns Z-up millimetres into Y-up metres, with a PBR
/// material from the body's appearance.
pub fn write_glb(bodies: &[ExportBody]) -> Option<Vec<u8>> {
    write_glb_animated(bodies, &[])
}

/// Binary glTF 2.0 with optional keyframed/sampled TRS animations for game engines and DCC tools.
pub fn write_glb_animated(bodies: &[ExportBody], anims: &[GlbAnimation]) -> Option<Vec<u8>> {
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut meshes, mut materials, mut nodes) = (vec![], vec![], vec![], vec![], vec![]);
    let mut body_to_node: Vec<Option<usize>> = Vec::with_capacity(bodies.len());
    let mut glass = false;
    for b in bodies {
        let m = &b.mesh;
        if m.positions.is_empty() || m.indices.is_empty() {
            body_to_node.push(None);
            continue;
        }
        let normals_ok = m.normals.len() == m.positions.len();
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in &m.positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let mut push_view = |bytes: Vec<u8>, target: Option<u32>| -> usize {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            let mut v = json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len() });
            if let Some(t) = target {
                v["target"] = json!(t);
            }
            views.push(v);
            bin.extend(bytes);
            views.len() - 1
        };
        let pos_view = push_view(m.positions.iter().flat_map(|p| p.iter().flat_map(|f| f.to_le_bytes())).collect(), Some(34962));
        accessors.push(
            json!({ "bufferView": pos_view, "componentType": 5126, "count": m.positions.len(), "type": "VEC3", "min": lo, "max": hi }),
        );
        let pos_acc = accessors.len() - 1;
        let mut attributes = json!({ "POSITION": pos_acc });
        if normals_ok {
            let nview = push_view(m.normals.iter().flat_map(|p| p.iter().flat_map(|f| f.to_le_bytes())).collect(), Some(34962));
            accessors.push(json!({ "bufferView": nview, "componentType": 5126, "count": m.normals.len(), "type": "VEC3" }));
            attributes["NORMAL"] = json!(accessors.len() - 1);
        }
        let painted = b.paint.len() == m.positions.len() && !b.paint.is_empty();
        if painted {
            let cview = push_view(
                b.paint.iter().flat_map(|c| c.map(to_linear).into_iter().flat_map(f32::to_le_bytes).collect::<Vec<u8>>()).collect(),
                Some(34962),
            );
            accessors.push(json!({ "bufferView": cview, "componentType": 5126, "count": m.positions.len(), "type": "VEC3" }));
            attributes["COLOR_0"] = json!(accessors.len() - 1);
        }
        let iview = push_view(m.indices.iter().flat_map(|i| i.to_le_bytes()).collect(), Some(34963));
        accessors.push(json!({ "bufferView": iview, "componentType": 5125, "count": m.indices.len(), "type": "SCALAR" }));
        let idx_acc = accessors.len() - 1;
        // A painted body's vertices carry every color, its own included.
        let [r, g, bl] = if painted { [1.0; 3] } else { b.color.map(to_linear) };
        let mut material = json!({
            "name": b.name,
            "pbrMetallicRoughness": { "baseColorFactor": [r, g, bl, b.opacity.clamp(0.0, 1.0)], "metallicFactor": b.metal.clamp(0.0, 1.0), "roughnessFactor": (1.0 - b.gloss).clamp(0.04, 1.0) }
        });
        if b.opacity < 1.0 {
            material["alphaMode"] = json!("BLEND");
        }
        if b.emission > 0.0 {
            material["emissiveFactor"] = json!([r, g, bl].map(|c| c * b.emission.clamp(0.0, 1.0)));
        }
        if b.transmission > 0.0 {
            material["extensions"] = json!({
                "KHR_materials_transmission": { "transmissionFactor": b.transmission.clamp(0.0, 1.0) },
                "KHR_materials_ior": { "ior": b.ior.max(1.0) }
            });
            glass = true;
        }
        materials.push(material);
        meshes.push(
            json!({ "name": b.name, "primitives": [{ "attributes": attributes, "indices": idx_acc, "material": materials.len() - 1 }] }),
        );
        nodes.push(json!({ "name": b.name, "mesh": meshes.len() - 1 }));
        body_to_node.push(Some(nodes.len()));
    }
    let mut anim_channels = Vec::new();
    let mut anim_samplers = Vec::new();
    for a in anims {
        let Some(Some(node_idx)) = body_to_node.get(a.body_index).copied() else { continue };
        let n = a.times.len();
        if n < 2 || a.translations.len() != n || a.rotations.len() != n || a.scales.len() != n {
            continue;
        }
        let mut push_raw = |bytes: Vec<u8>| -> usize {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            views.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len() }));
            bin.extend(bytes);
            views.len() - 1
        };
        let t_min = a.times.iter().copied().fold(f32::INFINITY, f32::min);
        let t_max = a.times.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let tv = push_raw(a.times.iter().flat_map(|f| f.to_le_bytes()).collect());
        accessors.push(json!({ "bufferView": tv, "componentType": 5126, "count": n, "type": "SCALAR", "min": [t_min], "max": [t_max] }));
        let time_acc = accessors.len() - 1;

        let tr_v = push_raw(a.translations.iter().flat_map(|v| v.iter().flat_map(|f| f.to_le_bytes())).collect());
        accessors.push(json!({ "bufferView": tr_v, "componentType": 5126, "count": n, "type": "VEC3" }));
        let tr_acc = accessors.len() - 1;
        anim_samplers.push(json!({ "input": time_acc, "interpolation": "LINEAR", "output": tr_acc }));
        anim_channels.push(json!({ "sampler": anim_samplers.len() - 1, "target": { "node": node_idx, "path": "translation" } }));

        let rot_v = push_raw(a.rotations.iter().flat_map(|q| q.iter().flat_map(|f| f.to_le_bytes())).collect());
        accessors.push(json!({ "bufferView": rot_v, "componentType": 5126, "count": n, "type": "VEC4" }));
        let rot_acc = accessors.len() - 1;
        anim_samplers.push(json!({ "input": time_acc, "interpolation": "LINEAR", "output": rot_acc }));
        anim_channels.push(json!({ "sampler": anim_samplers.len() - 1, "target": { "node": node_idx, "path": "rotation" } }));

        let sc_v = push_raw(a.scales.iter().flat_map(|v| v.iter().flat_map(|f| f.to_le_bytes())).collect());
        accessors.push(json!({ "bufferView": sc_v, "componentType": 5126, "count": n, "type": "VEC3" }));
        let sc_acc = accessors.len() - 1;
        anim_samplers.push(json!({ "input": time_acc, "interpolation": "LINEAR", "output": sc_acc }));
        anim_channels.push(json!({ "sampler": anim_samplers.len() - 1, "target": { "node": node_idx, "path": "scale" } }));
    }
    let children: Vec<usize> = (1..=nodes.len()).collect();
    let mut all_nodes = vec![
        json!({ "name": "ShapeCraft", "children": children, "rotation": [-std::f64::consts::FRAC_1_SQRT_2, 0.0, 0.0, std::f64::consts::FRAC_1_SQRT_2], "scale": [0.001, 0.001, 0.001] }),
    ];
    all_nodes.extend(nodes);
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let mut doc = json!({
        "asset": { "version": "2.0", "generator": "ShapeCraft" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": all_nodes,
        "meshes": meshes,
        "materials": materials,
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{ "byteLength": bin.len() }],
    });
    if !anim_channels.is_empty() {
        doc["animations"] = json!([{
            "name": "ShapeCraft",
            "channels": anim_channels,
            "samplers": anim_samplers,
        }]);
    }
    if glass {
        doc["extensionsUsed"] = json!(["KHR_materials_transmission", "KHR_materials_ior"]);
    }
    let mut json_bytes = serde_json::to_vec(&doc).ok()?;
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let total = u32::try_from(12 + 8 + json_bytes.len() + 8 + bin.len()).ok()?;
    let mut out = Vec::with_capacity(total as usize);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(total.to_le_bytes());
    out.extend(u32::try_from(json_bytes.len()).ok()?.to_le_bytes());
    out.extend(b"JSON");
    out.extend(json_bytes);
    out.extend(u32::try_from(bin.len()).ok()?.to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    Some(out)
}

/// ASCII STL of one mesh.
pub fn write_stl_ascii(m: &Mesh) -> String {
    let mut out = String::from("solid ShapeCraft\n");
    for t in m.indices.as_chunks::<3>().0 {
        let p = |i: u32| m.positions.get(i as usize).copied().unwrap_or_default();
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let n = if len > 0.0 { n.map(|x| x / len) } else { [0.0; 3] };
        let _ = write!(out, "facet normal {} {} {}\n outer loop\n", n[0], n[1], n[2]);
        for q in [a, b, c] {
            let _ = writeln!(out, "  vertex {} {} {}", q[0], q[1], q[2]);
        }
        out.push_str(" endloop\nendfacet\n");
    }
    out.push_str("endsolid ShapeCraft\n");
    out
}

/// A USDZ package (for AR Quick Look and other USD viewers): one USDA layer with a mesh per body and a
/// UsdPreviewSurface material from its appearance, in millimetres, Z up.
pub fn write_usdz(bodies: &[ExportBody]) -> Option<Vec<u8>> {
    let mut usda = String::from(
        "#usda 1.0\n(\n    defaultPrim = \"Root\"\n    metersPerUnit = 0.001\n    upAxis = \"Z\"\n)\n\ndef Xform \"Root\"\n{\n",
    );
    let mut names: Vec<String> = Vec::new();
    for (i, b) in bodies.iter().enumerate() {
        let mut name = clean(b.name).replace(['-', '.'], "_");
        if name.chars().next().is_none_or(|c| c.is_ascii_digit()) {
            name = format!("B_{name}");
        }
        if names.contains(&name) {
            name = format!("{name}_{}", i + 1);
        }
        names.push(name.clone());
        let tris = b.mesh.indices.as_chunks::<3>().0;
        let _ = write!(
            usda,
            "    def Mesh \"{name}\" (\n        prepend apiSchemas = [\"MaterialBindingAPI\"]\n    )\n    {{\n        uniform token subdivisionScheme = \"none\"\n        int[] faceVertexCounts = ["
        );
        usda.push_str(&vec!["3"; tris.len()].join(", "));
        usda.push_str("]\n        int[] faceVertexIndices = [");
        usda.push_str(&tris.iter().flat_map(|t| t.iter().map(|v| v.to_string())).collect::<Vec<_>>().join(", "));
        usda.push_str("]\n        point3f[] points = [");
        usda.push_str(&b.mesh.positions.iter().map(|p| format!("({}, {}, {})", p[0], p[1], p[2])).collect::<Vec<_>>().join(", "));
        usda.push_str("]\n");
        if b.mesh.normals.len() == b.mesh.positions.len() {
            usda.push_str("        normal3f[] normals = [");
            usda.push_str(&b.mesh.normals.iter().map(|n| format!("({}, {}, {})", n[0], n[1], n[2])).collect::<Vec<_>>().join(", "));
            usda.push_str("] (\n            interpolation = \"vertex\"\n        )\n");
        }
        let _ = write!(usda, "        rel material:binding = </Root/Materials/M{i}>\n    }}\n\n");
    }
    usda.push_str("    def Scope \"Materials\"\n    {\n");
    for (i, b) in bodies.iter().enumerate() {
        let [r, g, bl] = b.color.map(to_linear);
        let _ = write!(
            usda,
            "        def Material \"M{i}\"\n        {{\n            token outputs:surface.connect = </Root/Materials/M{i}/Surface.outputs:surface>\n            def Shader \"Surface\"\n            {{\n                uniform token info:id = \"UsdPreviewSurface\"\n                color3f inputs:diffuseColor = ({r}, {g}, {bl})\n                float inputs:metallic = {}\n                float inputs:roughness = {}\n                float inputs:opacity = {}\n                float inputs:ior = {}\n                color3f inputs:emissiveColor = ({}, {}, {})\n                token outputs:surface\n            }}\n        }}\n",
            b.metal.clamp(0.0, 1.0),
            (1.0 - b.gloss).clamp(0.05, 1.0),
            (b.opacity * (1.0 - 0.85 * b.transmission)).clamp(0.0, 1.0),
            b.ior.max(1.0),
            r * b.emission,
            g * b.emission,
            bl * b.emission
        );
    }
    usda.push_str("    }\n}\n");
    super::zip::store_aligned(&[("model.usda", usda.into_bytes())], 64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(name: &str, color: [f32; 3]) -> ExportBody<'_> {
        let mesh =
            Mesh { positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], indices: vec![0, 1, 2], ..Default::default() };
        ExportBody {
            name,
            mesh: Arc::new(mesh),
            color,
            metal: 0.0,
            gloss: 0.5,
            opacity: 1.0,
            transmission: 0.0,
            ior: 1.5,
            emission: 0.0,
            paint: Vec::new(),
            group: None,
            material: None,
        }
    }

    #[test]
    fn bodies_of_one_colour_in_two_materials_get_two_slots() {
        let red = [0.9, 0.1, 0.1];
        let mut petg = body("B", red);
        petg.material = Some("petg".into());
        let bodies = [body("A", red), petg, body("C", red)];
        let slots = filament_colours(&bodies);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[1], Slot { material: "PETG".into(), colour: "#E61A1A".into() });
        let cfg = filament_slots(&bodies, &slots, None, &[], &|k| k);
        assert!(cfg.contains("value=\"B\"/>\n    <metadata key=\"extruder\" value=\"2\"/>"), "{cfg}");
        assert!(cfg.contains("value=\"C\"/>\n    <metadata key=\"extruder\" value=\"1\"/>"), "{cfg}");
    }

    fn project(full: bool) -> BambuProject {
        let mut m = Map::new();
        m.insert("printable_height".into(), json!("180"));
        m.insert("printer_extruder_variant".into(), json!(["Direct Drive Standard", "Direct Drive High Flow"]));
        let mut pr = Map::new();
        pr.insert("enable_prime_tower".into(), json!("1"));
        pr.insert("sparse_infill_density".into(), json!("15%"));
        let fil = |ty: &str, len: f64| {
            let mut f = Map::new();
            f.insert("filament_type".into(), json!([ty]));
            f.insert("filament_extruder_variant".into(), json!(["Direct Drive Standard", "Direct Drive High Flow"]));
            f.insert("filament_retraction_length".into(), json!([format!("{len}"), "nil"]));
            f.insert("nozzle_temperature".into(), json!(["220", "230"]));
            f.insert("filament_density".into(), json!(["1.24"]));
            f.insert("filament_dev_ams_drying_temperature".into(), json!(["45", "55"]));
            if ty == "PETG" {
                f.insert("fins_extrude_safe_temp".into(), json!(["57"]));
            }
            f
        };
        BambuProject {
            machine: "P 0.4 nozzle".into(),
            model: "P".into(),
            process: "0.20mm Standard @BBL P".into(),
            filament: "Bambu PLA Basic @BBL P".into(),
            extruders: vec!["Direct Drive".into()],
            variants: vec!["Direct Drive Standard,Direct Drive High Flow".into()],
            towers: vec![[10.0, 20.0]],
            prime_tower: false,
            bed: [180.0, 170.0, 160.0],
            reach: vec![("0x0,170x0,170x170,0x170".into(), "150".into()), ("10x0,180x0,180x170,10x170".into(), "160".into())],
            machine_settings: full.then_some(m),
            process_settings: full.then_some(pr),
            filaments: if full {
                vec![
                    (
                        "PLA".into(),
                        BambuFilament { name: "Bambu PLA Basic @BBL P".into(), id: "GFA00".into(), settings: Some(fil("PLA", 0.8)) },
                    ),
                    (
                        "PETG".into(),
                        BambuFilament { name: "Generic PETG @BBL P".into(), id: "GFG99".into(), settings: Some(fil("PETG", 1.2)) },
                    ),
                ]
            } else {
                Vec::new()
            },
        }
    }

    #[test]
    fn a_bambu_project_carries_every_preset_setting_per_slot_and_variant() {
        let slots =
            vec![Slot { material: "PLA".into(), colour: "#FFFFFF".into() }, Slot { material: "PETG".into(), colour: "#000000".into() }];
        let cfg: Value = serde_json::from_str(&bambu_settings(&project(true), &slots)).unwrap();
        assert_eq!(cfg["printable_height"], "180", "the printer's");
        assert_eq!(cfg["sparse_infill_density"], "15%", "the process's");
        assert_eq!(cfg["filament_settings_id"], json!(["Bambu PLA Basic @BBL P", "Generic PETG @BBL P"]));
        assert_eq!(cfg["filament_ids"], json!(["GFA00", "GFG99"]));
        assert_eq!(cfg["filament_type"], json!(["PLA", "PETG"]));
        assert_eq!(cfg["filament_retraction_length"], json!(["0.8", "nil", "1.2", "nil"]), "per slot and variant");
        assert_eq!(cfg["nozzle_temperature"], json!(["220", "230", "220", "230"]));
        assert_eq!(cfg["filament_density"], json!(["1.24", "1.24"]), "per slot");
        assert!(cfg.get("fins_extrude_safe_temp").is_none(), "only the PETG preset has it: left to Bambu's default");
        assert_eq!(cfg["filament_dev_ams_drying_temperature"], json!(["45", "55", "45", "55"]), "a list per slot, kept whole");
        assert_eq!(cfg["filament_self_index"], json!(["1", "1", "2", "2"]));
        assert_eq!(cfg["enable_prime_tower"], "0");
        assert_eq!(cfg["different_settings_to_system"], json!(["enable_prime_tower", "", "", ""]), "process, 2 filaments, printer");
        assert!(cfg.get("inherits_group").is_none());
        assert_eq!(cfg["curr_bed_type"], "Textured PEI Plate", "PETG won't slice on the Cool Plate");
        let same =
            vec![Slot { material: "PLA".into(), colour: "#FFFFFF".into() }, Slot { material: "PETG".into(), colour: "#FFFFFF".into() }];
        let cfg: Value = serde_json::from_str(&bambu_settings(&project(true), &same)).unwrap();
        assert_eq!(cfg["flush_volumes_matrix"], json!(["0", "185", "185", "0"]), "one colour, two slots: still a purge");
    }

    #[test]
    fn without_bambu_studio_a_project_still_has_what_its_slicer_needs() {
        let slots =
            vec![Slot { material: "PLA".into(), colour: "#FFFFFF".into() }, Slot { material: "TPU".into(), colour: "#000000".into() }];
        let cfg: Value = serde_json::from_str(&bambu_settings(&project(false), &slots)).unwrap();
        // Without the printable height Bambu Studio crashes reading the file (#145).
        assert_eq!(cfg["printable_height"], "160");
        assert_eq!(cfg["printable_area"], json!(["0x0", "180x0", "180x170", "0x170"]));
        assert_eq!(cfg["filament_retraction_length"].as_array().unwrap().len(), 4, "2 slots × 2 variants");
        assert_eq!(cfg["extruder_printable_height"], json!(["150", "160"]), "two nozzles: each one's reach");
        assert_eq!(cfg["filament_settings_id"], json!(["Bambu PLA Basic @BBL P", "Generic TPU @BBL P"]));
        assert_eq!(cfg["filament_ids"], json!(["GFA00", "GFU99"]));
        assert_eq!(cfg["different_settings_to_system"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn same_colours_share_a_filament() {
        let red = [0.9, 0.1, 0.1];
        let blue = [0.1, 0.2, 0.9];
        let bodies = [body("A", red), body("B", blue), body("C & D", red)];
        let cfg = filament_slots(&bodies, &filament_colours(&bodies), None, &[], &|k| k);
        assert!(cfg.contains("<object id=\"2\">\n    <metadata key=\"name\" value=\"A\"/>\n    <metadata key=\"extruder\" value=\"1\"/>"));
        assert!(cfg.contains("<object id=\"3\">\n    <metadata key=\"name\" value=\"B\"/>\n    <metadata key=\"extruder\" value=\"2\"/>"));
        assert!(cfg.contains("value=\"C &amp; D\"/>\n    <metadata key=\"extruder\" value=\"1\"/>"));
        let bytes = write_3mf(&bodies).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("<m:colorgroup id=\"5\">"));
        assert!(text.contains("pid=\"5\" pindex=\"2\""));
        assert!(text.contains("Metadata/model_settings.config"));
    }

    #[test]
    fn purging_costs_most_from_dark_to_light() {
        let (dark_to_light, light_to_dark) = (flush_volume("#161616", "#FFFFFF"), flush_volume("#FFFFFF", "#161616"));
        assert!(dark_to_light > 600.0 && dark_to_light <= 900.0, "{dark_to_light}");
        assert!(light_to_dark < 250.0, "{light_to_dark}");
        assert_eq!(flush_volume("#FF0000", "#FF0000"), 185.0, "the least: 60 by the rule, then the nozzle");
    }

    #[test]
    fn paint_codes_are_the_slicers_triangle_states() {
        let codes: Vec<_> = (0..6).map(paint_code).collect();
        assert_eq!(codes, [None, Some("4".into()), Some("8".into()), Some("0C".into()), Some("1C".into()), Some("2C".into())]);
        assert_eq!(paint_code(17), Some("EC".into()));
        assert_eq!(paint_code(18), None);
    }
}
