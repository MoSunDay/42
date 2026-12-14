# 《仙盟斩道》（42）

100% 纯 Rust 帮战回合制仙侠 MMO 全栈 Workspace（15 个 Crate），内置纯 Rust Turso（MVCC/WAL）权威服务端、Native + Browser WASM `egui-wgpu` 客户端、XianForge 程序化 3D→2.5D 素材与音频工作站、对战 AI / XianArena 平衡实验室及千人 Agent 自动化集群。

## 仓库本地记忆入口

- **逻辑架构与 Crate 地图**：[AGENTS.MD](./AGENTS.MD)
- **核心玩法与平台能力总索引**：[features/index.md](./features/index.md)
- **服务端部署、配置与 Turso 运维手册**：[features/platform/ops-and-deployment/index.md](./features/platform/ops-and-deployment/index.md)

## 快速开始

```bash
# 1. 离线编译全套 Release 二进制
cargo build --release --offline

# 2. 校验服务端配置并启动权威服务端（同时托管 /ws 与浏览器 WASM 站点）
./target/release/game-server check-config --config server.toml
./target/release/game-server serve --config server.toml

# 3. 启动 XianForge 素材与音频工作站 Web 控制台 (http://127.0.0.1:8765/)
./target/release/xianforge serve --host 127.0.0.1 --port 8765

# 4. 打包自包含离线发布包（含 Native 二进制、WASM 客户端、蓝图与校验和）
./scripts/package.sh
```

## 核心目录

- `crates/`：15 个 Rust Workspace Crate（详见 [AGENTS.MD](./AGENTS.MD)）
- `assets/`：纯文本程序化视觉、音频与 2.5D 地图蓝图
- `web/` & `web-client/`：XianForge 控制台静态资源与浏览器 WASM 极薄宿主壳
- `ml/` & `python/`：战斗模型训练产物、跨语言语义 Tokenizer 与新手指引语料治理
- `skills/xianmeng-player/` & `scripts/`：OpenCoder Agent 策略 Skill、发布打包、对账与 E2E 验真脚本
