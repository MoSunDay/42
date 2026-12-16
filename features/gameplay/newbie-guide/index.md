Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# 全链路新手指引与语料闭环（XianGuide）

## 能力概述

提供创角后覆盖全系统的 **8 章节 31 步实操新手指引**（含互动演练、反事实测验、UI 聚光灯锚点、中文战后 AI 教练复盘与老手跳过/章节重玩），并同步沉淀零 PII 泄露的三模态 AI 训练语料导出与 Smoke 评测闭环。

## 触发方式

- **玩家交互**：新角色首次进入天京仙城（`M01`）自动激活指引追踪器（`ui/guide/`）；支持随时打开 8 章节手册重玩章节，或触发老手一键跳过。
- **CLI、集群与语料导出**：`xianmeng-cli` 指引子命令（`cli_guide.rs` / `cli_npc_bond.rs`）、`agent-fleet` 新手冷启动仿真（`guide_cold_start.rs`）、`xianguide-export` 二进制及 `scripts/{export_guide_dataset,run_ai_smoke_benchmark}.py`。

## 行为与规则

1. **8 章节全链路闭环（`newbie_guide.toml` / `newbie_guide/*.toml`）**：
   - `ch1 破境立身`（2.5D 操控/八维属性/四大门派拜师/天赋/首战）→ `ch2 仙工百艺`（XianLife 精力/唯一专精/代工）→ `ch3 神兵百炼`（打造/精鉴/3D 素衣换装/宝石潜能/点化燃烧/市场试穿）→ `ch4 万灵归心`（L01 压血封印抓宠/32 灵兽/合宠化灵燃魂）→ `ch5 仙器玄丹`（24 法器/10 槽充能/丹药抗性）→ `ch6 仙途结缘与阵法合纵`（5 人组队/5×3 阵法/指挥标记 + XianBond 63 位拟人道友结交/每日 10 人奇遇与免损 PK 切磋/奉茶赠礼/友好度邀队携固定灵兽共战）→ `ch7 问道日常与自动导航`（重塑版日常指引面板与右侧点击自动导航 + 7 大玩法与安全/PVP 地图）→ `ch8 仙盟毕业`（帮派聚义山庄 `G01`/7 日帮战/5v5 毕业演武与教练复盘）。
2. **防呆教学补给包硬红线（`starter_kit.rs` / `starter_kit_tx.rs`）**：
   - 所有章节练习补给包（`starter_kits` 与 `recovery_items`）严格强制 **`bound = true`**（永久绑定不可交易），防止小号刷指引套利冲击全服经济，并在材料误耗尽时提供防卡死恢复包。
3. **领域事件驱动与反事实测验（`matcher.rs` / `quiz.rs` / `guide_adapter/`）**：
   - 指引推进严格监听服务端真实领域事件总线（非客户端伪造完成），并持久化至 Turso Schema v12（`migrate_v12.rs`）；
   - 关键概念内置反事实知识测验与预设场景演练（`drill_runner.rs`）。
4. **三模态 AI 训练语料契约（`crates/xianguide/src/telemetry/` + `python/xianguide_dataset/`）**：
   - **Modality A**：`MacroGuideTrajectory`（宏观养成策略轨迹）；
   - **Modality B**：`CombatTutorialShard`（BC + DPO 战斗教学偏好对）；
   - **Modality C**：`DynaReason` 强类型 Rule-KB 三元组与 CoT/CLI SFT 样本（绑定 `game-data` SHA-256 指纹实现零幻觉校验）；
   - 强制执行 `contains_forbidden_pii` 零 PII 守卫，所有导出语料均经清洗、去重与分层切分。

## 关键状态与异常

- **状态**：未开始、章节步进中、演练/测验待答、老手跳过、已毕业（支持章节重玩但不重复发放一次性起步包）。
- **异常与红线**：重复领取补给包、伪造客户端步骤完成信号、未绑定物品进入起步包或语料命中 PII 敏感字段均被事务与测试红线严格拦截。

## 关联逻辑模块

- [AGENTS.MD](../../../AGENTS.MD) — `crates/xianguide`、`crates/xianbond`、`crates/game-data`（`newbie_guide.toml`、`newbie_guide/`、`npcs/`、`daily_guides.toml`）、`crates/game-server`（`src/guide_adapter/*`、`src/bin/xianguide_export.rs`、`db/migrate_v12.rs`）、`crates/game-client`（`src/ui/guide/*`）、`python/xianguide_dataset/`
