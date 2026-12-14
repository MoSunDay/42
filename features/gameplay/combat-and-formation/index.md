Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# 10v10 回合战斗与组队阵法

## 能力概述

提供确定性 10v10（每方 5 名人物 + 5 只出战灵兽）回合制策略战斗与 5 人自由阵法体系，覆盖实时 PVE/PVP、帮派领地战、指挥标记与 SHA-256 确定性战报回放。

## 触发方式

- **客户端与 WASM**：世界遇敌、NPC 对话挑战、PVP 宣战或帮战开打后进入实时回合战场（`ClientMsg::SubmitTurnCommand` / `BattleCommandMark`）；支持战后回放复盘。
- **Agent / CLI / 压测**：通过 `xianmeng-cli` 战斗子命令、`agent-fleet` 无头会话、`xianarena` 与 `sim-bench` 离线调用同一确定性战斗引擎。

## 行为与规则

1. **四大门派职业定位（`crates/game-data/data/classes.toml`）**：
   - `灵虚宫`（`lingxu`，封系控制与解封/禁器/断药）、`天剑阁`（`tianjian`，物理爆发点杀）、`玄雷殿`（`xuanlei`，群体法术压制）、`济世谷`（`jishi`，治疗/复活/净化续航）。
2. **10v10 战位与回合结算**：
   - 每名人物可携带最多 5 只灵兽轮换出战；回合内先按统一速度序（含 `speed_jitter_pct = 5` 波动）解析技能、普攻、防御、保护、召唤、法器与服药，全程基于 `DeterministicRng` 生成事件流与回放校验摘要。
3. **24 件战术法器与 13 种丹药抗性（`artifacts.toml` / `medicines.toml`）**：
   - 法器在 PVP 场景释放消耗 1 点充能（需同名法器本体补充），PVE 不耗充能；
   - 丹药分回血、回蓝、解封、解状态四大类，**单场每单位最多使用 10 颗（`max_per_battle = 10`）**，同回合前 2 颗无衰减（`same_turn_free_uses = 2`），第 3/4/5/6 颗起效果依次衰减 `25% / 50% / 75% / 100%`。
4. **5 人自由阵法与双向制衡（`party_formation.toml`）**：
   - 队伍上限 5 人，站位采用 `5×3` 自由网格（内置 6 套预置阵形：`一字长蛇`、`破军锋矢`、`苍鹰两翼`、`太极梅花`、`玄甲龟阵`、`鹤羽疾阵`）；
   - 5 种阵位效果（`均衡`、`输出`、`减伤`、`速度`、`血牛`）严格遵循**有增益必有对称代价**原则（如 `输出` 为伤害结果 `+15%` 且承伤 `+15%`），且 **`applies_to_pets = false`**（召唤兽仅随主人站位移动，不吃阵法数值加成）。
5. **队长跟随与指挥标记**：
   - 世界地图支持 5 人轨迹跟随（`trail_capacity = 24`、`follow_step_gap = 1`）；战斗内支持队伍集火/封印/保人等实时指挥标记同步（`crates/game-server/src/pvp/command_marks.rs`）。

## 关键状态与异常

- **状态**：准备选令、回合结算、断线重连宽限期（默认 120 秒保留活跃战局快照并支持秒级恢复）、战斗结束结算与回放归档。
- **异常与红线**：非法目标/冷却未就绪/蓝怒不足/超出 10 颗吃药上限或法器零充能均由权威服务端拒绝；回合提交超时自动回退托管策略，绝不阻塞整场 10v10 进度。

## 关联逻辑模块

- [AGENTS.MD](../../../AGENTS.MD) — `crates/game-core`（`src/battle/*`、`formation.rs`、`artifacts.rs`、`medicines.rs`）、`crates/game-server`（`src/pvp/*`、`src/party/*`）、`crates/game-client`（`src/battle_scene/*`、`src/ui/ui_battle*.rs`）
