/**
 * Pure-functional 4-Track Visual Timeline Controller & Interactive Scrubber (zero JS `class`).
 * Renders proportional Actor / 4-Stage VFX / Hitstop+Shake / 3-Beat SFX tracks with
 * draggable playhead, draggable HitFrame offset pin, frame-stepping, and audio sync.
 */

import {
  TARGET_1V1,
  TARGET_1V5,
  applyDojoFrameToEngine,
  clamp,
  computeDojoTimelineBounds,
  createDojoAudioSync,
  isMeleeSkillSpec,
} from "./vfx_dojo_stage.js";

export { computeDojoTimelineBounds, createDojoAudioSync };

export const createMotionDojoController = ({ getEngine, onHitOffsetChanged, onStageUiUpdate } = {}) => {
  const audioSync = createDojoAudioSync();
  let spec = null;
  let formation = "1v1";
  let audioEnabled = true;
  let playing = true;
  let elapsedSec = 0;
  let prevElapsedSec = -0.01;
  let firedSfx = new Set();
  let timelineEl = null;

  const targetPositions = () => (formation === "1v5" ? TARGET_1V5 : TARGET_1V1);

  const updatePlayheadUi = (t, b, stageIdx) => {
    if (timelineEl) {
      const ph = timelineEl.querySelector(".dojo-playhead");
      if (ph) {
        const pct = clamp(t / Math.max(0.05, b.totalSec), 0, 1);
        ph.style.left = `calc(100px + (100% - 110px) * ${pct.toFixed(4)})`;
      }
    }
    document.querySelectorAll("#vfxStagesRow .vfx-stage-pill").forEach((el, i) => {
      el.classList.toggle("active", i === stageIdx);
    });
  };

  const evaluateStageAt = (tSec, allowAudio) => {
    const eng = getEngine?.();
    if (!eng || !spec) return;
    const frameState = applyDojoFrameToEngine(eng, spec, formation, tSec);
    const { t, bounds: b, stageIdx } = frameState;

    if (allowAudio && audioEnabled && playing) {
      const cues = [
        { k: "windup", at: 0.01, sfx: spec.windup_sfx },
        { k: "impact", at: b.hitTimeSec, sfx: spec.impact_sfx || spec.sfx_id },
        { k: "tail", at: b.t3, sfx: spec.tail_sfx },
      ];
      for (const c of cues) {
        if (c.sfx && !firedSfx.has(c.k) && t >= c.at && prevElapsedSec <= c.at + 0.05) {
          firedSfx.add(c.k);
          audioSync.playSfx(c.sfx, c.k === "impact" ? 0.95 : 0.72);
        }
      }
    }
    updatePlayheadUi(t, b, stageIdx);
    onStageUiUpdate?.(frameState);
  };

  const renderTimelineTracks = (container) => {
    timelineEl = container;
    if (!container || !spec) return;
    const b = computeDojoTimelineBounds(spec);
    const pct = (sec) => `${clamp((sec / Math.max(0.05, b.totalSec)) * 100, 0, 100).toFixed(2)}%`;
    const hitPct = pct(b.hitTimeSec);
    const hsW = pct(Math.max(0.025, b.hitstopSec));
    const windSfx = spec.windup_sfx || "sfx_charge_focus";
    const impSfx = spec.impact_sfx || spec.sfx_id || "sfx_hit_impact";
    const tailSfx = spec.tail_sfx || "";

    container.innerHTML = `
      <div class="dojo-track">
        <span class="dojo-track-lbl">角色动作轨</span>
        <div class="dojo-track-lane" data-lane="actor">
          <div class="dojo-seg windup" style="left:0;width:${pct(b.windup)}">起手</div>
          <div class="dojo-seg travel" style="left:${pct(b.t1)};width:${pct(b.travel)}">${isMeleeSkillSpec(spec) ? "突进" : "施法"}</div>
          <div class="dojo-seg impact" style="left:${pct(b.t2)};width:${pct(b.impact)}">命中 + 受击</div>
          <div class="dojo-seg afterglow" style="left:${pct(b.t3)};width:${pct(b.afterglow)}">回位</div>
        </div>
      </div>
      <div class="dojo-track">
        <span class="dojo-track-lbl">4 阶段 VFX 轨</span>
        <div class="dojo-track-lane" data-lane="vfx">
          <div class="dojo-seg windup" style="left:0;width:${pct(b.windup)}">1.蓄势 ${b.windup.toFixed(2)}s</div>
          <div class="dojo-seg travel" style="left:${pct(b.t1)};width:${pct(b.travel)}">2.弹道 ${b.travel.toFixed(2)}s</div>
          <div class="dojo-seg impact" style="left:${pct(b.t2)};width:${pct(b.impact)}">3.爆发 ${b.impact.toFixed(2)}s</div>
          <div class="dojo-seg afterglow" style="left:${pct(b.t3)};width:${pct(b.afterglow)}">4.余韵 ${b.afterglow.toFixed(2)}s</div>
        </div>
      </div>
      <div class="dojo-track">
        <span class="dojo-track-lbl">顿帧与震屏轨</span>
        <div class="dojo-track-lane" data-lane="impact">
          <div class="dojo-seg hitstop" style="left:${hitPct};width:${hsW}">顿帧 ${Math.round(b.hitstopSec * 1000)}ms</div>
          <div class="dojo-hit-pin" id="dojoHitPin" style="left:${hitPct}" title="拖拽微调打击帧偏移">◆</div>
        </div>
      </div>
      <div class="dojo-track">
        <span class="dojo-track-lbl">三拍 SFX 轨</span>
        <div class="dojo-track-lane" data-lane="sfx">
          <button type="button" class="dojo-sfx-pin" data-play-sfx="${windSfx}" style="left:0%">♪ ${windSfx.replace("sfx_", "")}</button>
          <button type="button" class="dojo-sfx-pin" data-play-sfx="${impSfx}" style="left:${hitPct}">💥 ${impSfx.replace("sfx_", "")}</button>
          ${tailSfx ? `<button type="button" class="dojo-sfx-pin" data-play-sfx="${tailSfx}" style="left:${pct(b.t3)}">〰 ${tailSfx.replace("sfx_", "")}</button>` : ""}
        </div>
      </div>
      <div class="dojo-playhead"></div>
    `;

    container.querySelectorAll("[data-play-sfx]").forEach((btn) => {
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        audioSync.playSfx(btn.dataset.playSfx, 0.92);
      });
    });

    container.querySelectorAll(".dojo-track-lane").forEach((lane) => {
      lane.addEventListener("pointerdown", (ev) => {
        if (ev.target.closest("#dojoHitPin") || ev.target.closest("[data-play-sfx]")) return;
        const seekAt = (e) => {
          const rect = lane.getBoundingClientRect();
          const u = clamp((e.clientX - rect.left) / Math.max(1, rect.width), 0, 1);
          playing = false;
          elapsedSec = u * b.totalSec;
          prevElapsedSec = elapsedSec;
          evaluateStageAt(elapsedSec, false);
        };
        seekAt(ev);
        const onMove = (e) => seekAt(e);
        const onUp = () => {
          window.removeEventListener("pointermove", onMove);
          window.removeEventListener("pointerup", onUp);
        };
        window.addEventListener("pointermove", onMove);
        window.addEventListener("pointerup", onUp);
      });
    });

    const hitPin = container.querySelector("#dojoHitPin");
    if (hitPin) {
      hitPin.addEventListener("pointerdown", (ev) => {
        ev.stopPropagation();
        const lane = hitPin.parentElement;
        const onMove = (e) => {
          const rect = lane.getBoundingClientRect();
          const u = clamp((e.clientX - rect.left) / Math.max(1, rect.width), 0, 1);
          const newOffset = Math.round(clamp(u * b.totalSec - b.t2, -0.18, 0.22) * 100) / 100;
          spec.hit_frame_offset_sec = newOffset;
          onHitOffsetChanged?.(newOffset);
          renderTimelineTracks(container);
          evaluateStageAt(elapsedSec, false);
        };
        const onUp = () => {
          window.removeEventListener("pointermove", onMove);
          window.removeEventListener("pointerup", onUp);
        };
        window.addEventListener("pointermove", onMove);
        window.addEventListener("pointerup", onUp);
      });
    }
    updatePlayheadUi(elapsedSec, b, 0);
  };

  const setSpec = (nextSpec, container) => {
    spec = nextSpec ? { ...nextSpec } : null;
    if (spec) audioSync.prewarm([spec.windup_sfx, spec.impact_sfx || spec.sfx_id, spec.tail_sfx]);
    if (container) renderTimelineTracks(container);
    evaluateStageAt(elapsedSec, false);
  };

  const replay = (withAudio = true) => {
    elapsedSec = 0;
    prevElapsedSec = -0.02;
    firedSfx = new Set();
    playing = true;
    evaluateStageAt(0, withAudio);
  };

  const tick = (dt) => {
    if (!spec || !playing) return;
    const b = computeDojoTimelineBounds(spec);
    prevElapsedSec = elapsedSec;
    elapsedSec += dt;
    if (elapsedSec >= b.totalSec) {
      elapsedSec = 0;
      prevElapsedSec = -0.02;
      firedSfx = new Set();
    }
    evaluateStageAt(elapsedSec, true);
  };

  const stepFrame = (deltaFrames) => {
    if (!spec) return;
    const b = computeDojoTimelineBounds(spec);
    playing = false;
    elapsedSec = clamp(elapsedSec + deltaFrames / 24, 0, b.totalSec);
    prevElapsedSec = elapsedSec;
    evaluateStageAt(elapsedSec, false);
  };

  const jumpToStage = (stageIdx) => {
    if (!spec) return;
    const b = computeDojoTimelineBounds(spec);
    const starts = [0, b.t1, b.hitTimeSec, b.t3];
    playing = false;
    elapsedSec = starts[clamp(stageIdx, 0, 3)] || 0;
    prevElapsedSec = elapsedSec;
    evaluateStageAt(elapsedSec, false);
  };

  const seekNorm = (u) => {
    if (!spec) return;
    const b = computeDojoTimelineBounds(spec);
    playing = false;
    elapsedSec = clamp(u, 0, 1) * b.totalSec;
    prevElapsedSec = elapsedSec;
    evaluateStageAt(elapsedSec, false);
  };

  return Object.freeze({
    setSpec,
    renderTimelineTracks,
    replay,
    tick,
    stepFrame,
    jumpToStage,
    seekNorm,
    setPlaying: (v) => { playing = Boolean(v); },
    isPlaying: () => playing,
    setFormation: (f) => { formation = f === "1v5" ? "1v5" : "1v1"; evaluateStageAt(elapsedSec, false); },
    getFormation: () => formation,
    setAudioEnabled: (v) => { audioEnabled = Boolean(v); },
    getElapsedSec: () => elapsedSec,
    getBounds: () => computeDojoTimelineBounds(spec),
    targetPositions,
  });
};
