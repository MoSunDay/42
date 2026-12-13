# 宠物系统 v2 与全游戏天干品阶（甲/乙/丙/丁/戊）项目规划总览

- **Opencoder 主项目**：`仙盟斩道 · 全Rust帮战回合制仙侠MMO`（`pg-01M9DKP9PDQMYSG5W91CRGJCW4`）
- **控制台链接**：`http://192.168.31.159:8091/#project=pg-01M9DKP9PDQMYSG5W91CRGJCW4`
- **主代码库**：`/home/m/42`
- **设计规范文档**：
  - [01_tiangan_grades_spec.md](01_tiangan_grades_spec.md) — 全游戏「甲/乙/丙/丁/戊」替代 `S/A/B/C/D` 品阶规范与 `乙+` 交易红线
  - [02_pet_skills_catalog.md](02_pet_skills_catalog.md) — 38 对原创一般技能（76 技，参考神武零重名）与 10 项特殊技能全表
  - [03_fusion_pill_burn_spec.md](03_fusion_pill_burn_spec.md) — 宠物三维综合评级（天资+技能个数+技能等级 = 甲~戊）、合宠（最多 9 技）、化灵丹（随机低转高）与世界级帮战燃魂（+10% 战后消失）架构规范
  - [05_pet_archetypes_32_catalog.md](05_pet_archetypes_32_catalog.md) — 32 种原创国风宠物图鉴（5 大定位 / 10 地图产地 / 10 特殊技原生归属 / XianForge 12 骨架）

---

## 一、新增项目标签（挂载于 `pg-01M9DKP9PDQMYSG5W91CRGJCW4`）

| Tag 名称 | Tag ID | 用途 |
| :--- | :--- | :--- |
| `品阶重构-甲乙丙丁戊` | `tag-01M9JPNCGA4KT3CBF0HS8C9KDW` | 全游戏五档天干品阶替换与 `乙+` 交易红线迁移 |
| `宠物系统v2` | `tag-01M9JPNCGVSRF4CYCPJY22K92X` | 宠物技能体系、9 技合宠、灵丹、燃魂与全端适配 |

---

## 二、4 大新增子项（13~16）与 17 条可执行 TODO 清单

### 13 · 全游戏品阶体系重构：「甲/乙/丙/丁/戊」全面替换 S/A/B/C/D (`pi-01M9JPNCH8HVV8H0F0D5HE6R73`, `sort=130`)
- `[todo]` **重构 `game-data` 与 `shared-proto` 五档天干品阶（甲/乙/丙/丁/戊）及全量静态配置表迁移** (`pt-01M9JPNCHHKQ666VCP0JAE1M8A`)
- `[todo]` **落地 SQLite `0002` 品阶迁移与服务端 `乙+` 交易红线、分解打造、帮战拍卖全链路替换** (`pt-01M9JPNCJ2VPAAJJVVWAYTW713`)
- `[todo]` **全端 UI/WASM/`web-client`/XianForge/CLI/AI/XianArena 天干品阶适配与全仓零 S/A/B/C/D 门禁** (`pt-01M9JPNCJJYWKBBS76RAFYHE1H`)

### 14 · 宠物图鉴与技能体系重构：32 种原创灵兽、38 对一般技能（低/高）与 10 项特殊技能 (`pi-01M9JPNCK4PRRWG9WB96XR9Z8X`, `sort=140`)
- `[todo]` **扩展 `pets.toml` 至 32 种原创宠物类型（5 大定位 / 10 地图产地 / 10 特殊技原生归属）与面板红线校验** (`pt-01M9JQ845ATJ84BHHYVM68VRJH`)
- `[todo]` **设计并落地 `pet_skills.toml` 配置表与零同名红线校验（38 对一般技 + 10 特殊技）** (`pt-01M9JPNCKFY0BYTAK2H85936PR`)
- `[todo]` **升级 `PetInstance`/`PetSnapshot`/SQLite 结构化 9 技能槽位与灵兽被动属性面板计算** (`pt-01M9JPNCM1K99K75RC9E5C1GKC`)
- `[todo]` **在 `game-core::BattleEngine` 实现 38 对一般技能战斗机制与保命/幽冥/隐身/反制克制闭环** (`pt-01M9JPNCMFPBZC0T6YQ9P8YM9V`)
- `[todo]` **在 `game-core::BattleEngine` 实现 10 项特殊技能战斗机制与确定性重放回归测试** (`pt-01M9JPNCN0ACZTDRR9FSAPQPNZ`)

### 15 · 宠物深度养成：合宠（最多 9 技）、灵丹（低转高）与世界级帮战燃烧（+10% 战后消失） (`pi-01M9JPNCNDC4Z1HKT30X80CHM3`, `sort=150`)
- `[todo]` **实现合宠（炼灵）核心算法引擎（最多 9 技能、特殊技遗传上限 2、五档重定品与谱系审计）** (`pt-01M9JPNCNT1A9HCEVMYQ10W0P1`)
- `[todo]` **实现灵丹（化灵丹）随机低级转高级升阶系统及低级灵诀打书垫书配套** (`pt-01M9JPNCP891AFQS39M4FJ2AJ7`)
- `[todo]` **实现宠物燃烧系统（全属性 +10%、防逃逸锁定）与世界级帮战结算原子消失联动** (`pt-01M9JPNCPTYMV0FZV3TSH2MZYT`)
- `[todo]` **落地服务端 ACID 持久化、WebSocket 协议接线与防刷/并发/零逃逸消失集成测试** (`pt-01M9JPNCQA9CDYQ9CE0KY1MCN6`)

### 16 · 宠物全端交互工作台、AI/CLI 适配、万场平衡压测与上线验收 (`pi-01M9JPNCQQQTGEEH9A8NGSZT1R`, `sort=160`)
- `[todo]` **扩展 XianForge 12 套纯代码生物骨架、32 份宠物 YAML 蓝图与全端灵兽图鉴 UI** (`pt-01M9JQ845XKRTG77NKQXWH9YRA`)
- `[todo]` **重构 Native/WASM/`web-client` 宠物养成工作台（9 技能格、合宠炉预览、灵丹破境与燃烧二次确认）** (`pt-01M9JPNCR0KY6JR9CMA69DD569`)
- `[todo]` **打通 10v10 战斗宠技操作栏、单位详情浮窗、燃烧烈焰光环与 XianForge 纯代码 VFX/SFX 蓝图** (`pt-01M9JPNCREXQPSNYKFRM84KQCD`)
- `[todo]` **升级 `game-ai` 宠技克制策略、`xianmeng-cli` 宠养原子命令、`agent-fleet` 备战与 XianArena 语义词表** (`pt-01M9JPNCRYK38R4PY4E546CXKJ`)
- `[todo]` **执行 `sim-bench` 万场 10v10 平衡与十期经济压测并完成全仓 E2E 红线及双端零警告验收** (`pt-01M9JPNCSD8DQ839D6CGJRMF1C`)

---

## 三、推荐实施依赖顺序

1. **先落地子项 13（品阶重构）**：先行统一五档 `Grade::{Wu, Ding, Bing, Yi, Jia}` 与 SQLite `0002` 迁移，确保后续宠物数据表、合宠重定品与交易行红线全部直接建立在天干品阶之上，零返工。
2. **再落地子项 14（技能与战斗引擎）**：入表 86 项技能（38 对一般 + 10 特殊）并在 `BattleEngine` 打通所有被动/主动/克制钩子。
3. **接续落地子项 15（合宠 / 灵丹 / 燃烧 + 服务端）**：基于已验证的技能槽位与天干品阶，完成 9 技合宠、灵丹随机升阶、燃烧 +10% 与世界级帮战原子消失全链路 ACID 落地。
4. **收口落地子项 16（全端交互 + AI/CLI + 万场压测验收）**：交付 Native/WASM/Web 九宫格工作台与战斗演出、AI/CLI/XianArena 适配及 `sim-bench` 万场平衡和十期经济稳态验收。
