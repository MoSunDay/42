Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# 初始化仓库本地记忆体系并全量移除 legacy docs/ 目录

## Context

- 原 `docs/` 目录累积 131 个文件（73 MB），混杂历史项目计划、Opencoder payload、阶段验收报告、E2E 截图与多份已落后于代码真相的设计稿（如旧英文品级、旧 SQLite WAL 描述与旧 5 灵兽 Tokenizer 说明），且根目录 `README.md` 仍停留在早期 `XianForge 2.0 (src/)`。
- 参照 OpenCoder `repo-local-memory` Skill 与仓库定制约定（不建 `agents/` 目录、以 `AGENTS.MD` 为顶层逻辑地图），建立当前态可信文档体系并彻底清退 `docs/`。

## Change Summary

- 新建顶层逻辑地图 [AGENTS.MD](../../../AGENTS.MD) 与能力地图 [features/index.md](../../index.md)。
- 对照源码与 `crates/game-data/data/*.toml` 核验后，新建 12 份稳定能力卡（7 份 `features/gameplay/*/index.md` + 5 份 `features/platform/*/index.md`），完整吸收并纠偏原 `docs/` 中 9 份有效技术/契约/运维规范。
- 解耦全仓 17 处对 `docs/` 的编译/测试/打包/E2E 落盘硬引用（`data_validation.rs`、`ops_admin_and_backup.rs`、`xianmotion_10v10_stress_and_shots.rs`、`challenge_tier_balance_and_economy.rs`、`sim-bench` 注释、`scripts/package.sh` 与 10 个 `scripts/*_e2e*.py`）。
- 全量移除 `/root/42/docs/` 目录（释放 ~73 MB 历史产物与截图），并刷新根目录 `README.md` 指向 `AGENTS.MD` 与 `features/index.md`。

## Impact Surface

- **文档入口**：所有逻辑地图收敛至 `AGENTS.MD`，玩法/平台/运维契约收敛至 `features/{gameplay,platform}/*/index.md`。
- **测试与脚本**：`data_validation` 版权净词门禁转为覆盖 `AGENTS.MD` 与 `features/gameplay/equipment-and-economy/index.md`；`ops_admin_and_backup` 运维手册校验转为指向 `features/platform/ops-and-deployment/index.md`；`package.sh` 改为打包 `AGENTS.MD` 与 `features/` 运维入口；所有 E2E 截图与压测报告默认输出至 gitignore 覆盖的 `target/{e2e_shots,sim_reports}/`。

## Notes / Compatibility

- E2E 与压测脚本保留环境变量覆盖（`XM_E2E_SHOT_DIR`、`XM_MOTION_SHOT_DIR`、`XIANTIER_BENCH_REPORT_OUT`），确保运行任何测试或验真脚本都不会重新创建 `docs/`。
- 本仓库不设 `agents/` 子目录与 `repo-memory.md`，后续迭代维护遵循 `repair-on-touch` 原则仅更新受影响文档。

## Related Docs

- [AGENTS.MD](../../../AGENTS.MD)
- [features/index.md](../../index.md)
- [部署与运维能力卡](../../platform/ops-and-deployment/index.md)
