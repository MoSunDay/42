# 宠物核心养成与消耗规范：合宠（9 技）、灵丹升阶与世界级帮战燃烧

> 目标：打造兼具「三维综合定级成长」「合宠追梦爽感」「灵丹无损升阶平滑度」与「世界级帮战燃魂消耗循环」的完整宠物生态，并严守「宠物成型快、终极形态仍弱于同阶潜能成型人物」与「乙品及以上可交易」双核心红线。

---

## 零、宠物综合评级公式（天资 + 技能个数 + 技能等级 = 甲/乙/丙/丁/戊）

宠物不采用单一资质定档，而由确定性纯函数 `evaluate_pet_rating(data, aptitude, skills)` 根据三要素实时算出 **综合评分（满分 300）** 并映射至天干五档（全部参数配置于 `pets.toml` 的 `[rating_formula]`）：

1. **天资分（`0 ~ 100` 分）**：`round((aptitude - 58) / (130 - 58) * 100)`，裁剪至 `[0, 100]`。
2. **技能个数分（`0 ~ 90` 分）**：按 `0..=9` 格查表 `[0, 8, 16, 24, 32, 42, 52, 64, 76, 90]`，体现 6~9 技合宠稀缺价值。
3. **技能等级分（`0 ~ 110` 分）**：低级一般技 `+3/个`、高阶一般技 `+10/个`（每吃 1 颗化灵丹固定 `+7` 分）、特殊技能 `+20/个`（上限 2 个）。
4. **综合评级阈值（严格递增，缺一维度难以冲甲）**：
   - **`戊 (Wu)`**：`0 ~ 74` ｜ **`丁 (Ding)`**：`75 ~ 119` ｜ **`丙 (Bing)`**：`120 ~ 164` ｜ **`乙 (Yi，可交易)`**：`165 ~ 234` ｜ **`甲 (Jia，可交易)`**：`235 ~ 300`。
   - *边界校验*：满天资(130)+2低技 = `122`（丙，杜绝光板混甲乙）；极低天资(65)+9技全高双特 = `210`（乙，天资不足难成甲）；天资100+6技(5低1特) = `145`（丙），喂 3 颗灵丹升至 `166` 即晋升 **乙品** 解锁交易；天资118+7技全高双特 = `237`（**甲品**）；天资130+9技全高双特 = `300`（满评分甲品）。
5. **动态重算时机**：生成、洗炼天资、合宠、低级灵诀打书、吃化灵丹后均自动重算 `rating_score`、`grade` 与 `tradable = grade.is_tradable() && !burn_active`（**开启燃烧不改变基础评级**）。

---

## 一、合宠系统（炼灵 · 最多 9 个技能）

### 1. 前置规则与防漏洞红线
- **材料**：选择 2 只不同灵兽作为 **主宠（Main）** 与 **副宠（Sub）**，消耗银两 `25,000`（经济回收池）。
- **硬拒绝条件**：
  - 任一灵兽处于 **已燃烧状态（`burn_active == true`）** → 严禁合宠（彻底封堵“燃烧打完半周期再合宠洗白销毁标记”的逃逸漏洞！）；
  - 任一灵兽已上架交易行或处于战斗锁定中 → 拒绝；
  - 已在战前 5 槽编队中 → 确认后自动卸下对应编队槽。

### 2. 原型、天资重算与三维综合重定品
- **原型继承**：结果灵兽的 `archetype_id` / `role` / 3D 造型：**主宠 65% / 副宠 35%**。
- **天资重算**：
  - 取主副宠天资均值 `avg_apt = (apt_main + apt_sub) / 2.0`；
  - 叠加对称偏正三角随机波动 `delta ∈ [-8%, +12%]`，裁剪至 `[58, 130]`；
  - **双甲保底**：若主副宠均为 **甲品**，结果天资下限保底不低于 `102`（确保双甲合宠保持高天资基底）；
- **综合重定品**：待下方第 3 步合并完最终技能列表后，调用统一纯函数 `evaluate_pet_rating(new_aptitude, new_skills)` 由 **新天资 + 新技能个数 + 新技能等级** 共同评定最终 `rating_score` 与 `戊 / 丁 / 丙 / 乙 / 甲` 品阶，并刷新 `tradable = grade.is_tradable()`（**乙/甲自动可交易**，戊/丁/丙绑定）。

### 3. 技能池合并与 9 技能上限算法（确定性 RNG）
1. **联合去重**：合并主宠与副宠技能列表：
   - 相同 `family_id`（含同族低级与高阶碰撞）自动合并为 1 条，且**优先保留高阶版本**；
   - 玩家可在合宠前用低价普通低级灵诀「垫书」消除主副宠重合技能，最大化合宠联合池容量！
2. **分阶继承判定**：
   - **特殊技能池**（联合池内全部 `Tier::Special`）：每项独立以 **`30%`** 概率通过继承判定；若通过数 `> 2`，按确定性洗牌随机保留 **2 项**（`MAX_SPECIAL_SKILLS = 2`）。
   - **一般技能池**（联合池内全部 `Tier::Low | Tier::High`）：按阶梯概率独立判定继承（基准 `38%`，当已继承技能达到 `>= 6` 格时略微衰减至 `28%`，达到 `8` 格时为 `20%`，使 7~9 技能具备极高稀有度与交易溢价！）。
3. **保底与 9 技硬上限**：
   - 若总继承数 `< 2`，从联合池（不足则从结果原型天生池）补足至 **2 技保底**；
   - 若总继承数 `> 9`，优先保全通过判定的特殊技能（至多 2 项），其余一般技能按确定性洗牌截断至总计 **9 个技能（`MAX_PET_SKILLS = 9`）**。
4. **ACID 事务与谱系审计**：
   - 在 SQLite `BEGIN IMMEDIATE` 单事务中删除主副宠、插入新生灵兽（`generation = max(g_main, g_sub) + 1`，`lineage_json` 记录双亲 ID/品阶/技能数）、扣银两、写 `audit_logs("pet_fusion")` 并返回完整结果事件 `PetFusionResult`。

---

## 二、灵丹系统（化灵丹 · 随机把 1 个低级技能转为高级）

### 1. 核心机制（无损安全升阶，绝不毁特殊技能）
- **道具定义**：**「化灵丹」（`pet_skill_upgrade_pill`，乙品可交易）**，堆叠存储于 `inventory_stacks(item_kind = 'pet_pill')`。
- **使用流程（`ClientMsg::UsePetUpgradePill { pet_id }`）**：
  1. 校验灵兽归属且未上架交易行（燃烧灵兽若尚有低级技仍可喂丹，不阻塞临战补强）；
  2. 扫描灵兽技能列表，筛出所有 `tier == Tier::Low` 的一般技能组成候选集 `low_skills`；
  3. 若 `low_skills` 为空（已全部为高阶一般技 + 特殊技），**拒绝请求（`PetNoLowSkillToUpgrade`）且不消耗灵丹**；
  4. 从 `low_skills` 中**等概率随机抽取 1 项**，原地替换为同 `family_id` 的 **`Tier::High` 高阶技能**（槽位顺序不变、其他技能与特殊技能 100% 不受影响）；
  5. 立即重算 `CombatStats` 与 **三维综合评级 `evaluate_pet_rating`**（单颗灵丹固定提升 `+7` 技能等级分，若跨越阈值如 `丙→乙 / 乙→甲` 则同步晋升品阶并刷新 `tradable`），写入 `audit_logs("pet_upgrade_pill")`，下发更新后 `CharSnapshot` 与反馈事件 `PetSkillUpgraded { pet_id, from_skill_id, to_skill_id, old_grade, new_grade, new_rating_score }`。
- **低级灵诀打书配套（`ClientMsg::LearnPetBook { pet_id, skill_id }`）**：
  - 仅支持 **低级一般技能书（灵诀）**，主要用于合宠前垫书去重或替换不需要的低级技能；
  - 若当前技能数 `< 4` 有递减概率（`40% / 25% / 15%`）直接开新格，否则随机顶替 1 个现有技能（不会顶替已存在的同族高阶技，且单宠不会产生同族重复）。
- **经济定位**：一只 9 技能（2 特 + 7 低）胚子毕业需消耗 **7 颗化灵丹**；化灵丹主产自二十八宿、太虚秘境、六十四卦及帮战胜利拍卖池，稳定锚定乙+ 自由市场核心流通。

---

## 三、宠物燃烧系统（燃魂 · 全属性 +10%，世界级帮战后消失）

### 1. 激活规则与属性增益
- **触发接口**：`ClientMsg::IgnitePetBurn { pet_id, confirmed: bool }`，客户端必须弹出强警告二次确认框，服务端强制校验 `confirmed == true`。
- **属性提升**：燃烧激活后（`burn_active = true`, `burn_war_epoch = current_war_epoch`），灵兽 **7 维基础战斗属性（HP / MP / 物攻 / 物防 / 法攻 / 法防 / 速度）统一提升 `+10%`**（`stat = round(base_with_passives * 1.10)`）。
  - **强弱红线核算**：
    - 未燃烧甲品满资质 (130) 灵兽 ≤ 6 级安全套成型人物 `82%`；
    - 燃烧 (+10%) 甲品满资质灵兽最高达安全套人物 `~88%~90%`，但仍严格低于世界级帮战中佩戴 **7~10 级潜能装备（+12%~+50% 装备主属性）** 的主力人物（控制在潜能人物 `70%~80%`），绝不喧宾夺主。
- **反逃逸硬锁定**：
  - 已燃烧灵兽强制 `tradable = false`，**禁止上架交易行、禁止 P2P 交易、禁止作为合宠材料、禁止放生返洗炼丹**；
  - UI、2.5D 大世界/战斗场景与单位详情浮窗均高亮 **炽金烈焰流光与「燃」印记**。

### 2. 世界级帮战结算原子消失（与装备潜能统一引擎）
- **仅世界级帮战触发销毁**：日常 PVE、二十八宿、六十四卦、太虚秘境、九重问道塔、论道演武及野外普通 PVP **均不会**消耗或销毁已燃烧灵兽；燃烧加成持续陪伴整个备战周期，直至当期 **世界级帮战（Global Guild War Epoch Settlement）** 结束瞬间统一燃尽消失！
- **全位置零逃逸扫描**：升级 `WarSettlementEngine` 与 `tx_settle_war_epoch_potential`（统一事务处理装备潜能 + 宠物燃烧）：
  - 全库扫描 `character_pets WHERE burn_active = 1 AND destroyed_epoch IS NULL AND COALESCE(burn_war_epoch, 0) <= ?war_epoch`（覆盖出战编队、宠栏、仓库、异常锁定等所有位置）；
  - 原子置 `destroyed_epoch = war_epoch`、`loadout_slot = NULL`、`locked_for_listing = 0`，若存在异常活跃挂单同步置 `destroyed`；
  - 写入 `audit_logs("war_pet_burn_destroyed")`，并扩展 `WarSettlementReport` 新增 `destroyed_pets_count: u32` 与 `personal_pets: Vec<PetBurnSettlementItem>` 推送给每位受影响玩家；
  - 严格幂等：重复调用同一 `war_epoch` 结算返回 `already_settled = true`，绝不误伤下期新燃烧灵兽；
  - 预留配置开关 `pets.toml::burn_allow_jade_extension = false`（默认严格消失，满足规则；后续若策划需要可扩展续契）。

---

## 四、协议与数据库增量设计摘要

### 1. `character_pets` 表增量字段（`0002_tiangan_grades_and_pets.sql`）
- `grade TEXT NOT NULL CHECK(grade IN ('wu', 'ding', 'bing', 'yi', 'jia'))`（由三维综合评分实时计算落库）
- `rating_score INTEGER NOT NULL DEFAULT 0 CHECK(rating_score >= 0 AND rating_score <= 300)`（天资分 + 技能数分 + 技能等级分）
- `skills_json TEXT NOT NULL DEFAULT '[]'`（结构化 `Vec<PetSkillSlot>`，取代旧 `traits_json`）
- `generation INTEGER NOT NULL DEFAULT 1`（代数，合宠递增）
- `lineage_json TEXT`（合宠双亲审计信息）
- `burn_active INTEGER NOT NULL DEFAULT 0 CHECK(burn_active IN (0, 1))`
- `burn_war_epoch INTEGER`
- `destroyed_epoch INTEGER`（世界级帮战燃尽归档时间戳/期号）
- `CREATE INDEX idx_pets_burn_active ON character_pets(burn_active, destroyed_epoch)`

### 2. `shared-proto` 新增核心协议
- `ClientMsg` 新增：`FusePets { main_pet_id, sub_pet_id }`、`UsePetUpgradePill { pet_id }`、`LearnPetBook { pet_id, skill_id }`、`IgnitePetBurn { pet_id, confirmed }`、`ReleasePet { pet_id }`；
- `ServerMsg` 新增：`PetFusionResult { new_pet, consumed_ids }`、`PetSkillUpgraded { pet_id, from_skill_id, to_skill_id, updated_pet }`；
- `PetSnapshot` 扩展：`skills: Vec<PetSkillSlotView>`、`rating_score: u16`、`rating_breakdown: PetRatingBreakdown`（天资分/技能数分/技能等级分）、`generation: u16`、`burn_active: bool`、`burn_war_epoch: Option<u32>`；
- `CharSnapshot` 扩展：`pet_upgrade_pills: u32`（化灵丹数量）、`pet_skill_books: Vec<PetBookStack>`。
