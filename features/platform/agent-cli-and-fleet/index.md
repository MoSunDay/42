Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# Agent 自动化 CLI、反作弊与千人集群

## 能力概述

为 OpenCoder Agent、自动化运维与千人级生态压测提供结构化单行 JSON CLI（`xianmeng-cli`）、Wire Frame v2 128-bit 动作幂等键、零泄露脱敏错误契约、6+1 零 LLM 宏执行器、外部反作弊联动（`xian-shield`）及千人无头客户端集群（`agent-fleet`）。

## 触发方式

- **单次/脚本调用**：`./target/release/xianmeng-cli <subcommand>`（覆盖认证/交易/导航/成长/物品/灵兽/生活技能/万灵栖境/星级挑战/新手指引/组队战斗）。
- **Playbook 与 Agent Loop**：调用 `xianmeng-cli` Playbook Runner 或结合 `skills/xianmeng-player/{SKILL.md,personas.json}` 的 6 套人设模板低频唤醒决策。
- **千人生态压测**：运行 `./target/release/agent-fleet` 启动 1,000+ 无头协程池、优先级 QPS 调度器与人机混合帮战审计。

## 行为与规则

1. **128-bit 动作幂等键线协议（`crates/shared-proto/src/{framing_v2.rs,idempotency.rs}`）**：
   - Wire Frame v2 帧头置 `FLAG_HAS_IDEMPOTENCY (0x0010)` 时，载荷前置 16 字节大端 `IdempotencyKey`（支持 `derive_idempotency_key` 确定性派生），认证标签覆盖完整帧头与幂等前缀防篡改；
   - **强制覆盖范围（`requires_idempotency == true`）**：交易行上架/购买、装备打造/鉴定/燃烧/续燃/宝石合成镶嵌/潜能激活/定灵玉/点化/分解、法器充能、灵兽洗髓/合宠/化灵/打书/燃魂/放生、包裹使用/批量分解/开箱/移仓、生活技能全部写操作（查询除外）、`ChallengeTier::StartChallenge` 及新手指引全部写操作（查询除外）。
2. **服务端 → CLI 零泄露脱敏错误契约（`map_game_error_for_cli`）**：
   - 严禁向 Agent 暴露任何风控规则名、风控分值、验签细节或内部栈追踪：

| 服务端 `GameErrorCode` | 退出码 | 脱敏 `kind` | 对外 `code` | 可重试 |
| :--- | :-: | :--- | :--- | :-: |
| `ProtocolMismatch` / `ClientUpgradeRequired` | `4` | `AuthOrUpgradeRequired` | `CLIENT_UPDATE_REQUIRED` | 否 |
| `AuthFailed` / `InvalidToken` / `DuplicateLogin` / `SessionInvalidated` | `4` | `AuthOrUpgradeRequired` | `SESSION_EXPIRED` | 否 |
| `RateLimited` / `InternalError` | `1` | `RetryableTransport` | `TEMPORARILY_UNAVAILABLE` | 是 |
| `IdempotencyConflict` | `2` | `BusinessRule` | `IDEMPOTENCY_CONFLICT` | 否 |
| 其余业务红线错误码 | `2` | `BusinessRule` | 原业务枚举名 | 否 |

3. **反作弊双仓联动（`server.toml` `[anticheat]` + `/root/xian-shield`）**：
   - 支持 `off | audit_only | enforce_cli | enforce_all` 四档灰度；周期质询（默认 `12..=28s`、超时 `6s`）与吊销构建列表（`revoked_build_ids`）；签章根密钥严禁入库，仅由环境变量 `XIAN_SHIELD_BUILD_KEY_HEX` 注入。
4. **千人无头集群（`crates/agent-fleet`）**：
   - 支撑 1,000+ 无头协程长连接、优先级 QPS 唤醒调度、断线自愈、生态与人机混合帮战压测，以及生活/物品/灵兽/栖境/星级/新手冷启动专项准备器。

## 关键状态与异常

- **状态**：未认证、会话有效（断线重连触发一次性 256-bit 令牌轮换）、幂等执行中/已回执缓存态、反作弊质询待响应态。
- **异常与红线**：幂等键重复提交返回 `IDEMPOTENCY_CONFLICT` 阻止二次扣费；鉴权/协议不匹配统一退出码 `4`；限流或临时故障统一退出码 `1` 提示退避重试。

## 关联逻辑模块

- [AGENTS.MD](../../../AGENTS.MD) — `crates/shared-proto`（`idempotency.rs`、`framing_v2.rs`）、`crates/xianmeng-cli`、`crates/agent-fleet`、`skills/xianmeng-player/`、外部仓 `/root/xian-shield`
