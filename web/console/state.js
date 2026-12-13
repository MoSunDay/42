/**
 * Shared constants, reactive application state, DOM helpers, toast notifications,
 * and REST API wrapper for XianForge 2.0 Studio Console.
 */

export const CAT_LABELS = {
  character: "主角人物",
  npc: "城镇NPC",
  creature: "灵兽/怪物",
  mount: "仙侠坐骑",
  item: "物品/法宝",
  scene: "2.5D场景",
  vfx: "技能特效",
  external: "外部3D导入",
};

export const DYE_LABELS = {
  qingyun: "青云",
  zhuque: "朱雀",
  xuanwu: "玄武",
  cuiyu: "翠玉",
  taohua: "桃花",
  liujin: "鎏金",
  hanbing: "寒冰",
  mojia: "墨家",
};

export const TAB_TITLES = {
  dashboard: "总览仪表盘",
  assets: "资产管理中心",
  items: "🧭 物品资产工坊（10 大类 × 二级分类树 · ItemCatalog 双向同步 · 天干五品框预览）",
  workbench: "3D / 2.5D 建模工作台",
  paperdoll: "👘 素衣底模 + 6 部位自由混搭试衣台（4 主角 × 36 款外观 × 戊~甲五品 × 燃烧特效）",
  vfx: "⚡ 技能特效工坊（34 专属 VFX · 慢放时间轴 · 52 图标导出）",
  map: "🗺️ 2.5D 地图绘制与可走/不可走格子编辑台",
  audio: "🎵 声明式国风音频与配乐工作台",
  terminal: "Web CUI 控制台",
  gallery: "成品验收画廊",
  jobs: "构建任务 & 系统日志",
};

export const INST_LABELS = {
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

export const BONE_LABELS = {
  root: "根节点 (root)",
  pelvis: "腰胯/裙摆 (pelvis)",
  torso: "上身躯干 (torso)",
  head: "头部整体 (head)",
  face_normal: "表情·常态 (face_normal)",
  face_fierce: "表情·出招怒目 (face_fierce)",
  face_wince: "表情·受击痛感 (face_wince)",
  face_ko: "表情·昏迷闭目 (face_ko)",
  face_happy: "表情·胜利笑眼 (face_happy)",
  hair_tail: "马尾/长发 (hair_tail)",
  arm_l: "左大臂 (arm_l)",
  forearm_l: "左前臂 (forearm_l)",
  arm_r: "右大臂 (arm_r)",
  forearm_r: "右前臂 (forearm_r)",
  leg_l: "左大腿 (leg_l)",
  shin_l: "左小腿 (shin_l)",
  leg_r: "右大腿 (leg_r)",
  shin_r: "右小腿 (shin_r)",
  weapon_r: "手持武器 (weapon_r)",
  ribbon_l: "左飘带 (ribbon_l)",
  ribbon_r: "右飘带 (ribbon_r)",
  vfx_root: "战斗特效 (vfx_root)",
  body: "身体 (body)",
  mount_body: "坐骑主体 (mount_body)",
  saddle: "坐骑鞍座 (saddle)",
  aura: "坐骑灵环/祥云 (aura)",
  tail: "尾巴 (tail)",
  wing_l: "左翼 (wing_l)",
  wing_r: "右翼 (wing_r)",
  crown: "头冠 (crown)",
  item_root: "物品主体 (item_root)",
  wpn_showcase: "武器主体 (wpn_showcase)",
};

export const state = {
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
  lathePts: [
    [0.05, 0.0],
    [0.11, 0.06],
    [0.12, 0.14],
    [0.06, 0.22],
    [0.09, 0.28],
    [0.04, 0.32],
  ],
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
  vfxSkills: [],
  vfxSchoolFilter: "all",
  vfxActiveId: null,
  vfxEngine: null,
  vfxSpeed: 1.0,
  itemsCatalog: null,
  iwCategory: "all",
  iwSubCategory: "",
  iwFilterMode: "all",
  iwSelectedDefId: null,
  iwPreviewSeq: 0,
};

export const $ = (id) => document.getElementById(id);

export function toast(msg, isErr = false) {
  const el = document.createElement("div");
  el.className = "toast" + (isErr ? " err" : "");
  el.textContent = msg;
  $("toastWrap").appendChild(el);
  setTimeout(() => el.remove(), 3800);
}

export async function api(url, opts = {}) {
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

export function fmtTime(unix) {
  if (!unix) return "--:--:--";
  const d = new Date(unix * 1000);
  return d.toTimeString().slice(0, 8);
}

export function escapeHtml(s) {
  return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}
