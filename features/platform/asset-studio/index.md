Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# XianForge 程序化素材与音频工作站

## 能力概述

面向全游戏素材生产的纯 Rust 参数化工作站（零 Python 后端依赖），通过声明式纯文本蓝图、统一 CUI 指令与本地 Web 控制台（`:8765`），一站式制造 6 大视觉品类资产、声明式国风音频（BGM/SFX）与 2.5D 地图网格，并内置自动化视觉/动作/物理/纸娃娃/物品绑定质检。

## 触发方式

- **Web 控制台**：`./target/release/xianforge serve --host 127.0.0.1 --port 8765`（静态前端位于 `web/`，零外链 CDN）。
- **CUI / 批处理 / REPL**：`xianforge list | validate | inspect | new | build | batch | shell | run examples/demo_forge.cui`（源码见 `crates/xianforge-studio/src/cui/`）。
- **运行时嵌入式内核**：`game-client` 与 `game-server` 直接链接零文件系统、WASM 兼容的 `crates/xianforge-core`。

## 行为与规则

1. **视觉、音频与地图三合一蓝图库（`assets/`）**：
   - 覆盖 6 大视觉品类（`characters/`、`npcs/`、`creatures/`、`mounts/`、`items/`、`scenes/`、`vfx/`、`ui/`）、声明式国风物理建模音频（`audio/`）与 2.5D 地图（`maps/`、`maps_ext/`）；
   - 统一延迟逐像素国风着色（肌肤 SSS、发丝高光、金属环境反射、青玉菲涅尔、色相墨线与 2x SSAA）及 SDF 技能图标/9-Slice UI 生成（`xianforge-core/src/{skill_icons,ui_blueprint}/`）。
2. **多格式导出与增量缓存（`xianforge-studio/src/{core/cache.rs,render/}`）**：
   - 支持 Rayon 多核并行导出二进制 `.glb`（含蒙皮校验 `glb_validate.rs`）、`.obj`、8 方向 PNG Sprite Sheet、动态 GIF、头像/珍品图标与 `atlas.json`；离线产出目录 `dist/` 已纳入 `.gitignore`，可随时由 `assets/` 完整重生成。
3. **交互式 3D 部位微调与 Web CUI**：
   - WebGL2 视口支持 2.5D 正交锁/3D 自由旋转、8 方向罗盘、部位编辑（`part_edits`/`bone_edits`/`extra_parts` 对称联动）与浏览器内直跑全部 CUI 指令。
4. **52 套四系武器试衣台与程序化装备图标直出**：`/api/paperdoll/catalog` 与 `web/console/tabs/paperdoll.js` 直接读取 `xianforge_core::builtin_style_sets()`（`include_str!` 编译期直读 TOML）展示全部 52 套（312 件）外观并支持剑/枪/珠/折扇筛选与搜索；`item_icon_preview.rs`、`item_workshop.rs`、`item_binding_audit.rs` 支持对 `app_*` 装备图标直接调用 `build_equipment_icon_by_id` 渲染与校验，无需在 `assets/items/` 膨胀 312 份 YAML。
5. **5 类自动化质量审计（`render/*_audit.rs`）**：
   - 内置视觉审计（`audit.rs`）、动作流畅度审计（`motion_audit.rs`）、物理合理性审计（`physics_audit.rs`）、纸娃娃换装对齐审计（`paperdoll_audit.rs`）与物品目录/图集绑定审计（`item_binding_audit.rs`）。

## 关键状态与异常

- **状态**：蓝图待校验、并行构建任务队列、增量缓存命中/失效态、导出校验态。
- **异常与红线**：`xianforge-core` 保持严格零文件系统依赖以保障 WASM 复用；蓝图语法非法、GLB 蒙皮校验失败或物品目录绑定缺失时构建与审计直接报错阻断。

## 关联逻辑模块

- [AGENTS.MD](../../../AGENTS.MD) — `crates/xianforge-core`、`crates/xianforge-studio`、`assets/`、`web/`
