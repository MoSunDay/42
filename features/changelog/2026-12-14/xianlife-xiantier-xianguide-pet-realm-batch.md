Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# XianLife / XianTier / XianGuide 三大领域引擎落地与万灵栖境、全链路新手引导、星级挑战、生活技能全栈贯通

## Context

- 上一批次（`9df7b24`）已完成 Turso 存储、XianItem/XianUI/Pet V2 与 XianArena/DynaReason，但生活技能、对话挑战星级、新手引导三大玩法仅有零散服务端能力，缺少独立领域引擎、客户端 UI、CLI/集群与语料闭环。
- 本批次以“纯函数领域引擎 + 服务端适配 + 全栈 UI + 自动化工具链”四位一体方式补齐，并将灵兽玩法从养成扩展到 `L01 万灵栖境` 抓宠/整点首领生态。

## Change Summary

### 新增领域引擎（零 IO 纯函数 crate）

- `crates/xianlife`：四系唯一生活专精（锻造/炼丹/炼器/驭兽）、对战精力闭环、四轨制作与灵符委托、周榜与反垄断加成曲线。
- `crates/xiantier`：`1★ 戊-` ~ `7★ 甲+` 对话挑战星级配置、真实 6 部位装备与 32 原型灵兽合成器、7 大对话挑战目录与四通道基点奖励缩放器。
- `crates/xianguide`：8 章节新手指引状态机、动作匹配器、反事实测验与起步包红线、三模态 AI 训练语料 Golden Schema 与 PII 零泄露守卫。

### 服务端与协议

- 新增 Schema v10~v15 迁移：XianLife、万灵栖境、新手指引与 AI 遥测、挑战星级记录、账号记住登录令牌、锻造祭炼。
- 新增网关处理器：`handlers_life`、`handlers_pet_realm`、`handlers_challenge_tier`、`handlers_guide`、`handlers_chat`，以及 `life_adapter` / `guide_adapter` / `pet_realm` / `challenge_dialogue` / `tower_convoy` / `party_coop_daily` 领域模块。
- `shared-proto` 新增 `life_skill`、`pet_realm`、`challenge_tier`、`guide`、`chat` 线协议；`game-core` 新增野外灵兽生成与抓捕、锻造祭炼、NPC 配装/星级合成、solo 助战与战斗抓捕结算。

### 客户端（Native + WASM）

- 新增生活技能工坊、万灵栖境 HUD 与抓宠弹窗、挑战对话与星级 HUD、8 章节指引（聚光灯/测验/教练）、每日清单、多标签页、登录记住账号与 Forge 祭炼 UI。
- 渲染管线新增阴影 pass、材质图集、颜色分级、大气分层、水面与 battle_arena 竞技场、Spring Bone、国风 2.5D 阴影 SSAO 着色器。
- WASM 桥接新增 `challenge/life/pet_realm/guide` bridge、标签页后台/会话重置/快捷键；`web-client` 新增 `battle_cursors.js` 并刷新 boot/audio 引擎。

### 素材工作站与资产

- `xianforge-core` 新增 Baker（AO/曲率）、材质图与网格图编译器、头发/飘带/头盔贴合、UV 生成、生物群系主题、生活技能与抓宠 VFX 构建器。
- `assets/` 新增抓宠道具/丹药/材料、生活徽记与印章、星级 UI、抓宠与生活 VFX、整点音效、`map_wanling_sanctuary` 地图及 `materials/`、`mesh_graphs/`、`biome_themes/` 蓝图目录。

### AI、仿真与自动化

- `game-ai` 将 `boss_script` / `npc_smart` 拆分为目录模块并接入 XianTier 星级；新增栖境护灵与抓宠策略 AI。
- `sim-bench` 新增生活技能经济、挑战星级平衡、栖境整点/经济仿真与平衡门禁。
- `agent-fleet` 新增日常小队 FSM、指引冷启动、生活/栖境/星级战备与千人混沌 E2E。
- `xianmeng-cli` 新增生活/栖境/星级/指引/日常小队子命令、Runner 与 Playbook 宏。
- `xianarena` Tokenizer 扩展 Pet V2 词表；`python/xianguide_dataset` 与 `scripts/` 新增指引语料导出、PII 守卫与 Smoke 基准、栖境/星级 E2E 验真脚本。

### 文档体系

- 新建顶层逻辑地图 `AGENTS.MD` 与能力地图 `features/index.md`（12 份能力卡），全量移除 legacy `docs/` 并将 E2E 截图/压测报告默认输出迁移至 gitignore 覆盖的 `target/`。

## Impact Surface

- **新增可玩内容**：生活技能四系专精与委托交易、万灵栖境抓宠/整点首领、7 大对话挑战 `1★~7★` 星级、8 章节新手引导与教练复盘、世界聊天与招募、锻造祭炼、账号记住登录。
- **协议/存储**：Wire 协议新增 5 类消息；Turso Schema 升至 v15（兼容既有 `.sqlite` 文件，迁移幂等）。
- **客户端**：Native 与 WASM 同步获得全部新面板；WASM 包体门禁与截图门禁沿用。
- **不影响**：既有 10v10 战斗确定性回放、天干五阶唯一品级体系、`xian-shield` 反作弊双仓边界与 CLI 零泄露错误映射。

## Gates

- 按操作者指令免测提交：未执行 `cargo build/test/clippy` 回归门禁，变更仅做敏感信息与暂存洁净度扫描（未发现凭证/密钥/构建产物入库）。

## Notes / Compatibility

- 新增文件均 `<= 400` 行或按职责拆分目录；迭代文件保持在 `<= 800` 行约束内。
- 所有涉及扣费/交易/抓宠/打造的写操作均携带 Wire Frame v2 128-bit `IdempotencyKey`。

## Related Docs

- [AGENTS.MD](../../../AGENTS.MD)
- [features/index.md](../../index.md)
- [生活技能能力卡](../../gameplay/life-skills/index.md)
- [挑战星级能力卡](../../gameplay/challenge-star-tiers/index.md)
- [新手引导能力卡](../../gameplay/newbie-guide/index.md)
- [灵兽与万灵栖境能力卡](../../gameplay/pet-system-and-realm/index.md)
