//! Built-in 36-style Guofeng 3D Equipment Appearance Catalog (6 Slots × 6 Unique Styles),
//! 1:1 synchronized with `crates/game-data/data/equipment_appearances.toml`.

use super::{PaperDollPieceSpec, PaperDollSlot, PaperDollTier};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinAppearanceDef {
    pub id: &'static str,
    pub slot: PaperDollSlot,
    pub name: &'static str,
    pub style_tag: &'static str,
    pub visual_preset: &'static str,
    pub primary_color: &'static str,
    pub secondary_color: &'static str,
    pub accent_color: &'static str,
}

impl BuiltinAppearanceDef {
    pub fn to_piece(self, grade: PaperDollTier, burn_active: bool) -> PaperDollPieceSpec {
        PaperDollPieceSpec {
            slot: self.slot,
            appearance_id: self.id.to_string(),
            visual_preset: self.visual_preset.to_string(),
            primary_color: self.primary_color.to_string(),
            secondary_color: self.secondary_color.to_string(),
            accent_color: self.accent_color.to_string(),
            grade,
            burn_active,
        }
    }
}

pub const BUILTIN_APPEARANCES: &[BuiltinAppearanceDef] = &[
    // 1. Armor (6 styles)
    BuiltinAppearanceDef { id: "app_armor_qingyun_robe", slot: PaperDollSlot::Armor, name: "青云流霜道袍", style_tag: "qingyun", visual_preset: "robe_flowing", primary_color: "#2E6A88", secondary_color: "#EDF5FA", accent_color: "#E0B962" },
    BuiltinAppearanceDef { id: "app_armor_xuantie_plate", slot: PaperDollSlot::Armor, name: "玄铁霸王重甲", style_tag: "xuantie", visual_preset: "armor_heavy", primary_color: "#2C3340", secondary_color: "#6E7A8E", accent_color: "#D9A441" },
    BuiltinAppearanceDef { id: "app_armor_zixiao_vestment", slot: PaperDollSlot::Armor, name: "紫霄星纹法衣", style_tag: "zixiao", visual_preset: "vestment_wide_sleeve", primary_color: "#4B2E78", secondary_color: "#E6DCF8", accent_color: "#89D4FF" },
    BuiltinAppearanceDef { id: "app_armor_chiyan_raiment", slot: PaperDollSlot::Armor, name: "赤焰朱雀战袍", style_tag: "chiyan", visual_preset: "warrior_flame", primary_color: "#9E2424", secondary_color: "#2A1E24", accent_color: "#F4B942" },
    BuiltinAppearanceDef { id: "app_armor_mozhu_tunic", slot: PaperDollSlot::Armor, name: "墨竹寒林劲装", style_tag: "mozhu", visual_preset: "tunic_martial", primary_color: "#1F4F48", secondary_color: "#DCECE6", accent_color: "#96D6A8" },
    BuiltinAppearanceDef { id: "app_armor_bingxue_gown", slot: PaperDollSlot::Armor, name: "昆仑素雪仙裳", style_tag: "bingxue", visual_preset: "gown_celestial", primary_color: "#DCECF8", secondary_color: "#7EC2E6", accent_color: "#F7E29C" },
    // 2. Helmet (6 styles)
    BuiltinAppearanceDef { id: "app_helmet_qingyun_crown", slot: PaperDollSlot::Helmet, name: "青云白玉道冠", style_tag: "qingyun", visual_preset: "crown_jade", primary_color: "#F0F5F9", secondary_color: "#387898", accent_color: "#E2BE68" },
    BuiltinAppearanceDef { id: "app_helmet_xuantie_helm", slot: PaperDollSlot::Helmet, name: "玄铁虎纹战盔", style_tag: "xuantie", visual_preset: "helm_warlord", primary_color: "#323A4A", secondary_color: "#8A96AA", accent_color: "#E5AE44" },
    BuiltinAppearanceDef { id: "app_helmet_zixiao_diadem", slot: PaperDollSlot::Helmet, name: "紫霄雷纹发冠", style_tag: "zixiao", visual_preset: "diadem_thunder", primary_color: "#54328A", secondary_color: "#D8C6FA", accent_color: "#7FD4FF" },
    BuiltinAppearanceDef { id: "app_helmet_chiyan_headband", slot: PaperDollSlot::Helmet, name: "赤焰朱羽抹额", style_tag: "chiyan", visual_preset: "headband_phoenix", primary_color: "#B22828", secondary_color: "#3A1E22", accent_color: "#F6C24A" },
    BuiltinAppearanceDef { id: "app_helmet_mozhu_hat", slot: PaperDollSlot::Helmet, name: "墨竹游侠斗笠", style_tag: "mozhu", visual_preset: "hat_bamboo", primary_color: "#2C5E50", secondary_color: "#C8B88A", accent_color: "#86D4A0" },
    BuiltinAppearanceDef { id: "app_helmet_bingxue_hairpin", slot: PaperDollSlot::Helmet, name: "昆仑冰晶步摇冠", style_tag: "bingxue", visual_preset: "hairpin_frost", primary_color: "#E4F2FC", secondary_color: "#8CD0F2", accent_color: "#F8E6A2" },
    // 3. Weapon (6 styles)
    BuiltinAppearanceDef { id: "app_weapon_qingfeng_sword", slot: PaperDollSlot::Weapon, name: "青锋流霜剑", style_tag: "qingyun", visual_preset: "sword", primary_color: "#D8ECFA", secondary_color: "#2F6C8C", accent_color: "#E4BC60" },
    BuiltinAppearanceDef { id: "app_weapon_pojun_greatsword", slot: PaperDollSlot::Weapon, name: "破军玄铁重剑", style_tag: "xuantie", visual_preset: "greatsword", primary_color: "#3A4252", secondary_color: "#9AA6BA", accent_color: "#E4A838" },
    BuiltinAppearanceDef { id: "app_weapon_xuanlei_staff", slot: PaperDollSlot::Weapon, name: "紫霄引雷法杖", style_tag: "zixiao", visual_preset: "staff", primary_color: "#5A3892", secondary_color: "#E0D4FA", accent_color: "#7AD8FF" },
    BuiltinAppearanceDef { id: "app_weapon_chiyan_spear", slot: PaperDollSlot::Weapon, name: "赤焰龙胆长枪", style_tag: "chiyan", visual_preset: "spear", primary_color: "#B82A24", secondary_color: "#382428", accent_color: "#F8C446" },
    BuiltinAppearanceDef { id: "app_weapon_mozhu_fan", slot: PaperDollSlot::Weapon, name: "墨竹清风折扇", style_tag: "mozhu", visual_preset: "fan", primary_color: "#245C4E", secondary_color: "#F2F4EC", accent_color: "#D8B458" },
    BuiltinAppearanceDef { id: "app_weapon_jishi_gourd", slot: PaperDollSlot::Weapon, name: "悬壶碧玉灵杖", style_tag: "bingxue", visual_preset: "gourd_staff", primary_color: "#4EA892", secondary_color: "#E6F6F2", accent_color: "#F2D272" },
    // 4. Belt (6 styles)
    BuiltinAppearanceDef { id: "app_belt_qingyun_sash", slot: PaperDollSlot::Belt, name: "青云流苏玉带", style_tag: "qingyun", visual_preset: "belt_sash", primary_color: "#2C6886", secondary_color: "#F0F6FA", accent_color: "#E4BE64" },
    BuiltinAppearanceDef { id: "app_belt_xuantie_girdle", slot: PaperDollSlot::Belt, name: "玄铁兽首战带", style_tag: "xuantie", visual_preset: "belt_plate", primary_color: "#2E3644", secondary_color: "#7C889C", accent_color: "#DFAA42" },
    BuiltinAppearanceDef { id: "app_belt_zixiao_cord", slot: PaperDollSlot::Belt, name: "紫霄雷纹宫绦", style_tag: "zixiao", visual_preset: "belt_cord", primary_color: "#54328A", secondary_color: "#DCD0F8", accent_color: "#7DD4FF" },
    BuiltinAppearanceDef { id: "app_belt_chiyan_waist", slot: PaperDollSlot::Belt, name: "赤焰金鳞腰封", style_tag: "chiyan", visual_preset: "belt_flame", primary_color: "#A42424", secondary_color: "#321C22", accent_color: "#F6BE44" },
    BuiltinAppearanceDef { id: "app_belt_mozhu_jade", slot: PaperDollSlot::Belt, name: "墨竹翠玉革带", style_tag: "mozhu", visual_preset: "belt_leather", primary_color: "#225248", secondary_color: "#40342C", accent_color: "#8ED8A4" },
    BuiltinAppearanceDef { id: "app_belt_bingxue_ribbon", slot: PaperDollSlot::Belt, name: "昆仑冰蚕仙带", style_tag: "bingxue", visual_preset: "belt_ribbon", primary_color: "#D8ECF8", secondary_color: "#7BC0E4", accent_color: "#F8E49E" },
    // 5. Boots (6 styles)
    BuiltinAppearanceDef { id: "app_boots_qingyun_cloud", slot: PaperDollSlot::Boots, name: "青云踏雪云履", style_tag: "qingyun", visual_preset: "boots_cloud", primary_color: "#E8F2F8", secondary_color: "#2E6A88", accent_color: "#E2BC64" },
    BuiltinAppearanceDef { id: "app_boots_xuantie_greaves", slot: PaperDollSlot::Boots, name: "玄铁重甲战靴", style_tag: "xuantie", visual_preset: "boots_plate", primary_color: "#2C3442", secondary_color: "#748096", accent_color: "#DEA63E" },
    BuiltinAppearanceDef { id: "app_boots_zixiao_step", slot: PaperDollSlot::Boots, name: "紫霄御雷法履", style_tag: "zixiao", visual_preset: "boots_thunder", primary_color: "#4C2E7C", secondary_color: "#DCD0F8", accent_color: "#82D6FF" },
    BuiltinAppearanceDef { id: "app_boots_chiyan_stride", slot: PaperDollSlot::Boots, name: "赤焰追风战靴", style_tag: "chiyan", visual_preset: "boots_flame", primary_color: "#9E2424", secondary_color: "#2E1C22", accent_color: "#F4BC44" },
    BuiltinAppearanceDef { id: "app_boots_mozhu_swift", slot: PaperDollSlot::Boots, name: "墨竹疾行侠靴", style_tag: "mozhu", visual_preset: "boots_swift", primary_color: "#1F4E44", secondary_color: "#38302A", accent_color: "#8AD6A2" },
    BuiltinAppearanceDef { id: "app_boots_bingxue_silk", slot: PaperDollSlot::Boots, name: "昆仑霜纹绣履", style_tag: "bingxue", visual_preset: "boots_silk", primary_color: "#DCECF8", secondary_color: "#7AC2E6", accent_color: "#F8E49E" },
    // 6. Necklace (6 styles)
    BuiltinAppearanceDef { id: "app_neck_qingyun_ribbon", slot: PaperDollSlot::Necklace, name: "青云灵气披帛", style_tag: "qingyun", visual_preset: "neck_ribbon", primary_color: "#7CD2E2", secondary_color: "#EDF8FC", accent_color: "#E8C66E" },
    BuiltinAppearanceDef { id: "app_neck_xuantie_mirror", slot: PaperDollSlot::Necklace, name: "玄铁护心宝镜", style_tag: "xuantie", visual_preset: "neck_mirror", primary_color: "#3A4254", secondary_color: "#D8E4F0", accent_color: "#E4AE42" },
    BuiltinAppearanceDef { id: "app_neck_zixiao_beads", slot: PaperDollSlot::Necklace, name: "紫霄雷珠念串", style_tag: "zixiao", visual_preset: "neck_beads", primary_color: "#6A42B2", secondary_color: "#E2D4FA", accent_color: "#84DCFF" },
    BuiltinAppearanceDef { id: "app_neck_chiyan_collar", slot: PaperDollSlot::Necklace, name: "赤焰金凤项环", style_tag: "chiyan", visual_preset: "neck_collar", primary_color: "#B62A26", secondary_color: "#F4BE46", accent_color: "#FF8844" },
    BuiltinAppearanceDef { id: "app_neck_mozhu_pendant", slot: PaperDollSlot::Necklace, name: "墨竹翠心玉坠", style_tag: "mozhu", visual_preset: "neck_pendant", primary_color: "#2A6B5A", secondary_color: "#96E2B0", accent_color: "#E4C268" },
    BuiltinAppearanceDef { id: "app_neck_bingxue_shawl", slot: PaperDollSlot::Necklace, name: "昆仑冰晶仙绫", style_tag: "bingxue", visual_preset: "neck_shawl", primary_color: "#D6EEFC", secondary_color: "#88D2F6", accent_color: "#FFF0B8" },
];

pub fn builtin_appearances() -> &'static [BuiltinAppearanceDef] {
    BUILTIN_APPEARANCES
}

pub fn find_builtin_appearance(id: &str) -> Option<BuiltinAppearanceDef> {
    BUILTIN_APPEARANCES.iter().copied().find(|a| a.id == id)
}

pub fn resolve_builtin_appearance(
    id: &str,
    grade: PaperDollTier,
    burn_active: bool,
) -> Option<PaperDollPieceSpec> {
    find_builtin_appearance(id).map(|d| d.to_piece(grade, burn_active))
}

/// Convenience helper returning a complete 6-slot matching Guofeng style set
/// (`"qingyun" | "xuantie" | "zixiao" | "chiyan" | "mozhu" | "bingxue"`).
pub fn builtin_style_set(
    style_tag: &str,
    grade: PaperDollTier,
    burn_active: bool,
) -> Vec<PaperDollPieceSpec> {
    BUILTIN_APPEARANCES
        .iter()
        .filter(|a| a.style_tag == style_tag)
        .map(|a| a.to_piece(grade, burn_active))
        .collect()
}
