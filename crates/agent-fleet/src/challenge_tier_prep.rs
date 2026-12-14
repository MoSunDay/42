//! Pure-functional XianTier smart star selection for `agent-fleet` bots.
//!
//! Uses `xiantier::recommend_star_for_char` so starter / Wu-geared bots steadily farm
//! `1★ 戊-` / `2★ 戊` while full Jia / Burned-Jia guild-war veterans push `6★ 甲` / `7★ 甲+`.

use game_data::{ChallengeStar, DialogueChallengeKind};
use shared_proto::{ChallengeTierCommand, CharSnapshot, ClientMsg};

/// Choose the highest cost-effective `ChallengeStar` matched to a character's real gear/gems/burn/pets.
pub fn choose_agent_challenge_star(char_snap: &CharSnapshot) -> ChallengeStar {
    xiantier::recommend_star_for_char(char_snap)
}

/// Build an authoritative `ClientMsg::ChallengeTier(StartChallenge)` packet pinned to the agent's smart star.
pub fn build_smart_start_challenge_msg(
    kind: DialogueChallengeKind,
    char_snap: &CharSnapshot,
    map_id: impl Into<String>,
    spawn_id: Option<u64>,
    floor: Option<u8>,
) -> (ChallengeStar, ClientMsg) {
    let star = choose_agent_challenge_star(char_snap);
    let msg = ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
        kind,
        star: Some(star),
        map_id: map_id.into(),
        spawn_id,
        floor,
        interactive: false,
    });
    (star, msg)
}

/// Build an authoritative `ClientMsg::ChallengeTier(OpenDialogue)` packet to inspect live tier multipliers.
pub fn build_open_dialogue_msg(
    kind: DialogueChallengeKind,
    map_id: impl Into<String>,
    spawn_id: Option<u64>,
    floor: Option<u8>,
) -> ClientMsg {
    ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
        kind,
        map_id: map_id.into(),
        spawn_id,
        floor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_data::{ClassId, EquipSlot, Grade, PetRole};
    use shared_proto::{CombatStats, EquipSnapshot, ItemContainer, PetRatingBreakdown, PetSnapshot};

    fn make_char_snap(grade: Grade, gem_level: u8, burn_active: bool, potential_active: bool) -> CharSnapshot {
        let is_naked = gem_level == 0 && grade == Grade::Wu && !burn_active;
        let equipment: Vec<EquipSnapshot> = if is_naked {
            Vec::new()
        } else {
            EquipSlot::all()
                .into_iter()
                .enumerate()
                .map(|(i, slot)| EquipSnapshot {
                    item_id: 100 + i as u64,
                    item_def_id: String::new(),
                    slot,
                    name: format!("制式{slot:?}"),
                    grade,
                    appearance_id: String::new(),
                    identified: true,
                    primary_value: 200,
                    secondary_value: 100,
                    affixes: Vec::new(),
                    gem_kind: None,
                    gem_level,
                    potential_active,
                    activated_war_epoch: None,
                    extension_charges: 0,
                    burn_active,
                    burn_war_epoch: None,
                    burn_renewal_charges: 0,
                    burn_withered_epoch: None,
                    enlightenment: None,
                    tradable: false,
                    equipped: true,
                    container: ItemContainer::default(),
                    crafter_name: None,
                    crafter_badge: None,
                    guaranteed_min_grade: None,
                })
                .collect()
        };
        let stats = CombatStats {
            hp: 5000,
            mp: 1000,
            patk: 800,
            pdef: 600,
            matk: 400,
            mdef: 500,
            spd: 350,
            crit_pct: 15,
            seal_hit_pct: 10,
            seal_resist_pct: 10,
            heal_pct: 10,
        };
        let pets = if is_naked {
            Vec::new()
        } else {
            vec![PetSnapshot {
                pet_id: 1,
                archetype_id: "pet_jiuwei_fox".into(),
                name: "九尾仙狐".into(),
                role: PetRole::MagicFinisher,
                grade,
                aptitude: if grade == Grade::Jia { 1550 } else { 1100 },
                traits: Vec::new(),
                skills: vec!["s1".into(); if burn_active { 9 } else { 6 }],
                rating_score: if burn_active { 980 } else { 860 },
                rating_breakdown: PetRatingBreakdown::default(),
                generation: 1,
                burn_active,
                burn_war_epoch: None,
                stats,
                loadout_slot: Some(0),
                tradable: false,
            }]
        };
        CharSnapshot {
            char_id: 42,
            name: "测试道友".into(),
            class_id: ClassId::Tianjian,
            sect_chosen: true,
            hero_asset_id: "hero_sword_male".into(),
            appearance: Default::default(),
            unlocked_skills: Vec::new(),
            skill_points_total: 6,
            talents: Vec::new(),
            stats,
            map_id: "M01".into(),
            pos_x: 10,
            pos_y: 10,
            silver: 100_000,
            guild_id: None,
            guild_name: None,
            equipment,
            artifacts: Vec::new(),
            pets,
            gems: Vec::new(),
            medicines: Vec::new(),
            spirit_anchor_jades: 0,
            burn_renewal_elixirs: 0,
            crafting_materials: Vec::new(),
            pet_upgrade_pills: 0,
            pet_skill_books: Vec::new(),
            inventory: Default::default(),
            daily_quotas: Vec::new(),
            forge_sacrifice: Default::default(),
        }
    }

    #[test]
    fn agent_fleet_smart_star_tracks_starter_jia_and_burned_jia_loadouts() {
        let starter = make_char_snap(Grade::Wu, 0, false, false);
        let star_starter = choose_agent_challenge_star(&starter);
        assert!(
            matches!(star_starter, ChallengeStar::Star1WuMinus | ChallengeStar::Star2Wu),
            "naked/starter agent must safely pick 1★/2★, got {star_starter:?}"
        );

        let jia = make_char_snap(Grade::Jia, 6, false, false);
        let star_jia = choose_agent_challenge_star(&jia);
        assert_eq!(star_jia, ChallengeStar::Star6Jia, "full Jia agent should pick 6★ 甲");

        let jia_plus = make_char_snap(Grade::Jia, 10, true, true);
        let (star_jp, msg) = build_smart_start_challenge_msg(
            DialogueChallengeKind::StarMansion,
            &jia_plus,
            "M05",
            Some(0),
            None,
        );
        assert_eq!(star_jp, ChallengeStar::Star7JiaPlus, "burned Jia Lv10 agent should push 7★ 甲+");
        assert!(matches!(
            msg,
            ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
                kind: DialogueChallengeKind::StarMansion,
                star: Some(ChallengeStar::Star7JiaPlus),
                interactive: false,
                ..
            })
        ));
    }
}
