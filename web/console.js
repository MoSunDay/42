import { XianWebGLEngine } from "/web/webgl_engine.js";

const CAT_LABELS = {
  character: "主角人物",
  npc: "城镇NPC",
  creature: "灵兽/怪物",
  item: "物品/法宝",
  scene: "2.5D场景",
  vfx: "技能特效",
  external: "外部3D导入",
};

const DYE_LABELS = {
  qingyun: "青云",
  zhuque: "朱雀",
  xuanwu: "玄武",
  cuiyu: "翠玉",
  taohua: "桃花",
  liujin: "鎏金",
  hanbing: "寒冰",
  mojia: "墨家",
};

const TAB_TITLES = {
  dashboard: "总览仪表盘",
  assets: "资产管理中心",
  workbench: "3D / 2.5D 建模工作台",
  map: "🗺️ 2.5D 地图绘制与可走/不可走格子编辑台",
  audio: "🎵 声明式国风音频与配乐工作台",
  terminal: "Web CUI 控制台",
  gallery: "成品验收画廊",
  jobs: "构建任务 & 系统日志",
};

const INST_LABELS = {
  guzheng: "古筝",
  pipa: "琵琶",
  guqin: "古琴",
  dizi: "竹笛",
  xiao: "洞箫",
  bianzhong: "编钟",
  bell: "仙铃",
  tanggu: "堂鼓",
  muyu: "木鱼",
  gong: "铜锣",
  pad: "灵气云垫",
  wind: "山林长风",
};

const BONE_LABELS = {
  root: "根节点 (root)",
  pelvis: "腰胯/裙摆 (pelvis)",
  torso: "上身躯干 (torso)",
  head: "头部整体 (head)",
  hair_tail: "马尾/长发 (hair_tail)",
  arm_l: "左臂 (arm_l)",
  arm_r: "右臂 (arm_r)",
  leg_l: "左腿 (leg_l)",
  leg_r: "右腿 (leg_r)",
  weapon_r: "手持武器 (weapon_r)",
  ribbon_l: "左飘带 (ribbon_l)",
  ribbon_r: "右飘带 (ribbon_r)",
  vfx_root: "战斗特效 (vfx_root)",
  body: "身体 (body)",
  tail: "尾巴 (tail)",
  wing_l: "左翼 (wing_l)",
  wing_r: "右翼 (wing_r)",
  crown: "头冠 (crown)",
  item_root: "物品主体 (item_root)",
  wpn_showcase: "武器主体 (wpn_showcase)",
};

const state = {
  overview: null,
  assets: [],
  activeTab: "dashboard",
  assetsCat: "all",
  galleryCat: "all",
  wbAssetId: null,
  wbEngine: null,
  wbIr: null,
  wbBp: null,
  wbUndo: [],
  wbRedo: [],
  lathePts: [[0.05, 0.0], [0.11, 0.06], [0.12, 0.14], [0.06, 0.22], [0.09, 0.28], [0.04, 0.32]],
  edMode: "part",       // "part" | "bone" | "extra"
  edSelected: null,     // selected part name or bone name
  edColorCustom: null,  // active hex override or null
  edHidden: false,
  edMutateTimer: null,
  edMutateInFlight: false,
  edMutateQueued: null,
  termHistory: [],
  termHistIdx: -1,
  termActiveId: null,
  pollTimer: null,
  cloneSrcId: null,
  inspAsset: null,
  cacheBust: Date.now(),
  audioList: [],
  audioKindFilter: "all",
  audioActiveId: null,
  audioBlueprint: null,
  audioWaveform: [],
  audioWaveRaf: null,
  audioCtx: null,
  audioGain: null,
  audioAnalyser: null,
  audioSource: null,
  audioDecodedBuf: null,
  audioStartTime: 0,
  audioCurrentUrl: null,
  audioBlobUrl: null,
  mapList: [],
  mapTerrains: [],
  mapActive: null,
  mapTool: "walkable", // walkable | blocked | terrain | fill | prop | marker | path | erase
  mapTerrainId: 1,
  mapPropAssetId: "scene_changan_pavilion",
  mapViewIso: true,
  mapZoom: 1.0,
  mapPanX: 0,
  mapPanY: 0,
  mapHover: null,
  mapUndo: [],
  mapRedo: [],
  mapPathStart: null,
  mapPathCells: [],
  mapSpriteCache: {},
};

const $ = (id) => document.getElementById(id);

function toast(msg, isErr = false) {
  const el = document.createElement("div");
  el.className = "toast" + (isErr ? " err" : "");
  el.textContent = msg;
  $("toastWrap").appendChild(el);
  setTimeout(() => el.remove(), 3800);
}

async function api(url, opts = {}) {
  const res = await fetch(url, {
    headers: { "Content-Type": "application/json" },
    ...opts,
  });
  const data = await res.json();
  if (!res.ok || data.ok === false) {
    throw new Error(data.error || data.output || `HTTP ${res.status}`);
  }
  return data;
}

function fmtTime(unix) {
  if (!unix) return "--:--:--";
  const d = new Date(unix * 1000);
  return d.toTimeString().slice(0, 8);
}

function switchTab(tab) {
  state.activeTab = tab;
  document.querySelectorAll(".nav-item").forEach((b) => b.classList.toggle("active", b.dataset.tab === tab));
  document.querySelectorAll(".tab-panel").forEach((p) => p.classList.toggle("active", p.id === `tab-${tab}`));
  $("pageTitle").textContent = TAB_TITLES[tab] || tab;

  if (tab === "workbench") {
    ensureWorkbenchEngine();
    if (!state.wbAssetId && state.assets.length) {
      loadWorkbenchAsset(state.assets[0].id);
    }
  } else if (tab === "map") {
    initMapEditorIfNeeded();
  } else if (tab === "audio") {
    loadAudioCatalog();
  } else if (tab === "jobs") {
    refreshJobsAndLogs();
  }
}

function hydrateFromData(ov, al) {
  state.overview = ov;
  state.assets = (al && al.assets) || [];
  state.cacheBust = Date.now();
  renderOverview();
  renderAssetsTable();
  renderGallery();
  renderWorkbenchList();
  populateTemplateDropdown();
  renderDyeSwatches();
  checkRunningBatch((ov && ov.recent_jobs) || []);
}

async function refreshAll() {
  try {
    const [ov, al] = await Promise.all([api("/api/overview"), api("/api/assets")]);
    hydrateFromData(ov, al);
  } catch (e) {
    toast("加载控制台数据失败: " + e.message, true);
  }
}

function renderOverview() {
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

function renderJobRowHtml(j) {
  const cls = j.status === "done" ? "status-done" : j.status === "failed" ? "status-failed" : "status-running";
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

function renderLogLineHtml(l) {
  return `<div class="log-line">
    <span class="muted">${fmtTime(l.ts_unix)}</span>
    <span class="log-lvl-${l.level}">[${l.level}]</span>
    <span class="muted">(${l.source})</span>
    <span>${escapeHtml(l.message)}</span>
  </div>`;
}

function escapeHtml(s) {
  return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

/* ==================== ASSETS CRUD TABLE ==================== */
function renderAssetsTable() {
  const q = ($("assetsSearch").value || "").trim().toLowerCase();
  const rows = state.assets.filter((a) => {
    if (state.assetsCat !== "all" && a.category !== state.assetsCat) return false;
    if (q && !(a.id.toLowerCase().includes(q) || a.name.toLowerCase().includes(q) || (a.description || "").toLowerCase().includes(q))) return false;
    return true;
  });

  $("assetsTableBody").innerHTML = rows
    .map((a) => {
      const thumb = a.built
        ? `<img class="table-thumb" src="${a.preview_gif}?t=${state.cacheBust}" alt="${a.name}">`
        : `<div class="table-thumb" style="display:flex;align-items:center;justify-content:center;color:#556;">待建</div>`;
      const tris = a.stats ? `${a.stats.triangles} tris / ${a.stats.parts} parts` : "--";
      const st = a.built ? `<span class="status-tag status-done">已构建</span>` : `<span class="status-tag status-running">未构建</span>`;
      return `<tr>
        <td>${thumb}</td>
        <td><strong>${escapeHtml(a.name)}</strong><div class="muted">${a.id}</div></td>
        <td><span class="cat-badge">${CAT_LABELS[a.category] || a.category}</span></td>
        <td>
          ${a.dye_preset ? `<span class="pill gold">${DYE_LABELS[a.dye_preset] || a.dye_preset}</span> ` : ""}
          <span class="muted">${escapeHtml((a.description || "").slice(0, 38))}</span>
        </td>
        <td class="muted">${tris}</td>
        <td>${st}</td>
        <td>
          <div class="row-actions">
            <button class="btn small secondary" data-act="wb" data-id="${a.id}">工作台</button>
            <button class="btn small primary" data-act="build" data-id="${a.id}">构建</button>
            <button class="btn small secondary" data-act="clone" data-id="${a.id}">克隆</button>
            <button class="btn small danger" data-act="del" data-id="${a.id}">删除</button>
          </div>
        </td>
      </tr>`;
    })
    .join("");
}

/* ==================== GALLERY & INSPECTOR ==================== */
function renderGallery() {
  const q = ($("gallerySearch").value || "").trim().toLowerCase();
  const list = state.assets.filter((a) => {
    if (state.galleryCat !== "all" && a.category !== state.galleryCat) return false;
    if (q && !(a.id.toLowerCase().includes(q) || a.name.toLowerCase().includes(q))) return false;
    return true;
  });

  $("galleryGrid").innerHTML = list
    .map((a) => {
      const gif = a.built ? `${a.preview_gif}?t=${state.cacheBust}` : "";
      const corner = a.portrait_url
        ? `<img class="corner-badge" src="${a.portrait_url}?t=${state.cacheBust}" alt="portrait">`
        : a.icon_url
        ? `<img class="corner-badge" src="${a.icon_url}?t=${state.cacheBust}" alt="icon">`
        : "";
      const tris = a.stats ? `${a.stats.triangles} tris` : "未构建";
      return `<div class="g-card" data-inspect="${a.id}">
        <div class="g-stage">
          ${gif ? `<img class="main-gif" src="${gif}" alt="${a.name}">` : `<span class="muted">点击构建预览</span>`}
          ${corner}
        </div>
        <div class="g-meta">
          <div class="g-title"><span>${escapeHtml(a.name)}</span><span class="cat-badge">${CAT_LABELS[a.category] || a.category}</span></div>
          <div class="g-sub">${a.id} · ${tris}</div>
        </div>
      </div>`;
    })
    .join("");
}

function openInspector(id) {
  const a = state.assets.find((x) => x.id === id);
  if (!a) return;
  state.inspAsset = a;
  $("inspTitle").textContent = `${a.name} (${a.id})`;
  $("inspSub").textContent = `${CAT_LABELS[a.category] || a.category} · ${a.description || ""}`;
  $("inspMainGif").src = a.built ? `${a.preview_gif}?t=${state.cacheBust}` : "";

  const anims = Object.keys(a.animations || {});
  $("inspAnimTabs").innerHTML = anims
    .map((an, i) => `<button class="btn small ${i === 0 ? "primary" : "secondary"}" data-insp-anim="${an}">${an}</button>`)
    .join("");

  const badgeUrl = a.portrait_url || a.icon_url;
  $("inspBadgeBox").innerHTML = badgeUrl
    ? `<img class="big-badge" src="${badgeUrl}?t=${state.cacheBust}" alt="badge"><div class="muted" style="text-align:center;margin-top:6px;">${a.portrait_url ? "256px HUD 人物头像" : "128px 珍品装备图标"}</div>`
    : `<div class="muted">该品类无独立头像框</div>`;

  const links = [];
  if (a.atlas_url) links.push(`<a class="btn small secondary" href="${a.atlas_url}" target="_blank">atlas.json</a>`);
  if (a.glb_url) links.push(`<a class="btn small primary" href="${a.glb_url}" download>下载 .GLB 3D</a>`);
  $("inspLinks").innerHTML = links.join("");

  let extras = "";
  if (a.turnaround_url) {
    extras += `<div style="margin-bottom:14px;"><div class="muted">8 方向转面检视表</div><img class="insp-extra-img" src="${a.turnaround_url}?t=${state.cacheBust}"></div>`;
  }
  if (a.contact_url) {
    extras += `<div style="margin-bottom:14px;"><div class="muted">全动作状态对比表</div><img class="insp-extra-img" src="${a.contact_url}?t=${state.cacheBust}"></div>`;
  }
  $("inspExtraSheets").innerHTML = extras;

  const sheetSel = $("inspSheetSelect");
  sheetSel.innerHTML = anims.map((an) => `<option value="/dist/${a.id}/sheet_${an}.png">sheet_${an}.png</option>`).join("");
  $("inspSheetImg").src = anims.length ? `/dist/${a.id}/sheet_${anims[0]}.png?t=${state.cacheBust}` : "";

  $("modalInspect").classList.remove("hidden");
}

/* ==================== 3D/2.5D WORKBENCH & DIRECT MODEL EDITOR ==================== */
function ensureWorkbenchEngine() {
  if (state.wbEngine) return;
  try {
    state.wbEngine = new XianWebGLEngine($("webglCanvas"));
    state.wbEngine.onFrameChange = (fi, total) => {
      $("wbFrameRange").max = Math.max(0, total - 1);
      $("wbFrameRange").value = fi;
      $("wbFrameLabel").textContent = `${fi + 1} / ${total}`;
    };
    state.wbEngine.onPickPart = (hit) => {
      if (!hit) {
        selectEditTarget(null);
        return;
      }
      // Switch right panel to Visual Editor if user clicked directly on the 3D model
      switchWorkbenchRightTab("editor");
      if (state.edMode === "bone") {
        selectEditTarget(hit.bone);
      } else {
        setEditorMode("part");
        selectEditTarget(hit.name);
      }
    };
    state.wbEngine.onGizmoDrag = (axis, delta, done) => {
      if (!state.edSelected) return;
      if (done) {
        pushUndoSnapshot($("wbYamlEditor").value);
        return;
      }
      const mode = state.wbEngine.gizmoMode || "move";
      if (mode === "move") {
        const map = { x: ["slPx", "valPx"], y: ["slPy", "valPy"], z: ["slPz", "valPz"] };
        const [slId, valId] = map[axis];
        const nv = Math.max(-0.35, Math.min(0.35, Number($(slId).value) + delta));
        $(slId).value = nv.toFixed(3);
        $(valId).textContent = nv.toFixed(2);
      } else {
        const map = { x: ["slSx", "valSx"], y: ["slSy", "valSy"], z: ["slSz", "valSz"] };
        const [slId, valId] = map[axis];
        const nv = Math.max(0.25, Math.min(2.40, Number($(slId).value) + delta * 2.2));
        $(slId).value = nv.toFixed(2);
        $(valId).textContent = nv.toFixed(2);
      }
      pushSliderEditNow();
    };
  } catch (e) {
    $("wbStatus").textContent = "WebGL2 初始化提示: " + e.message;
  }
}

function switchWorkbenchRightTab(tab) {
  $("wbRightTabs").querySelectorAll(".rtab").forEach((b) => b.classList.toggle("active", b.dataset.rtab === tab));
  $("wbPaneEditor").classList.toggle("hidden", tab !== "editor");
  $("wbPaneMaker")?.classList.toggle("hidden", tab !== "maker");
  $("wbYamlEditor").classList.toggle("hidden", tab !== "yaml");
  if (tab === "maker") syncCharacterMakerFromBlueprint();
}

function pushUndoSnapshot(yamlStr) {
  if (!yamlStr) return;
  if (state.wbUndo.length && state.wbUndo[state.wbUndo.length - 1] === yamlStr) return;
  state.wbUndo.push(yamlStr);
  if (state.wbUndo.length > 50) state.wbUndo.shift();
  state.wbRedo = [];
}

async function performWbUndo() {
  if (state.wbUndo.length < 2) {
    toast("没有可撤销的历史记录");
    return;
  }
  const cur = state.wbUndo.pop();
  state.wbRedo.push(cur);
  const prev = state.wbUndo[state.wbUndo.length - 1];
  $("wbYamlEditor").value = prev;
  await compileWorkbenchYaml();
  toast("↶ 已撤销上一步模型微调");
}

async function performWbRedo() {
  if (!state.wbRedo.length) {
    toast("没有可重做的操作");
    return;
  }
  const next = state.wbRedo.pop();
  state.wbUndo.push(next);
  $("wbYamlEditor").value = next;
  await compileWorkbenchYaml();
  toast("↷ 已重做模型微调");
}

function setEditorMode(mode) {
  state.edMode = mode;
  $("edModeBar").querySelectorAll(".ed-mode").forEach((b) => b.classList.toggle("active", b.dataset.mode === mode));
  const isExtra = mode === "extra";
  $("edSelectorSection").classList.toggle("hidden", isExtra);
  $("edInspector").classList.toggle("hidden", isExtra);
  $("edExtraPane").classList.toggle("hidden", !isExtra);
  $("edPartOnlyTools").classList.toggle("hidden", mode !== "part");

  if (mode === "extra") {
    renderExtraPartsList();
  } else {
    state.edSelected = null;
    syncEngineHighlight();
    renderEditorTargetList();
    // Auto-select first sensible target so sliders are immediately ready
    if (mode === "bone" && state.wbIr && state.wbIr.bone_order && state.wbIr.bone_order.length) {
      const pref = state.wbIr.bone_order.find((b) => b === "head" || b === "weapon_r" || b === "body" || b === "item_root") || state.wbIr.bone_order[0];
      selectEditTarget(pref);
    } else if (mode === "part" && state.wbIr && state.wbIr.parts && state.wbIr.parts.length) {
      const pref = state.wbIr.parts.find((p) => /crown|pauldron|head_base|blade|body/.test(p.name)) || state.wbIr.parts[0];
      selectEditTarget(pref.name);
    }
  }
}

function syncEngineHighlight() {
  if (!state.wbEngine) return;
  if (state.edMode === "part") {
    state.wbEngine.selectedPart = state.edSelected;
    state.wbEngine.selectedBone = null;
  } else if (state.edMode === "bone") {
    state.wbEngine.selectedPart = null;
    state.wbEngine.selectedBone = state.edSelected;
  } else {
    state.wbEngine.selectedPart = null;
    state.wbEngine.selectedBone = null;
  }
  const badge = $("wbPickBadge");
  if (state.edSelected) {
    badge.classList.add("active");
    if (state.edMode === "bone") {
      badge.textContent = `✨ 已选中骨骼组: ${BONE_LABELS[state.edSelected] || state.edSelected}（拖动右侧滑块整体缩放）`;
    } else {
      const partObj = (state.wbIr?.parts || []).find((p) => p.name === state.edSelected);
      const bStr = partObj ? ` · 骨骼: ${partObj.bone}` : "";
      badge.textContent = `✨ 已选中部件: ${state.edSelected}${bStr}（拖动右侧滑块微调大小/位置）`;
    }
  } else {
    badge.classList.remove("active");
    badge.textContent = "💡 点击 3D 模型任意部位即可直接选中并放大/缩小";
  }
}

function renderEditorTargetList() {
  const q = ($("edSearch").value || "").trim().toLowerCase();
  const listEl = $("edTargetList");
  if (!state.wbIr) {
    listEl.innerHTML = "";
    return;
  }
  const bp = state.wbBp || {};
  if (state.edMode === "bone") {
    const bedits = bp.bone_edits || {};
    const bones = (state.wbIr.bone_order || []).filter((b) => !q || b.toLowerCase().includes(q) || (BONE_LABELS[b] || "").toLowerCase().includes(q));
    listEl.innerHTML = bones
      .map((b) => {
        const edited = Boolean(bedits[b]);
        const cnt = (state.wbIr.parts || []).filter((p) => p.bone === b).length;
        return `<button class="ed-list-item ${b === state.edSelected ? "active" : ""}" data-ed-target="${b}">
          <span>${edited ? '<span class="ed-dot"></span>' : ""}${escapeHtml(BONE_LABELS[b] || b)}</span>
          <span class="muted">${cnt} 部件</span>
        </button>`;
      })
      .join("");
  } else {
    const pedits = bp.part_edits || {};
    const visible = (state.wbIr.parts || []).map((p) => ({ name: p.name, bone: p.bone, hidden: false }));
    const hidden = (state.wbIr.hidden_parts || []).map((h) => ({ name: h.name, bone: h.bone, hidden: true }));
    const all = [...visible, ...hidden].filter((p) => !q || p.name.toLowerCase().includes(q) || p.bone.toLowerCase().includes(q));
    listEl.innerHTML = all
      .map((p) => {
        const edited = Boolean(pedits[p.name]);
        return `<button class="ed-list-item ${p.name === state.edSelected ? "active" : ""} ${p.hidden ? "is-hidden" : ""}" data-ed-target="${p.name}">
          <span>${edited ? '<span class="ed-dot"></span>' : ""}${escapeHtml(p.name)}</span>
          <span class="muted">${p.hidden ? "已隐藏" : p.bone}</span>
        </button>`;
      })
      .join("");
  }
}

function renderExtraPartsList() {
  const bones = state.wbIr?.bone_order || ["root"];
  const sel = $("exBone");
  const prev = sel.value;
  sel.innerHTML = bones.map((b) => `<option value="${b}">${BONE_LABELS[b] || b}</option>`).join("");
  if (bones.includes(prev)) sel.value = prev;
  else if (bones.includes("torso")) sel.value = "torso";

  const extras = state.wbBp?.extra_parts || [];
  $("edExtraList").innerHTML = extras.length
    ? extras
        .map(
          (ex) => `<div class="ed-list-item" style="cursor:default;">
            <span><strong>${escapeHtml(ex.name)}</strong> <span class="muted">(${ex.primitive} · ${ex.bone})</span></span>
            <div style="display:flex;gap:4px;">
              <button class="btn small secondary" data-ex-edit="${escapeHtml(ex.name)}">微调</button>
              <button class="btn small danger" data-ex-del="${escapeHtml(ex.name)}">删</button>
            </div>
          </div>`
        )
        .join("")
    : `<div class="muted" style="padding:6px;">暂无追加积木 — 在上方选择形状并点击添加</div>`;
}

function selectEditTarget(name) {
  state.edSelected = name;
  syncEngineHighlight();
  renderEditorTargetList();

  const bp = state.wbBp || {};
  const map = state.edMode === "bone" ? (bp.bone_edits || {}) : (bp.part_edits || {});
  const cur = (name && map[name]) || {};

  const read3 = (v, def) => {
    if (typeof v === "number") return [v, v, v];
    if (Array.isArray(v) && v.length >= 3) return [Number(v[0]) || def[0], Number(v[1]) || def[1], Number(v[2]) || def[2]];
    return [...def];
  };
  const scl = read3(cur.scale, [1, 1, 1]);
  const pos = read3(cur.pos, [0, 0, 0]);
  const rot = read3(cur.rot, [0, 0, 0]);

  $("edSelLabel").textContent = name ? (state.edMode === "bone" ? (BONE_LABELS[name] || name) : name) : "未选中部位";
  const partObj = (state.wbIr?.parts || []).find((p) => p.name === name);
  $("edSelSub").textContent = name
    ? (state.edMode === "bone" ? "骨骼整体缩放/位移" : `所属骨骼: ${partObj?.bone || "已隐藏"}`)
    : "点击上方列表或直接点击 3D 模型";

  const avgScale = (scl[0] + scl[1] + scl[2]) / 3;
  setSliderVals(avgScale, scl, pos, rot);
  state.edColorCustom = cur.color || null;
  if (cur.color && /^#[0-9a-fA-F]{6}$/.test(cur.color)) {
    $("edColor").value = cur.color;
  }
  state.edHidden = Boolean(cur.hidden);
  $("edToggleHide").textContent = state.edHidden ? "👁 显示" : "👁 隐藏";

  // Scroll selected item into view inside list
  const actBtn = $("edTargetList").querySelector(".ed-list-item.active");
  if (actBtn) actBtn.scrollIntoView({ block: "nearest" });
}

function setSliderVals(u, scl, pos, rot) {
  $("slUniform").value = u.toFixed(2);
  $("valUniform").textContent = `${u.toFixed(2)}x`;
  $("slSx").value = scl[0].toFixed(2); $("valSx").textContent = scl[0].toFixed(2);
  $("slSy").value = scl[1].toFixed(2); $("valSy").textContent = scl[1].toFixed(2);
  $("slSz").value = scl[2].toFixed(2); $("valSz").textContent = scl[2].toFixed(2);
  $("slPx").value = pos[0].toFixed(3); $("valPx").textContent = pos[0].toFixed(2);
  $("slPy").value = pos[1].toFixed(3); $("valPy").textContent = pos[1].toFixed(2);
  $("slPz").value = pos[2].toFixed(3); $("valPz").textContent = pos[2].toFixed(2);
  $("slRx").value = Math.round(rot[0]); $("valRx").textContent = `${Math.round(rot[0])}°`;
  $("slRy").value = Math.round(rot[1]); $("valRy").textContent = `${Math.round(rot[1])}°`;
  $("slRz").value = Math.round(rot[2]); $("valRz").textContent = `${Math.round(rot[2])}°`;
}

function buildCurrentEditPayload() {
  const edit = {
    scale: [Number($("slSx").value), Number($("slSy").value), Number($("slSz").value)],
    pos: [Number($("slPx").value), Number($("slPy").value), Number($("slPz").value)],
    rot: [Number($("slRx").value), Number($("slRy").value), Number($("slRz").value)],
  };
  if (state.edMode === "part") {
    if (state.edColorCustom) edit.color = state.edColorCustom;
    if (state.edHidden) edit.hidden = true;
  }
  return edit;
}

function scheduleModelMutate(reqBody) {
  state.edMutateQueued = reqBody;
  if (state.edMutateTimer) return;
  state.edMutateTimer = setTimeout(flushModelMutate, 40);
}

async function flushModelMutate() {
  state.edMutateTimer = null;
  if (state.edMutateInFlight || !state.edMutateQueued) return;
  const reqBody = state.edMutateQueued;
  state.edMutateQueued = null;
  state.edMutateInFlight = true;
  try {
    const t0 = performance.now();
    const res = await api("/api/mutate", {
      method: "POST",
      body: JSON.stringify({ yaml: $("wbYamlEditor").value, ...reqBody }),
    });
    const ms = Math.round(performance.now() - t0);
    $("wbYamlEditor").value = res.yaml;
    state.wbBp = res.blueprint;
    pushUndoSnapshot(res.yaml);
    applyCompiledIR(res.ir, true);
    $("wbStatus").textContent = `✓ 实时微调已更新 (${ms}ms · 点击「💾 保存」持久化，再点「⚡ 构建成品包」导出 2.5D/3D)`;
  } catch (e) {
    $("wbStatus").textContent = "✗ 微调失败: " + e.message;
  } finally {
    state.edMutateInFlight = false;
    if (state.edMutateQueued) scheduleModelMutate(state.edMutateQueued);
  }
}

function pushSliderEditNow() {
  if (!state.edSelected) return;
  const mirror = $("edMirror").checked;
  const edit = buildCurrentEditPayload();
  if (state.edMode === "bone") {
    scheduleModelMutate({ action: "set_bone_edit", bone: state.edSelected, edit, mirror });
  } else {
    scheduleModelMutate({ action: "set_part_edit", part: state.edSelected, edit, mirror });
  }
}

function renderWorkbenchList() {
  const q = ($("wbSearch").value || "").trim().toLowerCase();
  const list = state.assets.filter((a) => !q || a.id.toLowerCase().includes(q) || a.name.toLowerCase().includes(q));
  $("wbAssetList").innerHTML = list
    .map(
      (a) => `<button class="wb-item ${a.id === state.wbAssetId ? "active" : ""}" data-wb-id="${a.id}">
        <span>${escapeHtml(a.name)}</span>
        <span class="muted">${a.category}</span>
      </button>`
    )
    .join("");
}

function renderDyeSwatches() {
  const presets = (state.overview && state.overview.dye_presets) || {};
  $("wbDyeSwatches").innerHTML = Object.entries(presets)
    .map(([key, cols]) => {
      const hex = cols.primary || "#4488cc";
      return `<button class="dye-btn" data-dye="${key}"><span class="dye-dot" style="background:${hex}"></span>${DYE_LABELS[key] || key}</button>`;
    })
    .join("");
}

async function loadWorkbenchAsset(id) {
  ensureWorkbenchEngine();
  try {
    const res = await api(`/api/asset/${encodeURIComponent(id)}`);
    state.wbAssetId = id;
    state.wbBp = res.blueprint || {};
    state.edSelected = null;
    $("wbYamlEditor").value = res.yaml || "";
    state.wbUndo = [res.yaml || ""];
    state.wbRedo = [];
    applyCompiledIR(res.ir, false);
    syncCharacterMakerFromBlueprint();
    renderWorkbenchList();
    setEditorMode(state.edMode);
    $("wbStatus").textContent = `已载入 ${id} — 直接点击左侧 3D 模型任意部位即可滑块放大/缩小`;
  } catch (e) {
    toast("载入资产失败: " + e.message, true);
  }
}

function applyCompiledIR(ir, preserveSelection = false) {
  if (!ir) return;
  state.wbIr = ir;
  $("wbTitle").textContent = `${ir.name} (${ir.asset_id})`;
  const st = ir.stats || {};
  $("wbStats").textContent = `${st.vertices || 0} verts · ${st.triangles || 0} tris · ${st.parts || 0} parts · ${st.bones || 0} bones`;

  const anims = Object.keys(ir.animations || {});
  const sel = $("wbAnimSelect");
  const prev = sel.value;
  sel.innerHTML = anims.map((a) => `<option value="${a}">${a}</option>`).join("");
  if (anims.includes(prev)) sel.value = prev;
  else if (anims.includes("idle")) sel.value = "idle";
  else if (anims.includes("play")) sel.value = "play";
  else if (anims.length) sel.value = anims[0];

  if (state.wbEngine) {
    state.wbEngine.loadIR(ir);
    if (sel.value) state.wbEngine.animName = sel.value;
  }
  renderEditorTargetList();
  if (state.edMode === "extra") renderExtraPartsList();
  if (preserveSelection) syncEngineHighlight();
}

async function compileWorkbenchYaml() {
  const yaml = $("wbYamlEditor").value;
  try {
    const t0 = performance.now();
    const res = await api("/api/compile", { method: "POST", body: JSON.stringify({ yaml }) });
    const ms = Math.round(performance.now() - t0);
    state.wbBp = res.blueprint || state.wbBp;
    applyCompiledIR(res.ir, true);
    if (state.edSelected) selectEditTarget(state.edSelected);
    $("wbStatus").textContent = `✓ Rust 编译成功 (${ms}ms)`;
  } catch (e) {
    $("wbStatus").textContent = "✗ 编译错误: " + e.message;
    toast("编译错误: " + e.message, true);
  }
}

async function saveWorkbenchYaml() {
  if (!state.wbAssetId) return;
  const yaml = $("wbYamlEditor").value;
  try {
    const res = await api(`/api/save/${encodeURIComponent(state.wbAssetId)}`, {
      method: "POST",
      body: JSON.stringify({ yaml }),
    });
    applyCompiledIR(res.ir);
    $("wbStatus").textContent = `💾 已保存至 ${res.path}`;
    toast(`已保存 ${state.wbAssetId}`);
    refreshAll();
  } catch (e) {
    toast("保存失败: " + e.message, true);
  }
}

async function buildSingleAsset(id, inlineYaml = null) {
  try {
    toast(`Rust 引擎正在构建 ${id}...`);
    const body = inlineYaml ? { yaml: inlineYaml } : {};
    const res = await api(`/api/build/${encodeURIComponent(id)}`, {
      method: "POST",
      body: JSON.stringify(body),
    });
    const r = res.report || {};
    toast(`✓ ${id} 构建完成 (${r.total_frames || 0} 帧, ${r.duration_ms || 0}ms)`);
    await refreshAll();
  } catch (e) {
    toast(`构建 ${id} 失败: ` + e.message, true);
  }
}

/* ==================== BATCH JOB & LOG POLLING ==================== */
function checkRunningBatch(jobs) {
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

async function pollJobsLive() {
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

async function refreshJobsAndLogs() {
  try {
    const [jr, lr] = await Promise.all([api("/api/jobs"), api("/api/logs")]);
    renderJobsFull(jr.jobs || []);
    renderLogsFull(lr.logs || []);
  } catch (e) {
    toast("加载任务日志失败: " + e.message, true);
  }
}

function renderJobsFull(jobs) {
  $("jobsListFull").innerHTML = jobs.length
    ? `<div class="mini-list">${jobs.map(renderJobRowHtml).join("")}</div>`
    : `<div class="muted">暂无构建任务记录</div>`;
}

function renderLogsFull(logs) {
  const lvl = $("logLevelFilter").value;
  const filtered = lvl === "ALL" ? logs : logs.filter((l) => l.level === lvl);
  $("logsBoxFull").innerHTML = filtered.map(renderLogLineHtml).join("");
}

/* ==================== WEB CUI TERMINAL ==================== */
function appendTerm(cls, text) {
  const div = document.createElement("div");
  div.className = cls;
  div.textContent = text;
  $("termOutput").appendChild(div);
  $("termOutput").scrollTop = $("termOutput").scrollHeight;
}

async function runTermCommand(cmd) {
  const trimmed = (cmd || "").trim();
  if (!trimmed) return;
  state.termHistory.unshift(trimmed);
  state.termHistIdx = -1;
  appendTerm("term-cmd", `${$("termPrompt").textContent} ${trimmed}`);
  try {
    const res = await fetch("/api/cui", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ command: trimmed, active_id: state.termActiveId }),
    }).then((r) => r.json());
    if (res.active_id) {
      state.termActiveId = res.active_id;
      $("termPrompt").textContent = `xianforge[${res.active_id}]>`;
    }
    appendTerm(res.ok ? "term-ok" : "term-err", res.output || "(ok)");
    if (res.ok && /^(new|clone|delete|build|batch|save|dye|set)/.test(trimmed)) {
      refreshAll();
    }
  } catch (e) {
    appendTerm("term-err", "请求失败: " + e.message);
  }
}

/* ==================== MODALS (NEW / CLONE) ==================== */
function populateTemplateDropdown() {
  const opts = (state.overview && state.overview.options) || {};
  const cat = $("newCat").value;
  const map = {
    character: opts.hair_styles || ["high_ponytail", "twin_buns", "dragon_crown"],
    npc: opts.hair_styles || ["taoist_bun", "merchant_cap", "warrior_knot"],
    creature: opts.creature_archetypes || ["paopao", "linghu", "turtle", "dragon_baby", "golem"],
    item: opts.item_types || ["gourd", "sword", "chest", "ingot", "crystal", "pendant", "donghuang_bell"],
    scene: opts.scene_types || ["pavilion", "peach_tree", "lantern_post", "portal", "stall", "tile_ground"],
    vfx: opts.vfx_types || ["fire_lotus", "sword_rain", "heal_aura", "seal_talisman", "lightning_strike"],
  };
  $("newTemplate").innerHTML = (map[cat] || []).map((v) => `<option value="${v}">${v}</option>`).join("");
}

/* ==================== EVENT WIRING ==================== */
function bindEvents() {
  document.querySelectorAll(".nav-item").forEach((b) =>
    b.addEventListener("click", () => switchTab(b.dataset.tab))
  );
  document.querySelectorAll("[data-jump]").forEach((b) =>
    b.addEventListener("click", () => switchTab(b.dataset.jump))
  );
  document.querySelectorAll("[data-close]").forEach((b) =>
    b.addEventListener("click", () => $(b.dataset.close).classList.add("hidden"))
  );

  // Topbar actions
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
        toast(`✓ 全模质检 100% 通过！视觉 ${res.visual_passed}/${res.visual_total} · 音频 ${res.audio_passed}/${res.audio_total} · 地图 ${res.map_passed || 0}/${res.map_total || 0} (${res.duration_ms}ms)`);
      } else {
        toast(`⚠ 质检发现异常：视觉 ${res.visual_passed}/${res.visual_total} · 音频 ${res.audio_passed}/${res.audio_total} · 地图 ${res.map_passed || 0}/${res.map_total || 0}`, true);
      }
    } catch (e) {
      toast("质检失败: " + e.message, true);
    }
  });

  $("btnExportPackTop").addEventListener("click", async () => {
    try {
      toast("📦 正在按《仙盟问道》game-client 契约打包资产并生成 SHA256SUMS...");
      const res = await api("/api/export-pack", {
        method: "POST",
        body: JSON.stringify({ target: "game-client", include_3d: false }),
      });
      const s = res.summary || {};
      toast(`✓ 已导出 ${s.visual_count || 0} 视觉 + ${s.audio_count || 0} 音频资产 (${s.copied_files || 0} 文件) -> ${s.out_dir}`);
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

  // New Asset Wizard
  const openNew = () => {
    populateTemplateDropdown();
    $("newId").value = "";
    $("newName").value = "";
    $("modalNew").classList.remove("hidden");
  };
  $("btnNewAssetTop").addEventListener("click", openNew);
  $("btnNewAssetList").addEventListener("click", openNew);
  $("newCat").addEventListener("change", populateTemplateDropdown);

  $("btnConfirmNew").addEventListener("click", async () => {
    const id = $("newId").value.trim();
    const name = $("newName").value.trim() || id;
    if (!id) return toast("请输入合法的资产 ID（字母/数字/下划线）", true);
    try {
      const res = await api("/api/asset", {
        method: "POST",
        body: JSON.stringify({
          id,
          name,
          category: $("newCat").value,
          template: $("newTemplate").value,
          dye: $("newDye").value,
          build_now: $("newBuildNow").checked,
        }),
      });
      $("modalNew").classList.add("hidden");
      toast(`✓ 已创建资产 ${res.id}`);
      await refreshAll();
      switchTab("workbench");
      await loadWorkbenchAsset(res.id);
    } catch (e) {
      toast("创建失败: " + e.message, true);
    }
  });

  // Assets table category filter & actions
  $("assetsCatPills").addEventListener("click", (e) => {
    const b = e.target.closest(".cat-pill");
    if (!b) return;
    state.assetsCat = b.dataset.cat;
    $("assetsCatPills").querySelectorAll(".cat-pill").forEach((x) => x.classList.toggle("active", x === b));
    renderAssetsTable();
  });
  $("assetsSearch").addEventListener("input", renderAssetsTable);

  $("assetsTableBody").addEventListener("click", async (e) => {
    const btn = e.target.closest("[data-act]");
    if (!btn) return;
    const { act, id } = btn.dataset;
    if (act === "wb") {
      switchTab("workbench");
      loadWorkbenchAsset(id);
    } else if (act === "build") {
      buildSingleAsset(id);
    } else if (act === "clone") {
      const a = state.assets.find((x) => x.id === id);
      state.cloneSrcId = id;
      $("cloneSourceLabel").textContent = `源蓝图: ${a ? a.name : id} (${id})`;
      $("cloneId").value = `${id}_var`;
      $("cloneName").value = a ? `${a.name}·新配色` : `${id}_var`;
      $("modalClone").classList.remove("hidden");
    } else if (act === "del") {
      if (!confirm(`确定删除蓝图 '${id}' 及其构建产物吗？`)) return;
      try {
        await api(`/api/asset/${encodeURIComponent(id)}`, { method: "DELETE" });
        toast(`已删除 ${id}`);
        refreshAll();
      } catch (err) {
        toast("删除失败: " + err.message, true);
      }
    }
  });

  $("btnConfirmClone").addEventListener("click", async () => {
    const id = $("cloneId").value.trim();
    if (!id || !state.cloneSrcId) return;
    try {
      await api(`/api/clone/${encodeURIComponent(state.cloneSrcId)}`, {
        method: "POST",
        body: JSON.stringify({
          id,
          name: $("cloneName").value.trim(),
          dye: $("cloneDye").value,
          build_now: true,
        }),
      });
      $("modalClone").classList.add("hidden");
      toast(`✓ 已派生并构建 ${id}`);
      await refreshAll();
    } catch (e) {
      toast("派生失败: " + e.message, true);
    }
  });

  // Gallery filter & inspector lightbox
  $("galleryCatPills").addEventListener("click", (e) => {
    const b = e.target.closest(".cat-pill");
    if (!b) return;
    state.galleryCat = b.dataset.cat;
    $("galleryCatPills").querySelectorAll(".cat-pill").forEach((x) => x.classList.toggle("active", x === b));
    renderGallery();
  });
  $("gallerySearch").addEventListener("input", renderGallery);
  $("galleryGrid").addEventListener("click", (e) => {
    const card = e.target.closest("[data-inspect]");
    if (card) openInspector(card.dataset.inspect);
  });

  $("inspAnimTabs").addEventListener("click", (e) => {
    const b = e.target.closest("[data-insp-anim]");
    if (!b || !state.inspAsset) return;
    $("inspAnimTabs").querySelectorAll("button").forEach((x) => {
      x.classList.toggle("primary", x === b);
      x.classList.toggle("secondary", x !== b);
    });
    $("inspMainGif").src = `/dist/${state.inspAsset.id}/preview_${b.dataset.inspAnim}.gif?t=${state.cacheBust}`;
  });
  $("inspSheetSelect").addEventListener("change", () => {
    $("inspSheetImg").src = `${$("inspSheetSelect").value}?t=${state.cacheBust}`;
  });
  document.querySelectorAll(".bg-sw").forEach((b) =>
    b.addEventListener("click", () => {
      const w = $("inspSheetWrap");
      w.className = "sheet-viewport bg-" + b.dataset.bg;
    })
  );
  $("inspOpenWb").addEventListener("click", () => {
    if (!state.inspAsset) return;
    $("modalInspect").classList.add("hidden");
    switchTab("workbench");
    loadWorkbenchAsset(state.inspAsset.id);
  });

  // Workbench interactions
  $("wbSearch").addEventListener("input", renderWorkbenchList);
  $("wbAssetList").addEventListener("click", (e) => {
    const b = e.target.closest("[data-wb-id]");
    if (b) loadWorkbenchAsset(b.dataset.wbId);
  });
  $("wbCompass").addEventListener("click", (e) => {
    const b = e.target.closest("[data-yaw]");
    if (!b || !state.wbEngine) return;
    state.wbEngine.yawDeg = Number(b.dataset.yaw);
    $("wbCompass").querySelectorAll("button").forEach((x) => x.classList.toggle("active", x === b));
  });
  $("wbBtnOrtho").addEventListener("click", () => {
    if (!state.wbEngine) return;
    state.wbEngine.orthoMode = !state.wbEngine.orthoMode;
    $("wbBtnOrtho").textContent = state.wbEngine.orthoMode ? "2.5D 正交锁" : "3D 透视自由";
  });
  $("wbBtnGrid").addEventListener("click", () => {
    if (state.wbEngine) state.wbEngine.showGrid = !state.wbEngine.showGrid;
  });
  $("wbBtnOutline").addEventListener("click", () => {
    if (state.wbEngine) state.wbEngine.showOutline = !state.wbEngine.showOutline;
  });
  $("wbAnimSelect").addEventListener("change", () => {
    if (state.wbEngine) {
      state.wbEngine.animName = $("wbAnimSelect").value;
      state.wbEngine.frameIdx = 0;
    }
  });
  $("wbBtnPlay").addEventListener("click", () => {
    if (!state.wbEngine) return;
    state.wbEngine.playing = !state.wbEngine.playing;
    $("wbBtnPlay").textContent = state.wbEngine.playing ? "⏸ 暂停" : "▶ 播放";
  });
  $("wbFrameRange").addEventListener("input", () => {
    if (!state.wbEngine) return;
    state.wbEngine.playing = false;
    $("wbBtnPlay").textContent = "▶ 播放";
    state.wbEngine.frameIdx = Number($("wbFrameRange").value);
  });
  $("wbDyeSwatches").addEventListener("click", async (e) => {
    const b = e.target.closest("[data-dye]");
    if (!b || !state.wbAssetId) return;
    try {
      const res = await api(`/api/dye/${encodeURIComponent(state.wbAssetId)}`, {
        method: "POST",
        body: JSON.stringify({ preset: b.dataset.dye, save: false }),
      });
      $("wbYamlEditor").value = res.yaml || $("wbYamlEditor").value;
      applyCompiledIR(res.ir);
      $("wbStatus").textContent = `🎨 已实时预览染色方案: ${b.dataset.dye}（点击保存写入磁盘）`;
    } catch (err) {
      toast("染色失败: " + err.message, true);
    }
  });

  $("wbBtnCompile").addEventListener("click", compileWorkbenchYaml);
  $("wbBtnSave").addEventListener("click", saveWorkbenchYaml);

  // Direct Model Editor Tabs & Sliders
  $("wbRightTabs").addEventListener("click", (e) => {
    const b = e.target.closest("[data-rtab]");
    if (b) switchWorkbenchRightTab(b.dataset.rtab);
  });
  $("edModeBar").addEventListener("click", (e) => {
    const b = e.target.closest("[data-mode]");
    if (b) setEditorMode(b.dataset.mode);
  });
  $("edSearch").addEventListener("input", renderEditorTargetList);
  $("edTargetList").addEventListener("click", (e) => {
    const b = e.target.closest("[data-ed-target]");
    if (b) selectEditTarget(b.dataset.edTarget);
  });

  $("slUniform").addEventListener("input", () => {
    const u = Number($("slUniform").value);
    $("valUniform").textContent = `${u.toFixed(2)}x`;
    $("slSx").value = u.toFixed(2); $("valSx").textContent = u.toFixed(2);
    $("slSy").value = u.toFixed(2); $("valSy").textContent = u.toFixed(2);
    $("slSz").value = u.toFixed(2); $("valSz").textContent = u.toFixed(2);
    pushSliderEditNow();
  });

  for (const [sid, vid, fmt] of [
    ["slSx", "valSx", (v) => v.toFixed(2)],
    ["slSy", "valSy", (v) => v.toFixed(2)],
    ["slSz", "valSz", (v) => v.toFixed(2)],
    ["slPx", "valPx", (v) => v.toFixed(2)],
    ["slPy", "valPy", (v) => v.toFixed(2)],
    ["slPz", "valPz", (v) => v.toFixed(2)],
    ["slRx", "valRx", (v) => `${Math.round(v)}°`],
    ["slRy", "valRy", (v) => `${Math.round(v)}°`],
    ["slRz", "valRz", (v) => `${Math.round(v)}°`],
  ]) {
    $(sid).addEventListener("input", () => {
      $(vid).textContent = fmt(Number($(sid).value));
      if (sid.startsWith("slS")) {
        const avg = (Number($("slSx").value) + Number($("slSy").value) + Number($("slSz").value)) / 3;
        $("slUniform").value = avg.toFixed(2);
        $("valUniform").textContent = `${avg.toFixed(2)}x`;
      }
      pushSliderEditNow();
    });
  }

  $("edColor").addEventListener("input", () => {
    if (!state.edSelected || state.edMode !== "part") return;
    state.edColorCustom = $("edColor").value;
    pushSliderEditNow();
  });
  $("edClearColor").addEventListener("click", () => {
    if (!state.edSelected || state.edMode !== "part") return;
    state.edColorCustom = null;
    pushSliderEditNow();
  });
  $("edToggleHide").addEventListener("click", () => {
    if (!state.edSelected || state.edMode !== "part") return;
    state.edHidden = !state.edHidden;
    $("edToggleHide").textContent = state.edHidden ? "👁 显示" : "👁 隐藏";
    pushSliderEditNow();
  });
  $("edResetOne").addEventListener("click", () => {
    if (!state.edSelected) return;
    const mirror = $("edMirror").checked;
    setSliderVals(1, [1, 1, 1], [0, 0, 0], [0, 0, 0]);
    state.edColorCustom = null;
    state.edHidden = false;
    $("edToggleHide").textContent = "👁 隐藏";
    if (state.edMode === "bone") {
      scheduleModelMutate({ action: "reset_bone_edit", bone: state.edSelected });
    } else {
      scheduleModelMutate({ action: "reset_part_edit", part: state.edSelected, mirror });
    }
  });
  $("edResetAll").addEventListener("click", () => {
    setSliderVals(1, [1, 1, 1], [0, 0, 0], [0, 0, 0]);
    state.edColorCustom = null;
    state.edHidden = false;
    scheduleModelMutate({ action: "reset_all_edits" });
    toast("已清空全部部位/骨骼微调");
  });

  $("btnAddExtraPart").addEventListener("click", async () => {
    const name = ($("exName").value || "custom_part").trim().replace(/[^a-zA-Z0-9_-]/g, "_");
    const primitive = $("exPrim").value;
    const bone = $("exBone").value || "root";
    const color = $("exColor").value;
    const glow = $("exGlow").checked;
    const spec = {
      name,
      bone,
      primitive,
      pos: [0.0, 0.24, -0.14],
      color,
      material: glow
        ? { shader: "vfx", emissive: 0.85, unlit: true, outline: false }
        : { shader: "jade", metallic: 0.25, roughness: 0.25 },
    };
    try {
      if (prim === "lathe") {
        spec.params = { profile: state.lathePts.map(([r, y]) => [Number(r.toFixed(3)), Number(y.toFixed(3))]) };
      }
      const res = await api("/api/mutate", {
        method: "POST",
        body: JSON.stringify({ yaml: $("wbYamlEditor").value, action: "add_extra_part", spec }),
      });
      $("wbYamlEditor").value = res.yaml;
      pushUndoSnapshot(res.yaml);
      state.wbBp = res.blueprint;
      applyCompiledIR(res.ir, false);
      setEditorMode("part");
      selectEditTarget(name);
      toast(`✓ 已添加 3D 积木 '${name}'，可直接用滑块调整位置和大小！`);
    } catch (e) {
      toast("添加失败: " + e.message, true);
    }
  });

  $("edExtraList").addEventListener("click", async (e) => {
    const editBtn = e.target.closest("[data-ex-edit]");
    if (editBtn) {
      setEditorMode("part");
      selectEditTarget(editBtn.dataset.exEdit);
      return;
    }
    const delBtn = e.target.closest("[data-ex-del]");
    if (delBtn) {
      try {
        const res = await api("/api/mutate", {
          method: "POST",
          body: JSON.stringify({ yaml: $("wbYamlEditor").value, action: "remove_extra_part", name: delBtn.dataset.exDel }),
        });
        $("wbYamlEditor").value = res.yaml;
        state.wbBp = res.blueprint;
        applyCompiledIR(res.ir, false);
        renderExtraPartsList();
        toast(`已移除自定义积木 ${delBtn.dataset.exDel}`);
      } catch (err) {
        toast("移除失败: " + err.message, true);
      }
    }
  });
  $("wbBtnBuild").addEventListener("click", () => {
    if (state.wbAssetId) buildSingleAsset(state.wbAssetId, $("wbYamlEditor").value);
  });
  $("wbBtnExportWebGL").addEventListener("click", () => {
    if (!state.wbEngine) return;
    const url = state.wbEngine.exportWebGLSpriteSheet(128, 4);
    if (!url) return;
    const a = document.createElement("a");
    a.href = url;
    a.download = `${state.wbAssetId || "asset"}_webgl_sheet.png`;
    a.click();
  });

  $("wbYamlEditor").addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
      e.preventDefault();
      compileWorkbenchYaml();
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
      e.preventDefault();
      saveWorkbenchYaml();
    }
  });

  const execWbCui = async () => {
    const cmd = $("wbCuiInput").value.trim();
    if (!cmd) return;
    try {
      const res = await fetch("/api/cui", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ command: cmd, active_id: state.wbAssetId, yaml: $("wbYamlEditor").value }),
      }).then((r) => r.json());
      $("wbStatus").textContent = res.output || "";
      if (res.yaml) $("wbYamlEditor").value = res.yaml;
      if (res.ir) applyCompiledIR(res.ir);
      $("wbCuiInput").value = "";
    } catch (e) {
      toast("CUI 执行失败: " + e.message, true);
    }
  };
  $("wbCuiRun").addEventListener("click", execWbCui);
  $("wbCuiInput").addEventListener("keydown", (e) => {
    if (e.key === "Enter") execWbCui();
  });

  // Web CUI Terminal
  $("btnTermClear").addEventListener("click", () => {
    $("termOutput").innerHTML = "";
  });
  $("termQuickChips").addEventListener("click", (e) => {
    const c = e.target.closest("[data-cmd]");
    if (c) runTermCommand(c.dataset.cmd);
  });
  $("termSend").addEventListener("click", () => {
    const v = $("termInput").value;
    $("termInput").value = "";
    runTermCommand(v);
  });
  $("termInput").addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      const v = $("termInput").value;
      $("termInput").value = "";
      runTermCommand(v);
    } else if (e.key === "ArrowUp") {
      if (state.termHistory.length && state.termHistIdx + 1 < state.termHistory.length) {
        state.termHistIdx++;
        $("termInput").value = state.termHistory[state.termHistIdx];
      }
      e.preventDefault();
    } else if (e.key === "ArrowDown") {
      if (state.termHistIdx > 0) {
        state.termHistIdx--;
        $("termInput").value = state.termHistory[state.termHistIdx];
      } else {
        state.termHistIdx = -1;
        $("termInput").value = "";
      }
      e.preventDefault();
    }
  });

  bindAudioEvents();
  bindAuthoringUpgrades();
  bindMapEditorEvents();
}

// =========================================================================
// INTERACTIVE 2.5D ISOMETRIC & WALKABILITY GRID MAP EDITOR
// =========================================================================

const DEFAULT_TERRAINS = [
  { id: 0, key: "void", label: "虚空/边界", default_walkable: 0, color: "#111827", border: "#1F2937" },
  { id: 1, key: "flagstone", label: "青石仙砖", default_walkable: 1, color: "#7B8794", border: "#9AA5B1" },
  { id: 2, key: "grass_jade", label: "翠苔草玉", default_walkable: 1, color: "#388E67", border: "#52B788" },
  { id: 3, key: "longgong_sea", label: "沧海玉晶", default_walkable: 1, color: "#0B84B8", border: "#38BDF8" },
  { id: 4, key: "kunlun_frost", label: "霜雪玄冰", default_walkable: 1, color: "#7CB5EC", border: "#DBEAFE" },
  { id: 5, key: "volcanic_obsidian", label: "黑曜战纹", default_walkable: 1, color: "#3B4252", border: "#64748B" },
  { id: 6, key: "water", label: "灵泉水域", default_walkable: 0, color: "#0E7490", border: "#22D3EE" },
  { id: 7, key: "cliff", label: "峻崖峭壁", default_walkable: 0, color: "#4B3E35", border: "#786254" },
];

function getTerrainInfo(id) {
  const list = state.mapTerrains.length ? state.mapTerrains : DEFAULT_TERRAINS;
  return list.find((t) => t.id === id) || list[0];
}

function getMapSprite(assetId) {
  if (state.mapSpriteCache[assetId]) return state.mapSpriteCache[assetId];
  const img = new Image();
  img.onload = () => drawMapCanvas();
  img.src = `/dist/${assetId}/preview.png`;
  state.mapSpriteCache[assetId] = img;
  return img;
}

async function initMapEditorIfNeeded() {
  renderMapTerrainPalette();
  renderMapPropPicker();
  if (!state.mapList.length) {
    await loadMapsCatalog();
  } else {
    renderMapList();
    if (!state.mapActive && state.mapList.length) {
      await loadMapDetail(state.mapList[0].id);
    } else {
      requestAnimationFrame(() => drawMapCanvas());
    }
  }
}

async function loadMapsCatalog() {
  try {
    const res = await api("/api/maps");
    state.mapList = res.maps || [];
    state.mapTerrains = res.terrains || DEFAULT_TERRAINS;
    renderMapList();
    renderMapTerrainPalette();
    renderMapPropPicker();
    if (!state.mapActive && state.mapList.length) {
      await loadMapDetail(state.mapList[0].id);
    }
  } catch (e) {
    toast("加载地图列表失败: " + e.message, true);
  }
}

function renderMapList() {
  const el = $("mapList");
  if (!el) return;
  el.innerHTML = state.mapList
    .map((m) => {
      const act = state.mapActive && state.mapActive.id === m.id ? "active" : "";
      const zCol = m.zone_type === "safe" ? "#34d399" : "#f87171";
      const zLbl = m.zone_type === "safe" ? "安全" : m.zone_type === "pvp" ? "PVP" : "帮战";
      return `<button class="wb-item ${act}" data-map-id="${m.id}">
        <span style="font-size:10px;font-weight:700;color:${zCol};min-width:26px;">${zLbl}</span>
        <span style="flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${m.name}</span>
        <span class="muted" style="font-size:10px;">${m.width}×${m.height}</span>
      </button>`;
    })
    .join("");
}

function renderMapTerrainPalette() {
  const el = $("mapTerrainGrid");
  if (!el) return;
  const list = state.mapTerrains.length ? state.mapTerrains : DEFAULT_TERRAINS;
  el.innerHTML = list
    .map((t) => {
      const act = t.id === state.mapTerrainId ? "active" : "";
      const wMark = t.default_walkable ? "🟢" : "🔴";
      return `<button class="map-terrain-btn ${act}" data-tid="${t.id}">
        <span class="map-sw" style="background:${t.color};border-color:${t.border};"></span>
        <span style="flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${t.label}</span>
        <span style="font-size:9px;">${wMark}</span>
      </button>`;
    })
    .join("");
}

function renderMapPropPicker() {
  const el = $("mapPropPicker");
  if (!el) return;
  const candidates = (state.assets || []).filter(
    (a) => (a.category === "scene" && !a.id.startsWith("scene_tile_")) || a.category === "npc"
  );
  el.innerHTML = candidates
    .map((a) => {
      const act = a.id === state.mapPropAssetId ? "active" : "";
      return `<button class="map-prop-card ${act}" data-prop-id="${a.id}" title="${a.name} (${a.id})">
        <img src="/dist/${a.id}/preview.png" alt="${a.name}" loading="lazy">
        <span style="max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${a.name}</span>
      </button>`;
    })
    .join("");
}

function cloneMapObj(m) {
  return JSON.parse(JSON.stringify(m));
}

function pushMapUndo() {
  if (!state.mapActive) return;
  state.mapUndo.push(cloneMapObj(state.mapActive));
  if (state.mapUndo.length > 40) state.mapUndo.shift();
  state.mapRedo = [];
}

function applyLoadedMap(m, conn) {
  state.mapActive = cloneMapObj(m);
  state.mapUndo = [cloneMapObj(m)];
  state.mapRedo = [];
  state.mapPathStart = null;
  state.mapPathCells = [];
  state.mapPanX = 0;
  state.mapPanY = 0;
  state.mapZoom = 1.0;

  $("mapTitle").textContent = `${m.name} (${m.id})`;
  $("mapPropName").value = m.name || "";
  $("mapPropZone").value = m.zone_type || "safe";
  $("mapPropBgm").value = m.bgm || "bgm_changan_city";
  $("mapExportLinks").innerHTML = `
    <a class="chip" href="/dist/maps/${m.id}/map.json" target="_blank">map.json ↗</a>
    <a class="chip" href="/dist/maps/${m.id}/preview.png" target="_blank">2.5D预览图 ↗</a>
    <a class="chip" href="/dist/maps/${m.id}/collision.png" target="_blank">可走/不可走图 ↗</a>
  `;
  updateMapStatsUI(conn);
  renderMapList();
  requestAnimationFrame(() => drawMapCanvas());
}

async function loadMapDetail(id) {
  try {
    const res = await api(`/api/map/${encodeURIComponent(id)}`);
    if (res.terrains) state.mapTerrains = res.terrains;
    applyLoadedMap(res.map, res.connectivity);
    $("mapHoverStatus").textContent = `已加载地图 ${id} (${res.map.width}×${res.map.height}) — 直接在画布上左键拖动绘制可走/不可走格子`;
  } catch (e) {
    toast("加载地图失败: " + e.message, true);
  }
}

function computeLocalMapStats(m) {
  let walk = 0;
  const total = m.width * m.height;
  for (let y = 0; y < m.height; y++) {
    for (let x = 0; x < m.width; x++) {
      if (m.walkable[y]?.[x]) walk++;
    }
  }
  const blocked = total - walk;
  const pct = total ? ((walk / total) * 100).toFixed(1) : "0.0";
  return { total, walk, blocked, pct };
}

function updateMapStatsUI(conn = null) {
  const m = state.mapActive;
  if (!m) return;
  const s = computeLocalMapStats(m);
  $("mapStats").textContent = `${m.width}×${m.height} 格 · 🟢 可走 ${s.walk} (${s.pct}%) · 🔴 不可走 ${s.blocked} · 物件 ${m.props.length}`;
  const isl = conn?.islands != null ? ` · 连通区域: ${conn.islands}` : "";
  const errs = conn?.errors?.length
    ? `<div style="color:#f87171;margin-top:4px;">⚠ ${conn.errors.join("；")}</div>`
    : `<div style="color:#34d399;margin-top:4px;">✓ 出生点与传送阵均位于可走格且连通</div>`;
  $("mapConnBox").innerHTML = `
    <div><strong>格子统计：</strong>总计 ${s.total} 格${isl}</div>
    <div>🟢 可走格: <strong>${s.walk}</strong> (${s.pct}%) &nbsp;|&nbsp; 🔴 不可走: <strong>${s.blocked}</strong></div>
    <div>🏛 物件: ${m.props.length} &nbsp;|&nbsp; 📍 标记点: ${m.markers.length}</div>
    ${errs}
  `;
}

function getMapGeom(canvas, m) {
  const w = canvas.width;
  const h = canvas.height;
  if (state.mapViewIso) {
    const baseHw = Math.max(14, Math.min(34, Math.floor((w * 0.44) / Math.max(1, (m.width + m.height) * 0.52))));
    const hw = baseHw * state.mapZoom;
    const hh = hw * 0.5;
    const ox = w * 0.5 + (m.height - m.width) * hw * 0.5 + state.mapPanX;
    const oy = h * 0.5 - (m.width + m.height) * hh * 0.5 + 16 + state.mapPanY;
    return { iso: true, hw, hh, ox, oy };
  } else {
    const cell = Math.max(14, Math.min(40, Math.floor(Math.min((w - 60) / m.width, (h - 60) / m.height)))) * state.mapZoom;
    const ox = (w - m.width * cell) * 0.5 + state.mapPanX;
    const oy = (h - m.height * cell) * 0.5 + state.mapPanY;
    return { iso: false, cell, ox, oy };
  }
}

function gridToScreen(gx, gy, g) {
  if (g.iso) {
    return [g.ox + (gx - gy) * g.hw, g.oy + (gx + gy) * g.hh];
  }
  return [g.ox + (gx + 0.5) * g.cell, g.oy + (gy + 0.5) * g.cell];
}

function screenToGrid(sx, sy, g, m) {
  let gx, gy;
  if (g.iso) {
    const dx = (sx - g.ox) / g.hw;
    const dy = (sy - g.oy) / g.hh;
    gx = Math.round((dx + dy) * 0.5);
    gy = Math.round((dy - dx) * 0.5);
  } else {
    gx = Math.floor((sx - g.ox) / g.cell);
    gy = Math.floor((sy - g.oy) / g.cell);
  }
  if (gx < 0 || gy < 0 || gx >= m.width || gy >= m.height) return null;
  return [gx, gy];
}

function drawMapCanvas() {
  const canvas = $("mapCanvas");
  const m = state.mapActive;
  if (!canvas || !m) return;
  const rect = canvas.getBoundingClientRect();
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const tw = Math.max(300, Math.round(rect.width * dpr));
  const th = Math.max(240, Math.round(rect.height * dpr));
  if (canvas.width !== tw || canvas.height !== th) {
    canvas.width = tw;
    canvas.height = th;
  }
  const ctx = canvas.getContext("2d");
  ctx.clearRect(0, 0, canvas.width, canvas.height);

  const g = getMapGeom(canvas, m);
  const showWalk = $("mapShowWalk")?.checked ?? true;
  const showGrid = $("mapShowGrid")?.checked ?? true;
  const showProps = $("mapShowProps")?.checked ?? true;

  // 1. Draw Terrain + Walkable/Blocked Grid Overlay
  for (let y = 0; y < m.height; y++) {
    for (let x = 0; x < m.width; x++) {
      const tid = m.tiles[y][x];
      const walk = m.walkable[y][x] !== 0;
      const tSpec = getTerrainInfo(tid);
      const [cx, cy] = gridToScreen(x, y, g);

      ctx.beginPath();
      if (g.iso) {
        ctx.moveTo(cx, cy - g.hh);
        ctx.lineTo(cx + g.hw, cy);
        ctx.lineTo(cx, cy + g.hh);
        ctx.lineTo(cx - g.hw, cy);
        ctx.closePath();
      } else {
        ctx.rect(cx - g.cell * 0.5, cy - g.cell * 0.5, g.cell, g.cell);
      }
      ctx.fillStyle = tSpec.color;
      ctx.fill();

      // Subtle checkerboard shade for depth readability
      if ((x + y) % 2 === 1) {
        ctx.fillStyle = "rgba(0,0,0,0.08)";
        ctx.fill();
      }

      // Walkable (Emerald) vs Blocked (Crimson + X cross) overlay!
      if (showWalk) {
        ctx.fillStyle = walk ? "rgba(34, 197, 94, 0.25)" : "rgba(239, 68, 68, 0.44)";
        ctx.fill();
        if (!walk) {
          ctx.strokeStyle = "rgba(254, 202, 202, 0.85)";
          ctx.lineWidth = Math.max(1.2, 1.3 * dpr);
          const rx = g.iso ? g.hw * 0.42 : g.cell * 0.30;
          const ry = g.iso ? g.hh * 0.42 : g.cell * 0.30;
          ctx.beginPath();
          ctx.moveTo(cx - rx, cy - ry); ctx.lineTo(cx + rx, cy + ry);
          ctx.moveTo(cx + rx, cy - ry); ctx.lineTo(cx - rx, cy + ry);
          ctx.stroke();
        }
      }

      if (showGrid) {
        ctx.strokeStyle = showWalk
          ? (walk ? "rgba(134, 239, 172, 0.35)" : "rgba(252, 165, 165, 0.50)")
          : "rgba(255, 255, 255, 0.14)";
        ctx.lineWidth = 1;
        ctx.stroke();
      }
    }
  }

  // 2. Draw A* / BFS Shortest Walkable Path Test Line
  if (state.mapPathCells.length >= 2) {
    ctx.strokeStyle = "#fde047";
    ctx.lineWidth = 4 * dpr;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    state.mapPathCells.forEach(([px, py], i) => {
      const [sx, sy] = gridToScreen(px, py, g);
      if (i === 0) ctx.moveTo(sx, sy); else ctx.lineTo(sx, sy);
    });
    ctx.stroke();
    state.mapPathCells.forEach(([px, py]) => {
      const [sx, sy] = gridToScreen(px, py, g);
      ctx.fillStyle = "#fef9c3";
      ctx.beginPath();
      ctx.arc(sx, sy, 3.2 * dpr, 0, Math.PI * 2);
      ctx.fill();
    });
  } else if (state.mapPathStart) {
    const [sx, sy] = gridToScreen(state.mapPathStart[0], state.mapPathStart[1], g);
    ctx.strokeStyle = "#fde047";
    ctx.lineWidth = 2.5 * dpr;
    ctx.beginPath();
    ctx.arc(sx, sy, 8 * dpr, 0, Math.PI * 2);
    ctx.stroke();
  }

  // 3. Draw Placed 2.5D Props sorted back-to-front by (x + y)
  if (showProps && m.props.length) {
    const sorted = [...m.props].sort((a, b) => (a.x + a.y) - (b.x + b.y) || a.y - b.y);
    for (const p of sorted) {
      const [cx, cy] = gridToScreen(p.x, p.y, g);
      const sp = getMapSprite(p.asset_id);
      const sz = (g.iso ? g.hw * 2.5 : g.cell * 1.45) * (p.scale || 1.0);
      if (sp.complete && sp.naturalWidth > 0) {
        ctx.drawImage(sp, cx - sz * 0.5, cy - sz * 0.80, sz, sz);
      } else {
        ctx.fillStyle = "#eab308";
        ctx.fillRect(cx - 6 * dpr, cy - 12 * dpr, 12 * dpr, 12 * dpr);
      }
    }
  }

  // 4. Draw Markers (Spawn / Portal / NPC / Boss / Guild Flag)
  const mkColors = { spawn: "#facc15", portal: "#38bdf8", npc: "#a78bfa", boss: "#f43f5e", guild_flag: "#fb923c" };
  for (const mk of m.markers || []) {
    const [cx, cy] = gridToScreen(mk.x, mk.y, g);
    const col = mkColors[mk.kind] || "#facc15";
    ctx.fillStyle = col;
    ctx.strokeStyle = "#0b0f1a";
    ctx.lineWidth = 2 * dpr;
    ctx.beginPath();
    ctx.arc(cx, cy, 7 * dpr, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
    if (mk.label) {
      ctx.font = `bold ${Math.round(11 * dpr)}px sans-serif`;
      ctx.textAlign = "center";
      ctx.fillStyle = "rgba(9,13,24,0.82)";
      const tw = ctx.measureText(mk.label).width + 8 * dpr;
      ctx.fillRect(cx - tw * 0.5, cy - 23 * dpr, tw, 14 * dpr);
      ctx.fillStyle = "#fef9c3";
      ctx.fillText(mk.label, cx, cy - 12 * dpr);
    }
  }

  // 5. Hover Cursor Brush Footprint Highlight
  if (state.mapHover) {
    const [hx, hy] = state.mapHover;
    const bsz = (state.mapTool === "walkable" || state.mapTool === "blocked" || state.mapTool === "terrain")
      ? Number($("mapBrushSize")?.value || 1)
      : 1;
    const half = Math.floor(bsz / 2);
    ctx.strokeStyle = "#fde68a";
    ctx.lineWidth = 2.2 * dpr;
    for (let dy = 0; dy < bsz; dy++) {
      for (let dx = 0; dx < bsz; dx++) {
        const cx0 = hx + dx - half;
        const cy0 = hy + dy - half;
        if (cx0 < 0 || cy0 < 0 || cx0 >= m.width || cy0 >= m.height) continue;
        const [cx, cy] = gridToScreen(cx0, cy0, g);
        ctx.beginPath();
        if (g.iso) {
          ctx.moveTo(cx, cy - g.hh);
          ctx.lineTo(cx + g.hw, cy);
          ctx.lineTo(cx, cy + g.hh);
          ctx.lineTo(cx - g.hw, cy);
          ctx.closePath();
        } else {
          ctx.rect(cx - g.cell * 0.5, cy - g.cell * 0.5, g.cell, g.cell);
        }
        ctx.stroke();
      }
    }
  }
}

function applyMapToolAt(gx, gy, isClickStart) {
  const m = state.mapActive;
  if (!m) return;
  const tool = state.mapTool;
  const bsz = Number($("mapBrushSize")?.value || 1);
  const half = Math.floor(bsz / 2);

  if (tool === "walkable" || tool === "blocked" || tool === "terrain") {
    const syncWalk = $("mapSyncWalk")?.checked ?? true;
    const tInfo = getTerrainInfo(state.mapTerrainId);
    for (let dy = 0; dy < bsz; dy++) {
      for (let dx = 0; dx < bsz; dx++) {
        const x = gx + dx - half;
        const y = gy + dy - half;
        if (x < 0 || y < 0 || x >= m.width || y >= m.height) continue;
        if (tool === "walkable") m.walkable[y][x] = 1;
        else if (tool === "blocked") m.walkable[y][x] = 0;
        else if (tool === "terrain") {
          m.tiles[y][x] = state.mapTerrainId;
          if (syncWalk) m.walkable[y][x] = tInfo.default_walkable;
        }
      }
    }
    updateMapStatsUI();
    drawMapCanvas();
    return;
  }

  if (!isClickStart) return;

  if (tool === "fill") {
    const targetT = m.tiles[gy][gx];
    const newT = state.mapTerrainId;
    const syncWalk = $("mapSyncWalk")?.checked ?? true;
    const tInfo = getTerrainInfo(newT);
    if (targetT === newT && !syncWalk) return;
    const seen = Array.from({ length: m.height }, () => Array(m.width).fill(false));
    const q = [[gx, gy]];
    seen[gy][gx] = true;
    while (q.length) {
      const [cx, cy] = q.shift();
      m.tiles[cy][cx] = newT;
      if (syncWalk) m.walkable[cy][cx] = tInfo.default_walkable;
      for (const [nx, ny] of [[cx + 1, cy], [cx - 1, cy], [cx, cy + 1], [cx, cy - 1]]) {
        if (nx >= 0 && ny >= 0 && nx < m.width && ny < m.height && !seen[ny][nx] && m.tiles[ny][nx] === targetT) {
          seen[ny][nx] = true;
          q.push([nx, ny]);
        }
      }
    }
    updateMapStatsUI();
    drawMapCanvas();
  } else if (tool === "prop") {
    const blocks = $("mapPropBlocks")?.checked ?? true;
    const scale = Number($("mapPropScale")?.value || 1.15);
    m.props = m.props.filter((p) => !(p.x === gx && p.y === gy));
    m.props.push({ x: gx, y: gy, asset_id: state.mapPropAssetId, blocks, scale, label: state.mapPropAssetId });
    if (blocks) m.walkable[gy][gx] = 0;
    updateMapStatsUI();
    drawMapCanvas();
  } else if (tool === "marker") {
    const kind = $("mapMarkerKind").value;
    const label = $("mapMarkerLabel").value.trim() || kind;
    m.markers = m.markers.filter((mk) => !(mk.x === gx && mk.y === gy));
    m.markers.push({ x: gx, y: gy, kind, label, target_map: kind === "portal" ? "map_changan_city" : "" });
    if (kind === "spawn" || kind === "portal") m.walkable[gy][gx] = 1;
    updateMapStatsUI();
    drawMapCanvas();
  } else if (tool === "erase") {
    m.props = m.props.filter((p) => !(p.x === gx && p.y === gy));
    m.markers = m.markers.filter((mk) => !(mk.x === gx && mk.y === gy));
    updateMapStatsUI();
    drawMapCanvas();
  } else if (tool === "path") {
    if (!state.mapPathStart) {
      state.mapPathStart = [gx, gy];
      state.mapPathCells = [];
      $("mapHoverStatus").textContent = `🧭 已选起点 (${gx}, ${gy}) — 请再点击目标格子测试可走寻路`;
      drawMapCanvas();
    } else {
      const start = state.mapPathStart;
      state.mapPathStart = null;
      api("/api/map/path", {
        method: "POST",
        body: JSON.stringify({ map: m, start, goal: [gx, gy] }),
      }).then((res) => {
        if (res.reachable) {
          state.mapPathCells = res.path || [];
          $("mapHoverStatus").textContent = `✓ 寻路连通！从 (${start[0]},${start[1]}) → (${gx},${gy}) 共 ${res.steps} 步（已自动绕开所有不可走格子）`;
          toast(`✓ 寻路连通：共 ${res.steps} 步`);
        } else {
          state.mapPathCells = [];
          $("mapHoverStatus").textContent = `✗ 无法到达！(${start[0]},${start[1]}) → (${gx},${gy}) 被不可走格子完全阻断`;
          toast("✗ 两点被不可走格子阻断，无法到达！", true);
        }
        drawMapCanvas();
      }).catch((e) => toast("寻路测试失败: " + e.message, true));
    }
  }
}

async function saveActiveMap() {
  const m = state.mapActive;
  if (!m) return;
  m.name = $("mapPropName").value.trim() || m.name;
  m.zone_type = $("mapPropZone").value;
  m.bgm = $("mapPropBgm").value;
  $("mapHoverStatus").textContent = "⏳ 正在保存地图并由 Rust 渲染 preview.png / collision.png / map.json...";
  try {
    const res = await api(`/api/map/save/${encodeURIComponent(m.id)}`, {
      method: "POST",
      body: JSON.stringify({ map: m }),
    });
    updateMapStatsUI(res.connectivity);
    $("mapHoverStatus").textContent = `✓ 已保存并导出 ${m.id} (${res.report?.duration_ms || 0}ms · 可走 ${res.report?.walkable_cells} / 不可走 ${res.report?.blocked_cells})`;
    toast(`✓ 地图 '${m.name}' 已保存并生成 map.json + 可走碰撞图`);
    loadMapsCatalog();
  } catch (e) {
    toast("保存地图失败: " + e.message, true);
  }
}

function bindMapEditorEvents() {
  $("mapList")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-map-id]");
    if (btn) loadMapDetail(btn.dataset.mapId);
  });
  $("mapTerrainGrid")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-tid]");
    if (!btn) return;
    state.mapTerrainId = Number(btn.dataset.tid);
    state.mapTool = "terrain";
    $("mapToolBar").querySelectorAll(".map-tool").forEach((b) => b.classList.toggle("active", b.dataset.tool === "terrain"));
    renderMapTerrainPalette();
  });
  $("mapPropPicker")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-prop-id]");
    if (!btn) return;
    state.mapPropAssetId = btn.dataset.propId;
    state.mapTool = "prop";
    $("mapToolBar").querySelectorAll(".map-tool").forEach((b) => b.classList.toggle("active", b.dataset.tool === "prop"));
    renderMapPropPicker();
  });
  $("mapToolBar")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-tool]");
    if (!btn) return;
    state.mapTool = btn.dataset.tool;
    $("mapToolBar").querySelectorAll(".map-tool").forEach((b) => b.classList.toggle("active", b === btn));
  });
  ["mapShowWalk", "mapShowGrid", "mapShowProps"].forEach((id) => {
    $(id)?.addEventListener("change", () => drawMapCanvas());
  });
  $("mapBtnViewMode")?.addEventListener("click", () => {
    state.mapViewIso = !state.mapViewIso;
    $("mapBtnViewMode").textContent = state.mapViewIso ? "◇ 2.5D 等距" : "▦ 2D 俯视网格";
    state.mapPanX = 0; state.mapPanY = 0;
    drawMapCanvas();
  });
  $("mapBtnSave")?.addEventListener("click", saveActiveMap);
  $("mapBtnUndo")?.addEventListener("click", () => {
    if (state.mapUndo.length < 2) return toast("没有可撤销的地图操作");
    state.mapRedo.push(state.mapUndo.pop());
    state.mapActive = cloneMapObj(state.mapUndo[state.mapUndo.length - 1]);
    updateMapStatsUI();
    drawMapCanvas();
  });
  $("mapBtnRedo")?.addEventListener("click", () => {
    if (!state.mapRedo.length) return toast("没有可重做的操作");
    const next = state.mapRedo.pop();
    state.mapUndo.push(cloneMapObj(next));
    state.mapActive = cloneMapObj(next);
    updateMapStatsUI();
    drawMapCanvas();
  });
  $("mapBtnAllWalk")?.addEventListener("click", () => {
    if (!state.mapActive) return;
    pushMapUndo();
    for (let y = 0; y < state.mapActive.height; y++)
      for (let x = 0; x < state.mapActive.width; x++)
        state.mapActive.walkable[y][x] = 1;
    updateMapStatsUI();
    drawMapCanvas();
  });
  $("mapBtnBorderBlock")?.addEventListener("click", () => {
    if (!state.mapActive) return;
    pushMapUndo();
    const m = state.mapActive;
    for (let x = 0; x < m.width; x++) {
      m.tiles[0][x] = 7; m.walkable[0][x] = 0;
      m.tiles[m.height - 1][x] = 7; m.walkable[m.height - 1][x] = 0;
    }
    for (let y = 0; y < m.height; y++) {
      m.tiles[y][0] = 7; m.walkable[y][0] = 0;
      m.tiles[y][m.width - 1] = 7; m.walkable[y][m.width - 1] = 0;
    }
    updateMapStatsUI();
    drawMapCanvas();
  });
  $("mapBtnSyncProps")?.addEventListener("click", () => {
    if (!state.mapActive) return;
    pushMapUndo();
    for (const p of state.mapActive.props) {
      if (p.blocks && p.y < state.mapActive.height && p.x < state.mapActive.width) {
        state.mapActive.walkable[p.y][p.x] = 0;
      }
    }
    updateMapStatsUI();
    drawMapCanvas();
    toast("✓ 已将所有阻挡物件所在格子同步设为不可走");
  });
  $("mapBtnClearPath")?.addEventListener("click", () => {
    state.mapPathStart = null;
    state.mapPathCells = [];
    drawMapCanvas();
  });
  $("mapBtnBatch")?.addEventListener("click", async () => {
    try {
      const res = await api("/api/map/batch", { method: "POST" });
      toast(`✓ 已重新导出全部 ${res.count} 张地图包并更新 assets_manifest.json`);
      loadMapsCatalog();
    } catch (e) {
      toast("批量导出失败: " + e.message, true);
    }
  });
  $("mapBtnNew")?.addEventListener("click", () => $("modalNewMap").classList.remove("hidden"));
  $("btnConfirmNewMap")?.addEventListener("click", async () => {
    const id = $("newMapId").value.trim();
    if (!id) return toast("请填写地图 ID", true);
    try {
      const res = await api("/api/map/new", {
        method: "POST",
        body: JSON.stringify({
          id,
          name: $("newMapName").value.trim() || id,
          width: Number($("newMapW").value) || 22,
          height: Number($("newMapH").value) || 16,
          zone_type: $("newMapZone").value,
          base_tile: Number($("newMapBaseTile").value) || 1,
          bgm: $("newMapBgm").value,
        }),
      });
      $("modalNewMap").classList.add("hidden");
      toast(`✓ 已创建新地图 '${res.id}'`);
      await loadMapsCatalog();
      await loadMapDetail(res.id);
    } catch (e) {
      toast("创建地图失败: " + e.message, true);
    }
  });

  // Canvas pointer painting, panning & wheel zooming
  const canvas = $("mapCanvas");
  if (canvas) {
    let painting = false;
    let panning = false;
    let panLastX = 0, panLastY = 0;
    const toCanvasPt = (e) => {
      const rect = canvas.getBoundingClientRect();
      const dpr = canvas.width / Math.max(1, rect.width);
      return [(e.clientX - rect.left) * dpr, (e.clientY - rect.top) * dpr];
    };
    canvas.addEventListener("contextmenu", (e) => e.preventDefault());
    canvas.addEventListener("pointerdown", (e) => {
      if (!state.mapActive) return;
      if (e.button === 2 || e.button === 1 || e.shiftKey) {
        panning = true;
        panLastX = e.clientX; panLastY = e.clientY;
        canvas.setPointerCapture(e.pointerId);
        return;
      }
      const [sx, sy] = toCanvasPt(e);
      const cell = screenToGrid(sx, sy, getMapGeom(canvas, state.mapActive), state.mapActive);
      if (cell) {
        if (state.mapTool !== "path") pushMapUndo();
        painting = true;
        applyMapToolAt(cell[0], cell[1], true);
        canvas.setPointerCapture(e.pointerId);
      }
    });
    canvas.addEventListener("pointermove", (e) => {
      if (!state.mapActive) return;
      if (panning) {
        const dpr = canvas.width / Math.max(1, canvas.getBoundingClientRect().width);
        state.mapPanX += (e.clientX - panLastX) * dpr;
        state.mapPanY += (e.clientY - panLastY) * dpr;
        panLastX = e.clientX; panLastY = e.clientY;
        drawMapCanvas();
        return;
      }
      const [sx, sy] = toCanvasPt(e);
      const cell = screenToGrid(sx, sy, getMapGeom(canvas, state.mapActive), state.mapActive);
      state.mapHover = cell;
      if (cell) {
        const [gx, gy] = cell;
        const t = getTerrainInfo(state.mapActive.tiles[gy][gx]);
        const wStr = state.mapActive.walkable[gy][gx] ? "🟢 可走 (1)" : "🔴 不可走 (0)";
        if (painting) applyMapToolAt(gx, gy, false);
        $("mapHoverStatus").textContent = `坐标 (${gx}, ${gy}) · 地形: ${t.label} · 状态: ${wStr} · 左键拖动连续绘制 / 右键拖动平移`;
      }
      drawMapCanvas();
    });
    canvas.addEventListener("pointerup", () => {
      painting = false;
      panning = false;
    });
    canvas.addEventListener("wheel", (e) => {
      e.preventDefault();
      state.mapZoom = Math.max(0.55, Math.min(2.4, state.mapZoom * (e.deltaY > 0 ? 0.92 : 1.08)));
      drawMapCanvas();
    }, { passive: false });
  }
}

// =========================================================================
// VISUAL AUTHORING UPGRADES: GIZMO, UNDO/REDO, LATHE EDITOR, CHARACTER MAKER & MESH IMPORTER
// =========================================================================

const LATHE_PRESETS = {
  vase: [[0.06, 0.0], [0.11, 0.06], [0.12, 0.14], [0.05, 0.22], [0.08, 0.29], [0.05, 0.32]],
  gourd: [[0.04, 0.0], [0.12, 0.07], [0.11, 0.13], [0.045, 0.17], [0.085, 0.23], [0.05, 0.29], [0.025, 0.33]],
  bell: [[0.14, 0.0], [0.12, 0.05], [0.10, 0.16], [0.09, 0.25], [0.05, 0.29], [0.02, 0.33]],
  crown: [[0.08, 0.0], [0.10, 0.06], [0.12, 0.14], [0.09, 0.20], [0.06, 0.26], [0.02, 0.30]],
};

function drawLatheCanvas() {
  const c = $("latheCanvas");
  if (!c) return;
  const ctx = c.getContext("2d");
  const w = c.width, h = c.height, cx = w * 0.5;
  ctx.clearRect(0, 0, w, h);

  // Axis & grid
  ctx.strokeStyle = "rgba(255,255,255,0.10)";
  ctx.lineWidth = 1;
  for (let gy = 20; gy < h; gy += 30) {
    ctx.beginPath(); ctx.moveTo(0, gy); ctx.lineTo(w, gy); ctx.stroke();
  }
  ctx.strokeStyle = "rgba(216,169,84,0.45)";
  ctx.setLineDash([4, 4]);
  ctx.beginPath(); ctx.moveTo(cx, 8); ctx.lineTo(cx, h - 8); ctx.stroke();
  ctx.setLineDash([]);

  const toXY = (r, y) => [cx + (r / 0.18) * (w * 0.42), h - 14 - (y / 0.36) * (h - 28)];
  const toXYMir = (r, y) => [cx - (r / 0.18) * (w * 0.42), h - 14 - (y / 0.36) * (h - 28)];

  const pts = state.lathePts;
  if (pts.length >= 2) {
    // Shaded silhouette fill
    ctx.fillStyle = "rgba(216, 169, 84, 0.16)";
    ctx.beginPath();
    pts.forEach(([r, y], i) => {
      const [px, py] = toXY(r, y);
      if (i === 0) ctx.moveTo(px, py); else ctx.lineTo(px, py);
    });
    for (let i = pts.length - 1; i >= 0; i--) {
      const [px, py] = toXYMir(pts[i][0], pts[i][1]);
      ctx.lineTo(px, py);
    }
    ctx.closePath();
    ctx.fill();

    // Right editable curve + Left mirrored preview
    ctx.strokeStyle = "#eab308";
    ctx.lineWidth = 2;
    ctx.beginPath();
    pts.forEach(([r, y], i) => {
      const [px, py] = toXY(r, y);
      if (i === 0) ctx.moveTo(px, py); else ctx.lineTo(px, py);
    });
    ctx.stroke();

    ctx.strokeStyle = "rgba(56, 189, 248, 0.55)";
    ctx.beginPath();
    pts.forEach(([r, y], i) => {
      const [px, py] = toXYMir(r, y);
      if (i === 0) ctx.moveTo(px, py); else ctx.lineTo(px, py);
    });
    ctx.stroke();
  }

  pts.forEach(([r, y]) => {
    const [px, py] = toXY(r, y);
    ctx.fillStyle = "#fde68a";
    ctx.beginPath();
    ctx.arc(px, py, 5, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = "#0b0f1a";
    ctx.lineWidth = 1.5;
    ctx.stroke();
  });
}

function populateMakerDropdowns() {
  const opts = (state.overview && state.overview.options) || {};
  const fill = (id, list) => {
    const el = $(id);
    if (!el || !list) return;
    el.innerHTML = list.map((v) => `<option value="${v}">${v}</option>`).join("");
  };
  fill("mkHair", opts.hair_styles || ["high_ponytail", "twin_buns", "dragon_crown", "taoist_bun", "merchant_cap", "warrior_knot"]);
  fill("mkEye", opts.eye_styles || ["heroic", "cute", "wise"]);
  fill("mkBrow", opts.brow_styles || ["heroic", "gentle", "stern", "elder"]);
  fill("mkMouth", opts.mouth_styles || ["smile", "determined", "calm", "hidden"]);
  fill("mkBeard", opts.beards || ["none", "long_beard", "short_beard", "mustache"]);
  fill("mkOutfit", opts.outfit_styles || ["warrior", "robe", "fairy", "dragon", "elder", "merchant", "apron"]);
  fill("mkBack", opts.back_accessories || ["ribbons", "cape", "halo", "sword_sheath", "none"]);
  fill("mkWeapon", opts.weapons || ["sword", "spear", "fan", "staff", "saber", "chakram", "bow", "hammer", "whisk", "none"]);
}

function syncCharacterMakerFromBlueprint() {
  populateMakerDropdowns();
  const bp = state.wbBp || {};
  const isHumanoid = bp.category === "character" || bp.category === "npc";
  if ($("mkHint")) {
    $("mkHint").textContent = isHumanoid
      ? `正在可视化捏脸/换装: ${bp.name || bp.id}（无需手写 YAML，点击应用即刻重绘 3D 骨架）`
      : `当前资产类别为 '${bp.category || "--"}'（捏脸换装仅对 character / npc 生效）`;
  }
  const app = bp.appearance || {};
  const out = bp.outfit || {};
  const wpn = bp.weapon || {};
  const pal = bp.palette || {};
  const pr = bp.proportions || {};
  const setSel = (id, v) => { if ($(id) && v != null) $(id).value = v; };
  setSel("mkHair", app.hair_style || "high_ponytail");
  setSel("mkEye", app.eye_style || "heroic");
  setSel("mkBrow", app.brow_style || "heroic");
  setSel("mkMouth", app.mouth_style || "smile");
  setSel("mkBeard", app.beard || "none");
  setSel("mkOutfit", out.style || "warrior");
  setSel("mkBack", out.back_accessory || "none");
  setSel("mkWeapon", wpn.type || "sword");
  if ($("mkPauldrons")) $("mkPauldrons").checked = Boolean(out.pauldrons);
  if ($("mkSleeves")) $("mkSleeves").checked = Boolean(out.wide_sleeves);
  const setCol = (id, v) => { if ($(id) && /^#[0-9a-fA-F]{6}$/.test(v || "")) $(id).value = v; };
  setCol("mkColSkin", pal.skin);
  setCol("mkColHair", pal.hair);
  setCol("mkColEye", pal.eye);
  setCol("mkColPrimary", pal.primary);
  setCol("mkColAccent", pal.accent);
  const setPr = (sl, vl, v) => {
    const n = Number(v ?? 1.0);
    if ($(sl)) $(sl).value = n.toFixed(2);
    if ($(vl)) $(vl).textContent = n.toFixed(2);
  };
  setPr("mkPropHead", "mkValHead", pr.head_scale);
  setPr("mkPropTorso", "mkValTorso", pr.torso_height);
  setPr("mkPropShoulder", "mkValShoulder", pr.shoulder_width);
  setPr("mkPropWaist", "mkValWaist", pr.waist_width);
  setPr("mkPropLeg", "mkValLeg", pr.leg_length);
}

async function applyCharacterMaker() {
  const fields = {
    "appearance.hair_style": $("mkHair").value,
    "appearance.eye_style": $("mkEye").value,
    "appearance.brow_style": $("mkBrow").value,
    "appearance.mouth_style": $("mkMouth").value,
    "appearance.beard": $("mkBeard").value,
    "outfit.style": $("mkOutfit").value,
    "outfit.pauldrons": $("mkPauldrons").checked,
    "outfit.wide_sleeves": $("mkSleeves").checked,
    "outfit.back_accessory": $("mkBack").value,
    "weapon.type": $("mkWeapon").value,
    "palette.skin": $("mkColSkin").value,
    "palette.hair": $("mkColHair").value,
    "palette.eye": $("mkColEye").value,
    "palette.primary": $("mkColPrimary").value,
    "palette.accent": $("mkColAccent").value,
    "proportions.head_scale": Number($("mkPropHead").value),
    "proportions.torso_height": Number($("mkPropTorso").value),
    "proportions.shoulder_width": Number($("mkPropShoulder").value),
    "proportions.waist_width": Number($("mkPropWaist").value),
    "proportions.leg_length": Number($("mkPropLeg").value),
  };
  try {
    const res = await api("/api/mutate", {
      method: "POST",
      body: JSON.stringify({ yaml: $("wbYamlEditor").value, action: "set_fields", fields }),
    });
    $("wbYamlEditor").value = res.yaml;
    state.wbBp = res.blueprint;
    pushUndoSnapshot(res.yaml);
    applyCompiledIR(res.ir, false);
    $("wbStatus").textContent = "✓ 捏脸/换装参数已应用到 3D 骨架（点击「💾 保存」持久化）";
    toast("✓ 捏脸/换装已实时更新");
  } catch (e) {
    toast("应用捏脸参数失败: " + e.message, true);
  }
}

function bindAuthoringUpgrades() {
  // Undo / Redo buttons & Global Ctrl+Z / Ctrl+Y in Workbench
  $("wbBtnUndo")?.addEventListener("click", performWbUndo);
  $("wbBtnRedo")?.addEventListener("click", performWbRedo);
  window.addEventListener("keydown", (e) => {
    if (document.activeElement && (document.activeElement.tagName === "TEXTAREA" || document.activeElement.tagName === "INPUT")) return;
    if (state.activeTab === "workbench") {
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === "z") {
        e.preventDefault();
        performWbUndo();
      } else if ((e.ctrlKey || e.metaKey) && (e.key.toLowerCase() === "y" || (e.shiftKey && e.key.toLowerCase() === "z"))) {
        e.preventDefault();
        performWbRedo();
      }
    } else if (state.activeTab === "map") {
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === "z") {
        e.preventDefault();
        $("mapBtnUndo")?.click();
      } else if ((e.ctrlKey || e.metaKey) && (e.key.toLowerCase() === "y" || (e.shiftKey && e.key.toLowerCase() === "z"))) {
        e.preventDefault();
        $("mapBtnRedo")?.click();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
        e.preventDefault();
        saveActiveMap();
      }
    }
  });

  // Gizmo mode toggle (Move vs Scale)
  $("wbBtnGizmoMode")?.addEventListener("click", () => {
    if (!state.wbEngine) return;
    state.wbEngine.gizmoMode = state.wbEngine.gizmoMode === "move" ? "scale" : "move";
    $("wbBtnGizmoMode").textContent = state.wbEngine.gizmoMode === "move" ? "✥ 轴向:移动" : "⤢ 轴向:缩放";
    toast(`3D 视口坐标轴 Gizmo 已切换为【${state.wbEngine.gizmoMode === "move" ? "轴向平移" : "轴向缩放"}】模式`);
  });

  // 2D Lathe profile editor toggle & interactive point dragging
  $("exPrim")?.addEventListener("change", () => {
    const isLathe = $("exPrim").value === "lathe";
    $("latheEditorBox")?.classList.toggle("hidden", !isLathe);
    if (isLathe) drawLatheCanvas();
  });
  document.querySelectorAll("[data-lathe-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = LATHE_PRESETS[btn.dataset.lathePreset];
      if (p) {
        state.lathePts = p.map((pt) => [...pt]);
        drawLatheCanvas();
      }
    });
  });
  const lc = $("latheCanvas");
  if (lc) {
    let dragIdx = -1;
    const mapMouse = (e) => {
      const rect = lc.getBoundingClientRect();
      const x = ((e.clientX - rect.left) / rect.width) * lc.width;
      const y = ((e.clientY - rect.top) / rect.height) * lc.height;
      return [x, y];
    };
    const toRY = (x, y) => {
      const cx = lc.width * 0.5;
      const r = Math.max(0.015, Math.min(0.17, (Math.abs(x - cx) / (lc.width * 0.42)) * 0.18));
      const py = Math.max(0.0, Math.min(0.35, ((lc.height - 14 - y) / (lc.height - 28)) * 0.36));
      return [r, py];
    };
    lc.addEventListener("pointerdown", (e) => {
      const [mx, my] = mapMouse(e);
      const cx = lc.width * 0.5;
      let best = -1, bestD = 14;
      state.lathePts.forEach(([r, y], i) => {
        const px = cx + (r / 0.18) * (lc.width * 0.42);
        const py = lc.height - 14 - (y / 0.36) * (lc.height - 28);
        const d = Math.hypot(mx - px, my - py);
        if (d < bestD) { bestD = d; best = i; }
      });
      dragIdx = best;
      if (dragIdx >= 0) lc.setPointerCapture(e.pointerId);
    });
    lc.addEventListener("pointermove", (e) => {
      if (dragIdx < 0) return;
      const [mx, my] = mapMouse(e);
      state.lathePts[dragIdx] = toRY(mx, my);
      drawLatheCanvas();
    });
    lc.addEventListener("pointerup", () => { dragIdx = -1; });
    lc.addEventListener("dblclick", (e) => {
      const [mx, my] = mapMouse(e);
      state.lathePts.push(toRY(mx, my));
      state.lathePts.sort((a, b) => a[1] - b[1]);
      drawLatheCanvas();
    });
  }

  // Character Maker sliders & Apply button
  [["mkPropHead", "mkValHead"], ["mkPropTorso", "mkValTorso"], ["mkPropShoulder", "mkValShoulder"], ["mkPropWaist", "mkValWaist"], ["mkPropLeg", "mkValLeg"]].forEach(([sl, vl]) => {
    $(sl)?.addEventListener("input", () => { $(vl).textContent = Number($(sl).value).toFixed(2); });
  });
  $("btnApplyMaker")?.addEventListener("click", applyCharacterMaker);

  // External .obj / .glb Importer modal
  $("btnImportMeshTop")?.addEventListener("click", () => $("modalImportMesh").classList.remove("hidden"));
  $("impFile")?.addEventListener("change", () => {
    const f = $("impFile").files?.[0];
    if (f && !$("impId").value.trim()) {
      const stem = f.name.replace(/\.[^.]+$/, "").replace(/[^a-zA-Z0-9_-]/g, "_").toLowerCase();
      $("impId").value = `ext_${stem}`;
      if (!$("impName").value.trim()) $("impName").value = stem;
    }
  });
  $("btnConfirmImportMesh")?.addEventListener("click", async () => {
    const f = $("impFile").files?.[0];
    const id = $("impId").value.trim();
    if (!f || !id) {
      toast("请选择 .obj 或 .glb 文件并填写资产 ID", true);
      return;
    }
    try {
      const arrBuf = await f.arrayBuffer();
      const bytes = new Uint8Array(arrBuf);
      let bin = "";
      for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
      const data_base64 = btoa(bin);
      toast(`📥 正在上传并国风化编译 ${f.name}...`);
      const res = await api("/api/import-mesh", {
        method: "POST",
        body: JSON.stringify({
          filename: f.name,
          data_base64,
          id,
          name: $("impName").value.trim() || id,
          shader: $("impShader").value,
          color: $("impColor").value,
          target_height: Number($("impHeight").value) || 1.25,
          build_now: $("impBuildNow").checked,
        }),
      });
      $("modalImportMesh").classList.add("hidden");
      toast(`✓ 成功导入外部 3D 模型 '${res.id}'`);
      await refreshAll();
      switchTab("workbench");
      loadWorkbenchAsset(res.id);
    } catch (e) {
      toast("导入 3D 模型失败: " + e.message, true);
    }
  });
}

// =========================================================================
// DECLARATIVE CUI GUOFENG AUDIO & MUSIC STUDIO
// =========================================================================

async function loadAudioCatalog() {
  try {
    const res = await api("/api/audio");
    state.audioList = res.audio || [];
    renderAudioList();
    renderInstrumentAuditionChips();
    if (!state.audioActiveId && state.audioList.length) {
      selectAudioAsset(state.audioList[0].id);
    }
  } catch (e) {
    toast("加载音频蓝图失败: " + e.message, true);
  }
}

function renderInstrumentAuditionChips() {
  const box = $("audInstChips");
  if (!box || box.childElementCount > 0) return;
  const freqs = { guzheng: 587.33, pipa: 659.25, guqin: 293.66, dizi: 880, xiao: 523.25, bianzhong: 587.33, bell: 1174.66, tanggu: 140, muyu: 540, gong: 196, pad: 293.66, wind: 260 };
  box.innerHTML = Object.entries(INST_LABELS)
    .map(([k, lbl]) => `<button class="chip" data-aud-inst="${k}" data-hz="${freqs[k] || 440}">${lbl} (${k})</button>`)
    .join("");
}

function renderAudioList() {
  const q = ($("audSearch")?.value || "").trim().toLowerCase();
  const list = state.audioList.filter((a) => {
    if (state.audioKindFilter !== "all" && a.kind !== state.audioKindFilter) return false;
    if (q) {
      const hay = `${a.id} ${a.name} ${(a.tags || []).join(" ")} ${(a.maps || []).join(" ")}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });
  const el = $("audAssetList");
  if (!el) return;
  el.innerHTML = list
    .map((a) => {
      const active = a.id === state.audioActiveId ? "active" : "";
      const tagColor = a.kind === "bgm" ? "color:#eab308;" : "color:#38bdf8;";
      const dur = a.duration_sec ? `${Number(a.duration_sec).toFixed(1)}s` : "--";
      return `<button class="wb-item ${active}" data-aud-id="${a.id}">
        <span style="font-size:11px;font-weight:700;${tagColor}min-width:30px;">${a.kind.toUpperCase()}</span>
        <span style="flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${a.name}</span>
        <span class="muted" style="font-size:11px;">${dur}</span>
      </button>`;
    })
    .join("");
}

async function selectAudioAsset(id) {
  try {
    stopWebAudio();
    const res = await api(`/api/audio/${encodeURIComponent(id)}`);
    state.audioActiveId = id;
    state.audioBlueprint = res.blueprint;
    $("audYamlEditor").value = res.yaml || "";
    $("audTitle").textContent = `${res.blueprint?.name || id} (${id})`;
    const maps = (res.blueprint?.maps || []).join(" / ");
    $("audSub").textContent = maps ? `适用地图: ${maps}` : `声明式标签: ${(res.blueprint?.tags || []).join(", ")}`;
    const meta = res.meta || {};
    updateAudioMetrics(res.blueprint?.audio?.kind || "bgm", meta);
    state.audioWaveform = meta.waveform || [];
    drawAudioWaveform(0);
    const isBgm = (res.blueprint?.audio?.kind || "bgm") === "bgm";
    $("audLoopToggle").checked = isBgm;
    renderAudioVariants(id, meta);
    renderAudioMixer(res.blueprint);
    renderAudioList();
    await loadAudioUrlIntoPlayer(`${res.wav_url}?t=${Date.now()}`, false, isBgm);
    $("audStatus").textContent = `✓ 已加载 ${id} — 点击「🔊 播放试听」或原生播放器即可有声试听`;
  } catch (e) {
    toast("加载音频失败: " + e.message, true);
  }
}

function unlockAudioCtx() {
  const AC = window.AudioContext || window.webkitAudioContext;
  if (!AC) return null;
  if (!state.audioCtx) {
    state.audioCtx = new AC();
    state.audioGain = state.audioCtx.createGain();
    state.audioGain.gain.value = Number($("audVolRange")?.value ?? 0.9);
    state.audioAnalyser = state.audioCtx.createAnalyser();
    state.audioAnalyser.fftSize = 256;
    state.audioGain.connect(state.audioAnalyser);
    state.audioAnalyser.connect(state.audioCtx.destination);
  }
  if (state.audioCtx.state === "suspended") {
    state.audioCtx.resume().catch(() => {});
  }
  return state.audioCtx;
}

function stopWebAudio() {
  if (state.audioSource) {
    try { state.audioSource.stop(); } catch (_) {}
    try { state.audioSource.disconnect(); } catch (_) {}
    state.audioSource = null;
  }
  cancelAnimationFrame(state.audioWaveRaf);
  if ($("audVuBar")) $("audVuBar").style.width = "0%";
  if ($("audBtnPlayWeb")) $("audBtnPlayWeb").textContent = "🔊 播放试听";
}

function startVuAndWaveLoop(durationSec, loopFlag) {
  cancelAnimationFrame(state.audioWaveRaf);
  const data = state.audioAnalyser ? new Uint8Array(state.audioAnalyser.frequencyBinCount) : null;
  const tick = () => {
    if (!state.audioSource || !state.audioCtx) return;
    const elapsed = state.audioCtx.currentTime - state.audioStartTime;
    const pos = loopFlag ? (elapsed % Math.max(0.01, durationSec)) : Math.min(elapsed, durationSec);
    drawAudioWaveform(pos / Math.max(0.01, durationSec));
    if (data && state.audioAnalyser && $("audVuBar")) {
      state.audioAnalyser.getByteTimeDomainData(data);
      let peak = 0;
      for (let i = 0; i < data.length; i++) {
        const v = Math.abs(data[i] - 128) / 128;
        if (v > peak) peak = v;
      }
      $("audVuBar").style.width = `${Math.min(100, Math.round(peak * 140))}%`;
    }
    if (!loopFlag && elapsed >= durationSec) {
      stopWebAudio();
      drawAudioWaveform(0);
      return;
    }
    state.audioWaveRaf = requestAnimationFrame(tick);
  };
  tick();
}

function playDecodedWebAudio(loopFlag = false) {
  const ctx = unlockAudioCtx();
  if (!ctx || !state.audioDecodedBuf) return false;
  // Pause native <audio> so we don't double-play
  const p = $("audPlayer");
  if (p && !p.paused) p.pause();
  stopWebAudio();
  const src = ctx.createBufferSource();
  src.buffer = state.audioDecodedBuf;
  src.loop = Boolean(loopFlag);
  src.connect(state.audioGain);
  src.onended = () => {
    if (state.audioSource === src) {
      stopWebAudio();
    }
  };
  state.audioSource = src;
  state.audioStartTime = ctx.currentTime;
  src.start(0);
  if ($("audBtnPlayWeb")) $("audBtnPlayWeb").textContent = "⏸ 暂停播放";
  startVuAndWaveLoop(state.audioDecodedBuf.duration, Boolean(loopFlag));
  return true;
}

async function loadAudioUrlIntoPlayer(url, autoPlay = false, loopFlag = false) {
  state.audioCurrentUrl = url;
  const resp = await fetch(url);
  if (!resp.ok) throw new Error(`HTTP ${resp.status} loading ${url}`);
  const ab = await resp.arrayBuffer();
  if (ab.byteLength < 44) throw new Error("WAV 文件内容为空");

  // 1. Feed local Blob URL into native <audio controls> (works 100% locally without Range issues)
  const player = $("audPlayer");
  if (player) {
    if (state.audioBlobUrl) URL.revokeObjectURL(state.audioBlobUrl);
    state.audioBlobUrl = URL.createObjectURL(new Blob([ab], { type: "audio/wav" }));
    player.loop = Boolean(loopFlag);
    player.volume = Number($("audVolRange")?.value ?? 0.9);
    player.src = state.audioBlobUrl;
    player.load();
  }

  // 2. Decode into Web Audio API buffer for guaranteed cross-browser playback + live VU meter
  const ctx = unlockAudioCtx();
  if (ctx) {
    state.audioDecodedBuf = await ctx.decodeAudioData(ab.slice(0));
    if (autoPlay) {
      playDecodedWebAudio(loopFlag);
    }
  } else if (autoPlay && player) {
    await player.play();
  }
}

function updateAudioMetrics(kind, m) {
  $("audPillKind").textContent = (kind || "bgm").toUpperCase();
  $("audPillDur").textContent = `时长 ${m.duration_sec != null ? Number(m.duration_sec).toFixed(2) : "--"}s`;
  $("audPillPeak").textContent = `Peak ${m.peak_db != null ? Number(m.peak_db).toFixed(2) : "--"} dBFS`;
  $("audPillRms").textContent = `RMS ${m.rms_db != null ? Number(m.rms_db).toFixed(2) : "--"} dBFS`;
  $("audPillSeam").textContent = `Loop接缝 ${m.loop_seam_diff != null ? Number(m.loop_seam_diff).toFixed(4) : "0.0000"}`;
}

function renderAudioVariants(id, meta) {
  const bar = $("audVariantsBar");
  const vars = meta?.variants || [];
  if (!vars.length) {
    bar.innerHTML = "";
    return;
  }
  const btns = [`<button class="chip" data-var-url="/dist/audio/${id}/${id}.wav">▶ 主变体</button>`];
  vars.forEach((v, idx) => {
    btns.push(`<button class="chip" data-var-url="/dist/audio/${id}/${v}">▶ 随机变体 #${idx + 1}</button>`);
  });
  bar.innerHTML = `<span class="muted" style="font-size:12px;align-self:center;">种子变体试听:</span>` + btns.join("");
}

function renderAudioMixer(bp) {
  const box = $("audMixerBox");
  const audio = bp?.audio;
  if (!audio) {
    box.innerHTML = "";
    return;
  }
  if (audio.kind === "bgm") {
    const scales = ["pentatonic_gong", "pentatonic_shang", "pentatonic_jue", "pentatonic_zhi", "pentatonic_yu", "major", "minor"];
    const scaleOpts = scales.map((s) => `<option value="${s}" ${audio.scale === s ? "selected" : ""}>${s}</option>`).join("");
    const tracks = audio.tracks || [];
    const trackHtml = tracks
      .map((tr, idx) => {
        const instOpts = Object.entries(INST_LABELS)
          .map(([k, lbl]) => `<option value="${k}" ${tr.instrument === k ? "selected" : ""}>${lbl} (${k})</option>`)
          .join("");
        return `<div class="aud-track-card" data-track-idx="${idx}">
          <div class="aud-track-head">
            <strong style="font-size:12px;min-width:90px;">${tr.name || "音轨 " + (idx + 1)}</strong>
            <select class="mini-select aud-tr-inst">${instOpts}</select>
            <label class="muted" style="font-size:11px;">音量 <input type="range" class="aud-tr-vol" min="0" max="1.2" step="0.02" value="${tr.volume ?? 0.7}" style="width:74px;"></label>
            <label class="muted" style="font-size:11px;">声像 <input type="range" class="aud-tr-pan" min="-1" max="1" step="0.05" value="${tr.pan ?? 0}" style="width:64px;"></label>
            <label class="ed-chk" style="font-size:11px;"><input type="checkbox" class="aud-tr-mute" ${tr.muted ? "checked" : ""}> 静音</label>
          </div>
          <input type="text" class="aud-track-pat" value="${String(tr.pattern || "").replace(/"/g, "&quot;")}" placeholder="简谱小节如: 1 2 3 5 | 6 5 3 2 (留空则风声连续)">
        </div>`;
      })
      .join("");
    box.innerHTML = `
      <div style="display:flex;gap:12px;flex-wrap:wrap;align-items:center;">
        <label style="font-size:12px;">BPM <input type="range" id="audMixBpm" min="50" max="175" step="1" value="${audio.bpm || 92}" style="width:100px;"> <strong id="audMixBpmVal">${audio.bpm || 92}</strong></label>
        <label style="font-size:12px;">音阶 <select id="audMixScale" class="mini-select">${scaleOpts}</select></label>
        <label style="font-size:12px;">根音MIDI <input type="number" id="audMixRoot" value="${audio.root_midi || 62}" min="40" max="76" style="width:54px;" class="mini-select"></label>
        <label style="font-size:12px;">混响 <input type="range" id="audMixRev" min="0" max="0.75" step="0.02" value="${audio.reverb ?? 0.3}" style="width:80px;"> <span id="audMixRevVal">${Number(audio.reverb ?? 0.3).toFixed(2)}</span></label>
        <button class="btn small primary" id="audBtnApplyMix">应用参数并试听</button>
      </div>
      <div style="display:flex;flex-direction:column;gap:6px;margin-top:4px;">${trackHtml}</div>
    `;
  } else {
    const layers = audio.layers || [];
    const layerHtml = layers
      .map((ly, i) => `<span class="pill">#${i + 1} ${ly.type} (${ly.base_hz || ly.cutoff_hz || ly.start_hz || ly.root_midi || ""} · ${ly.duration || audio.duration}s)</span>`)
      .join("");
    box.innerHTML = `
      <div style="display:flex;gap:12px;flex-wrap:wrap;align-items:center;">
        <label style="font-size:12px;">总时长(s) <input type="range" id="audSfxDur" min="0.1" max="3.0" step="0.05" value="${audio.duration || 0.6}" style="width:100px;"> <strong id="audSfxDurVal">${audio.duration || 0.6}s</strong></label>
        <label style="font-size:12px;">混响 <input type="range" id="audMixRev" min="0" max="0.65" step="0.02" value="${audio.reverb ?? 0.16}" style="width:85px;"> <span id="audMixRevVal">${Number(audio.reverb ?? 0.16).toFixed(2)}</span></label>
        <label style="font-size:12px;">随机种子 <input type="number" id="audSfxSeed" value="${audio.seed || 42}" style="width:68px;" class="mini-select"></label>
        <button class="btn small primary" id="audBtnApplyMix">应用参数并试听</button>
      </div>
      <div style="display:flex;flex-wrap:wrap;gap:6px;margin-top:4px;">${layerHtml}</div>
    `;
  }
}

function syncMixerToYamlAndRender() {
  let yaml = $("audYamlEditor").value;
  if ($("audMixBpm")) {
    yaml = yaml.replace(/^(\s*bpm:\s*).*$/m, `$1${$("audMixBpm").value}`);
  }
  if ($("audMixScale")) {
    yaml = yaml.replace(/^(\s*scale:\s*).*$/m, `$1${$("audMixScale").value}`);
  }
  if ($("audMixRoot")) {
    yaml = yaml.replace(/^(\s*root_midi:\s*).*$/m, `$1${$("audMixRoot").value}`);
  }
  if ($("audMixRev")) {
    yaml = yaml.replace(/^(\s*reverb:\s*).*$/m, `$1${$("audMixRev").value}`);
  }
  if ($("audSfxDur")) {
    yaml = yaml.replace(/^(\s*duration:\s*).*$/m, `$1${$("audSfxDur").value}`);
  }
  if ($("audSfxSeed")) {
    yaml = yaml.replace(/^(\s*seed:\s*).*$/m, `$1${$("audSfxSeed").value}`);
  }
  // If BGM tracks were edited in cards, rebuild tracks block cleanly
  const trackCards = document.querySelectorAll("#audMixerBox .aud-track-card");
  if (trackCards.length && state.audioBlueprint?.audio?.tracks) {
    const lines = ["  tracks:"];
    trackCards.forEach((card, idx) => {
      const orig = state.audioBlueprint.audio.tracks[idx] || {};
      const inst = card.querySelector(".aud-tr-inst").value;
      const vol = card.querySelector(".aud-tr-vol").value;
      const pan = card.querySelector(".aud-tr-pan").value;
      const muted = card.querySelector(".aud-tr-mute").checked;
      const pat = card.querySelector(".aud-track-pat").value;
      lines.push(`    - name: ${orig.name || "Track " + (idx + 1)}`);
      lines.push(`      instrument: ${inst}`);
      lines.push(`      volume: ${vol}`);
      lines.push(`      pan: ${pan}`);
      if (orig.octave != null) lines.push(`      octave: ${orig.octave}`);
      if (orig.brightness != null) lines.push(`      brightness: ${orig.brightness}`);
      if (orig.vibrato != null) lines.push(`      vibrato: ${orig.vibrato}`);
      if (muted) lines.push(`      muted: true`);
      lines.push(`      pattern: "${pat.replace(/"/g, '\\"')}"`);
    });
    const tracksIdx = yaml.search(/^\s*tracks:\s*$/m);
    if (tracksIdx >= 0) {
      yaml = yaml.slice(0, tracksIdx) + lines.join("\n") + "\n";
    }
  }
  $("audYamlEditor").value = yaml;
  renderInlineAudioPreview(true);
}

async function renderInlineAudioPreview(autoPlay = true) {
  unlockAudioCtx(); // Unlock Web Audio synchronously inside user gesture BEFORE await!
  const yaml = $("audYamlEditor").value;
  if (!yaml.trim()) return;
  $("audStatus").textContent = "⏳ Rust 物理建模引擎合成中...";
  try {
    const res = await api("/api/audio/render", {
      method: "POST",
      body: JSON.stringify({ yaml }),
    });
    state.audioBlueprint = res.blueprint;
    state.audioWaveform = res.waveform || [];
    updateAudioMetrics(res.blueprint?.audio?.kind || "bgm", res);
    drawAudioWaveform(0);
    const loopFlag = $("audLoopToggle").checked;
    await loadAudioUrlIntoPlayer(res.wav_url, autoPlay, loopFlag);
    $("audStatus").textContent = `✓ 实时合成完成并播放 (${res.render_ms}ms · 时长 ${res.duration_sec}s · Peak ${res.peak_db} dBFS)`;
  } catch (e) {
    $("audStatus").textContent = "❌ 合成/播放失败: " + e.message;
    toast("音频合成/播放失败: " + e.message, true);
  }
}

async function saveActiveAudio() {
  if (!state.audioActiveId) return;
  unlockAudioCtx();
  $("audStatus").textContent = "⏳ 正在保存 YAML 并导出 WAV + audio.json...";
  try {
    const res = await api(`/api/audio/save/${encodeURIComponent(state.audioActiveId)}`, {
      method: "POST",
      body: JSON.stringify({ yaml: $("audYamlEditor").value }),
    });
    if (res.meta) {
      state.audioWaveform = res.meta.waveform || state.audioWaveform;
      updateAudioMetrics(res.meta.kind, res.meta);
      renderAudioVariants(state.audioActiveId, res.meta);
      drawAudioWaveform(0);
    }
    await loadAudioUrlIntoPlayer(res.wav_url, false, $("audLoopToggle").checked);
    $("audStatus").textContent = `✓ 已保存并导出 ${state.audioActiveId}.wav (${res.report?.duration_ms || 0}ms)`;
    toast(`✓ 已保存并导出音频 ${state.audioActiveId}`);
    loadAudioCatalog();
  } catch (e) {
    toast("保存音频失败: " + e.message, true);
  }
}

function drawAudioWaveform(progress = 0) {
  const canvas = $("audWaveCanvas");
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  // Subtle horizontal midline
  ctx.strokeStyle = "rgba(216, 169, 84, 0.22)";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(0, h / 2);
  ctx.lineTo(w, h / 2);
  ctx.stroke();

  const wf = state.audioWaveform || [];
  if (!wf.length) return;
  const barW = w / wf.length;
  const playX = progress * w;

  for (let i = 0; i < wf.length; i++) {
    const amp = Math.max(0.03, Math.min(1, wf[i]));
    const bh = amp * (h * 0.86);
    const x = i * barW;
    const y = (h - bh) * 0.5;
    const played = x <= playX;
    ctx.fillStyle = played ? "#eab308" : "rgba(56, 189, 248, 0.62)";
    ctx.fillRect(x + 0.5, y, Math.max(1.5, barW - 1.5), bh);
  }

  if (progress > 0 && progress < 1) {
    ctx.strokeStyle = "#fde68a";
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(playX, 0);
    ctx.lineTo(playX, h);
    ctx.stroke();
  }
}

function bindAudioEvents() {
  $("audKindPills")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-kind]");
    if (!btn) return;
    state.audioKindFilter = btn.dataset.kind;
    $("audKindPills").querySelectorAll(".cat-pill").forEach((b) => b.classList.toggle("active", b === btn));
    renderAudioList();
  });
  $("audSearch")?.addEventListener("input", renderAudioList);
  $("audAssetList")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-aud-id]");
    if (btn) selectAudioAsset(btn.dataset.audId);
  });
  $("audBtnRender")?.addEventListener("click", () => renderInlineAudioPreview(true));
  $("audBtnSave")?.addEventListener("click", saveActiveAudio);
  $("audBtnBatch")?.addEventListener("click", async () => {
    try {
      toast("⚡ 正在用 Rust 并行合成全部国风音频...");
      const res = await api("/api/audio/batch", { method: "POST" });
      toast(`✓ 全部 ${res.count} 个音频资产（${res.total_wavs} WAV）合成完成，仅耗时 ${res.duration_ms}ms！`);
      loadAudioCatalog();
    } catch (e) {
      toast("批量合成失败: " + e.message, true);
    }
  });
  $("audBtnNew")?.addEventListener("click", () => $("modalNewAudio").classList.remove("hidden"));
  $("btnConfirmNewAudio")?.addEventListener("click", async () => {
    const kind = $("newAudKind").value;
    const id = $("newAudId").value.trim();
    const name = $("newAudName").value.trim() || id;
    const scale = $("newAudScale").value;
    const bpm = Number($("newAudBpm").value) || 92;
    if (!id) {
      toast("请输入音频 ID", true);
      return;
    }
    try {
      const res = await api("/api/audio/new", {
        method: "POST",
        body: JSON.stringify({ kind, id, name, scale, bpm }),
      });
      $("modalNewAudio").classList.add("hidden");
      toast(`✓ 已创建并合成音频 '${res.id}'`);
      await loadAudioCatalog();
      await selectAudioAsset(res.id);
    } catch (e) {
      toast("创建失败: " + e.message, true);
    }
  });
  $("audBtnPlayWeb")?.addEventListener("click", async () => {
    unlockAudioCtx();
    if (state.audioSource) {
      stopWebAudio();
      return;
    }
    try {
      if (!state.audioDecodedBuf && state.audioCurrentUrl) {
        await loadAudioUrlIntoPlayer(state.audioCurrentUrl, true, $("audLoopToggle").checked);
      } else if (state.audioDecodedBuf) {
        playDecodedWebAudio($("audLoopToggle").checked);
      } else if (state.audioActiveId) {
        await loadAudioUrlIntoPlayer(`/dist/audio/${state.audioActiveId}/${state.audioActiveId}.wav?t=${Date.now()}`, true, $("audLoopToggle").checked);
      }
      $("audStatus").textContent = `🔊 正在通过 Web Audio 引擎播放 ${state.audioActiveId || ""}...`;
    } catch (e) {
      $("audStatus").textContent = "❌ 播放失败: " + e.message;
      toast("播放失败: " + e.message, true);
    }
  });
  $("audBtnStopWeb")?.addEventListener("click", () => {
    stopWebAudio();
    const p = $("audPlayer");
    if (p) { p.pause(); p.currentTime = 0; }
    drawAudioWaveform(0);
  });
  $("audVolRange")?.addEventListener("input", () => {
    const v = Number($("audVolRange").value);
    if (state.audioGain) state.audioGain.gain.value = v;
    if ($("audPlayer")) $("audPlayer").volume = v;
  });
  $("audBtnBeepTest")?.addEventListener("click", () => {
    const ctx = unlockAudioCtx();
    if (!ctx) return toast("当前浏览器不支持 Web Audio API", true);
    const now = ctx.currentTime;
    [523.25, 659.25, 783.99].forEach((hz, idx) => {
      const osc = ctx.createOscillator();
      const g = ctx.createGain();
      osc.type = "triangle";
      osc.frequency.value = hz;
      g.gain.setValueAtTime(0.001, now + idx * 0.12);
      g.gain.exponentialRampToValueAtTime(0.28, now + idx * 0.12 + 0.02);
      g.gain.exponentialRampToValueAtTime(0.001, now + idx * 0.12 + 0.28);
      osc.connect(g);
      g.connect(state.audioGain);
      osc.start(now + idx * 0.12);
      osc.stop(now + idx * 0.12 + 0.30);
    });
    toast("🔔 已发送五声和弦测试音（若仍听不到声音，请检查系统/浏览器标签页是否静音）");
  });
  $("audLoopToggle")?.addEventListener("change", () => {
    const lp = $("audLoopToggle").checked;
    $("audPlayer").loop = lp;
    if (state.audioSource) state.audioSource.loop = lp;
  });
  $("audVariantsBar")?.addEventListener("click", async (e) => {
    const btn = e.target.closest("[data-var-url]");
    if (!btn) return;
    unlockAudioCtx();
    try {
      await loadAudioUrlIntoPlayer(`${btn.dataset.varUrl}?t=${Date.now()}`, true, false);
    } catch (err) {
      toast("变体播放失败: " + err.message, true);
    }
  });
  $("audMixerBox")?.addEventListener("input", (e) => {
    if (e.target.id === "audMixBpm") $("audMixBpmVal").textContent = e.target.value;
    if (e.target.id === "audMixRev") $("audMixRevVal").textContent = Number(e.target.value).toFixed(2);
    if (e.target.id === "audSfxDur") $("audSfxDurVal").textContent = e.target.value + "s";
  });
  $("audMixerBox")?.addEventListener("click", (e) => {
    if (e.target.id === "audBtnApplyMix") syncMixerToYamlAndRender();
  });
  $("audInstChips")?.addEventListener("click", async (e) => {
    const btn = e.target.closest("[data-aud-inst]");
    if (!btn) return;
    const ctx = unlockAudioCtx(); // Unlock BEFORE await!
    try {
      const resp = await fetch("/api/audio/note", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ instrument: btn.dataset.audInst, freq_hz: Number(btn.dataset.hz) || 587.33, duration: 0.85 }),
      });
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      const ab = await resp.arrayBuffer();
      if (ctx) {
        const buf = await ctx.decodeAudioData(ab);
        const src = ctx.createBufferSource();
        src.buffer = buf;
        src.connect(state.audioGain);
        src.start(0);
      } else {
        const url = URL.createObjectURL(new Blob([ab], { type: "audio/wav" }));
        const a = new Audio(url);
        await a.play();
        a.onended = () => URL.revokeObjectURL(url);
      }
      $("audStatus").textContent = `🎻 已播放物理建模单音: ${btn.textContent}`;
    } catch (err) {
      toast("试音失败: " + err.message, true);
    }
  });
  $("audYamlEditor")?.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
      e.preventDefault();
      renderInlineAudioPreview(true);
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
      e.preventDefault();
      saveActiveAudio();
    }
  });
  $("audWaveCanvas")?.addEventListener("click", (e) => {
    const p = $("audPlayer");
    if (!p || !p.duration) return;
    const rect = e.target.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    p.currentTime = ratio * p.duration;
    drawAudioWaveform(ratio);
  });
  const player = $("audPlayer");
  if (player) {
    const tickWave = () => {
      if (!player.paused && player.duration > 0) {
        drawAudioWaveform(player.currentTime / player.duration);
        state.audioWaveRaf = requestAnimationFrame(tickWave);
      }
    };
    player.addEventListener("play", () => {
      stopWebAudio(); // Prevent double audio if user clicks native play!
      cancelAnimationFrame(state.audioWaveRaf);
      tickWave();
    });
    player.addEventListener("error", () => {
      const err = player.error;
      toast(`原生播放器错误 (code=${err?.code || "?"}) — 请点击上方「🔊 播放试听」使用 Web Audio 引擎`, true);
    });
    player.addEventListener("timeupdate", () => {
      if (player.duration > 0) drawAudioWaveform(player.currentTime / player.duration);
    });
  }
}

async function init() {
  bindEvents();
  appendTerm("term-ok", "XianForge 2.0 Pure Rust CUI Terminal Ready. Type 'help' to see commands.");

  // Instant 0ms hydration from Rust SSR bootstrap payload
  if (window.__XIANFORGE_BOOT__) {
    hydrateFromData(window.__XIANFORGE_BOOT__.overview, window.__XIANFORGE_BOOT__.assets);
    if (window.__XIANFORGE_BOOT__.audio && window.__XIANFORGE_BOOT__.audio.audio) {
      state.audioList = window.__XIANFORGE_BOOT__.audio.audio;
      renderAudioList();
      renderInstrumentAuditionChips();
      const first = window.__XIANFORGE_BOOT__.audio_first;
      if (first && first.ok && first.id) {
        state.audioActiveId = first.id;
        state.audioBlueprint = first.blueprint;
        $("audYamlEditor").value = first.yaml || "";
        $("audTitle").textContent = `${first.blueprint?.name || first.id} (${first.id})`;
        const maps = (first.blueprint?.maps || []).join(" / ");
        $("audSub").textContent = maps ? `适用地图: ${maps}` : `声明式标签: ${(first.blueprint?.tags || []).join(", ")}`;
        const meta = first.meta || {};
        updateAudioMetrics(first.blueprint?.audio?.kind || "bgm", meta);
        state.audioWaveform = meta.waveform || [];
        drawAudioWaveform(0);
        const player = $("audPlayer");
        const isBgm = (first.blueprint?.audio?.kind || "bgm") === "bgm";
        $("audLoopToggle").checked = isBgm;
        player.loop = isBgm;
        player.src = first.wav_url;
        state.audioCurrentUrl = first.wav_url;
        renderAudioVariants(first.id, meta);
        renderAudioMixer(first.blueprint);
        renderAudioList();
      }
    }
    if (window.__XIANFORGE_BOOT__.maps && window.__XIANFORGE_BOOT__.maps.maps) {
      state.mapList = window.__XIANFORGE_BOOT__.maps.maps;
      state.mapTerrains = window.__XIANFORGE_BOOT__.maps.terrains || DEFAULT_TERRAINS;
      renderMapList();
      renderMapTerrainPalette();
      renderMapPropPicker();
      const mf = window.__XIANFORGE_BOOT__.map_first;
      if (mf && mf.ok && mf.map) {
        applyLoadedMap(mf.map, mf.connectivity);
      }
    }
  }

  // Apply deep links immediately (/?asset=hero_jianxiake or /?tab=gallery or /?tab=assets)
  const params = new URLSearchParams(window.location.search);
  const qAsset = params.get("asset");
  const qTab = params.get("tab");
  if (qAsset) {
    switchTab("workbench");
    loadWorkbenchAsset(qAsset);
  } else if (qTab && TAB_TITLES[qTab]) {
    switchTab(qTab);
  }

  if (!window.__XIANFORGE_BOOT__) {
    await refreshAll();
  }
}

init();
