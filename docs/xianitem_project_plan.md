# XianItem · 《仙盟斩道》统一物品主数据、唯一 ID 与全链路包裹/交易治理规划（Turso 纯 Rust 存储版）

> **关联项目**：主游戏 `仙盟斩道`（`pg-01M9DKP9PDQMYSG5W91CRGJCW4`）｜素材工作站 `XianForge`（`pg-01M9DKTJRA1YY24CTSNCYS0D0S`）｜装备体系 `XianEquip`（`pg-01M9JQHKQEVRBYMQ5ENGQED8DG`）｜交互重塑 `XianUI`（`pg-01M9JNZ3G1JFDQB79CBVN7YZKP`）  
> **主仓库**：`/home/m/42`  
> **Opencoder 控制台**：`http://192.168.31.159:8091/#project=pg-01M9KXDRTH3FP3W19QES1DXTM0`

---

## 一、现状混沌根因审计（基于 `/home/m/42` 代码实测）

1. **物品定义严重碎片化，缺乏单一主字典（Single Source of Truth）**
   - 物品分散在 7 份独立 TOML（`equipment.toml`、`equipment_appearances.toml`、`artifacts.toml`、`gems.toml`、`enlightenment.toml`、`medicines.toml`、`pet_skills_general.toml`）与代码硬编码中；
   - **幽灵物品无配表**：`pet_upgrade_pills`（化灵丹，27 处引用）、`wash_pills`（洗宠丹，20 处引用）、`salvage_dust`（熔炼灵尘，24 处引用）、`guild_contrib`（帮派功勋）均无独立物品定义；
   - **旧品阶命名残留**：`medicines.toml` 仍使用 `med_heal_c/a/s`、`med_mp_c/a` 等旧英文评级后缀，与天干五品（戊/丁/丙/乙/甲）体系割裂；
   - **无校验掉落文本**：`activities.toml` 存在 27 个自由文本 `reward_pool` 标签（如 `gem_pouches`、`minor_artifact_box`、`crafting_materials_apex`），无任何静态外键校验。
2. **实例 ID 跨表冲突且服务重启归零（严重数据一致性隐患）**
   - `items_equipment.item_id`、`character_artifacts.item_id`、`character_pets.pet_id` 各自独立自增，命名空间完全重叠；
   - `crates/game-server/src/market.rs:120-156` 的 `list_item_by_id` 被迫依次查三张表“猜”物品类型，跨表同号即引发误上架；
   - `auth.rs(100_000)`、`daily.rs(500_000)`、`economy.rs(800_000)`、`equip_forge/mod.rs(8_000_000_000)` 使用 4 个进程内 `static AtomicU64` 计数器，服务重启即归零撞主键。
3. **9 处异构存储 + `rusqlite` 单连接互斥锁瓶颈**
   - 角色物品被切碎在 `characters` 表的 6 个散落数值列 + 5 张独立业务表（`inventory_stacks` 还混存宝石等级 `"5"` 与天干品阶 `"Jia"`）；
   - 当前持久化层依赖 C 绑定的 `rusqlite` + `Arc<Mutex<Connection>>` 单连接全局锁，既违背“100% 纯 Rust 无 C 依赖”目标，又在千人并发交易/打造/开箱/帮战结算时形成写锁串行瓶颈（注：既有代码已完成 Schema v1~v5，其中 `migrate_v5.rs` 为散修外观扩展，本次统一物品表演进为 **Schema v6**）。
4. **XianForge 图标断链与客户端缺少统一背包/仓库**
   - 10 种锻造主材、`elixir_burn_renewal`、化灵丹、洗宠丹、灵尘、38 本灵诀书等 50+ 真实物品无专属图标蓝图，而 `assets/items/` 存在 4 份孤儿蓝图（`item_gold_ingot`、`item_jade_pendant`、`item_spirit_crystal`、`item_treasure_chest`）；
   - `web-client/ui/assets.js` 用 6 套手写 resolver 拼凑图标，且双端均缺少按分类浏览全量物品的「统一背包」与「仓库」。

---

## 二、核心架构设计：双层唯一 ID + 正交二级分类 + Turso 纯 Rust 存储底座

### 2.1 双层唯一 ID 模型（面向长期可维护 · 使用时唯一方式）

| 层级 | 强类型表示 | 唯一性范围与规则 | 长期可维护性设计 |
| :--- | :--- | :--- | :--- |
| **第 1 层：静态模板 ID** | `ItemDefId(String)` | 全游主字典全局唯一，正则 `^[a-z][a-z0-9_]{2,63}$`，**不可变永久主键** | **主键与分类完全正交解耦**：分类由显式 `category / sub_category` 字段定义，排序由独立 `sort_order: u32` 控制；绝不从 ID 字符串解析分类，也不用数字号段作主键——重分类、扩容至万级物品永不改主键，多人并行配表零抢号；全栈统一只认 `ItemDefId`，彻底消灭 `(gem_kind, level)` / `(school, grade)` 等拼键方式 |
| **第 2 层：动态实例 ID** | `ItemUid(u64)` | 全服所有不可堆叠实体全局唯一：`[高8位 DomainTag][低56位 持久化单调序列]` | `0x01=Equipment`、`0x02=Artifact`、`0x03=Pet`、`0x04=UniqueMisc`；由 Turso 持久化序列表 `global_id_sequences` 按步长 1000 批预支至内存 `AtomicU64`，零高频写盘、重启永不归零、O(1) 位运算判域彻底消灭跨表盲猜 |

### 2.2 正交二级分类树（10 大一级类 × 26 细分子类 · 首批 208+ 物品全量纳管）

| 一级分类 (`ItemCategory`) | 二级子类 (`ItemSubCategory`) | 存储模式 (`StorageMode`) | 首批收编条目 |
| :--- | :--- | :--- | :--- |
| `equipment`（装备） | `weapon` / `helmet` / `armor` / `necklace` / `belt` / `boots` | `UniqueInstance` (堆叠=1) | 36 款国风 3D 外观模板（`eq_*` 绑定 `app_*`，兼容未鉴定胚件与五品实例） |
| `artifact`（战术法器） | `major_tactic` / `offensive` / `control_cleanse` / `speed_mod` / `stat_mod` | `UniqueInstance` (堆叠=1) | 24 种战术法器模板（`art_*`） |
| `gem`（镶嵌宝石） | `gem_patk` / `gem_matk` / `gem_pdef` / `gem_mdef` / `gem_spd` / `gem_hp` | `Stackable` (999) | 6 种宝石 × 1~10 级 = **60 个独立 `ItemDefId`**（`gem_chiyang_lv01..10`） |
| `enlightenment`（点化灵石） | `school_yanyang` / `school_jifeng` / `school_qinglian` / `school_youming` | `Stackable` (999) | 4 流派 × 5 品阶 = **20 个独立 `ItemDefId`**（`stone_enlighten_*_{wu..jia}`） |
| `medicine`（战斗丹药） | `heal_hp` / `restore_mp` / `cleanse_seal` / `cleanse_debuff` | `Stackable` (999) | 9+ 丹药（天干规范重命名并保留旧 `_c/_a/_s` 迁移别名表） |
| `material`（锻造材料） | `regional_forge` / `apex_essence` / `salvage_dust` | `Stackable` (9999) | 10 种区域/挑战锻造主材 + 熔炼灵尘（`mat_salvage_dust`） |
| `treasure`（强化至宝） | `potential_anchor` / `burn_renewal` / `pet_elixir` | `Stackable` (999) | 太虚定灵玉、九转续燃灵药、化灵丹、洗宠丹（迁出 `characters` 表裸列） |
| `pet_book`（灵兽典籍） | `book_phys` / `book_magic` / `book_defense` / `book_utility` / `book_special` | `Stackable` (999) | 38 本低阶一般灵诀书（`book_pet_*`）+ 高阶扩展位 |
| `container`（宝箱礼袋） | `loot_chest` / `choice_box` / `gem_pouch` / `pet_egg` | `Stackable` (99) | 收编 `item_treasure_chest` 等资产为规范宝箱/宝石袋/法器自选箱 |
| `currency`（货币功勋） | `silver` / `guild_contrib` / `honor_token` | `CurrencyLedger` | 银两（`cur_silver`）、帮派功勋（`cur_guild_contrib`），主字典统一登记、底层走原子账本 |

### 2.3 Turso 纯 Rust 持久化与 Schema v6 统一容器
- **零 C 依赖替换 `rusqlite`**：全面切换至本机离线缓存已就绪的纯 Rust **`turso`（`0.9.0-pre.2`，按需关闭默认 `mimalloc` 防分配器冲突）**，移除 `rusqlite` / `libsqlite3-sys`，原生兼容既有 `.sqlite` 存档文件格式；
- **异步多连接 + MVCC 并发写**：废除 `Arc<Mutex<rusqlite::Connection>>` 全局单锁，支持可配置的 `PRAGMA journal_mode = 'mvcc'` + `BEGIN CONCURRENT`（带提交期冲突退避自动重试）与 `WAL + BEGIN IMMEDIATE` 回退模式，保留 `VACUUM INTO` 在线热备与显式 SQL 外键一致性对账；
- **Schema v6 统一表结构（承接现有 `migrate_v5.rs`）**：
  - `global_id_sequences (domain_tag PRIMARY KEY, next_seq)`：持久化全局 UID 号段表
  - `character_inventory_stacks (owner_char_id, container, item_def_id, bound, count, updated_at)`：统一承载背包（`bag`）与仓库（`warehouse`）全部堆叠物品，支持绑定/非绑定分堆
  - `items_equipment` / `character_artifacts`：新增 `item_def_id TEXT NOT NULL` 并迁移至带域标签的 `ItemUid` 空间
  - `item_ledger_logs`：全服统一的物品产出/消耗/交易/销毁审计流水
  - `InventoryService`：`tx_grant_items` / `tx_consume_items` / `tx_move_container` / `tx_use_item` / `tx_salvage`

---

## 三、项目 / 子项 / TODO 拆解全景（6 大子项 · 25 条可执行 TODO）

| 子项 | 阶段 Tag | TODO 数 | 核心交付 |
| :--- | :--- | :---: | :--- |
| **01 · 统一物品主字典、唯一 `ItemDefId` 与正交二级分类体系** | `P0-物品主字典与分类规范` | 4 | `ItemDefId` 新类型、10×26 分类树、208+ 物品分模块 TOML、双向校验与纯函数领域核 |
| **02 · Turso 纯 Rust 持久化底座替换、全局 `ItemUid` 与 Schema v6 统一容器** | `P1-Turso底座与全局UID容器` | 5 | 替换 `rusqlite`→`turso` 异步多连接 MVCC、持久化 `ItemUid`、Schema v6 迁移、`InventoryService` 与协议 |
| **03 · 强校验掉落表收口、宝箱引擎与全品类数据驱动交易行** | `P2-掉落收口与全品类交易行` | 4 | `loot_tables.toml` 替代自由文本、宝箱/自选箱开启、重构交易行开放材料/灵药/化灵丹/灵诀书 |
| **04 · XianForge 全品类物品资产补齐、二级分类联动与审计门禁** | `P3-XianForge物品资产闭环` | 4 | 新增材料/灵药/典籍 3D 程序化造型与 50+ 蓝图、Studio 分类同步、零孤儿与 WASM 门禁 |
| **05 · 双端统一国风背包、仙府仓库窗体与全局 Tooltip/检索体系** | `P4-双端统一背包仓库与筛选UI` | 4 | 纯函数 `item_registry.js`、Web 乾坤百宝袋与仓库、全局物品 Tooltip/聊天链接、Native egui 对齐 |
| **06 · AI / CLI / XianArena 适配、生产迁移演练与全仓上线验收** | `P5-AI-CLI适配与全仓门禁验收` | 4 | `xianmeng-cli` 物品命令、AI/Fleet/XianArena 切换、Turso 迁移重启压测与双端 E2E 终验收 |

---

## 四、工程红线与约束
- **既有玩法红线零回退**：严守天干五品（戊/丁/丙/乙/甲）、丙+ 交易红线、无装备等级、打造→鉴定唯一产出、燃烧 +10% 与帮战枯萎、宝石 7~10 潜能引燃 + 太虚定灵玉、宠物 9 技/化灵丹/燃魂等全套核心规则；
- **100% 纯 Rust 与纯函数约束**：服务端彻底去除 C 依赖 `rusqlite`/`libsqlite3-sys`；`web-client/` 与工具脚本严禁 `class`；所有新增文件 ≤ 400 行，迭代文件 ≤ 800 行；
- **安全与无损迁移**：生产库（`data/xianmeng.sqlite`）切换 Turso 与 Schema v6 前必须先 `VACUUM INTO` 热备、幂等可重入并完成逐角色资产守恒与显式外键完整性校验，绝不丢失任何既有资产；
- **双端与体积红线**：Rust Native + `wasm32-unknown-unknown` 双端 `0 warnings`，WASM 首包与总传输体积严守上线预算。
