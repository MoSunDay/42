# XianArena 人宠技能理解力与跨数值补丁泛化评测报告

- **评测模型**: `/home/m/42/data/models/pretrained_v1/model_fp32.xamodel`
- **核心人宠机制探针通过率**: **`100.00%`** (`16/16`，门禁 ≥ 85%)
- **基线（未扰动）10v10 镜像胜率 vs Legacy**: **`81.25%`**
- **4 套未见 ±15% 热补丁零样本平均胜率**: **`64.07%`**（最低单补丁 **`56.25%`**；语义 Token 相对盲目 ID 基线均值增益 **`-3.13%`**）
- **可解释性反事实归因响应率**: **`6/6`**

## 一、16 项人宠技能机制理解探针

| 编号 | 机制家族 | 探针场景 | 结果 | 耗时(us) | 关键执行摘要 |
| :--- | :--- | :--- | :---: | :---: | :--- |
| SP-SB-01 | 破盾技能理解 | 高护盾目标优先风雷破盾/集火 #01 | PASS | 10629 | slot0 -> lingxu_suomai_seal(1) |
| SP-SB-02 | 破盾技能理解 | 高护盾目标优先风雷破盾/集火 #02 | PASS | 8054 | slot0 -> lingxu_suomai_seal(1) |
| SP-FC-01 | 九尾残血守尸 | 敌方拉起残血精准守尸补刀 #01 | PASS | 8082 | slot5 camps enemy slot2 |
| SP-FC-02 | 九尾残血守尸 | 敌方拉起残血精准守尸补刀 #02 | PASS | 8064 | slot5 camps enemy slot2 |
| SP-PZ-PC-01 | 配速预解封爆发 | 配速解封保核心出手 #01 | PASS | 8218 | neural_pv(macro:SpeedPetPreCleanseAndCast:precleanse_s5_to_s1) |
| SP-PZ-PC-02 | 配速预解封爆发 | 配速解封保核心出手 #02 | PASS | 12828 | neural_pv(macro:SpeedPetPreCleanseAndCast:precleanse_s5_to_s2) |
| SP-PZ-TR-01 | 龟速防尸拉人 | 龟速末速拉人防守尸 #01 | PASS | 10474 | neural_pv(softmax_joint_14) |
| SP-PZ-TR-02 | 龟速防尸拉人 | 龟速末速拉人防守尸 #02 | PASS | 5044 | neural_pv(softmax_joint_13) |
| SP-PZ-MR-01 | 同回合药抗规避 | 同回合控药防药抗衰减 #01 | PASS | 5328 | neural_pv(softmax_joint_15) |
| SP-PZ-MR-02 | 同回合药抗规避 | 同回合控药防药抗衰减 #02 | PASS | 5253 | neural_pv(focus_role:Tianjian) |
| SP-PZ-RS-01 | 锁魂铃控怒断大 | 锁魂铃极速控怒断大法器 #01 | PASS | 5095 | neural_pv(focus_role:Jishi) |
| SP-PZ-RS-02 | 锁魂铃控怒断大 | 锁魂铃极速控怒断大法器 #02 | PASS | 5407 | neural_pv(focus_role:Jishi) |
| SP-PZ-GP-01 | 御兵/肉盾保核 | 肉盾保护与御兵盾保残血核心 #01 | PASS | 5514 | neural_pv(softmax_joint_11) |
| SP-PZ-GP-02 | 御兵/肉盾保核 | 肉盾保护与御兵盾保残血核心 #02 | PASS | 5495 | neural_pv(softmax_joint_14) |
| SP-PZ-EC-01 | 残局补宠/绝境大特技 | 绝境三倒归墟造化葫翻盘 #01 | PASS | 4788 | neural_pv(focus_role:Lingxu) |
| SP-PZ-EC-02 | 残局补宠/绝境大特技 | 绝境三倒归墟造化葫翻盘 #02 | PASS | 4838 | neural_pv(focus_role:Lingxu) |

## 二、跨数值补丁（±15% 未见 BalancePatch）零样本泛化对比

| 补丁 ID | 补丁说明 | 对局数 | 语义 Token 胜率 | 盲目 ID 消融胜率 | 语义优势 Δ | 平均回合耗时(us) |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| `unseen_burst_plus15` | 武器/项链+15% & 双核心输出技倍率+15% | 32 | **56.25%** | 59.38% | -3.13% | 8567 |
| `unseen_tank_minus15` | 武器-15% / 护甲+15% & 太清瓶怒气降耗至130 | 32 | **59.38%** | 75.00% | -15.63% | 6878 |
| `unseen_pet_overdrive_15` | 召唤兽攻速+15% & 九尾/苍渊主动技倍率+15% | 32 | **65.63%** | 68.75% | -3.13% | 7138 |
| `unseen_speed_rage_shift` | 战靴速度+15% & 锁魂铃怒气降至30 / 封神玄篆提速 | 32 | **75.00%** | 65.63% | +9.38% | 7784 |

## 三、可解释性诊断：Entity↔Skill Cross-Attention 与反事实归因

### 3.1 关键人/宠单位 Top-3 注意力权重

| 实体槽位 | 单位 | 权重和 | Top-3 关注技能/特性/法器/药品 |
| :---: | :--- | :---: | :--- |
| 0 | TeamA_0_灵虚宫 (slot 0) | 1.0000 | `core:summon_slot_0` (0.030), `core:summon_slot_1` (0.030), `core:summon_slot_2` (0.030) |
| 1 | TeamA_1_天剑阁 (slot 1) | 1.0000 | `core:summon_slot_0` (0.030), `core:summon_slot_1` (0.030), `core:summon_slot_2` (0.030) |
| 2 | TeamA_2_玄雷殿 (slot 2) | 1.0000 | `core:summon_slot_0` (0.019), `core:summon_slot_1` (0.019), `core:summon_slot_2` (0.019) |
| 3 | TeamA_3_济世谷 (slot 3) | 1.0000 | `core:summon_slot_0` (0.035), `core:summon_slot_1` (0.035), `core:summon_slot_2` (0.035) |
| 4 | TeamA_4_玄雷殿 (slot 4) | 1.0000 | `core:summon_slot_0` (0.030), `core:summon_slot_1` (0.030), `core:summon_slot_2` (0.030) |
| 5 | 云灵团 (slot 5) | 1.0000 | `core:summon_slot_0` (0.034), `core:summon_slot_1` (0.034), `core:summon_slot_2` (0.034) |
| 6 | 苍渊幼螭 (slot 6) | 1.0000 | `core:summon_slot_0` (0.029), `core:summon_slot_1` (0.029), `core:summon_slot_2` (0.029) |

### 3.2 反事实扰动归因探针

| 探针 | 扰动方式 | 追踪 Token | ΔLogit | ΔV_partial | 有效响应 |
| :--- | :--- | :--- | :---: | :---: | :---: |
| 敌方护盾遮蔽归因 | enemy_slot1.shield -> 0.0 | `skill:xuanlei_shield_breaker` | -0.0090 | -0.0072 | YES |
| 己方封印状态遮蔽归因 | ally_slot1.seal_both -> 0.0 | `pet_skill:pet_yunling_swift_cleanse` | -0.0091 | +0.0277 | YES |
| 语义库技能倍率热更新归因 | tianjian_triple_slash.power_pct +70% | `skill:tianjian_triple_slash` | +0.5608 | -0.0000 | YES |
| 语义库法器怒气热更新归因 | art_taiqing_vase.rage_cost -30 | `artifact:art_taiqing_vase` | +0.4038 | +0.0001 | YES |
| 同回合药抗档位遮蔽归因 | ally_slot2.turn_medicines_taken -> 0 | `medicine:med_heal_a` | -0.0027 | +0.0528 | YES |
| 敌方残血斩杀线归因 | enemy_slot0.hp_pct -> 10% | `skill:tianjian_triple_slash` | -0.2308 | -0.1289 | YES |
