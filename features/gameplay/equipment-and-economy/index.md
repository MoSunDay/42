Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# 天干五阶装备、统一包裹与经济周期

## 能力概述

彻底取消传统角色等级门槛，以 **天干五阶（`戊 / 丁 / 丙 / 乙 / 甲`）无等级统一装备与素衣 3D 换装** 为核心，串联宝石合成与潜能激活、点化共鸣、装备燃烧、统一包裹/仓库、丙品以上自由市场及 7 日帮战消耗闭环。

## 触发方式

- **养成与打造**：客户端成长/锻造/包裹面板、`xianmeng-cli` 装备与物品子命令（写操作强制携带 128-bit `IdempotencyKey`）。
- **流通与交易**：天京仙城（`M01`）摆摊、全服自由交易行、玩家 P2P 交易及帮战胜利帮派内部拍卖。

## 行为与规则

1. **天干五阶与「不直接掉落成品装备」红线（`equipment.toml` / `economy_model.toml`）**：
   - 全服装备、法器、灵兽与材料统一分为 `戊 < 丁 < 丙 < 乙 < 甲` 五阶；
   - **四系武器固化与 52 套国风装备（312 件）**：`WeaponType` 严格锁定为 **剑（`sword`）/ 枪（`spear`）/ 珠（`orb`）/ 折扇（`fan`）** 四系（各 13 套，共 52 套 × 6 部位 = 312 件），由 `equipment_sets_manifest.json` + `scripts/sync_equipment_catalog.py` 作为唯一真相源（SSOT）同步生成 `equipment_appearances.toml` 与 `items/equipment_items.toml`；所有装备物品 1:1 绑定 `icon_asset_id == appearance_id`，由 `xianforge_core::build_equipment_icon_by_id` 与 3D 纸娃娃共用几何/材质/品阶/燃烧流光实时渲染，客户端包裹/穿戴/养成/锻造/祭炼/交易行/Tooltip 全面消除 `item_spirit_crystal` 占位回退，历史 6 套 `appearance_id` 与配方完整兼容。
   - 活动与副本不直接掉落成品装备，统一产出锻造材料/灵尘/胚子后打造鉴定（分解灵尘：戊 `5` / 丁 `10` / 丙 `28`；打造消耗 `100` 灵尘 + `15,000` 银两，品阶权重 `戊 20 / 丁 35 / 丙 30 / 乙 13 / 甲 2`）；穿戴即同步 3D 素衣纸娃娃外观。
2. **六类宝石与安全/潜能分层（`gems.toml`）**：
   - 6 种属性宝石（`赤阳石` 物攻、`玄灵珠` 法攻、`玄铁晶` 物防、`碧玉髓` 法防、`流风石` 速度、`长生琥珀` 气血）按槽位约束镶嵌，**2 合 1 指数合成（`synth_ratio = 2`）**；
   - **Lv1–6 安全装（`max_safe_level = 6`）**：永不因帮战销毁，6 部位全 Lv6 折合 `192` 颗 Lv1 宝石（约 1 个活跃周预算 `196~252` 颗）；
   - **Lv7–10 潜能激活（`max_potential_level = 10`）**：需显式触发潜能激活方可突破 6 级，额外提供装备主副属性 `+12% / +22% / +35% / +50%`；**帮战结算时未续契的已激活潜能装备连同宝石与点化原子销毁**；
   - **太虚定灵玉（甲品可交易至宝）**：施加于潜能装备可将销毁顺延至下一次世界帮战结算，持续持有即可无限次续期（产出渠道仅限 `M10` / 六十四卦 / 帮战拍卖，单帮每周期供给目标 `<= 0.85` 枚）。
3. **四系点化共鸣与装备燃烧（`enlightenment.toml` / `equip_forge/burn.rs`）**：
   - 四大点化流派（`炎阳` 物攻、`疾风` 速度、`青莲`、`幽冥`）随装备品阶随机取值，穿戴同流派 `2 / 4 / 6` 件触发共鸣加成；
   - 装备燃烧需二次确认开启并提升面板与燃烧流光外观，受续燃灵药维护与帮战结算规则约束，燃烧状态锁定禁交易。
4. **统一物品主数据、包裹与自由交易门禁（`inventory/` / `market/gate.rs`）**：
   - 全部唯一实例（装备/法器/灵兽）由 `ItemUidAllocator` 携带域标签防跨表伪造，堆叠物品与容器按统一主字典路由；
   - **交易红线**：仅 **丙 / 乙 / 甲品**（`Grade::is_tradable()`）及 **Lv5+ 宝石**（`tradable_min_level = 5`）允许上架自由市场/摆摊/P2P；`戊 / 丁` 品、绑定物品与已燃烧资产一律返回 `GradeBelowATradeForbidden` 拦截；
   - 自由交易行与摆摊统一回收 **5% 银两交易税（`market_tax_pct = 5`）**；帮战内部拍卖税率 **8%（`war_auction_tax_pct = 8`）**。
5. **7 日帮战消耗周期（`war_epoch_days = 7`）**：
   - Day 1–6 日常 7 大玩法积累银两、宝石、点化石、锻材与丹药；Day 7 帮战集中爆发与潜能/燃魂/法器充能消耗，形成通胀防线。

## 关键状态与异常

- **状态**：未鉴定胚子、安全装（Lv0–6）、已激活潜能装（Lv7–10，带/不带定灵玉续契）、燃烧态、上架冻结态（防重复上架与销毁逃逸）。
- **异常与红线**：未激活潜能尝试镶嵌 Lv7+ 宝石、跨槽位非法镶嵌、低品/燃烧资产上架、幂等键冲突（`IdempotencyConflict`）均在 ACID 事务内原子拒绝，保证零复制与零负余额。

## 关联逻辑模块

- [AGENTS.MD](../../../AGENTS.MD) — `crates/game-data`（`economy_model.toml`、`equipment.toml`、`gems.toml`、`enlightenment.toml`、`items/`）、`crates/game-core`（`equipment*.rs`、`gems.rs`、`enlightenment.rs`、`potential_settlement.rs`、`items.rs`）、`crates/game-server`（`inventory/`、`equip_forge/`、`market/`、`loot.rs`）
