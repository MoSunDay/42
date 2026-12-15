//! Platform-neutral (Native + WASM) Equipment, Gem 6->7 Potential Activation,
//! S-Grade Taixu Spirit Anchor Jade Renewal, Enlightenment 2/4/6 Resonance,
//! 10-Slot Artifact Same-Template Recharge Workbench, and Fixed 6-Point Tactical Route Builder.

use std::collections::BTreeMap;

use game_data::{EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade, WeaponType};
use shared_proto::{
    ArtifactSlotSnapshot, CharSnapshot, ClientMsg, EquipSnapshot, TalentAllocation,
};

use super::growth_xianequip::{format_xianequip_fixed_stat_summary, BurnWarningModal};

/// Canonical high-risk warning text shown before unlocking Lv7~10 Potential gems.
pub const POTENTIAL_RISK_WARNING_TEXT: &str =
    "激活后解锁 7~10 级宝石与高额潜能属性，但本次帮战结束后将自动销毁，仅「太虚定灵玉」可顺延";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrowthTab {
    EquipmentAndGems,
    ForgeWorkshop,
    Enlightenment,
    ArtifactRecharge,
    TalentRoutes,
}

/// Visual & stat-percentile card for any equipped or bag equipment piece.
#[derive(Debug, Clone)]
pub struct EquipCardView {
    pub item_id: u64,
    pub slot: EquipSlot,
    pub slot_name: String,
    pub name: String,
    pub appearance_id: String,
    pub appearance_name: String,
    pub style_tag: String,
    pub identified: bool,
    pub guaranteed_min_grade: Option<Grade>,
    pub grade: Grade,
    pub equipped: bool,
    pub tradable: bool,
    /// Procedural `xianforge` 9-Slice frame key (`ui:frame_grade_wu..jia.png` or `ui:frame_potential_ignited.png`).
    pub frame_atlas_key: &'static str,
    pub trade_badge_key: &'static str,
    pub primary_value: u32,
    pub primary_range: (u32, u32),
    pub primary_percentile: u8,
    pub secondary_value: u32,
    pub secondary_range: (u32, u32),
    pub secondary_percentile: u8,
    pub gem_kind: Option<GemKind>,
    pub gem_level: u8,
    pub potential_active: bool,
    pub extension_charges: u32,
    pub burn_active: bool,
    pub burn_renewal_charges: u32,
    pub enlightenment_label: Option<String>,
    /// Canonical zero-level fixed-tier appearance identity line.
    pub fixed_stat_summary: String,
    /// Status badge showing safe Lv0~6, burning +10% or stacked renewal charges.
    pub lifecycle_badge: String,
}

/// 2 / 4 / 6 piece enlightenment school resonance view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnlightenmentResonanceView {
    pub school: EnlightenmentSchool,
    pub school_name: String,
    pub equipped_pieces: u8,
    pub active_tiers: Vec<(u8, String)>,
}

/// Mandatory risk-acknowledgement modal guarding Lv6->7 potential activation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PotentialWarningModal {
    pub equip_id: u64,
    pub equip_name: String,
    pub triggered_by_lv7_attempt: bool,
    pub guidance_banner: String,
    pub warning_text: String,
    pub risk_acknowledged: bool,
}

/// Matching bag artifact eligible to be sacrificed to recharge an equipped artifact slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RechargeSacrificeOption {
    pub sacrifice_item_id: u64,
    pub artifact_id: String,
    pub name: String,
    pub grade: Grade,
    pub charge_gain: u16,
    pub tradable: bool,
}

/// Interactive view of one 6-point tactical route specialization node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TalentNodeView {
    pub talent_id: String,
    pub name: String,
    pub branch: String,
    pub description: String,
    pub current_rank: u8,
    pub max_rank: u8,
    pub blocked_by_exclusive: Option<String>,
    pub can_increment: bool,
    pub can_decrement: bool,
}

/// Full client-side Growth / Forge / Recharge / Specialization state controller.
pub struct GrowthPanelState {
    pub data: GameData,
    pub char_snap: Option<CharSnapshot>,
    pub active_tab: GrowthTab,
    pub selected_equip_id: Option<u64>,
    pub selected_gem_kind: GemKind,
    pub selected_gem_level: u8,
    pub selected_enlighten_school: EnlightenmentSchool,
    pub selected_enlighten_grade: Grade,
    pub selected_artifact_slot: u8,
    pub craft_slot_filter: Option<EquipSlot>,
    pub craft_weapon_filter: Option<WeaponType>,
    pub craft_search: String,
    pub potential_modal: Option<PotentialWarningModal>,
    pub burn_modal: Option<BurnWarningModal>,
    pub talent_draft: BTreeMap<String, u8>,
    pub feedback_banner: String,
}

impl GrowthPanelState {
    pub fn new(data: GameData) -> Self {
        Self {
            data,
            char_snap: None,
            active_tab: GrowthTab::EquipmentAndGems,
            selected_equip_id: None,
            selected_gem_kind: GemKind::Chiyang,
            selected_gem_level: 1,
            selected_enlighten_school: EnlightenmentSchool::Yanyang,
            selected_enlighten_grade: Grade::Yi,
            selected_artifact_slot: 0,
            craft_slot_filter: None,
            craft_weapon_filter: None,
            craft_search: String::new(),
            potential_modal: None,
            burn_modal: None,
            talent_draft: BTreeMap::new(),
            feedback_banner: String::new(),
        }
    }

    /// Synchronize authoritative `CharSnapshot` into the growth panel & refresh talent draft.
    pub fn sync_char(&mut self, snap: CharSnapshot) {
        if self.selected_equip_id.is_none()
            || !snap
                .equipment
                .iter()
                .any(|e| Some(e.item_id) == self.selected_equip_id)
        {
            self.selected_equip_id = snap
                .equipment
                .iter()
                .find(|e| e.equipped)
                .or_else(|| snap.equipment.first())
                .map(|e| e.item_id);
        }
        self.talent_draft.clear();
        for t in &snap.talents {
            if t.rank > 0 {
                self.talent_draft.insert(t.talent_id.clone(), t.rank);
            }
        }
        self.char_snap = Some(snap);
    }

    pub fn spirit_anchor_jade_count(&self) -> u32 {
        self.char_snap
            .as_ref()
            .map(|c| c.spirit_anchor_jades)
            .unwrap_or(0)
    }

    pub fn equipped_cards(&self) -> Vec<EquipCardView> {
        let Some(ch) = &self.char_snap else {
            return Vec::new();
        };
        ch.equipment
            .iter()
            .filter(|e| e.equipped)
            .map(|e| self.build_equip_card(e))
            .collect()
    }

    pub fn bag_equip_cards(&self) -> Vec<EquipCardView> {
        let Some(ch) = &self.char_snap else {
            return Vec::new();
        };
        ch.equipment
            .iter()
            .filter(|e| !e.equipped)
            .map(|e| self.build_equip_card(e))
            .collect()
    }

    pub fn selected_equip(&self) -> Option<&EquipSnapshot> {
        let ch = self.char_snap.as_ref()?;
        let id = self.selected_equip_id?;
        ch.equipment.iter().find(|e| e.item_id == id)
    }

    pub fn selected_equip_card(&self) -> Option<EquipCardView> {
        self.selected_equip().map(|e| self.build_equip_card(e))
    }

    fn build_equip_card(&self, eq: &EquipSnapshot) -> EquipCardView {
        let slot_spec = self.data.equipment.slots.iter().find(|s| s.slot == eq.slot);
        let slot_name = slot_spec
            .map(|s| s.name.clone())
            .unwrap_or_else(|| format!("{:?}", eq.slot));
        let (p_min, p_max) = slot_spec
            .map(|s| {
                let r = s.primary_ranges.for_grade(eq.grade);
                (r.min, r.max)
            })
            .unwrap_or((eq.primary_value, eq.primary_value));
        let (s_min, s_max) = slot_spec
            .map(|s| {
                let r = s.secondary_ranges.for_grade(eq.grade);
                (r.min, r.max)
            })
            .unwrap_or((eq.secondary_value, eq.secondary_value));

        let app_spec = self.data.equipment_appearance(&eq.appearance_id);
        let appearance_name = app_spec
            .map(|a| a.name.clone())
            .unwrap_or_else(|| eq.name.clone());
        let style_tag = app_spec
            .map(|a| a.style_tag.clone())
            .unwrap_or_else(|| "custom".to_string());
        let fixed_stat_summary = format_xianequip_fixed_stat_summary(
            &slot_name,
            eq.grade,
            eq.identified,
            eq.burn_active,
            &appearance_name,
        );
        let frame_atlas_key = if eq.potential_active || eq.burn_active {
            "ui:frame_potential_ignited.png"
        } else {
            grade_frame_key(eq.grade)
        };
        let trade_badge_key = if eq.tradable {
            "ui:badge_tradable_aplus.png"
        } else {
            "ui:badge_bound_cb.png"
        };
        let enlightenment_label = eq.enlightenment.as_ref().map(|enl| {
            let sname = self
                .data
                .enlightenment
                .schools
                .iter()
                .find(|s| s.school == enl.school)
                .map(|s| s.name.as_str())
                .unwrap_or("点化");
            format!("{sname}[{}] +{}", enl.grade.zh_title(), enl.value)
        });
        let lifecycle_badge = if !eq.identified {
            match eq.guaranteed_min_grade {
                Some(floor) => format!(
                    "[未鉴定｜祭炼保底≥{}] 打造胚子 · 点击鉴定揭示天干品阶",
                    floor.zh_title()
                ),
                None => "[未鉴定] 打造胚子 · 点击鉴定揭示天干品阶".to_string(),
            }
        } else if eq.burn_active {
            if eq.burn_renewal_charges > 0 {
                format!(
                    "[燃烧+10%] 生效中 · 续燃灵药已续 {} 期帮战（Lv{}/{}）",
                    eq.burn_renewal_charges,
                    eq.gem_level,
                    if eq.potential_active { 10 } else { 6 }
                )
            } else {
                "[燃烧+10%] 生效中 · 下次世界级帮战后枯萎！（需九转续燃灵药）".to_string()
            }
        } else if !eq.potential_active {
            format!("安全态（无等级定值 · 宝石 Lv{}/6，永不销毁）", eq.gem_level)
        } else if eq.extension_charges > 0 {
            format!(
                "[潜能] 燃烧中 · 太虚定灵玉已顺延 {} 次帮战（Lv{}/10）",
                eq.extension_charges, eq.gem_level
            )
        } else {
            format!(
                "[潜能] 燃烧中 · 本次帮战结束将销毁！（Lv{}/10）",
                eq.gem_level
            )
        };

        EquipCardView {
            item_id: eq.item_id,
            slot: eq.slot,
            slot_name,
            name: eq.name.clone(),
            appearance_id: eq.appearance_id.clone(),
            appearance_name,
            style_tag,
            identified: eq.identified,
            guaranteed_min_grade: eq.guaranteed_min_grade,
            grade: eq.grade,
            equipped: eq.equipped,
            tradable: eq.tradable,
            frame_atlas_key,
            trade_badge_key,
            primary_value: eq.primary_value,
            primary_range: (p_min, p_max),
            primary_percentile: range_percentile(eq.primary_value, p_min, p_max),
            secondary_value: eq.secondary_value,
            secondary_range: (s_min, s_max),
            secondary_percentile: range_percentile(eq.secondary_value, s_min, s_max),
            gem_kind: eq.gem_kind,
            gem_level: eq.gem_level,
            potential_active: eq.potential_active,
            extension_charges: eq.extension_charges,
            burn_active: eq.burn_active,
            burn_renewal_charges: eq.burn_renewal_charges,
            enlightenment_label,
            fixed_stat_summary,
            lifecycle_badge,
        }
    }

    /// Summarize 2/4/6-piece enlightenment resonances across currently equipped gear.
    pub fn enlightenment_resonances(&self) -> Vec<EnlightenmentResonanceView> {
        let mut counts: BTreeMap<EnlightenmentSchool, u8> = BTreeMap::new();
        if let Some(ch) = &self.char_snap {
            for eq in ch.equipment.iter().filter(|e| e.equipped) {
                if let Some(enl) = &eq.enlightenment {
                    *counts.entry(enl.school).or_insert(0) += 1;
                }
            }
        }
        self.data
            .enlightenment
            .schools
            .iter()
            .map(|spec| {
                let n = counts.get(&spec.school).copied().unwrap_or(0);
                let active_tiers = spec
                    .resonances
                    .iter()
                    .filter(|r| n >= r.pieces)
                    .map(|r| (r.pieces, format!("{}件套 {:?} +{}", r.pieces, r.stat, r.bonus_value)))
                    .collect();
                EnlightenmentResonanceView {
                    school: spec.school,
                    school_name: spec.name.clone(),
                    equipped_pieces: n,
                    active_tiers,
                }
            })
            .collect()
    }

    /// Wear an equipment piece from bag (`ClientMsg::EquipItem`).
    pub fn request_equip_item(&mut self, item_id: u64) -> Result<ClientMsg, String> {
        let ch = self.char_snap.as_ref().ok_or("未加载角色数据")?;
        if !ch.equipment.iter().any(|e| e.item_id == item_id) {
            return Err("背包中未找到该装备".into());
        }
        self.selected_equip_id = Some(item_id);
        Ok(ClientMsg::EquipItem { item_id })
    }

    /// Attempt to socket a gem at `target_level`.
    /// If `target_level > 6` and equipment potential is NOT activated, opens the mandatory
    /// `PotentialWarningModal` guidance dialog instead of allowing an unsafe socket!
    pub fn request_socket_gem(
        &mut self,
        equip_id: u64,
        gem_kind: GemKind,
        target_level: u8,
    ) -> Result<ClientMsg, String> {
        let eq = self
            .char_snap
            .as_ref()
            .and_then(|c| c.equipment.iter().find(|e| e.item_id == equip_id))
            .ok_or("未找到目标装备")?
            .clone();

        if target_level > self.data.gems.max_safe_level && !eq.potential_active {
            self.potential_modal = Some(PotentialWarningModal {
                equip_id,
                equip_name: eq.name.clone(),
                triggered_by_lv7_attempt: true,
                guidance_banner: format!(
                    "未激活潜能不可镶嵌超过 {} 级宝石！请先确认并激活【{}】装备潜能",
                    self.data.gems.max_safe_level, eq.name
                ),
                warning_text: POTENTIAL_RISK_WARNING_TEXT.to_string(),
                risk_acknowledged: false,
            });
            self.feedback_banner = "已弹出 6→7 级潜能激活风险警示弹窗".into();
            return Err("未激活潜能不可镶嵌超过 6 级宝石，已弹出激活引导".into());
        }

        Ok(ClientMsg::SocketGem {
            equip_id,
            gem_kind,
            target_level,
        })
    }

    /// Explicitly open the high-risk Potential Activation modal for `equip_id`.
    pub fn open_potential_activation_modal(&mut self, equip_id: u64) -> Result<(), String> {
        let eq = self
            .char_snap
            .as_ref()
            .and_then(|c| c.equipment.iter().find(|e| e.item_id == equip_id))
            .ok_or("未找到目标装备")?;
        if eq.potential_active {
            return Err("该装备已激活潜能".into());
        }
        if eq.gem_level < self.data.gems.max_safe_level {
            return Err(format!(
                "需先镶嵌满 {} 级宝石后才可激活潜能（当前 Lv{}）",
                self.data.gems.max_safe_level, eq.gem_level
            ));
        }
        self.potential_modal = Some(PotentialWarningModal {
            equip_id,
            equip_name: eq.name.clone(),
            triggered_by_lv7_attempt: false,
            guidance_banner: format!("即将激活【{}】潜能（解锁 7~10 级宝石与潜能加成）", eq.name),
            warning_text: POTENTIAL_RISK_WARNING_TEXT.to_string(),
            risk_acknowledged: false,
        });
        Ok(())
    }

    /// Confirm the Potential Activation modal; strictly requires `risk_acknowledged == true`!
    pub fn confirm_potential_activation_modal(&mut self) -> Result<ClientMsg, String> {
        let modal = self
            .potential_modal
            .as_ref()
            .ok_or("当前没有待确认的潜能激活弹窗")?;
        if !modal.risk_acknowledged {
            return Err("请先勾选“我已知晓帮战后销毁风险”确认框".into());
        }
        let equip_id = modal.equip_id;
        self.potential_modal = None;
        self.feedback_banner = "已发送激活潜能指令…".into();
        Ok(ClientMsg::ActivatePotential {
            equip_id,
            confirmed: true,
        })
    }

    /// Consume 1 S-grade 「太虚定灵玉」 from bag to extend destruction by +1 guild war epoch (unlimited stacking).
    pub fn request_apply_spirit_anchor_jade(&mut self, equip_id: u64) -> Result<ClientMsg, String> {
        let ch = self.char_snap.as_ref().ok_or("未加载角色数据")?;
        let eq = ch
            .equipment
            .iter()
            .find(|e| e.item_id == equip_id)
            .ok_or("未找到目标装备")?;
        if !eq.potential_active {
            return Err("仅已激活潜能的装备可使用【太虚定灵玉】顺延销毁".into());
        }
        if ch.spirit_anchor_jades == 0 {
            return Err("背包中没有甲品【太虚定灵玉】".into());
        }
        self.feedback_banner = format!(
            "正在对【{}】使用太虚定灵玉续契（当前已顺延 {} 期）…",
            eq.name, eq.extension_charges
        );
        Ok(ClientMsg::ApplySpiritAnchorJade { equip_id })
    }

    /// Roll & apply an enlightenment school stone onto `equip_id`.
    pub fn request_enlighten(
        &mut self,
        equip_id: u64,
        school: EnlightenmentSchool,
        stone_grade: Grade,
    ) -> Result<ClientMsg, String> {
        let ch = self.char_snap.as_ref().ok_or("未加载角色数据")?;
        if !ch.equipment.iter().any(|e| e.item_id == equip_id) {
            return Err("未找到目标装备".into());
        }
        Ok(ClientMsg::EnlightenEquip {
            equip_id,
            school,
            stone_grade,
        })
    }

    /// Left-hand 10-slot equipped artifact array (`None` for empty slot).
    pub fn artifact_ten_slots(&self) -> [Option<&ArtifactSlotSnapshot>; 10] {
        let mut arr = [None; 10];
        if let Some(ch) = &self.char_snap {
            for art in &ch.artifacts {
                if let Some(s) = art.equipped_slot {
                    if (s as usize) < 10 {
                        arr[s as usize] = Some(art);
                    }
                }
            }
        }
        arr
    }

    /// Right-hand filter: strictly returns unequipped bag artifacts sharing the EXACT SAME `artifact_id`
    /// as the artifact equipped in `target_slot_idx`, with exact `+2/+3/+5/+8` charge gain!
    pub fn matching_recharge_sacrifices(&self, target_slot_idx: u8) -> Vec<RechargeSacrificeOption> {
        let Some(ch) = &self.char_snap else {
            return Vec::new();
        };
        let Some(target) = ch
            .artifacts
            .iter()
            .find(|a| a.equipped_slot == Some(target_slot_idx))
        else {
            return Vec::new();
        };
        let name = self
            .data
            .artifact(&target.artifact_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| target.artifact_id.clone());

        ch.artifacts
            .iter()
            .filter(|a| {
                a.equipped_slot.is_none()
                    && a.item_id != target.item_id
                    && a.artifact_id == target.artifact_id
            })
            .map(|a| RechargeSacrificeOption {
                sacrifice_item_id: a.item_id,
                artifact_id: a.artifact_id.clone(),
                name: name.clone(),
                grade: a.grade,
                charge_gain: self.data.artifacts.recharge_by_grade.for_grade(a.grade),
                tradable: a.tradable,
            })
            .collect()
    }

    pub fn request_equip_artifact(&self, item_id: u64, slot_idx: u8) -> Result<ClientMsg, String> {
        if usize::from(slot_idx) >= self.data.artifacts.max_equipped {
            return Err("法器槽位超出 10 槽上限".into());
        }
        Ok(ClientMsg::EquipArtifact { item_id, slot_idx })
    }

    pub fn request_recharge_artifact(
        &self,
        target_slot_idx: u8,
        sacrifice_item_id: u64,
    ) -> Result<ClientMsg, String> {
        let matches = self.matching_recharge_sacrifices(target_slot_idx);
        if !matches
            .iter()
            .any(|m| m.sacrifice_item_id == sacrifice_item_id)
        {
            return Err("仅支持消耗背包中同名未装备法器进行充能".into());
        }
        Ok(ClientMsg::RechargeArtifact {
            target_slot_idx,
            sacrifice_item_id,
        })
    }

    /// Fixed 6-point tactical route specialization views with mutually exclusive branch enforcement.
    pub fn talent_nodes(&self) -> Vec<TalentNodeView> {
        let Some(ch) = &self.char_snap else {
            return Vec::new();
        };
        let Some(cls) = self.data.class(ch.class_id) else {
            return Vec::new();
        };
        let used: u8 = self.talent_draft.values().copied().sum();
        let cap = self.data.classes.bonus_skill_points;

        cls.talents
            .iter()
            .map(|spec| {
                let cur = self.talent_draft.get(&spec.id).copied().unwrap_or(0);
                let blocked_by = spec.exclusive_with.iter().find_map(|other_id| {
                    if self.talent_draft.get(other_id).copied().unwrap_or(0) > 0 {
                        let oname = cls
                            .talents
                            .iter()
                            .find(|t| &t.id == other_id)
                            .map(|t| t.name.clone())
                            .unwrap_or_else(|| other_id.clone());
                        Some(oname)
                    } else {
                        None
                    }
                });
                let can_inc = blocked_by.is_none() && cur < spec.max_rank && used < cap;
                TalentNodeView {
                    talent_id: spec.id.clone(),
                    name: spec.name.clone(),
                    branch: spec.branch.clone(),
                    description: spec.description.clone(),
                    current_rank: cur,
                    max_rank: spec.max_rank,
                    blocked_by_exclusive: blocked_by,
                    can_increment: can_inc,
                    can_decrement: cur > 0,
                }
            })
            .collect()
    }

    pub fn draft_points_used(&self) -> u8 {
        self.talent_draft.values().copied().sum()
    }

    pub fn increment_talent(&mut self, talent_id: &str) -> Result<(), String> {
        let node = self
            .talent_nodes()
            .into_iter()
            .find(|n| n.talent_id == talent_id)
            .ok_or("未知专精节点")?;
        if let Some(ex) = node.blocked_by_exclusive {
            return Err(format!("与已选路线【{ex}】互斥，无法同时加点"));
        }
        if !node.can_increment {
            return Err("专精点数已满或该节点已达上限".into());
        }
        *self.talent_draft.entry(talent_id.to_string()).or_insert(0) += 1;
        Ok(())
    }

    pub fn decrement_talent(&mut self, talent_id: &str) {
        if let Some(v) = self.talent_draft.get_mut(talent_id) {
            if *v > 1 {
                *v -= 1;
            } else {
                self.talent_draft.remove(talent_id);
            }
        }
    }

    pub fn build_allocate_talents_msg(&self) -> ClientMsg {
        let allocations = self
            .talent_draft
            .iter()
            .filter(|(_, &r)| r > 0)
            .map(|(k, &rank)| TalentAllocation {
                talent_id: k.clone(),
                rank,
            })
            .collect();
        ClientMsg::AllocateTalents { allocations }
    }
}

pub fn grade_frame_key(grade: Grade) -> &'static str {
    match grade {
        Grade::Wu => "ui:frame_grade_wu.png",
        Grade::Ding => "ui:frame_grade_ding.png",
        Grade::Bing => "ui:frame_grade_bing.png",
        Grade::Yi => "ui:frame_grade_yi.png",
        Grade::Jia => "ui:frame_grade_jia.png",
    }
}

fn range_percentile(val: u32, min: u32, max: u32) -> u8 {
    if max <= min {
        return 100;
    }
    let clamped = val.clamp(min, max);
    (((clamped - min) as f32 / (max - min) as f32) * 100.0).round() as u8
}
