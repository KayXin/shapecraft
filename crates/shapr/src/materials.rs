//! Colours of the built-in materials a file refers to by number.
//!
//! A material set on a body or a face has a number and a base colour. Materials with a texture (woods, leathers, stones,
//! most metals) have no colour to set: their base colour holds a placeholder, and the one to show comes from the
//! material's number. Materials the user made have a long number of their own, and the file describes them: the first of
//! their attributes is the colour.

use std::collections::BTreeMap;

use crate::{has_column, has_table, unpack};

/// What the base colour holds when the material brings its own.
const OWN: u64 = 0xCAFE_BABE;
/// The default grey, which is no colour of its own.
const DEFAULT_GREY: u32 = 0xA0_A0A4;

/// The colours of the materials a file can refer to: the built-in ones and those it describes itself.
#[derive(Default)]
pub(crate) struct Materials {
    /// Number → colour, of the user's own.
    made: BTreeMap<i64, u32>,
}

impl Materials {
    pub(crate) fn read(c: &rusqlite::Connection) -> Self {
        let mut made = BTreeMap::new();
        if has_table(c, "MaterialDefinitions")
            && has_column(c, "MaterialDefinitions", "Attributes")
            && let Ok(mut q) = c.prepare("SELECT DefinitionID, Attributes FROM MaterialDefinitions")
            && let Ok(rows) = q.query_map([], |r| Ok((r.get::<_, i64>(0)?, crate::blob(r.get(1)?))))
        {
            made.extend(rows.flatten().take(100_000).filter_map(|(number, attributes)| Some((number, described(&attributes)?))));
        }
        Self { made }
    }

    /// The colour (0–1) to show for material `number` with base colour `rgba`: `None` for the default grey.
    pub(crate) fn colour(&self, number: i64, rgba: u64) -> Option<[f32; 3]> {
        let own = || {
            let built_in = || OWN_COLOURS.binary_search_by_key(&number, |m| i64::from(m.0)).ok().map(|i| OWN_COLOURS[i].1);
            self.made.get(&number).copied().or_else(built_in)
        };
        if rgba & 0xFFFF_FFFF == OWN {
            // The placeholder is no colour: a material nobody knows shows as the default grey.
            return own().and_then(shown);
        }
        shown((rgba >> 8) as u32 & 0xFF_FFFF)
    }
}

/// The base colour (RGBA in one number) of a material as set on something: the first of its packed properties, or in
/// files up to 2025 the `baseColor` of a JSON text.
pub(crate) fn base_colour(properties: &[u8]) -> Option<u64> {
    if properties.first() == Some(&b'{') {
        return serde_json::from_slice::<serde_json::Value>(properties).ok()?["baseColor"].as_u64();
    }
    unpack(properties)?.as_array()?.first()?.as_u64()
}

/// The colour among a material's attributes: the first one, `[set, RGBA]`.
fn described(attributes: &[u8]) -> Option<u32> {
    let all = unpack(attributes)?;
    let [set, rgba, ..] = all.as_array()?.first()?.as_array()?.as_slice() else { return None };
    (set.as_bool() == Some(true)).then(|| (rgba.as_u64().unwrap_or(0) >> 8) as u32 & 0xFF_FFFF)
}

fn shown(rgb: u32) -> Option<[f32; 3]> {
    (rgb != DEFAULT_GREY).then_some([(rgb >> 16) as f32 / 255.0, ((rgb >> 8) & 0xFF) as f32 / 255.0, (rgb & 0xFF) as f32 / 255.0])
}

/// Material number → its colour in a shaded view, by number. Measured from rendered blocks, a unit or two off at most.
#[rustfmt::skip]
const OWN_COLOURS: &[(u8, u32)] = &[
    (1, 0xC5_CACF), (4, 0xCC_B39D), (7, 0xD8_BB94), (8, 0xCD_CDCD), (9, 0xB0_7155), (15, 0xCD_CDCD), (16, 0xEC_ECEC),
    (17, 0xF9_FBFF), (18, 0xA8_ADAD), (19, 0xE7_C271), (20, 0xE7_C271), (21, 0xE7_C271), (22, 0x00_0000), (23, 0xB3_B9BD),
    (24, 0xAD_ADAD), (25, 0xC7_C8CC), (27, 0x14_1414), (34, 0x9F_9D9B), (35, 0x0E_1010), (36, 0xE2_E3E3), (38, 0xD7_BB94),
    (41, 0xCC_B39D), (42, 0xC7_9565), (43, 0xC7_9567), (44, 0x5E_3119), (45, 0x5D_3019), (46, 0x5E_3419), (47, 0x5D_3418),
    (48, 0x55_3C30), (49, 0x55_3D2F), (50, 0x56_3E2F), (51, 0x56_3E2F), (52, 0xCD_B39D), (53, 0xCD_B39D), (54, 0xEB_D3AB),
    (55, 0xEA_D3AA), (56, 0xDF_C398), (57, 0xDF_C398), (58, 0xDA_BC93), (59, 0xDA_BC93), (62, 0xFF_B097), (63, 0xFF_B097),
    (64, 0xFF_B097), (65, 0xB4_B8BA), (66, 0xB0_B7BB), (70, 0x0D_0F0F), (71, 0xE2_E3E3), (72, 0xA4_5B3D), (76, 0xA8_845A),
    (77, 0xBE_BCB9), (78, 0xBE_BCB9), (79, 0x58_5451), (80, 0xF2_EEE3), (81, 0xF2_EEE3), (82, 0xA9_A7A1), (83, 0xF4_F4F6),
    (84, 0xEB_EFF2), (85, 0xEB_EFF2), (86, 0x87_8787), (87, 0x87_8787), (88, 0x3B_3B3B), (89, 0xAE_8A63), (90, 0xF2_EEE3),
    (91, 0x99_A0A4), (94, 0xEB_EFF2), (95, 0xFF_B097), (96, 0xE4_E2DC), (97, 0xA6_A3A1), (98, 0xBE_BAB8), (99, 0xE4_E2DC),
    (100, 0xDD_B9B0), (101, 0xFD_D4CA), (102, 0xFD_D4CA), (103, 0xFD_D4CA), (104, 0xE7_C271), (113, 0x6E_5337), (114, 0x78_5B3F),
    (115, 0x78_5B3F), (116, 0x6E_5337), (117, 0xC7_9667), (118, 0xC6_9567), (119, 0xC7_8454), (120, 0xC6_8552), (121, 0xC6_8552),
    (122, 0xC8_8453), (123, 0xDF_B898), (124, 0xE0_B798), (125, 0xE0_B798), (126, 0xDF_B898), (127, 0xDA_A56D), (128, 0xDA_A670),
    (129, 0xCD_B48A), (130, 0xD6_B988), (131, 0xD6_B888), (132, 0xCE_B48A), (134, 0xBC_9C81), (135, 0xC2_A185), (136, 0xC2_A185),
    (137, 0xBC_9D81), (139, 0x11_1111), (142, 0x00_0000), (143, 0x14_1414), (151, 0xC2_9E70), (152, 0xC2_9E72), (153, 0xC2_9E70),
    (154, 0xC2_9E70), (156, 0x16_1616), (172, 0xDF_B898), (173, 0xA8_845A), (174, 0xC6_9568), (175, 0xC8_9567), (176, 0xC6_9568),
    (177, 0xC6_9567), (178, 0x95_6346), (179, 0xC0_A983), (187, 0xB4_B6B7), (188, 0xB4_B5B5), (189, 0xB8_B6B2), (190, 0x88_8888),
    (191, 0xA7_9B8F), (192, 0x82_807A), (193, 0xDE_D9D6), (199, 0x7D_4B34),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_base_colour_reads_from_both_forms() {
        assert_eq!(base_colour(br#"{"baseColor":2824798207,"roughnessScale":1.0}"#), Some(0xA85E_FFFF));
        let packed = crate::pack(&rmpv::Value::Array(vec![rmpv::Value::from(0xA85E_FFFF_u64), rmpv::Value::from(1.0)]));
        assert_eq!(base_colour(&packed), Some(0xA85E_FFFF));
        assert_eq!(base_colour(b"{not json"), None);
        assert_eq!(base_colour(b""), None);
    }

    #[test]
    fn textured_materials_show_their_own_colour() {
        assert!(OWN_COLOURS.windows(2).all(|w| w[0].0 < w[1].0), "in order, for the search");
        let byte = |c: Option<[f32; 3]>| c.map(|c| c.map(|v| (v * 255.0).round() as u32));
        // A wood: brown, never the placeholder's pale green.
        let known = Materials::default();
        assert_eq!(byte(known.colour(51, OWN)), Some([0x56, 0x3E, 0x2F]));
        // A colour set by hand counts, whatever the material.
        assert_eq!(byte(known.colour(51, 0x1122_33FF)), Some([0x11, 0x22, 0x33]));
        assert_eq!(known.colour(0, 0xA0A0_A4FF), None);
        // Nobody knows this one: the default grey.
        assert_eq!(known.colour(5000, OWN), None);
    }

    #[test]
    fn materials_the_user_made_show_the_colour_the_file_gives_them() {
        let c = rusqlite::Connection::open_in_memory().expect("a database");
        c.execute_batch("CREATE TABLE MaterialDefinitions (DefinitionID INTEGER PRIMARY KEY NOT NULL, Attributes BLOB NOT NULL)")
            .expect("its table");
        let attributes = |set: bool, rgba: u32| {
            crate::pack(&rmpv::Value::Array(vec![rmpv::Value::Array(vec![set.into(), rgba.into()]), rmpv::Value::from(1.0)]))
        };
        for (number, set, rgba) in [(-8_066_177i64, true, 0xFFu32), (664_570, true, 0x1122_33FF), (7, false, 0x4455_66FF)] {
            c.execute("INSERT INTO MaterialDefinitions VALUES (?1, ?2)", rusqlite::params![number, attributes(set, rgba)])
                .expect("a material");
        }
        let known = Materials::read(&c);
        assert_eq!(known.colour(-8_066_177, OWN), Some([0.0; 3]), "black");
        assert_eq!(known.colour(664_570, OWN), Some([0x11, 0x22, 0x33].map(|v: u8| f32::from(v) / 255.0)));
        assert_eq!(known.colour(7, OWN), Materials::default().colour(7, OWN), "no colour of its own there: the built-in one");
    }
}
