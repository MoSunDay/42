//! Verifies unified XianTier NPC role/label classification, `OpenDialogue` packet routing
//! across all 7 dialogue challenge kinds, and challenge map NPC markers (`M01`/`B01`/`B02`).

use std::path::PathBuf;

use game_client::ui::challenge_tier_state::{
    build_open_dialogue_msg, classify_npc_challenge_kind, default_dialogue_map_for_kind,
};
use game_data::DialogueChallengeKind;
use shared_proto::{ChallengeTierCommand, ClientMsg};

#[test]
fn npc_classifier_routes_all_seven_challenge_kinds_and_preserves_utility_npcs() {
    let challenge_cases = [
        ("二十八宿·星宿真君", "B01", DialogueChallengeKind::StarMansion),
        ("东方青龙七宿碑", "B01", DialogueChallengeKind::StarMansion),
        ("太极六十四卦尊", "B02", DialogueChallengeKind::HexagramTrial),
        ("先天阳卦石碑", "B02", DialogueChallengeKind::HexagramTrial),
        ("五岳问道·接引真君", "M01", DialogueChallengeKind::FivePeaksPurge),
        ("太虚秘境·守镜灵尊", "M01", DialogueChallengeKind::TaixuLabyrinth),
        ("九重问道塔·守塔道人", "M01", DialogueChallengeKind::NineHeavensTower),
        ("问道演武·论道执事", "M01", DialogueChallengeKind::DaoSparring),
        ("万灵栖境·整点护灵使", "L01", DialogueChallengeKind::PetRealmHourlyBoss),
    ];
    for (label, map_id, expected) in challenge_cases {
        assert_eq!(
            classify_npc_challenge_kind(label, map_id),
            Some(expected),
            "NPC '{label}' on '{map_id}' must map to {expected:?}"
        );
    }

    // Utility NPCs must NEVER be hijacked into challenge dialogue
    for (label, map_id) in [
        ("太上师尊（道途指点）", "M01"),
        ("长安锻造铁匠（强化/潜能）", "M01"),
        ("天京钱庄掌柜（A+交易行）", "M01"),
        ("仙盟帮战接引使", "M01"),
        ("灵兽阁掌事", "M01"),
    ] {
        assert_eq!(
            classify_npc_challenge_kind(label, map_id),
            None,
            "utility NPC '{label}' must stay on non-challenge route"
        );
    }
}

#[test]
fn open_dialogue_builder_resolves_legal_maps_for_all_seven_kinds() {
    for kind in DialogueChallengeKind::all() {
        let map_id = default_dialogue_map_for_kind(kind, "M01");
        let msg = build_open_dialogue_msg(kind, "M01", Some(42), Some(1));
        assert!(matches!(
            msg,
            ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
                kind: k,
                map_id: ref mid,
                spawn_id: Some(42),
                floor: Some(1),
            }) if k == kind && *mid == map_id
        ));
    }
    assert_eq!(default_dialogue_map_for_kind(DialogueChallengeKind::HexagramTrial, "M01"), "B02");
    assert_eq!(default_dialogue_map_for_kind(DialogueChallengeKind::HexagramTrial, "M08"), "M08");
    assert_eq!(default_dialogue_map_for_kind(DialogueChallengeKind::StarMansion, "M01"), "B01");
    assert_eq!(default_dialogue_map_for_kind(DialogueChallengeKind::StarMansion, "M06"), "M06");
    assert_eq!(default_dialogue_map_for_kind(DialogueChallengeKind::PetRealmHourlyBoss, "M01"), "L01");
}

#[test]
fn m01_b01_b02_map_json_markers_include_valid_challenge_npcs() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let checks = [
        ("assets/maps/map_changan_city.json", "M01", "问道演武·论道执事", DialogueChallengeKind::DaoSparring),
        ("assets/maps/map_changan_city.json", "M01", "五岳问道·接引真君", DialogueChallengeKind::FivePeaksPurge),
        ("assets/maps_ext/map_star_mansion_observatory.json", "B01", "二十八宿·星宿真君", DialogueChallengeKind::StarMansion),
        ("assets/maps_ext/map_hexagram_sovereign_domain.json", "B02", "太极六十四卦尊", DialogueChallengeKind::HexagramTrial),
    ];
    for (rel, map_id, expected_lbl, expected_kind) in checks {
        let raw = std::fs::read_to_string(root.join(rel)).expect("read map json");
        let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid map json");
        let markers = parsed["markers"].as_array().expect("markers array");
        let found = markers
            .iter()
            .find(|m| m["label"].as_str() == Some(expected_lbl))
            .unwrap_or_else(|| panic!("missing marker '{expected_lbl}' in {rel}"));
        assert!(found["npc_role"].as_str().is_some(), "marker '{expected_lbl}' must declare npc_role");
        assert_eq!(classify_npc_challenge_kind(expected_lbl, map_id), Some(expected_kind));
    }
}
