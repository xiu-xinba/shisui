# 拾穗「证据账簿」Batch 2 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Finish the remaining page-level Batch 2 surfaces: a three-step import sheet with a visible confirmation bar, a research first screen that keeps summary/tabs/chart metadata adjacent, and a daily-report page organized as task / last run / latest report with clear manual feedback.

**Architecture:** Keep the existing native HTML/CSS/JS and all data contracts. Reuse the Batch 1 shell (`.page-head`, `.context-bar`, `.page-status`) and compose new page sections from existing cards/buttons. No Rust, installer, version, or release changes.

**Tech Stack:** Native HTML/CSS/JS, ECharts, Node `node:test`, PowerShell `scripts/test.ps1`, headless Edge CDP for geometry/screenshots.

**Spec:** `docs/superpowers/specs/2026-12-09-shisui-evidence-ledger-design.md`

## Global Constraints

- Baseline `8cccc10`; Batch 1 is on `ui/evidence-ledger` at `1424e8a`; S7–S9 are NOT merged.
- Work in `.worktrees/evidence-ledger`, branch `ui/evidence-ledger`.
- Do not touch `src-tauri/`, `installer/`, versions, or release artifacts.
- Preserve: holdings commit queue, shared quotes, amount precision, OCR confirmation, async invalidation, AI outbound scope, update signature checks, compass certification.
- Preserve: import batch/run IDs, commit freeze, draft restoration, OCR per-row review and field-edit reset; research evidence/reference IDs, AI guard, discipline save; report task toggle/reveal/last-run semantics.
- No framework or runtime dependency. No advice, targets, position sizing, or return promises.
- Verify 980×640, 1280×820, 1440×900; dark/light; compact; rail states. No page-level horizontal overflow.

---

### Task 7: Import three-step sheet and confirmation bar

**Files:**
- Modify: `src/app.js:2169-2220,2502-2680`
- Modify: `src/layout.css` (import sheet rules near the existing `.import-*` block)

**Interfaces:**
- Produces: `syncImportSteps()`.
- Keeps: `renderImportShell`, `renderImportResult`, `mergePreview`, `pickAndParseHoldingsFile`, `pickAndRecognize`, `state.ocr`, `importCommitPending`.

- [ ] **Step 1: Add the step header and confirmation container**

In `renderImportShell`, after the top description, add:

```html
<ol class="import-steps" aria-label="导入步骤">
  <li class="import-step" data-import-step="1"><b>1</b><span>选择来源</span></li>
  <li class="import-step" data-import-step="2"><b>2</b><span>核对预览</span></li>
  <li class="import-step" data-import-step="3"><b>3</b><span>确认合并</span></li>
</ol>
```

After `<div class="import-work" id="import-work">…</div>`, add:

```html
<div id="import-confirm" class="import-confirm"></div>
```

- [ ] **Step 2: Add `syncImportSteps()`**

```js
function syncImportSteps() {
  const current = hasOcrBatch() ? 2 : 1;
  document.querySelectorAll("[data-import-step]").forEach((el) => {
    const n = Number(el.dataset.importStep);
    el.dataset.state = n < current ? "done" : n === current ? "current" : "next";
    if (n === current) el.setAttribute("aria-current", "step");
    else el.removeAttribute("aria-current");
  });
  const bar = $("#import-confirm");
  if (bar && !hasOcrBatch()) bar.innerHTML = "";
}
```

Call it at the end of `renderImportShell` and `renderImportResult`, and after `setOcrBatch(emptyOcrBatch())` in the clear handler.

- [ ] **Step 3: Move merge/clear into the confirmation bar**

In `renderImportResult`, remove the `btn-merge`/`btn-clear-ocr` buttons from `.card-head` and render the bar instead:

```js
const confirm = $("#import-confirm");
if (confirm) {
  confirm.innerHTML = `<div class="import-confirm-summary" id="import-confirm-summary">${esc(metaText || "可直接修改再入库")}</div>
    <div class="import-confirm-actions">
      <button id="btn-clear-ocr" class="btn btn-ghost btn-sm">清空</button>
      <button id="btn-merge" class="btn btn-primary btn-sm">${icon("check")}合并到持仓</button>
    </div>`;
  $("#btn-merge")?.addEventListener("click", mergePreview);
  $("#btn-clear-ocr")?.addEventListener("click", clearImportBatch);
}
```

Add a named clear function with the existing body (move it out of the old inline handler):

```js
function clearImportBatch() {
  state.ocr.runId = ++ocrRunSeq;
  state.ocr.busy = false;
  state.ocr.pendingKind = null;
  setPickDisabled(false);
  setOcrSpin(false);
  setOcrBatch(emptyOcrBatch());
  clearImportError();
  const pv = $("#import-preview");
  if (pv) pv.innerHTML = emptyImportHtml();
  const imgBox = $("#import-image");
  if (imgBox) imgBox.innerHTML = "";
  const notice = $("#import-notice");
  if (notice) notice.innerHTML = "";
  const raw = $("#import-raw");
  if (raw) raw.innerHTML = "";
  setOcrStatus("文件导入优先 · OCR 备用");
  syncImportSteps();
}
```

- [ ] **Step 4: Update the confirmation summary in place**

In `updateCounts`, after updating `.card-sub` and the pending hint, update:

```js
const confirmSub = $("#import-confirm-summary");
if (confirmSub) confirmSub.textContent = counts.text || "可直接修改再入库";
```

The summary already contains source, data date, file modified time, added/updated/skipped/pending/unreviewed from `buildCounts()`; keep that single source of truth.

- [ ] **Step 5: Add CSS**

```css
.import-steps { display: flex; gap: 8px; margin: 8px 0 12px; padding: 0; list-style: none; }
.import-step { display: flex; align-items: center; gap: 6px; padding: 5px 9px; border: 1px solid var(--hairline); border-radius: var(--radius-control); color: var(--label-3); font-size: 11.5px; }
.import-step b { display: inline-grid; place-items: center; width: 17px; height: 17px; border: 1px solid currentColor; border-radius: 50%; font-size: 10px; }
.import-step[data-state="done"] { color: var(--label-2); }
.import-step[data-state="current"] { color: var(--label); border-color: var(--accent-ink); background: var(--selection); }
.import-confirm { position: sticky; bottom: 0; z-index: 2; display: flex; flex-wrap: wrap; align-items: center; gap: 10px; margin-top: 12px; padding: 10px 0 4px; border-top: 1px solid var(--hairline); background: var(--surface); }
.import-confirm-summary { flex: 1; min-width: 220px; color: var(--label-2); font-size: 12px; line-height: 1.5; }
.import-confirm-actions { display: flex; gap: 8px; }
```

- [ ] **Step 6: Verify**

Run `node --check src/app.js`. Open the import sheet in headless Edge/file:// demo at 980×640 and 1280×820:
- steps show 1 current with no batch, 2 current after a preview;
- confirm bar shows source/date/file-modified/counts and merge/clear;
- merge button remains disabled/frozen while `importCommitPending`;
- clearing resets steps and bar;
- no duplicate `#btn-merge`/`#btn-clear-ocr` IDs.

- [ ] **Step 7: Commit**

```bash
git add src/app.js src/layout.css
git commit -m "feat(ui): organize import into source, preview, and confirm"
```

---

### Task 8: Research summary, chart metadata, workbench steps

**Files:**
- Modify: `src/app.js:3088-3193,3299-3338,2836-2923`
- Modify: `src/research.css` (summary/chart/workbench step rules)

**Interfaces:**
- Consumes: `marketProvenanceText()`, `RM.dataModeLabel`, existing `model.evalDate`, `state.market.idx_points`.
- Produces: compact `.research-summary`, `.chart-meta`, `.workbench-steps`.

- [ ] **Step 1: Replace the tall conclusion card with a summary strip**

In `renderResearch`, replace the `.conclusion-card` block with:

```js
<section class="research-summary rs-card" aria-label="研判摘要">
  <div class="research-summary-head">
    ${chip(model.badge, badgeToneOf(model.badge))}
    <span class="conclusion-meta">评估日 ${esc(model.evalDate || "—")} · 观察 ${model.marketObs.length} 条${model.conflicts.length ? ` · 冲突 ${model.conflicts.length} 条` : ""}</span>
    ${state.market.data_mode ? `<span class="chip chip-dim">${esc(RM.dataModeLabel(state.market.data_mode))}</span>` : ""}
    <span class="spacer"></span>
    <button class="btn btn-ghost btn-sm" id="rs-ai">${icon("sparkle")}AI 解读</button>
  </div>
  <p class="research-summary-text">${esc(model.summary)}</p>
  <details class="research-summary-details">
    <summary>风险与口径（${risks.length} 项规则${model.conflicts.length ? ` · ${model.conflicts.length} 条冲突` : ""}）</summary>
    ${model.conflicts.map((c) => `<div class="ov-risk warn">${esc(c)}</div>`).join("")}
    ${risks.length ? risks.map((r) => `<div class="ov-risk warn">【${esc(r.level)}】${esc(r.text)}</div>`).join("") : `<div class="ov-risk">各风险规则均未触发，市场处于常规波动区间。</div>`}
    <div class="rs-note">本工具只陈述证据与缺口，不提供交易建议；技术指标归入「技术观察」，与估值证据并列、互不改写。</div>
  </details>
</section>
```

- [ ] **Step 2: Add chart metadata and an empty-series message**

In `rsSentiment`, before `<div id="idx-chart">` add:

```js
<div class="chart-meta">
  <span>沪深300</span><span>日线 · 收盘点位（点）</span><span>未复权价格</span>
  <span>来源 ${esc(marketProvenanceText())}</span><span>截至 ${esc(model.evalDate || "—")}</span>
</div>
```

If `!Array.isArray(m.idx_points) || m.idx_points.length < 2`, render:

```html
<div class="rs-empty">指数日线序列不可用；请刷新行情或在「数据与缓存」查看来源。</div>
```

instead of `#idx-chart`; keep the chart container when data exists. Ensure `renderIndexChart` still returns silently if the div is absent.

- [ ] **Step 3: Add workbench step strip**

At the top of `researchWorkbenchHtml`, after the toolbar, insert:

```js
<ol class="workbench-steps" aria-label="研报步骤">
  <li data-state="${snapshot ? "done" : "current"}">1 选范围</li>
  <li data-state="${snapshot ? "done" : "next"}">2 证据快照</li>
  <li data-state="${report ? "done" : snapshot ? "current" : "next"}">3 生成</li>
  <li data-state="${report ? "current" : "next"}">4 核对引用</li>
  <li data-state="next">5 保存/导出</li>
</ol>
```

This is visual guidance only; no new state or command.

- [ ] **Step 4: CSS**

```css
.research-summary { padding: 12px 16px; }
.research-summary-head { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; }
.research-summary-text { margin: 6px 0 0; color: var(--label-2); font-size: 13px; line-height: 1.65; text-wrap: pretty; }
.research-summary-details { margin-top: 6px; }
.research-summary-details summary { cursor: pointer; color: var(--label-3); font-size: 11.5px; }
.research-mode { margin-bottom: 10px; }
.research-tabs-wrap { margin: 10px 0 8px; }
.chart-meta { display: flex; flex-wrap: wrap; gap: 4px 12px; margin: 2px 0 6px; color: var(--label-3); font-size: 11px; }
.rs-empty { padding: 20px 0; color: var(--label-3); font-size: 12.5px; }
.workbench-steps { display: flex; flex-wrap: wrap; gap: 6px; margin: 4px 0 10px; padding: 0; list-style: none; color: var(--label-3); font-size: 11px; }
.workbench-steps li { padding: 3px 7px; border: 1px solid var(--hairline); border-radius: var(--radius-control); }
.workbench-steps li[data-state="current"] { color: var(--label); border-color: var(--accent-ink); background: var(--selection); }
.workbench-steps li[data-state="done"] { color: var(--label-2); }
```

- [ ] **Step 5: Verify**

Run `node --check src/app.js`. Headless 980×640:
- tabs and first evidence row are visible in the first screen;
- summary details remain expandable; AI button works;
- chart metadata shows index/period/unit/source/as-of;
- missing `idx_points` shows the empty message, not a blank chart.
At 1280×820 confirm no horizontal overflow and the chart axes/legend render after theme/period switches.

- [ ] **Step 6: Commit**

```bash
git add src/app.js src/research.css
git commit -m "feat(ui): compact research summary and chart context"
```

---

### Task 9: Daily report task / last-run / latest-report grid

**Files:**
- Modify: `src/app.js:4765-4894`
- Modify: `src/layout.css` (report status rules)

**Interfaces:**
- Consumes: `reportStatusHtml(st)`, `wireReportPanel()`.
- Produces: `.report-state-grid`, `.report-state-card`, manual generation feedback.

- [ ] **Step 1: Replace `reportStatusHtml` with three cards**

```js
function reportStatusHtml(st) {
  const dateText = st.latest_report_date
    ? `${st.latest_report_date.slice(0, 4)}-${st.latest_report_date.slice(4, 6)}-${st.latest_report_date.slice(6, 8)}`
    : "";
  const fileName = st.latest_report ? st.latest_report.split(/[\\/]/).pop() : "";
  const taskDisabled = IS_SERVE
    ? ' disabled title="计划任务请在桌面版设置" aria-label="计划任务请在桌面版设置"'
    : "";
  return `<div class="report-state-grid">
    <article class="report-state-card">
      <h3>自动任务</h3>
      <p class="report-state-value">${st.task_enabled ? "已开启" : "未开启"}</p>
      <p class="report-state-meta">每个交易日 16:10（工作日触发；非交易日自动跳过）</p>
      <button class="btn btn-ghost btn-sm" id="btn-toggle-task"${taskDisabled}>${st.task_enabled ? "关闭每日任务" : "开启每日任务"}</button>
    </article>
    <article class="report-state-card">
      <h3>最近一次运行</h3>
      <p class="report-state-value">${st.last_run ? "成功" : "暂无成功记录"}</p>
      ${st.last_error ? `<p class="settings-status err">${esc(st.last_error)}</p>` : `<p class="report-state-meta">没有新的失败记录。</p>`}
      <p class="report-state-meta">生成失败可直接重试；不会覆盖已生成的报告。</p>
    </article>
    <article class="report-state-card">
      <h3>最近成功报告</h3>
      <p class="report-state-value">${fileName ? esc(dateText || "日期未知") : "还没有报告"}</p>
      <p class="report-state-meta">${fileName ? `<span class="num" title="${esc(st.latest_report)}">${esc(fileName)}</span>` : "首次生成后会出现在这里。"}</p>
      ${fileName ? `<button class="btn btn-quiet btn-sm" id="btn-open-latest" data-report-path="${esc(st.latest_report)}" title="在资源管理器中显示该报告">在文件夹中显示</button>` : ""}
    </article>
  </div>
  ${st.latest_write_error ? `<div class="rs-note" style="color:var(--hold)">latest.md 快照更新失败：${esc(st.latest_write_error)}（按日期的报告已生成）</div>` : ""}`;
}
```

Keep `btn-toggle-task`/`btn-open-latest` IDs and `wireReportPanel` handlers.

- [ ] **Step 2: Make manual generation feedback explicit**

In `wireReportPanel`, when generating:

```js
if (btn) { btn.disabled = true; btn.setAttribute("aria-busy", "true"); btn.textContent = "正在生成…"; }
setMsg("正在生成报告（约 5–15 秒）；完成后会刷新最近报告。", "settings-status");
```

On success/failure, restore the button label/aria-busy in `finally`; on failure use:

```js
setMsg(`生成失败：${e}。可直接再次点击「立即生成」重试；已生成的报告不受影响。`, "settings-status err");
```

Keep the existing `run_report_now`/`refresh` flow.

- [ ] **Step 3: CSS**

```css
.report-state-grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 12px; margin-bottom: 12px; }
.report-state-card { min-width: 0; padding: 12px 14px; border: 1px solid var(--hairline); border-radius: var(--radius-card); background: var(--surface); }
.report-state-card h3 { margin-bottom: 6px; color: var(--label); font: 600 14px/1.3 var(--serif); }
.report-state-value { color: var(--label); font-size: 18px; font-weight: 650; }
.report-state-meta { margin-top: 4px; color: var(--label-3); font-size: 11.5px; line-height: 1.5; overflow-wrap: anywhere; }
.report-state-card .btn { margin-top: 8px; }
@media (max-width: 860px) { .report-state-grid { grid-template-columns: minmax(0, 1fr); } }
```

Keep three columns at 980 so the task time, latest report date, and action row stay in the first screen; stack only below 860.

- [ ] **Step 4: Verify**

Run `node --check src/app.js`. Headless 980×640:
- three cards visible before the action row;
- task toggle/serve disabled semantics unchanged;
- report file row opens/locates only;
- manual generation shows aria-busy and restores focus/label; failure message is actionable;
- no horizontal overflow.

- [ ] **Step 5: Commit**

```bash
git add src/app.js src/layout.css
git commit -m "feat(ui): organize daily report state and feedback"
```

---

### Task 10: Batch 2 acceptance

**Files:**
- Create: `docs/acceptance/shisui/ui-evidence-ledger/batch2-report.md`
- Create: `docs/acceptance/shisui/ui-evidence-ledger/screens/batch2-*.png`

- [ ] **Step 1:** Run `scripts/test.ps1`; record `TEST_OK` and counts.
- [ ] **Step 2:** Capture 980×640, 1280×820, 1440×900 dark/light for import empty/preview, research market, daily report; include a compact and rail-collapsed shot if practical.
- [ ] **Step 3:** Record geometry/behaviors and `NOT_RUN` (native file dialog, real WebView2 125/150%, real `--serve` failure recovery).
- [ ] **Step 4:** Commit `test(ui): record evidence-ledger batch 2 acceptance`.

---

## Self-Review

- **Spec coverage:** Task 7 covers import steps/confirmation; Task 8 covers research summary/chart/workbench; Task 9 covers daily report; Task 10 records acceptance. Settings/sheets remain Batch 3.
- **Placeholder scan:** No TBD/TODO; code and CSS are concrete.
- **Contracts:** Import batch/run IDs, merge freeze, OCR review/reset, research evidence/reference IDs, AI guard, discipline save, report toggle/reveal/last-run semantics remain unchanged.
- **Known tight spot:** import confirmation bar is sticky inside the sheet; at 980 it must not cover the last preview row. Verify and, if needed, add `padding-bottom` to `.import-work`.
