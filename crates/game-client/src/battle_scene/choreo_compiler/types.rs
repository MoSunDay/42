//! Pure algebraic data types for compiled semantic battle choreography sequences.

use shared_proto::{BattleEvent, UnitRef};

/// High-level semantic archetype of one unit's complete turn action or turn boundary beat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionSequenceKind {
    TurnBanner {
        turn: u16,
    },
    MeleeSingle {
        actor: UnitRef,
        target: UnitRef,
        is_basic_attack: bool,
        skill_id: Option<String>,
    },
    MeleeMultiHit {
        actor: UnitRef,
        target: UnitRef,
        skill_id: Option<String>,
        hit_count: u8,
    },
    SingleSpellOrSeal {
        actor: UnitRef,
        target: Option<UnitRef>,
        skill_id: String,
        is_seal: bool,
    },
    AoeWaveSpell {
        actor: UnitRef,
        skill_id: String,
        is_support: bool,
        has_magic_combo: bool,
    },
    TacticalArtifact {
        actor: UnitRef,
        artifact_id: String,
        pvp_charge_consumed: bool,
    },
    SummonOrMedicine {
        actor: UnitRef,
        is_summon: bool,
        item_id: String,
    },
    ActionBlocked {
        actor: UnitRef,
        reason: String,
    },
    /// Crisp defensive shield raise or PVE turnaround smoke-puff retreat sequence.
    StanceOrRetreat {
        actor: UnitRef,
        is_retreat: bool,
    },
    EndOfTurnGroup {
        turn: Option<u16>,
        battle_finished: bool,
    },
}

/// Causal sub-reaction attached to an `ImpactBeat` so animation phases align with game logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReactionKind {
    ProtectorShare,
    ShieldOrResource,
    StatusChange,
    SurvivedFatal,
    BlessedRevive,
    Defeated,
    LifestealHeal,
    ThornsOrCounter,
}

/// One grouped causal reaction chain on a specific subject unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionSubBeat {
    pub kind: ReactionKind,
    pub subject: UnitRef,
    pub events: Vec<BattleEvent>,
}

/// One discrete strike or wave target impact inside an `ActionSequence`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImpactBeat {
    pub target: UnitRef,
    pub strike_index: u8,
    pub wave_index: u8,
    pub is_magic_combo_wave: bool,
    pub protector: Option<UnitRef>,
    pub primary_events: Vec<BattleEvent>,
    pub reactions: Vec<ReactionSubBeat>,
}

/// Compiled semantic action packet preserving 100% of underlying `BattleEvent`s in causal order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionSequence {
    pub seq_index: usize,
    pub kind: ActionSequenceKind,
    pub actor: Option<UnitRef>,
    pub preamble_events: Vec<BattleEvent>,
    pub impact_beats: Vec<ImpactBeat>,
    pub trailing_events: Vec<BattleEvent>,
}

/// Flatten all compiled `ActionSequence` packets back into event references for zero-loss auditing.
pub fn flatten_sequence_events(sequences: &[ActionSequence]) -> Vec<&BattleEvent> {
    let mut out = Vec::new();
    for seq in sequences {
        out.extend(seq.preamble_events.iter());
        for beat in &seq.impact_beats {
            out.extend(beat.primary_events.iter());
            for react in &beat.reactions {
                out.extend(react.events.iter());
            }
        }
        out.extend(seq.trailing_events.iter());
    }
    out
}
