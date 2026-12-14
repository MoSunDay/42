//! Pure message classifiers mapping `ClientMsg` into anti-cheat domains, state actions & targets.

use game_data::{ChallengeStar, DialogueChallengeKind};
use shared_proto::{ActivityCommand, ChallengeTierCommand, ClientMsg, LifeCommand};
use xian_shield_server::{ActionDomain, PlayerStateAction};

pub fn classify_msg_domain(msg: &ClientMsg) -> ActionDomain {
    match msg {
        ClientMsg::Register { .. }
        | ClientMsg::Login { .. }
        | ClientMsg::ResumeSession { .. }
        | ClientMsg::IssueRememberToken { .. }
        | ClientMsg::LoginWithRememberToken { .. }
        | ClientMsg::RevokeRememberToken { .. }
        | ClientMsg::CreateChar { .. }
        | ClientMsg::CreateWanderer { .. } => ActionDomain::Auth,
        ClientMsg::EnterMap { .. } | ClientMsg::MoveTo { .. } => ActionDomain::Move,
        ClientMsg::InitiatePvp { .. }
        | ClientMsg::SubmitTurnCommand { .. }
        | ClientMsg::SubmitTeamTurnCommands { .. }
        | ClientMsg::SetBattleCommandMark { .. }
        | ClientMsg::SetBattleDeputyCommander { .. }
        | ClientMsg::EngagePetRealmSpawn { .. }
        | ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge { .. }) => ActionDomain::Combat,
        ClientMsg::MarketListItem { .. }
        | ClientMsg::MarketListStack { .. }
        | ClientMsg::MarketBuy { .. }
        | ClientMsg::MarketBuyQty { .. }
        | ClientMsg::MarketCancel { .. } => ActionDomain::Market,
        ClientMsg::CraftEquipment { .. }
        | ClientMsg::IdentifyEquipment { .. }
        | ClientMsg::SacrificeEquipmentForForge { .. }
        | ClientMsg::BurnEquipment { .. }
        | ClientMsg::RenewEquipmentBurn { .. }
        | ClientMsg::SynthGem { .. }
        | ClientMsg::SocketGem { .. }
        | ClientMsg::ActivatePotential { .. }
        | ClientMsg::ApplySpiritAnchorJade { .. }
        | ClientMsg::EnlightenEquip { .. }
        | ClientMsg::SalvageBoundItem { .. } => ActionDomain::CraftForge,
        ClientMsg::FusePets { .. }
        | ClientMsg::WashPetAptitude { .. }
        | ClientMsg::UsePetUpgradePill { .. }
        | ClientMsg::LearnPetBook { .. }
        | ClientMsg::IgnitePetBurn { .. }
        | ClientMsg::ReleasePet { .. }
        | ClientMsg::UsePetLureIncense => ActionDomain::PetOps,
        ClientMsg::Guild(_) | ClientMsg::Party(_) | ClientMsg::Guide(_) | ClientMsg::SendChat { .. } => ActionDomain::Social,
        ClientMsg::Life(
            LifeCommand::QueryProfile
            | LifeCommand::QueryLeaderboard { .. }
            | LifeCommand::QueryCommissions { .. },
        ) => ActionDomain::Query,
        ClientMsg::Life(
            LifeCommand::ExecuteTameLearnBook { .. } | LifeCommand::ExecuteTameFusePets { .. },
        ) => ActionDomain::PetOps,
        ClientMsg::Life(_) => ActionDomain::CraftForge,
        _ => ActionDomain::Query,
    }
}

pub fn classify_state_action(msg: &ClientMsg) -> Option<PlayerStateAction> {
    match msg {
        ClientMsg::MoveTo { .. } => Some(PlayerStateAction::WorldMove),
        ClientMsg::MarketListItem { .. }
        | ClientMsg::MarketListStack { .. }
        | ClientMsg::MarketBuy { .. }
        | ClientMsg::MarketBuyQty { .. } => Some(PlayerStateAction::MarketMutate),
        ClientMsg::SubmitTurnCommand { .. } | ClientMsg::SubmitTeamTurnCommands { .. } => {
            Some(PlayerStateAction::BattleTurnSubmit)
        }
        ClientMsg::InitiatePvp { .. } => Some(PlayerStateAction::InitiateWildPvp),
        _ => None,
    }
}

pub fn classify_contention_target(msg: &ClientMsg) -> Option<String> {
    match msg {
        ClientMsg::MarketBuy { listing_id } | ClientMsg::MarketBuyQty { listing_id, .. } => {
            Some(format!("market:{listing_id}"))
        }
        ClientMsg::Life(LifeCommand::AcceptCommission { commission_id }) => {
            Some(format!("life_comm:{commission_id}"))
        }
        ClientMsg::Activity(ActivityCommand::StartStarMansion { map_id, spawn_id }) => {
            Some(format!("star:{map_id}:{spawn_id}"))
        }
        ClientMsg::Activity(ActivityCommand::StartHexagramTrial { map_id, spawn_id }) => {
            Some(format!("hex:{map_id}:{spawn_id}"))
        }
        ClientMsg::EngagePetRealmSpawn { spawn_id } => {
            Some(format!("pet_realm_spawn:{spawn_id}"))
        }
        ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
            kind: DialogueChallengeKind::StarMansion,
            map_id,
            spawn_id,
            ..
        }) => Some(format!("star:{map_id}:{}", spawn_id.unwrap_or(0))),
        ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
            kind: DialogueChallengeKind::HexagramTrial,
            map_id,
            spawn_id,
            ..
        }) => Some(format!("hex:{map_id}:{}", spawn_id.unwrap_or(0))),
        ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
            kind: DialogueChallengeKind::PetRealmHourlyBoss,
            spawn_id: Some(sid),
            ..
        }) => Some(format!("pet_realm_spawn:{sid}")),
        _ => None,
    }
}

/// Extract target commission ID when the message attempts to accept a 仙坊代工 commission.
pub fn classify_life_commission_accept(msg: &ClientMsg) -> Option<u64> {
    match msg {
        ClientMsg::Life(LifeCommand::AcceptCommission { commission_id }) => Some(*commission_id),
        _ => None,
    }
}

/// Extract life-skill craft action label for burst & low-entropy macro cadence protection.
pub fn classify_life_craft_action(msg: &ClientMsg) -> Option<&'static str> {
    match msg {
        ClientMsg::Life(LifeCommand::ExecuteForgeEquip { .. }) => Some("forge_equip"),
        ClientMsg::Life(LifeCommand::ExecuteBrewMedicine { .. }) => Some("brew_medicine"),
        ClientMsg::Life(LifeCommand::ExecuteCraftArtifact { .. }) => Some("craft_artifact"),
        ClientMsg::Life(LifeCommand::ExecuteRefineEssence { .. }) => Some("refine_essence"),
        ClientMsg::Life(LifeCommand::ExecuteTameLearnBook { .. }) => Some("tame_book"),
        ClientMsg::Life(LifeCommand::ExecuteTameFusePets { .. }) => Some("tame_fuse"),
        ClientMsg::Life(LifeCommand::CraftVigorTalisman { .. }) => Some("craft_talisman"),
        _ => None,
    }
}

/// Structured behavioral tag extracted for XianTier dialogue & star-challenge anti-cheat tracking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChallengeTierAnticheatTag {
    OpenChallengeDialogue {
        kind: DialogueChallengeKind,
        map_id: String,
    },
    StartChallenge {
        kind: DialogueChallengeKind,
        star: Option<ChallengeStar>,
        map_id: String,
        interactive: bool,
    },
    QueryStarRecords,
}

/// Extract XianTier dialogue/challenge behavioral tag (including explicit `star` dimension).
pub fn classify_challenge_tier_action(msg: &ClientMsg) -> Option<ChallengeTierAnticheatTag> {
    match msg {
        ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue { kind, map_id, .. }) => {
            Some(ChallengeTierAnticheatTag::OpenChallengeDialogue {
                kind: *kind,
                map_id: map_id.clone(),
            })
        }
        ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
            kind,
            star,
            map_id,
            interactive,
            ..
        }) => Some(ChallengeTierAnticheatTag::StartChallenge {
            kind: *kind,
            star: *star,
            map_id: map_id.clone(),
            interactive: *interactive,
        }),
        ClientMsg::ChallengeTier(ChallengeTierCommand::QueryStarRecords) => {
            Some(ChallengeTierAnticheatTag::QueryStarRecords)
        }
        ClientMsg::Activity(ActivityCommand::StartStarMansion { map_id, .. }) => {
            Some(ChallengeTierAnticheatTag::StartChallenge {
                kind: DialogueChallengeKind::StarMansion,
                star: None,
                map_id: map_id.clone(),
                interactive: false,
            })
        }
        ClientMsg::Activity(ActivityCommand::StartHexagramTrial { map_id, .. }) => {
            Some(ChallengeTierAnticheatTag::StartChallenge {
                kind: DialogueChallengeKind::HexagramTrial,
                star: None,
                map_id: map_id.clone(),
                interactive: false,
            })
        }
        ClientMsg::Activity(ActivityCommand::EnterFivePeaks) => {
            Some(ChallengeTierAnticheatTag::StartChallenge {
                kind: DialogueChallengeKind::FivePeaksPurge,
                star: None,
                map_id: "M01".into(),
                interactive: false,
            })
        }
        ClientMsg::Activity(ActivityCommand::EnterTaixuLabyrinth) => {
            Some(ChallengeTierAnticheatTag::StartChallenge {
                kind: DialogueChallengeKind::TaixuLabyrinth,
                star: None,
                map_id: "M01".into(),
                interactive: false,
            })
        }
        ClientMsg::Activity(ActivityCommand::EnterNineHeavensTower { .. }) => {
            Some(ChallengeTierAnticheatTag::StartChallenge {
                kind: DialogueChallengeKind::NineHeavensTower,
                star: None,
                map_id: "M01".into(),
                interactive: false,
            })
        }
        ClientMsg::Activity(ActivityCommand::StartDaoSparring) => {
            Some(ChallengeTierAnticheatTag::StartChallenge {
                kind: DialogueChallengeKind::DaoSparring,
                star: None,
                map_id: "M01".into(),
                interactive: false,
            })
        }
        _ => None,
    }
}
