# XianArena 跨补丁泛化语义编码规范 (`TOKENIZER_SCHEMA_VERSION = 1`)

本规范定义 **Rust 推理/模拟端**（`crates/xianarena/src/ml/tokenizer.rs`）与 **Python 训练端**（`python/xianarena_ml/tokenizer.py`）的 100% 严格一致张量契约（浮点最大误差 `< 1e-6`），确保专有对战神经网络通过**读懂人物/召唤兽技能、特性、法器与药品的连续机制参数**来做决策，在装备或技能数值热调整（`BalancePatch`）后无需修改网络拓扑即可零样本/少样本泛化。

---

## 一、核心维度契约常量

| 张量名称 | 形状 (`dtype = float32`) | 说明 |
| :--- | :---: | :--- |
| `global_ctx` | `[16]` | 回合进度、PVP/帮战/PVE 类型、双方存活英雄/宠数、平均血线、封印与减伤阵状态 |
| `entities` | `[20, 64]` | 己方 5 英雄 (`0..5`) + 己方 5 活跃宠 (`5..10`) + 敌方 5 英雄 (`10..15`) + 敌方 5 活跃宠 (`15..20`)，固定观察者相对视角 |
| `bench_pets` | `[10, 16]` | 己方最多 10 个替补宠槽位特征（按 `(owner_slot, loadout_slot)` 确定性排序） |
| `semantic_catalog` | `[77, 48]` | 由 `crates/game-data/data/*.toml` 动态编译的全量机制语义库（普攻/防御/保护/5 召唤槽 + 26 人物技 + 10 宠主动技 + 24 法器 + 9 药品） |

---

## 二、张量逐维定义

### 1. 全局上下文 Token `global_ctx[16]`
- `[0]` `min(turn / 50.0, 1.0)`
- `[1]` `is_pvp` (`1.0` / `0.0`)
- `[2..5]` `context` one-hot：`[2]=GuildWar`, `[3]=PvpWild`, `[4]=PveActivity`
- `[5]` `ally_alive_heroes / 5.0`、`[6]` `ally_alive_pets / 5.0`
- `[7]` `enemy_alive_heroes / 5.0`、`[8]` `enemy_alive_pets / 5.0`
- `[9]` `ally_avg_hero_hp_pct`、`[10]` `enemy_avg_hero_hp_pct`
- `[11]` `ally_sealed_heroes / 5.0`、`[12]` `enemy_sealed_heroes / 5.0`
- `[13]` `ally_has_magic_ward`、`[14]` `ally_has_phys_ward`、`[15]` `enemy_has_any_ward`

### 2. 20 战位实体 Token `entities[20, 64]`
- **观察者相对排布**：行 `0..5` 为观察方英雄，行 `5..10` 为观察方前排宠，行 `10..15` 为敌方英雄，行 `15..20` 为敌方前排宠。
- **零泄漏硬规则（`PartialObs` 模式）**：敌方行 `10..20` 的 `[18..28]`（MP/怒气/8 维精准属性）与 `[56]`（替补宠数）严格置 `0.0`，`[55]` 与 `[57]` 仅使用公开 `EnemyRevealedIntel` 已揭示计数。
- 通道布局：
  - `[0]` `present`, `[1]` `is_ally`, `[2]` `is_pet`, `[3]` `alive`, `[4]` `(slot % 5) / 4.0`
  - `[5..9]` 4 职业 one-hot (`Lingxu`, `Tianjian`, `Xuanlei`, `Jishi`)
  - `[9..14]` 5 召唤兽原型 one-hot (`pet_yunling`, `pet_xuanjia_turtle`, `pet_jiuwei_fox`, `pet_cangyuan_chi`, `pet_moyu_golem`)
  - `[14]` `hp_pct`, `[15]` `min(hp/10000, 2.0)`, `[16]` `min(max_hp/10000, 2.0)`, `[17]` `min(shield/max_hp, 1.0)`
  - `[18]` `mp_pct`, `[19]` `min(rage/150, 1.0)`
  - `[20..28]` `patk/2500`, `pdef/1800`, `matk/2500`, `mdef/1800`, `spd/1500`, `crit_pct/100`, `seal_hit/100`, `seal_res/100`
  - `[28]` `summons_used/5`, `[29]` `medicines_used/10`, `[30]` `turn_medicines_taken/5`
  - `[31]` `is_stealthed`, `[32]` `has_perception`, `[33]` `is_taunting`
  - `[34..54]` 20 维标准战斗状态剩余回合归一化 (`min(turns/5.0, 1.0)`)
  - `[54]` 速度序归一化 (`1.0 - rank/19.0`), `[55]` 法器槽位/已揭示法器比例, `[56]` 剩余替补宠比例, `[57]` 可用/已揭示技能比例, `[58]` `is_omniscient`
  - `[59..64]` 5 维召唤兽核心特性位 (`double_strike`, `magic_burst`, `blessed_revive_*`, `iron_shell/guardian_shield`, `swift_feed`)

### 3. 替补宠池 Token `bench_pets[10, 16]`
- `[0]` `present`, `[1]` `owner_slot/4`, `[2]` `loadout_slot/4`, `[3]` `defeated`, `[4]` `deployed_once`
- `[5..10]` 5 原型 one-hot
- `[10]` 品级 (`C=0.25, B=0.50, A=0.75, S=1.00`), `[11]` `aptitude/150`
- `[12..16]` 4 定位标志 (`speed_support`, `turtle_tank`, `magic_finisher`, `physical_burst/shield_guard`)

### 4. 参数化机制语义库 `semantic_catalog[77, 48]`
- 确定性编号：`0=basic_attack`, `1=defend`, `2=protect`, `3..8=summon_slot_0..4`, `8..34=26 Hero Skills`, `34..44=10 Pet Skills`, `44..68=24 Artifacts`, `68..77=9 Medicines`。
- 48 维机制参数向量：
  - `[0..5]` 来源类别 one-hot (`Core`, `HeroSkill`, `PetSkill`, `Artifact`, `Medicine`)
  - `[5..16]` 11 维行动语义 (`PhysicalAttack`, `MagicAttack`, `Seal`, `Heal`, `Revive`, `Cleanse`, `Buff`, `Debuff`, `CounterStance`, `ChargeUp`, `Utility`)
  - `[16..24]` 8 维目标域 (`SelfOnly`, `EnemySingle`, `EnemyMulti`, `EnemyAll`, `AllySingle`, `AllyMulti`, `AllyAll`, `AllyDead`)
  - `[24]` `max_targets/5`, `[25]` **`power_pct/200`**, `[26]` `hits/3`, `[27]` `mp_cost/200`, `[28]` **`rage_cost/150`**, `[29]` **`speed_factor/2`**, `[30]` `ignore_def_pct/100`, `[31]` `rest_after_use`, `[32]` `cooldown_turns/5`, `[33]` `min(duration_turns/5, 1.0)`, `[34]` `is_permanent`, `[35]` `pvp_consumes_charge`
  - `[36..48]` 12 维细分战术语义标签（封印、净化、复活、治疗、回蓝、护盾、增速/减速、增攻/降攻、增防/破防、控怒、禁疗/灼烧、保隐/感知）。

---

## 三、动作索引往返与跨语言 Golden 校验

- 任意单位的合法 `TurnCommand` 确定性映射为二元组 `(catalog_idx: 0..77, target_entity_idx: 0..20)`（对于无目标或自身目标动作固定指向 `actor` 的实体行 `0..10`），并通过 `decode_action_index` 实现 100% 无损往返。
- 跨语言测试 `crates/xianarena/tests/semantic_tokenizer.rs` 导出真实 10v10 战局 Golden Bundle 并调用 `python3 python/xianarena_ml/tokenizer.py --verify-golden <file>` 强制验证 `max_abs_diff < 1e-6`。
