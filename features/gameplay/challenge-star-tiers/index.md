Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# 全对话挑战星级难度体系（XianTier）

## 能力概述

为全服全部 7 大 NPC 对话挑战提供透明统一的 **7 档天干星级难度（`1★ 戊-` ~ `7★ 甲+`）** 与四通道阶梯奖励倍率；敌方战斗单位不再使用黑盒浮点缩放，而是由 `crates/xiantier` 合成与玩家完全同源的真实 6 部位装备、宝石、潜能、点化、燃烧外观与经三因子验真的同阶灵兽。

## 触发方式

- **NPC 对话选星**：玩家或 Agent 发起 `OpenChallengeDialogue` 获取 `ChallengeDialogueOffer`（含各星级敌方配置摘要、奖励倍率与个人首通/最高星级），选定 `ChallengeStar` 后启动实战或入场锁星。
- **CLI 与集群**：`xianmeng-cli` 挑战子命令支持 `--star`（`cli_challenge.rs`）；`agent-fleet` 依据自身战力自动择星（`challenge_tier_prep.rs`）。

## 行为与规则

1. **7 档星级真实配装与灵兽标尺（`challenge_tiers.toml`）**：
   - `1★ 戊-`：戊品微弱装备（`0.86x`）、**0 级宝石**、无点化/燃烧、戊弱灵兽（1–2 低技）、0 法器；
   - `2★ 戊` ~ `5★ 乙`：分别对应全套 6 部位 `戊 / 丁 / 丙 / 乙` 真实装备、`2 / 3 / 4 / 5` 级宝石、阶梯点化共鸣与对应品阶灵兽；
   - `6★ 甲`：全套 6 部位**甲品装备 + 6 级满安全宝石** + 6 件甲品点化 + **甲品评分灵兽**（未燃魂）；
   - `7★ 甲+`：巅峰全燃档——全套 6 部位**甲品燃烧装备 + 10 级满宝石（潜能 `+50%`）** + 满值点化 + **甲品燃魂燃烧灵兽**（9 技含 7 高技 + 2 特技）+ 10 槽甲品法器与最高 AI 协同。
2. **全服 7 大对话挑战统一纳管（`[[bindings]]`）**：
   - `star_mansion`（二十八宿）、`hexagram_trial`（六十四卦）、`five_peaks_purge`（五岳诛邪，**入场锁星 `multi_stage_lock = true`**，保留 5 关机制解谜脚本）、`taixu_labyrinth`（太虚秘境，**入场锁星**）、`nine_heavens_tower`（九重问道塔）、`dao_sparring`（论道演武）、`pet_realm_hourly_boss`（万灵栖境整点明雷护灵，**保留野生灵兽 `preserve_pet_min_grade = "Bing"` 红线**）。
3. **四通道定点基点（`bps`）奖励倍率与防通胀红线（`reward_scaler.rs`）**：
   - 随 `1★ → 7★` 单调递增：银两倍率 `0.60x → 2.80x`、材料数量倍率 `0.65x → 2.60x`（确定性余数进位不吞奖）、高星附加掷骰与高品权重上移、稀缺甲品至宝独立封顶 `<= 2.20x`（`rare_treasure_mult_bps = 22000`）；
   - 胜场精力倍率温和联动 `0.80x → 1.35x`（仍受 `XianLife` 日软上限与 `1000` 顶封约束）。
4. **日常配额权威语义与实战/副本实时同步**：
   - `DailyQuotaEntry.banked_charges` 表示**当前总可用剩余次数**（含当日额度与跨日存次，如太虚秘境最多存 `2`），选星报价（`challenge_dialogue/offer.rs`）、客户端「日常清单」（`daily_checklist/`）与 CLI `daily status` 均直接以 `banked_charges` 为剩余次数权威口径，严禁再与 `daily_limit - used_today` 叠加双算；
   - 实时交互 PVE 胜场（`pvp/rewards.rs`、`pvp/turn_submit.rs`）在同一 `BEGIN IMMEDIATE` 事务中扣减对应活动日常配额并推送同日 `CharSnapshot`（配额耗尽后转为无重复掉落演练）；经星级对话进入「太虚秘境」（`handlers_challenge_tier.rs`）亦立即随反馈推送刷新后的 `CharSnapshot`。
5. **首通与最高星级持久化（Turso Schema v13）**：
   - `character_challenge_star_records`（`migrate_v13.rs`）持久化各角色每个挑战的最高通关星级、首通里程碑位掩码与最快回合数；同步接入 `xian-shield` 异常速通与指纹审计。

## 关键状态与异常

- **状态**：选星报价态、多关副本锁星态（五岳/太虚中途禁止切星篡改倍率）、战中星徽展示态、首通/最高星级落库态。
- **异常与红线**：非法星级越界、多关副本中途篡改星级、或 `star` 与服务端锁星会话不一致均被 `challenge_dialogue/guard.rs` 拦截。

## 关联逻辑模块

- [AGENTS.MD](../../../AGENTS.MD) — `crates/xiantier`、`crates/game-data`（`challenge_tiers.toml`）、`crates/game-ai`（`boss_script/`、`npc_smart/`）、`crates/game-server`（`challenge_dialogue/`、`loot.rs`、`db/migrate_v13.rs`）、`crates/game-client`（`ui_challenge_dialogue.rs`、`ui_battle_tier_hud.rs`）
