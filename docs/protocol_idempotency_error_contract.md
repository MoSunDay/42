# 《仙盟斩道》协议一致性、动作幂等键与服务端→CLI 脱敏错误映射契约

> 权威强类型实现见 `crates/shared-proto/src/{errors.rs,framing_v2.rs,handshake.rs,idempotency.rs}`。

---

## 一、动作幂等键（`IdempotencyKey`）线协议规范

1. **格式**：128-bit（16 字节）唯一键 `IdempotencyKey([u8; 16])`，文本表示支持 32 位小写十六进制、可选 `0x` 前缀或标准 UUID 连字符格式。
2. **线编码（零破坏性扩展）**：
   - 在 Wire Frame v2 帧头设置 `FLAG_HAS_IDEMPOTENCY (0x0010)` 时，业务载荷前缀固定 16 字节大端 `IdempotencyKey`，紧随标准 `bincode` 编码的 `ClientMsg`；
   - 认证标签覆盖完整帧头与带幂等前缀的载荷，严防篡改或剥离幂等键。
3. **强制覆盖操作范围**（`requires_idempotency(msg) == true`）：
   - 交易行：`MarketListItem`、`MarketListStack`、`MarketBuy`、`MarketBuyQty`；
   - 装备与宝石：`CraftEquipment`、`IdentifyEquipment`、`BurnEquipment`、`RenewEquipmentBurn`、`SynthGem`、`SocketGem`、`ActivatePotential`、`ApplySpiritAnchorJade`、`EnlightenEquip`、`SalvageBoundItem`；
   - 法器与灵兽：`RechargeArtifact`、`WashPetAptitude`、`FusePets`、`UsePetUpgradePill`、`LearnPetBook`、`IgnitePetBurn`、`ReleasePet`；
   - 统一包裹与仓库：`Inventory(UseItem | BatchSalvage | OpenContainerItem | MoveContainer)`。
4. **重复提交语义**：服务端在 TTL 窗口内缓存 `(account_id, idempotency_key)` 处理回执；正在执行中返回 `GameErrorCode::IdempotencyConflict`，已完成则幂等返回或阻止二次扣费。

---

## 二、服务端 → CLI 脱敏错误码映射表（Zero-Leak Contract）

所有底层安全校验、协议不匹配、风控拦截与内部异常在跨过 CLI 出口时**必须**由 `map_game_error_for_cli` 归一化，**严禁向 Agent 透传任何规则名、风控分值、验签错误或栈追踪**。

| 服务端 `GameErrorCode` | CLI 退出码 | 脱敏 `error.kind` | 对外 `error.code` | 可重试 | 说明 |
| :--- | :---: | :--- | :--- | :---: | :--- |
| `ProtocolMismatch` / `ClientUpgradeRequired` | `4` | `AuthOrUpgradeRequired` | `CLIENT_UPDATE_REQUIRED` | 否 | 统一提示升级 `xiancli`，不暴露内部指纹比对细节 |
| `AuthFailed` / `InvalidToken` / `DuplicateLogin` / `SessionInvalidated` | `4` | `AuthOrUpgradeRequired` | `SESSION_EXPIRED` | 否 | 统一提示重新登录，不区分风控踢线与会话过期 |
| `RateLimited` / `InternalError` | `1` | `RetryableTransport` | `TEMPORARILY_UNAVAILABLE` | 是 | 统一提示短暂退避重试，不暴露具体令牌桶或风控规则 |
| `IdempotencyConflict` | `2` | `BusinessRule` | `IDEMPOTENCY_CONFLICT` | 否 | 同一幂等键正在处理或已完成，阻止重复扣费 |
| 其余领域红线码（如 `GradeBelowATradeForbidden`、`PotentialActivationRequired` 等） | `2` | `BusinessRule` | 原业务枚举名 | 否 | 保留明确游戏业务规则说明供 Agent 调整策略 |
