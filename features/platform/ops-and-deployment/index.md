Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# 服务端配置、Turso 持久化与部署运维

## 能力概述

提供零外部数据库服务的纯 Rust 自包含部署与运维体系：覆盖 `./scripts/package.sh` 一键离线发布打包、`server.toml` 配置校验、纯 Rust Turso（MVCC/WAL 双模，Schema v13）持久化与隔离迁库对账、Admin HTTP 帮战/反作弊/在线热备接口（`VACUUM INTO`）及浏览器 WASM 静态托管。

## 触发方式

- **发布打包**：`./scripts/package.sh`（离线默认）或 `./scripts/package.sh --online`（自动补装 `wasm32-unknown-unknown` target），生成 `dist/release/xianmeng-zhandao-v0.1.0-linux-x86_64.tar.gz`（含 `bin/{game-server,game-client,xianmeng-cli,agent-fleet,sim-bench}`、`server.toml`、`web-client/` WASM 包、`assets/`、`game-data/`、`skills/`、`start-server.sh` 与 `SHA256SUMS.txt`）。
- **服务端 CLI**：
  - `./target/release/game-server check-config --config server.toml`（启动前校验配置与数值红线）
  - `./target/release/game-server serve --config server.toml`（同时托管二进制 `/ws`、浏览器 WASM 站点与 Admin HTTP API）
  - `./target/release/game-server backup --config server.toml --out backups/manual.sqlite`（免停服一致热备）

## 行为与规则

1. **核心配置与密钥注入红线（`server.toml` / `crates/game-server/src/config.rs`）**：
   - `[network]`：监听地址（默认 `0.0.0.0:8080`）、断线重连宽限（`120s`）、令牌桶限流（burst `60` / rate `40/s`）、单 IP 并发上限（`64`）、反代白名单（`trusted_proxies`）、公网建议 `require_tls = true`、权威可行走校验（`enforce_map_walkable = true`）；
   - `[auth]`：局域网可设 `allow_auto_register_on_login = true`（公网建议 `false`）、重连令牌一次性轮换（`rotate_token_on_resume = true`）；
   - `[hosting]`：静态托管 `web-client`（浏览器 WASM 秒开）与 `assets`（纯文本蓝图）；
   - **严禁硬编码凭证**：`[guild_war].admin_token` 通过 `XIANMENG_ADMIN_TOKEN` 注入，`[anticheat]` 构建签章根密钥通过 `XIAN_SHIELD_BUILD_KEY_HEX` 注入。
2. **纯 Rust Turso 持久化与迁库回滚红线（`crates/game-server/src/db/`）**：
   - 使用内嵌 `turso 0.9.0-pre.2`，支持 `journal_mode = "mvcc"`（推荐，`BEGIN CONCURRENT` 并发写 + `MAX_TX_RETRIES = 32` 自动冲突重试）与 `"wal"`（传统 SQLite 工具可读文件头）；启动自动幂等执行 Schema `v1..v13` 迁移；
   - **禁止直接对线上原库执行实验性迁移或破坏性 SQL（`UPDATE`/`DELETE`/`DROP`/`TRUNCATE`）**；切换前须在隔离副本运行 `python3 scripts/verify_turso_migration_reconcile.py --source <backup.sqlite> --run-rust-drill`，确认 `"ok": true`、13 类角色资产 `"diffs": []`、`"integrity_ok": true` 及 50 轮重启并发钻演通过；
   - 割接前优雅停服归档只读原库快照并留存 `SHA256SUMS.txt`；若异常须归档失败现场（不直接覆盖）后从只读快照校验恢复。
3. **Admin HTTP 运维接口（`crates/game-server/src/net/gateway/{http,admin,admin_anticheat}.rs`）**：
   - 全部 `/admin/*` 接口强制校验请求头 `X-Admin-Token`，缺失或错误一律返回 `401 Unauthorized`：
     - 帮战调度：`GET /admin/war/status`、`POST /admin/war/register`、`POST /admin/war/prepare`、`POST /admin/war/battle`、`POST /admin/war/settle`、`POST /admin/war/idle`；
     - 秘境与热备：`POST /admin/pet-realm/spawn`、`POST /admin/backup`（执行 `VACUUM INTO` 在线一致热备落盘至 `backup_dir`）；
     - 反作弊治理：`GET /admin/anticheat/{metrics,events,sanctions}`、`POST /admin/anticheat/mode/<mode>`、`POST /admin/anticheat/unban/<account>`。

## 关键状态与异常

- **状态**：配置已校验、服务运行态（MVCC/WAL）、在线热备快照态、隔离演练/割接/回滚态。
- **异常与红线**：`check-config` 发现越界或非法配置直接非零退出阻止启动；无 `X-Admin-Token` 访问 `/admin/*` 拒绝 `401`；`VACUUM INTO` 备份失败不污染线上主库；双端联机支持 Native `game-client` 与浏览器 `WASM` 同时接入同一网关。

## 关联逻辑模块

- [AGENTS.MD](../../../AGENTS.MD) — `crates/game-server`（`src/main.rs`、`src/config.rs`、`src/db/*`、`src/net/gateway/*`、`migrations/*`）、`server.toml`、`scripts/package.sh`、`scripts/verify_turso_migration_reconcile.py`
