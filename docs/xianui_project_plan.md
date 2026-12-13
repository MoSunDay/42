# XianUI · 仙盟斩道 梦幻/神武级国风交互重塑与回合对战演出引擎

- **Opencoder 项目 ID**：`pg-01M9JNZ3G1JFDQB79CBVN7YZKP`
- **控制台链接**：`http://192.168.31.159:8091/#project=pg-01M9JNZ3G1JFDQB79CBVN7YZKP`
- **关联主游戏项目（MVP）**：`仙盟斩道 · 全Rust帮战回合制仙侠MMO`（`pg-01M9DKP9PDQMYSG5W91CRGJCW4`）
- **关联素材工作站**：`XianForge`（`pg-01M9DKTJRA1YY24CTSNCYS0D0S`）
- **关联模拟与对战模型平台**：`XianArena`（`pg-01M9G4BTYN8X47NNMB92HC75YB`）
- **主代码库**：`/home/m/42`
- **结构化建项载荷**：`docs/xianui_project_payload.json`

---

## 一、MVP 深度审计结论（为什么现在“一回合眨眼就没”）

1. **演播时长过短且动作严重抢跑重叠**：
   - 实测 `crates/game-client/src/battle_scene/draws.rs:177-195`：`event_duration_secs` 将 `SkillCast` 硬编码为 `0.42s`、`ArtifactCast` 为 `0.48s`、`DamageDealt` 为 `0.36s`、`StatusApplied` 为 `0.24s`、`UnitDefeated` 为 `0.32s`、`TurnStarted/Ended` 为 `0.14s`。
   - 实测 `battle_scene/mod.rs:346-354`：`playback_queue` 采用扁平 1:1 `BattleEvent` 固定计时队列，与 3D 位移动画（`UnitAnimOverride` 0.72~0.86s）、4 阶段 VFX 编排器（`SkillVfxChoreographer` ~1.8s）与 Cut-in（0.46s）完全脱节，导致上一单位尚未命中/归位下一单位便抢跑开演、多段连击归位后继续跳字、5 目标群攻特效播完才串行发呆扣血、动作间 0 呼吸空拍。
2. **战斗操作流偏网页表单，缺失梦幻西游 / 神武经典肌肉记忆**：
   - 底部 `#battle-hud` 遮挡近半个 2.5D 战场，采用逆向的“先选目标再点技能”，缺失 **右侧极简操作栏 + 先选技后点目标施法准星 + 右键三级回退 + `Alt+Q` 重复施法**。
   - 10v10 满编 20 单位头顶 `.battle-unit-tag` 卡片信息过载且互相重叠，缺少极简血蓝盾条 + 紧凑状态角标 + **右键/长按单位详情浮窗**。
   - `battle_scene/commands.rs:24` 与 `web-client/ui/battle/actions_view.js:241` 强制屏蔽了召唤兽主动技能，未接入 XianArena 已补齐的 5 原型 10 项宠技。
   - 缺少挂机剩余回合计数、挂机中热切人物/灵兽默认技能、队长/指挥战术标记、战斗内常驻聊天与战后复盘回放器。
3. **大世界 HUD 与视觉体系**：偏暗黑极客仪表盘（`tokens.css`），缺少梦幻/神武国风宣纸雕花青玉鎏金质感、四角锚定布局（左上坐标+`Tab` 秒开半透明场景寻路图、右上「人物+灵兽」双联头像与快捷补血蓝、右下双排可折叠功能图标栏）、NPC 立绘卷轴对话以及桌面级多窗体并排/右键快捷交互。

---

## 二、梦幻西游 & 神武技能释放时间标尺（1.0x 经典基准）

采用 **「语义动作包编译管线（`compile_turn_choreography`）+ 统一时钟演播导演（`BattleActionDirector`）」**，10v10 单回合由当前 3~6 秒糊成一团重塑为 **16~26 秒张弛有度、招招可辨**（PVE 支持 `1.0x 经典 / 1.35x 畅快 / 1.75x 极速`，PVP 权威锁定 `1.0x`）：

| 动作类型 | 1.0x 目标时长 | 内部相位拆解（毫秒级对齐） | MVP 原时长 |
| :--- | :---: | :--- | :---: |
| 回合开场横幅 | **0.65s** | 入场 `180ms` → 停留 `300ms` → 淡出 `170ms` | `0.14s` |
| 近战普通攻击 | **1.45~1.65s** | 起步 `180ms` → 冲锋 `300ms` → 斩击顿帧 `420ms` → 归位 `300ms` → 空拍 `300ms` | `0.36s` |
| 单体物理技能 | **1.80~2.15s** | 喊招蓄力 `450ms` → 冲锋 `300ms` → 爆发受击 `520ms` → 归位 `300ms` → 空拍 `320ms` | `0.78s` |
| 多段连击物理技 (3连) | **2.85~3.40s** | 喊招 `500ms` → 冲锋 `300ms` → 3 刀独立节拍 (`420+110+450+110+580ms`) → 归位 `340ms` → 空拍 `350ms` | 归位后脱节跳字 |
| 单体法术 / 封印 | **1.65~2.05s** | 喊招结印 `520ms` → 弹道/落印 `340ms` → 爆发+锁链/水封判定 `520ms` → 空拍 `350ms` | `0.66~0.78s` |
| 群体法术 / 群秒 (3~5目标) | **2.15~2.65s** *(法连 +1.15s)* | 喊招大阵 `580ms` → 起势 `320ms` → 90~130ms 涟漪错峰同步受击 `920ms` → 余韵空拍 `420ms` | 0.42s 播完才串行扣血 |
| 群体治疗 / 净化 / 增益 | **1.80~2.25s** | 喊招 `500ms` → 法阵扩散 `300ms` → 涟漪绿字/净化 `700ms` → 空拍 `350ms` | 脱节串行 |
| 战术法器 / 特技 | **2.20~2.85s** | 金篆 Cut-in + 3D 法器升空亮相 `720ms` → 爆发结算 `920ms` → PVP 充能反馈 `350ms` → 空拍 `420ms` | `0.48s` |
| 召唤灵兽 / 喂药 / 受阻 | **1.50~1.80s / 1.25~1.55s / 0.85~1.00s** | 独立手势 + 召唤阵/药光/锁链微震 + 头顶气泡 + 呼吸空拍 | `0.42 / 0.36 / 0.24s` |
| 保护挡刀 / 反击 / 神佑 / 击飞 | **+0.55~1.05s** *(因果子节拍)* | 保护同步前插架盾；致命归零顿挫 `200ms` → 神佑金莲 `750ms` 或 倒地击飞 `550ms` | 瞬间变灰/混杂 |
| 回合末持续状态结算 | **0.85~1.15s** | 灼烧/回春同步分组跳字 `600ms` → 状态刷新与转场空拍 `350ms` | `0.14s` |

---

## 三、项目标签（6）

| Tag 名称 | Tag ID |
| :--- | :--- |
| `P0-动作编排与施法节奏` | `tag-01M9JNZ3GFSDMXR9YG8SGNF4KG` |
| `P1-梦幻神武战斗HUD` | `tag-01M9JNZ3GWQB53T0VC9EKWQ7X3` |
| `P2-人宠指令与战术指挥` | `tag-01M9JNZ3H7KCFBKA3H7TDM9DTQ` |
| `P3-大世界国风界面重塑` | `tag-01M9JNZ3HMHMGTMSM7PC24C56W` |
| `P4-系统窗体与高频交互` | `tag-01M9JNZ3HZK24G3GTEC4WTGR67` |
| `P5-视觉抛光与双端验收` | `tag-01M9JNZ3JA1500T1M3RSJ5GNVE` |

---

## 四、6 大专项与 24 项 To-Do 清单

### 01 · 回合对战动作包编排引擎与梦幻/神武级施法节奏重塑 (`pi-01M9JNZ3JSSHP3B0WTPGH6R984`)
- `[done]` **设计并实现语义动作包编译器（compile_turn_choreography）：扁平 BattleEvent 重构为 ActionSequence** (`pt-01M9JNZ3K4AKM8JJP6W5Y6JX81`) — 已在 `crates/game-client/src/battle_scene/choreo_compiler/{mod,types,beats,special}.rs` 与 `tests/choreo_compiler.rs` 交付纯函数编译器与 8 类场景零丢失测试（`game-client` 48/48 + `wasm32` 全绿）
- `[done]` **打造统一时钟 BattleActionDirector 与梦幻/神武毫秒级施法时间标尺** (`pt-01M9JNZ3KH5XPP7XECMFVXP6AV`) — 已在 `crates/game-client/src/battle_scene/director/{mod,timing,schedule}.rs` 与 `tests/action_director.rs` 交付纯函数 6 相位演播时钟与 1.0x 标尺（10v10 单回合 16~26s、零重叠、零丢事件、`game-client` 51/51 + `wasm32` 全绿）
- `[done]` **帧级对齐 3D 位移动画、4 阶段 VFX、镜头微距/顿帧与保护/反击/神佑因果演出** (`pt-01M9JNZ3KYXPDAQ688F11Y8DPZ`) — 已移除旧版扁平队列，通过 `director_bridge.rs` 与 `AnimMotionCurve` 将 3D 冲锋/保护前插/连击逐刀顿帧(55~75ms)/法连二段/反击/归位与血条飘字帧级绑定（`game-client` 53/53 + `wasm32` 全绿）
- `[done]` **实现头顶喊招气泡、技能演播节拍条与 PVE/PVP 节奏倍速控制** (`pt-01M9JNZ3MB2E513C02ASNDY3XV`) — 已在 `director_callout.rs`、`overlay_battle.rs`、`battle_api.rs` 与纯函数前端 `web-client/ui/battle/callout.js` 落地头顶喊招气泡、行动 `N/M` 速度轴高亮与 PVE 三档/PVP 1.0x 权威锁（`game-client` 54/54 + `wasm32` 全绿，**专项 01 4/4 完成！**）

### 02 · 梦幻/神武级战斗战场视觉布局、极简血条与单位深度检视 (`pi-01M9JNZ3MSP0CJKBGH107R1VY2`)
- `[done]` **重构 10v10 战场极简单位头顶血条、脚下 45° 阵法光纹与防遮挡状态图标行** (`pt-01M9JNZ3N5G2NX5YCAGSZGJ84H`) — 已在 `draws.rs` 落地 45° 双阵法八卦地阵与聚焦脚环，新增纯函数 `web-client/ui/battle/unit_plates.js`（292 行，零 `class`）与 2D 防重叠解算器（20 单位 `0%` 重叠，`game-client` 54/54 + `wasm32` 全绿）
- `[done]` **实现“悬停/右键/长按”战场单位深度详情浮窗（Buff回合/药抗/怒气/灵兽特性全览）** (`pt-01M9JNZ3NMZHPDX68A6GV2ZYDC`) — 已在纯函数模块 `web-client/ui/battle/unit_inspector.js`（298 行，零 `class`）落地右键+260ms长按触发、迷雾公平分层展示、全状态回合/阶梯药抗/单场配额与快捷指挥标记，并接通 `Esc` 与空白点击关闭
- `[done]` **打造经典回合制顶部战场态势栏：中央令牌倒计时、阵法与双方资源总览** (`pt-01M9JNZ3P1H9185KSQBEXBVD85`) — 已新增纯函数 `web-client/ui/battle/top_hud.js`（261 行，零 `class`）与 `web-client/styles/battle_hud.css`（230 行），重构 `#battle-top-bar` 为中央 60px SVG 令牌圆环倒计时（`<= 5s` 朱红心跳+玉磬倒数音效、演出态金光「结算中」与 `行动 N/M`）、左右对称阵法/存活人宠翼、默认折叠速度序条与点击展开双方战场态势总览抽屉（剩余召唤槽/用药/已出法器记录）
- `[done]` **升级分级战斗飘字、延迟红白残影血条、水墨喊招 Cut-in 与战报回溯浮窗** (`pt-01M9JNZ3PDTQJ5H0YEX4QW4XG9`) — 已升级纯函数 `combat_floats.js`（192 行，分级艺术数字/暴击 1.55x 鎏金渐变/法连双闪/盾吸收/破盾/神佑/水封/挡刀/反击/药抗 + 24 轮 2D 防重叠零重叠）与 `overlay.js` DOM 池复用、升级 `unit_plates.js` 立即截断+280ms 滞留三次缓出白金残影血条、升级 `skill_cutin.js` 跟随导演 Windup 时长（重招 760ms/法器 840ms 按倍速缩放）、新增纯函数 `log_drawer.js`（275 行，按回合分组着色+伤害/治疗/控制/法器筛选，取代 `#battle-log-strip`）（**专项 02 4/4 完成！**）

### 03 · 经典回合制指令交互流：先选技后点目标、右侧操作栏、人宠切换与智能挂机 (`pi-01M9JNZ3PRNHXGSJ7BFW5GKNHD`)
- `[done]` **重构战斗操作区为梦幻/神武经典右侧竖排/右下极简主菜单与半透明弹出浮窗** (`pt-01M9JNZ3Q1HHXK89B9R2879ZFZ`) — 已新增纯函数 `command_menu.js`（319 行）、`sub_panels.js`（278 行）与 `battle_command.css`（347 行），重构 `#battle-hud` 为右侧 76px 竖排主指令栏（人物态法术/法器/道具/召唤/普攻/防御/保护/指挥/逃跑，灵兽态自动切换宠技/攻击/道具/防御/保护/撤回）+ 左侧半透明按需子浮窗（2 列法术+📌钉选快捷技能、2×5 法器盘、4 分类药品+药抗、5 槽灵兽、指挥标记）+ 右下角人宠血/蓝/怒双卡，2.5D 战场可视面积提升至 `87.53%`(720p)/`94.46%`(1080p)
- `[done]` **实现“先选招式 → 施法准星光标 → 战场点选目标”核心闭环与全套经典快捷键** (`pt-01M9JNZ3QEZ6VRSNSP9F1KAKGE`) — 已新增纯函数指令状态机 `web-client/ui/battle/command_fsm.js`（382 行，零 `class`），实现经典两步施法闭环（自身/全屏/防御/召唤零多余点击，单体/群攻/封印/治疗/保护进入 `Targeting` 态并切换红剑/青符/翠莲/金盾 SVG 国风准星光标、联动 3D 预瞄环与药抗/影响目标数预览、严格校验零非法目标提交）、右键三级回退（取消瞄准→关闭浮窗→灵兽态撤回人物→单位检视）、升级 `hotkeys.js` 支持全套经典 `Alt+Q/A/D/T/W/E/G/S` 与全键盘 `Enter` 确认，并在设置中心与战斗底栏支持「经典瞄准/速操作」切换
- `[done]` **打通人宠无缝双段指令流与召唤兽 10 项主动技能面板（补齐 MVP 缺失）** (`pt-01M9JNZ3QZGWM3J148R24ZAVYQ`) — 已修复 `commands.rs`、`dispatch_cast.rs`、`pre_aim.rs`、`overlay_battle.rs` 与 `game-data::pet_skills_for`，完整接通 5 大原型全部 10 项召唤兽主动技能（含 3D 预瞄环、灵兽特性徽标、战斗执行与导演动作包演播），同步更新 `battle_wizard_playback.rs` 双单测全绿 + `wasm32` 通过；前端升级人宠头顶「✓已定招式」玉符、灵兽阶段自动聚焦与 `宠技` 浮窗、PVE「👤仅控人宠(友军AI协作) / 👥全队手控」一键切换
- `[done]` **升级经典挂机自动战斗体系：30 回合自动计数与挂机中热切默认技能** (`pt-01M9JNZ3RCV0SFFH0K38ZZM19P`) — 已新增纯函数 `web-client/ui/battle/auto_combat.js`（369 行，零 `class`）与 `battle_auto.css`（196 行），实现 30 回合可配置旋转计数徽标（设置支持 15/30/60/99 回合，归零轻音切回手动）、演出与倒计时中均可点击「人·默认技 / 宠·默认技」双槽热切下一回合技能（无需取消自动）、零焦虑一键取消自动（倒计时秒解锁 / 演出中标亮「下回手动」）、缺蓝/被封/调息智能回退提示（**专项 03 4/4 完成！总进度过半 12/24！**）

### 04 · 5v5/10v10 团队战术指挥标记、战斗内社交沟通与观战/复盘播放器 (`pi-01M9JNZ3RRDVWZVKNK2EH0QPR8`)
- `[done]` **实现队长/指挥战术标记系统（集火/封印/守尸/清宠/保护/控怒）与同步协议** (`pt-01M9JNZ3S18TEKZ05T2TD0D084`) — 已在 `shared-proto` 扩展 `BattleCommandMarkEntry`、`SetBattleCommandMark`、`SetBattleDeputyCommander` 与 `BattleCommandMarkUpdated`，在 `game-server/src/pvp/command_marks.rs`（228 行）落地按阵营严格隔离的同阵营广播、队长副指挥授权与倒地自动清理（守尸保留）；新增纯函数 `web-client/ui/battle/command_marks.js`（128 行，零 `class`）全量支持敌方 6 标+己方 3 标+4 字自定义短标+清目标/清全场；3 客户端联机测试 `battle_command_marks.rs` 验证 A 队全体同步且 B 队 0 泄露（`shared-proto`+`game-server`+`wasm32` 全绿）
- `[done]` **实现战斗内常驻轻量聊天框、快捷战术短语与角色头顶对话/表情冒泡** (`pt-01M9JNZ3SFYKXVTQDHNE9TNCB3`) — 已新增纯函数 `web-client/ui/battle/battle_chat.js`（362 行，零 `class`）与 `battle_chat.css`（232 行），在战斗左下角常驻可折叠/半透明穿透微缩聊天框，与大世界 `chat.js` 共享消息历史及未读计数（支持队伍/帮派/综合频道切换、输入聚焦零抢占战斗单键热键），内置 8 条高频回合战术短语 + 8 枚国风情绪表情，发言与帮派广播同步在 2.5D 角色头顶弹出 3.5 秒宣纸对话框气泡
- `[done]` **打造全维回合战报抽屉与 XianArena Oracle 战后复盘回放播放器** (`pt-01M9JNZ3SW17NJT868D3ASKN1B`) — 已新增 `battle_scene/{replay,replay_stats}.rs`（317/144 行）自动记录每回合起始/结束快照、全维战损统计（伤害/治疗/封印命中率/法器/药抗）与 Oracle 胜率折线/关键转折洞察（`ΔV <= -8%` / `>= +10%`），复用 `BattleActionDirector` 落地播放/暂停/单步进退/跳回合/`0.75x~2.0x` 倍速控制并导出至 `battle_api.rs` 与 `overlay_battle.rs`；新增纯函数 `web-client/ui/battle/replay_player.js`（194 行，零 `class`）与 `battle_replay.css`（155 行），升级 `log_drawer.js` 双方战损表与结算页「🎬 战局回放」入口（`wasm32` 与 JS/CSS 全绿）
- `[done]` **优化开战入场转场、断线重连追帧与战后战绩/MVP 结算动效** (`pt-01M9JNZ3T8F6WQP4396RSES6FM`) — 已新增纯函数 `web-client/ui/battle/transition.js`（107 行，420ms 遇敌墨韵/剑光掠屏转场 + 280ms 断线重连水纹提示 + 离开战斗全量定时器与浮层清理），服务端 `command_marks.rs` 与 `handlers_auth.rs` 在 `BattleReconnect` 同步下发同阵营战术标记与副指挥状态，升级 `settlement.js`（304 行）鎏金/墨银印章砸落动效、MVP 荣誉勋章（输出之王/控场大师/妙手回春/关键法器）、总伤害与药宠战损统计、悬停 Tooltip 品质掉落框与回放/再来一战联动（`battle_replay_player` + `battle_command_marks` + `wasm32` 全绿，**专项 04 4/4 完成！**）

### 05 · 大世界经典四角 HUD 重构与国风宣纸雕花视觉设计系统 (`pi-01M9JNZ3TN05STNNBYQTRZC80F`)
- `[done]` **建立梦幻/神武风国风视觉设计 Token 与雕花/云纹/青玉鎏金组件库** (`pt-01M9JNZ3TYVCC4J8E1CZT70805`) — 已重构 `web-client/styles/tokens.css`（154 行）与 `components.css`（344 行）并拆分 `overlays.css`（271 行）链接至 `index.html`，落地古木深墨（`#171310/#1f1914`）+ 暖象牙宣纸内衬 + 四角 SVG 雕花金饰 + 鎏金双线描边 + 朱砂印章与青玉墨璃 HUD 双层次色盘（WCAG AA 对比度 10.8~16.3:1），覆盖全套国风表单控件、玉珠包边血/蓝/怒/经条、云纹分隔线、C/B/A/S+潜能流光框与 5 套自定义国风 SVG 鼠标指针（玉指/对话/传送/红剑/施法准星），无缝联动 XianForge 9-Slice 素材，15 份样式表 99 项 CSS 变量 0 未定义、0 外部 CDN 依赖
- `[done]` **重塑大世界经典四角 HUD：左上坐标+Tab 场景图、右上人宠双联框、右下双排功能栏** (`pt-01M9JNZ3VD6F5R7TFMVB0EFBJT`) — 已新增纯函数 `web-client/ui/{scene_map.js,scene_map_canvas.js}`（265/246 行，零 `class`）与 `web-client/styles/{hud_corners.css,scene_map.css}`（270/134 行），重构 `index.html`、`hud_world.js`、`overlay.js` 与 `app/*`，落地左上紧凑场景坐标舱（地图名/区域子名/`(X,Y)`/安全与PVP徽标/`Tab` 场景图/`M` 全图）、经典 `Tab` 秒开半透明场景寻路图（离屏地形缓存 `< 2ms` 秒开 + 虚线 8 向 A* 路线 + 右侧可检索 NPC/传送阵/首领直达名单 + 100% 精准坐标映射）、右上八角主角头像+出战灵兽双联框（血/蓝/怒三细条 + 快捷补血/补蓝 + 银两/定灵玉胶囊 + 展开 7 维面板）与右下 2×6 可折叠雕花方格功能栏（带快捷键角标与实时红点）；大世界遮挡面积降至 `12.98%`（折叠 `10.32%` @720p，`5.77%` @1080p，达标 `<= 14%`）
- `[done]` **升级大世界交互：经典 NPC 立绘卷轴对话浮窗、地面足印引导与可折叠任务/活动追踪栏** (`pt-01M9JNZ3VVV056RXEFCS392B5Q`) — 已新增纯函数 `web-client/ui/{npc_dialog.js,quest_tracker.js,chat_links.js}`（220/262/184 行，零 `class`）与 `web-client/styles/world_interact.css`（349 行），并在 `overlay_world.rs` 扩展 `walk_dest` 3D 地面投影：全部 22 处城镇/地图 NPC 接入经典 256px 半身立绘卷轴对话浮窗（支持 `1~4` 快选、`Esc`/右键关闭）；地面点击呈现旋转青玉足印与目标坐标标签，左上坐标舱实时提示「正在前往：目标 (X,Y)」并于到达后自动消散；右上头像下方新增可折叠「仙途追踪栏」（今日日常 7 / 帮战领地 / 运镖护航三页签，支持同图 A* 寻路与跨图直达）；聊天栏新增 10 枚国风表情与 `[装备名]`/`[灵兽名]`/`[法器名]` 可点击珍品鉴赏卡片链接
- `[done]` **实现双套快捷键方案（经典梦幻/神武 Alt 方案 + 现代单键方案）与自定义键位中心** (`pt-01M9JNZ3WBBM85TKXX928C63GH`) — 已新增纯函数 `web-client/ui/{hotkey_presets.js,hotkey_settings_ui.js}`（252/154 行，零 `class`）并重构 `hotkeys.js`、`app/hotkeys_setup.js` 与 `panel_settings.js`，完整支持 `Alt+/Ctrl+/Shift+` 组合键与跨平台物理键码解析、内置「经典梦幻/神武 Alt 方案（默认推荐）」与「现代单键方案」26 项零冲突热键一键切换、设置中心可视化单键重绑/同场景冲突智能互换/`localStorage` 持久化，以及大世界与战斗 25 处按钮角标及 Tooltip 即时同步刷新（**专项 05 4/4 全部完成！总进度 20/24！**）

### 06 · 高频养成/交易/社交窗体交互重塑、纯函数架构守卫与端到端体验验收 (`pi-01M9JNZ3WQ2A4KVR2P75DK8P56`)
- `[done]` **实现桌面级可拖拽多窗体管理与包裹/装备/仓库右键快捷交互及装备对比浮窗** (`pt-01M9JNZ3WZ9RZZ14080J3VF1KP`) — 已新增纯函数 `web-client/ui/window_manager.js`（277 行 `<= 320`）、`equip_compare.js`（270 行）、`quick_right_click.js`（132 行，全零 `class`）与 `web-client/styles/desktop_windows.css`（156 行），实现标题栏 60fps 视口限位拖拽、点击置顶 z-index 栈、最多 3 窗体并排停靠（包裹/装备 + A+ 交易行 + 7 维面板可同时打开）与 `Esc` 逐层关闭；落地背包右键极速交互（穿戴/换装、交易行开启时 A/S 级一键填入上架槽、宝石快捷聚焦、战外服药调息，零原生浏览器菜单误触）；落地梦幻/神武双卡并排装备对比浮窗（绿升/红降 7 维与战力差值、点化共鸣变化、`>6` 级潜能燃焰销毁/定灵玉续契状态与视口边缘自动翻转防裁切）
- `[done]` **重塑灵兽养成、技能专精、10 槽法器与 A+ 自由交易行/摆摊高频交互** (`pt-01M9JNZ3XEBVEBQFRHGQH0MQK4`) — 已新增纯函数 `web-client/ui/pet/pet_stage_preview.js`（162 行）、`web-client/ui/market_filters.js`（122 行，零 `class`）与 `web-client/styles/highfreq_panels.css`（231 行），全面升级 4 大高频系统面板：灵兽阁支持 5 槽拖放调序、可旋转展台预览、`<= 82%` 人物红线与配速参考条、主动宠技徽标、一键设首发与赐名改名；10 槽法器盘新增十星法盘总览条、`⚠ 低充能 (<=2)` 一键筛选与 `⚡ 一键批量同名充能`；A+ 自由交易行升级左侧树状分类（含装备 6 部位子筛选与 `★ 收藏关注`）+ 银两价格区间 + 一键收藏持久化；6 点专精新增 SVG 互斥分支连线图、`⚔ 演武试招` 直达、双套本地专精方案库与安全洗点确认；高频核心操作步数综合缩减 **75.0%**（达标 `>= 35%`），1280×720 零横向滚动条
- `[done]` **纯函数式架构守卫、模块行数治理与 WASM 双端零警告/首包体积门禁** (`pt-01M9JNZ3XVBVY61CKFQ65JEM3Q`) — 已落地自动化守卫脚本 `scripts/check_xianui_guard.py`（退出码 `0`：49/49 新增模块 `<= 400` 行、72/72 全仓 JS UI `<= 800` 行且零 `class`、21/21 CSS 零未定义变量与零外部 CDN、0 敏感凭证与破坏性 SQL、战斗 DOM 池 `MAX_RECYCLED_FLOATS=48` 零泄漏守卫），拆分超限旧文件 `panel_growth.js`（924→692 行 + `growth_enlighten.js` 235 行）；清理 `game-client`/`xianmeng-cli` 冗余 `game-ai` 依赖达成全 12 crate 工作区 + `wasm32` **0 warnings**；运行 `web-client/build_wasm.sh` 验证蓝图包 **40.7 KiB**（`< 100 KiB`）、总传输 **1.86 MiB**（`< 3.00 MiB`）全绿通过，全部 XianUI Rust 套件（`game-client` 19/19 + `shared-proto` 2/2 + `battle_command_marks` 1/1）100% 通过
- `[done]` **搭建梦幻/神武施法节奏量化与全流程 UI 交互 E2E 自动化验收门禁** (`pt-01M9JNZ3Y9GZHMAMX9MBH60BKD`) — 已新增 Rust 毫秒量化门禁 `crates/game-client/tests/xianui_pacing_quant.rs`（10 类动作 1.0x 精准命中梦幻/神武标尺、10v10 完整回合实测 **20.25s**、相邻重叠 **0ms**、PVP 锁 `1.0x`），升级 `scripts/ui_e2e_verify.py` 对接真实 `game-server` + Headless Firefox 完成 1280×720 / 1920×1080 全流程实景验收（10 张证据截图落盘 `docs/xianui_e2e_shots/`，大世界遮挡 **12.06%** @720p / **5.83%** @1080p，`Tab` 场景图 **7ms** 秒开，战斗血条 **0 重叠**、2.5D 可视率 **83.08%**，**0 JS 错误**），产出最终验收报告 `docs/xianui_acceptance_report.md`（**专项 06 4/4 完工！全项目 24/24 圆满收官！**）
