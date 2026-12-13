//! Bambu Studio's own system presets, read from a Bambu Studio installed on this machine (nothing of Bambu's ships
//! with ShapeCraft). A project for Bambu Studio is written on them the way Bambu Studio writes its own: every
//! printer, process and filament setting, each preset's `inherits` and `include` chain resolved (#131), and a
//! filament preset per material (#132).

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// Longest preset file read (the biggest of Bambu's are a few hundred KB of G-code templates).
const MAX_FILE: u64 = 4 << 20;
/// Deepest `inherits` / `include` chain followed (Bambu's own go about five deep).
const MAX_DEPTH: usize = 16;

/// Keys that describe a preset file rather than set anything, so they never go into a project.
const NOT_SETTINGS: &[&str] = &[
    "inherits",
    "include",
    "instantiation",
    "type",
    "from",
    "name",
    "setting_id",
    "filament_id",
    "description",
    "version",
    "renamed_from",
    "compatible_printers",
    "compatible_printers_condition",
    "compatible_prints",
    "compatible_prints_condition",
];

/// One of the three kinds of preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Machine,
    Process,
    Filament,
}

impl Kind {
    fn folder(self) -> &'static str {
        match self {
            Kind::Machine => "machine",
            Kind::Process => "process",
            Kind::Filament => "filament",
        }
    }
}

/// A Bambu Lab preset folder (`…/BBL`, holding `machine/`, `process/` and `filament/`).
#[derive(Clone, Debug)]
pub struct Presets {
    root: PathBuf,
}

/// A filament preset picked for a material: its name, Bambu's id for it, and every setting.
#[derive(Clone, Debug)]
pub struct Filament {
    pub name: String,
    pub id: String,
    pub settings: Map<String, Value>,
}

impl Presets {
    /// The newest Bambu Lab presets on this machine: the copy Bambu Studio keeps updated in the person's own
    /// settings folder, else the one inside the app. `SHAPECRAFT_BAMBU_PROFILES` names a folder instead ("none":
    /// act as if Bambu Studio isn't installed).
    pub fn find() -> Option<Presets> {
        if let Some(dir) = std::env::var_os("SHAPECRAFT_BAMBU_PROFILES") {
            if dir == "none" {
                return None;
            }
            return Presets::at(Path::new(&dir));
        }
        let mut best: Option<(Vec<u32>, Presets)> = None;
        for dir in candidate_dirs() {
            let Some(p) = Presets::at(&dir) else { continue };
            let v = p.version();
            if best.as_ref().is_none_or(|(b, _)| v > *b) {
                best = Some((v, p));
            }
        }
        best.map(|(_, p)| p)
    }

    /// The presets in `dir`, if it holds Bambu Lab's machine presets.
    pub fn at(dir: &Path) -> Option<Presets> {
        dir.join("machine").is_dir().then(|| Presets { root: dir.to_path_buf() })
    }

    /// The presets' version (from `BBL.json` beside the folder), for picking the newest copy.
    fn version(&self) -> Vec<u32> {
        let file = self.root.with_extension("json");
        let v = read(&file).and_then(|m| m.get("version").and_then(Value::as_str).map(str::to_string)).unwrap_or_default();
        v.split('.').map(|n| n.parse().unwrap_or(0)).collect()
    }

    /// The file a preset is in: named after it, in its kind's folder or one below.
    fn file(&self, kind: Kind, name: &str) -> Option<PathBuf> {
        if name.is_empty() || name.contains(['/', '\\']) || name.contains("..") {
            return None;
        }
        let dir = self.root.join(kind.folder());
        let direct = dir.join(format!("{name}.json"));
        if direct.is_file() {
            return Some(direct);
        }
        let entries = std::fs::read_dir(&dir).ok()?;
        entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).map(|d| d.join(format!("{name}.json"))).find(|p| p.is_file())
    }

    /// A preset as it is in its file.
    fn raw(&self, kind: Kind, name: &str) -> Option<Map<String, Value>> {
        read(&self.file(kind, name)?)
    }

    /// Every setting of a preset: what it inherits, then what it includes, then its own, in that order (as Bambu
    /// Studio resolves them). `None` when the preset or anything it builds on is missing.
    pub fn flat(&self, kind: Kind, name: &str) -> Option<Map<String, Value>> {
        self.flat_at(kind, name, 0)
    }

    fn flat_at(&self, kind: Kind, name: &str, depth: usize) -> Option<Map<String, Value>> {
        if depth > MAX_DEPTH {
            return None;
        }
        let own = self.raw(kind, name)?;
        let mut out = Map::new();
        if let Some(parent) = own.get("inherits").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            out.extend(self.flat_at(kind, parent, depth + 1)?);
        }
        if let Some(list) = own.get("include").and_then(Value::as_array) {
            for inc in list.iter().filter_map(Value::as_str) {
                out.extend(self.flat_at(kind, inc, depth + 1)?);
            }
        }
        out.extend(own.into_iter().filter(|(k, _)| !NOT_SETTINGS.contains(&k.as_str())));
        Some(out)
    }

    /// One value of a preset, following its `inherits` chain.
    fn value(&self, kind: Kind, name: &str, key: &str) -> Option<Value> {
        let mut name = name.to_string();
        for _ in 0..MAX_DEPTH {
            let raw = self.raw(kind, &name)?;
            if let Some(v) = raw.get(key) {
                return Some(v.clone());
            }
            name = raw.get("inherits").and_then(Value::as_str)?.to_string();
        }
        None
    }

    /// A filament preset by name, with its settings.
    pub fn filament(&self, name: &str) -> Option<Filament> {
        let settings = self.flat(Kind::Filament, name)?;
        let id = self.value(Kind::Filament, name, "filament_id").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        Some(Filament { name: name.to_string(), id, settings })
    }

    /// The filament preset for `material` ("PETG", "TPU" …) on the printer preset `machine`: one made for that
    /// printer, of that type. `preferred` (Bambu PLA Basic for PLA) when it fits, then Bambu's generic one for the
    /// type ("Generic PETG @BBL A1M"), then one of Bambu's own (Basic first).
    pub fn filament_for(&self, machine: &str, material: &str, preferred: Option<&str>) -> Option<Filament> {
        let fits = |name: &str| {
            let raw = self.raw(Kind::Filament, name)?;
            if raw.get("instantiation").and_then(Value::as_str) != Some("true") {
                return None;
            }
            let printers = raw.get("compatible_printers")?.as_array()?;
            if !printers.iter().any(|p| p.as_str() == Some(machine)) {
                return None;
            }
            let ty = self.value(Kind::Filament, name, "filament_type")?;
            let ty = ty.as_array().and_then(|a| a.first()).and_then(Value::as_str).or(ty.as_str())?.to_string();
            ty.eq_ignore_ascii_case(material).then_some(())
        };
        if let Some(p) = preferred
            && fits(p).is_some()
        {
            return self.filament(p);
        }
        let generic = format!("Generic {material}");
        let own = format!("Bambu {material}");
        let mut names: Vec<String> = Vec::new();
        let dir = self.root.join(Kind::Filament.folder());
        let mut dirs = vec![dir.clone()];
        if let Ok(entries) = std::fs::read_dir(&dir) {
            dirs.extend(entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
        }
        for d in dirs {
            let Ok(entries) = std::fs::read_dir(&d) else { continue };
            for e in entries.flatten() {
                let file = e.file_name().to_string_lossy().into_owned();
                if let Some(name) = file.strip_suffix(".json")
                    && (name.starts_with(&generic) || name.starts_with(&own))
                    && !names.iter().any(|n| n == name)
                {
                    names.push(name.to_string());
                }
            }
        }
        // Generic for the type itself ("Generic PETG @…", "Generic PETG"), then other generic ones, then Bambu's
        // Basic, then Bambu's plain one, then the rest; shorter names first within each.
        let rank = |n: &str| {
            let rest = |p: &str| n.strip_prefix(p).map(|r| r.is_empty() || r.starts_with(" @"));
            match () {
                _ if rest(&generic) == Some(true) => 0,
                _ if n.starts_with(&format!("{own} Basic")) => 2,
                _ if rest(&own) == Some(true) => 3,
                _ if n.starts_with(&generic) => 1,
                _ => 4,
            }
        };
        names.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.len().cmp(&b.len())).then(a.cmp(b)));
        names.iter().find(|n| rank(n) < 4 && fits(n).is_some()).and_then(|n| self.filament(n))
    }
}

/// Where Bambu Studio keeps its Bambu Lab presets on this system: the person's own updated copy first, then the
/// app's.
fn candidate_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        if let Some(h) = &home {
            out.push(h.join("Library/Application Support/BambuStudio/system/BBL"));
            out.push(h.join("Applications/BambuStudio.app/Contents/Resources/profiles/BBL"));
        }
        out.push(PathBuf::from("/Applications/BambuStudio.app/Contents/Resources/profiles/BBL"));
    } else if cfg!(target_os = "windows") {
        if let Some(a) = std::env::var_os("APPDATA") {
            out.push(PathBuf::from(a).join("BambuStudio/system/BBL"));
        }
        for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
            if let Some(p) = std::env::var_os(var) {
                out.push(PathBuf::from(p).join("Bambu Studio/resources/profiles/BBL"));
            }
        }
    } else if let Some(h) = &home {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| h.join(".config"));
        out.push(config.join("BambuStudio/system/BBL"));
        out.push(h.join(".var/app/com.bambulab.BambuStudio/config/BambuStudio/system/BBL"));
        out.push(PathBuf::from("/usr/share/bambu-studio/profiles/BBL"));
        out.push(PathBuf::from("/opt/bambu-studio/resources/profiles/BBL"));
    }
    out
}

/// A JSON object from a file no bigger than [`MAX_FILE`].
fn read(path: &Path) -> Option<Map<String, Value>> {
    if std::fs::metadata(path).ok()?.len() > MAX_FILE {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(&text).ok()? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

/// The filament type a Print panel material name stands for ("PA (Nylon)" is PA).
pub fn filament_type(material: &str) -> String {
    let m = material.trim();
    let t = m.split(" (").next().unwrap_or(m).trim();
    if t.is_empty() { "PLA".into() } else { t.to_ascii_uppercase() }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn write(dir: &Path, kind: &str, name: &str, v: Value) {
        let d = dir.join(kind);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(format!("{name}.json")), v.to_string()).unwrap();
    }

    fn fixture() -> (PathBuf, Presets) {
        let dir = std::env::temp_dir().join(format!("shapecraft-bbl-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&dir);
        write(&dir, "machine", "common", serde_json::json!({"name": "common", "printable_height": "100", "retraction_length": ["0.8"]}));
        write(&dir, "machine", "tpl start", serde_json::json!({"name": "tpl start", "machine_start_gcode": "G28"}));
        write(
            &dir,
            "machine",
            "Printer 0.4 nozzle",
            serde_json::json!({"name": "Printer 0.4 nozzle", "inherits": "common", "include": ["tpl start"], "instantiation": "true", "printable_height": "180"}),
        );
        write(&dir, "filament", "fil base", serde_json::json!({"name": "fil base", "filament_type": ["PETG"], "filament_id": "GFG99"}));
        write(
            &dir,
            "filament",
            "Generic PETG @P",
            serde_json::json!({"name": "Generic PETG @P", "inherits": "fil base", "instantiation": "true", "compatible_printers": ["Printer 0.4 nozzle"]}),
        );
        write(
            &dir,
            "filament",
            "Generic PETG HF @P",
            serde_json::json!({"name": "Generic PETG HF @P", "inherits": "fil base", "instantiation": "true", "compatible_printers": ["Printer 0.4 nozzle"]}),
        );
        write(
            &dir,
            "filament/Other",
            "Bambu PETG Basic @Q",
            serde_json::json!({"name": "Bambu PETG Basic @Q", "inherits": "fil base", "instantiation": "true", "compatible_printers": ["Q"]}),
        );
        let p = Presets::at(&dir).unwrap();
        (dir, p)
    }

    #[test]
    fn a_preset_is_flattened_through_what_it_inherits_and_includes() {
        let (dir, p) = fixture();
        let m = p.flat(Kind::Machine, "Printer 0.4 nozzle").unwrap();
        assert_eq!(m["printable_height"], "180", "its own value wins");
        assert_eq!(m["retraction_length"], serde_json::json!(["0.8"]), "inherited");
        assert_eq!(m["machine_start_gcode"], "G28", "included");
        assert!(!m.contains_key("inherits") && !m.contains_key("name") && !m.contains_key("instantiation"));
        assert!(p.flat(Kind::Machine, "nope").is_none());
        assert!(p.flat(Kind::Machine, "../machine/common").is_none(), "names stay inside the folder");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_material_finds_the_printers_own_generic_filament() {
        let (dir, p) = fixture();
        let f = p.filament_for("Printer 0.4 nozzle", "PETG", None).unwrap();
        assert_eq!(f.name, "Generic PETG @P", "the plain generic one before HF");
        assert_eq!(f.id, "GFG99");
        assert_eq!(f.settings["filament_type"], serde_json::json!(["PETG"]));
        assert!(p.filament_for("Printer 0.4 nozzle", "TPU", None).is_none());
        assert_eq!(p.filament_for("Q", "PETG", None).unwrap().name, "Bambu PETG Basic @Q", "found one folder down");
        assert_eq!(p.filament_for("Q", "PETG", Some("Generic PETG @P")).unwrap().name, "Bambu PETG Basic @Q", "not made for Q");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn material_names_become_filament_types() {
        assert_eq!(filament_type("PA (Nylon)"), "PA");
        assert_eq!(filament_type("petg"), "PETG");
        assert_eq!(filament_type("PLA-CF"), "PLA-CF");
        assert_eq!(filament_type(""), "PLA");
    }
}
