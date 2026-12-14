Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# 《仙盟斩道》能力地图（Features Index）

> 仓库顶层逻辑架构与 Crate 边界见 [AGENTS.MD](../AGENTS.MD)。

## 核心玩法（gameplay/）

- [10v10 回合战斗与组队阵法](./gameplay/combat-and-formation/index.md) — 四大门派技能、5 人+5 宠回合制规则、24 法器、9 类丹药抗性、阵法克制与指挥标记
- [天干五阶装备、统一包裹与经济周期](./gameplay/equipment-and-economy/index.md) — 无等级天干五阶装备与素衣换装、宝石潜能与太虚定灵玉、点化共鸣、统一包裹、丙+ 交易行/摆摊/P2P 与 7 日帮战消耗循环
- [灵兽养成与万灵栖境](./gameplay/pet-system-and-realm/index.md) — 32 种灵兽与 86 技能、三因子综合评级、合宠/化灵丹/燃魂，以及万灵栖境暗雷抓宠与整点丙+ 明雷首领
- [独立生活技能体系（XianLife）](./gameplay/life-skills/index.md) — 四系唯一专精、对战精力闭环、灵符制作与委托托管交易、周榜结算与反垄断加成
- [全对话挑战星级难度体系（XianTier）](./gameplay/challenge-star-tiers/index.md) — `1★ 戊-` 至 `7★ 甲+` 真实配装/灵兽映射、全服 7 大 NPC 对话挑战统一选星、入场锁星与四通道奖励倍率
- [帮派领地与 50% PVP 帮战](./gameplay/guild-war-and-pvp/index.md) — 开放 PVP 地图锁、帮派宣战与每周帮战匹配/结算、潜能装与燃魂宠原子消耗、领地增产与战利品拍卖
- [全链路新手指引与语料闭环（XianGuide）](./gameplay/newbie-guide/index.md) — 创角至毕业 8 章节引导、交互演练/测验/聚光灯教练、起步包红线与三模态 AI 训练语料导出

## 平台、工具链与运维（platform/）

- [Native 与 WASM 纯 Rust 客户端 UI](./platform/client-and-wasm-ui/index.md) — 零巨图程序化渲染与 WebAudio、全量 `egui-wgpu` 统一交互、捏脸/战斗演出回放与 WASM 包体门禁
- [XianForge 程序化素材与音频工作站](./platform/asset-studio/index.md) — CUI REPL 与 Web 控制台（`:8765`）、6 大视觉品类/声明式国风音频/2.5D 地图蓝图、3D 部位微调与自动质检
- [Agent 自动化 CLI、反作弊与千人集群](./platform/agent-cli-and-fleet/index.md) — `xianmeng-cli` 单行 JSON 契约、128-bit 幂等键、零泄露脱敏错误码、Playbook 宏、`xian-shield` 联动与 `agent-fleet`
- [对战 AI、XianArena 与训练评测管线](./platform/ai-arena-and-training/index.md) — Utility/Boss/Neural/DynaReason 热切换、XianArena 10v10 平衡与跨语言语义 Tokenizer、`sim-bench` 与三模态 Smoke 基准
- [服务端配置、Turso 持久化与部署运维](./platform/ops-and-deployment/index.md) — `server.toml` 校验、纯 Rust Turso MVCC/WAL 与 SQLite 迁库对账、Admin 帮战/热备 API（`VACUUM INTO`）与自包含发布打包

## Changelog

- [changelog](./changelog/) — 按日期记录具有长期检索价值的结构与功能变更
