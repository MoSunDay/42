//! Strongly-typed schema for per-daily-activity guidance & right-side auto-navigation
//! (`crates/game-data/data/daily_guides.toml`).

use serde::{Deserialize, Serialize};

/// Action executed automatically once the player arrives at a daily guide destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DailyArrivalAction {
    #[default]
    TalkGuideNpc,
    OpenChallengeDialogue,
    StartSpiritConvoy,
}

/// One concise executable step inside a daily activity's playbook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyGuideStepSpec {
    pub title: String,
    pub detail: String,
}

/// Complete declarative guide for one of the 7 daily activities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyGuideSpec {
    pub activity_id: String,
    pub tagline: String,
    pub guide_npc_id: String,
    pub target_map_id: String,
    pub target_x: u16,
    pub target_y: u16,
    pub nav_label: String,
    #[serde(default)]
    pub arrival_action: DailyArrivalAction,
    pub reward_tags: Vec<String>,
    pub party_tip: String,
    pub mechanic_tip: String,
    pub steps: Vec<DailyGuideStepSpec>,
}

/// Collection of all daily activity guides embedded into `GameData`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DailyGuideCatalog {
    #[serde(default)]
    pub guides: Vec<DailyGuideSpec>,
}

impl DailyGuideCatalog {
    pub fn by_activity_id(&self, activity_id: &str) -> Option<&DailyGuideSpec> {
        self.guides.iter().find(|g| g.activity_id == activity_id)
    }
}
