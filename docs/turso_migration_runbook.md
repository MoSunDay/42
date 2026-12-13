# 生产库 SQLite → 纯 Rust Turso（Schema v7 统一物品体系）上线升级与回滚手册

## 1. 安全红线（严禁违反）
- **禁止直接对线上原库执行实验性迁移或破坏性 SQL（`UPDATE`/`DELETE`/`DROP`/`TRUNCATE`）**。
- 所有切换前演练必须在隔离临时副本（`tempfile` / `backups/` 独立时间戳目录）中完成对账与压测，确认误差 `diff == 0` 后方可停服割接。

## 2. 上线前一致热备与隔离演练
```bash
# 2.1 在隔离副本上执行 13 类角色资产对账 + Turso 迁移 + MVCC/WAL 双模 50 轮重启并发压测
python3 scripts/verify_turso_migration_reconcile.py \
  --source backups/pre_turso_20261212/xianmeng.sqlite \
  --run-rust-drill
```
- 核对输出 JSON 中：
  - `"ok": true`
  - `"diffs": []`（逐角色 13 类资产：装备、法器+充能、灵兽、宝石、点化石、丹药、锻材、定灵玉、续燃灵药、化灵丹、洗髓丹、灵尘、灵诀书 100% 守恒）
  - `"integrity_ok": true`（`PRAGMA integrity_check == ok`）
  - `"rust_turso_50_restart_drill_ok": true`（MVCC 50 轮重启 + WAL 50 轮重启 + 16 并发混合写入零撞号、零负余额）

## 3. 正式停服热备与 Turso 割接步骤
1. **优雅停服并归档只读原库快照**：
   ```bash
   STAMP=$(date +%Y%m%d_%H%M%S)
   mkdir -p "backups/pre_cutover_${STAMP}"
   cp -a data/xianmeng.sqlite* "backups/pre_cutover_${STAMP}/"
   sha256sum "backups/pre_cutover_${STAMP}/xianmeng.sqlite"* > "backups/pre_cutover_${STAMP}/SHA256SUMS.txt"
   ```
2. **核对 `server.toml` 数据库配置**：
   - 默认推荐：`journal_mode = "mvcc"`（纯 Rust Turso `BEGIN CONCURRENT` 乐观并发 + 自动冲突重试）。
   - 如需保持传统 SQLite 工具直接可读文件头（`0x02 0x02`）：可设置 `journal_mode = "wal"`（`BEGIN IMMEDIATE`）。
3. **启动新版纯 Rust Turso `game-server`**：
   - 启动时自动幂等执行 `Schema v6`（全局 `global_id_sequences` 持久化 52-bit `ItemUid` 序列）与 `Schema v7`（统一 `character_inventory_stacks`、`item_ledger_logs` 与 `item_def_id` 双向回填）。
   - 启动日志确认 `PRAGMA integrity_check == ok` 且无外键冲突。
4. **切流后立即触发一次线上热备（`VACUUM INTO`）**：
   - 调用运维接口 `POST /admin/backup`（带 `X-Admin-Token`），校验备份文件生成且可独立打开校验。

## 4. 紧急零损回滚方案
若割接后出现异常需立即回退至旧版本：
1. 停止新版 `game-server`。
2. 将当前异常库归档至 `backups/failed_cutover_${STAMP}/` 保留现场，**切勿直接覆盖删除**。
3. 从只读备份恢复原库并核对 `SHA256SUMS.txt`：
   ```bash
   cp -a "backups/pre_cutover_${STAMP}/xianmeng.sqlite"* data/
   (cd "backups/pre_cutover_${STAMP}" && sha256sum -c SHA256SUMS.txt)
   ```
4. 拉起旧版服务并核对角色登录与背包/坊市快照。
