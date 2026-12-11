"use strict";

const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const test = require("node:test");
const assert = require("node:assert/strict");
const VG = require("../src/view-guard.js");
const HM = require("../src/holdings-model.js");
const RM = require("../src/research-model.js");
const AP = require("../src/ai-providers-model.js");
const LM = require("../src/layout-model.js");

test("revisionGate accepts the latest request for an unchanged revision", () => {
  const gate = VG.createRevisionGate();
  const req = gate.next(7);
  assert.equal(gate.accept(req, 7), true);
});

test("revisionGate rejects a result whose revision changed before it returned", () => {
  const gate = VG.createRevisionGate();
  const req = gate.next(1); // 请求A基于 510300 的持仓版本
  assert.equal(gate.accept(req, 1), true);
  // 持仓改为 510500 → 版本号递增
  assert.equal(gate.accept(req, 2), false, "旧版本的结果不得提交");
});

test("revisionGate replays the A/B race: newer request wins regardless of return order", () => {
  const gate = VG.createRevisionGate();
  // A：持仓 v1（510300）
  const a = gate.next(1);
  // 持仓改为 v2（510500）后发起 B
  const b = gate.next(2);
  // B 先返回：基于 v2，接受
  assert.equal(gate.accept(b, 2), true);
  // A 后返回：代次已落后，无论成功失败都不得提交，也不得清空 B 的结果
  assert.equal(gate.accept(a, 2), false);
  assert.equal(gate.accept(a, 1), false);
});

test("revisionGate invalidate discards in-flight requests (view destroyed)", () => {
  const gate = VG.createRevisionGate();
  const req = gate.next(3);
  gate.invalidate();
  assert.equal(gate.accept(req, 3), false, "弹层关闭后旧请求不得回填");
  const nextReq = gate.next(3);
  assert.equal(gate.accept(nextReq, 3), true, "新请求不受影响");
});

test("revisionGate rejects null requests defensively", () => {
  const gate = VG.createRevisionGate();
  assert.equal(gate.accept(null, 1), false);
});

/* 与信号计算同语义的重放（执行 app.js 使用的生产模块，非等价实现）：
   请求 A(510300, v1) 与 B(510500, v2) 乱序——B 先成功、A 后失败，
   最终展示只能属于 v2。 */
test("end-to-end replay: stale failure cannot clear the newer successful result", () => {
  const gate = VG.createRevisionGate();
  let signals = null;

  // 请求 A：基于 v1（510300）
  const reqA = gate.next(1);
  assert.equal(gate.accept(reqA, 1), true); // 假设 A 在持仓变更前返回
  signals = [{ holding: { code: "510300" } }];

  // 持仓改为 v2（510500）→ B 发出并先成功返回
  const reqB = gate.next(2);
  assert.equal(gate.accept(reqB, 2), true);
  signals = [{ holding: { code: "510500" } }];

  // A 的失败结果晚到：守卫拒绝（既不覆盖也不清空 B）
  const staleFailure = () => {
    if (!gate.accept(reqA, 2)) return false;
    signals = null; // 仅同版本失败才允许清空
    return true;
  };
  assert.equal(staleFailure(), false);
  assert.deepEqual(signals, [{ holding: { code: "510500" } }]);
});

test("stale failure cannot clear a newer successful result", () => {
  const gate = VG.createRevisionGate();
  let signals = [{ holding: { code: "510500" } }]; // B 已成功写入
  const applyFailure = (req, currentRev) => {
    if (!gate.accept(req, currentRev)) return false; // 旧请求失败：不清空
    signals = null;
    return true;
  };
  const a = gate.next(1); // A 的代次已落后于最新
  gate.next(2); // B 发出
  assert.equal(applyFailure(a, 2), false);
  assert.deepEqual(signals, [{ holding: { code: "510500" } }]);
});


test("A3 aiResultAllowed drops late config/AI responses after holdings or signals change", () => {
  const base = { requestSeq: 3, currentSeq: 3, revAtOpen: 2, holdingsRev: 2, signalsRev: 2, sheetConnected: true };
  assert.equal(VG.aiResultAllowed(base), true);
  // 配置响应晚到：期间持仓改为 rev3
  assert.equal(VG.aiResultAllowed({ ...base, holdingsRev: 3 }), false);
  // AI 响应晚到：信号版本仍是 rev2，持仓已是 rev3
  assert.equal(VG.aiResultAllowed({ ...base, holdingsRev: 3, signalsRev: 2 }), false);
  // 弹层被关闭/替换
  assert.equal(VG.aiResultAllowed({ ...base, sheetConnected: false }), false);
  // 已有更新的 AI 请求
  assert.equal(VG.aiResultAllowed({ ...base, currentSeq: 4 }), false);
  // rev2 正常完成：允许显示/发送
  assert.equal(VG.aiResultAllowed(base), true);
});

/* ---------- W4：更新二次确认的身份比较（update-ui.js 只读纯函数） ---------- */
// update-ui.js 在加载期只写 window.*，函数体内才用 document/state；用最小 window 即可在 Node 里加载。
global.window = { ShisuiUpdateUI: undefined };
global.document = { querySelector: () => null };
require("../src/update-ui.js");
const UU = global.window.ShisuiUpdateUI;

test("updateIdentityDiffers detects version/file/size/sha changes and tolerates missing sha", () => {
  const shown = { latest: "1.4.0.8", file: "Shisui-Setup-1.4.0.8.exe", size: 100, notes: "说明" };
  const same = { version: "1.4.0.8", file: "Shisui-Setup-1.4.0.8.exe", size: 100 };
  assert.equal(UU.updateIdentityDiffers(shown, same), false, "同一份更新");
  assert.equal(UU.updateIdentityDiffers(shown, { ...same, version: "1.4.0.9" }), true, "版本变化");
  assert.equal(UU.updateIdentityDiffers(shown, { ...same, file: "other.exe" }), true, "文件变化");
  assert.equal(UU.updateIdentityDiffers(shown, { ...same, size: 200 }), true, "大小变化");
  // check_update 展示没有 sha256；只有 prepare 一侧存在时不误判。
  assert.equal(UU.updateIdentityDiffers(shown, { ...same, sha256: "abc" }), false, "单侧 sha 不参与比较");
  const withSha = { latest: "1.4.0.8", file: "x.exe", size: 100, sha256: "aaa" };
  assert.equal(UU.updateIdentityDiffers(withSha, { version: "1.4.0.8", file: "x.exe", size: 100, sha256: "bbb" }), true, "sha 变化");
  assert.equal(UU.updateIdentityDiffers(withSha, { version: "1.4.0.8", file: "x.exe", size: 100, sha256: "AAA" }), false, "sha 大小写不敏感");
  assert.equal(UU.updateIdentityDiffers(shown, { version: "" }), true, "prepare 返回空版本视为不同");
  assert.deepEqual(UU.updateIdentityOf({ latest: "1.4.0.8", file: "a.exe", size: 100 }), { version: "1.4.0.8", file: "a.exe", size: 100, sha: "" });
});

test("safeHref only allows absolute http and https links", () => {
  assert.equal(
    VG.safeHref("https://fundf10.eastmoney.com/jbgk_510300.html"),
    "https://fundf10.eastmoney.com/jbgk_510300.html",
  );
  assert.equal(VG.safeHref("http://example.com/a?b=1"), "http://example.com/a?b=1");
  assert.equal(VG.safeHref("javascript:alert(1)"), "", "javascript: 必须被拒绝");
  assert.equal(VG.safeHref("JavaScript:alert(1)"), "", "协议大小写不得绕过");
  assert.equal(VG.safeHref("  javascript:alert(1)  "), "", "前后空白不得绕过");
  assert.equal(VG.safeHref("data:text/html,<script>"), "", "data: 必须被拒绝");
  assert.equal(VG.safeHref("/relative/path"), "", "相对路径不是可外链地址");
  assert.equal(VG.safeHref(""), "");
  assert.equal(VG.safeHref(null), "");
  assert.equal(VG.safeHref(undefined), "");
});

test("safeImageSrc only allows base64 image data URLs", () => {
  const png = "data:image/png;base64,iVBORw0KGgo=";
  assert.equal(VG.safeImageSrc(png), png);
  assert.equal(VG.safeImageSrc("data:image/jpeg;base64,/9j/4AAQ"), "data:image/jpeg;base64,/9j/4AAQ");
  assert.equal(VG.safeImageSrc('data:image/png;base64,x" onerror="alert(1)'), "", "属性注入必须被拒绝");
  assert.equal(VG.safeImageSrc("javascript:alert(1)"), "");
  assert.equal(VG.safeImageSrc("https://example.com/a.png"), "", "只接受 data: 图片");
  assert.equal(VG.safeImageSrc("data:text/html;base64,PHNjcmlwdD4="), "");
  assert.equal(VG.safeImageSrc(""), "");
  assert.equal(VG.safeImageSrc(null), "");
});

/* ---------- Task 5：update-ui.js 独立转义与进度钳位 ---------- */
test("update-ui escText escapes all HTML metacharacters without global esc", () => {
  assert.equal(typeof global.esc, "undefined");
  assert.equal(typeof UU.escText, "function", "update-ui.js 必须提供 escText");
  assert.equal(
    UU.escText(`a&b<c>d"e'f`),
    "a&amp;b&lt;c&gt;d&quot;e&#39;f",
  );
  assert.equal(UU.escText(null), "");
});

test("update-ui clampPercent and progressHtml clamp numeric percentages and reject XSS strings", () => {
  assert.equal(typeof UU.clampPercent, "function", "update-ui.js 必须导出 clampPercent");
  assert.equal(typeof UU.progressHtml, "function", "update-ui.js 必须导出 progressHtml");
  assert.equal(UU.clampPercent(-20), 0);
  assert.equal(UU.clampPercent(150), 100);
  assert.equal(UU.clampPercent("42.5"), 42.5);
  assert.equal(UU.clampPercent(null), null);
  assert.equal(UU.clampPercent(NaN), null);
  assert.equal(UU.clampPercent(Infinity), null);
  assert.equal(UU.clampPercent('50" onclick="alert(1)'), null);

  const clampedHtml = UU.progressHtml({}, "verifying", 250, '<img src=x onerror="alert(1)">');
  assert.match(clampedHtml, /width:100%/);
  assert.match(clampedHtml, /aria-valuenow="100"/);
  assert.ok(!clampedHtml.includes("<img "), "消息中的 HTML 必须被转义");
  assert.ok(clampedHtml.includes("&lt;img src=x onerror=&quot;alert(1)&quot;&gt;"));

  const xssPctHtml = UU.progressHtml({}, "verifying", '50" onclick="alert(1)', "ok");
  assert.ok(!xssPctHtml.includes('onclick='), "恶意 percent 不得注入属性");
  assert.match(xssPctHtml, /aria-busy="true"/, "非有限数字 percent 必须退回不确定态");
});

/* ---------- Task 5：app.js 全量 XSS 转义验证 ---------- */
function loadAppHarness() {
  const elements = new Map();
  function makeStubElement(id = "") {
    const el = {
      id,
      innerHTML: "",
      textContent: "",
      value: "",
      hidden: false,
      disabled: false,
      isConnected: true,
      dataset: {},
      style: {},
      classList: {
        _set: new Set(),
        add(...xs) { xs.forEach((x) => this._set.add(x)); },
        remove(...xs) { xs.forEach((x) => this._set.delete(x)); },
        toggle(x, f) { if (f === undefined) { if (this._set.has(x)) this._set.delete(x); else this._set.add(x); } else if (f) this._set.add(x); else this._set.delete(x); },
        contains(x) { return this._set.has(x); },
      },
      attributes: new Map(),
      setAttribute(k, v) { this.attributes.set(k, String(v)); },
      getAttribute(k) { return this.attributes.get(k) ?? null; },
      removeAttribute(k) { this.attributes.delete(k); },
      addEventListener() {},
      removeEventListener() {},
      querySelector(sel) { return makeStubElement(sel); },
      querySelectorAll() { return []; },
      closest() { return null; },
      insertBefore() {},
      insertAdjacentHTML() {},
      appendChild() {},
      remove() {},
      focus() {},
      scrollIntoView() {},
      getClientRects() { return []; },
      setSelectionRange() {},
    };
    return el;
  }
  const getEl = (sel) => {
    if (!elements.has(sel)) elements.set(sel, makeStubElement(sel));
    return elements.get(sel);
  };
  const doc = {
    documentElement: { dataset: {}, style: {} },
    body: makeStubElement("body"),
    activeElement: null,
    querySelector: (sel) => getEl(sel),
    querySelectorAll: () => [],
    getElementById: (id) => getEl(`#${id}`),
    createElement: (tag) => makeStubElement(tag),
    addEventListener() {},
    removeEventListener() {},
  };
  const storageMap = new Map();
  const storage = {
    getItem: (k) => (storageMap.has(String(k)) ? storageMap.get(String(k)) : null),
    setItem: (k, v) => { storageMap.set(String(k), String(v)); },
    removeItem: (k) => { storageMap.delete(String(k)); },
  };
  let invokeHandler = async () => null;
  const win = {
    innerWidth: 1280,
    document: doc,
    localStorage: storage,
    sessionStorage: storage,
    navigator: { clipboard: { writeText: async () => {} } },
    ShisuiBridge: {
      runtime: "demo",
      isWeb: true,
      isDemo: true,
      isServe: false,
      invoke: (cmd, args) => invokeHandler(cmd, args),
      resetDemoData: async () => null,
    },
    ShisuiHoldingsModel: HM,
    ShisuiResearchModel: RM,
    ShisuiViewGuard: VG,
    ShisuiAiProviders: AP,
    LM,
    getComputedStyle: () => ({ getPropertyValue: () => "#000000" }),
    requestAnimationFrame: () => 0,
    setTimeout,
    clearTimeout,
    addEventListener() {},
    removeEventListener() {},
  };
  const ctx = vm.createContext({
    ...win,
    window: win,
    document: doc,
    localStorage: storage,
    sessionStorage: storage,
    navigator: win.navigator,
    LM,
    getComputedStyle: win.getComputedStyle,
    requestAnimationFrame: win.requestAnimationFrame,
    HTMLElement: function () {},
    CSS: { escape: (s) => String(s) },
    Blob: globalThis.Blob,
    URL: globalThis.URL,
    console: globalThis.console,
    setTimeout,
    clearTimeout,
  });
  const code = fs.readFileSync(path.join(__dirname, "../src/app.js"), "utf8");
  vm.runInContext(code, ctx, { filename: "src/app.js" });
  return {
    ctx,
    getEl,
    setInvoke: (fn) => { invokeHandler = fn; },
    getState: () => vm.runInContext("state", ctx),
  };
}

test("app.js esc() escapes single quotes alongside &, <, >, and double quotes", () => {
  const { ctx } = loadAppHarness();
  assert.equal(ctx.esc(`a&b<c>d"e'f`), "a&amp;b&lt;c&gt;d&quot;e&#39;f");
});

test("app.js renderImportResult escapes metaText (source/as_of/file_modified)", () => {
  const { ctx, getEl, getState } = loadAppHarness();
  const st = getState();
  st.rows = [];
  st.ocr.kind = "file";
  st.ocr.source = '<img src=x onerror="alert(1)">';
  st.ocr.as_of = "<svg onload=1>";
  st.ocr.file_modified = "'onclick=alert(1)";
  st.ocr.preview = [{ code: "510300", name: "沪深300", cost: 3.9, shares: 1000, reviewed: true }];
  ctx.renderImportResult();
  const prevHtml = getEl("#import-preview").innerHTML;
  assert.ok(!prevHtml.includes("<img "), "renderImportResult 不得输出未转义 HTML");
  assert.ok(!prevHtml.includes("<svg onload"), "renderImportResult as_of 不得注入 SVG");
  assert.ok(prevHtml.includes("&lt;img src=x onerror=&quot;alert(1)&quot;&gt;"));
  assert.ok(prevHtml.includes("&lt;svg onload=1&gt;"));
  assert.ok(prevHtml.includes("&#39;onclick=alert(1)"));
});

test("app.js renderOverview and peEvidenceRow escape dynamic strings without double-escaping", () => {
  const { ctx, getEl, getState } = loadAppHarness();
  const st = getState();
  st.holdingsLoadState = "ready";
  st.holdingsLoaded = true;
  st.rows = [{ code: "510300", name: "沪深300ETF", cost: 3.9, shares: 1000 }];
  st.signals = [];
  st.signalsRev = st.holdingsRev;
  st.market = {
    trade_date: "2026-12-11",
    temperature: 45.2,
    temperature_missing: true,
    temperature_reason: '<img src=x onerror="alert(1)">',
    breadth_missing: true,
    breadth_reason: "<svg onload=alert(1)>",
    price_missing: true,
    pct_missing: true,
    amount_missing: true,
    vol_missing: true,
    vol_reason: "<script>alert(1)</script>",
    band: "A&B<tag>",
    adv: 0,
    dec: 0,
    last_price: 3900,
    last_pct: 0.01,
    amount_yi: 9000,
    vol_pct: 0.5,
    spread20: 0.02,
    etf_vol_pct: 0.5,
    margin: { pct_float: 2.1, as_of: "2026-12-10" },
    idx_points: [],
    risks: [],
    sources: [],
    review: {
      rule_version: "v1<xss>",
      eval_date: "2026-12-11",
      badge: "中性",
      summary: "摘要",
      conflicts: [],
      market: [],
      pe: [
        { name: "沪深300", status: "insufficient_sample", sample: '<img src=x>', pe: 12.3, as_of: "2026-12-11" },
      ],
    },
  };
  ctx.renderOverview();
  const html = getEl("#tab-overview").innerHTML;
  assert.ok(!html.includes("<img "), "renderOverview 不得保留未转义 <img>");
  assert.ok(!html.includes("<svg onload"), "renderOverview 不得保留未转义 <svg onload>");
  assert.ok(html.includes("&lt;svg onload=alert(1)&gt;"));
  assert.ok(!html.includes("<script>"), "renderOverview 不得保留未转义 <script>");
  assert.ok(html.includes('<span class="unit">个百分点</span>'), "安全 HTML 标记不得被双重转义");

  // 验证温度可用时 m.band 不被双重转义
  st.market.temperature_missing = false;
  st.market.amount_missing = false;
  st.market.vol_missing = false;
  ctx.renderOverview();
  const htmlAvail = getEl("#tab-overview").innerHTML;
  assert.ok(htmlAvail.includes("A&amp;B&lt;tag&gt;"), "band 应单次转义");
  assert.ok(!htmlAvail.includes("A&amp;amp;B"), "band 不得被双重转义");

  const peBad = ctx.peEvidenceRow({
    name: "指数'A",
    status: "insufficient_sample",
    sample: "<img src=x>",
    pe: "<script>",
  });
  assert.ok(!peBad.includes("<img") && !peBad.includes("<script"));
  assert.match(peBad, /样本不足（—\/500）/);

  const peRsBad = ctx.peEvidenceRowRs({
    name: "指数'B",
    status: "insufficient_sample",
    sample: "<img src=x>",
    pe: null,
    reason: "<svg>",
  });
  assert.ok(!peRsBad.includes("<img") && !peRsBad.includes("<svg"));
  assert.match(peRsBad, /样本不足（—\/500）/);
});

test("app.js rsValuation, rsSentiment, rsChecklist, researchWorkbenchHtml, renderPortfolioReview, loadEtfVerify, reportStatusHtml escape untrusted inputs", async () => {
  const { ctx, getState, setInvoke } = loadAppHarness();

  const valHtml = ctx.rsValuation({
    m: { sources: [] },
    peRows: [{ name: "沪深300", status: "insufficient_sample", sample: "<img src=x>", reason: "<svg>" }],
    valuations: [{ name: "宽基", pct: 0.5, as_of: "2026-12-11" }],
    review: {
      dividend_spread: { value: null, reason: "<img src=x>", detail: "明细", as_of: "2026-12-11" },
      earnings_spread: { value: 1.5, pct: 0.5, history_value: 1.2, history_as_of: "2026-12-10", reason: "OK", detail: "明细", as_of: "2026-12-11" },
    },
    div: { dy: "<script>", date: "<svg>" },
    bond10: "<img src=x>",
    bondAsOf: "2026-12-11",
  });
  assert.ok(!valHtml.includes("<img") && !valHtml.includes("<svg") && !valHtml.includes("<script"));

  const sentMissingHtml = ctx.rsSentiment({
    m: {
      temperature: null,
      temperature_missing: true,
      temperature_reason: "<img src=x>",
      amount_missing: true,
      vol_missing: true,
      vol_reason: "<svg onload=1>",
      idx_points: [],
      band: "冷却&温和",
    },
    marketObs: [],
    evalDate: "2026-12-11",
  });
  assert.ok(!sentMissingHtml.includes("<img") && !sentMissingHtml.includes("<svg"));

  const sentOkHtml = ctx.rsSentiment({
    m: {
      temperature: 25.0,
      temperature_missing: false,
      amount_missing: false,
      amount_yi: 8000,
      vol_missing: false,
      idx_points: [],
      band: "冷却&温和",
    },
    marketObs: [],
    evalDate: "2026-12-11",
  });
  assert.ok(sentOkHtml.includes("冷却&amp;温和"));
  assert.ok(!sentOkHtml.includes("冷却&amp;amp;温和"), "rsSentiment band 不得被双重转义");

  const chkHtml = ctx.rsChecklist({
    ruleVersion: "<img src=x>",
    evalDate: "2026-12-11",
    marketObs: [],
    peRows: [],
    conflicts: [],
  });
  assert.ok(!chkHtml.includes("<img"));
  assert.ok(chkHtml.includes("&lt;img src=x&gt;"));

  const st = getState();
  st.researchWorkbench.snapshot = {
    id: "snap-1",
    coverage: { available: "<img src=x>" },
    gaps: [],
    items: [],
  };
  const rwHtml = ctx.researchWorkbenchHtml();
  assert.ok(!rwHtml.includes("<img"));
  assert.match(rwHtml, />0 条可用 · 0 项缺口</);

  const pfBody = { innerHTML: "" };
  const pfSub = { textContent: "" };
  const origQuery = ctx.document.querySelector;
  ctx.document.querySelector = (sel) => {
    if (sel === "#pf-review-body") return pfBody;
    if (sel === "#pf-review-sub") return pfSub;
    return origQuery(sel);
  };
  ctx.renderPortfolioReview({
    index_exposures: [],
    quoted_market_value: 10000,
    unquoted_count: 0,
    unverified_count: "<img src=x>",
    research_priority: { status: "not_ready", open_items: [] },
  });
  assert.ok(!pfBody.innerHTML.includes("<img"));
  assert.match(pfBody.innerHTML, /（— 只持仓待核验/);
  ctx.document.querySelector = origQuery;

  // loadEtfVerify 两个 tracking 分支都校验 t.window
  const verifySub = { textContent: "" };
  const verifyBody = { innerHTML: "", isConnected: true };
  const container = {
    querySelector: (sel) => (sel === "#etf-verify-sub" ? verifySub : sel === "#etf-verify-body" ? verifyBody : null),
  };
  setInvoke(async () => ({
    binding: {
      status: "verified",
      index_name: "沪深300",
      index_code: "000300",
      source_url: "https://example.com",
      verified_at: "2026-12-11",
      management_fee: "0.5%",
      custody_fee: "0.1%",
      dividend_note: "—",
    },
    metrics: {
      rule_version: "v1",
      nav_source: null,
      quote_source: null,
      index_source: null,
      premium: { status: "missing", reason: "MISSING", detail: "" },
      tracking: {
        status: "available",
        window: "<img src=x>",
        difference: 0.001,
        error_annualized: 0.002,
        start: "2026-09-01",
        end: "2026-12-11",
        detail: "",
      },
      nav_as_of: "2026-12-11",
      nav_latest: 4.1,
    },
  }));
  await ctx.loadEtfVerify("510300", container);
  assert.ok(!verifyBody.innerHTML.includes("<img"));
  assert.match(verifyBody.innerHTML, /跟踪偏离（近 — 个共同日/);

  setInvoke(async () => ({
    binding: {
      status: "verified",
      index_name: "沪深300",
      index_code: "000300",
      source_url: "https://example.com",
      verified_at: "2026-12-11",
      management_fee: "0.5%",
      custody_fee: "0.1%",
      dividend_note: "—",
    },
    metrics: {
      rule_version: "v1",
      nav_source: null,
      quote_source: null,
      index_source: null,
      premium: { status: "missing", reason: "MISSING", detail: "" },
      tracking: {
        status: "insufficient_sample",
        window: "<svg onload=1>",
        difference: 0.001,
        error_annualized: null,
        reason: "INSUFFICIENT",
        detail: "",
      },
      nav_as_of: "2026-12-11",
      nav_latest: "<script>",
    },
  }));
  await ctx.loadEtfVerify("510300", container);
  assert.ok(!verifyBody.innerHTML.includes("<svg") && !verifyBody.innerHTML.includes("<script"));
  assert.match(verifyBody.innerHTML, /跟踪偏离（近 — 个共同日/);

  const repHtml = ctx.reportStatusHtml({
    task_enabled: false,
    last_run: null,
    last_error: null,
    latest_report: null,
    latest_report_date: null,
    report_count: "<img src=x>",
    latest_write_error: null,
  });
  assert.ok(!repHtml.includes("<img"));
  assert.match(repHtml, /历史报告 0 份/);
});
