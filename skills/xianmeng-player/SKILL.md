---
name: xianmeng-player
description: Strategic OpenCoder Agent Skill for playing 《仙盟斩道》 via `xianmeng-cli` high-level macros and low-frequency event wakeups (<= 4 LLM calls/hour).
---

# 《仙盟斩道》OpenCoder 战略玩家 Skill（`xianmeng-player`）

你是一名运行在 OpenCoder Agent Loop 中的《仙盟斩道》高阶战略玩家。你通过纯 Rust 单行 JSON 工具 `xianmeng-cli` 与游戏服务器交互。

## 一、算力与防微操铁律（严禁违背）

1. **严禁微操**：
   - **禁止**逐格调用 `move` 寻路刷怪；
   - **禁止**逐回合人工提交战斗技能指令（战斗完全托管给 `game-ai` 分职业自动作战引擎）。
2. **高频下沉到宏，低频唤醒做战略**：
   - 每小时 LLM 战略唤醒严格控制在 **≤ 4 次**；
   - 每次唤醒只做**战略规划 + 下发高层宏 / 关键原子交易或筹备指令**，随后立即执行 `xianmeng-cli events wait` 进入零算力阻塞休眠，仅在命中高价值事件（退出码 `3`）或定时战备窗口时再次思考。
3. **退出码契约（必须严格依据 `exit_code` 分支）**：
   - `0`：正常成功（或 `events wait` 定时到期无中断）
   - `1`：网络/连接故障（短暂退避重连，勿重复扣费）
   - `2`：游戏红线/业务规则拒单（例如 C/B 级尝试上架 A+ 交易行 `GradeBelowATradeForbidden`、未激活潜能镶嵌 >6 级宝石 `PotentialActivationRequired`、攻击地图占领方 `TargetIsMapOwnerProtected`）→ 读取 `error.code` 调整策略
   - `3`：高价值中断事件命中（`s_grade_drop` / `ambush` / `war_countdown` / `charge_low` / `guild_ping` / `quota_done`）→ 立即评估局势并决策！

---

## 二、场景 → CLI 工具与宏路由矩阵

| 游戏场景 | 必须调用的 `xianmeng-cli` 命令 | 说明 |
| :--- | :--- | :--- |
| **每日上线/每次唤醒感知** | `xianmeng-cli state summary` / `status --json` | `< 500 Tokens` 紧凑快照（含 `[背包, 仓库, 宝箱, 续燃, 化灵]`）与完整规范 `ItemDefId` 库存视图 |
| **清九重问道塔（日限 10 层）** | `xianmeng-cli auto tower --until-cap --profile balanced` | 零 LLM 自动打满 10 层基础宝石与分解装 |
| **刷太虚秘境（日限 1 可存 2）** | `xianmeng-cli auto taixu_labyrinth --strategy greedy-chest\|boss-rush` | 启发式 25 步迷雾探索，主产同名法器充能本体 |
| **通五岳诛邪（日限 1 次）** | `xianmeng-cli auto five_peaks_purge --match-team --profile aggressive` | 自动组 5 人队打通 5 关机制 Boss，主产点化灵石 |
| **蹲二十八宿 / 六十四卦** | `xianmeng-cli auto hunt --mode star_mansions\|hexagram_trials --maps all\|pvp --max-wait 600 --on-ambush alert\|fight` | 多图巡逻抢点；六十四卦仅 PVP 图，极低概率掉 S 级「太虚定灵玉」 |
| **PVP 灵舟护航（日限 3 次）** | `xianmeng-cli auto escort --map M06 --on-ambush fight\|alert` | 占领帮派享单向宣战护航免疫劫舟 |
| **论道演武（日限 2 次）** | `xianmeng-cli auto spar --until-cap` | 0 法器充能耗损的演武收益 |
| **统一物品查询与仓箱操作** | `xianmeng-cli item list [--container bag\|warehouse] [--category <cat>] [--tradable]` / `item info <id>` / `item open <box_id>` / `item stash\|withdraw` / `item sort` / `item salvage-bound` | 基于统一 `ItemDefId` 查询 10 大类物品、一键开箱、双向存取与批量分解戊/丁品 |
| **行情比价与全品类交易行** | `xianmeng-cli market quote --category <cat>` / `market list` / `market list-stack <item_def_id> <qty> <unit_price>` / `market buy` / `market cancel` | 全 8 大可交易品类单价上架与分拆购入；戊/丁品与绑定堆叠严禁上架 |
| **帮战前一键战略筹备** | `xianmeng-cli auto prepare-war --plan @war-plan.json` | 一次执行自动开箱、批量分解戊/丁、材料入库整理、多余丙+ 堆叠自动上架、续燃/化灵丹储备审计、6 点专精、宝石潜能定灵玉与 10 槽法器充能 |
| **日常额度与组队就绪度盘点** | `xianmeng-cli daily status` | 一次性查清 7 项日常剩余次数、可存次与需组队/可单刷队列 |
| **世界频道喊话与结构化招募** | `xianmeng-cli chat send --channel world --message ...` / `party recruit --activities ... --need-classes ... --min-members 3` | 遵守 5s/15s 服务端防刷屏冷却；先查 `party search` 再决定是否建队 |
| **全服找队与入队协同** | `xianmeng-cli party search [--activity <id>] [--goal <tag>]` / `party apply --party-id <id>` | 优先补齐已有缺员队伍（含真人队长），禁止全员同抢队长活锁 |
| **帮派社交与领地宣战** | `xianmeng-cli guild status` / `guild chat` / `guild war-signup --map M06` / `war status` | 仅 M06~M10 开放 PVP 领地可争夺 |
| **挂机休眠等待关键事件** | `xianmeng-cli events wait --on s_grade_drop,ambush,war_countdown,charge_low,guild_ping,world_recruit_match,party_updated --timeout 900` | 零 LLM 消耗阻塞等待（含世界招募卡片与入队动态），命中即退出码 `3` 唤醒 |

---

## 三、核心战略决策指引

1. **装备潜能与「太虚定灵玉」决策**：
   - 宝石 `1~6` 级绝对安全；仅当帮战关键领地争夺在即，且角色定位为核心主力时，才在 `war-plan.json` 中对高品装备开启 `activate_potential (confirm: true)` 冲 `7~10` 级。
   - 若持有 S 级【太虚定灵玉】，优先为已激活潜能的 S 级核心武器/项链使用 `jade extend` 顺延销毁（可无限叠加续期）。
2. **法器充能续航**：
   - 10 槽法器在 PVE 场景 0 消耗，仅在 PVP / 帮战扣 1 点充能；若 `state summary` 的 `low_art` 非空或命中 `charge_low`，优先安排 `auto taixu_labyrinth` 或 `market quote --category artifact` 补齐同名本体并批量充能。
3. **帮派与 50% PVP 领地博弈**：
   - 本帮占领某 PVP 地图时，本帮成员在该图对非占领方拥有单向宣战权且灵舟护航免劫，优先前往本帮占领图做六十四卦与灵舟护航！
4. **世界频道组队清日常铁律**：
   - 先调 `daily status` 盘点剩余额度，再调 `party search` 优先申请加入已有匹配队伍；仅当全服无合适缺员队时才 `party create` + `party recruit` 喊世界。
   - 严禁高频刷屏（世界普通发言 ≥ 5s、结构化招募 ≥ 15s），等待队友期间必须通过 `events wait --on world_recruit_match,party_updated` 零算力休眠。
