//! Self-contained, zero-CDN interactive HTML + inline SVG balance visualization dashboard.
//!
//! Embeds 100% of data, styles, SVG charts, and vanilla JS interactions directly in one standalone
//! `.html` file so designers can open it offline in any browser with zero network dependencies:
//! 1. Ten-Stat Marginal Elasticity Interactive Bar Chart (switchable across gear tiers)
//! 2. Top-K Meta Matchup Payoff Heatmap `M[i, j]`
//! 3. Nash Equilibrium vs AlphaRank Share Donut & Bar Comparison
//! 4. Speed Breakpoint S-Curve & Potential Cross-Tier Suppression Curve
//! 5. 24-Artifact & 5-Pet Contribution Scatter Plot (+ optional Patch A/B 95% CI Forest Plot)

use std::fmt::Write;

use crate::balance::advisor::{BalanceDiagnosticBundle, TuningPriority};
use crate::balance::meta_solver::ComponentAuditEntry;
use crate::balance::sensitivity::{PotentialTierPoint, SpeedBreakpointPoint, TierElasticitySummary};

/// Render a standalone offline interactive HTML dashboard for `bundle`.
pub fn render_balance_dashboard_html(bundle: &BalanceDiagnosticBundle) -> String {
    let mut html = String::with_capacity(48 * 1024);

    let health_color = if bundle.health_score >= 80.0 {
        "#34d399"
    } else if bundle.health_score >= 60.0 {
        "#fbbf24"
    } else {
        "#f87171"
    };

    let dead_arts = bundle
        .meta
        .artifact_audit
        .iter()
        .filter(|a| a.casts_per_battle.unwrap_or(0.0) == 0.0)
        .count();
    let p0_p1 = bundle
        .recommendations
        .iter()
        .filter(|r| matches!(r.priority, TuningPriority::P0Critical | TuningPriority::P1High))
        .count();

    let _ = write!(
        html,
        r##"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>XianArena 数值平衡与博弈诊断看板 · {run_id}</title>
<style>
:root {{
  --bg: #0b1120; --panel: #111827; --card: #162033; --border: #25324a;
  --text: #e5e7eb; --muted: #94a3b8; --accent: #38bdf8;
  --good: #34d399; --warn: #fbbf24; --bad: #f87171; --violet: #a78bfa;
}}
* {{ box-sizing: border-box; }}
body {{
  margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif;
  background: var(--bg); color: var(--text); line-height: 1.55;
}}
header {{
  padding: 20px 28px; border-bottom: 1px solid var(--border);
  background: linear-gradient(135deg, #0f172a 0%, #172554 100%);
  display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 16px;
}}
header h1 {{ margin: 0; font-size: 20px; letter-spacing: 0.3px; }}
header .meta {{ color: var(--muted); font-size: 13px; margin-top: 4px; }}
.kpi-strip {{
  display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
  gap: 12px; padding: 18px 28px 6px;
}}
.kpi {{
  background: var(--card); border: 1px solid var(--border); border-radius: 10px; padding: 14px 16px;
}}
.kpi .label {{ font-size: 12px; color: var(--muted); text-transform: uppercase; }}
.kpi .val {{ font-size: 26px; font-weight: 700; margin-top: 4px; }}
.kpi .sub {{ font-size: 12px; color: var(--muted); margin-top: 2px; }}
main {{ padding: 16px 28px 48px; max-width: 1440px; margin: 0 auto; }}
.tabs {{ display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 18px; }}
.tab-btn {{
  background: var(--panel); color: var(--muted); border: 1px solid var(--border);
  padding: 8px 16px; border-radius: 8px; cursor: pointer; font-size: 13px; font-weight: 600;
}}
.tab-btn.active {{ background: #1e3a8a; color: #fff; border-color: var(--accent); }}
.tab-pane {{ display: none; }}
.tab-pane.active {{ display: block; }}
.grid-2 {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(520px, 1fr)); gap: 18px; }}
.card {{
  background: var(--card); border: 1px solid var(--border); border-radius: 12px;
  padding: 18px 20px; margin-bottom: 18px;
}}
.card h2 {{ margin: 0 0 12px; font-size: 16px; color: #f8fafc; }}
.card h3 {{ margin: 14px 0 8px; font-size: 14px; color: var(--accent); }}
.rec-item {{
  border-left: 4px solid var(--accent); background: #0f172a; padding: 12px 14px;
  border-radius: 0 8px 8px 0; margin-bottom: 10px;
}}
.rec-item.p0 {{ border-left-color: var(--bad); }}
.rec-item.p1 {{ border-left-color: var(--warn); }}
.rec-item.p2 {{ border-left-color: var(--accent); }}
.rec-item.p3 {{ border-left-color: var(--good); }}
.badge {{
  display: inline-block; padding: 2px 8px; border-radius: 999px; font-size: 11px;
  font-weight: 700; margin-right: 8px;
}}
.badge.p0 {{ background: rgba(248,113,113,0.2); color: var(--bad); }}
.badge.p1 {{ background: rgba(251,191,36,0.2); color: var(--warn); }}
.badge.p2 {{ background: rgba(56,189,248,0.2); color: var(--accent); }}
.badge.p3 {{ background: rgba(52,211,153,0.2); color: var(--good); }}
.rec-ev {{ color: var(--muted); font-size: 13px; margin: 4px 0; }}
.rec-dir {{ color: #e2e8f0; font-size: 13px; }}
table {{ width: 100%; border-collapse: collapse; font-size: 13px; }}
th, td {{ padding: 8px 10px; border-bottom: 1px solid var(--border); text-align: left; }}
th {{ color: var(--muted); font-weight: 600; background: #0f172a; }}
tr:hover td {{ background: rgba(56,189,248,0.06); }}
pre {{
  background: #090e1a; border: 1px solid var(--border); border-radius: 8px;
  padding: 12px 14px; overflow-x: auto; font-size: 12px; color: #cbd5e1;
}}
svg {{ width: 100%; height: auto; display: block; }}
.tier-switch {{ display: flex; gap: 6px; margin-bottom: 10px; }}
.tier-btn {{
  background: #0f172a; color: var(--muted); border: 1px solid var(--border);
  padding: 4px 10px; border-radius: 6px; cursor: pointer; font-size: 12px;
}}
.tier-btn.active {{ background: #0369a1; color: #fff; border-color: var(--accent); }}
.tier-chart {{ display: none; }}
.tier-chart.active {{ display: block; }}
</style>
</head>
<body>
<header>
  <div>
    <h1>XianArena · 10v10 装备数值与博弈 Meta 平衡诊断看板</h1>
    <div class="meta">Run: <code>{run_id}</code> · 场景: <code>{scenario}</code> · 档位: <code>{tier}</code> · Git: <code>{commit}</code> · Seed: <code>{seed}</code></div>
  </div>
  <div style="text-align:right">
    <div style="font-size:12px;color:var(--muted)">综合数值健康分</div>
    <div style="font-size:30px;font-weight:800;color:{health_color}">{health_score:.1} / 100</div>
  </div>
</header>

<section class="kpi-strip">
  <div class="kpi"><div class="label">P0 / P1 高优告警</div><div class="val" style="color:{alert_color}">{p0_p1}</div><div class="sub">共 {total_recs} 条调优诊断建议</div></div>
  <div class="kpi"><div class="label">Meta 有效流派 N_eff</div><div class="val" style="color:var(--accent)">{n_eff:.2}</div><div class="sub">Nash 可剥削度 {expl:.4} · {rps} 组克制环</div></div>
  <div class="kpi"><div class="label">演化候选 / 循环赛场次</div><div class="val">{cands} / {rr}</div><div class="sub">Top-{topk} 镜像 CRN 对阵矩阵</div></div>
  <div class="kpi"><div class="label">零释放冷门法器</div><div class="val" style="color:{dead_color}">{dead_arts} / 24</div><div class="sub">需核查触发门槛与 AI 评分</div></div>
</section>

<main>
  <div class="tabs">
    <button class="tab-btn active" onclick="showTab('overview', this)">调优建议总览</button>
    <button class="tab-btn" onclick="showTab('elasticity', this)">十维属性与临界点</button>
    <button class="tab-btn" onclick="showTab('meta', this)">博弈 Meta 与热力图</button>
    <button class="tab-btn" onclick="showTab('components', this)">法器/宠/点化贡献</button>
    <button class="tab-btn" onclick="showTab('patch', this)">候选补丁与历史对比</button>
  </div>
"##,
        run_id = esc(&bundle.metadata.run_id),
        scenario = esc(&bundle.metadata.scenario_id),
        tier = esc(&bundle.metadata.primary_tier_label),
        commit = esc(&bundle.metadata.git_commit),
        seed = bundle.metadata.seed,
        health_color = health_color,
        health_score = bundle.health_score,
        alert_color = if p0_p1 > 0 { "var(--warn)" } else { "var(--good)" },
        p0_p1 = p0_p1,
        total_recs = bundle.recommendations.len(),
        n_eff = bundle.meta.effective_archetypes,
        expl = bundle.meta.nash_exploitability,
        rps = bundle.meta.rps_cycles_detected.len(),
        cands = bundle.meta.candidates_evaluated,
        rr = bundle.meta.round_robin_battles,
        topk = bundle.meta.builds.len(),
        dead_color = if dead_arts > 6 { "var(--warn)" } else { "var(--good)" },
        dead_arts = dead_arts,
    );

    // TAB 1: Overview & Recommendations
    html.push_str(r##"<div id="tab-overview" class="tab-pane active"><div class="card"><h2>TuningAdvisor 优先级数值调优清单</h2>"##);
    for rec in &bundle.recommendations {
        let _ = write!(
            html,
            r##"<div class="rec-item {cls}">
  <div><span class="badge {cls}">{prio}</span><strong>{title}</strong> <span style="color:var(--muted);font-size:12px">[{cat}]</span></div>
  <div class="rec-ev">量化证据：{ev}</div>
  <div class="rec-dir">调优方向：{dir}</div>
</div>"##,
            cls = rec.priority.badge_class(),
            prio = esc(rec.priority.label()),
            title = esc(&rec.title),
            cat = esc(&rec.category),
            ev = esc(&rec.evidence),
            dir = esc(&rec.suggested_direction),
        );
    }
    html.push_str("</div>");

    // Quick dual visual on overview: Nash Donut + Potential Curve
    html.push_str(r##"<div class="grid-2">"##);
    html.push_str(r##"<div class="card"><h2>演化 Meta Nash 均衡占比</h2>"##);
    html.push_str(&render_nash_donut_svg(bundle));
    html.push_str("</div>");
    html.push_str(r##"<div class="card"><h2>潜能跨档位压制曲线（vs Safe Lv6）</h2>"##);
    html.push_str(&render_potential_curve_svg(&bundle.sensitivity.potential_curve));
    html.push_str("</div></div></div>");

    // TAB 2: Ten-Stat Elasticity & Speed Breakpoints
    html.push_str(r##"<div id="tab-elasticity" class="tab-pane"><div class="card"><h2>十维属性边际胜率弹性（ΔWR / +1% 预算）</h2><div class="tier-switch">"##);
    for (idx, ts) in bundle.sensitivity.tier_elasticities.iter().enumerate() {
        let _ = write!(
            html,
            r##"<button class="tier-btn {act}" onclick="showTier({idx}, this)">{lbl}</button>"##,
            act = if idx == 0 { "active" } else { "" },
            idx = idx,
            lbl = esc(&ts.tier_label)
        );
    }
    html.push_str("</div>");
    for (idx, ts) in bundle.sensitivity.tier_elasticities.iter().enumerate() {
        let _ = write!(
            html,
            r##"<div id="tier-chart-{idx}" class="tier-chart {act}">"##,
            idx = idx,
            act = if idx == 0 { "active" } else { "" }
        );
        html.push_str(&render_elasticity_bar_svg(ts));
        html.push_str("</div>");
    }
    html.push_str("</div>");

    if let Some(sb) = &bundle.sensitivity.speed_breakpoints {
        html.push_str(r##"<div class="grid-2"><div class="card"><h2>全队速度临界点梯度（ΔSPD vs Δ胜率 & T1一速率）</h2>"##);
        html.push_str(&render_speed_curve_svg(&sb.team_curve, "全队 ΔSPD"));
        let _ = write!(
            html,
            r##"<p class="rec-ev">{}</p></div>"##,
            esc(&sb.liufeng_diagnosis)
        );
        html.push_str(r##"<div class="card"><h2>凌虚封系单体一速梯度曲线</h2>"##);
        html.push_str(&render_speed_curve_svg(&sb.sealer_curve, "凌虚 ΔSPD"));
        html.push_str("</div></div>");
    }
    html.push_str("</div>");

    // TAB 3: Meta Payoff Heatmap & Leaderboard
    html.push_str(r##"<div id="tab-meta" class="tab-pane"><div class="grid-2"><div class="card"><h2>Top-K 交叉对阵胜率热力图 M[i, j]</h2>"##);
    html.push_str(&render_heatmap_svg(bundle));
    html.push_str(r##"</div><div class="card"><h2>Elo / Nash / AlphaRank 排名总表</h2><table><thead><tr><th>#</th><th>配装方案</th><th>Elo</th><th>Nash%</th><th>AlphaRank%</th><th>均胜率</th></tr></thead><tbody>"##);
    for b in &bundle.meta.builds {
        let _ = write!(
            html,
            "<tr><td><strong>#{}</strong></td><td>{}</td><td><strong>{:.0}</strong></td><td>{:.1}%</td><td>{:.1}%</td><td>{:.1}%</td></tr>",
            b.rank,
            esc(&b.name),
            b.elo,
            b.nash_share_pct,
            b.alpharank_share_pct,
            b.avg_winrate_pct
        );
    }
    html.push_str("</tbody></table></div></div></div>");

    // TAB 4: Components Scatter Plot & Tables
    html.push_str(r##"<div id="tab-components" class="tab-pane"><div class="card"><h2>24 法器 + 5 召唤兽 场均释放率 vs 胜率贡献散点图</h2>"##);
    html.push_str(&render_component_scatter_svg(
        &bundle.meta.artifact_audit,
        &bundle.meta.pet_audit,
    ));
    html.push_str(r##"</div><div class="grid-2"><div class="card"><h2>四大点化 & 五大召唤兽审计</h2><table><thead><tr><th>类别</th><th>名称</th><th>选取率</th><th>Nash占比</th><th>场均释放</th><th>Δ胜率</th><th>状态</th></tr></thead><tbody>"##);
    for e in bundle
        .meta
        .enlightenment_audit
        .iter()
        .chain(bundle.meta.pet_audit.iter())
    {
        let casts = e
            .casts_per_battle
            .map(|c| format!("{:.2}", c))
            .unwrap_or_else(|| "—".into());
        let _ = write!(
            html,
            "<tr><td>{}</td><td>{}</td><td>{:.1}%</td><td>{:.1}%</td><td>{}</td><td>{:+.2}%</td><td>{}</td></tr>",
            esc(&e.category),
            esc(&e.name),
            e.pick_rate_pct,
            e.nash_weighted_share_pct,
            casts,
            e.winrate_lift_pct,
            esc(&e.status),
        );
    }
    html.push_str(r##"</tbody></table></div><div class="card"><h2>24 件战术法器活跃度排行</h2><table><thead><tr><th>名称</th><th>ID</th><th>场均释放</th><th>状态</th></tr></thead><tbody>"##);
    for a in &bundle.meta.artifact_audit {
        let _ = write!(
            html,
            "<tr><td>{}</td><td><code>{}</code></td><td>{:.2}</td><td>{}</td></tr>",
            esc(&a.name),
            esc(&a.id),
            a.casts_per_battle.unwrap_or(0.0),
            esc(&a.status)
        );
    }
    html.push_str("</tbody></table></div></div></div>");

    // TAB 5: Suggested Patch, A/B Forest Plot & History
    html.push_str(r##"<div id="tab-patch" class="tab-pane">"##);
    if let Some(ab) = &bundle.ab_comparison {
        html.push_str(r##"<div class="card"><h2>候选补丁 CRN 配对 A/B 95% 置信区间森林图</h2>"##);
        html.push_str(&render_ab_forest_svg(ab));
        html.push_str("</div>");
    }
    html.push_str(r##"<div class="grid-2"><div class="card"><h2>自动生成候选补丁草案 (suggested_patch.toml)</h2><pre>"##);
    html.push_str(&esc(&bundle.suggested_patch_toml));
    html.push_str("</pre></div>");

    html.push_str(r##"<div class="card"><h2>历史版本归档记录 (data/sim_runs/index.json)</h2>"##);
    if bundle.history.is_empty() {
        html.push_str(r##"<p class="rec-ev">当前为首次运行或未指定历史归档目录；使用 <code>--archive-root data/sim_runs</code> 即可自动累积版本曲线。</p>"##);
    } else {
        html.push_str("<table><thead><tr><th>Run ID</th><th>Commit</th><th>健康分</th><th>Top属性</th><th>Pot8胜率</th><th>N_eff</th><th>零释法器</th></tr></thead><tbody>");
        for h in bundle.history.iter().rev().take(12) {
            let pot8 = h
                .pot8_vs_safe6_wr
                .map(|v| format!("{:.1}%", v))
                .unwrap_or_else(|| "—".into());
            let _ = write!(
                html,
                "<tr><td><code>{}</code></td><td><code>{}</code></td><td><strong>{:.1}</strong></td><td>{} ({:+.2}%)</td><td>{}</td><td>{:.2}</td><td>{}</td></tr>",
                esc(&h.run_id),
                esc(&h.git_commit),
                h.health_score,
                esc(&h.top_stat_key),
                h.top_stat_elasticity,
                pot8,
                h.meta_n_eff,
                h.dead_artifact_count,
            );
        }
        html.push_str("</tbody></table>");
    }
    html.push_str("</div></div></div>");

    html.push_str(
        r##"</main>
<script>
function showTab(id, btn) {
  document.querySelectorAll('.tab-pane').forEach(p => p.classList.remove('active'));
  document.querySelectorAll('.tab-btn').forEach(b => b.classList.remove('active'));
  var pane = document.getElementById('tab-' + id);
  if (pane) pane.classList.add('active');
  if (btn) btn.classList.add('active');
}
function showTier(idx, btn) {
  document.querySelectorAll('.tier-chart').forEach(c => c.classList.remove('active'));
  document.querySelectorAll('.tier-btn').forEach(b => b.classList.remove('active'));
  var el = document.getElementById('tier-chart-' + idx);
  if (el) el.classList.add('active');
  if (btn) btn.classList.add('active');
}
</script>
</body>
</html>"##,
    );

    html
}

fn render_elasticity_bar_svg(ts: &TierElasticitySummary) -> String {
    let w = 780.0f64;
    let row_h = 30.0f64;
    let top_pad = 18.0f64;
    let h = top_pad + ts.stats.len() as f64 * row_h + 24.0;
    let label_x = 148.0f64;
    let chart_w = 430.0f64;

    let max_abs = ts
        .stats
        .iter()
        .map(|s| s.headline_delta_wr_per_1pct.abs())
        .fold(1.0f64, f64::max);
    let zero_x = label_x + chart_w * 0.35;
    let pos_scale = (chart_w * 0.65) / max_abs;
    let neg_scale = (chart_w * 0.35) / max_abs;

    let mut s = format!(
        r##"<svg viewBox="0 0 {w:.0} {h:.0}" xmlns="http://www.w3.org/2000/svg">"##
    );
    let _ = write!(
        s,
        r##"<line x1="{zero_x:.1}" y1="10" x2="{zero_x:.1}" y2="{:.1}" stroke="#475569" stroke-dasharray="3,3"/>"##,
        h - 14.0
    );

    for (i, st) in ts.stats.iter().enumerate() {
        let y = top_pad + i as f64 * row_h;
        let val = st.headline_delta_wr_per_1pct;
        let (bx, bw, fill) = if val >= 0.0 {
            (
                zero_x,
                (val * pos_scale).max(1.5),
                if val >= 1.5 {
                    "#38bdf8"
                } else if val >= 0.5 {
                    "#34d399"
                } else {
                    "#64748b"
                },
            )
        } else {
            let bw = (val.abs() * neg_scale).max(1.5);
            (zero_x - bw, bw, "#f87171")
        };

        let gem_txt = st
            .delta_wr_per_1_gem_level
            .map(|g| format!("宝石{:+.1}%", g))
            .unwrap_or_else(|| format!("词条{:+.1}%", st.delta_wr_per_1_affix));

        let _ = write!(
            s,
            r##"<text x="{:.1}" y="{:.1}" fill="#cbd5e1" font-size="12" text-anchor="end">{}</text>
<rect x="{bx:.1}" y="{:.1}" width="{bw:.1}" height="18" rx="3" fill="{fill}"/>
<text x="{:.1}" y="{:.1}" fill="#e2e8f0" font-size="11">{:+.2}% ({})</text>"##,
            label_x - 10.0,
            y + 13.0,
            esc(&st.stat_name),
            y,
            label_x + chart_w + 12.0,
            y + 13.0,
            val,
            esc(&gem_txt),
        );
    }
    s.push_str("</svg>");
    s
}

fn render_heatmap_svg(bundle: &BalanceDiagnosticBundle) -> String {
    let k = bundle.meta.payoff_matrix_pct.len().max(1);
    let cell = 48.0f64;
    let pad = 42.0f64;
    let size = pad + k as f64 * cell + 12.0;

    let mut s = format!(
        r##"<svg viewBox="0 0 {size:.0} {size:.0}" xmlns="http://www.w3.org/2000/svg">"##
    );
    for j in 0..k {
        let cx = pad + j as f64 * cell + cell * 0.5;
        let _ = write!(
            s,
            r##"<text x="{cx:.1}" y="26" fill="#94a3b8" font-size="12" text-anchor="middle">#{}</text>"##,
            j + 1
        );
    }
    for (i, row) in bundle.meta.payoff_matrix_pct.iter().enumerate() {
        let y = pad + i as f64 * cell;
        let _ = write!(
            s,
            r##"<text x="{:.1}" y="{:.1}" fill="#94a3b8" font-size="12" text-anchor="end">#{}</text>"##,
            pad - 8.0,
            y + cell * 0.58,
            i + 1
        );
        for (j, &wr) in row.iter().enumerate() {
            let x = pad + j as f64 * cell;
            let fill = if i == j {
                "#1e293b"
            } else if wr >= 65.0 {
                "#065f46"
            } else if wr >= 54.0 {
                "#115e59"
            } else if wr <= 35.0 {
                "#7f1d1d"
            } else if wr <= 46.0 {
                "#7c2d12"
            } else {
                "#334155"
            };
            let _ = write!(
                s,
                r##"<rect x="{x:.1}" y="{y:.1}" width="{:.1}" height="{:.1}" rx="4" fill="{fill}" stroke="#0b1120" stroke-width="2"/>
<text x="{:.1}" y="{:.1}" fill="#f8fafc" font-size="11" text-anchor="middle">{wr:.0}%</text>"##,
                cell - 2.0,
                cell - 2.0,
                x + cell * 0.5,
                y + cell * 0.58,
            );
        }
    }
    s.push_str("</svg>");
    s
}

fn render_nash_donut_svg(bundle: &BalanceDiagnosticBundle) -> String {
    let palette = [
        "#38bdf8", "#34d399", "#a78bfa", "#fbbf24", "#f87171", "#fb923c", "#2dd4bf", "#818cf8",
    ];
    let cx = 115.0f64;
    let cy = 115.0f64;
    let r = 74.0f64;
    let circ = 2.0 * std::f64::consts::PI * r;

    let mut s = r##"<svg viewBox="0 0 540 230" xmlns="http://www.w3.org/2000/svg">"##.to_string();
    let mut offset = 0.0f64;
    for (idx, b) in bundle.meta.builds.iter().enumerate() {
        let frac = (b.nash_share_pct / 100.0).clamp(0.0, 1.0);
        let seg = frac * circ;
        let col = palette[idx % palette.len()];
        if seg > 0.4 {
            let _ = write!(
                s,
                r##"<circle cx="{cx}" cy="{cy}" r="{r}" fill="transparent" stroke="{col}" stroke-width="28" stroke-dasharray="{seg:.2} {:.2}" stroke-dashoffset="{:.2}" transform="rotate(-90 {cx} {cy})"/>"##,
                (circ - seg).max(0.0),
                -offset
            );
        }
        offset += seg;

        let ly = 24.0 + idx as f64 * 25.0;
        let short_name: String = b.name.chars().take(24).collect();
        let _ = write!(
            s,
            r##"<rect x="225" y="{:.1}" width="12" height="12" rx="2" fill="{col}"/>
<text x="244" y="{:.1}" fill="#e2e8f0" font-size="11">#{} {} · Nash {:.1}% / αR {:.1}%</text>"##,
            ly - 10.0,
            ly,
            b.rank,
            esc(&short_name),
            b.nash_share_pct,
            b.alpharank_share_pct,
        );
    }
    let _ = write!(
        s,
        r##"<text x="{cx}" y="{:.1}" fill="#f8fafc" font-size="18" font-weight="700" text-anchor="middle">{:.2}</text>
<text x="{cx}" y="{:.1}" fill="#94a3b8" font-size="11" text-anchor="middle">N_eff</text></svg>"##,
        cy + 2.0,
        bundle.meta.effective_archetypes,
        cy + 18.0
    );
    s
}

fn render_speed_curve_svg(curve: &[SpeedBreakpointPoint], x_label: &str) -> String {
    if curve.is_empty() {
        return r##"<svg viewBox="0 0 540 220"></svg>"##.into();
    }
    let w = 560.0f64;
    let h = 230.0f64;
    let pad_l = 48.0;
    let pad_r = 22.0;
    let pad_t = 22.0;
    let pad_b = 34.0;
    let cw = w - pad_l - pad_r;
    let ch = h - pad_t - pad_b;

    let min_x = curve.first().unwrap().speed_delta as f64;
    let max_x = curve.last().unwrap().speed_delta as f64;
    let span_x = (max_x - min_x).max(1.0);

    let max_wr = curve
        .iter()
        .map(|p| p.winrate_delta.delta_mean.abs())
        .fold(20.0f64, f64::max);

    let mut pts_wr = String::new();
    let mut pts_lead = String::new();
    for p in curve {
        let x = pad_l + ((p.speed_delta as f64 - min_x) / span_x) * cw;
        let y_wr = pad_t + ch * (0.5 - (p.winrate_delta.delta_mean / (2.0 * max_wr)));
        let y_lead = pad_t + ch * (1.0 - (p.first_turn_lead_rate_pct / 100.0));
        let _ = write!(pts_wr, "{x:.1},{y_wr:.1} ");
        let _ = write!(pts_lead, "{x:.1},{y_lead:.1} ");
    }

    let mid_y = pad_t + ch * 0.5;
    let mut s = format!(
        r##"<svg viewBox="0 0 {w:.0} {h:.0}" xmlns="http://www.w3.org/2000/svg">
<line x1="{pad_l}" y1="{mid_y:.1}" x2="{:.1}" y2="{mid_y:.1}" stroke="#475569" stroke-dasharray="3,3"/>
<polyline fill="none" stroke="#a78bfa" stroke-width="2" stroke-dasharray="5,4" points="{pts_lead}"/>
<polyline fill="none" stroke="#38bdf8" stroke-width="2.5" points="{pts_wr}"/>"##,
        w - pad_r
    );
    for p in curve {
        let x = pad_l + ((p.speed_delta as f64 - min_x) / span_x) * cw;
        let y_wr = pad_t + ch * (0.5 - (p.winrate_delta.delta_mean / (2.0 * max_wr)));
        let _ = write!(
            s,
            r##"<circle cx="{x:.1}" cy="{y_wr:.1}" r="3.5" fill="#38bdf8"/>"##
        );
    }
    let _ = write!(
        s,
        r##"<text x="{pad_l}" y="14" fill="#38bdf8" font-size="11">━━ Δ胜率 (±{max_wr:.0}%)</text>
<text x="190" y="14" fill="#a78bfa" font-size="11">┄┄ T1 英雄一速率 (0~100%)</text>
<text x="{:.1}" y="{:.1}" fill="#94a3b8" font-size="11" text-anchor="middle">{x_label} ({min_x:+.0} .. {max_x:+.0})</text>
</svg>"##,
        pad_l + cw * 0.5,
        h - 8.0,
        x_label = esc(x_label)
    );
    s
}

fn render_potential_curve_svg(curve: &[PotentialTierPoint]) -> String {
    if curve.is_empty() {
        return r##"<svg viewBox="0 0 540 220"></svg>"##.into();
    }
    let w = 540.0f64;
    let h = 230.0f64;
    let pad_l = 44.0;
    let pad_r = 22.0;
    let pad_t = 22.0;
    let pad_b = 42.0;
    let cw = w - pad_l - pad_r;
    let ch = h - pad_t - pad_b;
    let n = curve.len().max(2) as f64;

    // Healthy advantage band 60%..85%
    let y85 = pad_t + ch * 0.15;
    let y60 = pad_t + ch * 0.40;
    let mut s = format!(
        r##"<svg viewBox="0 0 {w:.0} {h:.0}" xmlns="http://www.w3.org/2000/svg">
<rect x="{pad_l}" y="{y85:.1}" width="{cw:.1}" height="{:.1}" fill="rgba(52,211,153,0.12)"/>
<line x1="{pad_l}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="#475569" stroke-dasharray="3,3"/>"##,
        y60 - y85,
        pad_t + ch * 0.5,
        w - pad_r,
        pad_t + ch * 0.5
    );

    let mut pts = String::new();
    for (i, p) in curve.iter().enumerate() {
        let x = pad_l + (i as f64 / (n - 1.0)) * cw;
        let y = pad_t + ch * (1.0 - p.winrate_vs_safe6.candidate_mean.clamp(0.0, 100.0) / 100.0);
        let _ = write!(pts, "{x:.1},{y:.1} ");
    }
    let _ = write!(
        s,
        r##"<polyline fill="none" stroke="#fbbf24" stroke-width="2.5" points="{pts}"/>"##
    );
    for (i, p) in curve.iter().enumerate() {
        let x = pad_l + (i as f64 / (n - 1.0)) * cw;
        let y = pad_t + ch * (1.0 - p.winrate_vs_safe6.candidate_mean.clamp(0.0, 100.0) / 100.0);
        let col = if p.blitz_under_4_turns_pct > 20.0 {
            "#f87171"
        } else {
            "#fbbf24"
        };
        let _ = write!(
            s,
            r##"<circle cx="{x:.1}" cy="{y:.1}" r="4.5" fill="{col}"/>
<text x="{x:.1}" y="{:.1}" fill="#e2e8f0" font-size="10" text-anchor="middle">{:.0}%</text>
<text x="{x:.1}" y="{:.1}" fill="#94a3b8" font-size="10" text-anchor="middle">Lv{}</text>"##,
            (y - 8.0).max(12.0),
            p.winrate_vs_safe6.candidate_mean,
            h - 14.0,
            p.gem_level
        );
    }
    s.push_str(
        r##"<text x="44" y="14" fill="#34d399" font-size="10">■ 绿带: 健康付费体感区 (60%~85%) · 红点: 3回合速杀告警</text></svg>"##,
    );
    s
}

fn render_component_scatter_svg(
    artifacts: &[ComponentAuditEntry],
    pets: &[ComponentAuditEntry],
) -> String {
    let w = 840.0f64;
    let h = 260.0f64;
    let pad_l = 52.0;
    let pad_r = 24.0;
    let pad_t = 24.0;
    let pad_b = 34.0;
    let cw = w - pad_l - pad_r;
    let ch = h - pad_t - pad_b;

    let max_x = artifacts
        .iter()
        .chain(pets.iter())
        .map(|e| e.casts_per_battle.unwrap_or(0.0))
        .fold(1.0f64, f64::max);
    let max_y = artifacts
        .iter()
        .chain(pets.iter())
        .map(|e| e.winrate_lift_pct.abs())
        .fold(10.0f64, f64::max);

    let mid_y = pad_t + ch * 0.5;
    let mut s = format!(
        r##"<svg viewBox="0 0 {w:.0} {h:.0}" xmlns="http://www.w3.org/2000/svg">
<rect x="{pad_l}" y="{pad_t}" width="26" height="{ch:.1}" fill="rgba(248,113,113,0.12)"/>
<line x1="{pad_l}" y1="{mid_y:.1}" x2="{:.1}" y2="{mid_y:.1}" stroke="#475569" stroke-dasharray="3,3"/>"##,
        w - pad_r
    );

    for e in artifacts {
        let casts = e.casts_per_battle.unwrap_or(0.0);
        let x = pad_l + (casts / max_x) * cw;
        let y = pad_t + ch * (0.5 - (e.winrate_lift_pct / (2.0 * max_y)));
        let col = if casts == 0.0 { "#f87171" } else { "#38bdf8" };
        let _ = write!(
            s,
            r##"<circle cx="{x:.1}" cy="{y:.1}" r="5" fill="{col}" opacity="0.85"><title>{} (场均释放 {:.2}, ΔWR {:+.2}%)</title></circle>"##,
            esc(&e.name),
            casts,
            e.winrate_lift_pct
        );
    }
    for p in pets {
        let casts = p.casts_per_battle.unwrap_or(0.0);
        let x = pad_l + (casts / max_x) * cw;
        let y = pad_t + ch * (0.5 - (p.winrate_lift_pct / (2.0 * max_y)));
        let _ = write!(
            s,
            r##"<rect x="{:.1}" y="{:.1}" width="10" height="10" rx="2" fill="#34d399"><title>{} (场均主动技 {:.2}, ΔWR {:+.2}%)</title></rect>
<text x="{:.1}" y="{:.1}" fill="#a7f3d0" font-size="10">{}</text>"##,
            x - 5.0,
            y - 5.0,
            esc(&p.name),
            casts,
            p.winrate_lift_pct,
            x + 8.0,
            y + 3.0,
            esc(&p.name)
        );
    }
    let _ = write!(
        s,
        r##"<text x="{pad_l}" y="14" fill="#94a3b8" font-size="11">● 蓝点=活跃法器 · ● 红点=零释放死法器 · ■ 绿块=召唤兽原型（X: 场均释放 0..{max_x:.2} / Y: ΔWR ±{max_y:.1}%）</text></svg>"##
    );
    s
}

fn render_ab_forest_svg(ab: &crate::balance::ab_test::MultiPatchAbReport) -> String {
    let w = 780.0f64;
    let row_h = 34.0f64;
    let h = 24.0 + ab.results.len().max(1) as f64 * row_h + 20.0;
    let label_x = 180.0f64;
    let chart_w = 400.0f64;
    let zero_x = label_x + chart_w * 0.5;
    let max_abs = ab
        .results
        .iter()
        .map(|r| {
            r.winrate_delta
                .ci95_low
                .abs()
                .max(r.winrate_delta.ci95_high.abs())
        })
        .fold(15.0f64, f64::max);
    let scale = (chart_w * 0.48) / max_abs;

    let mut s = format!(
        r##"<svg viewBox="0 0 {w:.0} {h:.0}" xmlns="http://www.w3.org/2000/svg">
<line x1="{zero_x:.1}" y1="10" x2="{zero_x:.1}" y2="{:.1}" stroke="#64748b" stroke-dasharray="3,3"/>"##,
        h - 14.0
    );
    for (i, r) in ab.results.iter().enumerate() {
        let y = 26.0 + i as f64 * row_h;
        let x_lo = zero_x + r.winrate_delta.ci95_low * scale;
        let x_hi = zero_x + r.winrate_delta.ci95_high * scale;
        let x_m = zero_x + r.winrate_delta.delta_mean * scale;
        let col = if r.winrate_delta.significance == "ns" {
            "#94a3b8"
        } else if r.winrate_delta.delta_mean >= 0.0 {
            "#34d399"
        } else {
            "#f87171"
        };
        let _ = write!(
            s,
            r##"<text x="{:.1}" y="{:.1}" fill="#e2e8f0" font-size="12" text-anchor="end">{}</text>
<line x1="{x_lo:.1}" y1="{y:.1}" x2="{x_hi:.1}" y2="{y:.1}" stroke="{col}" stroke-width="3"/>
<circle cx="{x_m:.1}" cy="{y:.1}" r="5" fill="{col}"/>
<text x="{:.1}" y="{:.1}" fill="#cbd5e1" font-size="11">{:+.2}% [{:+.1}%, {:+.1}%] {}</text>"##,
            label_x - 10.0,
            y + 4.0,
            esc(&r.patch_id),
            label_x + chart_w + 14.0,
            y + 4.0,
            r.winrate_delta.delta_mean,
            r.winrate_delta.ci95_low,
            r.winrate_delta.ci95_high,
            esc(&r.winrate_delta.significance),
        );
    }
    s.push_str("</svg>");
    s
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
