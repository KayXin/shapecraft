//! Printers the Print workspace knows: their build volume and how their plate looks. Bambu Lab's whole lineup,
//! some common others, and Custom for any size.

use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Printer {
    /// Stable id kept in settings ("bambu-h2s").
    pub id: &'static str,
    pub brand: &'static str,
    pub model: &'static str,
    /// Build volume (mm): width, depth, height.
    pub size: [f64; 3],
    pub nozzle: f64,
    pub plate: Plate,
}

/// How the plate is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Plate {
    /// Dark textured PEI with a bronze cast.
    TexturedDark,
    /// Gold textured spring steel.
    TexturedGold,
    /// Smooth black.
    SmoothBlack,
    /// Plain grey.
    Plain,
}

const fn p(id: &'static str, brand: &'static str, model: &'static str, size: [f64; 3], plate: Plate) -> Printer {
    Printer { id, brand, model, size, nozzle: 0.4, plate }
}

pub const PRINTERS: &[Printer] = &[
    p("bambu-h2s", "Bambu Lab", "H2S", [340.0, 320.0, 340.0], Plate::TexturedDark),
    p("bambu-h2d", "Bambu Lab", "H2D", [350.0, 320.0, 325.0], Plate::TexturedDark),
    p("bambu-h2d-pro", "Bambu Lab", "H2D Pro", [350.0, 320.0, 325.0], Plate::TexturedDark),
    p("bambu-h2c", "Bambu Lab", "H2C", [325.0, 320.0, 325.0], Plate::TexturedDark),
    p("bambu-x2d", "Bambu Lab", "X2D", [256.0, 256.0, 260.0], Plate::TexturedDark),
    p("bambu-x1c", "Bambu Lab", "X1 Carbon", [256.0, 256.0, 256.0], Plate::TexturedDark),
    p("bambu-x1e", "Bambu Lab", "X1E", [256.0, 256.0, 256.0], Plate::TexturedDark),
    p("bambu-p2s", "Bambu Lab", "P2S", [256.0, 256.0, 256.0], Plate::TexturedDark),
    p("bambu-p1s", "Bambu Lab", "P1S", [256.0, 256.0, 256.0], Plate::TexturedDark),
    p("bambu-p1p", "Bambu Lab", "P1P", [256.0, 256.0, 256.0], Plate::TexturedDark),
    p("bambu-a1", "Bambu Lab", "A1", [256.0, 256.0, 256.0], Plate::TexturedDark),
    p("bambu-a1-mini", "Bambu Lab", "A1 mini", [180.0, 180.0, 180.0], Plate::TexturedDark),
    p("prusa-core-one", "Prusa", "CORE One", [250.0, 220.0, 270.0], Plate::TexturedGold),
    p("prusa-mk4s", "Prusa", "MK4S", [250.0, 210.0, 220.0], Plate::TexturedGold),
    p("prusa-xl", "Prusa", "XL", [360.0, 360.0, 360.0], Plate::TexturedGold),
    p("prusa-mini", "Prusa", "MINI+", [180.0, 180.0, 180.0], Plate::TexturedGold),
    p("creality-k2-plus", "Creality", "K2 Plus", [350.0, 350.0, 350.0], Plate::SmoothBlack),
    p("creality-k1-max", "Creality", "K1 Max", [300.0, 300.0, 300.0], Plate::SmoothBlack),
    p("creality-k1c", "Creality", "K1C", [220.0, 220.0, 250.0], Plate::SmoothBlack),
    p("creality-ender3-v3", "Creality", "Ender-3 V3", [220.0, 220.0, 250.0], Plate::SmoothBlack),
    p("elegoo-centauri-carbon", "Elegoo", "Centauri Carbon", [256.0, 256.0, 256.0], Plate::TexturedDark),
    p("qidi-plus4", "Qidi", "Plus4", [305.0, 305.0, 280.0], Plate::SmoothBlack),
    p("voron-24-350", "Voron", "2.4 (350)", [350.0, 350.0, 340.0], Plate::TexturedGold),
];

/// The default: Bambu Lab H2S.
pub const DEFAULT: &str = "bambu-h2s";

pub fn find(id: &str) -> Option<&'static Printer> {
    PRINTERS.iter().find(|p| p.id == id)
}

/// The printer for a settings id, or a Custom one of `size` (id "custom").
pub fn resolve(id: &str, custom: [f64; 3]) -> Printer {
    find(id).copied().unwrap_or_else(|| {
        let ok = custom.iter().all(|v| v.is_finite() && (1.0..=100_000.0).contains(v));
        Printer { id: "custom", brand: "", model: "Custom", size: if ok { custom } else { [256.0; 3] }, nozzle: 0.4, plate: Plate::Plain }
    })
}

impl Printer {
    pub fn name(&self) -> String {
        if self.brand.is_empty() { self.model.to_string() } else { format!("{} {}", self.brand, self.model) }
    }
}

/// What Bambu Studio calls a Bambu Lab printer's own profiles (its system presets, version 2.x), so a 3MF sent there
/// opens on that printer with its standard process and Bambu PLA Basic in every slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BambuProfile {
    /// The printer preset ("Bambu Lab H2S 0.4 nozzle") and its model name.
    pub machine: &'static str,
    pub model: &'static str,
    /// The 0.20 mm standard process and the PLA Basic filament for it.
    pub process: &'static str,
    pub filament: &'static str,
    /// Per nozzle: its extruder type and the variants Bambu Studio keeps filament settings for.
    pub extruders: &'static [&'static str],
    pub variants: &'static [&'static str],
    /// A printer with two nozzles: where each one reaches (Bambu's "0x0,325x0,…" outline) and how high. Bambu Studio's
    /// slicer needs these in a project when it can't take them from the printer's preset.
    pub reach: &'static [(&'static str, &'static str)],
}

const H2D_REACH: &[(&str, &str)] = &[("0x0,325x0,325x320,0x320", "320"), ("25x0,350x0,350x320,25x320", "325")];

const DD: &str = "Direct Drive";
const V2: &str = "Direct Drive Standard,Direct Drive High Flow";
const V3: &str = "Direct Drive Standard,Direct Drive High Flow,Direct Drive E3D High Flow";

/// The Bambu Studio profiles of one of our Bambu Lab printers (none for other brands).
pub fn bambu(id: &str) -> Option<BambuProfile> {
    let b = |machine, model, process, filament, extruders, variants| BambuProfile {
        machine,
        model,
        process,
        filament,
        extruders,
        variants,
        reach: &[],
    };
    Some(match id {
        "bambu-h2s" => b("Bambu Lab H2S 0.4 nozzle", "Bambu Lab H2S", "0.20mm Standard @BBL H2S", "Bambu PLA Basic @BBL H2S", &[DD], &[V3]),
        "bambu-h2d" => BambuProfile {
            reach: H2D_REACH,
            ..b(
                "Bambu Lab H2D 0.4 nozzle",
                "Bambu Lab H2D",
                "0.20mm Standard @BBL H2D",
                "Bambu PLA Basic @BBL H2D",
                &[DD, DD],
                &[V3, "Direct Drive Standard,Direct Drive High Flow,Direct Drive TPU High Flow,Direct Drive E3D High Flow"],
            )
        },
        "bambu-h2d-pro" => BambuProfile {
            reach: H2D_REACH,
            ..b(
                "Bambu Lab H2D Pro 0.4 nozzle",
                "Bambu Lab H2D Pro",
                "0.20mm Standard @BBL H2DP",
                "Bambu PLA Basic @BBL H2DP",
                &[DD, DD],
                &[V2, "Direct Drive Standard,Direct Drive High Flow,Direct Drive TPU High Flow"],
            )
        },
        "bambu-h2c" => BambuProfile {
            reach: &[("0x0,325x0,325x320,0x320", "320"), ("25x0,330x0,330x320,25x320", "325")],
            ..b("Bambu Lab H2C 0.4 nozzle", "Bambu Lab H2C", "0.20mm Standard @BBL H2C", "Bambu PLA Basic @BBL H2C", &[DD, DD], &[V3, V2])
        },
        "bambu-x2d" => BambuProfile {
            reach: &[("0x0,256x0,256x256,0x256", "261"), ("20.5x0,256x0,256x256,20.5x256", "256")],
            ..b(
                "Bambu Lab X2D 0.4 nozzle",
                "Bambu Lab X2D",
                "0.20mm Standard @BBL X2D",
                "Bambu PLA Basic @BBL X2D 0.4 nozzle",
                &[DD, "Bowden"],
                &[V3, "Bowden Standard,Bowden High Flow,Bowden E3D High Flow"],
            )
        },
        "bambu-x1c" => {
            b("Bambu Lab X1 Carbon 0.4 nozzle", "Bambu Lab X1 Carbon", "0.20mm Standard @BBL X1C", "Bambu PLA Basic @BBL X1C", &[DD], &[V2])
        }
        "bambu-x1e" => b("Bambu Lab X1E 0.4 nozzle", "Bambu Lab X1E", "0.20mm Standard @BBL X1C", "Bambu PLA Basic @BBL X1C", &[DD], &[V2]),
        "bambu-p2s" => b("Bambu Lab P2S 0.4 nozzle", "Bambu Lab P2S", "0.20mm Standard @BBL P2S", "Bambu PLA Basic @BBL P2S", &[DD], &[V3]),
        "bambu-p1s" => {
            b("Bambu Lab P1S 0.4 nozzle", "Bambu Lab P1S", "0.20mm Standard @BBL X1C", "Bambu PLA Basic @BBL P1S 0.4 nozzle", &[DD], &[V2])
        }
        "bambu-p1p" => b("Bambu Lab P1P 0.4 nozzle", "Bambu Lab P1P", "0.20mm Standard @BBL P1P", "Bambu PLA Basic @BBL P1P", &[DD], &[V2]),
        "bambu-a1" => b(
            "Bambu Lab A1 0.4 nozzle",
            "Bambu Lab A1",
            "0.20mm Standard @BBL A1",
            "Bambu PLA Basic @BBL A1",
            &[DD],
            &["Direct Drive Standard"],
        ),
        "bambu-a1-mini" => b(
            "Bambu Lab A1 mini 0.4 nozzle",
            "Bambu Lab A1 mini",
            "0.20mm Standard @BBL A1M",
            "Bambu PLA Basic @BBL A1M",
            &[DD],
            &["Direct Drive Standard"],
        ),
        _ => return None,
    })
}
