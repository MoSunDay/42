# XianCLI 协议一致性与联动反作弊生产验收报告

- **项目**：`pg-01M9M56BGMYERSH588E5DA7M46`（XianCLI · 仙盟斩道面向 Agent 的安全 CLI 工具、协议一致性与联动反作弊双仓体系）
- **验收日期**：2026-12-12
- **交付范围**：6 个子项（Init01–Init06）、**24 / 24 TODO 100% 闭环**
- **当前编译期协议指纹**：`75084106097da4548109a2fd05066ee1c2e878b9a5afc3ee440d2b051313c84c`（短指纹 `75084106097da454`，三仓 Golden 快照严格一致）

---

## 1. 三仓隔离架构与信任边界验收

| 仓库 | 路径 | 职责边界 | 隔离验收 |
| :--- | :--- | :--- | :--- |
| **主游戏仓** | `/home/m/42` | `shared-proto`（编译期 `PROTOCOL_SCHEMA_HASH`、Wire v2、幂等键、脱敏错误映射）与 `game-server`（网关接入安全、联动 `xian-shield-server`、业务风控钩子、Turso v8 审计表、运维只读/热切换接口） | Native & `wasm32-unknown-unknown` 双目标通过 |
| **私有反作弊仓** | `/home/m/xian-shield` | `xian-shield-wire`、`xian-shield-server`、`xian-shield-client`（不透明全双工安全信道）、`release-bridge`（受控官方签名装配）、四维零泄漏门禁与发行流水线 | 单向零回环，Release `.rodata` 无内部结构体名残留 |
| **公开 Agent CLI 仓** | `/home/m/xian-cli` | `xian-cli-transport`（纯业务 Trait + CSPRNG WS Nonce）、`xian-cli-daemon`（`0600` UDS 常驻守护 + 加密凭据库）、`xian-cli-app`（92/92 协议命令 + `<500 Token` 压缩 + 7 宏）、`xian-cli-mcp`（stdio/回环 HTTP）、`skills/`、`examples/` | 四维零泄漏门禁 **0 违规**，无私有仓依赖 |

---

## 2. 自动化门禁与实测验收清单

| 验收维度 | 测试套件 / 门禁工具 | 实测结果 | 结论 |
| :--- | :--- | :--- | :--- |
| **编译期协议一致 & WASM 零回归** | `shared-proto`（Native 11 测 + `wasm32-unknown-unknown` `-D warnings`） | 11/11 通过，0 warnings | **PASS** |
| **服务端安全网关与业务钩子** | `game-server`（`ws_gateway`、`session_and_ingress_security`、`shield_ws_gateway`、`business_anticheat_hooks`、`anticheat_audit_and_admin`、`auth_and_char_sync`） | 16/16 通过 | **PASS** |
| **反作弊内核密码学与规则引擎** | `xian-shield`（RFC 7748/4231/5869、1.6M fps 帧认证、24 场景规则矩阵） | 21/21 通过，0 warnings | **PASS** |
| **CLI 全协议覆盖与 MCP 生态** | `xian-cli`（92/92 即 100% `ClientMsg` 覆检、100 令 1 连复用、满配 `<500 Token`、7 Playbook、MCP stdio/HTTP、`doctor`） | 23/23 通过，0 warnings | **PASS** |
| **三仓联合 E2E 契约矩阵** | `three_repo_gameplay` + `three_repo_faults` | 3/3 通过（1 连接复用、Schema 漂移退出码 `4`、幂等零双扣、战中 `BattleReconnect`） | **PASS** |
| **红蓝 10 维攻防对抗** | `red_team_channel_auth` + `red_team_gameplay_economy` | 10/10 攻击向量 100% 拦截/记分，蓝队零误伤，响应零敏感词泄漏，Turso 100% 留痕 | **PASS** |
| **四阶段灰度与双端零回归演练** | `rollout_and_dual_client_drill`（`Off` → `AuditOnly` → `EnforceCli` → `EnforceAll` → 回滚 `AuditOnly`） | 5 阶段热切换 + 浏览器/Native v1 全流程（登录/创角/入图/移动/交易/战斗）100% 零回归 | **PASS** |
| **四维零泄漏安全门禁** | `check_zero_leak_guard.py --check-strip` & `test_zero_leak_guard.py` | 公开仓 + 官方 stripped 二进制 **0 违规**；6 项泄漏注入 100% 红灯拦截 | **PASS** |
| **受控签名发行与验签** | `release_pipeline.py` & `test_release_pipeline.py` | 6/6 通过（三仓锁定、签名验签、白名单同步、篡改/伪造 100% 拒绝） | **PASS** |
| **代码规范与行数/纯函数门禁** | 全仓自动化扫描 | 双仓所有 `.rs`/`.py` 文件严格 `<= 400` 行，零 `class`，零硬编码凭证 | **PASS** |

---

## 3. 1,000 并发 Agent `--release` 性能基准终验摘要

完整报告见私有仓 `/home/m/xian-shield/docs/benchmark_1000_agents_report.md`：

| 指标 | 生产红线 | `Off`（v1 基线） | `EnforceCli`（全量反作弊 v2） | 判定 |
| :--- | :--- | ---: | ---: | :--- |
| 同时在线并发长连接 | `1,000` | `1,000` | `1,000` (`v2_handshakes_ok = 1000`) | **PASS** |
| 网关消息往返 P99 | **`< 10.0 ms`** | `0.402 ms` | **`0.413 ms`** | **PASS（24x 裕度）** |
| 反作弊 P99 新增开销 | **`< 2.0 ms`** | `0.000 ms` | **`+0.011 ms`**（11µs） | **PASS（181x 裕度）** |
| 本地常驻守护 `VmRSS` | **`< 15.0 MiB`** | — | **`6.35 MiB`**（stripped Release 进程） | **PASS（低于红线 58%）** |
| 本地 UDS IPC 往返 P99 | **`< 5.0 ms`** | — | **`0.026 ms`**（100 令 1 上游连接） | **PASS（192x 裕度）** |
| 感知快照 Token 预算 | **`< 500 Tokens`** | — | 基础 `84`；终局满配/10v10 均 `< 500` | **PASS** |
| `DuplicateLogin` / 心跳误踢 / Turso 审计 | `0` / `0` / 零丢数 | `0` | `0` / `0` / **`200/200`** 零锁阻塞 | **PASS** |

---

## 4. 上线准入结论

全部 24 项研发、安全、攻防、性能与灰度门禁指标均 100% 达标，**同意按《双仓发布与风控运维手册》执行生产环境四阶段灰度上线（`off` → `audit_only` → `enforce_cli` → `enforce_all`），并正式面向外部 LLM Agent 生态开放 `xiancli` 与 `xiancli mcp serve` 接入。**
