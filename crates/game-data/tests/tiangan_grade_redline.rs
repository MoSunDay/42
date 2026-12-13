//! CI redline gate guaranteeing full-game Tiangan 5-tier Grade (`甲/乙/丙/丁/戊`) migration
//! across `game-data` schema, serde compatibility, all embedded TOML tables, and 32 pet archetypes.

use std::path::Path;

use game_data::{GameData, Grade};

#[test]
fn tiangan_grade_ordering_display_parse_and_serde_roundtrip() {
    assert!(Grade::Wu < Grade::Ding);
    assert!(Grade::Ding < Grade::Bing);
    assert!(Grade::Bing < Grade::Yi);
    assert!(Grade::Yi < Grade::Jia);

    let expected = [
        (Grade::Wu, "戊", "戊品", "wu", "D", false),
        (Grade::Ding, "丁", "丁品", "ding", "C", false),
        (Grade::Bing, "丙", "丙品", "bing", "B", true),
        (Grade::Yi, "乙", "乙品", "yi", "A", true),
        (Grade::Jia, "甲", "甲品", "jia", "S", true),
    ];
    for (g, zh, title, code, legacy, tradable) in expected {
        assert_eq!(g.zh_name(), zh);
        assert_eq!(g.zh_title(), title);
        assert_eq!(g.code(), code);
        assert_eq!(format!("{g}"), zh);
        assert_eq!(g.is_tradable(), tradable);
        assert_eq!(Grade::parse_flex(zh), Some(g));
        assert_eq!(Grade::parse_flex(title), Some(g));
        assert_eq!(Grade::parse_flex(code), Some(g));
        assert_eq!(Grade::parse_flex(legacy), Some(g));

        #[derive(serde::Serialize, serde::Deserialize)]
        struct Wrap {
            g: Grade,
        }
        let encoded = toml::to_string(&Wrap { g }).unwrap();
        let decoded: Wrap = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded.g, g);
        // Legacy alias deserialization remains supported for safe DB/TOML migration
        let from_legacy: Wrap = toml::from_str(&format!("g = \"{legacy}\"")).unwrap();
        assert_eq!(from_legacy.g, g);
        let from_zh: Wrap = toml::from_str(&format!("g = \"{zh}\"")).unwrap();
        assert_eq!(from_zh.g, g);
    }
}

#[test]
fn all_embedded_toml_data_files_have_zero_legacy_sabcd_grade_leaks() {
    let data_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
    let forbidden_literals = [
        "grade = \"S\"",
        "grade = \"A\"",
        "grade = \"B\"",
        "grade = \"C\"",
        "grade = \"D\"",
        "min_grade = \"S\"",
        "min_grade = \"A\"",
        "min_grade = \"B\"",
        "min_grade = \"C\"",
        "min_grade = \"D\"",
        "max_grade = \"S\"",
        "max_grade = \"A\"",
        "max_grade = \"B\"",
        "max_grade = \"C\"",
        "max_grade = \"D\"",
        "S级",
        "A级",
        "B级",
        "C级",
        "D级",
        "S品",
        "A品",
        "B品",
        "C品",
        "D品",
        "c = { min =",
        "s = { min =",
    ];

    let mut checked = 0usize;
    for entry in std::fs::read_dir(&data_dir).expect("read data dir") {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("toml") {
            continue;
        }
        let fname = path.file_name().unwrap().to_string_lossy().to_string();
        let content = std::fs::read_to_string(&path).unwrap();
        checked += 1;
        for pat in forbidden_literals {
            assert!(
                !content.contains(pat),
                "TOML data file '{fname}' still contains legacy grade literal '{pat}'"
            );
        }
    }
    assert!(checked >= 10, "expected >= 10 embedded TOML data tables, got {checked}");
}

#[test]
fn all_32_pet_archetypes_define_explicit_5_tier_tiangan_aptitude_bands() {
    let data = GameData::load_embedded().expect("load embedded GameData");
    assert!(data.pets.archetypes.len() >= 32);
    for pet in &data.pets.archetypes {
        let wu = pet
            .aptitude_ranges
            .wu
            .unwrap_or_else(|| panic!("pet '{}' missing explicit wu aptitude range", pet.id));
        let ding = pet.aptitude_ranges.ding;
        let bing = pet.aptitude_ranges.bing;
        let yi = pet.aptitude_ranges.yi;
        let jia = pet.aptitude_ranges.jia;
        assert!(wu.max < ding.min, "pet '{}' wu/ding overlap", pet.id);
        assert!(ding.max < bing.min, "pet '{}' ding/bing overlap", pet.id);
        assert!(bing.max < yi.min, "pet '{}' bing/yi overlap", pet.id);
        assert!(yi.max < jia.min, "pet '{}' yi/jia overlap", pet.id);
    }
}
