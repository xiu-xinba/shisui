# 拾穗「证据账簿」Batch 3 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Finish the evidence-ledger redesign: make the data-health/update surfaces readable and consistent, update the stale UX/DESIGN docs, and record the final cross-size, theme, compact, zoom, and keyboard acceptance.

**Architecture:** No new framework or data layer. Batch 3 is a small settings/sheet polish plus documentation and final verification. Batch 1 shell and Batch 2 pages are already complete.

**Tech Stack:** Native HTML/CSS/JS, PowerShell `scripts/test.ps1`, headless Edge CDP, System.Drawing for comparison images.

**Spec:** `docs/superpowers/specs/2026-12-09-shisui-evidence-ledger-design.md`

## Global Constraints

- Branch `ui/evidence-ledger`; base `0a1bc11`; no `src-tauri/`, installer, version, or release changes.
- Preserve all existing settings/update/AI contracts; no credential changes.
- Docs must describe the actual delivered UI, not aspirational behavior.
- Final acceptance must distinguish simulated DPR from real WebView2 scaling (`NOT_RUN` when not executed).

---

### Task 11: Settings data health and update sheet clarity

**Files:**
- Modify: `src/app.js:5859-5914,5951-6101,6252-6296`
- Modify: `src/layout.css` (health/update/sheet action rules)

**Interfaces:**
- Keeps `packStatusHtml`, `packHealthHtml`, `renderDataPanel`, `renderUpdateSheet`.
- Produces: `.health-summary`, `.health-details`, `.update-flow`.

- [ ] **Step 1: Add a data-health summary above the source rows**

Replace `packHealthHtml`’s returned markup with:

```js
const available = view.sources.filter((s) => s.status === "available").length;
const summary = `${view.modeLabel} · 来源 ${view.sources.length} 项（可用 ${available}）${view.gaps.length ? ` · 缺口 ${view.gaps.length} 项` : ""}${view.packId ? ` · Pack ${view.packId}${view.packAsOf ? `（as_of ${view.packAsOf}）` : ""}` : ""}`;
return `<div class="health-summary" role="status">${esc(summary)}</div>
  ${error ? `<div class="settings-status err">${esc(error)}</div>` : ""}
  <details class="health-details"><summary>逐来源明细（${view.sources.length} 项）</summary>
    <div class="report-status">${view.sources.map((s) => `<div class="rs-kv"><span class="k">${esc(s.label || s.key)}</span><span class="v">${esc(RM.statusLabel(s.status) || "未知")} · ${esc(s.originLabel)} · 数据日期 ${esc(s.dataDate || "—")} · ${esc(s.reason || "—")}</span></div>`).join("")}
    ${view.gaps.length ? `<div class="rs-note">缺口：${esc(view.gaps.join("；"))}</div>` : ""}
    </div>
  </details>`;
```

Keep the demo/empty branches.

- [ ] **Step 2: Make the data directory path readable and copyable**

In `refresh`’s data status markup, replace the inline ellipsis path with:

```js
<div class="rs-kv data-path-row"><span class="k">数据目录</span><span class="v"><code class="data-path">${esc(st.data_dir)}</code></span></div>
```

After writing the status HTML, bind:

```js
$("#copy-data-dir")?.addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(st.data_dir);
    setMsg("数据目录已复制。", "settings-status ok");
  } catch (e) {
    setMsg("剪贴板不可用，请手动选择路径。", "settings-status");
  }
});
```

Add a small `复制路径` button inside the row; use `data-path` class with `overflow-wrap:anywhere`.

- [ ] **Step 3: Add an update flow strip**

In `renderUpdateSheet`, before the version row, add:

```js
const step = state.updatePhase === "installing" ? 4 : state.updatePhase === "verifying" ? 3 : info?.available ? 2 : 1;
const flow = `<ol class="update-flow" aria-label="更新步骤">${["检查", "确认版本", "校验", "安装"].map((label, i) => `<li data-state="${i + 1 < step ? "done" : i + 1 === step ? "current" : "next"}">${i + 1} ${label}</li>`).join("")}</ol>`;
```

Insert `${flow}` at the start of both available/up-to-date bodies. It is visual guidance only.

- [ ] **Step 4: Sticky sheet actions**

Add:

```css
.sheet > .sheet-actions, .sheet .sheet-actions {
  position: sticky;
  bottom: 0;
  z-index: 2;
  background: var(--surface);
  padding-top: 10px;
  border-top: 1px solid var(--hairline);
}
.data-path { display: block; max-width: 100%; white-space: normal; overflow-wrap: anywhere; user-select: text; }
.health-summary { padding: 6px 0; color: var(--label-2); font-size: 12px; overflow-wrap: anywhere; }
.health-details { margin-top: 4px; }
.health-details summary { cursor: pointer; color: var(--label-3); font-size: 11.5px; }
.update-flow { display: flex; flex-wrap: wrap; gap: 6px; margin: 4px 0 10px; padding: 0; list-style: none; color: var(--label-3); font-size: 11px; }
.update-flow li { padding: 3px 7px; border: 1px solid var(--hairline); border-radius: var(--radius-control); }
.update-flow li[data-state="current"] { color: var(--label); border-color: var(--accent-ink); background: var(--selection); }
.update-flow li[data-state="done"] { color: var(--label-2); }
```

- [ ] **Step 5: Verify**

`node --check src/app.js`; headless file:// demo at 980/1280: data health summary + details; data path wraps without horizontal overflow; update sheet flow/actions visible; no lost Pack/update actions.

- [ ] **Step 6: Commit**

```bash
git add src/app.js src/layout.css
git commit -m "feat(ui): summarize data health and clarify update steps"
```

---

### Task 12: UX documentation and final acceptance

**Files:**
- Modify: `UX-CONTRACT.md`, `DESIGN.md`
- Create: `docs/acceptance/shisui/ui-evidence-ledger/batch3-report.md`
- Create: `docs/acceptance/shisui/ui-evidence-ledger/screens/batch3-*.png`
- Create: comparison images under `docs/acceptance/shisui/ui-evidence-ledger/compare/` (optional; keep size reasonable)

- [ ] **Step 1: Update `UX-CONTRACT.md`**

Correct at least:
- Top-level pages: 总览/持仓/研判/罗盘/每日研判 + 设置; rail expanded 216/collapsed 56.
- Shell: page head + context bar (date/source/mode/refresh); one page status per page; footer no source.
- Overview: ledger → focus + market key evidence → full evidence; market-unavailable local holdings state.
- Holdings: compact ledger, table-first, adjacent detail at ≥1280, review/notes below table, search no-result clear.
- Compass: ≥1280 list 340–380 + sticky evidence; <1280 2-column list + scroll/focus + back.
- Import: source → preview → confirm, sticky confirm bar, freeze/OCR review unchanged.
- Research: summary strip, chart metadata, five workbench steps.
- Daily report: task/last-run/latest report cards, busy/failure feedback.
- Settings: data health summary + details, update flow, sticky sheet actions.
- State semantics: one failure, true zero vs missing/stale, demo badge.
- Known boundaries: 980 first-screen targets and NOT_RUN native/zoom.

- [ ] **Step 2: Update `DESIGN.md`**

Correct rail sizes (216/56), page order, reading order for the five pages, new primitives (`.context-bar`, `.page-status`, `.ledger`, `.split-workbench`, `.import-confirm`, `.report-state-grid`, `.health-summary`), and the 980/1280 breakpoints. Keep the palette/typography commitments.

- [ ] **Step 3: Final acceptance**

Run `scripts/test.ps1`; record `TEST_OK` and counts.
Headless Edge/file:// at 980×640, 1280×820, 1440×900; dark/light; compact; rail expanded/collapsed. Capture overview/holdings/detail/compass/import/research/report/settings at least once per size/theme matrix (can reuse Batch 1/2 screenshots where unchanged, but state that).
Simulate DPR 125/150 (`Emulation.setDeviceMetricsOverride` deviceScaleFactor) and record as simulated; real WebView2 zoom `NOT_RUN`.
Keyboard: Tab/Enter on compass pick, back-to-list, holdings modal focus return, import confirm, report busy/failure, settings update sheet.
Record `NOT_RUN`: native file dialog, real WebView2 125/150%, real `--serve` recovery, real scheduled task/update install.

- [ ] **Step 4: Comparison images**

Create before/after composites for the pages changed in Batch 1/2 at 980 dark+light (overview, holdings, compass, import, research, report). Use the baseline screenshots already in `target/ui-audit/out` and the acceptance `screens/`; store under `target/ui-compare/` or docs compare folder. Do not commit oversized duplicates if the existing Batch 1/2 screenshots suffice; link them in the report.

- [ ] **Step 5: Commit**

```bash
git add UX-CONTRACT.md DESIGN.md docs/acceptance/shisui/ui-evidence-ledger
git commit -m "docs(ui): align UX docs and record batch 3 acceptance"
```

---

## Self-Review

- **Spec coverage:** Task 11 covers settings/data health/update sheet; Task 12 covers UX docs and the full-size/zoom/keyboard acceptance. No product code beyond settings/sheet.
- **No placeholders:** Code/CSS and acceptance commands are concrete.
- **Contracts:** No data-layer, AI-key, update-signature, import, or report semantics changed.
- **Known tight spot:** sticky `.sheet-actions` must not cover form fields; verify at 980 and keep a bottom padding on the sheet body if needed.
