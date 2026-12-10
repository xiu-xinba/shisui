# 拾穗「证据账簿」Batch 1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship the first reviewable slice of the evidence-ledger redesign: one shared status/context system, a re-ordered overview, a compact holdings ledger with an adjacent detail panel, and a compass workspace where selecting an index immediately surfaces the four questions.

**Architecture:** Keep the existing native HTML/CSS/JS app and routing. Add a small pure `layout-model.js` for status/metric semantics, then compose pages from shared shell primitives (`.page-head`, `.context-bar`, `.page-status`, `.ledger`, `.split-workbench`). Page-specific markup stays in `app.js`; no framework or Rust changes.

**Tech Stack:** Native HTML/CSS/JS, ECharts, Node `node:test`, PowerShell `scripts/test.ps1`, headless Edge CDP for geometry/screenshots.

**Spec:** `docs/superpowers/specs/2026-12-09-shisui-evidence-ledger-design.md`

## Global Constraints

- Baseline `8cccc10`; S7–S9 are **not** merged. Consume only 1.4.0.7 fields.
- Work in `.worktrees/evidence-ledger` on branch `ui/evidence-ledger`.
- Do not touch `src-tauri/`, `installer/`, versions, or release artifacts.
- Preserve: holdings commit queue, shared quotes, amount precision, OCR confirmation, async result invalidation, AI outbound scope, update signature checks.
- Preserve: `conclusion_allowed=false`, no returns/targets/position sizing/buy-sell instructions.
- No frontend framework, no new runtime dependency.
- Verify 980×640, 1280×820, 1440×900; dark/light; compact; rail expanded/collapsed.
- 980×640 holdings: table header ≤340, first row ≤375. 980×640 compass: after selecting, the four-question title is in the first screen. 1280×820: detail title and selected row coexist; compass list and four questions coexist.

---

### Task 1: Shared status and metric semantics

**Files:**
- Create: `src/layout-model.js`
- Create: `tests/layout-model.test.js`
- Modify: `src/index.html` (script order)
- Modify: `scripts/test.ps1:26-32,158-200`
- Modify: `.github/workflows/ci.yml:78-130`

**Interfaces:**
- Produces: `LM.pageStatus(input) -> null | {kind, reason, affected, primary, secondary, details}`
- Produces: `LM.metricKind(value, opts) -> "value" | "zero" | "missing" | "stale"`
- Produces: `LM.metricNote(kind, opts) -> string`

- [ ] **Step 1: Write the failing Node test**

`tests/layout-model.test.js`:

```js
"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const LM = require("../src/layout-model.js");

test("pageStatus: no problem means no banner", () => {
  assert.equal(LM.pageStatus({ market: { trade_date: "2026-12-08" } }), null);
});

test("pageStatus: loading is not an error", () => {
  const s = LM.pageStatus({ marketLoading: true });
  assert.equal(s.kind, "loading");
  assert.equal(s.primary, null);
  assert.match(s.reason, /正在获取行情/);
});

test("pageStatus: refresh failure with old data is stale, not a second error page", () => {
  const s = LM.pageStatus({
    market: { trade_date: "2026-12-05" },
    marketError: "HTTP 502",
  });
  assert.equal(s.kind, "stale");
  assert.match(s.reason, /2026-12-05/);
  assert.deepEqual(s.primary, { label: "重试行情", action: "retry-market" });
  assert.deepEqual(s.secondary, { label: "数据与缓存", action: "open-data" });
  assert.equal(s.details, "HTTP 502");
});

test("pageStatus: no old data is an error with the same recovery actions", () => {
  const s = LM.pageStatus({ marketError: "timeout" });
  assert.equal(s.kind, "error");
  assert.match(s.reason, /行情读取失败/);
  assert.equal(s.primary.action, "retry-market");
});

test("metricKind: true zero is not missing", () => {
  assert.equal(LM.metricKind(0), "zero");
  assert.equal(LM.metricKind(0, { missing: true }), "missing");
  assert.equal(LM.metricKind(null), "missing");
  assert.equal(LM.metricKind(NaN), "missing");
  assert.equal(LM.metricKind(12.5), "value");
});

test("metricKind: stale wins over a numeric value", () => {
  assert.equal(LM.metricKind(12.5, { stale: true }), "stale");
  assert.equal(LM.metricNote("stale", { staleAsOf: "2026-12-05" }), "旧缓存 · 截至 2026-12-05");
  assert.equal(LM.metricNote("zero", { zeroNote: "真实零值" }), "真实零值");
});
```

- [ ] **Step 2: Run the test and verify it fails**

Run: `node --test tests/layout-model.test.js`
Expected: `Cannot find module '../src/layout-model.js'`.

- [ ] **Step 3: Implement `src/layout-model.js`**

```js
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.LM = factory();
})(typeof globalThis !== "undefined" ? globalThis : this, function () {
  "use strict";

  function pageStatus(input) {
    const o = input || {};
    const affected = o.affected || "行情、估值、技术观察";
    if (o.demo) {
      return {
        kind: "demo",
        reason: "网页演示数据（非实时）",
        affected: "",
        primary: null,
        secondary: null,
        details: "",
      };
    }
    if (o.marketLoading && !o.market) {
      return {
        kind: "loading",
        reason: "正在获取行情…",
        affected,
        primary: null,
        secondary: null,
        details: "",
      };
    }
    if (o.marketError) {
      const stale = !!o.market;
      return {
        kind: stale ? "stale" : "error",
        reason: stale
          ? `行情刷新失败，当前显示 ${o.market.trade_date || "上次"} 的数据`
          : "行情读取失败",
        affected: stale ? "行情、估值、技术观察（显示上次数据）" : affected,
        primary: { label: "重试行情", action: "retry-market" },
        secondary: { label: "数据与缓存", action: "open-data" },
        details: String(o.marketError || ""),
      };
    }
    if (o.packStatusError) {
      return {
        kind: "partial",
        reason: "本地 Pack 状态读取失败",
        affected: "离线数据与来源",
        primary: { label: "重试", action: "retry-pack" },
        secondary: { label: "数据与缓存", action: "open-data" },
        details: String(o.packStatusError || ""),
      };
    }
    return null;
  }

  function metricKind(value, opts) {
    const o = opts || {};
    if (o.stale) return "stale";
    if (o.missing || value == null || !Number.isFinite(Number(value))) return "missing";
    return Number(value) === 0 ? "zero" : "value";
  }

  function metricNote(kind, opts) {
    const o = opts || {};
    if (kind === "stale") return `旧缓存${o.staleAsOf ? ` · 截至 ${o.staleAsOf}` : ""}`;
    if (kind === "missing") return o.reason || "缺少输入";
    if (kind === "zero") return o.zeroNote || "真实零值";
    return "";
  }

  return { pageStatus, metricKind, metricNote };
});
```

- [ ] **Step 4: Wire the module and tests into the build**

In `src/index.html`, insert before `app.js`:

```html
<script src="layout-model.js"></script>
```

In `scripts/test.ps1`, add to `$nodeTestFiles`:

```powershell
(Join-Path $repoRoot "tests\layout-model.test.js")
```

Add a syntax step next to the other frontend checks:

```powershell
Write-Step "前端语法检查（node --check src/layout-model.js）"
& $nodeExe --check (Join-Path $repoRoot "src\layout-model.js")
Assert-LastExit "node --check src/layout-model.js"
```

In `.github/workflows/ci.yml`, add beside the other `node --check` steps:

```yaml
      - name: Syntax check layout-model.js
        run: node --check src/layout-model.js
      - name: Test layout-model.js
        run: node --test tests/layout-model.test.js
```

- [ ] **Step 5: Run the test and syntax check**

Run: `node --test tests/layout-model.test.js`
Expected: 6 tests pass.

Run: `node --check src/layout-model.js`
Expected: exit 0.

- [ ] **Step 6: Commit**

```bash
git add src/layout-model.js tests/layout-model.test.js src/index.html scripts/test.ps1 .github/workflows/ci.yml
git commit -m "feat(ui): add shared page status and metric semantics"
```

---

### Task 2: Shell context bar and single page status

**Files:**
- Modify: `src/index.html:179-212`
- Modify: `src/app.js:239-247,400-464,467-530,6530-6545`
- Modify: `src/layout.css:217-265`

**Interfaces:**
- Consumes: `LM.pageStatus`, `LM.metricKind`, `LM.metricNote`.
- Produces: `contextBarHtml()`, `pageStatusHtml(status)`, `marketStatusModel()`.
- Produces: `pageHead(title, { badge, description, actions, context = true })` with an appended `.context-bar`.

- [ ] **Step 1: Add the shared render helpers in `app.js`**

Place immediately after `pageHead`:

```js
function contextBarHtml() {
  const m = state.market;
  const date = m?.trade_date || "";
  const src = m?.source_note || "";
  return `<div class="context-bar" aria-label="数据上下文">
    <span class="ctx-date">数据 <b>${esc(date || (state.marketLoading ? "加载中…" : "未获取"))}</b></span>
    <span class="ctx-src" title="${esc(src)}">${esc(src || "来源未读取")}</span>
    <span class="spacer"></span>
    <button type="button" class="btn btn-quiet btn-sm" data-retry-market${state.marketLoading ? " disabled" : ""}>${icon("refresh")}刷新</button>
  </div>`;
}

function marketStatusModel() {
  return LM.pageStatus({
    market: state.market,
    marketError: state.marketError,
    marketLoading: state.marketLoading,
  });
}

function pageStatusHtml(status) {
  if (!status) return "";
  const actions = [status.primary, status.secondary].filter(Boolean).map((a) => {
    const attr = a.action === "retry-market" ? "data-retry-market" : "data-open-data";
    return `<button type="button" class="btn btn-quiet btn-sm" ${attr}>${esc(a.label)}</button>`;
  }).join("");
  return `<div class="page-status ${status.kind}" role="status">
    <div class="page-status-main"><b>${esc(status.reason)}</b>${status.affected ? `<span>${esc(status.affected)}</span>` : ""}</div>
    <div class="page-status-actions">${actions}</div>
    ${status.details ? `<details><summary>技术细节</summary><pre>${esc(status.details)}</pre><div class="setting-actions"><button type="button" class="btn btn-ghost btn-sm" data-copy-status>复制诊断</button><span class="settings-status" data-copy-status-msg role="status" aria-live="polite"></span></div></details>` : ""}
  </div>`;
}
```

Change `pageHead` to append the context bar:

```js
function pageHead(title, { badge = "", description = "", actions = "", context = true } = {}) {
  return `<header class="page-head">
    <div class="page-heading">
      <div class="page-title-row"><h1>${esc(title)}</h1>${badge ? `<span class="page-badge">${esc(badge)}</span>` : ""}</div>
      ${description ? `<p class="sub">${esc(description)}</p>` : ""}
    </div>
    ${actions ? `<div class="page-actions">${actions}</div>` : ""}
  </header>${context ? contextBarHtml() : ""}`;
}
```

- [ ] **Step 2: Add shell event delegation and remove the topbar duplicate**

Replace the existing `#btn-refresh` binding (line 400) with:

```js
document.addEventListener("click", (e) => {
  if (e.target.closest("[data-open-data]")) {
    e.preventDefault();
    navigate("settings", { section: "data" });
  }
});
```

Add a copy handler for the page-status details:

```js
document.addEventListener("click", async (e) => {
  const btn = e.target.closest("[data-copy-status]");
  if (!btn) return;
  const box = btn.closest(".page-status");
  const raw = box?.querySelector("pre")?.textContent || "";
  const text = raw.split(/\r?\n/)
    .map((line) => line.replace(/[A-Za-z]:\\[^\r\n]*/g, "[本地路径]"))
    .join("\n");
  const msg = box?.querySelector("[data-copy-status-msg]");
  try {
    await navigator.clipboard.writeText(text);
    if (msg) { msg.textContent = "已复制。"; msg.className = "settings-status ok"; }
  } catch (err) {
    if (msg) { msg.textContent = "剪贴板不可用，请手动选择文本。"; msg.className = "settings-status"; }
  }
});
```

In `loadMarket`, replace the single-button handling with the shared selector. At the start:

```js
document.querySelectorAll("[data-retry-market]").forEach((b) => { b.disabled = true; });
```

In the `finally` block:

```js
document.querySelectorAll("[data-retry-market]").forEach((b) => { b.disabled = false; });
```

At the bottom fallback (around line 6538), replace `$("#btn-refresh")` with:

```js
document.querySelector(".nav-item.active") ||
  Array.from(document.querySelectorAll(".context-bar [data-retry-market]")).find((b) => b.offsetParent)
```

Remove the topbar date and refresh button from `src/index.html`; keep the update badge:

```html
<button id="btn-update-badge" class="update-badge" type="button" aria-label="打开软件更新">
  <span class="update-dot" aria-hidden="true"></span>
  <span id="update-badge-text">更新</span>
</button>
```

Remove `<span id="status-src" ...>` from the footer.

- [ ] **Step 3: Make `setStatus` update the context bar**

Replace the body of `setStatus` with:

```js
function setStatus() {
  setSideDate();
  document.querySelectorAll(".context-bar").forEach((bar) => {
    const d = bar.querySelector(".ctx-date");
    const s = bar.querySelector(".ctx-src");
    if (d) d.innerHTML = `数据 <b>${esc(state.market?.trade_date || (state.marketLoading ? "加载中…" : "未获取"))}</b>`;
    if (s) s.textContent = state.marketLoading
      ? "正在获取行情…"
      : state.marketError
        ? (state.market ? "显示上次数据 · 点刷新重试" : "行情加载失败 · 点刷新重试")
        : state.market?.source_note || "来源未读取";
  });
}
```

- [ ] **Step 4: Add shell CSS**

Append to `layout.css`:

```css
.page-head { margin-bottom: 10px; padding-bottom: 8px; }
.context-bar {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 30px;
  margin: -2px 0 12px;
  padding-bottom: 8px;
  border-bottom: 1px solid var(--hairline);
  color: var(--label-3);
  font-size: var(--font-aux);
}
.context-bar .ctx-date b { color: var(--label-2); font-weight: 600; font-variant-numeric: tabular-nums; }
.context-bar .ctx-src { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.page-status {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  margin: 0 0 12px;
  padding: 9px 12px;
  border: 1px solid var(--hairline);
  border-radius: var(--radius-control);
  background: var(--surface);
}
.page-status.error, .page-status.stale { border-color: color-mix(in srgb, var(--orange) 45%, var(--hairline)); }
.page-status-main { min-width: 0; flex: 1; display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 10px; }
.page-status-main b { color: var(--label); font-size: 12.5px; }
.page-status-main span { color: var(--label-3); font-size: var(--font-aux); }
.page-status-actions { display: flex; gap: 6px; flex-shrink: 0; }
.page-status details { flex-basis: 100%; }
.page-status pre { max-height: 180px; overflow: auto; margin: 6px 0 0; font-size: 11px; white-space: pre-wrap; user-select: text; }
```

- [ ] **Step 5: Verify no duplicate topbar refresh remains**

Run:

```bash
node --check src/app.js
grep -c "btn-refresh" src/index.html
```

Expected: `node --check` exit 0; `btn-refresh` count is 0.

Run `node --test tests/layout-model.test.js`; expected 6 pass.

- [ ] **Step 6: Commit**

```bash
git add src/index.html src/app.js src/layout.css
git commit -m "feat(ui): add one context bar and one page status"
```

---

### Task 3: Overview re-order and market-unavailable state

**Files:**
- Modify: `src/app.js:590-826`
- Modify: `src/layout.css:263-321`

**Interfaces:**
- Consumes: `pageStatusHtml(marketStatusModel())`, `LM.metricKind`.
- Produces: `overviewUnavailableHtml()`, `overviewFocusHtml(focusShown, focusHidden, emptyText)`.

- [ ] **Step 1: Extract the current focus list into a helper**

Create above `renderOverview`:

```js
function overviewFocusHtml(focusShown, focusHidden, emptyText) {
  return `<div class="ov-focus-list">
    ${focusShown.length ? focusShown.map((f) => `
      <button type="button" class="ov-focus ${f.tone}" data-focus-code="${esc(f.code)}"
        aria-label="打开 ${esc(f.name)}（${esc(f.code)}）详情">
        <span class="ov-focus-name">${esc(f.name)}<span class="ov-signal-code">${esc(f.code)}</span></span>
        <span class="ov-focus-right">${f.right}${f.note ? `<span class="ov-focus-note">${esc(f.note)}</span>` : ""}</span>
      </button>`).join("")
    : `<div class="ov-empty">${esc(emptyText)}</div>`}
    ${focusHidden > 0 ? `<button type="button" class="btn btn-quiet btn-sm" data-nav="holdings">在持仓查看其余 ${focusHidden} 项 ${icon("chevron")}</button>` : ""}
  </div>`;
}
```

- [ ] **Step 1b: Cap the focus list at four items**

The spec says “持仓关注：最多 4 条”. Change `const OVERVIEW_FOCUS_LIMIT = 6;` to:

```js
const OVERVIEW_FOCUS_LIMIT = 4;
```

The existing `focusHidden` count and “在持仓查看其余 N 项” button keep the remaining items reachable.

- [ ] **Step 2: Add the unavailable overview**

Add before `renderOverview`:

```js
function overviewUnavailableHtml(status) {
  const rows = state.rows.slice(0, 6).map((r) => {
    const costOk = Number.isFinite(Number(r.cost)) && Number(r.cost) > 0;
    const sharesOk = Number.isFinite(Number(r.shares)) && Number(r.shares) > 0;
    return `<button type="button" class="ov-focus" data-focus-code="${esc(r.code)}">
    <span class="ov-focus-name">${esc(r.name || r.code)}<span class="ov-signal-code">${esc(r.code)}</span></span>
    <span class="ov-focus-right"><span class="ov-focus-note">成本 ${costOk ? Number(r.cost).toFixed(3) : "—"} · 份额 ${sharesOk ? fmtShares(r.shares) : "—"}</span></span>
  </button>`;
  }).join("");
  return `${pageHead("总览", { context: true })}
    ${pageStatusHtml(status)}
    <section class="overview-ledger">
      <div class="section-head"><h2>组合概览</h2><span class="section-meta">${state.rows.length} 只持仓 · 本地数据</span></div>
      <div class="ledger-metrics is-unavailable">
        <div class="ledger-metric"><dt>持仓市值</dt><dd class="ledger-value">—</dd><dd class="ledger-note">行情不可用，仍显示本地成本</dd></div>
        <div class="ledger-metric"><dt>可计算浮盈</dt><dd class="ledger-value">—</dd><dd class="ledger-note">需要有效报价</dd></div>
        <div class="ledger-metric"><dt>技术观察</dt><dd class="ledger-value">—</dd><dd class="ledger-note">行情不可用</dd></div>
      </div>
    </section>
    <div class="overview-work">
      <section class="ov-card">
        <div class="section-head"><h2>持仓关注</h2><span class="section-meta">本地持仓</span></div>
        <div class="ov-focus-list">${rows || `<div class="ov-empty">还没有持仓。行情恢复后可继续添加或导入。</div>`}</div>
      </section>
      <section class="ov-card ov-market-empty">
        <div class="section-head"><h2>市场证据</h2></div>
        <div class="ov-empty">行情尚未读取成功，市场温度、量能、估值与结构证据暂不可用。</div>
        <div class="ov-actions">
          <button type="button" class="btn btn-primary btn-sm" data-retry-market>重试行情</button>
          <button type="button" class="btn btn-ghost btn-sm" data-open-data>数据与缓存</button>
        </div>
      </section>
    </div>`;
}
```

- [ ] **Step 3: Replace the early `!state.market` branch**

Replace:

```js
if (!state.market) {
  if (state.marketError && !state.marketLoading) pane.innerHTML = marketFailurePage("总览");
  else pane.innerHTML = loadingPage("总览", "正在拉取行情数据…");
  return;
}
```

with:

```js
if (!state.market) {
  if (state.marketError && !state.marketLoading) {
    pane.innerHTML = overviewUnavailableHtml(marketStatusModel());
    pane.querySelectorAll("[data-focus-code]").forEach((b) => {
      b.addEventListener("click", () => openHoldingDetailByCode(b.dataset.focusCode));
    });
  } else {
    pane.innerHTML = `${pageHead("总览")}${pageStatusHtml(marketStatusModel())}
      <div class="rs-card" role="status"><span class="spinner on"></span> 正在拉取行情数据…</div>`;
  }
  return;
}
```

- [ ] **Step 4: Replace the normal overview markup**

Inside `pane.innerHTML`, use this structure (keep all computed variables and PE rows):

```js
pane.innerHTML = `
  ${pageHead("总览", { badge: `${m.band || "档位未知"}`, actions: `<button type="button" class="btn btn-ghost" data-nav="holdings">${state.rows.length ? "查看持仓" : "添加持仓"} ${icon("chevron")}</button>` })}
  ${pageStatusHtml(marketStatusModel())}

  <section class="overview-ledger" aria-labelledby="ov-portfolio-title">
    <div class="section-head"><h2 id="ov-portfolio-title">组合概览</h2><span class="section-meta">${state.rows.length} 只持仓</span></div>
    ${ledgerMetrics("组合指标", [
      { name: "持仓市值", valueHtml: stats.hasPrice ? fmtWanH(stats.mv) : null, value: "—", note: "按有报价的持仓统计" },
      {
        name: "可计算浮盈",
        valueHtml: stats.pnlPct !== null ? (stats.pnl >= 0 ? "+" : "") + fmtWanH(stats.pnl) : null,
        value: "—",
        note: stats.pnlPct !== null ? `${fmtPct(stats.pnlPct)} · ${coverageNote}` : coverageNote,
        tone: stats.pnlPct === null ? "" : stats.pnl >= 0 ? "pos" : "neg",
      },
      { name: "技术观察", value: `${cov.observed} / ${state.rows.length}`, note: `偏强 ${cov.strong} · 中性 ${cov.neutral} · 偏弱 ${cov.weak}` },
    ])}
    ${signalFailure || signalStatus ? `<p class="overview-notice" role="status">${esc(signalFailure || signalStatus)}</p>` : ""}
  </section>

  <div class="overview-work">
    <section class="ov-card overview-attention" aria-labelledby="ov-focus-title">
      <div class="section-head"><h2 id="ov-focus-title">持仓关注</h2><span class="section-meta">${uniqueFocus.length ? `${uniqueFocus.length} 项` : ""}</span></div>
      ${overviewFocusHtml(focusShown, focusHidden, emptyFocusText)}
    </section>
    <section class="ov-card ov-market-brief" aria-labelledby="ov-market-title">
      <div class="section-head"><h2 id="ov-market-title">市场关键证据</h2><span class="section-meta">${esc(m.trade_date || "日期未知")}</span></div>
      <div class="ov-kv"><span>市场温度</span><b class="num">${tempUnavailable ? "—" : `${temp.toFixed(1)} / 100`}</b><span class="ov-kv-sub">${temperatureSub}</span></div>
      <div class="ov-kv"><span>沪深300</span><b class="num">${hs300PriceUnavailable ? "—" : `${m.last_price.toFixed(2)} <span class="${pctClass(m.last_pct)}">${hs300PctUnavailable ? "—" : fmtPct(m.last_pct)}</span>`}</b><span class="ov-kv-sub">${hs300Notes.join(" · ")}</span></div>
      <div class="ov-kv"><span>两市成交额</span><b class="num">${amountUnavailable ? "—" : fmtAmount(m.amount_yi)}</b><span class="ov-kv-sub">${amountNote}${volumeNote}</span></div>
      <div class="ov-kv"><span>结构分化</span><b class="num">${model.spread === null ? "—" : `${(model.spread * 100).toFixed(1)}<span class="unit">个百分点</span>`}</b><span class="ov-kv-sub">上证50 − 创业板50 · 20日</span></div>
      <div class="ov-kv"><span>两融 / ETF</span><b class="num">${Number.isFinite(model.margin?.pct_float) ? model.margin.pct_float.toFixed(2) + "%" : "—"} / ${model.etfVol != null ? (model.etfVol * 100).toFixed(0) + "%" : "—"}</b><span class="ov-kv-sub">融资余额占流通市值${model.margin?.as_of ? ` · 截至 ${esc(model.margin.as_of)}` : ""}</span></div>
    </section>
  </div>

  <section class="ov-card ov-conclusion" aria-labelledby="ov-evidence-title">
    <div class="section-head"><h2 id="ov-evidence-title">市场证据</h2>${chip(model.badge, badgeToneOf(model.badge))}</div>
    <p class="ov-verdict">${esc(model.summary)}</p>
    ${model.conflicts.map((c) => `<div class="ov-risk warn">${esc(c)}</div>`).join("")}
    <div class="ov-pe-block">${peRows.length ? `<div class="ov-pe-row ov-pe-head" aria-hidden="true"><span>指数</span><span>PE</span><span>历史分位</span><span>分位与分档</span></div>${peRows.map((p) => peEvidenceRow(p)).join("")}` : `<div class="ov-empty">PE 证据不可用（价值研判模块未运行或数据缺失）；点位分位仅作价格背景。</div>`}</div>
    <div class="ov-actions">
      <button class="btn btn-primary btn-sm" data-nav="research" data-research-mode="market">查看完整研判</button>
      <button class="btn btn-ghost btn-sm" id="ov-ai">${icon("sparkle")}AI 解读</button>
    </div>
  </section>

  <details class="overview-sources"><summary>口径与数据来源</summary><p class="rs-note">持仓市值仅含有报价的持仓，浮动盈亏还需要有效成本。技术观察与估值、情绪证据独立展示。</p>${dataSourcesHtml(m)}</details>`;
```

- [ ] **Step 5: Update overview CSS**

Replace `.overview-grid` rules with:

```css
.overview-work {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(300px, .72fr);
  gap: 12px;
  align-items: start;
  margin-top: 12px;
}
.overview-work > .ov-card { min-width: 0; }
.ov-market-brief .ov-kv { grid-template-columns: minmax(78px, .6fr) minmax(0, .9fr) minmax(0, 1.15fr); padding: 6px 0; }
.ledger-metrics.is-unavailable .ledger-value { color: var(--label-3); }
@media (max-width: 1100px) {
  .overview-work { grid-template-columns: minmax(0, 1fr) 300px; }
  .ov-market-brief .ov-kv {
    grid-template-columns: minmax(64px, .5fr) minmax(0, 1fr);
    row-gap: 1px;
    padding: 4px 0;
  }
  .ov-market-brief .ov-kv-sub { grid-column: 1 / -1; text-align: start; font-size: 10.5px; }
}
@media (max-width: 860px) {
  .overview-work { grid-template-columns: minmax(0, 1fr); }
}
```

This keeps focus and market key evidence side by side at the 980 minimum; the two-line market rows keep the market-evidence title within the 640px first screen. Do not stack at 980.

- [ ] **Step 6: Verify and commit**

Run `node --check src/app.js`, `node --test tests/layout-model.test.js`.
Open `file:///.../src/index.html` at 980×640 in Edge and confirm:
- page head/context bar/no duplicate error;
- ledger, focus, market brief visible in first screen;
- error simulation (temporarily set `state.marketError` via CDP) shows one status.

```bash
git add src/app.js src/layout.css
git commit -m "feat(ui): re-order overview around portfolio and evidence"
```

---

### Task 4: Compact holdings ledger, table-first layout, adjacent detail

**Files:**
- Modify: `src/app.js:1054-1109,1184-1434,1711-1748`
- Modify: `src/layout.css:325-434,779-930`

**Interfaces:**
- Consumes: `pageStatusHtml(marketStatusModel())`, `LM.metricKind`.
- Produces: `holdingsClearSearch()`; `.ledger.is-compact`; `.hold-table-scroll` first-screen budget.

- [ ] **Step 1: Add a search-clear helper**

Above `renderHoldingsRows`:

```js
function holdingsClearSearch() {
  state.holdingsSearch = "";
  renderHoldings();
  requestAnimationFrame(() => $("#holdings-search")?.focus({ preventScroll: true }));
}
```

For the no-result row, add a clear button and bind it in `renderHoldingsRows`:

```js
: `<tr><td class="hold-empty hold-empty-search" colspan="7">
    <div class="t1">没有匹配的持仓</div>
    <div class="t2">换个名称或代码关键词，或清除搜索查看全部。</div>
    <button type="button" class="btn btn-ghost btn-sm" id="hold-empty-clear">清除搜索</button>
  </td></tr>`;
$("#hold-empty-clear")?.addEventListener("click", holdingsClearSearch);
```

- [ ] **Step 2: Compress the holdings summary and notes**

Replace `<div class="hold-summary">` with `<div class="hold-summary is-compact">` and use the existing four `ledgerMetrics` entries unchanged. Change the notes block to:

```js
${holdNotesText ? `<div class="hold-notes is-inline" role="status" aria-live="${holdNotesRepeated ? "off" : "polite"}">${holdNotesHtml}</div>` : ""}
```

Remove the always-present empty note (`<div class="rs-note dim">&nbsp;</div>`), so no 20px placeholder remains.

To keep the coverage/date note available when the compact CSS hides it visually, add it as a tooltip on the metric container:

```js
<div class="ledger-metric"${note ? ` title="${esc(note)}"` : ""}>
```

- [ ] **Step 3: Add the page status and compact table toolbar**

Insert `${pageStatusHtml(marketStatusModel())}` immediately after `pageHead` and remove `${marketErrorBanner()}`.

Keep the existing toolbar markup; change the top `<div class="hold-card">` to `<div class="hold-card hold-card-table">`.

- [ ] **Step 4: Strengthen selected-row and detail-panel presentation**

In `renderDetailPanel`, add a `data-detail-code` attribute and a sticky header class:

```js
panel.innerHTML = `
  <div class="dp-head is-sticky" data-detail-code="${esc(r.code)}">
    <span class="dp-title">${esc(r.name || r.code || "持仓详情")}</span>
    <button class="sheet-close" id="dp-close" aria-label="关闭详情">${icon("x")}</button>
  </div>
  ${html}
  <div class="sheet-actions">
    <button class="btn btn-ghost btn-sm" id="dp-edit">${icon("edit")}编辑</button>
    <span class="spacer"></span>
    <button class="btn btn-quiet btn-sm" id="dp-close-btn">关闭</button>
  </div>`;
```

The selected row already receives `.is-selected` from `holdingsRowHtml` when `state.detailCode` matches and the window is wide; only the CSS below is needed for the marker.

- [ ] **Step 5: CSS budget for 980×640**

In `layout.css`:

```css
.hold-summary.is-compact { margin-bottom: 6px; }
.hold-summary.is-compact .ledger-metric { padding: 7px 12px; }
.hold-summary.is-compact .ledger-value { font-size: 19px; margin: 0; }
.hold-summary.is-compact .ledger-note { display: none; }
.hold-notes.is-inline { min-height: 0; margin: 0 0 6px; }
.hold-notes.is-inline .rs-note { margin: 0; }
.hold-card-table { padding-top: 0; }
.hold-toolbar { padding: 6px 10px; }
.pf-brief { margin-bottom: 6px; padding-block: 6px; }
.pf-brief > summary { font-size: 12px; }
.hold-table-scroll { max-height: max(240px, calc(100dvh - 392px)); }
.detail-panel .dp-head.is-sticky {
  position: sticky;
  top: 0;
  z-index: 2;
  padding: 8px 0;
  background: var(--surface);
  border-bottom: 1px solid var(--hairline);
}
.hold-table tr.is-selected > * { background: var(--selection); }
.hold-table tr.is-selected > th:first-child { box-shadow: inset 3px 0 0 var(--accent-ink); }
```

At `max-width: 1100px`, keep the single-column layout and the existing modal detail.

- [ ] **Step 6: Measure at 980×640 and 1280×820**

Use the existing audit script pattern (headless Edge, CDP) to assert:

```js
thead.top <= 340
firstRow.top <= 375
```

At 1280×820, open the first row and assert:

```js
document.querySelector("#detail-panel .dp-title").getBoundingClientRect().top < innerHeight
document.querySelector("tr.is-selected") !== null
```

If the 340 target is missed by more than 8px, reduce `.hold-summary.is-compact` padding to `5px 10px` and `.hold-toolbar` padding to `4px 10px`; do not hide the search or table header.

- [ ] **Step 7: Commit**

```bash
git add src/app.js src/layout.css
git commit -m "feat(ui): put the holdings ledger and selected detail first"
```

---

### Task 5: Compass index list and adjacent four questions

**Files:**
- Modify: `src/app.js:4855-4918,4928-5053,5338-5383,5386-5420`
- Modify: `src/research.css:193-265`

**Interfaces:**
- Consumes: `pageStatusHtml(marketStatusModel())`, `isWideEnough()`.
- Produces: `compassCompactCardHtml(card)`, `focusCompassEvidence()`, `returnToCompassList()`.

- [ ] **Step 1: Add compact index rows**

Create beside `compassCardHtml`:

```js
function compassCompactCardHtml(card) {
  const c = state.compass;
  const s = card.selection;
  const rep = s.representative;
  const selected = c.selected === card.code;
  const loading = selected && c.assessmentLoading;
  return `<article class="cp-row${selected ? " selected" : ""}" id="cp-card-${esc(card.code)}">
    <div class="cp-row-main">
      <b id="cp-name-${esc(card.code)}">${esc(card.name)}</b>
      <span class="cp-code">${esc(card.code)}</span>
      <span class="cp-row-meta">${rep ? `${esc(rep.code)} ${esc(rep.name)}` : "代表 ETF 缺失"}</span>
    </div>
    <div class="cp-row-side">
      <span class="cp-row-meta">缺失 ${card.missingRows.length} · 不适用 ${card.naRows.length}</span>
      <button type="button" class="btn ${selected ? "btn-primary" : "btn-ghost"} btn-sm"
        data-compass-pick="${esc(card.code)}" id="cp-pick-${esc(card.code)}"
        aria-pressed="${selected ? "true" : "false"}"${loading ? ` aria-busy="true"` : ""}>
        ${loading ? "读取中…" : selected ? "已选" : "查看四问"}
      </button>
    </div>
    <details class="cp-details">
      <summary>证据与缺口</summary>
      <div class="cp-detail-body">
        <div class="rs-kv"><span class="k">规模 / 费率</span><span class="v">${rep && rep.scaleYi != null ? `${esc(RM.compassFixed(rep.scaleYi, 2))} 亿` : "—"} / ${rep && rep.feePct != null ? `${esc(RM.compassFixed(rep.feePct, 2))}%` : "—"}</span></div>
        <div class="rs-kv"><span class="k">核验 / 行情</span><span class="v">${esc(rep?.verifiedAt || "—")} · ${esc(card.quoteSymbol || "—")}</span></div>
        ${s.alternatives.map((a) => `<div class="rs-kv"><span class="k">${esc(a.code)} ${esc(a.name)}</span><span class="v">${a.scaleYi != null ? `${esc(RM.compassFixed(a.scaleYi, 2))} 亿` : "—"} · ${a.feePct != null ? `${esc(RM.compassFixed(a.feePct, 2))}%` : "—"}</span></div>`).join("")}
        ${card.missingRows.map((r) => `<div class="rs-kv"><span class="k">${esc(r.label)}</span><span class="v">${esc(RM.statusLabel(r.availability))}${r.reasonLabel ? ` · ${esc(r.reasonLabel)}` : ""}</span></div>`).join("")}
      </div>
    </details>
  </article>`;
}
```

Change `compassCardsHtml` to use `compassCompactCardHtml` and keep the loading/error paths. Keep the existing trailing global-unavailable `<details>` markup unchanged; change only the grid line from:

```js
return `<div class="cp-grid">${view.indices.map(compassCardHtml).join("")}</div>
```

to:

```js
return `<div class="cp-list">${view.indices.map(compassCompactCardHtml).join("")}</div>
```

Rewrite `compassHealthHtml` as a compact line (the old KV rows are removed from this page):

```js
function compassHealthHtml() {
  const m = state.market;
  const h = state.packHealth;
  const mode = m?.data_mode || h?.data_mode || "—";
  const view = RM.packStatusView(state.packStatus);
  const packText = IS_DEMO
    ? "网页演示"
    : view.valid
      ? "Pack 可用"
      : view.invalid
        ? "Pack 校验失败"
        : state.packStatusError
          ? "Pack 读取失败"
          : "Pack 未初始化";
  const refresh = state.marketError ? ` · 行情刷新失败${state.market ? "（显示上次数据）" : ""}` : "";
  return `<span class="cp-health-item">模式 ${esc(mode)}</span>
    <span class="cp-health-item">${esc(packText)}${h?.pack_as_of ? ` · as_of ${esc(h.pack_as_of)}` : ""}</span>
    <span class="cp-health-item">${esc(refresh.replace(/^ · /, ""))}</span>
    <button type="button" class="btn btn-ghost btn-sm" data-nav="settings" data-section="data">数据与缓存</button>`;
}
```

- [ ] **Step 2: Split the compass workspace**

Replace the `renderCompass` markup with:

```js
pane.innerHTML = `
  ${pageHead("罗盘", {
    badge: IS_DEMO ? "演示数据" : "",
    description: "ETF 决策罗盘：只读证据与四问状态。当前策略结论未认证，不展示策略结论、收益判断、目标价或买卖指令。",
  })}
  ${pageStatusHtml(marketStatusModel())}
  <div class="cp-health-line" id="compass-health">${compassHealthHtml()}</div>
  <div class="cp-work">
    <section class="cp-index-panel" aria-label="指数就绪矩阵">
      <div class="rs-card-head">
        <span class="rs-card-title">六指数</span>
        <span class="rs-card-sub">代表 ETF 与证据缺口</span>
        <span class="spacer"></span>
        <button type="button" class="btn btn-ghost btn-sm" id="compass-reload">重新读取</button>
      </div>
      <div id="compass-cards">${compassCardsHtml()}</div>
    </section>
    <aside class="cp-evidence-panel" aria-label="当前四问证据">
      <section id="compass-assessment" aria-live="polite">${compassAssessmentHtml()}</section>
      <details class="cp-secondary" id="compass-walkforward-wrap">
        <summary>Walk-forward 报告 <span class="chip chip-dim" id="cp-wf-summary-chip">读取中…</span></summary>
        <div id="compass-walkforward">${compassWalkforwardHtml()}</div>
      </details>
      <details class="cp-secondary" id="compass-log-wrap">
        <summary>本地决策日志 <span class="chip chip-dim" id="cp-log-summary-chip">未保存</span></summary>
        <section id="compass-log">${compassLogHtml()}</section>
      </details>
    </aside>
  </div>`;
```

Add `syncCompassSecondarySummary()` and call it at the end of `renderCompass`, in the `finally` of `loadCompassWalkforward`, and from `syncCompassLogStatus`:

```js
function syncCompassSecondarySummary() {
  const wf = state.compass.walkforward;
  const wfChip = $("#cp-wf-summary-chip");
  if (wfChip) {
    wfChip.textContent = !wf
      ? "未运行"
      : wf.status === "valid"
        ? "valid"
        : wf.status === "invalid"
          ? "invalid"
          : "未运行";
  }
  const logChip = $("#cp-log-summary-chip");
  if (logChip) logChip.textContent = compassLogStatusText();
}
```

- [ ] **Step 3: Focus the evidence after selection**

Add:

```js
function focusCompassEvidence() {
  if (isWideEnough()) return;
  const target = $("#compass-assessment");
  if (!target) return;
  const active = document.activeElement;
  const pick = document.querySelector(`[data-compass-pick="${CSS.escape(state.compass.selected || "")}"]`);
  if (active !== document.body && active !== pick) return;
  target.scrollIntoView({ block: "start", behavior: "auto" });
  const heading = target.querySelector(".cp-evidence-title");
  if (heading) {
    heading.setAttribute("tabindex", "-1");
    heading.focus({ preventScroll: true });
  }
}

function returnToCompassList() {
  const list = $("#compass-cards");
  if (!list) return;
  list.scrollIntoView({ block: "start", behavior: "auto" });
  const pick = document.querySelector(`[data-compass-pick="${CSS.escape(state.compass.selected || "")}"]`);
  if (pick) pick.focus({ preventScroll: true });
}
```

Change `selectCompassIndex` to accept an explicit focus intent:

```js
async function selectCompassIndex(code, force = false, focusEvidence = false) {
```

After `syncCompassCardSelection(); renderCompassAssessment();` add:

```js
if (focusEvidence) requestAnimationFrame(focusCompassEvidence);
```

In the cached-usable branch (`if (usable) return;`) schedule the same rAF before returning when `focusEvidence` is true. Update the `[data-compass-pick]` delegation to call `selectCompassIndex(pick.dataset.compassPick, false, true)`. Reload, retry, top-bar refresh, and auto-refresh paths keep the default `false`.

```html
<button type="button" class="btn btn-quiet btn-sm cp-back-list" data-compass-back>返回指数列表</button>
```

Add the click delegation next to the existing compass delegation:

```js
if (e.target.closest("[data-compass-back]")) {
  e.preventDefault();
  returnToCompassList();
  return;
}
```

- [ ] **Step 4: Give the assessment a focusable title**

In `compassAssessmentHtml`, change the card head to:

```html
<div class="rs-card-head">
  <span class="rs-card-title cp-evidence-title" tabindex="-1">${esc(v.indexName || v.indexCode)} · 四问证据</span>
  ...
  <button type="button" class="btn btn-quiet btn-sm cp-back-list" data-compass-back>返回指数列表</button>
</div>
```

- [ ] **Step 5: Compass CSS**

In `research.css`:

```css
.cp-health-line { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 12px; margin-bottom: 10px; font-size: var(--font-aux); }
.cp-health-item { color: var(--label-3); }
.cp-health-line .btn { margin-left: auto; }
.cp-work { display: grid; grid-template-columns: minmax(0, 1fr); gap: 12px; align-items: start; }
.cp-index-panel .rs-card-head { padding-bottom: 6px; }
.cp-list { display: grid; gap: 0; border-top: 1px solid var(--hairline); }
.cp-row { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 4px 12px; padding: 9px 2px; border-bottom: 1px solid var(--hairline); }
.cp-row.selected { background: var(--selection); box-shadow: inset 3px 0 0 var(--accent-ink); }
.cp-row-main { min-width: 0; display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 8px; }
.cp-row-main b { font: 600 14px/1.3 var(--serif); }
.cp-row-meta { color: var(--label-3); font-size: 11.5px; overflow-wrap: anywhere; }
.cp-row-side { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 8px; }
.cp-row .cp-details { grid-column: 1 / -1; }
.cp-secondary { margin-top: 10px; padding: 8px 12px; border: 1px solid var(--hairline); border-radius: var(--radius-card); background: var(--surface); }
.cp-secondary > summary { cursor: pointer; color: var(--label-2); font-size: 12px; }
.cp-secondary .rs-card { border: 0; padding: 8px 0 0; background: transparent; }
.cp-back-list { display: none; }
.cp-evidence-panel #compass-assessment { scroll-margin-top: 8px; }
.cp-evidence-panel .rs-card-head { flex-wrap: wrap; }
@media (min-width: 1280px) {
  .cp-work { grid-template-columns: minmax(340px, 380px) minmax(0, 1fr); }
  .cp-evidence-panel { position: sticky; top: 0; max-height: calc(100dvh - 190px); overflow: auto; scrollbar-gutter: stable; }
  .cp-back-list { display: none; }
}
@media (max-width: 1279px) {
  .cp-list { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .cp-row { padding-inline: 8px; }
  .cp-back-list { display: inline-flex; }
}
@media (max-width: 860px) {
  .cp-list { grid-template-columns: minmax(0, 1fr); }
}
```

Remove the old `.cp-grid`/`cp-card` block only if no remaining references; keep `.cp-card` CSS harmless if unused.

- [ ] **Step 6: Verify geometry**

At 980×640: click the first `[data-compass-pick]`; after 600ms, assert `#compass-assessment .cp-evidence-title` top is `< 640` and `document.activeElement` is that title. At 1280×820: assert `.cp-work` has two columns and `#compass-assessment` top `< innerHeight`.

- [ ] **Step 7: Commit**

```bash
git add src/app.js src/research.css
git commit -m "feat(ui): put compass questions next to the index list"
```

---

### Task 6: Batch 1 verification record

**Files:**
- Create: `docs/acceptance/shisui/ui-evidence-ledger/batch1-report.md`
- Create: `docs/acceptance/shisui/ui-evidence-ledger/screens/` (PNG evidence)
- Modify: none in `src/` unless verification finds a defect.

- [ ] **Step 1: Run the project test suite**

Run:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test.ps1
```

Expected: `TEST_OK`; record Rust/node counts.

- [ ] **Step 2: Capture before/after evidence**

Use headless Edge CDP at 980×640, 1280×820, 1440×900, dark and light:

- overview (normal)
- overview (market error simulated)
- holdings (table first screen)
- holdings + detail (1280)
- compass before selection / after selection (980 and 1280)

Store under `docs/acceptance/shisui/ui-evidence-ledger/screens/` with names like `after-holdings-980-dark.png`.

- [ ] **Step 3: Write the report**

Record:

- commit range for Batch 1;
- geometry numbers vs targets (thead, first row, compass title);
- duplicate-error check (one `.page-status` per page);
- theme/compact/rail checks;
- keyboard: Tab order, Enter on compass pick, focus on evidence title, return-to-list, detail close restore;
- `scripts/test.ps1` result;
- `NOT_RUN`: native import dialog automation, real 125%/150% WebView2 zoom, real `--serve` failure recovery if not executed.

- [ ] **Step 4: Commit**

```bash
git add docs/acceptance/shisui/ui-evidence-ledger
git commit -m "test(ui): record evidence-ledger batch 1 acceptance"
```

---

## Self-Review

- **Spec coverage:** Task 1 covers status/metric semantics; Task 2 shell/context/rail-independent status; Task 3 overview and unavailable state; Task 4 holdings/table/detail/search; Task 5 compass split/selection/secondary; Task 6 verification record. Import three-step, research, daily report, settings/sheets are explicitly Batch 2–3 per the spec.
- **Placeholder scan:** No TBD/TODO; code steps include concrete snippets; verification commands are explicit.
- **Type consistency:** `LM.pageStatus`, `LM.metricKind`, `LM.metricNote`, `contextBarHtml`, `pageStatusHtml`, `marketStatusModel`, `overviewFocusHtml`, `overviewUnavailableHtml`, `compassCompactCardHtml`, `focusCompassEvidence`, `returnToCompassList` are defined before use. `isWideEnough` already exists in `app.js`.
- **Known dependency:** Task 4's `holdingsClearSearch` references `currentSigByCode`; implement it by capturing the current `sigByCode` in `renderHoldings` and passing it to the helper, or re-render the page. Use the latter (simpler): `function holdingsClearSearch() { state.holdingsSearch = ""; renderHoldings(); ... }` so no new global is introduced.
