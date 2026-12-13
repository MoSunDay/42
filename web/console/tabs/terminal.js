/**
 * Interactive Web CUI terminal with command history and quick command chips.
 */

import { state, $ } from "../state.js";
import { refreshAll } from "../router.js";

export function appendTerm(cls, text) {
  const div = document.createElement("div");
  div.className = cls;
  div.textContent = text;
  $("termOutput").appendChild(div);
  $("termOutput").scrollTop = $("termOutput").scrollHeight;
}

export async function runTermCommand(cmd) {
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

export function bindTerminalEvents() {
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
}
