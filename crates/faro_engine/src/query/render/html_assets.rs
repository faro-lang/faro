//! Static offline CSS stylesheet and minimal vanilla JS (3-lens tabs, CEX step scrubber with
//! non-step `E3` event support, theme toggle, and `file://` clipboard fallback) for single-file
//! Faro offline HTML artifacts.

/// Embedded offline CSS (zero external fonts, zero external URLs).
pub const INLINE_CSS: &str = r#"
:root {
  --bg: #f8fafc;
  --surface: #ffffff;
  --surface-2: #f1f5f9;
  --border: #cbd5e1;
  --text: #0f172a;
  --muted: #475569;
  --accent: #0284c7;
  --ok: #15803d;
  --ok-bg: #dcfce7;
  --fail: #dc2626;
  --fail-bg: #fee2e2;
  --env: #d97706;
  --env-bg: #fef3c7;
  --lock: #4f46e5;
  --opt-border: #d97706;
  --req-bg: #0f766e;
  --mono: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  --sans: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
}
[data-theme="dark"] {
  --bg: #0b1120;
  --surface: #111827;
  --surface-2: #1e293b;
  --border: #334155;
  --text: #f1f5f9;
  --muted: #94a3b8;
  --accent: #38bdf8;
  --ok: #4ade80;
  --ok-bg: #052e16;
  --fail: #f87171;
  --fail-bg: #450a0a;
  --env: #fbbf24;
  --env-bg: #451a03;
  --lock: #818cf8;
  --opt-border: #fbbf24;
  --req-bg: #14b8a6;
}
* { box-sizing: border-box; }
body { margin: 0; font-family: var(--sans); background: var(--bg); color: var(--text); line-height: 1.45; }
header.faro-hdr { background: var(--surface); border-bottom: 1px solid var(--border); padding: 14px 20px; position: sticky; top: 0; z-index: 20; }
.faro-hdr-top { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; }
.faro-title { font-size: 1.15rem; font-weight: 700; margin: 0; }
.faro-meta { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-top: 8px; font-size: 0.82rem; color: var(--muted); }
.pill { display: inline-block; padding: 2px 8px; border-radius: 999px; font-family: var(--mono); font-size: 0.78rem; border: 1px solid var(--border); background: var(--surface-2); }
.pill-ok { background: var(--ok-bg); color: var(--ok); border-color: var(--ok); font-weight: 600; }
.pill-fail { background: var(--fail-bg); color: var(--fail); border-color: var(--fail); font-weight: 600; }
.pill-warn { background: var(--env-bg); color: var(--env); border-color: var(--env); font-weight: 600; }
.pill-opt { border: 1.5px dashed var(--opt-border); color: var(--env); background: transparent; }
.pill-req { background: var(--req-bg); color: #ffffff; border-color: transparent; }
.pill-range { background: var(--surface-2); color: var(--accent); border-color: var(--accent); }
.pill-added { background: var(--ok-bg); color: var(--ok); border-color: var(--ok); }
.pill-removed { background: var(--fail-bg); color: var(--fail); border-color: var(--fail); }
.pill-modified { background: var(--env-bg); color: var(--env); border-color: var(--env); }
main { max-width: 1440px; margin: 0 auto; padding: 18px 20px 64px; }
.banner-warn { background: var(--env-bg); border: 1px solid var(--env); color: var(--text); padding: 10px 14px; border-radius: 8px; margin-bottom: 14px; font-size: 0.9rem; }
.banner-fail { background: var(--fail-bg); border: 1.5px solid var(--fail); color: var(--text); padding: 12px 14px; border-radius: 8px; margin: 12px 0 14px; font-size: 0.88rem; }
.fail-hdr { margin-bottom: 8px; font-size: 0.94rem; color: var(--fail); }
.fail-item { background: var(--surface); border: 1px solid var(--border); border-left: 4px solid var(--fail); border-radius: 6px; padding: 10px 12px; margin-top: 8px; }
.fail-item-top { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 8px; }
.fail-explain { margin: 6px 0 8px; font-size: 0.86rem; color: var(--text); }
.cex-mini-tbl { margin-top: 4px; font-size: 0.8rem; }
.cex-step-fail { background: var(--fail-bg); font-weight: 600; }
.lifeline-legend { display: flex; flex-wrap: wrap; gap: 10px; align-items: center; font-size: 0.8rem; color: var(--muted); margin: -6px 0 10px; }
.legend-chip { display: inline-block; padding: 1px 7px; border-radius: 999px; color: #ffffff; font-family: var(--mono); font-size: 0.74rem; font-weight: 700; }
.legend-create { background: var(--accent); }
.legend-discharge { background: var(--ok); }
.legend-leak { background: var(--fail); }
.lifeline-leak-notes { margin: 4px 0 12px; padding-left: 20px; font-size: 0.84rem; color: var(--text); }
.lifeline-leak-notes li { margin-bottom: 4px; }
.banner-info { background: var(--surface-2); border: 1px solid var(--accent); color: var(--text); padding: 10px 14px; border-radius: 8px; margin-bottom: 14px; font-size: 0.9rem; }
.tabs { display: flex; flex-wrap: wrap; gap: 6px; margin: 16px 0; border-bottom: 1px solid var(--border); padding-bottom: 8px; }
.tab-btn { border: 1px solid var(--border); background: var(--surface); color: var(--text); padding: 7px 14px; border-radius: 8px; cursor: pointer; font-weight: 600; font-size: 0.88rem; }
.tab-btn.active { background: var(--accent); color: #ffffff; border-color: var(--accent); }
.lens-panel { display: none; }
.lens-panel.active { display: block; }
.card { background: var(--surface); border: 1px solid var(--border); border-radius: 10px; padding: 14px 16px; margin-bottom: 16px; }
.card h2, .card h3 { margin: 0 0 10px; font-size: 1rem; }
.card-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(340px, 1fr)); gap: 14px; }
.card.faro-added { border-left: 4px solid var(--ok); }
.card.faro-removed { border-left: 4px solid var(--fail); opacity: 0.85; }
.card.faro-modified { border-left: 4px solid var(--env); }
.svg-wrap { overflow-x: auto; background: var(--surface-2); border: 1px solid var(--border); border-radius: 8px; padding: 10px; margin-bottom: 12px; }
.faro-svg { max-width: 100%; height: auto; display: block; color: var(--muted); }
.faro-cluster rect { fill: var(--surface); stroke: var(--border); stroke-width: 1.5; stroke-dasharray: 4 3; }
.faro-comp-lane rect { fill: var(--env-bg); fill-opacity: 0.28; stroke: var(--env); }
.faro-cluster-title { font-size: 11px; font-weight: 700; fill: var(--muted); font-family: var(--mono); }
.faro-node rect { fill: var(--surface); stroke: var(--border); stroke-width: 1.6; }
.faro-node.faro-kind-schema rect { fill: var(--surface-2); stroke: var(--accent); }
.faro-node.faro-global rect { stroke: var(--env); stroke-width: 2.2; }
.faro-node.faro-step-comp rect { stroke: var(--env); stroke-dasharray: 4 2; }
.faro-node.faro-step-ext rect { stroke: var(--accent); stroke-width: 2.2; }
.faro-node.faro-term-ok rect { fill: var(--ok-bg); stroke: var(--ok); }
.faro-node.faro-term-fail rect { fill: var(--fail-bg); stroke: var(--fail); }
.faro-node.faro-term-env rect { fill: var(--env-bg); stroke: var(--env); }
.faro-node.faro-state-init rect { stroke: var(--accent); stroke-width: 2.6; }
.faro-node.faro-svg-added rect { fill: var(--ok-bg); stroke: var(--ok); stroke-width: 2.4; }
.faro-node.faro-svg-removed rect { fill: var(--fail-bg); stroke: var(--fail); stroke-dasharray: 4 3; }
.faro-node.faro-svg-modified rect { fill: var(--env-bg); stroke: var(--env); stroke-width: 2.4; }
.faro-node.cex-active rect { fill: var(--fail-bg) !important; stroke: var(--fail) !important; stroke-width: 3.4 !important; }
.faro-node-title { font-size: 12px; font-weight: 700; fill: var(--text); font-family: var(--mono); }
.faro-node-sub { font-size: 10px; fill: var(--muted); font-family: var(--mono); }
.faro-edge path { stroke: currentColor; stroke-width: 1.5; }
.faro-edge.faro-dashed path { stroke-dasharray: 5 4; }
.faro-edge-ok path { stroke: var(--ok); }
.faro-edge-fail path { stroke: var(--fail); }
.faro-edge-env path { stroke: var(--env); }
.faro-edge.faro-cycle path { stroke: var(--fail); stroke-width: 2.6; }
.faro-edge.faro-svg-added path { stroke: var(--ok); stroke-width: 2.2; }
.faro-edge.faro-svg-removed path { stroke: var(--fail); stroke-width: 2.0; stroke-dasharray: 4 3; }
.faro-edge.faro-svg-modified path { stroke: var(--env); stroke-width: 2.2; }
.faro-edge-label { font-size: 10px; fill: var(--muted); font-family: var(--mono); }
.faro-lock-label { font-size: 10px; fill: #ffffff; font-weight: 700; font-family: var(--mono); }
.faro-lifeline-col, .faro-lifeline-name { font-size: 11px; fill: var(--text); font-family: var(--mono); }
.faro-lifeline-track { stroke: var(--border); stroke-width: 1.5; }
.faro-obl-leaked .faro-lifeline-name { fill: var(--fail); font-weight: 700; }
.faro-obl-pill-create { fill: var(--accent); }
.faro-obl-pill-discharge { fill: var(--ok); }
.faro-obl-pill-leak { fill: var(--fail); }
.faro-obl-sym { font-size: 10px; fill: #ffffff; font-weight: 700; font-family: var(--mono); }
table.faro-tbl { width: 100%; border-collapse: collapse; font-size: 0.84rem; }
table.faro-tbl th, table.faro-tbl td { text-align: left; padding: 6px 8px; border-bottom: 1px solid var(--border); vertical-align: top; }
table.faro-tbl th { font-size: 0.78rem; color: var(--muted); text-transform: uppercase; letter-spacing: 0.03em; }
code, pre { font-family: var(--mono); font-size: 0.82rem; }
pre.code-block { background: var(--surface-2); border: 1px solid var(--border); border-radius: 8px; padding: 10px; overflow-x: auto; white-space: pre; }
.diff-add { color: var(--ok); display: inline; }
.diff-del { color: var(--fail); display: inline; }
.diff-hunk { color: var(--accent); display: inline; font-weight: 600; }
details { margin-top: 8px; }
summary { cursor: pointer; font-weight: 600; font-size: 0.86rem; color: var(--accent); }
.btn-sm { padding: 4px 10px; border-radius: 6px; border: 1px solid var(--border); background: var(--surface-2); color: var(--text); cursor: pointer; font-size: 0.8rem; }
.cex-bar { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-bottom: 10px; }
.cex-step-item { padding: 5px 8px; border-radius: 6px; cursor: pointer; font-family: var(--mono); font-size: 0.8rem; border: 1px solid transparent; }
.cex-step-item.active { background: var(--fail-bg); border-color: var(--fail); font-weight: 600; }
.muted { color: var(--muted); font-size: 0.84rem; }
@media print { .tabs, .btn-sm { display: none; } .lens-panel { display: block !important; } }
"#;

/// Embedded offline vanilla JS (tabs, CEX scrubber handling non-step `E3` events, theme toggle,
/// and `file://`-compatible copy button).
pub const INLINE_JS: &str = r#"
(function () {
  var root = document.documentElement;
  var themeBtn = document.getElementById("faro-theme-btn");
  if (window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches) {
    root.setAttribute("data-theme", "dark");
  }
  if (themeBtn) {
    themeBtn.addEventListener("click", function () {
      var next = root.getAttribute("data-theme") === "dark" ? "light" : "dark";
      root.setAttribute("data-theme", next);
    });
  }

  var tabs = document.querySelectorAll(".tab-btn[data-lens]");
  var panels = document.querySelectorAll(".lens-panel[data-lens]");
  tabs.forEach(function (btn) {
    btn.addEventListener("click", function () {
      var target = btn.getAttribute("data-lens");
      tabs.forEach(function (b) { b.classList.toggle("active", b === btn); });
      panels.forEach(function (p) { p.classList.toggle("active", p.getAttribute("data-lens") === target); });
    });
  });

  function copyText(text, btn) {
    function done(ok) {
      var prev = btn.textContent;
      btn.textContent = ok ? "Copied" : "Copy failed";
      setTimeout(function () { btn.textContent = prev; }, 1400);
    }
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(function () { done(true); }, function () {
        fallbackCopy(text, done);
      });
    } else {
      fallbackCopy(text, done);
    }
  }
  function fallbackCopy(text, cb) {
    try {
      var ta = document.createElement("textarea");
      ta.value = text;
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.focus();
      ta.select();
      var ok = document.execCommand("copy");
      document.body.removeChild(ta);
      cb(!!ok);
    } catch (_e) {
      cb(false);
    }
  }
  document.querySelectorAll(".copy-mmd-btn").forEach(function (btn) {
    btn.addEventListener("click", function () {
      var targetId = btn.getAttribute("data-copy-target");
      var el = targetId ? document.getElementById(targetId) : null;
      if (el) { copyText(el.textContent || "", btn); }
    });
  });

  var dataEl = document.getElementById("faro-cex-data");
  if (!dataEl) { return; }
  var cexList = [];
  try { cexList = JSON.parse(dataEl.textContent || "[]"); } catch (_e) { return; }
  if (!cexList.length) { return; }

  var sel = document.getElementById("faro-cex-select");
  var stepListEl = document.getElementById("faro-cex-steps");
  var detailEl = document.getElementById("faro-cex-detail");
  var curCex = 0;
  var curStep = 0;

  function highlightStep(svgStepId) {
    document.querySelectorAll(".faro-node.cex-active").forEach(function (n) {
      n.classList.remove("cex-active");
    });
    if (!svgStepId) { return; }
    document.querySelectorAll(".faro-node[data-step-id]").forEach(function (n) {
      if (n.getAttribute("data-step-id") === svgStepId) {
        n.classList.add("cex-active");
      }
    });
  }

  function renderCex() {
    var cex = cexList[curCex];
    if (!cex) { return; }
    if (curStep >= cex.steps.length) { curStep = Math.max(0, cex.steps.length - 1); }
    if (stepListEl) {
      stepListEl.innerHTML = "";
      cex.steps.forEach(function (s, idx) {
        var div = document.createElement("div");
        div.className = "cex-step-item" + (idx === curStep ? " active" : "");
        div.textContent = s.index + ". A" + s.actor + " [" + s.flow + "." + s.step + "] " + s.action;
        div.addEventListener("click", function () { curStep = idx; renderCex(); });
        stepListEl.appendChild(div);
      });
    }
    var st = cex.steps[curStep];
    highlightStep(st ? st.svg_step_id : null);
    if (detailEl) {
      if (!st) {
        detailEl.textContent = cex.code + ": " + cex.message;
      } else {
        var extra = st.svg_step_id ? "" : " (runtime/env event — no flow step node)";
        var stateTxt = st.state_summary ? " | state: " + st.state_summary : "";
        detailEl.textContent = cex.code + " (" + cex.message + ") — Step " + st.index + "/" + cex.steps.length +
          " · Actor " + st.actor + " · " + st.flow + "." + st.step + extra + " · " + st.action + stateTxt;
      }
    }
  }

  document.querySelectorAll(".cex-jump-btn[data-cex-idx]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      var idx = parseInt(btn.getAttribute("data-cex-idx"), 10) || 0;
      curCex = idx;
      if (sel) { sel.value = String(idx); }
      var cex = cexList[curCex];
      curStep = cex && cex.steps.length ? cex.steps.length - 1 : 0;
      renderCex();
      if (sel && sel.scrollIntoView) { sel.scrollIntoView({ behavior: "smooth", block: "center" }); }
    });
  });

  if (sel) {
    sel.addEventListener("change", function () {
      curCex = parseInt(sel.value, 10) || 0;
      curStep = 0;
      renderCex();
    });
  }
  var bFirst = document.getElementById("cex-first");
  var bPrev = document.getElementById("cex-prev");
  var bNext = document.getElementById("cex-next");
  var bLast = document.getElementById("cex-last");
  if (bFirst) { bFirst.addEventListener("click", function () { curStep = 0; renderCex(); }); }
  if (bPrev) { bPrev.addEventListener("click", function () { curStep = Math.max(0, curStep - 1); renderCex(); }); }
  if (bNext) {
    bNext.addEventListener("click", function () {
      var len = (cexList[curCex] && cexList[curCex].steps.length) || 1;
      curStep = Math.min(len - 1, curStep + 1);
      renderCex();
    });
  }
  if (bLast) {
    bLast.addEventListener("click", function () {
      var len = (cexList[curCex] && cexList[curCex].steps.length) || 1;
      curStep = Math.max(0, len - 1);
      renderCex();
    });
  }
  renderCex();
})();
"#;
