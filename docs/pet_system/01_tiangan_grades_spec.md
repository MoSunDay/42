# 全游戏品阶体系重构规范：「甲、乙、丙、丁、戊」全面替换 S/A/B/C/D

> 适用项目：`仙盟斩道 · 全Rust帮战回合制仙侠MMO`（`pg-01M9DKP9PDQMYSG5W91CRGJCW4`，代码库 `/home/m/42`）  
> 目标：以纯正国风天干五等品阶 **`甲 / 乙 / 丙 / 丁 / 戊`** 全面替换旧版 `S / A / B / C / D` 评级体系，覆盖宠物、装备、点化、法器、药品、至宝、交易行、数据库、全端 UI、CLI、AI 与模拟平台。

---

## 一、五档品阶映射、排序与视觉规范

旧版仅含 4 档（`C < B < A < S`），现统一升级为 **5 档确定性品阶**（Rust `Ord` 严格按低到高排序：`Wu < Ding < Bing < Yi < Jia`）：

| 新天干品阶 | 内部枚举 / TOML / DB 键 | 旧品阶对照 | 定位 | 交易行/摆摊/P2P | 推荐国风色值（`tokens.css` / `ui_theme.rs`） |
| :---: | :---: | :---: | :--- | :---: | :--- |
| **甲** | `Grade::Jia` / `"jia"` | 原 `S` | 天阶至宝 · 极品神装/满资质灵兽 | **可交易（乙+）** | 流金琥珀 `#FBBF24`（`--grade-jia` + 鎏金流光） |
| **乙** | `Grade::Yi` / `"yi"` | 原 `A` | 灵阶珍品 · 主力流通硬通货 | **可交易（乙+）** | 紫霞霓光 `#C084FC`（`--grade-yi`） |
| **丙** | `Grade::Bing` / `"bing"` | 原 `B` | 玄阶良品 · 绑定过渡与分解 | 绑定不可交易 | 青玉天蓝 `#60A5FA`（`--grade-bing`） |
| **丁** | `Grade::Ding` / `"ding"` | 原 `C` | 凡阶常品 · 日常保底产出 | 绑定不可交易 | 碧翠苍绿 `#34D399`（`--grade-ding`） |
| **戊** | `Grade::Wu` / `"wu"` | 新增 `D` | 末阶粗胚 · 初始/垫底回收 | 绑定不可交易 | 素灰石青 `#94A3B8`（`--grade-wu`） |

### 核心经济红线平移（原 A+ → 现 乙+）
1. **交易红线**：`Grade::is_tradable(self)` 改为 `matches!(self, Self::Yi | Self::Jia)`。仅 **乙品与甲品** 的装备、宠物、法器、点化灵石、高阶丹药、化灵丹、甲品太虚定灵玉（以及 ≥5 级宝石）允许交易。
2. **错误码升级**：`GameErrorCode::GradeBelowATradeForbidden` 升级为 `GradeBelowYiTradeForbidden`，统一提示 `「{grade}」品低于乙品，绑定不可交易`。
3. **严格无倒挂不变量**：全表所有 `GradeStatRanges` 必须在 `game-data::validate` 启动时强制断言：
   `wu.min <= wu.max < ding.min <= ding.max < bing.min <= bing.max < yi.min <= yi.max < jia.min <= jia.max`。

---

## 二、全游戏各系统五档数值与迁移口径

### 1. 装备系统（`crates/game-data/data/equipment.toml`）
- **副词条条数（`grade_affix_counts`）**：`wu = 0, ding = 1, bing = 2, yi = 3, jia = 4`（戊品为无随机副词条白胚，丁~甲递进 1~4 条）。
- **主/副属性与 10 类随机副词条**：原 `c / b / a / s` 区间平移至 `ding / bing / yi / jia`，在 `ding` 下方补充严格不重叠的 `wu` 区间（约为 `ding` 下限的 `82% ~ 92%`）。
- **分解与打造（`economy_model.toml`）**：
  - 绑定装备分解精铁：`戊 = 4`、`丁 = 10`、`丙 = 28`；
  - `100 精铁 + 15,000 银两` 重新打造出货权重：`戊 20% / 丁 38% / 丙 27% / 乙 13% / 甲 2%`（维持乙/甲 15% 总出货率不变，守住十期经济稳态）。

### 2. 宠物系统（`crates/game-data/data/pets.toml`，共 32 种原创灵兽原型）
与装备静态分段不同，**宠物评级由「天资（纯资质）+ 技能个数 + 技能等级（低级/高阶/特殊）」三要素综合评定**，动态决定 `甲 / 乙 / 丙 / 丁 / 戊`（详参 `03_fusion_pill_burn_spec.md` 第零节）：
- **天资范围**：连续纯资质 `58 ~ 130`（折算 `0 ~ 100` 天资分）；
- **技能个数**：`1 ~ 9` 格（阶梯折算 `8 ~ 90` 技能数分）；
- **技能等级**：每项低级一般技 `+3` 分、高阶一般技 `+10` 分、特殊技能 `+20` 分（满分 `110` 分）；
- **五档综合评级阈值（满分 `300` 分）**：
  - `戊 (wu)`：`0 ~ 74` 分（绑定，放生返 `1` 洗炼丹）
  - `丁 (ding)`：`75 ~ 119` 分（绑定，放生返 `2` 洗炼丹）
  - `丙 (bing)`：`120 ~ 164` 分（绑定，放生返 `4` 洗炼丹）
  - `乙 (yi)`：`165 ~ 234` 分（**可交易**，放生返 `7` 洗炼丹）
  - `甲 (jia)`：`235 ~ 300` 分（**可交易**，放生返 `14` 洗炼丹）
- **动态升品闭环**：宠物在洗炼天资、合宠增技、打书或吃「化灵丹」将低级技能升为高级后，均立即重算三维总分与评级（例如丙品多技胚吃灵丹后跃升为**乙品**即可解锁 `乙+` 交易行流通！）；开启燃烧仅提供战斗属性 `+10%`，不改变基础评级且强制锁定禁交易。

### 3. 点化、法器、药品与稀世至宝
- **点化（`enlightenment.toml`）**：4 大流派各补齐 `wu` 区间，`c/b/a/s` 平移至 `ding/bing/yi/jia`。
- **法器（`artifacts.toml`）**：24 件法器 `min_grade / max_grade` 全量迁移为 `wu ~ jia`；同名充能点数 `recharge_by_grade`：`wu = 1, ding = 2, bing = 3, yi = 5, jia = 8`。
- **药品（`medicines.toml`）**：原 C/A/S 丹药迁移为 `ding / yi / jia`（如青元活血散 `ding`、赤芝续脉膏 `yi`、太初复生丹 `jia`），可选增补 `wu` 基础补给散。
- **太虚定灵玉（`gems.toml`）**：`grade = "jia"`（**甲品至宝**）。
- **化灵丹（新增）**：`grade = "yi"`（**乙品可交易**，用于宠物低级技能随机转高级）。

---

## 三、数据库迁移与全栈清零清单

### 1. SQLite 平滑迁移（`migrations/0002_tiangan_grades_and_pets.sql`）
SQLite 需重建带 `CHECK` 约束的核心表并执行存量数据映射（`S→jia`, `A→yi`, `B→bing`, `C→ding`, `D→wu`）：
- `items_equipment.grade`：`CHECK(grade IN ('wu', 'ding', 'bing', 'yi', 'jia'))`
- `character_artifacts.grade`：`CHECK(grade IN ('wu', 'ding', 'bing', 'yi', 'jia'))`
- `character_pets.grade`：`CHECK(grade IN ('wu', 'ding', 'bing', 'yi', 'jia'))`
- `market_listings.grade`：**DB 级硬红线** `CHECK(grade IN ('yi', 'jia'))`
- `inventory_stacks.grade_or_level`：点化灵石与药品存量键同步转换。

### 2. 全仓受影响模块与零残留门禁
1. **Rust Crates（12 个）**：`game-data`、`shared-proto`、`game-core`、`game-server`、`game-client`（`ui_theme.rs`、`growth_panel.rs`、`social_panel.rs`、`atlas.rs` 等）、`game-ai`、`sim-bench`、`xianmeng-cli`（CLI 参数与 JSON 输出支持 `jia/yi/bing/ding/wu` 与中文 `甲/乙/丙/丁/戊`）、`agent-fleet`、`xianarena`（`loadout`、`balance`、`oracle`、`tokenizer`）、`xianforge-core/studio`。
2. **Web 前端与资产**：`web-client/styles/{tokens,base,components,workbench}.css`、`web-client/ui/*`、交易行筛选器（`全部乙+ / 仅甲品 / 仅乙品`）、XianForge 5 档国风品阶边框与 `sfx_trade_blocked` 文案（改为「丙/丁/戊绑定禁交易提示音」）。
3. **文档与 Skill**：`skills/xianmeng-player`、`docs/economy_design.md` 及游戏内公告模板（`AgentEventKind::SGradeDrop` 升级为 `JiaGradeDrop`）。
4. **CI 门禁**：新增静态检查测试，断言全游戏配置表、协议展示名、UI 文案与帮助文本中不存在任何面向玩家的 `S级 / A级 / B级 / C级 / D级` 残留。
