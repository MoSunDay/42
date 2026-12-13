//! Pure message classifiers mapping `ClientMsg` into anti-cheat domains, state actions & targets.

use shared_proto::{ActivityCommand, ClientMsg};
use xian_shield_server::{ActionDomain, PlayerStateAction};

pub fn classify_msg_domain(msg: &ClientMsg) -> ActionDomain {
    match msg {
        ClientMsg::Register { .. }
        | ClientMsg::Login { .. }
        | ClientMsg::ResumeSession { .. }
        | ClientMsg::CreateChar { .. }
        | ClientMsg::CreateWanderer { .. } => ActionDomain::Auth,
        ClientMsg::EnterMap { .. } | ClientMsg::MoveTo { .. } => ActionDomain::Move,
        ClientMsg::InitiatePvp { .. }
        | ClientMsg::SubmitTurnCommand { .. }
        | ClientMsg::SubmitTeamTurnCommands { .. }
        | ClientMsg::SetBattleCommandMark { .. }
        | ClientMsg::SetBattleDeputyCommander { .. } => ActionDomain::Combat,
        ClientMsg::MarketListItem { .. }
        | ClientMsg::MarketListStack { .. }
        | ClientMsg::MarketBuy { .. }
        | ClientMsg::MarketBuyQty { .. }
        | ClientMsg::MarketCancel { .. } => ActionDomain::Market,
        ClientMsg::CraftEquipment { .. }
        | ClientMsg::IdentifyEquipment { .. }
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
        | ClientMsg::ReleasePet { .. } => ActionDomain::PetOps,
        ClientMsg::Guild(_) | ClientMsg::Party(_) => ActionDomain::Social,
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
        ClientMsg::Activity(ActivityCommand::StartStarMansion { map_id, spawn_id }) => {
            Some(format!("star:{map_id}:{spawn_id}"))
        }
        ClientMsg::Activity(ActivityCommand::StartHexagramTrial { map_id, spawn_id }) => {
            Some(format!("hex:{map_id}:{spawn_id}"))
        }
        _ => None,
    }
}
