Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# Native 与 WASM 纯 Rust 客户端 UI

## 能力概述

提供 Native 桌面端（`wgpu`）与浏览器 WASM 端（`cdylib` + `wasm-bindgen`）同源的纯 Rust 客户端体验：全量业务界面由 `egui-wgpu` 绘制（零 JS DOM 业务弹窗），结合零巨图程序化 3D→2.5D 渲染、纸娃娃实时换装与零延迟 WebAudio 合成。

## 触发方式

- **Native 桌面客户端**：运行 `./target/release/game-client` 连接权威服务端 WS 地址。
- **浏览器 WASM**：访问服务端托管站点（`http://<SERVER_IP>:8080/`）；由 `web-client/build_wasm.sh` 使用 `--profile wasm-release`（`opt-level = "z"`, LTO, `strip = "symbols"`）编译打包至 `web-client/dist/`。

## 行为与规则

1. **纯 Rust `egui-wgpu` 统一交互（`crates/game-client/src/ui/`）**：
   - 覆盖登录/创角捏脸（`ui_auth_creator.rs`、`ui_face_sculptor.rs`）、四角落世界 HUD 与地图弹窗（`ui_world_hud.rs`、`ui_world_map_modal.rs`；左上角人物头像下方固定锚定「日常清单」快捷入口 `daily_checklist/` 查看今日未完成日常，不再单设左上生活技能区块，生活技能统一由右下底栏「百艺」入口进入）、极简回合战斗轨/两步点选目标/灵兽召唤与捕捉/星级徽章（`ui_battle*.rs`、`battle_plates/`）、包裹与 Tooltip/试穿（`ui_bag*.rs`、`ui_item_tooltip.rs`、`market_tryon.rs`）、装备成长/灵兽工坊/交易行/社交/宗门/生活技能工坊/问道选星对话/新手指引追踪器与手册（`ui_growth*.rs`、`ui_pet*.rs`、`ui_social*.rs`、`ui_challenge_dialogue.rs`、`life_workbench/`、`guide/`）。
2. **零巨图程序化渲染与战斗演出（`gpu/` / `rendering/` / `battle_scene/`）**：
   - 运行时由 `xianforge-core` 按纯文本蓝图合成角色、素衣纸娃娃、灵兽、装备图标与地图块，经 `paperdoll_cache` 与 `atlas` 缓存上屏；
   - 战斗场景采用 `choreo_compiler` + `director` + `local_hitstop` + HDR 泛光/粒子实例化管线，支持全技能打击感、燃魂灵光与战报回放。
3. **浏览器极薄宿主壳与分级包体预算（`web-client/`）**：
   - `web-client/` 仅承载 `index.html`、`boot_shell.js`、`audio_engine.js`、`audio_worker.js`（零 JS `class`）；
   - `build_wasm.sh` 将核心 Tier-1 蓝图打入 `< 100 KB` gzip 的启动包，将扩展地图（`assets/maps_ext/`）拆分为 Tier-2 按需流式 gzip 分块加载；`game_client.wasm` 保持 `< 3 MB` gzip 预算。
4. **自动化无头浏览器验真（`scripts/*_e2e*.py`）**：
   - 覆盖认证/世界/成长/包裹/交易/动效/纯 Rust UI/灵兽栖境/新手指引/星级挑战的 Firefox 无头 WASM E2E 脚本，默认截图输出至 `target/e2e_shots/`（不污染版本库）。

## 关键状态与异常

- **状态**：启动加载、未登录/创角、世界漫游（AOI 同步）、实时回合战斗/观战回放、断线重连恢复态。
- **异常与红线**：严禁引入 JS DOM 业务弹窗或预烘焙巨图；`tiangan_ui_redline` 严防界面文案出现旧英文品级泄露；WASM 编译路径严禁链接外部 ML/文件 IO 依赖。

## 关联逻辑模块

- [AGENTS.MD](../../../AGENTS.MD) — `crates/game-client`（`src/ui/*`、`src/gpu/*`、`src/rendering/*`、`src/battle_scene/*`、`src/platform/web/*`）、`crates/xianforge-core`、`web-client/`
