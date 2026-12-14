//! Pure-functional 仙坊代工委造 (Escrow Commission) state machine & 5% market tax split.
//!
//! Solves single-profession collaboration with zero scam / zero pet-theft risk:
//! - Strict unidirectional transitions: `Open -> Completed` (single-step atomic accept+execute)
//!   or `Open -> Cancelled` / `Open -> Expired` (100% escrow refund & pet unlock).
//! - Aligns fee tax with `economy_model.toml` (`market_tax_bps = 500`, 5% silver burned).

use serde::{Deserialize, Serialize};

use crate::error::LifeError;
use crate::ports::{
    required_profession_for_action, CommissionOrder, CommissionStatus, LifeActionKind, LifeProfile,
    LifeSkillKind,
};
use crate::profession::assert_can_execute;
use crate::spec::LifeSkillSpec;
use crate::BPS_SCALE;

const HOUR_MS: i64 = 3_600_000;

/// Exact integer split of a commission's service fee into burned market tax + net crafter payout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommissionFeeSplit {
    pub gross_fee_silver: u64,
    pub tax_burned_silver: u64,
    pub crafter_net_silver: u64,
}

/// Immutable input bundle validated before creating a new 仙坊代工委造 order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateCommissionCheck {
    pub client_char_id: u64,
    pub target_crafter_char_id: Option<u64>,
    pub profession: LifeSkillKind,
    pub action: LifeActionKind,
    pub fee_silver: u64,
    pub recipe_silver_cost: u64,
    pub vigor_cost: u32,
    pub available_client_silver: u64,
    pub now_ms: i64,
}

/// Deterministic validated escrow parameters produced by `validate_create_commission`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateCommissionPlan {
    pub fee_silver: u64,
    pub recipe_silver_cost: u64,
    pub total_escrow_silver: u64,
    pub expires_at_ms: i64,
    pub status: CommissionStatus,
}

/// Compute exact 5% market tax split (`tax + crafter_net == gross_fee_silver`).
pub const fn compute_commission_fee_split(
    fee_silver: u64,
    market_tax_bps: u32,
) -> CommissionFeeSplit {
    let clamped_bps = if market_tax_bps <= BPS_SCALE {
        market_tax_bps
    } else {
        BPS_SCALE
    };
    let tax = ((fee_silver as u128) * (clamped_bps as u128) / (BPS_SCALE as u128)) as u64;
    let net = fee_silver.saturating_sub(tax);
    CommissionFeeSplit {
        gross_fee_silver: fee_silver,
        tax_burned_silver: tax,
        crafter_net_silver: net,
    }
}

/// Validate creation of a new 仙坊代工委造 order and derive its escrow total & expiry timestamp.
pub fn validate_create_commission(
    spec: &LifeSkillSpec,
    req: &CreateCommissionCheck,
) -> Result<CreateCommissionPlan, LifeError> {
    if req.target_crafter_char_id == Some(req.client_char_id) {
        return Err(LifeError::SelfCommissionForbidden);
    }
    if req.profession != required_profession_for_action(req.action) {
        return Err(LifeError::InvalidInput(
            "委造动作与指定生活技能赛道不匹配".to_string(),
        ));
    }
    if req.vigor_cost == 0 {
        return Err(LifeError::InvalidInput("委造所需精力必须 > 0".to_string()));
    }
    if req.fee_silver < spec.commission.min_fee_silver {
        return Err(LifeError::InvalidInput(format!(
            "代工手续费不得低于 {} 银两",
            spec.commission.min_fee_silver
        )));
    }
    let total_escrow_silver = req
        .fee_silver
        .checked_add(req.recipe_silver_cost)
        .ok_or_else(|| LifeError::InvalidInput("托管银两总额溢出".to_string()))?;
    if req.available_client_silver < total_escrow_silver {
        return Err(LifeError::InsufficientSilver {
            required: total_escrow_silver,
            available: req.available_client_silver,
        });
    }
    let ttl_ms = i64::from(spec.commission.default_expire_hours).saturating_mul(HOUR_MS);
    let expires_at_ms = req.now_ms.saturating_add(ttl_ms);

    Ok(CreateCommissionPlan {
        fee_silver: req.fee_silver,
        recipe_silver_cost: req.recipe_silver_cost,
        total_escrow_silver,
        expires_at_ms,
        status: CommissionStatus::Open,
    })
}

/// Validate single-step atomic accept-and-execute (`Open -> Completed`) by a specialized crafter.
pub fn validate_accept_and_settle_commission(
    spec: &LifeSkillSpec,
    order: &CommissionOrder,
    crafter_profile: &LifeProfile,
    vigor_cost: u32,
    now_ms: i64,
) -> Result<CommissionFeeSplit, LifeError> {
    if order.status != CommissionStatus::Open {
        return Err(LifeError::InvalidCommissionState(format!(
            "委造单 #{} 状态为 {:?}，不可接单",
            order.commission_id, order.status
        )));
    }
    if now_ms >= order.expires_at_ms {
        return Err(LifeError::InvalidCommissionState(format!(
            "委造单 #{} 已超期失效",
            order.commission_id
        )));
    }
    if crafter_profile.char_id == order.client_char_id {
        return Err(LifeError::SelfCommissionForbidden);
    }
    if let Some(target_id) = order.target_crafter_char_id {
        if target_id != crafter_profile.char_id {
            return Err(LifeError::CommissionTargetMismatch);
        }
    }
    assert_can_execute(crafter_profile, order.profession)?;
    if crafter_profile.vigor.current_vigor < vigor_cost {
        return Err(LifeError::InsufficientVigor {
            required: vigor_cost,
            available: crafter_profile.vigor.current_vigor,
        });
    }
    Ok(compute_commission_fee_split(
        order.fee_silver,
        spec.commission.market_tax_bps,
    ))
}

/// Validate cancellation of an open order by its originating client (`Open -> Cancelled`).
pub fn validate_cancel_commission(
    order: &CommissionOrder,
    actor_char_id: u64,
) -> Result<CommissionStatus, LifeError> {
    if order.client_char_id != actor_char_id {
        return Err(LifeError::InvalidCommissionState(
            "仅委造发起人可撤销该订单".to_string(),
        ));
    }
    if order.status != CommissionStatus::Open {
        return Err(LifeError::InvalidCommissionState(format!(
            "委造单 #{} 当前状态为 {:?}，不可撤销",
            order.commission_id, order.status
        )));
    }
    Ok(CommissionStatus::Cancelled)
}

/// Pure predicate testing whether an open order is eligible for automatic expiry refund.
pub const fn is_commission_expired(order: &CommissionOrder, now_ms: i64) -> bool {
    matches!(order.status, CommissionStatus::Open) && now_ms >= order.expires_at_ms
}
