//! Static metadata catalog for all 39 skill/passive/status/pet VFX blueprints.
//! All `sfx_id` resolutions delegate to `xianforge_core::audio::resolve_vfx_sfx` (single source of truth).

use xianforge_core::audio::{resolve_three_beat_audio, resolve_vfx_sfx, ThreeBeatAudioPlan};

#[derive(Debug, Clone, Copy)]
pub struct SkillVfxMeta {
    pub vfx_id: &'static str,
    pub school: &'static str,
    pub school_cn: &'static str,
    pub skill_id: &'static str,
    pub skill_name: &'static str,
    pub sfx_id: &'static str,
    pub stages: [&'static str; 4],
}

impl SkillVfxMeta {
    /// Canonical single-source-of-truth Impact SFX ID shared with `game-client`.
    pub fn canonical_sfx_id(&self) -> &'static str {
        resolve_vfx_sfx(self.vfx_id)
    }

    /// Canonical 3-beat soundscape (`windup_sfx -> impact_sfx -> tail_sfx`).
    pub fn three_beat_audio(&self) -> ThreeBeatAudioPlan {
        resolve_three_beat_audio(self.vfx_id, None, false, None, false)
    }
}

pub const SKILL_VFX_TABLE: &[SkillVfxMeta] = &[
    // ---- 1. 灵虚宫 ----
    SkillVfxMeta { vfx_id: "vfx_seal_talisman", school: "lingxu", school_cn: "灵虚宫", skill_id: "lingxu_fengshen_seal", skill_name: "封神玄篆", sfx_id: "sfx_seal_talisman", stages: ["八卦玄阵蓄势", "金篆灵符飞镇", "紫金封禁爆发", "符纹镇压余韵"] },
    SkillVfxMeta { vfx_id: "vfx_ice_freeze", school: "lingxu", school_cn: "灵虚宫", skill_id: "lingxu_suomai_seal", skill_name: "锁脉天符", sfx_id: "sfx_ice_cage", stages: ["寒霜聚灵阵", "玄冰锁链贯落", "冰晶囚笼双封", "霜纹凝滞残光"] },
    SkillVfxMeta { vfx_id: "vfx_soul_maze", school: "lingxu", school_cn: "灵虚宫", skill_id: "lingxu_mishen_chaos", skill_name: "迷神幻阵", sfx_id: "sfx_soul_chime", stages: ["幻影灵目展开", "摄魂涟漪扩散", "紫雾迷神乱心", "迷阵星辉散逸"] },
    SkillVfxMeta { vfx_id: "vfx_lingxu_shigu", school: "lingxu", school_cn: "灵虚宫", skill_id: "lingxu_shigu_mark", skill_name: "蚀骨玄印", sfx_id: "sfx_debuff_shred", stages: ["幽印聚煞阵", "蚀骨咒针飞袭", "双防碎裂印记", "黑紫蚀痕余韵"] },
    SkillVfxMeta { vfx_id: "vfx_lingxu_chengxin", school: "lingxu", school_cn: "灵虚宫", skill_id: "lingxu_chengxin_cleanse", skill_name: "澄心道诀", sfx_id: "sfx_cleanse_purify", stages: ["太极清辉展开", "清心灵露流转", "净世解封光穹", "抗封道光留驻"] },
    SkillVfxMeta { vfx_id: "vfx_lingxu_taiyi", school: "lingxu", school_cn: "灵虚宫", skill_id: "lingxu_taiyi_thunder", skill_name: "太乙惊雷", sfx_id: "sfx_thunder_strike", stages: ["太乙星盘锁定", "天雷灵矛贯击", "诛邪电弧爆裂", "焦雷星印余波"] },
    SkillVfxMeta { vfx_id: "vfx_passive_lingxu", school: "lingxu", school_cn: "灵虚宫", skill_id: "passive_lingxu_foresight", skill_name: "被动·灵虚先觉", sfx_id: "sfx_buff_shield", stages: ["先觉星眼觉醒", "御风羽翼展开", "提速命脉共鸣", "星环流光隐退"] },

    // ---- 2. 天剑阁 ----
    SkillVfxMeta { vfx_id: "vfx_triple_slash", school: "tianjian", school_cn: "天剑阁", skill_id: "tianjian_triple_slash", skill_name: "剑气三叠", sfx_id: "sfx_triple_combo", stages: ["凌霄剑阵蓄势", "三段奔袭水墨刀光", "递增连斩金芒爆发", "剑痕地裂余烬"] },
    SkillVfxMeta { vfx_id: "vfx_sword_rain", school: "tianjian", school_cn: "天剑阁", skill_id: "tianjian_frost_blades", skill_name: "千刃飞霜", sfx_id: "sfx_sword_rain", stages: ["万剑归宗阵开", "霜刃天降暴雨", "群攻冰锋爆碎", "寒霜剑气残痕"] },
    SkillVfxMeta { vfx_id: "vfx_tianjian_pierce_star", school: "tianjian", school_cn: "天剑阁", skill_id: "tianjian_pierce_star", skill_name: "破空孤星", sfx_id: "sfx_pierce_star", stages: ["孤星凝锋蓄力", "穿甲长虹贯刺", "星芒破防炸裂", "流彗星尘散落"] },
    SkillVfxMeta { vfx_id: "vfx_tianjian_cangfeng", school: "tianjian", school_cn: "天剑阁", skill_id: "tianjian_cangfeng_strike", skill_name: "藏锋蓄势", sfx_id: "sfx_charge_focus", stages: ["归鞘敛气金环", "剑意旋涡汇聚", "护身蓄势光幕", "凌厉剑气待发"] },
    SkillVfxMeta { vfx_id: "vfx_tianjian_antiheal", school: "tianjian", school_cn: "天剑阁", skill_id: "tianjian_antiheal_blade", skill_name: "斩魂绝刃", sfx_id: "sfx_antiheal_cut", stages: ["血煞剑意凝结", "猩红弯月斩袭", "断生禁疗斩爆", "煞痕伤口烙印"] },
    SkillVfxMeta { vfx_id: "vfx_tianjian_counter", school: "tianjian", school_cn: "天剑阁", skill_id: "tianjian_counter_guard", skill_name: "剑心护体", sfx_id: "sfx_parry_counter", stages: ["玄冰剑幕立起", "八卦反震灵环", "防反剑壁成型", "霜金剑盾护身"] },
    SkillVfxMeta { vfx_id: "vfx_passive_tianjian", school: "tianjian", school_cn: "天剑阁", skill_id: "passive_tianjian_edge", skill_name: "被动·剑意凌霄", sfx_id: "sfx_crit_burst", stages: ["剑魂暴击共鸣", "鎏金剑意冲霄", "击倒回怒光爆", "凌霄余威流转"] },

    // ---- 3. 玄雷殿 ----
    SkillVfxMeta { vfx_id: "vfx_lightning_strike", school: "xuanlei", school_cn: "玄雷殿", skill_id: "xuanlei_sky_thunder", skill_name: "九天玄雷", sfx_id: "sfx_thunder_strike", stages: ["雷云天阵聚电", "五道九霄天雷劈落", "紫白雷海群爆", "焦土电弧残闪"] },
    SkillVfxMeta { vfx_id: "vfx_fire_lotus", school: "xuanlei", school_cn: "玄雷殿", skill_id: "xuanlei_chiyang_lotus", skill_name: "赤阳业莲", sfx_id: "sfx_fire_lotus", stages: ["烈阳法阵燃起", "赤金火莲飞绽", "焚心莲爆灼烧", "业火余烬盘旋"] },
    SkillVfxMeta { vfx_id: "vfx_xuanlei_mana_drain", school: "xuanlei", school_cn: "玄雷殿", skill_id: "xuanlei_mana_drain_bolt", skill_name: "雷霆震魂", sfx_id: "sfx_mana_drain", stages: ["噬灵雷涡启动", "蓝紫雷链抽蓝", "震魂碎灵爆发", "灵力回流残辉"] },
    SkillVfxMeta { vfx_id: "vfx_xuanlei_shield_break", school: "xuanlei", school_cn: "玄雷殿", skill_id: "xuanlei_shield_breaker", skill_name: "风雷破盾", sfx_id: "sfx_shield_break", stages: ["疾风雷矛凝聚", "破盾电矛贯射", "护盾崩碎双倍爆", "晶屑电光飞散"] },
    SkillVfxMeta { vfx_id: "vfx_xuanlei_karma_flame", school: "xuanlei", school_cn: "玄雷殿", skill_id: "xuanlei_karma_flame", skill_name: "焚天业火", sfx_id: "sfx_fire_lotus", stages: ["业火咒阵升腾", "紫红炎浪席卷", "群体破法焚烧", "焦炎咒灰余焰"] },
    SkillVfxMeta { vfx_id: "vfx_xuanlei_spirit_focus", school: "xuanlei", school_cn: "玄雷殿", skill_id: "xuanlei_spirit_focus", skill_name: "聚灵归元", sfx_id: "sfx_charge_focus", stages: ["四象灵流汇聚", "雷火归元星环", "法暴增幅光柱", "灵辉护体蓄能"] },
    SkillVfxMeta { vfx_id: "vfx_passive_xuanlei", school: "xuanlei", school_cn: "玄雷殿", skill_id: "passive_xuanlei_resonance", skill_name: "被动·雷火交感", sfx_id: "sfx_thunder_strike", stages: ["雷火双环交叠", "法连共振脉冲", "追击电火迸发", "双象残纹消散"] },

    // ---- 4. 济世谷 ----
    SkillVfxMeta { vfx_id: "vfx_heal_aura", school: "jishi", school_cn: "济世谷", skill_id: "jishi_spring_rain", skill_name: "春风化雨", sfx_id: "sfx_heal_aura", stages: ["青莲灵阵展开", "碧玉甘露漫洒", "群疗翠光回春", "生机花瓣飘散"] },
    SkillVfxMeta { vfx_id: "vfx_revive_lotus", school: "jishi", school_cn: "济世谷", skill_id: "jishi_revive_dew", skill_name: "玄元甘露", sfx_id: "sfx_revive_dew", stages: ["圣莲金台降临", "天穹甘露光柱", "金莲盛放复生", "暖金生息余光"] },
    SkillVfxMeta { vfx_id: "vfx_jishi_shield_heal", school: "jishi", school_cn: "济世谷", skill_id: "jishi_shield_heal", skill_name: "圣手护心", sfx_id: "sfx_heal_aura", stages: ["慈心玉印浮现", "暖玉灵波注入", "大回血+护心盾穹", "柔金盾幕长留"] },
    SkillVfxMeta { vfx_id: "vfx_jishi_lotus_cleanse", school: "jishi", school_cn: "济世谷", skill_id: "jishi_lotus_cleanse", skill_name: "青莲净世", sfx_id: "sfx_cleanse_purify", stages: ["净世青莲绽开", "清波涟漪洗涤", "驱散百厄回春", "澄净莲香余韵"] },
    SkillVfxMeta { vfx_id: "vfx_jishi_panshi", school: "jishi", school_cn: "济世谷", skill_id: "jishi_panshi_buff", skill_name: "磐石护道印", sfx_id: "sfx_buff_shield", stages: ["磐岳山印凝聚", "暖金物攻防光柱", "群体磐石加持", "金纹护体留光"] },
    SkillVfxMeta { vfx_id: "vfx_jishi_qiming", school: "jishi", school_cn: "济世谷", skill_id: "jishi_qiming_buff", skill_name: "玄灵启明阵", sfx_id: "sfx_buff_shield", stages: ["启明星盘浮升", "玄青法攻防光流", "群体灵慧灌顶", "星阵清辉绵延"] },
    SkillVfxMeta { vfx_id: "vfx_jishi_phys_ward", school: "jishi", school_cn: "济世谷", skill_id: "jishi_phys_ward", skill_name: "磐岳御兵盾", sfx_id: "sfx_phys_ward", stages: ["御兵金印急起", "鎏金棱晶盾降临", "绝对物理免疫护体", "金钟玉壁稳固"] },
    SkillVfxMeta { vfx_id: "vfx_jishi_lotus_wrath", school: "jishi", school_cn: "济世谷", skill_id: "jishi_lotus_wrath", skill_name: "青莲业浪", sfx_id: "sfx_lotus_wave", stages: ["碧涛青莲翻涌", "青翠业浪席卷群敌", "药灵化刃浪爆", "碧波水雾回旋"] },
    SkillVfxMeta { vfx_id: "vfx_passive_jishi", school: "jishi", school_cn: "济世谷", skill_id: "passive_jishi_mercy", skill_name: "被动·悬壶济世", sfx_id: "sfx_shenyou_revive", stages: ["悬壶金葫显圣", "慈光不灭护佑", "致命留1血神佑爆", "祥瑞莲瓣余晖"] },

    // ---- 5. 常驻状态特效 (4) ----
    SkillVfxMeta { vfx_id: "vfx_buff_atk_def", school: "status", school_cn: "状态特效", skill_id: "patk_pdef_up", skill_name: "常驻·攻防增益环", sfx_id: "sfx_buff_shield", stages: ["增益符纹起", "上升流光环绕", "持续强化共振", "平稳脉动循环"] },
    SkillVfxMeta { vfx_id: "vfx_buff_shield", school: "status", school_cn: "状态特效", skill_id: "shield", skill_name: "常驻·灵气护盾穹", sfx_id: "sfx_buff_shield", stages: ["菲涅尔盾膜成型", "光纹旋转护体", "受击吸伤闪波", "破碎消散光屑"] },
    SkillVfxMeta { vfx_id: "vfx_buff_burn", school: "status", school_cn: "状态特效", skill_id: "burn", skill_name: "常驻·业火灼烧印", sfx_id: "sfx_burn_tick", stages: ["火种附着", "赤焰螺旋灼烧", "回合结算燃爆", "火星零星飘散"] },
    SkillVfxMeta { vfx_id: "vfx_buff_antiheal", school: "status", school_cn: "状态特效", skill_id: "anti_heal", skill_name: "常驻·重伤禁疗印", sfx_id: "sfx_antiheal_cut", stages: ["血煞咒印起", "猩红禁疗环绕", "回血压制持续", "暗红纹路循环"] },

    // ---- 6. 灵兽专属 3D 技能特效 (5) ----
    SkillVfxMeta { vfx_id: "vfx_pet_meteor_rock", school: "pet", school_cn: "灵兽法技", skill_id: "p_single_rock", skill_name: "落岩陨石诀", sfx_id: "sfx_pet_meteor_rock", stages: ["地脉聚岩阵", "陨石巨砾坠落", "裂地岩屑震爆", "焦岩余尘沉降"] },
    SkillVfxMeta { vfx_id: "vfx_pet_dragon_rend", school: "pet", school_cn: "灵兽特技", skill_id: "p_spec_dragon_claw", skill_name: "苍龙裂空爪", sfx_id: "sfx_pet_dragon_rend", stages: ["青龙虚影凝爪", "三道龙芒破空", "爪风撕裂暴击", "青焰爪痕残影"] },
    SkillVfxMeta { vfx_id: "vfx_pet_karma_duality", school: "pet", school_cn: "灵兽特技", skill_id: "p_spec_karma_strike", skill_name: "善恶有报", sfx_id: "sfx_pet_karma_duality", stages: ["阴阳天平显现", "金墨双印翻覆", "善恶裁决降临", "因果余纹散去"] },
    SkillVfxMeta { vfx_id: "vfx_pet_nirvana_ember", school: "pet", school_cn: "灵兽特技", skill_id: "p_spec_nirvana_fire", skill_name: "涅槃浴火", sfx_id: "sfx_pet_nirvana_ember", stages: ["赤凤羽翼展阵", "离火羽旋奔袭", "凤火焚心爆燃", "金羽火烬飘飞"] },
    SkillVfxMeta { vfx_id: "vfx_pet_burn_aura", school: "pet", school_cn: "灵兽被动", skill_id: "p_passive_burn", skill_name: "灵兽·烈焰灼魂", sfx_id: "sfx_pet_burn_ignite", stages: ["灵火附体", "炎环燃灼", "灼伤引爆", "余烬环绕"] },
];

pub fn lookup_vfx_meta(vfx_or_skill_id: &str) -> Option<&'static SkillVfxMeta> {
    SKILL_VFX_TABLE
        .iter()
        .find(|m| m.vfx_id == vfx_or_skill_id || m.skill_id == vfx_or_skill_id)
}
