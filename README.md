# XianForge 2.0 — 纯 Rust 仙侠回合制游戏素材建模与控制台管理平台

面向《仙盟斩道》及精品国风回合制仙侠策略游戏的 **100% 纯 Rust 参数化 3D→2.5D 素材生产引擎、声明式国风音频合成器、2.5D 地图绘制台与 Web 控制台管理平台**（零 Python 后端依赖）。

## 核心架构特性

- **100% 纯 Rust 高性能后端** (`src/`)
  - 零外部重型依赖（仅使用 `rayon` 多核并行 + `png` + `gif`），零 Python 运行时。
  - 原生 Rust G-Buffer 延迟逐像素国风着色器：肌肤暖桃色 SSS 次表面散射、发丝天使环高光、金属天空/地平线环境反射、青玉菲涅尔半透光泽、丝绸三段国风赛璐珞、色相染色墨线、无 NaN 柔和地面接触阴影、双通道高斯泛光、2x SSAA 预乘降采样。
  - 精致 3.3 头身国风人物比例与自然人型动漫五官（鹅蛋圆颅骨与柔和下颌、立体微雕鼻梁、双层虹膜+高光杏仁眼、贴合上睫毛与双眼皮、剑眉/柳叶眉、自然分缝额发）。
- **6 大完整游戏素材品类（内置 30 个开箱即用蓝图）**
  1. **主角人物 (`character`)**：剑侠客、玄武剑侠客、灵羽仙子、龙太子
  2. **城镇 NPC (`npc`)**：太上老君、长安铁匠、长安商会掌柜
  3. **召唤兽 / 怪物 (`creature`)**：仙灵泡泡、九尾灵狐、大海龟、灵渊小神龙、玄武墨玉机关灵兽
  4. **物品 / 法宝图标 (`item`)**：青锋灵剑、九转还魂葫芦、紫金宝箱、鎏金元宝、强化灵晶、玲珑仙佩、东皇钟（含 5 档品质金丝边框图标）
  5. **2.5D 地图场景 (`scene`)**：长安飞檐八角凉亭、桃花古树、灯笼石柱、八卦传送阵、长安摆摊摊位、青玉雕花石板地表块
  6. **独立战斗技能特效 (`vfx`)**：三昧真火莲、万剑归宗、仙灵治愈光柱、镇妖金符、奔雷咒天雷
- **完整 Web 控制台管理平台 (`http://127.0.0.1:8765/`)**
  - **总览仪表盘**：Rust 后端状态、Rayon 并行线程数、品类分布、一键全量并行构建、30合1总览图。
  - **资产管理中心**：蓝图列表检索、新建蓝图向导、克隆染色派生、单项构建、删除。
  - **3D/2.5D 建模工作台**：本地零 CDN WebGL2 实时渲染视口、2.5D 正交锁/3D 自由旋转、8 方向罗盘、8 大仙侠染色色板、YAML 实时编译编辑 (`Ctrl+Enter`) 与快捷 CUI 命令栏。
  - **Web CUI 控制台**：浏览器内直接运行所有 Rust CUI 建模指令，支持命令历史与快捷芯片。
  - **成品验收画廊 & 检视器**：动态 GIF、256px HUD 头像 / 128px 珍品图标、8 方向转面表、透明棋盘格 Sprite Sheet 检视、`.glb` / `atlas.json` 下载。
  - **构建任务 & 系统日志**：Rayon 并行构建实时进度与服务器运行日志流。

## 快速使用

```bash
# 1. 编译纯 Rust Release 引擎
cargo build --release --offline

# 2. 启动 Web 控制台管理平台 (http://127.0.0.1:8765/)
./target/release/xianforge serve --host 127.0.0.1 --port 8765

# 3. 命令行 CUI 操作
./target/release/xianforge list
./target/release/xianforge validate all
./target/release/xianforge inspect hero_jianxiake
./target/release/xianforge new character hero_shuanghua 霜华剑仙 --dye hanbing
./target/release/xianforge build hero_jianxiake --size 160 --dirs 8
./target/release/xianforge batch assets/batch_starter_pack.yaml
./target/release/xianforge shell              # 交互式 CUI REPL
./target/release/xianforge run examples/demo_forge.cui

# 4. 运行纯 Rust 自动化测试套件
cargo test --release --offline
```
