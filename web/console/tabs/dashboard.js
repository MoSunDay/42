/**
 * Dashboard KPI overview, topbar batch/audit/export actions, live Rayon batch
 * job polling banner, and Build Jobs & Server Logs tab.
 */

import { CAT_LABELS, state, $, toast, api, fmtTime, escapeHtml } from "../state.js";
import { refreshAll } from "../router.js";

export function renderJobRowHtml(j) {
  const cls =
    j.status === "done"
      ? "status-done"
      : j.status === "failed"
      ? "status-failed"
      : "status-running";
  return `<div class="job-row">
    <div>
      <strong>${j.job_id}</strong> · <span>${j.target}</span>
      <div class="muted">${j.summary || ""}</div>
    </div>
    <div style="text-align:right;">
      <span class="status-tag ${cls}">${j.status}</span>
      <div class="muted">${j.duration_ms ? j.duration_ms + "ms" : j.completed + "/" + j.total}</div>
    </div>
  </div>`;
}

export function renderLogLineHtml(l) {
  return `<div class="log-line">
    <span class="muted">${fmtTime(l.ts_unix)}</span>
    <span class="log-lvl-${l.level}">[${l.level}]</span>
    <span class="muted">(${l.source})</span>
    <span>${escapeHtml(l.message)}</span>
  </div>`;
}

export function renderOverview() {
  const ov = state.overview;
  if (!ov) return;
  $("sidebarEngineInfo").textContent = `Rust 2.0 · ${ov.rayon_threads} 线程就绪`;
  $("badgeCounts").textContent = `${ov.built_assets}/${ov.total_blueprints} 资产已构建`;

  $("kpiTotal").textContent = ov.total_blueprints;
  $("kpiBuilt").textContent = `${ov.built_assets} / ${ov.total_blueprints}`;
  $("kpiTris").textContent = Number(ov.total_triangles || 0).toLocaleString();
  $("kpiVerts").textContent = `${Number(ov.total_vertices || 0).toLocaleString()} 顶点`;
  $("kpiThreads").textContent = `${ov.rayon_threads} 核`;
  $("kpiUptime").textContent = `已运行 ${ov.uptime_secs}s`;
  $("kpiSize").textContent = `${ov.dist_size_mb} MB`;

  const byCat = ov.by_category || {};
  const maxC = Math.max(1, ...Object.values(byCat));
  $("dashCatBars").innerHTML = Object.keys(CAT_LABELS)
    .map((k) => {
      const n = byCat[k] || 0;
      const pct = Math.round((n / maxC) * 100);
      return `<div class="cat-bar-row">
        <span class="cat-bar-label">${CAT_LABELS[k]}</span>
        <div class="cat-bar-track"><div class="cat-bar-fill" style="width:${pct}%"></div></div>
        <span class="cat-bar-val">${n}</span>
      </div>`;
    })
    .join("");

  const jobs = ov.recent_jobs || [];
  $("dashJobsList").innerHTML = jobs.length
    ? jobs.slice(0, 5).map(renderJobRowHtml).join("")
    : `<div class="muted">暂无构建任务 — 点击右上角「一键并行全量构建」开始</div>`;

  const logs = ov.recent_logs || [];
  $("dashLogsBox").innerHTML = logs.slice(0, 10).map(renderLogLineHtml).join("");

  if (ov.has_showcase) {
    $("dashShowcaseImg").src = `/dist/starter_pack_showcase.png?t=${state.cacheBust}`;
    $("dashShowcaseImg").style.opacity = "1";
  }
}

export function checkRunningBatch(jobs) {
  const running = jobs.find((j) => j.kind === "batch_build" && j.status === "running");
  const banner = $("batchBanner");
  if (running) {
    banner.classList.remove("hidden");
    const pct = running.total ? Math.round((running.completed / running.total) * 100) : 0;
    $("batchBannerText").textContent = `⚡ Rust Rayon 并行构建中 [${running.job_id}]: ${running.completed}/${running.total} (${running.current_asset})`;
    $("batchBannerPct").textContent = `${pct}%`;
    $("batchBannerFill").style.width = `${pct}%`;
    if (!state.pollTimer) {
      state.pollTimer = setInterval(pollJobsLive, 800);
    }
  } else {
    banner.classList.add("hidden");
    if (state.pollTimer) {
      clearInterval(state.pollTimer);
      state.pollTimer = null;
      refreshAll();
    }
  }
}

export async function pollJobsLive() {
  try {
    const res = await api("/api/jobs");
    const jobs = res.jobs || [];
    checkRunningBatch(jobs);
    if (state.activeTab === "jobs") {
      renderJobsFull(jobs);
      const lr = await api("/api/logs");
      renderLogsFull(lr.logs || []);
    }
  } catch (_) {}
}

export async function refreshJobsAndLogs() {
  try {
    const [jr, lr] = await Promise.all([api("/api/jobs"), api("/api/logs")]);
    renderJobsFull(jr.jobs || []);
    renderLogsFull(lr.logs || []);
  } catch (e) {
    toast("加载任务日志失败: " + e.message, true);
  }
}

export function renderJobsFull(jobs) {
  $("jobsListFull").innerHTML = jobs.length
    ? `<div class="mini-list">${jobs.map(renderJobRowHtml).join("")}</div>`
    : `<div class="muted">暂无构建任务记录</div>`;
}

export function renderLogsFull(logs) {
  const lvl = $("logLevelFilter").value;
  const filtered = lvl === "ALL" ? logs : logs.filter((l) => l.level === lvl);
  $("logsBoxFull").innerHTML = filtered.map(renderLogLineHtml).join("");
}

export function bindDashboardEvents() {
  $("btnRefreshOverview").addEventListener("click", refreshAll);
  $("btnRefreshJobs").addEventListener("click", refreshJobsAndLogs);
  $("logLevelFilter").addEventListener("change", refreshJobsAndLogs);

  $("btnValidateTop").addEventListener("click", async () => {
    try {
      const res = await api("/api/validate", { method: "POST" });
      toast(`✓ 全部 ${res.data.passed} 个蓝图校验通过！`);
    } catch (e) {
      toast("蓝图校验存在错误: " + e.message, true);
    }
  });

  $("btnAuditTop")?.addEventListener("click", async () => {
    try {
      toast("🛡️ 正在执行视觉 + 音频双维度自动质检...");
      const res = await fetch("/api/audit", { method: "POST" }).then((r) => r.json());
      if (res.ok) {
        toast(
          `✓ 全模质检 100% 通过！视觉 ${res.visual_passed}/${res.visual_total} · 音频 ${res.audio_passed}/${res.audio_total} · 地图 ${res.map_passed || 0}/${res.map_total || 0} (${res.duration_ms}ms)`
        );
      } else {
        toast(
          `⚠ 质检发现异常：视觉 ${res.visual_passed}/${res.visual_total} · 音频 ${res.audio_passed}/${res.audio_total} · 地图 ${res.map_passed || 0}/${res.map_total || 0}`,
          true
        );
      }
    } catch (e) {
      toast("质检失败: " + e.message, true);
    }
  });

  $("btnExportPackTop").addEventListener("click", async () => {
    try {
      toast("📦 正在按《仙盟斩道》game-client 契约打包资产并生成 SHA256SUMS...");
      const res = await api("/api/export-pack", {
        method: "POST",
        body: JSON.stringify({ target: "game-client", include_3d: false }),
      });
      const s = res.summary || {};
      toast(
        `✓ 已导出 ${s.visual_count || 0} 视觉 + ${s.audio_count || 0} 音频资产 (${s.copied_files || 0} 文件) -> ${s.out_dir}`
      );
      refreshAll();
    } catch (e) {
      toast("导出资产包失败: " + e.message, true);
    }
  });

  $("btnRebuildReport").addEventListener("click", async () => {
    try {
      await api("/api/report", { method: "POST" });
      toast("✓ 已刷新独立 HTML 验收报告");
    } catch (e) {
      toast("刷新失败: " + e.message, true);
    }
  });

  $("btnBatchBuildTop").addEventListener("click", async () => {
    try {
      const res = await api("/api/batch", { method: "POST" });
      toast(`⚡ 已启动 Rust 并行全量构建任务 ${res.job_id}`);
      pollJobsLive();
    } catch (e) {
      toast("启动全量构建失败: " + e.message, true);
    }
  });
}
