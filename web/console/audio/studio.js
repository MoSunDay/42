/**
 * Declarative Guofeng Audio & Music Studio catalog, live Rust synthesis preview,
 * WAV export persistence, SSR boot hydration, and UI event wiring.
 */

import { state, $, toast, api } from "../state.js";
import {
  unlockAudioCtx,
  drawAudioWaveform,
  stopWebAudio,
  playDecodedWebAudio,
  loadAudioUrlIntoPlayer,
  playBeepTest,
  playInstrumentNote,
} from "./engine.js";
import {
  renderInstrumentAuditionChips,
  updateAudioMetrics,
  renderAudioVariants,
  renderAudioMixer,
  syncMixerToYaml,
} from "./mixer.js";
import { bindSfxMixerInteractions } from "./sfx_mixer.js";

export function renderAudioList() {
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

export async function selectAudioAsset(id) {
  try {
    stopWebAudio();
    const res = await api(`/api/audio/${encodeURIComponent(id)}`);
    state.audioActiveId = id;
    state.audioBlueprint = res.blueprint;
    $("audYamlEditor").value = res.yaml || "";
    $("audTitle").textContent = `${res.blueprint?.name || id} (${id})`;
    const maps = (res.blueprint?.maps || []).join(" / ");
    $("audSub").textContent = maps
      ? `适用地图: ${maps}`
      : `声明式标签: ${(res.blueprint?.tags || []).join(", ")}`;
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

export async function loadAudioCatalog() {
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

export async function renderInlineAudioPreview(autoPlay = true) {
  unlockAudioCtx(); // Unlock Web Audio synchronously inside user gesture BEFORE await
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

export async function saveActiveAudio() {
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

export function hydrateAudioBoot(boot) {
  if (!boot?.audio?.audio) return;
  state.audioList = boot.audio.audio;
  renderAudioList();
  renderInstrumentAuditionChips();
  const first = boot.audio_first;
  if (first && first.ok && first.id) {
    state.audioActiveId = first.id;
    state.audioBlueprint = first.blueprint;
    $("audYamlEditor").value = first.yaml || "";
    $("audTitle").textContent = `${first.blueprint?.name || first.id} (${first.id})`;
    const maps = (first.blueprint?.maps || []).join(" / ");
    $("audSub").textContent = maps
      ? `适用地图: ${maps}`
      : `声明式标签: ${(first.blueprint?.tags || []).join(", ")}`;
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

export function bindAudioEvents() {
  $("audKindPills")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-kind]");
    if (!btn) return;
    state.audioKindFilter = btn.dataset.kind;
    $("audKindPills")
      .querySelectorAll(".cat-pill")
      .forEach((b) => b.classList.toggle("active", b === btn));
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
    if (!id) return toast("请输入音频 ID", true);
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
        await loadAudioUrlIntoPlayer(
          `/dist/audio/${state.audioActiveId}/${state.audioActiveId}.wav?t=${Date.now()}`,
          true,
          $("audLoopToggle").checked
        );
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
    if (p) {
      p.pause();
      p.currentTime = 0;
    }
    drawAudioWaveform(0);
  });

  $("audVolRange")?.addEventListener("input", () => {
    const v = Number($("audVolRange").value);
    if (state.audioGain) state.audioGain.gain.value = v;
    if ($("audPlayer")) $("audPlayer").volume = v;
  });
  $("audBtnBeepTest")?.addEventListener("click", playBeepTest);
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
    if (e.target.id === "audBtnApplyMix") {
      syncMixerToYaml();
      renderInlineAudioPreview(true);
    }
  });
  bindSfxMixerInteractions(() => renderInlineAudioPreview(true));

  $("audInstChips")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-aud-inst]");
    if (btn) playInstrumentNote(btn.dataset.audInst, btn.dataset.hz, btn.textContent);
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
      stopWebAudio();
      cancelAnimationFrame(state.audioWaveRaf);
      tickWave();
    });
    player.addEventListener("error", () => {
      const err = player.error;
      toast(
        `原生播放器错误 (code=${err?.code || "?"}) — 请点击上方「🔊 播放试听」使用 Web Audio 引擎`,
        true
      );
    });
    player.addEventListener("timeupdate", () => {
      if (player.duration > 0) drawAudioWaveform(player.currentTime / player.duration);
    });
  }
}
