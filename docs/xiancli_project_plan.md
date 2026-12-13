# XianCLI · 《仙盟斩道》面向 Agent 的安全 CLI 工具、协议一致性与联动反作弊双仓规划

> **关联项目**：主游戏 `仙盟斩道`（`pg-01M9DKP9PDQMYSG5W91CRGJCW4`）｜统一物品 `XianItem`（`pg-01M9KXDRTH3FP3W19QES1DXTM0`）｜装备体系 `XianEquip`（`pg-01M9JQHKQEVRBYMQ5ENGQED8DG`）｜交互重塑 `XianUI`（`pg-01M9JNZ3G1JFDQB79CBVN7YZKP`）｜对战评估 `XianArena`（`pg-01M9G4BTYN8X47NNMB92HC75YB`）  
> **三仓拓扑**：主游戏仓 `/home/m/42` ｜ 私有反作弊仓 `xian-shield`（`/home/m/xian-shield`）｜ 公开 Agent CLI 仓 `xian-cli`（`/home/m/xian-cli`）  
> **Opencoder 控制台**：`http://192.168.31.159:8091/#project=pg-01M9M56BGMYERSH588E5DA7M46`

---

## 一、现状代码审计（基于 `/home/m/42` 源码逐行核验）

| 评估维度 | 当前实测缺口 | 目标生产标准 | 关键源码位置 |
| :--- | :--- | :--- | :--- |
| **协议一致性校验** | 静态 `PROTOCOL_VERSION = 1`，无 Schema 指纹；`bincode` 枚举变动易静默错位 | 编译期 `PROTOCOL_SCHEMA_HASH` 自动指纹 + 握手期强校验 + 三仓 Golden Vectors | `crates/shared-proto/src/framing.rs:8` |
| **帧防重放与完整性** | `FrameHeader` 被直接丢弃，零 `seq` 单调检查、零帧签章 | Wire Frame v2 严格单调 64-bit `seq` + 逐帧 MAC/AEAD + 滑窗防重放 | `crates/game-server/src/net/gateway/ws_session.rs:75` |
| **会话与握手安全** | 重连令牌为确定性可预测公式；CLI 硬编码静态 WS Nonce 且仅支持明文 `ws://` | OS CSPRNG 256-bit 令牌 + Challenge-Response 握手 + 滚动会话密钥 + `wss://` | `crates/game-server/src/net/session.rs:100`、`crates/xianmeng-cli/src/transport.rs:53,65` |
| **CLI 连接模型** | 每次子命令冷启 WS/登录/断开，频繁触发 `leave_world`/`DuplicateLogin`，无法维持反作弊心跳 | 本地常驻安全会话守护进程（`xiancli daemon`）单长连接复用、隐式心跳与加密凭据 | `crates/xianmeng-cli/src/runner/mod.rs:45-141` |
| **服务端反作弊** | 仅单一全局令牌桶（60/40）；`move_entity` 无步速/瞬移校验且 `enforce_map_walkable` 默认 `false` | 移动物理校验 + 细粒度业务速率 + 时钟漂移/质询 + 经济洗银风控 + Turso 审计流水 | `crates/game-server/src/world/movement.rs:127-178`、`gateway/mod.rs:77`、`ws_session.rs:49` |
| **CLI 协议覆盖与边界** | 滞后 17+ 条最新 `ClientMsg` 变体且残留 `C/B/A/S` 文案；缺 MCP 与零泄漏审计 | 100% 对齐最新协议 + 天干五品 + MCP Server + 反作弊对 Agent 100% 透明隔离 | `crates/xianmeng-cli/src/cli.rs`、`crates/shared-proto/src/messages.rs:68-167` |

---

## 二、核心架构：双独立 Repo 隔离 + CLI 层对 Agent 零暴露闭环

1. **Repo 1（私有闭源安全仓 · for 反作弊）：`xian-shield`（`/home/m/xian-shield`）**
   - `xian-shield-wire`：Wire Frame v2 安全信封、与 `shared-proto` 绑定的 `PROTOCOL_SCHEMA_HASH` 契约、逐帧 MAC/AEAD、严格单调 `seq` 与防重放滑窗。
   - `xian-shield-server`：供主游戏仓 `/home/m/42/crates/game-server` 接入的权威反作弊内核（Challenge-Response 握手、CLI 构建签章与版本吊销、隐式心跳与时钟漂移检测、移动反瞬移、细粒度业务速率与经济洗银风控、分级处置与 Turso 审计事件）。
   - `xian-shield-client`：面向官方 CLI / 客户端的**不透明安全传输核**，内部全自动闭环握手、密钥协商与滚动轮转、逐帧签章、隐式质询应答与加密会话续传，对外仅暴露极简纯业务接口。
2. **Repo 2（公开/分发 Agent CLI 仓 · for CLI 对接给 Agent）：`xian-cli`（`/home/m/xian-cli`）**
   - `xian-cli-transport`：定义纯业务 `GameTransport` Trait；官方 Release 构建通过私有 `shield-core` 特性静态链接 `xian-shield-client`，公开源码仅含开发期 Mock 适配器，**源码零反作弊实现、零密钥逻辑、零风控阈值**。
   - `xian-cli-daemon`：按账号 Profile 隔离的本地常驻安全守护进程（Unix Domain Socket `0600` / Windows Named Pipe），后台静默维持安全长连接、隐式心跳与断线重连（含 `BattleReconnect`）。
   - `xian-cli-app` & `xian-cli-mcp`：100% 对齐最新《仙盟斩道》协议与天干五品、自动幂等键、严格 `< 500 Token` 感知快照、单行 JSON / NDJSON 契约、升级版零 LLM Playbook 宏、标准 MCP Server（`xiancli mcp serve`）与新版 `SKILL.md`。
   - **零暴露安全红线**：反作弊拦截与协议内部异常在 CLI 出口强制脱敏为受控通用退出码与状态码，由 CI 门禁 `check_zero_leak_guard` 对源码、导出符号、Help、Schema、MCP 与错误响应全维度自动审计。

---

## 三、项目 / 子项 / TODO 全景（6 大子项 · 24 条可执行 TODO）

| 子项 | 阶段 Tag | 子项 ID | TODO 数 | 核心交付 |
| :--- | :--- | :--- | :---: | :--- |
| **01 · 双独立 Repo 建制、协议一致性契约与编译期 Schema 指纹** | `P0-双仓建制与协议一致性契约` | `pi-01M9M56BQM2M3T33VBHP8FKKYZ` | 4 | 双仓骨架与信任边界、编译期 `PROTOCOL_SCHEMA_HASH`、Wire Frame v2 与 Golden Vectors、幂等键与脱敏错误映射 |
| **02 · 反作弊私有核心仓（xian-shield）：加密握手、帧签章、心跳证明与行为风控内核** | `P1-反作弊安全内核与信道封装` | `pi-01M9M56BWSBSF9MTM7DFPMNERZ` | 4 | Challenge-Response + 滚动密钥链、逐帧认证与防重放、隐式质询/时钟漂移/构建签章、纯函数风控评分引擎 |
| **03 · 主游戏服务端（game-server）反作弊联动接入、安全会话与权威审计闭环** | `P2-服务端反作弊联动与风控网关` | `pi-01M9M56C1RSX2KRMAS035D8Y0H` | 4 | CSPRNG 会话令牌与 WSS、WS 网关接入 `xian-shield-server`、移动反瞬移/战斗/交易风控与幂等去重、Turso 审计表与运维接口 |
| **04 · 独立 Agent CLI 仓（xian-cli）：不透明安全传输桥、常驻会话守护与全协议 100% 对齐** | `P3-CLI隐式安全守护与全协议对齐` | `pi-01M9M56C861M2DZN84Q9ER3N5K` | 4 | 不透明 `GameTransport` + 随机 Nonce/WSS、`xiancli daemon` 长连接保活、100% 对齐最新协议与天干五品、`<500 Token` 契约与 Playbook 升级 |
| **05 · 面向 Agent 的生态对接层、MCP Server、零泄漏隔离审计与发行管线** | `P4-Agent生态对接与零泄漏隔离` | `pi-01M9M56CEPWQAM951N73XBPYCS` | 4 | 标准 `xiancli mcp serve`、新版 `SKILL.md`/`doctor`/示例、`check_zero_leak_guard` 零泄漏门禁、三仓协同签名 Release 流水线 |
| **06 · 三仓联合一致性测试、红蓝攻防对抗演练与千级 Agent 压测终验收** | `P5-三仓联合压测与攻防验收门禁` | `pi-01M9M56CMPK80QHN6CKN2KYQZ4` | 4 | 三仓跨仓 E2E 契约矩阵、红蓝反作弊攻防套件、1,000 并发 Agent P99 压测、四阶段灰度与双端零回归验收报告 |

---

## 四、可生产工程红线

- **零暴露与零泄漏硬指标**：公开仓 `xian-cli` 与 CLI/MCP 全部输出、Schema、Help、错误码经 `check_zero_leak_guard` 审计零反作弊细节泄漏，Release 产物强制 `strip = "symbols"`。
- **架构与代码纪律**：100% 纯 Rust（Native + `wasm32-unknown-unknown` 双端 `0 warnings`），脚本与前端严禁 `class` 纯函数式风格；所有新增文件 `<= 400` 行、迭代文件 `<= 800` 行；严禁硬编码任何密钥、Token 或凭证。
- **性能与平滑灰度预算**：服务端支持 `off → audit_only → enforce_cli → enforce_all` 灰度切换，浏览器 WASM 与 Native 客户端零回归；1,000 并发 Agent 下网关新增 P99 `< 2ms`（总 P99 `< 10ms`），本地守护单实例 RSS `< 15 MiB`，核心感知快照严格 `< 500 Tokens`。
