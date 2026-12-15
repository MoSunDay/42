//! XianEquip Level-Free Craft -> Identify -> Burn (+10% / World Guild War Withering) ->
//! Renewal Elixir & Unequip-to-Plain-Robe state helpers for `GrowthPanelState`.
//!
//! Separated into its own submodule so every UI file remains well within line-count caps.

use std::collections::BTreeMap;

use game_core::{
    is_equipment_snapshot_sacrifice_eligible, sacrifice_value_for_grade,
};
use game_data::{EquipSlot, Grade, WeaponType};
use shared_proto::{ClientMsg, EquipSnapshot, ForgeSacrificeSnapshot};

use super::growth_panel::GrowthPanelState;

/// Canonical warning text shown before igniting `+10%` Equipment Burn (`燃烧`).
pub const BURN_RISK_WARNING_TEXT: &str =
    "燃烧提升 +10% 装备基础属性，同样在世界级帮战结算后自动枯萎失效（装备保留），必须使用【九转续燃灵药】才可续期至下个世界级帮战！";

/// Mandatory confirmation modal guarding `+10%` Equipment Burn activation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BurnWarningModal {
    pub item_id: u64,
    pub equip_name: String,
    pub grade: Grade,
    pub warning_text: String,
    pub risk_acknowledged: bool,
}

/// Regional crafting material bag stock & drop source summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialStockView {
    pub material_id: String,
    pub name: String,
    pub owned_count: u32,
    pub source_maps: Vec<String>,
    pub source_activities: Vec<String>,
    pub description: String,
}

/// One material requirement line inside a craft recipe card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeIngredientView {
    pub material_id: String,
    pub material_name: String,
    pub required: u32,
    pub owned: u32,
}

/// Craftable 3D equipment appearance recipe card (all 36 Guofeng styles).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CraftRecipeView {
    pub appearance_id: String,
    pub slot: EquipSlot,
    pub slot_name: String,
    pub name: String,
    pub style_tag: String,
    pub set_name: String,
    pub weapon_type: Option<WeaponType>,
    pub description: String,
    pub craft_cost_silver: u64,
    pub ingredients: Vec<RecipeIngredientView>,
    pub can_craft: bool,
}

/// Pure helper formatting the canonical "Zero Level · Fixed Tier Stats · Appearance Identity" banner.
pub fn format_xianequip_fixed_stat_summary(
    slot_name: &str,
    grade: Grade,
    identified: bool,
    burn_active: bool,
    appearance_name: &str,
) -> String {
    if !identified {
        return format!(
            "未鉴定胚子 · 外观「{appearance_name}」· 鉴定后揭示天干五品与定值属性（无等级限制）"
        );
    }
    let burn_suffix = if burn_active {
        " · [燃烧生效 +10%]"
    } else {
        ""
    };
    format!(
        "无等级 · {}定值（同品{slot_name}属性完全一致，唯一差异为外观「{appearance_name}」）{burn_suffix}",
        grade.zh_title()
    )
}

impl GrowthPanelState {
    /// Current bag stock of `九转续燃灵药` (`burn_renewal_elixirs`).
    pub fn burn_renewal_elixir_count(&self) -> u32 {
        self.char_snap
            .as_ref()
            .map(|c| c.burn_renewal_elixirs)
            .unwrap_or(0)
    }

    /// Build regional crafting material bag stock views mapped to exact drop maps & activities.
    pub fn material_stock_views(&self) -> Vec<MaterialStockView> {
        let mut owned: BTreeMap<&str, u32> = BTreeMap::new();
        if let Some(ch) = &self.char_snap {
            for stack in &ch.crafting_materials {
                owned.insert(stack.material_id.as_str(), stack.count);
            }
        }
        self.data
            .equipment
            .crafting_materials
            .iter()
            .map(|m| MaterialStockView {
                material_id: m.id.clone(),
                name: m.name.clone(),
                owned_count: owned.get(m.id.as_str()).copied().unwrap_or(0),
                source_maps: m.source_maps.clone(),
                source_activities: m.source_activities.clone(),
                description: m.description.clone(),
            })
            .collect()
    }

    /// Build craftable 36-style appearance recipes, optionally filtered by equipment slot.
    pub fn craft_recipe_views(&self, slot_filter: Option<EquipSlot>) -> Vec<CraftRecipeView> {
        let mut owned: BTreeMap<&str, u32> = BTreeMap::new();
        let silver = self.char_snap.as_ref().map(|c| c.silver).unwrap_or(0);
        if let Some(ch) = &self.char_snap {
            for stack in &ch.crafting_materials {
                owned.insert(stack.material_id.as_str(), stack.count);
            }
        }
        let mat_names: BTreeMap<&str, &str> = self
            .data
            .equipment
            .crafting_materials
            .iter()
            .map(|m| (m.id.as_str(), m.name.as_str()))
            .collect();
        let craft_cost = self.data.equipment.craft_rules.craft_cost_silver;

        self.data
            .equipment_appearances
            .appearances
            .iter()
            .filter(|a| slot_filter.is_none_or(|s| s == a.slot))
            .map(|a| {
                let slot_name = self
                    .data
                    .equipment
                    .slots
                    .iter()
                    .find(|s| s.slot == a.slot)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| format!("{:?}", a.slot));
                let ingredients: Vec<RecipeIngredientView> = a
                    .required_materials
                    .iter()
                    .map(|req| RecipeIngredientView {
                        material_id: req.material_id.clone(),
                        material_name: mat_names
                            .get(req.material_id.as_str())
                            .copied()
                            .unwrap_or(req.material_id.as_str())
                            .to_string(),
                        required: req.count,
                        owned: owned.get(req.material_id.as_str()).copied().unwrap_or(0),
                    })
                    .collect();
                let mats_ok = ingredients.iter().all(|i| i.owned >= i.required);
                CraftRecipeView {
                    appearance_id: a.id.clone(),
                    slot: a.slot,
                    slot_name,
                    name: a.name.clone(),
                    style_tag: a.style_tag.clone(),
                    set_name: if a.set_name.is_empty() { a.style_tag.clone() } else { a.set_name.clone() },
                    weapon_type: a.weapon_type,
                    description: a.description.clone(),
                    craft_cost_silver: craft_cost,
                    ingredients,
                    can_craft: mats_ok && silver >= craft_cost,
                }
            })
            .collect()
    }

    /// Current character's persistent equipment forge sacrifice furnace pool (`打造祭炼池`).
    pub fn forge_sacrifice_snapshot(&self) -> ForgeSacrificeSnapshot {
        self.char_snap
            .as_ref()
            .map(|c| c.forge_sacrifice)
            .unwrap_or_default()
    }

    /// Collect bag equipment eligible for forge sacrifice (`丙 / 乙 / 甲`, identified, unequipped, non-burning).
    pub fn sacrifice_eligible_bag_equips(&self) -> Vec<EquipSnapshot> {
        let Some(ch) = &self.char_snap else {
            return Vec::new();
        };
        let mut out: Vec<EquipSnapshot> = ch
            .equipment
            .iter()
            .filter(|e| is_equipment_snapshot_sacrifice_eligible(e))
            .cloned()
            .collect();
        out.sort_by_key(|e| (e.grade.rank_index(), e.item_id));
        out
    }

    /// Sacrifice an identified `丙 / 乙 / 甲` bag equipment into the persistent forge sacrifice furnace.
    pub fn request_sacrifice_equipment_for_forge(
        &mut self,
        item_id: u64,
    ) -> Result<ClientMsg, String> {
        let Some(ch) = &self.char_snap else {
            return Err("角色数据尚未同步".into());
        };
        if ch.forge_sacrifice.sacrifice_value >= ch.forge_sacrifice.max_value.max(1) {
            return Err("祭炼炉已达满值（4甲 / 100），请先打造装备消耗本次祭炼".into());
        }
        let Some(eq) = ch.equipment.iter().find(|e| e.item_id == item_id) else {
            return Err("装备不存在".into());
        };
        if !is_equipment_snapshot_sacrifice_eligible(eq) {
            return Err("仅背包中未穿戴、未燃烧、未激活潜能的已鉴定丙/乙/甲品装备可投入祭炼".into());
        }
        let add_val = sacrifice_value_for_grade(eq.grade).unwrap_or(0);
        self.feedback_banner = format!("正在祭炼「{}」（+{} 祭炼值）…", eq.name, add_val);
        Ok(ClientMsg::SacrificeEquipmentForForge { item_id })
    }

    /// Craft an unidentified equipment blank of the chosen 3D appearance using regional materials.
    pub fn request_craft_equipment(&mut self, appearance_id: &str) -> Result<ClientMsg, String> {
        let Some(recipe) = self
            .craft_recipe_views(None)
            .into_iter()
            .find(|r| r.appearance_id == appearance_id)
        else {
            return Err(format!("未找到外观打造配方：{appearance_id}"));
        };
        if !recipe.can_craft {
            return Err("锻造材料或银两不足，请前往对应地图或挑战玩法收集材料".into());
        }
        let floor_tag = self
            .forge_sacrifice_snapshot()
            .guaranteed_min_grade
            .map(|g| format!("（祭炼保底≥{}）", g.zh_title()))
            .unwrap_or_default();
        self.feedback_banner = format!("正在打造「{}」未鉴定胚子{}…", recipe.name, floor_tag);
        Ok(ClientMsg::CraftEquipment {
            appearance_id: appearance_id.to_string(),
        })
    }

    /// Identify an unidentified equipment blank to reveal its 五品 grade & deterministic fixed stats.
    pub fn request_identify_equipment(&mut self, item_id: u64) -> Result<ClientMsg, String> {
        let Some(ch) = &self.char_snap else {
            return Err("角色数据尚未同步".into());
        };
        let Some(eq) = ch.equipment.iter().find(|e| e.item_id == item_id) else {
            return Err("装备不存在".into());
        };
        if eq.identified {
            return Err("该装备已完成鉴定".into());
        }
        self.feedback_banner = format!("正在鉴定「{}」品阶与定值属性…", eq.name);
        Ok(ClientMsg::IdentifyEquipment { item_id })
    }

    /// Unequip a single equipped slot (restoring underlying `素白中衣` on that body region!).
    pub fn request_unequip_slot(&mut self, slot: EquipSlot) -> Result<ClientMsg, String> {
        let Some(ch) = &self.char_snap else {
            return Err("角色数据尚未同步".into());
        };
        if !ch.equipment.iter().any(|e| e.equipped && e.slot == slot) {
            return Err("该部位当前未穿戴装备".into());
        }
        self.feedback_banner = format!("已卸下 {:?} 部位外装（恢复素白中衣对应部位）", slot);
        Ok(ClientMsg::UnequipItem { slot })
    }

    /// One-click strip ALL equipped outer slots back to the default plain white inner-robe (`素白中衣`).
    pub fn request_unequip_all_to_plain_robe(&mut self) -> Vec<ClientMsg> {
        let Some(ch) = &self.char_snap else {
            return Vec::new();
        };
        let slots: Vec<EquipSlot> = ch
            .equipment
            .iter()
            .filter(|e| e.equipped)
            .map(|e| e.slot)
            .collect();
        if slots.is_empty() {
            self.feedback_banner = "当前已处于「素白中衣」无外装素体状态".into();
        } else {
            self.feedback_banner = format!("一键脱衣：已卸下 {} 件外装，还原「素白中衣」3D 素体", slots.len());
        }
        slots
            .into_iter()
            .map(|slot| ClientMsg::UnequipItem { slot })
            .collect()
    }

    /// Open mandatory World Guild War withering warning modal before burning an equipment piece (+10%).
    pub fn open_burn_activation_modal(&mut self, item_id: u64) -> Result<(), String> {
        let Some(ch) = &self.char_snap else {
            return Err("角色数据尚未同步".into());
        };
        let Some(eq) = ch.equipment.iter().find(|e| e.item_id == item_id) else {
            return Err("装备不存在".into());
        };
        if !eq.identified {
            return Err("未鉴定胚子无法开启燃烧，请先鉴定".into());
        }
        if eq.burn_active {
            return Err("该装备当前已处于燃烧 (+10%) 状态".into());
        }
        self.burn_modal = Some(BurnWarningModal {
            item_id,
            equip_name: eq.name.clone(),
            grade: eq.grade,
            warning_text: BURN_RISK_WARNING_TEXT.to_string(),
            risk_acknowledged: false,
        });
        Ok(())
    }

    /// Submit `ClientMsg::BurnEquipment { item_id, confirmed: true }` strictly after checkbox ack.
    pub fn confirm_burn_activation(&mut self) -> Result<ClientMsg, String> {
        let Some(modal) = &self.burn_modal else {
            return Err("当前未打开装备燃烧确认窗".into());
        };
        if !modal.risk_acknowledged {
            return Err("请先勾选确认世界级帮战后燃烧枯萎风险".into());
        }
        let item_id = modal.item_id;
        let name = modal.equip_name.clone();
        self.burn_modal = None;
        self.feedback_banner = format!("[燃烧] 已点燃「{name}」燃烧状态（+10% 装备属性，帮战后枯萎）");
        Ok(ClientMsg::BurnEquipment {
            item_id,
            confirmed: true,
        })
    }

    /// Consume 1 `九转续燃灵药` to extend an active equipment burn into the next World Guild War.
    pub fn request_renew_equipment_burn(&mut self, item_id: u64) -> Result<ClientMsg, String> {
        let Some(ch) = &self.char_snap else {
            return Err("角色数据尚未同步".into());
        };
        let Some(eq) = ch.equipment.iter().find(|e| e.item_id == item_id) else {
            return Err("装备不存在".into());
        };
        if !eq.burn_active {
            return Err("该装备未处于燃烧状态，无需使用续燃灵药".into());
        }
        if ch.burn_renewal_elixirs == 0 {
            return Err("背包【九转续燃灵药】不足（可通过挑战玩法或帮战获取）".into());
        }
        self.feedback_banner = format!("[续燃] 已为「{}」注入【九转续燃灵药】，续期至下个世界级帮战！", eq.name);
        Ok(ClientMsg::RenewEquipmentBurn { item_id })
    }
}
