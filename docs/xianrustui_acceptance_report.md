# 《仙盟斩道》XianRustUI · 纯 Rust WASM UI 统一架构（egui-wgpu 替代 JS DOM）终验收报告

- **项目标识**：`pg-01M9M5K60V57Z0AMYA6AP720E9`（Opencoder Fleet）
- **交付范围**：2 大子项，共 **7 / 7 TODO（100% 闭环）**，按「一次交付 1 个 TODO + Timer 调度推进」逐项实机验收
- **核心架构达成**：
  1. 彻底终结「WASM 仅画 3D + 108 个 JS/CSS 文件画 DOM UI」的分裂架构，`egui 0.36` + `egui-wgpu 0.36` 直接编译进 `game_client.wasm`，在单一 `wgpu` `<canvas>` 上运行 100% 纯 Rust UI，PC Native 与 Browser WASM 完全同源。
  2. 全量接入 19 份纯文本声明式国风 UI 蓝图（`assets/ui/*.yaml` → `UiSkinCache` 9-slice 牌匾/玉石/描金按钮/云纹分割/莲花与剑徽程序化纹章）与 `ItemIconCache`（物品/装备/法器/3D 试衣转台实时光栅化），零静态 PNG。
  3. 扫描全仓 **37 个 `crates/game-client/src/ui/*.rs` 文件**相对 `web-client/fonts/xianmeng_cjk.otf`（4,117 常用汉字子集）的缺字覆盖率，累计清除 **70+ 处缺字 Emoji/特殊符号**，达成 **全客户端 0 缺字豆腐块（`missing_total = 0`）**。
  4. 彻底退役 `web-client/ui/` 与 `web-client/styles/`，浏览器壳仅保留极简无 `class` 启动壳（`index.html` + `boot_shell.js` + `audio_engine.js` + `audio_worker.js` + `fonts/`）。

---

## 一、全 7 项 TODO 交付清单（7/7 DONE）

| # | TODO ID | 主题 | 核心交付产物 |
| :---: | --- | --- | --- |
| 1 | `pt-01M9M5K61SDF5NZ2B0431XE767` | WASM `egui-wgpu` 纯 Rust UI 底座、中文字体子集与中文 IME 桥接 | `ui/egui_host.rs`、`platform/web/egui_bridge.rs`、`web-client/fonts/xianmeng_cjk.otf`（819 KiB raw / 711 KiB gz）、`wants_pointer` 防穿透与 `Preedit/Commit` IME 桥 |
| 2 | `pt-01M9M5K62GJTBD71DB0TQSRRV0` | 神武/梦幻风「召唤兽」纯 Rust WASM `egui` 主面板 | `ui_pet_workbench.rs`、`ui_pet_subtabs.rs`（20 携宠/5 召、2×4 属性表、3×3 技能格、折叠打书抽屉、燃魂/放生二次确认、合宠/32 图鉴/药囊、零缺字） |
| 3 | `pt-01M9M5K62YBZK5K98HP69WSB9D` | 战斗内神武/梦幻「指令栏与召唤兽双栏窗」纯 Rust WASM `egui` UI | `ui_battle_rail.rs`、`ui_battle_summon.rs`、`ui_battle.rs`（右侧竖排指令栏、人物→灵兽两步指令队列、20 携宠/单场 5 召双栏窗、右下主/宠状态卡、零缺字） |
| 4 | `pt-01M9M5K63AD29A991T5QPHCCG2` | 登录、白衣捏脸创角与门派拜师大殿 纯 Rust WASM `egui` UI | `ui_auth_creator.rs`（311 行）+ `ui_login_modal.rs`（203 行）、`ui_face_sculptor.rs`（319 行）+ `ui_face_presets.rs`（160 行）、`ui_sect_hall.rs`（382 行）；修复 3D 近景捏脸 FK 姿态与 5 项五官滑杆完整直出 |
| 5 | `pt-01M9M5K63P4Q3EM7Q78J8J4BB8` | 世界 HUD、小地图传送、频道聊天与组队 5×3 阵法 纯 Rust WASM `egui` UI | `ui_world_hud.rs`（388 行）+ `ui_world_map_modal.rs`（131 行）、`ui_world_chat.rs`（384 行）、`ui_party_formation.rs`（373 行）+ `ui_party_grid.rs`（157 行）；十图一次直出、中文 IME 实机发言、自由 5×3 阵法盘 |
| 6 | `pt-01M9M5K643TJCPCMSZN21P0G6A` | 养成工坊（装备打造鉴定/燃烧/法器/天赋）、背包与自由交易行 | `ui_growth.rs`（257 行）+ `ui_growth_tabs.rs`（331 行）、`ui_social.rs`（302 行）+ `ui_social_market.rs`（258 行）、`ui_bag.rs`（396 行）+ `item_icon_cache.rs`（210 行）；接入程序化图标、3D 试衣转台与「物品典籍」置顶层级修复 |
| 7 | `pt-01M9M5K64GNRN775HJ32WXCCV3` | 退役 108 个 JS/CSS UI 叠层文件、极简 Canvas 启动壳与全链路验收 | `web-client/ui` 与 `web-client/styles` 0 残留；仅留 3 个零 `class` JS 文件 + 68 行 `index.html`；全 37 个 `ui/*.rs` 零缺字；`blueprint_integrity` 同步纳入 19 份 UI 蓝图；三分辨率 Firefox 终验通过 |

---

## 二、量化终验门禁结果

### 1. 极简 Canvas 启动壳与代码规范门禁
- **旧 JS/CSS 叠层退役**：`web-client/ui/`、`web-client/styles/`、`web-client/dist/ui/`、`web-client/dist/styles/` 均已彻底移除（**0 残留**）。
- **极简浏览器壳**：仅保留 `index.html`（68 行）、`boot_shell.js`（330 行，0 `class`）、`audio_engine.js`（378 行，0 `class`）、`audio_worker.js`（132 行，0 `class`）、`Trunk.toml`、`build_wasm.sh`、`fonts/xianmeng_cjk.otf`。
- **线上 DOM 不变量实测（Firefox）**：`document.body.children` 仅含 `#xianmeng-canvas`、`#boot-overlay.hidden`、`<script>`、`#xm-egui-ime-sink`；外部 CSS 表 `extCss = 0`；旧全局 `window.__xianmengUI = false`；旧 DOM 节点 `legacyIds = []`。
- **全仓 Rust UI 缺字扫描**：37 / 37 个 `crates/game-client/src/ui/*.rs` 缺字总数 **`0`**（100% 覆盖 `xianmeng_cjk.otf`）。
- **文件行数与纯函数式红线**：本轮全部新增/拆分 Rust UI 与 Python E2E 脚本均严格 `<= 400` 行，所有 JS/Python 脚本均为纯函数式（**0 `class`**）。

### 2. WASM 打包体积红线（`web-client/build_wasm.sh`）
| 产物 | 原始大小 | Gzip 传输大小 | 预算红线 | 状态 |
| --- | ---: | ---: | --- | :---: |
| Tier-1 核心纯文本蓝图包（含 19 份 UI 蓝图） | `341,731 B` | `50.1 KiB` | `< 100 KiB` | **PASS** |
| 极简浏览器启动壳（HTML + 3 个 JS） | `220,158 B` | `38.0 KiB` | — | **PASS** |
| 纯 Rust `game_client.wasm`（含 3D + 音频 + `egui-wgpu`） | `11,129,352 B` | `2.83 MiB` | — | **PASS** |
| Core WASM + Blueprint Bundle | — | `2.88 MiB` | `< 3.00 MiB` | **PASS** |
| **全量首屏传输总计** | — | **`2.92 MiB`** | **`< 3.00 MiB`** | **PASS** |

### 3. 自动化 Rust 测试与无头 Firefox 三分辨率 E2E 实测
- **Rust 核心与 UI 测试套件**：
  - `xianforge-core --test ui_blueprints_render`：**2/2 PASS**
  - `game-client` 全量套件：**145 PASS**（含 `wasm_egui_host` 7/7、`engine_and_maps` 17/17 含 19 份声明式 UI 蓝图磁盘对账、`plain_hero_visual_gate` 4/4、`wanderer_creator_and_sect_e2e` 2/2、`party_formation_ui_and_scene` 3/3、`pet_workbench_e2e` 2/2、`xianequip_growth_ui_e2e` 1/1、`market_tryon_preview` 1/1、`cross_platform_egui_bag_gpu` 2/2、`cross_platform_item_tooltip_chat_e2e` 3/3、`tiangan_ui_redline` 1/1、`web_audio_zero_latency_gate` 4/4 等全部 UI/渲染/协议测试 **100% PASS**）。
  - *注：3 项既有历史用例已在本轮修复并通过：`item_catalog_atlas_binding` 对齐 Studio 共享蓝图 768B 双档预算、`ten_v_ten_pets_medicines_hud` 固定装置剔除 Pet V2 先天净灵以覆盖药品兜底路径、`social_guild_market_codex_e2e` 服务端上架写入统一规范化天干品阶字符串。*
- **无头 Firefox 隔离临时 Turso 服务端实机 E2E（4 套脚本，覆盖 `1280×720` / `1440×900` / `1920×1080` 三分辨率）**：
  - [xianrustui_auth_e2e.py](../scripts/xianrustui_auth_e2e.py)：登录弹窗 → 素衣全身/3D 近景捏脸 → 散修浮标 → 四门派拜师大殿 → `SelectSect` 闭环（6 张实拍截图，0 JS 报错）
  - [xianrustui_world_e2e.py](../scripts/xianrustui_world_e2e.py)：四角世界 HUD → 中文 IME 实机发言 → 10 图传送跨图至 PVP 领地 `M06` → 自由 5×3 阵法盘（6 张实拍截图，0 JS 报错）
  - [xianrustui_growth_e2e.py](../scripts/xianrustui_growth_e2e.py)：养成工坊（装备/36 款打造/10 槽法器）→ 乾坤百宝袋+置顶物品典籍 → 仙盟图鉴与丙+ 自由交易行（7 张实拍截图，0 JS 报错）
  - [xianrustui_final_e2e.py](../scripts/xianrustui_final_e2e.py)：极简 Canvas DOM 不变量校验 → 1440×900 召唤兽面板 → `1280×720` / `1440×900` / `1920×1080` 实时切磋战斗指令栏与双状态卡（4 张实拍截图，0 JS 报错）
  - 全部 **23 张实拍截图**（`docs/xianrustui_e2e_shots/`）均已逐张目视审查通过：零缺字、零遮挡、零溢出、19/19 声明式国风皮肤与程序化图标清晰渲染。
