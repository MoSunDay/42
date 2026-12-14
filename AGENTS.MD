Commit: (working-tree, 基于 9df7b24a17ca965f0f06dbe3c25ed3456ca6df25)

# 42 (《仙盟斩道》) 仓库本地记忆 · AGENTS.MD

## 仓库定位与边界

- **定位**：《仙盟斩道》纯 Rust 帮战回合制仙侠 MMO 全栈 Workspace（15 个 Rust Crate），涵盖确定性 10v10 战斗与核心养成、纯 Rust Turso 权威服务端、Native + Browser WASM `egui-wgpu` 客户端、程序化 3D→2.5D 素材/音频工作站、AI 对战实验室与千人 Agent 自动化工具链。
- **核心边界**：
  - 零外部数据库服务依赖：服务端内嵌纯 Rust Turso（`turso 0.9.0-pre.2`，MVCC/WAL 双模，Schema v13，兼容既有 `.sqlite` 文件）。
  - 零巨图 / 零预录音频：客户端与工作站共用 `xianforge-core` 程序化 3D→2.5D 建模、SDF UI/图标与 DSP 音频合成。
  - 反作弊双仓边界：`crates/game-server` 通过相对路径依赖外部同级仓库 `/root/xian-shield`（`xian-shield-wire` / `xian-shield-server` / dev-dep `xian-shield-client`）；反作弊规则实现与签章根密钥不落入本仓。
  - 本仓不设 `agents/` 子目录；全仓逻辑地图收口于本文件，用户与调用方可感知能力统一维护在 [features/index.md](./features/index.md)。

## Workspace 逻辑地图（15 个 Crate）

### 1. 公共底座（零 IO，Native / WASM / Server / AI 共用）

| Crate | 职责与边界 | 关键源码锚点 |
| :--- | :--- | :--- |
| `crates/game-data` | 强类型静态数值表（24+ TOML）编译内嵌与启动不变量校验；不含运行时状态 | `src/{lib,schema,validate*}.rs`、`data/*.toml`、`data/{items,newbie_guide}/` |
| `crates/shared-proto` | Native/WASM 共享 `bincode` 线协议、Wire Frame v2（`FLAG_HAS_IDEMPOTENCY 0x0010`）、128-bit `IdempotencyKey`、握手与 CLI 零泄露脱敏错误映射 | `src/{messages,types,battle,inventory,party,life_skill,pet_realm,challenge_tier,guide,framing_v2,idempotency,errors}.rs` |
| `crates/game-core` | 确定性零 IO 10v10 战斗 FSM、RNG 与 SHA-256 回放、人物/灵兽面板合成、天干五阶装备/宝石/潜能/点化/燃烧、灵兽评级/合宠/化灵丹/燃魂、24 法器、丹药抗性与阵法 | `src/battle/*.rs`、`src/{stats,equipment*,gems,enlightenment,potential_settlement,pet_*,artifacts,medicines,formation,npc_tier_assembly}.rs` |

### 2. 独立纯函数领域引擎（零 IO，端口抽象由服务端适配）

| Crate | 职责与边界 | 关键源码锚点 |
| :--- | :--- | :--- |
| `crates/xianlife` | 四系唯一生活专精（锻造/炼丹/炼器/驭兽）、对战精力闭环、四轨制作与灵符委托、周榜与反垄断加成曲线 | `src/{lib,ports,spec/,profession,vigor,craft/,commission,ranking,bonus_curve}.rs` |
| `crates/xiantier` | `1★ 戊-` ~ `7★ 甲+` 对话挑战星级配置、真实 6 部位装备与 32 原型灵兽合成器、7 大对话挑战目录、四通道基点（`bps`）奖励缩放器 | `src/{lib,ports,tier_profile,dialogue_catalog,equip_builder,pet_builder,reward_scaler,ai_preset}.rs` |
| `crates/xianguide` | 8 章节新手指引纯函数状态机、动作匹配器、测验与起步包红线、三模态 AI 训练语料 Golden Schema 与 PII 零泄露守卫 | `src/{lib,ports,spec,state,onboarding,matcher,quiz,starter_kit}.rs`、`src/chapters/`、`src/telemetry/` |

### 3. 运行时与素材引擎

| Crate | 职责与边界 | 关键源码锚点 |
| :--- | :--- | :--- |
| `crates/game-server` | 权威 MMO 服务端（二进制 `game-server`、`xianguide-export`）：RFC6455 二进制 WS 网关、鉴权与 `xian-shield` 反作弊、Turso ACID 持久化（`migrate_v1..v13`、`ItemUidAllocator`、`VACUUM INTO` 热备）、Admin HTTP API、AOI 世界与 50% PVP 锁、组队/实时战斗/7 大日常与星级对话总线/帮战结算/万灵栖境、统一包裹/锻造/宠物/市场/掉落及 `life_adapter`/`guide_adapter` | `src/net/`、`src/db/`、`src/{auth,config}.rs`、`src/{world,party,pvp,challenge_dialogue,guild_war,pet_realm}/`、`src/{inventory,equip_forge,pet_service,market,life_adapter,guide_adapter}/`、`src/{loot,war_settlement}.rs`、`migrations/` |
| `crates/game-client` | Native（`wgpu`）+ Browser WASM（`cdylib` + `wasm-bindgen`）纯 Rust 客户端：国风 2.5D 着色器/HDR 泛光/纸娃娃缓存、战斗导演编排与回放、全量纯 Rust `egui-wgpu` UI（零 JS DOM 业务面板）、WASM 桥接与 WebAudio 零延迟引擎 | `src/gpu/`、`src/rendering/`、`src/{scene_layout,world_scene,battle_scene,assets}/`、`src/ui/`、`src/platform/web/` |
| `crates/xianforge-core` | 零文件系统、WASM 兼容纯算法核：参数化 3D→2.5D IR/光栅化、SDF 技能图标与 UI 蓝图、物理建模国风音频 DSP、2.5D 地图网格与寻路 | `src/{core,builders,audio,maps_core,skill_icons,ui_blueprint}/` |
| `crates/xianforge-studio` | 离线素材工作站（二进制 `xianforge`）：CUI REPL、Web 控制台（`:8765`）、增量构建缓存、GLB/Sprite/Atlas 导出与 5 类自动审计 | `src/{cui,render,server,core,builders,audio,maps}/` |

### 4. AI 决策、蒙特卡洛模拟与训练管线

| Crate | 职责与边界 | 关键源码锚点 |
| :--- | :--- | :--- |
| `crates/game-ai` | 确定性 Utility AI、团队黑板、职业/阵法/灵兽战术、`boss_script`（五岳/问道塔/太虚/栖境护灵）与 `npc_smart`（星宿/卦主，接入 `xiantier`）；可选 feature `neural-runtime` 与 `dynareason-policy`（`.dkw`/`.dkwp` RCU 原子热切换，默认与 `wasm32` 编译零外部 ML 依赖） | `src/{policy,utility,blackboard,class_ai,party_tactics,pet_tactics,lethal}.rs`、`src/{boss_script,npc_smart,neural,dynareason}/` |
| `crates/sim-bench` | Rayon 并行 5v5/10v10 战斗与多周期经济蒙特卡洛校准器（覆盖基础战斗/经济、宠物 v2、物品市场、组队、生活技能、万灵栖境、星级挑战）；报告输出走 `target/sim_reports/` 或显式参数 | `src/{combat_sim,economy_sim,pet_v2_sim,item_market_sim,party_balance_sim,life_skill_*,pet_realm_*,challenge_tier_*}.rs` |
| `crates/xianarena` | 10v10 对战实验室、IS-MCTS / Neural-MCTS 搜索、A/B 平衡/Meta Solver/敏感性/Neural CI、Oracle 教练服务、v1 跨语言语义 Tokenizer（5 基础原型槽，与 `python/xianarena_ml/tokenizer.py` 误差 `< 1e-6`）及 Pet V2 词表扩展（32 原型/86 技/天干五阶） | `src/{arena,search,balance,dataset,ml,mechanics,oracle,canary}/` |

### 5. 自动化 CLI 与千人压测集群

| Crate | 职责与边界 | 关键源码锚点 |
| :--- | :--- | :--- |
| `crates/xianmeng-cli` | 面向 Agent 的单行 JSON CLI、脱敏错误与退出码归一化、6+1 零 LLM Playbook Runner 与 OpenCoder Agent Loop | `src/{cli*,output,transport,playbook*,agent_loop}.rs`、`src/runner/` |
| `crates/agent-fleet` | 1,000+ 无头纯 Rust 客户端协程池、优先级 QPS 唤醒调度器、生态自愈、人机混合帮战及各专项战备/冷启动模块（可选 `dynareason-policy`） | `src/{pool,scheduler,ecosystem,party_coord,item_prep,pet_prep,life_prep,pet_realm_hunt,challenge_tier_prep,guide_cold_start*}.rs` |

## 非 Crate 目录职责

- `assets/`：程序化纯文本资产蓝图（`audio/`、`characters/`、`creatures/`、`items/`、`maps/`、`maps_ext/`、`mounts/`、`npcs/`、`scenes/`、`ui/`、`vfx/`、`batch_starter_pack.yaml`）。
- `web/`：XianForge Studio（`:8765`）本地零 CDN Web 控制台与 WebGL2 视口静态资源。
- `web-client/`：浏览器 WASM 极薄宿主壳（`index.html`、`boot_shell.js`、`audio_engine.js`、`audio_worker.js`、`Trunk.toml`、`build_wasm.sh`；构建产物输出至 gitignore 的 `dist/`）。
- `ml/`：战斗模型训练与权重产物（`ml/combat_model/` NumPy/PyTorch BC+DPO/PPO/PSRO、`ml/dynareason_artifacts/` `.safetensors`/`.dkw`/`.dkwp`）。
- `python/`：跨语言校验与数据治理库（`python/xianarena_ml/tokenizer.py`、`python/xianguide_dataset/` 清洗/切分/导出/三模态 Smoke 基准）。
- `skills/xianmeng-player/`：OpenCoder Agent Loop 策略 Skill 与 6 套人设模板（`SKILL.md`、`personas.json`）。
- `benchmarks/` & `patches/`：MCTS/战术解谜基准夹具与平衡性 CI Patch 配置。
- `scripts/`：发布打包（`package.sh`）、Turso 迁库隔离对账（`verify_turso_migration_reconcile.py`）、指引语料导出与 Smoke 评测（`export_guide_dataset.py`、`run_ai_smoke_benchmark.py`）、红线检查（`check_*_guard.py`）与浏览器 E2E 验真脚本（默认截图输出至 `target/e2e_shots/`）。
- `server.toml` & `examples/demo_forge.cui`：权威服务端配置模板与 XianForge CUI 示例脚本。

## 全局架构不变量与红线

1. **天干五阶唯一品级体系**：全栈（数据/协议/DB/UI/CLI/AI）统一使用 `戊 / 丁 / 丙 / 乙 / 甲`，严禁向用户侧或配置泄露旧英文品级字面量（由 `tiangan_grade_redline`、`tiangan_server_redline`、`tiangan_ui_redline` 三道门禁守护）。
2. **版权与原创净词红线**：静态配置与文档严禁出现第三方竞品专有名词与禁用词（由 `crates/game-data/tests/data_validation.rs` 哈希与词表双重守护）。
3. **纯函数式与模块体量约束**：遵循无 `class` 纯函数式范式（涵盖 Rust 领域 crate、前端脚本与 Python 工具），新增文件 `<= 400` 行、迭代文件 `<= 800` 行。
4. **安全与存储约束**：禁止在源码或 `server.toml` 硬编码凭证（`XIANMENG_ADMIN_TOKEN`、`XIAN_SHIELD_BUILD_KEY_HEX` 一律走环境变量）；严禁对线上数据库直接执行实验性/破坏性 SQL，所有迁库演练须在隔离副本完成对账。
5. **协议幂等与零泄露**：涉及扣费/交易/打造/合宠/消耗的写操作必须携带 Wire Frame v2 128-bit `IdempotencyKey`；服务端错误经 `map_game_error_for_cli` 脱敏后输出，严禁向 Agent 暴露风控或验签内部细节。

## 常用构建与验真入口

```bash
# 离线编译核心二进制与跑红线测试
cargo build --release --offline
cargo test -p game-data --test data_validation --test tiangan_grade_redline --offline
cargo test -p game-server --test ops_admin_and_backup --test tiangan_server_redline --offline
cargo test -p game-client --test tiangan_ui_redline --offline

# 校验服务端配置并启动 / 在线热备
./target/release/game-server check-config --config server.toml
./target/release/game-server serve --config server.toml

# 浏览器 WASM 构建（含包体预算门禁）与全量自包含发布打包
bash web-client/build_wasm.sh
./scripts/package.sh
```

## 平台能力地图

- [features/index.md](./features/index.md) — 核心玩法、客户端/工作站、Agent/AI 与部署运维能力总索引
