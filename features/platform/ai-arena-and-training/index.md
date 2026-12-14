Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# 对战 AI、XianArena 与训练评测管线

## 能力概述

提供分层战斗决策 AI（确定性 Utility AI / 脚本 Boss / 可选神经推理与 DynaReason 外挂权重热切换）、XianArena 10v10 平衡实验室与跨语言语义 Tokenizer、`sim-bench` 蒙特卡洛校准以及 XianGuide 三模态 AI 语料 Smoke 评测闭环。

## 触发方式

- **在线战斗 AI**：服务端与客户端默认使用零外部依赖的 `game-ai` Utility AI、`boss_script` 与 `npc_smart`；启用 `--features neural-runtime` 或 `--features dynareason-policy` 时开启推理后端与 `.dkw`/`.dkwp` 热更新。
- **离线实验室与校准**：运行 `xianarena` CLI / Oracle HTTP 服务、`sim-bench` 压测套件，或运行 `python3 scripts/run_ai_smoke_benchmark.py --dataset-dir <dir>` 执行三模态训练评测。

## 行为与规则

1. **分级战斗 AI 与零停机热切换（`crates/game-ai`）**：
   - 默认路径（兼容 `wasm32`）：确定性 Utility AI + 团队黑板 + 职业/阵法/灵兽战术；`boss_script`（五岳/问道塔/太虚/栖境护灵）与 `npc_smart`（星宿/卦主）全面由 `xiantier` 星级驱动真实配装；
   - 可选 `neural-runtime` / `dynareason-policy`：纯 Rust 低延迟推理、Static Catalog KV-Cache、微批处理与 RCU 原子热替换 `.dkw` / `.dkwp` 外挂知识权重，单步超时自动无感回退至 Utility AI。
2. **XianArena 10v10 模拟与平衡 CI（`crates/xianarena`）**：
   - 集成 IS-MCTS / Neural-MCTS 搜索、A/B 平衡回归、Meta Solver、数值敏感性分析、Patch 注入（`patches/*.toml`）与 Oracle 中文教练复盘；基准夹具位于 `benchmarks/{neural_mcts,skill_transfer,tactical_puzzles}/`。
3. **跨语言语义 Tokenizer 与 Pet V2 词表契约（`xianarena` ↔ `python/xianarena_ml`）**：
   - **v1 战斗机制语义 Tokenizer（`crates/xianarena/src/ml/tokenizer.rs`，`TOKENIZER_SCHEMA_VERSION = 1`）**：由 live `GameData` 动态编译 `global_ctx[16]`、`entities[20, 64]`、`bench_pets[10, 16]`、`semantic_catalog[*, 48]`，保留 5 个基础灵兽原型槽位；`PartialObs` 模式下严禁向观察方泄露敌方 MP/怒气/精准八维与替补宠数；与 `python/xianarena_ml/tokenizer.py` 通过 Golden 校验强制 `max_abs_diff < 1e-6`；
   - **Pet V2 扩展观测与词表（`crates/xianarena/src/mechanics/pet_v2_vocab.rs`）**：完整覆盖全部 32 种灵兽原型、86 个结构化灵兽技能与天干五阶编码（`戊=0 .. 甲=4`），输出定宽 `PET_V2_OBS_DIM = 32` 特征向量。
4. **蒙特卡洛校准与三模态训练管线（`sim-bench` / `ml/` / `python/xianguide_dataset/`）**：
   - `sim-bench` 并行验证战斗平衡与 10 期千人经济稳态（如 XianTier `7×7×200 = 9,800` 场矩阵），报告按需输出至 `target/sim_reports/`；
   - `ml/combat_model/` 提供 NumPy/PyTorch BC+DPO、PPO 自博弈与 PSRO 联赛；`scripts/run_ai_smoke_benchmark.py` 一键验证 Combat BC+DPO、DynaReason Rule-KB 零幻觉/反事实自适应及 Macro Policy 基线。

## 关键状态与异常

- **状态**：Utility 确定性态、神经/DynaReason 推理热切换态、Golden 跨语言校验态、压测校准红线判定态。
- **异常与红线**：推理超时或权重验签失败必须自动回退 Utility AI 保证战局不中断；`PartialObs` 观测泄露敌方隐藏属性或 Rust↔Python 张量误差 `>= 1e-6` 直接阻断 CI。

## 关联逻辑模块

- [AGENTS.MD](../../../AGENTS.MD) — `crates/game-ai`、`crates/xianarena`、`crates/sim-bench`、`ml/`、`python/{xianarena_ml,xianguide_dataset}/`、`benchmarks/`
