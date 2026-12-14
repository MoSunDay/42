Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# 帮派领地与 50% PVP 帮战

## 能力概述

围绕 50% 开放 PVP 野外地图（`M06`–`M10`）构建帮派竞争与每周领地争夺战，串联帮派报名/编队/匹配、10v10 帮战对决、战后三联动原子结算（领地易主 + 潜能装/燃烧装/燃魂宠销毁 + 胜利帮派内部拍卖分红）。

## 触发方式

- **日常 PVP 宣战**：在 5 张开放 PVP 地图（`M06 苍莽剑冢`、`M07 雷泽古墟`、`M08 昆仑冰原`、`M09 赤焰火山`、`M10 幽冥裂谷`）内发起强制/单向 PVP。
- **每周帮战调度**：按 `server.toml` `[guild_war]` 配置（默认 `schedule_cron = "0 20 * * 6"`、`war_epoch_days = 7`）周期触发，或由运维通过鉴权管理接口 `POST /admin/war/{register|prepare|battle|settle|idle}` 手动推进阶段。

## 行为与规则

1. **50% 开放 PVP 地图与领地特权（`world/pvp_lock.rs` / `territory_honor.rs`）**：
   - 安全区（`M01`–`M05` 及门派/功能地图）禁止强制 PVP；`M06`–`M10` 为高产出 PVP 领地；
   - 占领对应 PVP 地图的获胜帮派即刻获得该图**单向 PVP 宣战特权**与 **+15% 日常增产加成（`guild_owner_daily_bonus_pct = 15`）**。
2. **帮战阶段状态机（`guild_war/`）**：
   - 依次流转 `Idle → Register → Prepare → Battle → Settle → Idle`；支持帮内 5 人主力小队编组（`squads.rs`）、跨帮自动匹配（`matchmaking.rs`）与实时 10v10 战斗执行（`battle_runner.rs`），并兼容 `agent-fleet` 人机混合参战。
3. **战后三联动原子且幂等结算（`war_settlement.rs`）**：
   - **领地权移交**：同步更新 Turso 数据库与内存 `WorldManager` 领地归属，特权零延迟生效；
   - **全局消耗清零（零逃逸扫描）**：横跨 `equipped / bag / warehouse / market_listing` 全仓扫描：
     - 未施加「太虚定灵玉」续契的已激活潜能装备连同宝石/点化永久销毁；有续契者扣除 1 次续期保留至下期；
     - 已激活装备燃烧与已激活灵兽「燃魂」按结算规则原子清除/推进；
     - 向在线角色推送个性化 `ServerMsg::WarSettlement` 与最新 `CharSnapshot`；
   - **胜利帮派内部战利品拍卖**：生成甲/乙品法器、Lv5–6 宝石、甲/乙品装备胚子及 50% 概率甲品「太虚定灵玉」拍品，成交扣除 **8% 帮战拍卖税（`war_auction_tax_pct = 8`）** 后按参战战功向帮派成员分红银两。

## 关键状态与异常

- **状态**：帮战全局阶段（`Idle/Register/Prepare/Battle/Settle`）、单地图占领帮派、玩家参战战功记录、内部拍卖池状态。
- **异常与红线**：禁止通过下架/存仓/挂交易行规避潜能装与燃魂宠销毁；结算事务全量幂等，重复触发 `settle` 不会二次扣契或重复发奖；非授权调用 `/admin/war/*` 一律返回 `401 Unauthorized`。

## 关联逻辑模块

- [AGENTS.MD](../../../AGENTS.MD) — `crates/game-server`（`src/guild.rs`、`src/guild_war/*`、`src/war_settlement.rs`、`src/territory_honor.rs`、`src/world/pvp_lock.rs`）、`crates/game-core`（`potential_settlement.rs`、`pet_burn.rs`、`equipment_lifecycle.rs`）
