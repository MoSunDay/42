//! Platform-neutral (Native + WASM) Pet System v2 Growth Workbench state & view builders.

use game_core::{
    evaluate_pet_rating, list_upgradable_low_skills, preview_fusion, PetFusionPreview, PetInstance,
    FUSION_SILVER_COST, MAX_PET_SKILLS,
};
use game_data::{GameData, Grade, PetRole, PetSkillTier, PetSkillTrigger};
use shared_proto::{
    CharSnapshot, ClientMsg, CombatStats, MedicineStack, PetBookStack, PetRatingBreakdown,
    PetSnapshot, ServerMsg,
};

pub const PET_BURN_CONFIRM_TEXT: &str =
    "燃魂后 7 维基础属性全面 +10%，且绑定锁定（严禁交易/合宠/洗炼/放生），本次世界级帮战结算后该灵兽将永久消失！";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetWorkbenchTab {
    RosterAndSkills,
    FusionFurnace,
    SpeciesCodex,
    BattleMedicines,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetSkillBadgeView {
    pub skill_id: String,
    pub family_id: String,
    pub name: String,
    pub tier: PetSkillTier,
    pub is_active: bool,
    pub description: String,
    pub just_upgraded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetRatingView {
    pub breakdown: PetRatingBreakdown,
    pub grade: Grade,
    pub next_grade: Option<Grade>,
    pub points_to_next: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetWorkbenchCard {
    pub pet_id: u64,
    pub archetype_id: String,
    pub name: String,
    pub role: PetRole,
    pub grade: Grade,
    pub aptitude: u16,
    pub aptitude_range: (u16, u16),
    pub generation: u16,
    pub burn_active: bool,
    pub burn_war_epoch: Option<u32>,
    pub tradable: bool,
    pub loadout_slot: Option<u8>,
    pub stats: CombatStats,
    pub rating: PetRatingView,
    pub skills: Vec<PetSkillBadgeView>,
    pub empty_slots: usize,
    pub low_skill_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetBurnConfirmModal {
    pub pet_id: u64,
    pub pet_name: String,
    pub grade: Grade,
    pub warning_text: String,
    pub risk_acknowledged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetSkillUpgradeHighlight {
    pub pet_id: u64,
    pub from_skill_id: String,
    pub to_skill_id: String,
    pub old_grade: Grade,
    pub new_grade: Grade,
    pub new_rating_score: u16,
}

pub struct PetWorkbenchState {
    pub data: GameData,
    pub char_snap: Option<CharSnapshot>,
    pub active_tab: PetWorkbenchTab,
    pub selected_pet_id: Option<u64>,
    pub fusion_main_pet_id: Option<u64>,
    pub fusion_sub_pet_id: Option<u64>,
    pub selected_book_skill_id: Option<String>,
    pub codex_role_filter: Option<PetRole>,
    pub codex_only_special: bool,
    pub book_drawer_open: bool,
    pub release_confirm_pet_id: Option<u64>,
    pub burn_modal: Option<PetBurnConfirmModal>,
    pub last_upgrade_highlight: Option<PetSkillUpgradeHighlight>,
    pub last_fusion_pet_id: Option<u64>,
    pub feedback_banner: String,
    pub roster_role_filter: Option<PetRole>,
    pub stage_yaw_deg: f32,
    pub codex_selected_archetype: Option<String>,
}

impl PetWorkbenchState {
    pub fn new(data: GameData) -> Self {
        Self {
            data,
            char_snap: None,
            active_tab: PetWorkbenchTab::RosterAndSkills,
            selected_pet_id: None,
            fusion_main_pet_id: None,
            fusion_sub_pet_id: None,
            selected_book_skill_id: None,
            codex_role_filter: None,
            codex_only_special: false,
            book_drawer_open: false,
            release_confirm_pet_id: None,
            burn_modal: None,
            last_upgrade_highlight: None,
            last_fusion_pet_id: None,
            feedback_banner: String::new(),
            roster_role_filter: None,
            stage_yaw_deg: 24.0,
            codex_selected_archetype: None,
        }
    }

    pub fn sync_snapshot(&mut self, snap: CharSnapshot) {
        let has_pet = |id: Option<u64>| id.is_some_and(|pid| snap.pets.iter().any(|p| p.pet_id == pid));
        if !has_pet(self.selected_pet_id) {
            self.selected_pet_id = snap.pets.first().map(|p| p.pet_id);
        }
        if !has_pet(self.fusion_main_pet_id) {
            self.fusion_main_pet_id = None;
        }
        if !has_pet(self.fusion_sub_pet_id) {
            self.fusion_sub_pet_id = None;
        }
        if self.selected_book_skill_id.as_deref().is_none_or(|sid| {
            !snap.pet_skill_books.iter().any(|b| b.count > 0 && b.skill_id == sid)
        }) {
            self.selected_book_skill_id =
                snap.pet_skill_books.iter().find(|b| b.count > 0).map(|b| b.skill_id.clone());
        }
        self.char_snap = Some(snap);
    }

    pub fn apply_server_event(&mut self, msg: &ServerMsg) {
        match msg {
            ServerMsg::CharSnapshot(snap) => self.sync_snapshot((**snap).clone()),
            ServerMsg::PetFusionResult { new_pet, consumed_ids, silver_balance } => {
                self.last_fusion_pet_id = Some(new_pet.pet_id);
                self.selected_pet_id = Some(new_pet.pet_id);
                self.fusion_main_pet_id = None;
                self.fusion_sub_pet_id = None;
                self.feedback_banner = format!(
                    "合宠成功！诞出 {}「{}」（{}技 · 资质 {} · 评分 {}），余额 {} 银两",
                    new_pet.grade.zh_title(), new_pet.name, new_pet.skills.len(),
                    new_pet.aptitude, new_pet.rating_score, silver_balance
                );
                if let Some(snap) = self.char_snap.as_mut() {
                    snap.pets.retain(|p| !consumed_ids.contains(&p.pet_id));
                    snap.pets.push(new_pet.clone());
                    snap.silver = *silver_balance;
                }
            }
            ServerMsg::PetSkillUpgraded {
                pet_id, from_skill_id, to_skill_id, old_grade, new_grade, new_rating_score, remaining_pills,
            } => {
                let (from_n, to_n) = (self.skill_name(from_skill_id), self.skill_name(to_skill_id));
                self.last_upgrade_highlight = Some(PetSkillUpgradeHighlight {
                    pet_id: *pet_id,
                    from_skill_id: from_skill_id.clone(),
                    to_skill_id: to_skill_id.clone(),
                    old_grade: *old_grade,
                    new_grade: *new_grade,
                    new_rating_score: *new_rating_score,
                });
                self.feedback_banner = format!(
                    "化灵丹升阶成功！「{from_n}」→「{to_n}」，评级 {} → {}（总分 {new_rating_score}，余丹 {remaining_pills} 枚）",
                    old_grade.zh_title(), new_grade.zh_title()
                );
                if let Some(snap) = self.char_snap.as_mut() {
                    snap.pet_upgrade_pills = *remaining_pills;
                }
            }
            _ => {}
        }
    }

    pub fn upgrade_pill_count(&self) -> u32 {
        self.char_snap.as_ref().map_or(0, |s| s.pet_upgrade_pills)
    }

    pub fn hero_spd(&self) -> u32 {
        self.char_snap.as_ref().map_or(100, |s| s.stats.spd)
    }

    pub fn carried_count(&self) -> usize {
        let max_slots = self.data.pets.max_loadout_slots as u8;
        self.char_snap.as_ref().map_or(0, |c| {
            c.pets
                .iter()
                .filter(|p| p.loadout_slot.is_some_and(|s| s < max_slots))
                .count()
        })
    }

    pub fn asset_id_for_archetype(&self, archetype_id: &str) -> &str {
        self.data
            .pet(archetype_id)
            .map(|a| a.asset_id.as_str())
            .unwrap_or("pet_paopao")
    }

    pub fn silver(&self) -> u64 {
        self.char_snap.as_ref().map_or(0, |s| s.silver)
    }

    pub fn skill_books(&self) -> Vec<PetBookStack> {
        self.char_snap
            .as_ref()
            .map(|s| s.pet_skill_books.iter().filter(|b| b.count > 0).cloned().collect())
            .unwrap_or_default()
    }

    pub fn medicines(&self) -> Vec<MedicineStack> {
        self.char_snap.as_ref().map(|s| s.medicines.clone()).unwrap_or_default()
    }

    pub fn skill_name(&self, skill_id: &str) -> String {
        self.data.pet_skills.find_skill(skill_id).map_or_else(|| skill_id.to_string(), |e| e.name.to_string())
    }

    pub fn pet_cards(&self) -> Vec<PetWorkbenchCard> {
        self.char_snap.as_ref().map_or_else(Vec::new, |s| s.pets.iter().map(|p| self.build_pet_card(p)).collect())
    }

    pub fn selected_pet_card(&self) -> Option<PetWorkbenchCard> {
        let pid = self.selected_pet_id?;
        self.char_snap.as_ref()?.pets.iter().find(|p| p.pet_id == pid).map(|p| self.build_pet_card(p))
    }

    pub fn build_pet_card(&self, pet: &PetSnapshot) -> PetWorkbenchCard {
        let (computed_bd, computed_grade) = evaluate_pet_rating(&self.data, pet.aptitude, &pet.skills);
        let eff_bd = if pet.rating_breakdown.total_score > 0 { pet.rating_breakdown } else { computed_bd };
        let (next_grade, points_to_next) = next_grade_gap(&self.data, eff_bd.total_score);
        let skills: Vec<PetSkillBadgeView> = pet
            .skills
            .iter()
            .take(MAX_PET_SKILLS)
            .map(|sid| {
                let just_upgraded = self.last_upgrade_highlight.as_ref().is_some_and(|h| h.pet_id == pet.pet_id && h.to_skill_id == *sid);
                match self.data.pet_skills.find_skill(sid) {
                    Some(e) => PetSkillBadgeView {
                        skill_id: sid.clone(),
                        family_id: e.family_id.to_string(),
                        name: e.name.to_string(),
                        tier: e.tier,
                        is_active: matches!(e.trigger, PetSkillTrigger::Active),
                        description: e.description.to_string(),
                        just_upgraded,
                    },
                    None => PetSkillBadgeView {
                        skill_id: sid.clone(),
                        family_id: sid.clone(),
                        name: sid.clone(),
                        tier: PetSkillTier::Low,
                        is_active: false,
                        description: String::new(),
                        just_upgraded,
                    },
                }
            })
            .collect();
        let low_skill_count = list_upgradable_low_skills(&self.data, &PetInstance::from_snapshot(pet)).len();
        let rf = &self.data.pets.rating_formula;
        let aptitude_range = self.data.pet(&pet.archetype_id).map_or((rf.aptitude_min, rf.aptitude_max), |a| {
            let r = a.aptitude_ranges.for_grade(pet.grade);
            (r.min as u16, r.max as u16)
        });

        PetWorkbenchCard {
            pet_id: pet.pet_id,
            archetype_id: pet.archetype_id.clone(),
            name: pet.name.clone(),
            role: pet.role,
            grade: pet.grade,
            aptitude: pet.aptitude,
            aptitude_range,
            generation: pet.generation.max(1),
            burn_active: pet.burn_active,
            burn_war_epoch: pet.burn_war_epoch,
            tradable: pet.tradable && !pet.burn_active,
            loadout_slot: pet.loadout_slot,
            stats: pet.stats,
            rating: PetRatingView { breakdown: eff_bd, grade: computed_grade, next_grade, points_to_next },
            empty_slots: MAX_PET_SKILLS.saturating_sub(skills.len()),
            skills,
            low_skill_count,
        }
    }

    pub fn preview_selected_fusion(&self) -> Result<PetFusionPreview, String> {
        let main_id = self.fusion_main_pet_id.ok_or("请先选择合宠主宠（65% 造型继承）")?;
        let sub_id = self.fusion_sub_pet_id.ok_or("请先选择合宠副宠（35% 造型继承）")?;
        let main_inst = PetInstance::from_snapshot(self.find_pet(main_id)?);
        let sub_inst = PetInstance::from_snapshot(self.find_pet(sub_id)?);
        preview_fusion(&self.data, &main_inst, &sub_inst).map_err(|e| e.to_string())
    }

    pub fn request_set_loadout(&mut self, pet_id: u64, slot: u8) -> Result<ClientMsg, String> {
        if slot == u8::MAX {
            self.feedback_banner = format!("已请求将灵兽 #{pet_id} 设为休息");
            return Ok(ClientMsg::SetPetLoadout { pet_id, loadout_slot: u8::MAX });
        }
        let max_slots = self.data.pets.max_loadout_slots;
        if (slot as usize) >= max_slots {
            return Err(format!(
                "灵兽携带槽位仅支持 1~{max_slots} 号（单场最多召唤 {} 只）",
                self.data.pets.max_battle_summons
            ));
        }
        self.feedback_banner = if slot == 0 {
            format!("已请求将灵兽 #{pet_id} 设为参战（首发）")
        } else {
            format!("已请求将灵兽 #{pet_id} 编入随身携带")
        };
        Ok(ClientMsg::SetPetLoadout { pet_id, loadout_slot: slot })
    }

    /// Find the first available carry slot (`1..max_loadout_slots`, or `0` if empty) for one-click 「携带」.
    pub fn first_free_carry_slot(&self) -> Option<u8> {
        let used: Vec<u8> = self
            .char_snap
            .as_ref()
            .map(|c| c.pets.iter().filter_map(|p| p.loadout_slot).collect())
            .unwrap_or_default();
        let max = self.data.pets.max_loadout_slots as u8;
        if !used.contains(&0) {
            return Some(0);
        }
        (1..max).find(|s| !used.contains(s))
    }

    pub fn request_wash_aptitude(&mut self, pet_id: u64) -> Result<ClientMsg, String> {
        let pet = self.find_pet(pet_id)?;
        if pet.burn_active {
            return Err("燃魂灵兽已绑定锁定，严禁洗炼资质".into());
        }
        self.feedback_banner = format!("已请求洗炼「{}」纯资质", pet.name);
        Ok(ClientMsg::WashPetAptitude { pet_id })
    }

    pub fn request_fusion(&mut self) -> Result<ClientMsg, String> {
        let pv = self.preview_selected_fusion()?;
        if self.silver() < pv.silver_cost {
            return Err(format!("银两不足：炼灵合宠需 {FUSION_SILVER_COST} 银两（当前 {}）", self.silver()));
        }
        let (main_pet_id, sub_pet_id) = (self.fusion_main_pet_id.ok_or("未选择主宠")?, self.fusion_sub_pet_id.ok_or("未选择副宠")?);
        self.feedback_banner = format!("正在熔炼灵兽 #{main_pet_id} + #{sub_pet_id}…");
        Ok(ClientMsg::FusePets { main_pet_id, sub_pet_id })
    }

    pub fn request_upgrade_pill(&mut self, pet_id: u64) -> Result<ClientMsg, String> {
        if self.upgrade_pill_count() == 0 {
            return Err("背包暂无【化灵丹】，可通过日常玩法或放生灵兽获取".into());
        }
        let pet = self.find_pet(pet_id)?;
        if list_upgradable_low_skills(&self.data, &PetInstance::from_snapshot(pet)).is_empty() {
            return Err(format!("「{}」已无低级通用技能可升阶（不消耗化灵丹）", pet.name));
        }
        self.feedback_banner = format!("正在对「{}」服用化灵丹…", pet.name);
        Ok(ClientMsg::UsePetUpgradePill { pet_id })
    }

    pub fn request_learn_book(&mut self, pet_id: u64, skill_id: &str) -> Result<ClientMsg, String> {
        let pet = self.find_pet(pet_id)?;
        if pet.burn_active {
            return Err("燃魂灵兽已锁定，严禁打书".into());
        }
        if !self.skill_books().iter().any(|b| b.skill_id == skill_id && b.count > 0) {
            return Err(format!("背包暂无「{}」灵诀残卷", self.skill_name(skill_id)));
        }
        if pet.skills.iter().any(|s| s == skill_id) {
            return Err(format!("「{}」已习得「{}」", pet.name, self.skill_name(skill_id)));
        }
        self.feedback_banner = format!("正在为「{}」研习「{}」…", pet.name, self.skill_name(skill_id));
        Ok(ClientMsg::LearnPetBook { pet_id, skill_id: skill_id.to_string() })
    }

    pub fn open_burn_modal(&mut self, pet_id: u64) -> Result<(), String> {
        let pet = self.find_pet(pet_id)?.clone();
        if pet.burn_active {
            return Err(format!("「{}」已处于燃魂燃烧状态", pet.name));
        }
        self.burn_modal = Some(PetBurnConfirmModal {
            pet_id: pet.pet_id,
            pet_name: pet.name,
            grade: pet.grade,
            warning_text: PET_BURN_CONFIRM_TEXT.to_string(),
            risk_acknowledged: false,
        });
        Ok(())
    }

    pub fn confirm_burn_modal(&mut self) -> Result<ClientMsg, String> {
        let modal = self.burn_modal.as_ref().ok_or("未打开燃魂确认弹窗")?;
        if !modal.risk_acknowledged {
            return Err("请先勾选已知晓世界级帮战后灵兽永久消失风险".into());
        }
        let (pet_id, name) = (modal.pet_id, modal.pet_name.clone());
        self.burn_modal = None;
        self.feedback_banner = format!("已请求引燃「{name}」燃魂状态（全属性 +10%）！");
        Ok(ClientMsg::IgnitePetBurn { pet_id, confirmed: true })
    }

    pub fn request_release_pet(&mut self, pet_id: u64) -> Result<ClientMsg, String> {
        let pet = self.find_pet(pet_id)?;
        if pet.burn_active {
            return Err("燃魂灵兽严禁放生逃避帮战销毁".into());
        }
        self.feedback_banner = format!("已请求放生「{}」换取化灵丹残片", pet.name);
        Ok(ClientMsg::ReleasePet { pet_id })
    }

    fn find_pet(&self, pet_id: u64) -> Result<&PetSnapshot, String> {
        self.char_snap
            .as_ref()
            .ok_or("角色数据未同步")?
            .pets
            .iter()
            .find(|p| p.pet_id == pet_id)
            .ok_or_else(|| format!("未找到灵兽 #{pet_id}"))
    }
}

fn next_grade_gap(data: &GameData, total_score: u16) -> (Option<Grade>, u16) {
    let rf = &data.pets.rating_formula;
    let ladder = [
        (Grade::Ding, rf.threshold_ding),
        (Grade::Bing, rf.threshold_bing),
        (Grade::Yi, rf.threshold_yi),
        (Grade::Jia, rf.threshold_jia),
    ];
    for (g, threshold) in ladder {
        if total_score < threshold {
            return (Some(g), threshold - total_score);
        }
    }
    (None, 0)
}
