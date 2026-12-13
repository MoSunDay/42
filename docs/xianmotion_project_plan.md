# XianMotion · 《仙盟斩道》生产级战斗打击感、全技能高质感动效与统一演武编排规划

> **关联项目**：主游戏 `仙盟斩道`（`pg-01M9DKP9PDQMYSG5W91CRGJCW4`）｜素材工作站 `XianForge`（`pg-01M9DKTJRA1YY24CTSNCYS0D0S`）｜演出交互 `XianUI`（`pg-01M9JNZ3G1JFDQB79CBVN7YZKP`）｜装备换装 `XianEquip`（`pg-01M9JQHKQEVRBYMQ5ENGQED8DG`）  
> **主仓库**：`/home/m/42`  
> **Opencoder 控制台**：`http://192.168.31.159:8091/#project=pg-01M9M0F377XWKXH5002GW5WZ89`

---

## 一、现状量化诊断（基于 `/home/m/42` 源码逐行审计）

| 评估维度 | 当前实测现状 | 商业级生产目标 | 关键源码根因 |
| :--- | :--- | :--- | :--- |
| **动作-VFX-伤害帧同步** | **250ms–860ms 错拍** | **≤ 16ms（±1 帧）** | `dispatch_cast.rs:177,249` `t=0` 盲发整套 VFX/法器；`director/timing.rs:135` 近战 Frame 0 抢扣血（峰值在 Frame 3 `+250ms`） |
| **打击音效响应与混音** | 首帧滞后 **200–500ms** + 吞连击 | **< 15ms** 预解码三拍分层 | `transport.rs:104-105` 每次合成重解 130+ 蓝图；`audio.js:10` 85ms 节流撞 48ms 连击；`app.js:398` 截断 2 音；`composer.rs` 缺 Sub-Bass 与脆响瞬态 |
| **攻击打击与受击反馈** | 全局卡死顿帧、常量击退、等比缩放 | 攻受局部顿帧+微抖、方向运镜、挤压拉伸 | `playback.rs:40-46` 全局冻死与时钟撕裂；`dispatch_combat.rs:42` 固定击退；`render_core.rs:498` 仅标量 `scale`；`battle_camera.rs` 无 `roll` 与方向反冲 |
| **非攻击/法器/灵兽动画感** | 单一 `sin()` 施法、12 宠塌缩 5 族、0/86 宠技专属 | 6 大施法姿态、24 器型动态、12 宠独立库 | `animations.rs:24-98` 对称 `sin()`；`creature_anims.rs:375` 致 `avian` 冻僵/`monkey_warrior` 尾旋；Pet v2 三处查表断链；`status_auras.rs:265` 隐身画金莲 |
| **GPU 渲染与后处理上限** | 8-bit LDR 无 Bloom/扭曲 + Shader 9 碰撞 | HDR + 4 级 Kawase Bloom + 扭曲/色差/水墨 | `02_vfx_frag.wgsl` 出口硬钳 `[0,1]`；`04_character_passes.wgsl:26-43` Shader 9 碰撞致瀑布/传送门死代码；静态 VFX 白传 2KB 骨骼 |
| **XianForge 创作与审计** | 5 滑块死参数、Studio 与 Client 编排分家 | 统一 `CombatMotionSpec` IR + 双人时间轴 | `vfx_studio/mod.rs:178-203` 写入 5 字段被完全忽略；Studio 无 WebGL2 Bloom/音画同步；`audit` 不检帧同步/僵骨/伪复用 |

---

## 二、核心架构设计

1. **全栈唯一动效编排 IR（`CombatMotionSpec` + `AnimationEventTrack`）**
   - 在 `xianforge-core` 统一定义四阶段（`Anticipation / Travel / Impact / Afterglow`）时间轨、非线性缓动曲线、局部顿帧、方向震屏/滚转、屏幕冲击与三拍分层音效，彻底打通 `xianforge-core` → `xianforge-studio` → `game-client`。
   - 激活 Studio 既有 5 项死参数（`duration / scale / glow_intensity / particle_density / shake_amp`），收敛 Studio 与 `game-client` 冲突的 VFX→SFX 映射表。
2. **单时钟帧级同步与极致打击感闭环**
   - `BattleActionDirector` 与 `battle_clock_sec` 统一驱动 VFX 分段、近战 `HitFrame`、局部化顿帧+受害者高频微抖、非等比挤压拉伸（`scale_xyz`）、1 帧纯白剪影+描边闪亮、矢量权重分级击退、弹簧阻尼方向反冲与微滚转运镜。
   - 升级 `wgpu` 离屏 HDR (`Rgba16Float`) + 4 级 Kawase Bloom + 径向热浪扭曲/色差脉冲/水墨冲击帧 + 实时绑定 `weapon_r` 刀尖的国风水墨飞白缎带 + 定向速度拉伸 GPU 粒子 + 零骨骼 Instancing 批处理。
3. **全品类非攻击技能、法器、灵兽与状态动画感**
   - 32 骨预算内实现人形脊柱分层与 2 节发尾/飘带/裙摆延迟链；建立 6 大差异化施法姿态（封/疗/辅/雷/器/召）、10 类武器专属攻击与三连递进刀轨、腾跃冲刺与转身疾归。
   - 精雕封系符链八卦、治疗甘露传导、复活金莲光柱、24 法器 6 大器型物理动态、召唤入退场、4 类丹药与抗药、真防御/闪避/逃跑事件闭环、`BlessedRevive` 神佑华彩、12 套灵兽独立动作与 14 个核心主动/特技专属 VFX、34+ 立体状态光环与真半透隐身。
4. **零延迟分层声景与生产级演武工坊**
   - `OnceLock<AssetCatalog>` 常驻 + 进战预解码池 + 多变体轮播 + 32ms 防吞音 + BGM 侧链避让；纯 Rust 合成器新增 `sub_boom`（35–70Hz）、`transient_crack`、Biquad 共振滤波与动态 ADSR。
   - 升级 XianForge Studio 双人攻防多轨时间轴、WebGL2 Additive/Bloom、关键帧/事件帧标记器、可视化 SFX 混音台、带骨骼 GLB 2.0 导出，并扩展 `xianforge audit` 强制拦截错拍（`>16ms`）、僵骨、穿地、改色伪复用与性能回退。

---

## 三、项目 / 子项 / TODO 全景（6 大子项 · 23 条可执行 TODO）

| 子项 | 阶段 Tag | 子项 ID | TODO 数 | 核心交付 |
| :--- | :--- | :--- | :---: | :--- |
| **01 · 单时钟帧级卡点引擎、统一动效编排 IR 与现网错拍/断链根治** | `P0-单时钟卡点与动效IR底座` | `pi-01M9M0F3854KSYNHKB76ASW17S` | 4 | `CombatMotionSpec` IR、根治 250–860ms 错拍、修 Shader 9/Pet v2/60Hz HUD、四元数 SLERP + 叠加受击层 |
| **02 · HDR 泛光后处理、国风水墨着色器与 GPU 定向粒子渲染底座** | `P1-HDR泛光与水墨GPU管线` | `pi-01M9M0F3BE9GZ762B049Y6PBNR` | 4 | HDR + 4 级 Kawase Bloom、热浪扭曲/色差/击杀闪屏、水墨动态刀尖缎带/分支闪电、定向粒子与零骨骼批处理 |
| **03 · 极致打击感重塑：局部顿帧、动感运镜、物理受击反馈与多段连击演出** | `P2-攻击打击感与物理受击` | `pi-01M9M0F3E5T8YPZ4KQYWVG9VJK` | 4 | 攻受局部顿帧+微抖、方向反冲/Roll/非对称推拉、非等比挤压拉伸+1 帧白剪影+分级击退、10 武器与三连刀轨 |
| **04 · 其他技能与全战场动画感重塑：分系施法、24 法器动态、灵兽动作与立体光环** | `P3-全技能动画感与灵兽法器` | `pi-01M9M0F3H0MAAGV4V6WD1QEVP3` | 4 | 脊柱分层+6 大施法姿态、封/疗/净/复仪式演出、24 法器 6 器型动态+召唤/吃药/防/逃/神佑、12 宠骨架+宠技+34 状态 |
| **05 · 零延迟多层打击音效引擎与全战斗国风分拍声景重塑** | `P4-零延迟分层打击音效` | `pi-01M9M0F3KK5YSA1J5AEXFEQ943` | 3 | WebAudio 4 联修复+预解码+侧链避让、Sub-Bass/脆响/Biquad/ADSR 合成器升级、三拍分层 SFX 与唯一映射源 |
| **06 · XianForge 动效演武工坊升级、生产级自动化门禁与全技能实景总验收** | `P5-演武工坊与生产级质检验收` | `pi-01M9M0F3NZ9BP0JNNJHKZ6R120` | 4 | 双人演武时间轴+WebGL2 Bloom、关键帧/SFX 混音器+带骨骼 GLB、<=16ms/零僵骨/零伪复用 `audit`、10v10 压测与 Firefox 实景验收 |

---

## 四、可生产工程红线

- **帧同步与手感硬指标**：全品类动作 `|vfx_impact_t - effect_t| <= 16ms`、`anim_hit_frame` 与 `sfx_impact` 同步误差 `<= 16ms`，Web 音效实机响应 `< 15ms`，无障碍三档（`Standard / Reduced / Static`）全合规；
- **架构与代码纪律**：100% 纯 Rust（Native + `wasm32-unknown-unknown` 双端 `0 warnings`），前端零 `class` 纯函数式风格，所有新增文件 `<= 400` 行、迭代文件 `<= 800` 行，严禁硬编码敏感数据与破坏性直接 SQL；
- **性能与体积预算**：10v10 满特效稳定 `>= 60fps`（支持 WebGPU 与 WebGL2 自动降级），WASM 核心蓝图 `< 100 KiB` gzip、总传输 `< 3.00 MiB` gzip。
