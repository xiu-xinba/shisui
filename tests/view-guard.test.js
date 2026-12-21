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
  assert.deepEqual(UU.updateIdentityOf({ latest: "1.4.0.8", file: "a.exe", size: 100 }), { version: "1.4.0.8", file: "a.exe", size: 100, sha: "", reconfirmed: false });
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
  let invokeHandler = async (cmd) => {
    if (cmd === "load_holdings_state") return { holdings: [], revision: "sha256:init" };
    return null;
  };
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

/* ---------- Task 6：app.js 并发竞态、负成本、图表健壮性与无障碍契约 ---------- */
async function loadTask6AppHarness({ innerWidth = 1280, echartsMock = null, computedProps = null, matchMedia = null } = {}) {
  const elements = new Map();
  const docListeners = { click: [], keydown: [], input: [] };
  const winListeners = { resize: [] };
  const rafCallbacks = [];

  function makeEl(id = "", tagName = "DIV") {
    const attrs = new Map();
    const classes = new Set();
    const listeners = new Map();
    const el = {
      id,
      tagName,
      innerHTML: "",
      textContent: "",
      value: "",
      hidden: false,
      disabled: false,
      isConnected: true,
      dataset: {},
      style: {},
      elements: {},
      attributes: attrs,
      classList: {
        add(...xs) { xs.forEach((x) => classes.add(x)); },
        remove(...xs) { xs.forEach((x) => classes.delete(x)); },
        toggle(x, f) {
          if (f === undefined) {
            if (classes.has(x)) classes.delete(x);
            else classes.add(x);
          } else if (f) classes.add(x);
          else classes.delete(x);
        },
        contains(x) { return classes.has(x); },
      },
      setAttribute(k, v) { attrs.set(k, String(v)); },
      getAttribute(k) { return attrs.has(k) ? attrs.get(k) : null; },
      removeAttribute(k) { attrs.delete(k); },
      addEventListener(type, fn, capture) {
        if (!listeners.has(type)) listeners.set(type, []);
        listeners.get(type).push({ fn, capture: !!capture });
      },
      removeEventListener(type, fn) {
        if (!listeners.has(type)) return;
        listeners.set(type, listeners.get(type).filter((x) => x.fn !== fn));
      },
      dispatch(type, eventObj = {}) {
        let stopped = false;
        let prevented = false;
        const ev = {
          target: el,
          currentTarget: el,
          preventDefault() { prevented = true; },
          stopPropagation() { stopped = true; },
          ...eventObj,
        };
        for (const h of listeners.get(type) || []) {
          h.fn(ev);
          if (stopped) break;
        }
        return { prevented, stopped };
      },
      querySelector(sel) { return getEl(sel); },
      querySelectorAll() { return []; },
      closest() { return null; },
      contains(other) { return other === el; },
      insertBefore() {},
      insertAdjacentHTML() {},
      insertAdjacentElement() {},
      appendChild() {},
      remove() {},
      focus() { doc.activeElement = el; },
      select() {},
      scrollIntoView() {},
      getClientRects() { return [{}]; },
      setSelectionRange() {},
    };
    return el;
  }

  const getEl = (sel) => {
    if (!elements.has(sel)) {
      const id = sel.startsWith("#") ? sel.slice(1) : "";
      elements.set(sel, makeEl(id));
    }
    return elements.get(sel);
  };

  const doc = {
    documentElement: { dataset: {}, style: {} },
    body: makeEl("body", "BODY"),
    activeElement: null,
    querySelector: (sel) => getEl(sel),
    querySelectorAll: () => [],
    getElementById: (id) => getEl(`#${id}`),
    createElement: (tag) => makeEl("", String(tag || "div").toUpperCase()),
    addEventListener(type, fn, capture) {
      if (!docListeners[type]) docListeners[type] = [];
      docListeners[type].push({ fn, capture: !!capture });
    },
    removeEventListener(type, fn, capture) {
      if (!docListeners[type]) return;
      docListeners[type] = docListeners[type].filter((x) => x.fn !== fn || x.capture !== !!capture);
    },
  };
  doc.activeElement = doc.body;

  const storageMap = new Map();
  const storage = {
    getItem: (k) => (storageMap.has(String(k)) ? storageMap.get(String(k)) : null),
    setItem: (k, v) => { storageMap.set(String(k), String(v)); },
    removeItem: (k) => { storageMap.delete(String(k)); },
  };
  let invokeHandler = async (cmd) => {
    if (cmd === "load_holdings_state") return { holdings: [], revision: "sha256:init" };
    return null;
  };
  let confirmHandler = async () => true;
  const win = {
    innerWidth,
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
    echarts: echartsMock,
    getComputedStyle: () => ({
      getPropertyValue: (prop) => (computedProps && prop in computedProps ? computedProps[prop] : "#000000"),
    }),
    ...(matchMedia ? { matchMedia } : {}),
    requestAnimationFrame: (fn) => {
      rafCallbacks.push(fn);
      return rafCallbacks.length;
    },
    setTimeout,
    clearTimeout,
    addEventListener(type, fn) {
      if (!winListeners[type]) winListeners[type] = [];
      winListeners[type].push(fn);
    },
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
    confirm: (msg) => confirmHandler(msg),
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

  // 等待 app.js 启动时触发的 loadMarket() / loadHoldings() 微任务自然收尾
  for (let i = 0; i < 10; i++) await Promise.resolve();

  return {
    ctx,
    doc,
    win,
    getEl,
    makeEl,
    setInvoke: (fn) => { invokeHandler = fn; },
    setConfirm: (fn) => { confirmHandler = fn; },
    getState: () => vm.runInContext("state", ctx),
    getCurrentPage: () => vm.runInContext("currentPage", ctx),
    flushRaf: () => {
      while (rafCallbacks.length) {
        const fn = rafCallbacks.shift();
        fn();
      }
    },
    dispatchDocKeydownCapture: async (key, extra = {}) => {
      let prevented = false;
      let stopped = false;
      const ev = {
        key,
        preventDefault() { prevented = true; },
        stopPropagation() { stopped = true; },
        ...extra,
      };
      for (const h of docListeners.keydown.filter((x) => x.capture)) {
        await h.fn(ev);
        if (stopped) break;
      }
      return { prevented, stopped };
    },
  };
}

test("Task 6: negative diluted cost parity across overview, holdings row, and holding detail", async () => {
  const { ctx, getEl, getState } = await loadTask6AppHarness();
  const st = getState();
  st.holdingsLoadState = "ready";
  st.holdingsLoaded = true;
  st.holdingsError = null;
  st.rows = [{ code: "510300", name: "沪深300ETF", cost: -1.0, shares: 1000 }];
  st.signals = [{ holding: { code: "510300", name: "沪深300ETF" }, quote: { price: 4.0, date: "2026-12-11", source: "demo" }, tech: null }];
  st.signalsRev = st.holdingsRev;
  st.market = {
    trade_date: "2026-12-11",
    temperature: 45,
    band: "温和",
    adv: 2500,
    dec: 2000,
    last_price: 3900,
    last_pct: 0.01,
    amount_yi: 9000,
    vol_pct: 0.5,
    spread20: 0.01,
    etf_vol_pct: 0.5,
    idx_points: [],
    risks: [],
    sources: [],
  };

  ctx.renderOverview();
  const ovHtml = getEl("#tab-overview").innerHTML;
  assert.match(ovHtml, /\+0\.50<span class="unit">万<\/span>/, "总览负成本组合应显示绝对浮盈 +0.50万");
  assert.match(ovHtml, /— · 1 只可计算/, "总览负成本组合收益率必须显式为 —");

  const rowHtml = ctx.holdingsRowHtml({
    row: st.rows[0],
    index: 0,
    tech: null,
    quote: { price: 4.0 },
    techError: "",
  });
  assert.match(rowHtml, /-1\.000/);
  assert.ok(!rowHtml.includes(">不适用<"), "持仓表负成本收益率单元格不得渲染为 不适用");
  assert.match(rowHtml, /<td class="hold-num hold-pnl " title="[^"]*">—<\/td>/);

  ctx.renderHoldings();
  const holdHtml = getEl("#tab-holdings").innerHTML;
  assert.match(holdHtml, /-0\.10<span class="unit">万<\/span>/, "持仓汇总成本卡应显示负成本 -0.10万");
  assert.match(holdHtml, /\+0\.50<span class="unit">万<\/span>/, "持仓汇总浮盈卡应显示 +0.50万");
  assert.match(holdHtml, /— · 1 只可计算/, "持仓汇总浮盈说明收益率应显式为 —");

  const detail = ctx.holdingDetailBody(0);
  assert.match(detail.html, /— · \+0\.50<span class="unit">万<\/span>/, "详情面板负成本应显示「— · +0.50万」");
  assert.ok(!detail.html.includes("不适用"), "详情面板负成本有价格与份额时不得显示 不适用");
});

test("Task 6: loadHoldings coalesces in-flight calls and sets ready before computeSignals", async () => {
  const { ctx, getState, setInvoke } = await loadTask6AppHarness();
  const st = getState();
  st.holdingsLoadState = "loading";
  st.holdingsLoaded = false;

  let loadCalls = 0;
  let loadStateWhenSignalsStarted = null;
  let resolveLoad;
  const loadDeferred = new Promise((r) => { resolveLoad = r; });

  setInvoke(async (cmd) => {
    if (cmd === "load_holdings_state") {
      loadCalls += 1;
      return loadDeferred;
    }
    if (cmd === "get_quote_snapshot") {
      loadStateWhenSignalsStarted = st.holdingsLoadState;
      return { quotes: [] };
    }
    if (cmd === "compute_signals") return [];
    return null;
  });

  const p1 = ctx.loadHoldings();
  const p2 = ctx.loadHoldings();
  assert.equal(p1, p2, "并发 loadHoldings 调用必须复用同一在途 Promise");

  resolveLoad({ holdings: [{ code: "510300", name: "沪深300", cost: 3.5, shares: 100 }], revision: "sha256:abc" });
  await Promise.all([p1, p2]);
  assert.equal(loadCalls, 1, "并发 loadHoldings 只应触发一次后端读取");
  assert.equal(st.holdingsLoadState, "ready");
  assert.equal(loadStateWhenSignalsStarted, "ready", "触发 computeSignals 时 holdingsLoadState 必须已为 ready");
});

test("Task 6: refreshMarket keeps state.marketRefreshing guard until all sub-tasks finish", async () => {
  const { ctx, getState, setInvoke } = await loadTask6AppHarness();
  const st = getState();
  let resolveSignals;
  const sigPromise = new Promise((r) => { resolveSignals = r; });
  let marketCalls = 0;

  setInvoke(async (cmd) => {
    if (cmd === "fetch_market") {
      marketCalls += 1;
      return { trade_date: "2026-12-11", sources: [], idx_points: [], risks: [] };
    }
    if (cmd === "get_quote_snapshot") {
      await sigPromise;
      return { quotes: [] };
    }
    if (cmd === "compute_signals") return [];
    return null;
  });

  const firstRefresh = ctx.refreshMarket();
  assert.equal(st.marketRefreshing, true);
  // 模拟 loadMarket 已返回，但 computeSignals 仍在途
  for (let i = 0; i < 6; i++) await Promise.resolve();
  assert.equal(st.marketLoading, false);
  assert.equal(st.marketRefreshing, true, "loadMarket 结束后 marketRefreshing 必须仍为 true");

  // 此时再次触发 refreshMarket 应被守卫拦住
  await ctx.refreshMarket();
  assert.equal(marketCalls, 1, "marketRefreshing 期间不得重复启动 refreshMarket");

  resolveSignals();
  await firstRefresh;
  assert.equal(st.marketRefreshing, false, "全部异步子任务完成后才释放 marketRefreshing");
});

test("Task 6: ECharts normalizes missing dates / NaN closes and guards rAF initialization against page switches", async () => {
  let initCalls = 0;
  let lastOption = null;
  const echartsMock = {
    init() {
      initCalls += 1;
      return {
        setOption(opt) { lastOption = opt; },
        resize() {},
        dispose() {},
      };
    },
  };
  const { ctx, getEl, getState, flushRaf } = await loadTask6AppHarness({ echartsMock });
  const st = getState();
  st.market = {
    trade_date: "2026-12-11",
    sources: [],
    risks: [],
    idx_points: [
      { date: "2026-12-09", close: 3900 },
      { date: null, close: NaN },
      { date: "2026-12-11", close: 3920 },
    ],
  };
  st.researchMode = "market";
  st.researchTab = "sentiment";

  // 进入研判情绪页排入 rAF，但在帧回调前切走页面 -> 不得初始化 idxChart
  await ctx.navigate("research");
  await ctx.navigate("overview");
  flushRaf();
  assert.equal(initCalls, 0, "切页后 rAF 回调不得在隐藏 DOM 初始化 ECharts");
  assert.equal(st.idxChart, null);

  // 留在研判情绪页：安全清洗缺失日期与 NaN close
  await ctx.navigate("research");
  getEl("#idx-chart");
  flushRaf();
  assert.equal(initCalls, 1, "停留在当前页时应初始化 idxChart");
  assert.deepEqual(Array.from(lastOption.xAxis.data), ["12-09", "—", "12-11"]);
  assert.deepEqual(Array.from(lastOption.series[0].data), [3900, null, 3920]);
});

test("Task 6: AI model picker ARIA contract, focusout close, and Escape closes popup before fullscreen", async () => {
  const { ctx, doc, makeEl, setInvoke, dispatchDocKeydownCapture } = await loadTask6AppHarness();
  const invCalls = [];
  setInvoke(async (cmd) => {
    invCalls.push(cmd);
    if (cmd === "is_fullscreen") return true;
    return null;
  });

  // 1. HTML 属性检查
  const st = ctx.window;
  assert.ok(st);
  const vmState = vm.runInContext("state", ctx);
  vmState.aiDraft = { id: "p1", name: "OpenAI", base_url: "https://api.openai.com/v1", model: "gpt-4o", isNew: false };
  vmState.aiProviders = { active_id: "p1", providers: [{ id: "p1", name: "OpenAI", base_url: "https://api.openai.com/v1", model: "gpt-4o", has_key: true }] };
  const editorHtml = ctx.aiProviderEditorHtml();
  const modelMatch = editorHtml.match(/<input id="ai-model"[^>]*>/);
  assert.ok(modelMatch);
  assert.ok(!/role="combobox"|aria-expanded=|aria-controls=|aria-haspopup=|aria-autocomplete=/.test(modelMatch[0]), "#ai-model 必须是纯文本输入框");
  assert.match(editorHtml, /id="ai-model-caret"[^>]*aria-expanded="false"/);
  assert.match(editorHtml, /id="ai-model-caret"[^>]*aria-controls="ai-model-pop"/);
  assert.match(editorHtml, /id="ai-model-caret"[^>]*aria-haspopup="dialog"/);
  assert.match(editorHtml, /id="ai-model-search"[^>]*role="combobox"/);
  assert.match(editorHtml, /id="ai-model-search"[^>]*aria-expanded="true"/);
  assert.match(editorHtml, /id="ai-model-search"[^>]*aria-controls="ai-model-list"/);
  assert.match(editorHtml, /id="ai-model-search"[^>]*aria-autocomplete="list"/);

  // 2. bindModelPicker 行为 + focusout + Escape 优先级
  const fieldEl = makeEl("ai-model-field");
  const modelInput = makeEl("ai-model", "INPUT");
  const caretBtn = makeEl("ai-model-caret", "BUTTON");
  const pop = makeEl("ai-model-pop");
  pop.hidden = true;
  const searchInput = makeEl("ai-model-search", "INPUT");
  const listEl = makeEl("ai-model-list", "UL");
  const emptyEl = makeEl("ai-model-pop-empty");
  const countEl = makeEl("ai-model-pop-count");
  const outsideEl = makeEl("ai-fetch-models", "BUTTON");

  const insideSet = new Set([fieldEl, modelInput, caretBtn, pop, searchInput, listEl, emptyEl, countEl]);
  fieldEl.contains = (target) => insideSet.has(target);
  pop.closest = (sel) => (sel === "#ai-model-field" ? fieldEl : null);

  const origGetById = doc.getElementById;
  doc.getElementById = (id) => {
    if (id === "ai-model-pop") return pop;
    if (id === "ai-model-caret") return caretBtn;
    if (id === "ai-model-search") return searchInput;
    if (id === "ai-model") return modelInput;
    if (id === "ai-model-field") return fieldEl;
    return origGetById(id);
  };

  const picker = ctx.bindModelPicker({
    modelInput,
    caretBtn,
    pop,
    searchInput,
    listEl,
    emptyEl,
    countEl,
    getModels: () => ["gpt-4o", "gpt-4.1"],
  });
  picker.refresh();
  picker.open();
  assert.equal(pop.hidden, false);
  assert.equal(caretBtn.getAttribute("aria-expanded"), "true");

  // 焦点仍在 field 内部时不关闭
  fieldEl.dispatch("focusout", { relatedTarget: searchInput });
  assert.equal(pop.hidden, false, "焦点留在 #ai-model-field 内部时不应关闭");

  // 焦点移出 #ai-model-field 时自动关闭
  fieldEl.dispatch("focusout", { relatedTarget: outsideEl });
  assert.equal(pop.hidden, true, "focusout 移出 #ai-model-field 时必须关闭 #ai-model-pop");
  assert.equal(caretBtn.getAttribute("aria-expanded"), "false");

  // 重新打开并触发捕获阶段 Escape：必须优先关闭 #ai-model-pop 而不调用 is_fullscreen / exit_fullscreen
  picker.open();
  assert.equal(pop.hidden, false);
  const escRes = await dispatchDocKeydownCapture("Escape");
  assert.equal(escRes.prevented, true);
  assert.equal(pop.hidden, true, "捕获阶段 Escape 必须优先关闭 #ai-model-pop");
  assert.equal(caretBtn.getAttribute("aria-expanded"), "false");
  assert.ok(!invCalls.includes("exit_fullscreen") && !invCalls.includes("is_fullscreen"), "关闭模型下拉时不得触发退出全屏");

  doc.getElementById = origGetById;
});

test("Task 6: Compass renders 3rd disclosure, walkforwardError shows 读取失败, aria-live removed on containers, busy buttons use aria-disabled", async () => {
  const { ctx, getEl, getState, setInvoke } = await loadTask6AppHarness();
  const st = getState();
  setInvoke(async (cmd) => {
    if (cmd === "get_compass_walkforward_report") throw new Error("walkforward file corrupted");
    return null;
  });
  ctx.renderCompass();
  for (let i = 0; i < 6; i++) await Promise.resolve();

  const cpHtml = getEl("#tab-compass").innerHTML;
  const detailsCount = (cpHtml.match(/<details class="cp-secondary"/g) || []).length;
  assert.equal(detailsCount, 3, "罗盘必须包含 3 个 .cp-secondary 折叠区");
  assert.match(cpHtml, /id="compass-tech-wrap"[\s\S]*技术指令说明/);
  assert.match(cpHtml, /conclusion_allowed=false/);
  assert.equal(getEl("#cp-wf-summary-chip").textContent, "读取失败", "walkforwardError 存在时摘要 chip 必须显示 读取失败");

  assert.ok(!/<section id="compass-assessment"[^>]*aria-live=/.test(cpHtml), "#compass-assessment 不得带容器级 aria-live");

  const repHtml = ctx.reportPanelHtml();
  assert.ok(!/<div id="report-status"[^>]*aria-live=/.test(repHtml), "#report-status 不得带容器级 aria-live");

  ctx.renderDataPanel(getEl("#settings-panel"));
  const dataHtml = getEl("#settings-panel").innerHTML;
  assert.ok(!/<div[^>]*id="data-status"[^>]*aria-live=/.test(dataHtml), "#data-status 不得带容器级 aria-live");
  assert.ok(!/<div[^>]*id="pack-status-body"[^>]*aria-live=/.test(dataHtml), "#pack-status-body 不得带容器级 aria-live");
  assert.ok(!/<div[^>]*id="pack-health-body"[^>]*aria-live=/.test(dataHtml), "#pack-health-body 不得带容器级 aria-live");

  st.marketRefreshing = true;
  const barHtml = ctx.contextBarHtml();
  assert.ok(!/data-retry-market[^>]*\sdisabled(?=[\s=>])/.test(barHtml), "[data-retry-market] 忙碌态不得使用原生 disabled");
  assert.match(barHtml, /data-retry-market[^>]*aria-disabled="true"/);
  assert.match(barHtml, /data-retry-market[^>]*aria-busy="true"/);

  const statusHtml = ctx.pageStatusHtml({
    kind: "error",
    reason: "行情获取失败",
    primary: { label: "重试行情", action: "retry-market" },
    secondary: { label: "数据与缓存", action: "open-data" },
  });
  assert.ok(!/data-retry-market[^>]*\sdisabled(?=[\s=>])/.test(statusHtml), "pageStatusHtml [data-retry-market] 忙碌态不得使用原生 disabled");
  assert.match(statusHtml, /data-retry-market[^>]*aria-disabled="true"/);
  assert.match(statusHtml, /data-retry-market[^>]*aria-busy="true"/);
  assert.doesNotMatch(statusHtml, /data-open-data[^>]*aria-busy="true"/, "非重试按钮不应附带行情忙碌态 ARIA");

  st.marketRefreshing = false;
  st.marketLoading = false;
  const idleStatusHtml = ctx.pageStatusHtml({
    kind: "error",
    reason: "行情获取失败",
    primary: { label: "重试行情", action: "retry-market" },
  });
  assert.doesNotMatch(idleStatusHtml, /data-retry-market[^>]*aria-busy="true"/);

  st.compass = {
    selected: "000300",
    assessment: {
      index_code: "000300",
      index_name: "沪深300",
      rule_version: "shisui-compass-analysis/2",
      as_of: "2026-12-11",
      eval_date: "2026-12-11",
      price_basis: "unadjusted_price_only_no_dividends",
      conclusion_allowed: false,
      blockers: [],
      gaps: [],
      assessment: {
        valuation: { state: "fair", status: "available", as_of: "2026-12-11", missing: [] },
        quality: { state: "insufficient_data", status: "missing", as_of: "2026-12-11", available: [], missing: [] },
        trend: {
          state: "uptrend",
          status: "available",
          as_of: "2026-12-11",
          ma200: { close: 3800, ma200: 3800, samples: 200 },
          ma200_position: null,
          missing: [],
        },
        discipline: { status: "missing", as_of: "2026-12-11", missing_fields: [], invalid_fields: [], missing: [] },
        product: { status: "missing", as_of: "2026-12-11", missing: [] },
        context: { status: "missing", as_of: "2026-12-11", missing: [] },
        missing: [],
      },
    },
  };
  const tieHtml = ctx.compassAssessmentHtml();
  assert.match(tieHtml, /持平 MA200/, "close == ma200 时应渲染 持平 MA200");
  assert.doesNotMatch(tieHtml, /收盘— MA200/, "不得再渲染 收盘— MA200");
});

test("Task 6: delete holding confirm specifies name, code, and scope; file-mode import hides OCR checkboxes", async () => {
  const { ctx, getEl, getState, setConfirm } = await loadTask6AppHarness();
  const st = getState();
  st.rows = [{ code: "510300", name: "沪深300ETF", cost: 3.9, shares: 1000 }];

  const confirms = [];
  setConfirm(async (msg) => {
    confirms.push(msg);
    return false;
  });

  ctx.openHoldingForm(0);
  const delBtn = getEl("#hf-delete");
  await delBtn.dispatch("click");
  assert.equal(confirms.length, 1);
  assert.match(confirms[0], /沪深300ETF/);
  assert.match(confirms[0], /510300/);
  assert.match(confirms[0], /行情缓存/);

  st.ocr.kind = "file";
  st.ocr.preview = [{ code: "510300", name: "沪深300ETF", cost: 3.9, shares: 1000 }];
  ctx.renderImportResult();
  const prevHtml = getEl("#import-preview").innerHTML;
  assert.ok(!/data-review=/.test(prevHtml), "文件导入模式不得渲染 OCR 逐行核对复选框");
});

test("Task 7: CSS 缺陷修复与样式归属契约验证", () => {
  const readCss = (name) => fs.readFileSync(path.join(__dirname, "..", "src", name), "utf8");
  const styles = readCss("styles.css");
  const layout = readCss("layout.css");
  const research = readCss("research.css");
  const quota = readCss("quota.css");

  for (const [name, css] of [["styles.css", styles], ["layout.css", layout], ["research.css", research], ["quota.css", quota]]) {
    let depth = 0;
    for (const ch of css) {
      if (ch === "{") depth += 1;
      else if (ch === "}") depth -= 1;
      assert.ok(depth >= 0, `${name} 花括号不配对（多余闭合）`);
    }
    assert.equal(depth, 0, `${name} 花括号必须成对闭合`);
  }

  // 1. .settings-card-ai 不裁剪 #ai-model-pop
  assert.match(layout, /\.settings-card-ai\s*\{[^}]*\}/);
  const cardAiRule = layout.match(/\.settings-card-ai\s*\{[^}]*\}/)[0];
  assert.doesNotMatch(cardAiRule, /overflow\s*:\s*hidden/, ".settings-card-ai 不得设置 overflow: hidden");

  // 2. .sheet sticky 底部 22px 贴底
  const sheetActionsRule = layout.match(/\.sheet\s*>\s*\.sheet-actions,\s*\.sheet-body\s*>\s*\.sheet-actions\s*\{[^}]*\}/)?.[0] || "";
  assert.match(sheetActionsRule, /padding-bottom\s*:\s*22px|padding\s*:[^;]*\b22px\s*;/);
  assert.match(sheetActionsRule, /margin-bottom\s*:\s*-22px/);
  const importConfirmRule = layout.match(/\.import-confirm\s*\{[^}]*\}/)?.[0] || "";
  assert.match(importConfirmRule, /padding\s*:\s*10px\s+0\s+22px/);
  assert.match(importConfirmRule, /margin-bottom\s*:\s*-22px/);

  // 3. 暗色对比度修复（--accent-ink）
  const closePrefRule = layout.match(/\.settings-panel\s+\[data-close-pref\]\.active\s*\{[^}]*\}/)?.[0] || "";
  assert.match(closePrefRule, /color\s*:\s*var\(--accent-ink\)/);
  assert.match(closePrefRule, /border-color\s*:\s*var\(--accent-ink\)/);
  assert.match(layout, /\.theme-option-state\s*\{[^}]*color\s*:\s*var\(--accent-ink\)/);
  assert.match(layout, /\.update-version-row\s+\.to\s*\{[^}]*color\s*:\s*var\(--accent-ink\)/);
  assert.match(styles, /\.action-card\s+li::marker\s*\{[^}]*color\s*:\s*var\(--accent-ink\)/);

  // 4. ol.update-steps-bar 重命名
  assert.match(layout, /ol\.update-steps-bar\s*\{/);
  assert.doesNotMatch(layout, /ol\.update-flow/);

  // 5. 缺失规则与忙态 hover
  assert.match(quota, /\.quota-not-queried\s*\{[^}]*grid-column\s*:\s*1\s*\/\s*-1/);
  assert.match(research, /\.ai-review-model\s*\{[^}]*font-size\s*:\s*var\(--font-aux\)[^}]*color\s*:\s*var\(--label-3\)/);
  assert.match(styles, /\.btn:hover:not\(:disabled\):not\(\[aria-disabled="true"\]\)/);
  assert.match(styles, /\.btn-primary:hover:not\(:disabled\):not\(\[aria-disabled="true"\]\)/);

  // 6. 断点、100dvh 与 prefers-reduced-motion
  assert.match(research, /@media\s*\(max-width:\s*1279\.98px\)/);
  assert.doesNotMatch(research, /@media\s*\(max-width:\s*1279px\)/);
  assert.match(quota, /@media\s*\(max-width:\s*980px\)/);
  assert.doesNotMatch(quota, /@media\s*\(max-width:\s*960px\)/);
  assert.match(styles, /\.sheet\s*\{[^}]*max-height\s*:\s*calc\(100dvh\s*-\s*120px\)/);
  assert.doesNotMatch(layout, /\*\s*,\s*\*::before\s*,\s*\*::after\s*\{[^}]*animation-duration\s*:\s*\.01ms/);
  assert.match(layout, /\[data-motion="reduced"\][\s\S]*:not\(\.spinner\)/);
  assert.match(layout, /:root:not\(\[data-motion="full"\]\)[\s\S]*:not\(\.spinner\)/);
  assert.match(layout, /\.spinner\s*\{\s*animation-duration\s*:\s*2\.5s/);
  assert.match(styles, /:root:not\(\[data-motion="full"\]\)\s+\.spinner\s*\{\s*animation-duration\s*:\s*2\.5s/);

  // 6b. <=680px 响应式修复
  const layout680 = layout.slice(layout.indexOf("@media (max-width: 680px)"));
  assert.match(layout680, /\.import-sheet\s+\.rs-card\s*\{[^}]*overflow-x\s*:\s*auto/);
  assert.match(layout680, /\.ov-pe-row/);
  assert.match(layout680, /\.rs-pe-row/);
  assert.match(layout680, /\.overview-ledger\s+\.ledger-metric:last-child\s*\{[^}]*grid-column\s*:\s*1\s*\/\s*-1/);

  // 7. 死选择器与重复清理 + 语义令牌
  assert.doesNotMatch(styles, /\.date-chip/);
  assert.doesNotMatch(layout, /\.date-chip/);
  assert.doesNotMatch(research, /\.cp-grid\b|\.cp-card\b/);
  assert.doesNotMatch(layout, /\.model-pop\[hidden\]/);
  assert.doesNotMatch(layout, /#tab-research\s+\.research-mode/);
  assert.match(research, /#tab-research\s+\.research-mode/);
  assert.equal((layout.match(/^\.page-head\s*\{/gm) || []).length, 1, ".page-head 在 layout.css 只应定义一次");
  assert.equal((layout.match(/^\.hold-toolbar\s*\{/gm) || []).length, 1, ".hold-toolbar 在 layout.css 只应定义一次");
  assert.equal((layout.match(/^\.hold-table-scroll\s*\{/gm) || []).length, 1, ".hold-table-scroll 在 layout.css 只应定义一次");
  assert.match(styles, /\.update-mark\s*\{[^}]*color\s*:\s*var\(--on-primary\)/);
  assert.match(styles, /\.update-bar\s*\{[^}]*background\s*:\s*var\(--track-bg\)/);
});

test("Task 8: chartThemeTokens, chartAnimationDuration, and buildLineChartOption produce paper-and-ink ECharts config", async () => {
  const computedProps = {
    "--label": "#211a12",
    "--label-2": "#4e4436",
    "--label-3": "#6b5b47",
    "--label-4": "rgba(29, 25, 19, .24)",
    "--hairline": "rgba(55, 45, 33, .21)",
    "--surface": "#f5ecdb",
    "--surface-2": "#e8dcc6",
    "--bg": "#eee4d0",
    "--blue": "#315d6a",
    "--red": "#9f3021",
    "--green": "#386743",
    "--orange": "#7b4c13",
    "--chart-area": "rgba(49, 93, 106, .14)",
    "--sans": '"Segoe UI Variable Text", sans-serif',
    "--serif": '"Songti SC", serif',
  };
  let reducedMatches = false;
  let lastOption = null;
  const echartsMock = {
    init() {
      return {
        setOption(opt) { lastOption = opt; },
        resize() {},
        dispose() {},
      };
    },
  };
  const { ctx, doc, getEl, getState, flushRaf } = await loadTask6AppHarness({
    echartsMock,
    computedProps,
    matchMedia: (q) => ({
      matches: q.includes("prefers-reduced-motion") ? reducedMatches : false,
      addEventListener() {},
      removeEventListener() {},
    }),
  });

  // 1. chartThemeTokens 实时读取全部 15 个 CSS 变量
  const tokens = ctx.chartThemeTokens();
  assert.equal(tokens.label, "#211a12");
  assert.equal(tokens.label2, "#4e4436");
  assert.equal(tokens.label3, "#6b5b47");
  assert.equal(tokens.label4, "rgba(29, 25, 19, .24)");
  assert.equal(tokens.hairline, "rgba(55, 45, 33, .21)");
  assert.equal(tokens.surface, "#f5ecdb");
  assert.equal(tokens.surface2, "#e8dcc6");
  assert.equal(tokens.bg, "#eee4d0");
  assert.equal(tokens.blue, "#315d6a");
  assert.equal(tokens.red, "#9f3021");
  assert.equal(tokens.green, "#386743");
  assert.equal(tokens.orange, "#7b4c13");
  assert.equal(tokens.chartArea, "rgba(49, 93, 106, .14)");
  assert.equal(tokens.sans, '"Segoe UI Variable Text", sans-serif');
  assert.equal(tokens.serif, '"Songti SC", serif');

  // 2. chartAnimationDuration 遵守 data-motion 与 prefers-reduced-motion
  doc.documentElement.dataset.motion = "full";
  reducedMatches = false;
  assert.equal(ctx.chartAnimationDuration(), 260);
  doc.documentElement.dataset.motion = "reduced";
  assert.equal(ctx.chartAnimationDuration(), 0);
  delete doc.documentElement.dataset.motion;
  reducedMatches = true;
  assert.equal(ctx.chartAnimationDuration(), 0);
  doc.documentElement.dataset.motion = "full";
  assert.equal(ctx.chartAnimationDuration(), 260);

  // 3. buildLineChartOption 宋刻纸面化配置与 NaN 防护
  const opt = ctx.buildLineChartOption({
    dates: ["12-09", "12-10", "12-11"],
    digits: 2,
    series: [
      { name: "沪深300", role: "primary", data: [3900, NaN, 3920] },
      { name: "MA60", role: "ma60", data: ["-", 3880, 3890] },
    ],
  });
  assert.equal(opt.animationDuration, 260);
  assert.equal(opt.legend.right, 0);
  assert.equal(opt.legend.textStyle.color, "#4e4436");
  assert.equal(opt.tooltip.backgroundColor, "#f5ecdb");
  assert.equal(opt.tooltip.borderColor, "rgba(29, 25, 19, .24)");
  assert.equal(opt.tooltip.borderWidth, 1);
  assert.equal(opt.tooltip.borderRadius, 2);
  assert.equal(opt.tooltip.axisPointer.type, "cross");
  assert.equal(opt.tooltip.axisPointer.lineStyle.type, "dashed");
  assert.equal(opt.xAxis.axisLine.show, true);
  assert.equal(opt.xAxis.axisLine.lineStyle.color, "rgba(55, 45, 33, .21)");
  assert.equal(opt.xAxis.axisLabel.color, "#6b5b47");
  assert.equal(opt.yAxis.splitLine.lineStyle.color, "rgba(55, 45, 33, .21)");
  assert.equal(opt.yAxis.splitLine.lineStyle.type, "dashed");
  assert.equal(opt.yAxis.axisLabel.color, "#6b5b47");
  assert.deepEqual(Array.from(opt.series[0].data), [3900, null, 3920]);
  assert.equal(opt.series[0].areaStyle.color.type, "linear");
  assert.equal(opt.series[0].areaStyle.color.colorStops[0].color, "rgba(49, 93, 106, .14)");
  assert.equal(opt.series[0].areaStyle.color.colorStops[1].color, "transparent");

  const tipHtml = opt.tooltip.formatter([
    { axisValue: "12-11<script>", seriesName: "沪深300", value: 3920.5, marker: "<i></i>" },
    { axisValue: "12-11<script>", seriesName: "无效", value: NaN, marker: "<i></i>" },
    { axisValue: "12-11<script>", seriesName: "MA60", value: "-", marker: "<i></i>" },
  ]);
  assert.match(tipHtml, /Songti SC/);
  assert.match(tipHtml, /tabular-nums/);
  assert.match(tipHtml, /3920\.50/);
  assert.ok(!tipHtml.includes("<script>"), "Tooltip 必须转义 XSS");
  assert.ok(!tipHtml.includes("NaN"), "Tooltip 不得泄漏 NaN");

  // 4. reduced-motion 下 renderIndexChart 与 initHoldingChart 动画时长置 0
  doc.documentElement.dataset.motion = "reduced";
  const st = getState();
  st.market = {
    trade_date: "2026-12-11",
    sources: [],
    risks: [],
    idx_points: [
      { date: "2026-12-09", close: 3900 },
      { date: "2026-12-10", close: 3910 },
      { date: "2026-12-11", close: 3920 },
    ],
  };
  st.researchMode = "market";
  st.researchTab = "sentiment";
  await ctx.navigate("research");
  getEl("#idx-chart");
  flushRaf();
  assert.equal(lastOption.animationDuration, 0);
  assert.equal(lastOption.tooltip.borderRadius, 2);

  lastOption = null;
  doc.documentElement.dataset.motion = "full";
  getEl("#overlay").classList.add("open");
  st.sheetKind = "detail";
  st.detailCode = "510300";
  getEl("#holding-chart");
  ctx.initHoldingChart("holding-chart", {
    holding: { code: "510300" },
    dates: ["2026-12-09", "2026-12-10", "2026-12-11"],
    closes: [3.9, NaN, 3.95],
  }, "sheet");
  assert.equal(lastOption.animationDuration, 260);
  assert.equal(lastOption.series.length, 3);
  assert.deepEqual(Array.from(lastOption.series[0].data), [3.9, null, 3.95]);
  assert.equal(lastOption.series[2].lineStyle.type, "dashed");
  assert.equal(lastOption.tooltip.backgroundColor, "#f5ecdb");
});

test("Task 8: 宋刻书卷 × 朱砂账簿 CSS tokens, sharp radii, surface highlights, and first-screen budgets", () => {
  const readCss = (name) => fs.readFileSync(path.join(__dirname, "..", "src", name), "utf8");
  const styles = readCss("styles.css");
  const layout = readCss("layout.css");
  const research = readCss("research.css");
  const quota = readCss("quota.css");

  // 1. 统一 2px/4px 圆角秩序，消除偏离圆角
  const cellRule = styles.match(/\.cell\s*\{[^}]*\}/)?.[0] || "";
  assert.match(cellRule, /border-radius\s*:\s*var\(--radius-control\)/);
  assert.doesNotMatch(cellRule, /border-radius\s*:\s*10px/);

  const miniSegRule = styles.match(/\.mini-seg\s*\{[^}]*\}/)?.[0] || "";
  assert.match(miniSegRule, /border-radius\s*:\s*var\(--radius-control\)/);
  assert.doesNotMatch(miniSegRule, /border-radius\s*:\s*8px/);

  const miniSegBtnRule = styles.match(/\.mini-seg\s+button\s*\{[^}]*\}/)?.[0] || "";
  assert.match(miniSegBtnRule, /border-radius\s*:\s*var\(--radius-control\)/);
  assert.doesNotMatch(miniSegBtnRule, /border-radius\s*:\s*6px/);

  const apcBadgeRule = layout.match(/\.apc-badge\s*\{[^}]*\}/)?.[0] || "";
  assert.match(apcBadgeRule, /border-radius\s*:\s*var\(--radius-pill\)/);
  assert.doesNotMatch(apcBadgeRule, /border-radius\s*:\s*999px/);

  const settingsMetaRule = layout.match(/\.settings-page-meta\s*\{[^}]*\}/)?.[0] || "";
  assert.match(settingsMetaRule, /border-radius\s*:\s*var\(--radius-pill\)/);
  assert.doesNotMatch(settingsMetaRule, /border-radius\s*:\s*999px/);

  const srBarRule = styles.match(/\.sr-bar\s*\{[^}]*\}/)?.[0] || "";
  assert.match(srBarRule, /border-radius\s*:\s*2px/);
  const srBarIRule = styles.match(/\.sr-bar\s+i\s*\{[^}]*\}/)?.[0] || "";
  assert.match(srBarIRule, /border-radius\s*:\s*2px/);

  // 2. 纸墨表面微刻顶部高光 (--card-shadow)
  assert.match(styles, /--card-shadow\s*:\s*inset\s+0\s+1px\s+0\s+color-mix\(in\s+srgb,\s*var\(--label\)\s*4%,\s*transparent\)/);
  const lightThemeBlock = styles.match(/\[data-theme="light"\]\s*\{[^}]*\}/)?.[0] || "";
  assert.match(
    lightThemeBlock,
    /--card-shadow\s*:\s*inset\s+0\s+1px\s+0\s+color-mix\(in\s+srgb,\s*#fff8ee\s+55%,\s*transparent\)/,
    '[data-theme="light"] 必须覆写 --card-shadow 浅色纸面微刻高光',
  );
  for (const [cssText, selRegex, name] of [
    [styles, /\.card\s*\{[^}]*box-shadow\s*:\s*var\(--card-shadow\)/, ".card"],
    [styles, /\.sheet\s*\{[^}]*box-shadow\s*:[^;]*(var\(--card-shadow\)|inset\s+0\s+1px\s+0)/, ".sheet"],
    [layout, /\.ov-card\s*\{[^}]*box-shadow\s*:\s*var\(--card-shadow\)/, ".ov-card"],
    [layout, /\.rs-card\s*\{[^}]*box-shadow\s*:\s*var\(--card-shadow\)/, ".rs-card"],
    [layout, /\.settings-card\s*\{[^}]*box-shadow\s*:\s*var\(--card-shadow\)/, ".settings-card"],
    [layout, /\.report-state-card\s*\{[^}]*box-shadow\s*:\s*var\(--card-shadow\)/, ".report-state-card"],
    [layout, /\.ledger-metrics\s*\{[^}]*box-shadow\s*:\s*var\(--card-shadow\)/, ".ledger-metrics"],
    [quota, /\.quota-card\s*\{[^}]*box-shadow\s*:\s*var\(--card-shadow\)/, ".quota-card"],
    [research, /\.workbench-panel\s*\{[^}]*box-shadow\s*:\s*var\(--card-shadow\)/, ".workbench-panel"],
  ]) {
    assert.match(cssText, selRegex, `${name} 必须应用微刻顶部高光`);
  }

  // 3. 朱砂左标线统一到 inset 3px 0 0 var(--accent-ink)
  assert.match(layout, /\.nav-item\.active\s*\{[^}]*inset\s+3px\s+0\s+0\s+var\(--accent-ink\)/);
  assert.match(layout, /\.ov-focus:hover[^}]*inset\s+3px\s+0\s+0\s+var\(--accent-ink\)/);
  assert.match(layout, /\.hold-table\s+tr\.is-selected\s*>\s*th:first-child\s*\{[^}]*inset\s+3px\s+0\s+0\s+var\(--accent-ink\)/);
  assert.match(layout, /\.ai-provider-card\[aria-current="true"\]\s*\{[^}]*inset\s+3px\s+0\s+0\s+var\(--accent-ink\)/);
  assert.match(layout, /\.ai-preset-card:hover\s*\{[^}]*inset\s+3px\s+0\s+0\s+var\(--accent-ink\)/);
  assert.match(research, /\.cp-row\.selected\s*\{[^}]*inset\s+3px\s+0\s+0\s+var\(--accent-ink\)/);

  // 4. 空态与 <details> 折叠面板样式统一
  assert.match(styles, /\.empty-import\s*\{[^}]*border\s*:/);
  assert.match(layout, /\.ov-empty\s*\{[^}]*border\s*:/);
  assert.match(research, /\.workbench-empty\s*\{[^}]*border\s*:/);
  assert.match(research, /\.rs-empty\s*\{[^}]*border\s*:/);
  assert.match(quota, /\.quota-not-queried\s*\{[^}]*border\s*:/);
  assert.match(layout, /\.overview-sources\s+summary::-webkit-details-marker/);
  assert.match(research, /\.cp-secondary\s*>\s*summary::-webkit-details-marker/);
  assert.match(research, /\.research-summary-details\s+summary::-webkit-details-marker/);
  assert.match(research, /\.workbench-example\s+summary::-webkit-details-marker/);
  assert.match(layout, /\.health-details\s+summary::-webkit-details-marker/);

  // 5. 980x640 / 1280x820 首屏垂直预算不得膨胀
  assert.match(layout, /\.page-head\s*\{[^}]*margin-bottom\s*:\s*10px[^}]*padding-bottom\s*:\s*8px/);
  assert.match(layout, /\.context-bar\s*\{[^}]*min-height\s*:\s*30px[^}]*margin\s*:\s*-2px\s+0\s+12px[^}]*padding-bottom\s*:\s*8px/);
  assert.match(layout, /\.overview-ledger\s+\.ledger-metric\s*\{[^}]*padding\s*:\s*5px\s+15px/);
  assert.match(layout, /\.hold-toolbar\s*\{[^}]*padding\s*:\s*4px\s+10px/);
  assert.match(layout, /\.hold-sort\s*\{[^}]*min-height\s*:\s*34px/);
  assert.match(research, /#tab-research\s+\.research-mode\s*\{[^}]*margin-bottom\s*:\s*8px/);
  assert.match(research, /#tab-research\s+\.research-summary\s*\{[^}]*padding\s*:\s*8px\s+14px/);
  assert.match(research, /\.cp-row\s*\{[^}]*padding\s*:\s*9px\s+8px/);
});

/* T3/CONTRACT-03：陈旧或不被接受的信号请求不得触发当前页只读刷新。 */
test("T3: stale computeSignals result neither overwrites newer signals nor triggers read-only refresh", async () => {
  const { ctx, getState, setInvoke } = await loadTask6AppHarness();
  const st = getState();
  st.holdingsLoadState = "ready";
  st.holdingsLoaded = true;
  st.rows = [{ code: "510300", name: "沪深300ETF", cost: 3.5, shares: 100 }];
  st.holdingsRev = 1;
  st.signals = [];
  st.signalsRev = 0;
  const resolvers = [];
  setInvoke((cmd) => {
    if (cmd === "get_quote_snapshot") return Promise.resolve({ quotes: [] });
    if (cmd === "compute_signals") return new Promise((resolve, reject) => resolvers.push({ resolve, reject }));
    return null;
  });
  let refreshes = 0;
  ctx.refreshSignalReadOnlyViews = () => { refreshes += 1; };

  const first = ctx.computeSignals(); // seq 1
  for (let i = 0; i < 12 && resolvers.length < 1; i++) await Promise.resolve();
  assert.equal(resolvers.length, 1, "第一请求在最新代次时进入 compute_signals");
  const second = ctx.computeSignals(); // seq 2（最新；共享已完成报价快照）
  for (let i = 0; i < 12 && resolvers.length < 2; i++) await Promise.resolve();
  assert.equal(resolvers.length, 2, "第二请求到达 compute_signals");
  const newerSignals = [{ holding: { code: "510500" }, tech: null }];
  resolvers[1].resolve(newerSignals);
  await second;
  assert.equal(st.signals, newerSignals, "最新请求成功应写入信号");
  assert.equal(refreshes, 1, "最新被接受的请求触发一次只读刷新");
  assert.equal(st.signalsLoading, false);

  resolvers[0].resolve([{ holding: { code: "510300" }, tech: null }]);
  await first;
  assert.equal(st.signals, newerSignals, "旧请求晚到不得覆盖新信号");
  assert.equal(refreshes, 1, "旧请求被拒绝时不得触发任何当前页重绘");
});

/* T3：AI 设置表单的只读刷新不覆盖草稿/编辑容器；显式放弃后被拒绝的草稿回滚到已保存值。 */
test("T3: AI settings readonly refresh preserves dirty editor and confirmed discard rolls back", async () => {
  const { ctx, getEl, getState, setConfirm } = await loadTask6AppHarness();
  const st = getState();
  const view = { active_id: "p1", providers: [{ id: "p1", name: "OpenAI", base_url: "https://api.openai.com/v1", model: "gpt-4o", has_key: true }] };
  st.aiProviders = view;
  st.aiProvidersError = "";
  st.aiSelectedId = "p1";
  st.aiDraft = AP.normalizeDraft({ id: "p1", name: "草稿名", base_url: "https://draft.example/v1", model: "draft-model", api_key: "sk-draft", isNew: false });
  st.aiDirty = true;
  vm.runInContext('currentPage = "settings"; state.settingsSection = "ai";', ctx);
  const editor = getEl("#ai-provider-editor");
  const draftHtml = `<input id="ai-name" value="草稿名"><textarea id="ai-key">sk-draft</textarea>`;
  editor.innerHTML = draftHtml;
  const list = getEl("#ai-provider-list");

  ctx.applyAiProvidersState();
  assert.equal(editor.innerHTML, draftHtml, "脏表单时只读状态同步不得覆盖编辑容器");
  assert.equal(st.aiDraft.name, "草稿名", "未确认前草稿保留");
  assert.equal(st.aiDirty, true);
  ctx.refreshAiSettingsReadOnly();
  assert.equal(editor.innerHTML, draftHtml, "后台只读刷新不得触碰编辑容器");

  setConfirm(async () => false);
  assert.equal(await ctx.confirmLeaveAiDirty(), false, "取消放弃必须留在表单");
  assert.equal(st.aiDirty, true);
  assert.equal(st.aiDraft.name, "草稿名");
  assert.equal(editor.innerHTML, draftHtml, "取消放弃不得重建或清空草稿 DOM");

  setConfirm(async () => true);
  assert.equal(await ctx.confirmLeaveAiDirty(), true, "确认放弃才离开");
  assert.equal(st.aiDirty, false);
  assert.equal(st.aiDraft.name, "OpenAI", "放弃后草稿回到磁盘已保存值");
  assert.match(editor.innerHTML, /value="OpenAI"/, "确认放弃后编辑区必须真正回显已保存值");
  assert.ok(!editor.innerHTML.includes("草稿名"), "旧草稿名称不得残留");
});

/* T3：持仓后台只读刷新保留搜索框表单；纪律只读刷新不触碰表单 body；研报工作台直接跳过。 */
test("T3: holdings/research readonly refresh keeps form containers intact", async () => {
  const { ctx, getEl, getState } = await loadTask6AppHarness();
  const st = getState();
  st.holdingsLoadState = "ready";
  st.holdingsLoaded = true;
  st.holdingsError = null;
  st.rows = [{ code: "510300", name: "沪深300ETF", cost: 3.5, shares: 100 }];
  st.holdingsRev = 1;
  st.signals = [{ holding: { code: "510300", name: "沪深300ETF" }, quote: { price: 4.0 }, tech: null }];
  st.signalsRev = 1;
  st.market = { trade_date: "2026-12-11", sources: [], risks: [], idx_points: [], data_mode: "live" };
  vm.runInContext('currentPage = "holdings";', ctx);
  const search = getEl("#holdings-search");
  search.innerHTML = "search-form-sentinel";
  const summary = getEl("#holdings-summary-slot");
  summary.innerHTML = "old-summary";
  assert.equal(ctx.refreshHoldingsReadOnly(), true);
  assert.equal(search.innerHTML, "search-form-sentinel", "只读刷新不得重建搜索表单");
  assert.notEqual(summary.innerHTML, "old-summary", "只读摘要槽位应更新");

  st.researchMode = "market";
  st.researchTab = "checklist";
  vm.runInContext('currentPage = "research";', ctx);
  const discBody = getEl("#discipline-body");
  discBody.innerHTML = "discipline-form-sentinel";
  const evidence = getEl("#discipline-evidence");
  evidence.innerHTML = "old-evidence";
  const rsummary = getEl("#research-summary-slot");
  rsummary.innerHTML = "old-research-summary";
  assert.equal(ctx.refreshResearchReadOnly(), true);
  assert.equal(discBody.innerHTML, "discipline-form-sentinel", "只读刷新不得覆盖纪律确认表单");
  assert.notEqual(evidence.innerHTML, "old-evidence", "观察清单只读证据应刷新");
  assert.notEqual(rsummary.innerHTML, "old-research-summary", "研判摘要只读槽位应刷新");

  st.researchMode = "reports";
  const draft = getEl("#rw-fin-text");
  draft.value = "draft-financial-text";
  const orig = ctx.renderResearch;
  let renders = 0;
  ctx.renderResearch = () => { renders += 1; };
  assert.equal(ctx.refreshResearchReadOnly(), false);
  assert.equal(renders, 0, "研报工作台在后台刷新时必须完全跳过");
  assert.equal(draft.value, "draft-financial-text");
  ctx.renderResearch = orig;
});

/* ---------- Batch 1 TDD Regression Tests (P0-01, P1-06, P1-07, P1-08) ---------- */

test("P0-01: bindAiEditor handles save, set-active, delete, and fetch-models without ReferenceError", async () => {
  const { ctx, getEl, getState, setInvoke, setConfirm } = await loadTask6AppHarness();
  const st = getState();
  const p1 = { id: "p1", name: "OpenAI", base_url: "https://api.openai.com/v1", model: "gpt-4o", has_key: true };
  const p2 = { id: "p2", name: "DeepSeek", base_url: "https://api.deepseek.com/v1", model: "deepseek-chat", has_key: true };
  let providers = [p1, p2];
  let activeId = "p1";
  const view = () => ({ active_id: activeId, providers: providers.map((x) => ({ ...x })) });
  st.aiProviders = view();
  st.aiProvidersError = "";
  st.aiSelectedId = "p2";
  st.aiDraft = AP.normalizeDraft({ ...p2, api_key: "", isNew: false });
  st.aiDirty = true;
  setConfirm(async () => true);
  setInvoke(async (cmd, args) => {
    if (cmd === "save_ai_provider") {
      providers = providers.map((x) => x.id === args.provider.id ? { ...x, name: args.provider.name, base_url: args.provider.base_url, model: args.provider.model } : x);
      return view();
    }
    if (cmd === "set_active_ai_provider") {
      activeId = args.id;
      return view();
    }
    if (cmd === "delete_ai_provider") {
      providers = providers.filter((x) => x.id !== args.id);
      if (activeId === args.id) activeId = providers[0]?.id || "";
      return view();
    }
    if (cmd === "fetch_ai_models") return ["deepseek-chat", "deepseek-reasoner"];
    return null;
  });

  vm.runInContext('currentPage = "settings"; state.settingsSection = "ai";', ctx);
  const editor = getEl("#ai-provider-editor");
  const nameInput = getEl("#ai-name");
  const urlInput = getEl("#ai-url");
  const keyInput = getEl("#ai-key");
  const modelInput = getEl("#ai-model");
  const saveBtn = getEl("#ai-save");
  const activeBtn = getEl("#ai-set-active");
  const delBtn = getEl("#ai-delete");
  const fetchBtn = getEl("#ai-fetch-models");
  const statusEl = getEl("#ai-editor-status");
  const noteEl = getEl("#ai-model-list-note");
  editor.isConnected = true;
  statusEl.isConnected = true;
  noteEl.isConnected = true;
  urlInput.isConnected = true;
  nameInput.value = "DeepSeek-Updated";
  urlInput.value = p2.base_url;
  modelInput.value = p2.model;
  keyInput.value = "";
  const doc = vm.runInContext("document", ctx);
  doc.activeElement = fetchBtn;
  editor.contains = (el) => el === fetchBtn;

  ctx.bindAiEditor(editor);

  await fetchBtn.dispatch("click");
  for (let i = 0; i < 6; i++) await Promise.resolve();
  assert.doesNotMatch(noteEl.textContent || "", /ReferenceError/, "fetch models 不得抛 ReferenceError");

  await saveBtn.dispatch("click");
  for (let i = 0; i < 6; i++) await Promise.resolve();
  assert.doesNotMatch(statusEl.textContent || "", /ReferenceError/, "save 不得抛 ReferenceError");
  assert.equal(st.aiDirty, false, "保存成功后 aiDirty 应复位为 false");
  assert.equal(st.aiDraft.name, "DeepSeek-Updated");

  ctx.bindAiEditor(editor);
  await activeBtn.dispatch("click");
  for (let i = 0; i < 6; i++) await Promise.resolve();
  assert.doesNotMatch(statusEl.textContent || "", /ReferenceError/, "set-active 不得抛 ReferenceError");
  assert.equal(st.aiProviders.active_id, "p2");

  ctx.bindAiEditor(editor);
  await delBtn.dispatch("click");
  for (let i = 0; i < 6; i++) await Promise.resolve();
  assert.doesNotMatch(statusEl.textContent || "", /ReferenceError/, "delete 不得抛 ReferenceError");
  assert.equal(st.aiProviders.providers.length, 1);
});

test("P1-06: explicit user actions inside readonly containers are not blocked by activeInside", async () => {
  const { ctx, getEl, getState, setInvoke } = await loadTask6AppHarness();
  const st = getState();
  const doc = vm.runInContext("document", ctx);

  // (a) SSE50 stock switch while focus is on a stock button
  st.researchMode = "sse50";
  vm.runInContext('currentPage = "research";', ctx);
  const sseRo = getEl("#sse50-research-readonly");
  const ssePicker = getEl("#sse50-picker-slot");
  const sseBtn = { dataset: { sse50Code: "600036" }, closest: (s) => (s === "[data-sse50-code]" ? sseBtn : null) };
  const origWriteReadOnly = sseRo;
  void origWriteReadOnly;
  sseRo.contains = (el) => el === sseBtn;
  ssePicker.contains = (el) => el === sseBtn;
  // Note: makeEl in loadTask6AppHarness returns a stub whose activeElement is checked via writeReadOnlyHtml
  sseRo.contains = function (el) { return el === sseBtn; };
  sseRo.querySelector = () => null;
  doc.activeElement = sseBtn;
  sseRo.innerHTML = "OLD_SSE50_CARDS";
  // Ensure VG.canRedrawReadOnly sees activeInside=true when btn lives inside sseRo
  assert.equal(VG.canRedrawReadOnly({ activeInside: sseRo.contains(doc.activeElement) }), false);
  setInvoke(async (cmd, args) => {
    if (cmd === "get_sse50_research") {
      const code = args.code || "600519";
      return {
        as_of: "2026-12-16",
        knowledge_cutoff: "2026-12-16",
        rule_version: "sse50-card/v1",
        selected_code: code,
        constituents: [
          { code: "600519", name: "贵州茅台", industry_template: "消费" },
          { code: "600036", name: "招商银行", industry_template: "银行" },
        ],
        templates: [{ label: "银行" }, { label: "消费" }],
        stock: {
          code,
          name: code === "600036" ? "招商银行" : "贵州茅台",
          industry_template: code === "600036" ? "银行" : "消费",
          template_known: true,
          financials: { status: "missing", reports_count: 0 },
          cards: {
            quality: { kind: "quality", title: "质量卡", conclusion: "需要更多证据", facts: [{ key: "roe", label: "ROE", value: "暂无", status: "missing" }] },
            valuation: { kind: "valuation", title: "估值卡", conclusion: "需要更多证据", facts: [] },
            risk: { kind: "risk", title: "风险卡", conclusion: "需要更多证据", facts: [] },
            gap: { kind: "gap", title: "缺口卡", conclusion: "需要更多证据", facts: [] },
          },
        },
      };
    }
    return null;
  });
  await ctx.loadSse50Research("600036");
  // After fix, picker is in #sse50-picker-slot (outside #sse50-research-readonly), so test also asserts sseRo does NOT contain data-sse50-code!
  assert.doesNotMatch(sseRo.innerHTML, /data-sse50-code=/, "SSE50 成分选择器按钮应移出 #sse50-research-readonly 避免焦点自锁");
  assert.match(sseRo.innerHTML, /招商银行/, "焦点在成分股按钮上点击换股时，只读证据卡必须更新");

  // (b) Holdings empty-search clear button inside #hold-rows
  st.holdingsLoadState = "ready";
  st.holdingsLoaded = true;
  st.rows = [{ code: "510300", name: "沪深300ETF", cost: 3.5, shares: 100 }];
  st.holdingsSearch = "zzzzzz";
  vm.runInContext('currentPage = "holdings";', ctx);
  const holdRows = getEl("#hold-rows");
  const holdSearch = getEl("#holdings-search");
  const clearBtn = getEl("#hold-empty-clear");
  holdRows.contains = (el) => el === clearBtn;
  holdSearch.focus = () => { doc.activeElement = holdSearch; };
  doc.activeElement = clearBtn;
  holdRows.innerHTML = "NO_MATCH";
  ctx.holdingsClearSearch();
  assert.match(holdRows.innerHTML, /510300/, "点击空搜索区「清除搜索」后应立即恢复全部持仓行");

  // (c) AI provider explicit selection updates .selected highlight even with focus inside list
  st.aiProviders = {
    active_id: "p1",
    providers: [
      { id: "p1", name: "OpenAI", base_url: "https://api.openai.com/v1", model: "gpt-4o", has_key: true },
      { id: "p2", name: "DeepSeek", base_url: "https://api.deepseek.com/v1", model: "deepseek-chat", has_key: true },
    ],
  };
  st.aiSelectedId = "p1";
  st.aiDirty = false;
  vm.runInContext('currentPage = "settings"; state.settingsSection = "ai";', ctx);
  const listEl = getEl("#ai-provider-list");
  const cardBtn = { dataset: { providerId: "p2" }, closest: (s) => (s === "[data-provider-id]" ? cardBtn : null) };
  listEl.contains = (el) => el === cardBtn;
  doc.activeElement = cardBtn;
  listEl.innerHTML = "OLD_LIST";
  await ctx.selectAiProvider("p2");
  assert.match(listEl.innerHTML, /data-provider-id="p2"[^>]*selected|selected[^>]*data-provider-id="p2"/, "显式切换 AI 档案后左侧列表 .selected 必须更新");

  // (d) Holdings status retry button inside #holdings-status-slot clears error banner after recovery
  st.marketError = "网络超时";
  st.market = null;
  vm.runInContext('currentPage = "holdings";', ctx);
  const statusSlot = getEl("#holdings-status-slot");
  const retryInBanner = getEl("#hold-retry-in-banner");
  const ctxRetry = getEl("#tab-holdings .context-bar [data-retry-market]");
  statusSlot.contains = (el) => el === retryInBanner;
  statusSlot.innerHTML = '<div class="page-status">FAILED</div>';
  doc.activeElement = retryInBanner;
  ctxRetry.focus = () => { doc.activeElement = ctxRetry; };
  st.marketError = null;
  st.market = { trade_date: "2026-12-16", sources: [], risks: [], idx_points: [], data_mode: "live" };
  ctx.refreshHoldingsReadOnly();
  assert.equal(statusSlot.innerHTML, "", "行情恢复后，焦点在状态横幅重试按钮上也必须清除失败横幅");
});

test("P1-07: opening holding detail modal from overview scopes #etf-verify to #sheet and clears #detail-panel on navigate", async () => {
  const { ctx, getEl, getState, setInvoke } = await loadTask6AppHarness();
  const st = getState();
  st.rows = [{ code: "510300", name: "沪深300ETF", cost: 3.5, shares: 100 }];
  st.holdingsLoadState = "ready";
  st.holdingsLoaded = true;
  st.signalsRev = st.holdingsRev;
  st.signals = [];
  const stalePanelVerify = { id: "etf-verify", innerHTML: "STALE_PANEL", isConnected: true, querySelector: () => null };
  const sheetVerifyBody = { innerHTML: "LOADING_BODY", isConnected: true };
  const sheetVerifySub = { textContent: "读取中…", isConnected: true };
  const sheetVerify = {
    id: "etf-verify",
    innerHTML: "LOADING_SHEET",
    isConnected: true,
    querySelector: (sel) => (sel === "#etf-verify-body" ? sheetVerifyBody : sel === "#etf-verify-sub" ? sheetVerifySub : null),
  };
  const dp = getEl("#detail-panel");
  const sheet = getEl("#sheet");
  const doc = vm.runInContext("document", ctx);
  const origGetById = doc.getElementById;
  doc.getElementById = (id) => (id === "etf-verify" ? stalePanelVerify : origGetById(id));
  sheet.querySelector = (sel) => (sel === "#etf-verify" ? sheetVerify : getEl(sel));
  dp.innerHTML = '<section id="etf-verify">STALE_PANEL</section>';
  dp.hidden = false;
  setInvoke(async (cmd) => {
    if (cmd === "get_etf_metrics") {
      return {
        binding: { status: "verified", index_name: "沪深300", fund_name: "华泰柏瑞沪深300ETF" },
        metrics: {
          rule_version: "v1",
          premium: { status: "missing", reason: "MISSING", detail: "" },
          tracking: { status: "missing", reason: "MISSING", detail: "" },
        },
      };
    }
    return null;
  });

  vm.runInContext('currentPage = "holdings";', ctx);
  await ctx.navigate("overview");
  assert.equal(dp.innerHTML, "", "离开持仓页时必须清空 #detail-panel");
  assert.equal(dp.hidden, true, "离开持仓页时必须隐藏 #detail-panel");

  ctx.openHoldingDetailSheet(0);
  for (let i = 0; i < 8; i++) await Promise.resolve();
  assert.notEqual(sheetVerifyBody.innerHTML, "LOADING_BODY", "弹层内的 #etf-verify .etf-verify-body 必须收到核验结果");
  assert.equal(stalePanelVerify.innerHTML, "STALE_PANEL", "不得把结果误写入隐藏的 #detail-panel");
  doc.getElementById = origGetById;
});

test("P1-08: SSE50 facts, HS300 summary metrics, and discipline rows avoid broken .check-item/.ck-d reuse", async () => {
  const { ctx } = await loadTask6AppHarness();
  const factHtml = ctx.sse50FactHtml({
    key: "roe",
    label: "ROE 中位数",
    value: "18.5%",
    status: "available",
    message: "近5年年报",
  });
  assert.doesNotMatch(factHtml, /class="check-item/, "SSE50 事实项不得复用 22px 三列 .check-item");
  assert.doesNotMatch(factHtml, /class="ck-d"/, "SSE50 说明不得复用 ≤680px 隐藏的 .ck-d");
  assert.match(factHtml, /class="sse50-fact\b/);

  const hsHtml = ctx.hs300EvidenceHtml();
  assert.doesNotMatch(hsHtml, /class="ck-d"/, "HS300 摘要统计不得复用 nowrap/隐藏的 .ck-d");

  const appSource = fs.readFileSync(path.join(__dirname, "../src/app.js"), "utf8");
  assert.match(appSource, /class="check-item with-action \$\{cls\}"/, "资金纪律行应使用 .check-item.with-action 四列布局");
});

test("P2-16: refreshResearchReadOnly updates #research-status-slot and preserves idxChart when focus is inside", async () => {
  const { ctx, doc, getEl, getState } = await loadTask6AppHarness();
  const st = getState();
  st.market = {
    trade_date: "2026-12-20",
    data_mode: "live",
    sources: [],
    risks: [],
    idx_points: [{ date: "2026-12-20", close: 3900 }],
  };
  st.marketError = "网络异常";
  st.researchMode = "market";
  st.researchTab = "sentiment";
  vm.runInContext('currentPage = "research";', ctx);

  const statusSlot = getEl("#research-status-slot");
  statusSlot.hasAttribute = (attr) => attr === "data-render-readonly";
  statusSlot.querySelector = () => null;
  statusSlot.contains = () => false;
  const summarySlot = getEl("#research-summary-slot");
  summarySlot.hasAttribute = (attr) => attr === "data-render-readonly";
  summarySlot.querySelector = () => null;
  summarySlot.contains = () => false;
  const sectionEl = getEl("#research-section-readonly");
  sectionEl.hasAttribute = (attr) => attr === "data-render-readonly";
  sectionEl.querySelector = () => null;
  const focusedChild = { id: "range-btn" };
  sectionEl.contains = (el) => el === focusedChild;

  let disposed = 0;
  st.idxChart = { dispose() { disposed += 1; } };
  doc.activeElement = focusedChild;

  ctx.refreshResearchReadOnly();
  assert.equal(disposed, 0, "焦点在只读区导致跳过重绘时不得提前销毁 idxChart");
  assert.ok(st.idxChart, "skipped write must preserve idxChart reference");
  assert.match(statusSlot.innerHTML, /网络异常|失败|刷新/, "#research-status-slot 必须刷新最新行情状态");

  doc.activeElement = doc.body;
  ctx.refreshResearchReadOnly();
  assert.equal(disposed, 1, "实际重绘 sentiment 槽位前应正常销毁旧 idxChart");
  assert.equal(st.idxChart, null);
});

test("P2-16: setImportControlsDisabled keeps desktop-only #btn-pick disabled in non-Tauri runtime", async () => {
  const { ctx, getEl } = await loadTask6AppHarness();
  const pick = getEl("#btn-pick");
  const pickFile = getEl("#btn-pick-file");
  const clearBtn = getEl("#btn-clear-ocr");
  pick.disabled = true;
  ctx.setImportControlsDisabled(true);
  assert.equal(pick.disabled, true);
  assert.equal(pickFile.disabled, true);
  assert.equal(clearBtn.disabled, true);
  ctx.setImportControlsDisabled(false);
  assert.equal(pick.disabled, true, "非桌面端（!IS_TAURI）解除禁用后 #btn-pick 仍须保持禁用");
  assert.equal(pickFile.disabled, false);
  assert.equal(clearBtn.disabled, false);
});

test("P2-16 & P2-17: HS300/SSE50 VM runtime resets loading on tab switch, persists syncMsg, and renders SSE50 cards", async () => {
  const { ctx, getEl, getState, setInvoke } = await loadTask6AppHarness();
  const st = getState();

  assert.equal(ctx.sse50ConclusionClass("值得研究"), "ok");
  assert.equal(ctx.sse50ConclusionClass("不在能力圈"), "na");
  assert.equal(ctx.sse50ConclusionClass("资料不足"), "no");
  const gapsHtml = ctx.sse50GapsHtml([{ field: "fcf", reason: "MISSING_OCF", message: "缺经营现金流" }]);
  assert.match(gapsHtml, /MISSING_OCF/);
  assert.match(gapsHtml, /缺经营现金流/);

  let resolveHs;
  let resolveSse;
  let resolveSync;
  let hsCalls = 0;
  setInvoke((cmd) => {
    if (cmd === "get_hs300_research") {
      hsCalls += 1;
      if (hsCalls === 1) return new Promise((r) => { resolveHs = r; });
      return Promise.resolve({ status: "missing" });
    }
    if (cmd === "get_sse50_research") return new Promise((r) => { resolveSse = r; });
    if (cmd === "sync_research_data") return new Promise((r) => { resolveSync = r; });
    return Promise.resolve(null);
  });

  vm.runInContext('currentPage = "research";', ctx);
  st.researchMode = "hs300";
  const hsPromise = ctx.loadHs300Research();
  assert.equal(st.hs300.loading, true);
  st.researchMode = "market";
  resolveHs({ status: "missing" });
  await hsPromise;
  assert.equal(st.hs300.loading, false, "切离 HS300 页签后 loading 必须复位");

  st.researchMode = "sse50";
  const ssePromise = ctx.loadSse50Research("600519");
  assert.equal(st.sse50.loading, true);
  st.researchMode = "market";
  resolveSse({ cards: [] });
  await ssePromise;
  assert.equal(st.sse50.loading, false, "切离 SSE50 页签后 loading 必须复位");

  st.researchMode = "hs300";
  const syncPromise = ctx.syncHs300Research();
  assert.equal(st.hs300.syncing, true);
  assert.match(st.hs300.syncMsg, /正在手动同步/);
  ctx.renderResearch();
  assert.match(getEl("#tab-research").innerHTML, /id="hs300-sync"[^>]*aria-busy="true"/, "重渲染期间必须保留同步忙态");
  resolveSync({ ok: true, as_of: "2026-12-20", results: [] });
  await syncPromise;
  assert.equal(st.hs300.syncing, false);
  assert.match(st.hs300.syncMsg, /2026-12-20/);
});

test("P3-06 closeSheet resets closeChoiceOpen and holdings error disposes panelChart", () => {
  const { ctx, getState, getEl } = loadAppHarness();
  const st = getState();
  let disposed = 0;
  st.panelChart = { dispose() { disposed += 1; } };
  st.holdingsError = "损坏文件";
  ctx.renderHoldings();
  assert.equal(disposed, 1, "持仓错态必须先销毁已有 panelChart");
  assert.equal(st.panelChart, null);

  st.closeChoiceOpen = true;
  ctx.openSheet('<div class="sheet-title">测试</div>', { kind: "generic" });
  ctx.closeSheet();
  assert.equal(st.closeChoiceOpen, false, "closeSheet 必须复位 closeChoiceOpen");

  const researchPane = getEl("#tab-research");
  assert.ok(researchPane);
  const redacted = ctx.redactDiagnosticText("Error at file:///C:/Users/alice/app.js:12 sk-1234567890abcdef");
  assert.doesNotMatch(redacted, /alice|sk-1234567890abcdef/);
});

test("B-17 import preview highlights duplicate codes and mergePreview blocks commit", async () => {
  const { ctx, getState, getEl, setInvoke } = loadAppHarness();
  const st = getState();
  let saveCalls = 0;
  setInvoke((cmd) => {
    if (cmd === "save_holdings" || cmd === "save_holdings_checked") {
      saveCalls += 1;
      return Promise.resolve({ revision: "rev-2" });
    }
    return Promise.resolve(null);
  });

  st.ocr = {
    kind: "file",
    batchId: 1,
    path: "dup.csv",
    preview: [
      { code: "510300", name: "第一笔", cost: 3.8, shares: 100 },
      { code: "510300", name: "第二笔", cost: 4.1, shares: 200 },
    ],
    lines: [],
    source: "dup.csv",
    as_of: "2026-12-21",
    as_of_known: true,
    file_modified: null,
    busy: false,
    pendingKind: null,
    runId: 0,
    error: "",
  };
  ctx.renderImportResult();
  const previewHtml = getEl("#import-preview").innerHTML;
  assert.match(previewHtml, /row-duplicate/);
  assert.match(previewHtml, /id="import-dup-hint"[^>]*>本批次存在重复证券代码（510300）/);
  assert.match(getEl("#import-confirm").innerHTML, /重复代码 1 项（510300）/);

  await ctx.mergePreview();
  assert.equal(saveCalls, 0, "重复代码批次必须阻断落盘");
  assert.match(getEl("#import-notice").innerHTML, /重复证券代码（510300）/);
});

test("Glossary panel renders all six terms inside settings keys section", () => {
  const { ctx, getEl } = loadAppHarness();
  const panel = getEl("#settings-panel");
  ctx.renderKeysPanel(panel);
  assert.match(panel.innerHTML, /id="settings-glossary-card"/);
  for (const term of ["PE 分位", "ERP", "MA200", "折溢价", "跟踪误差", "风险预算"]) {
    assert.ok(panel.innerHTML.includes(term), `术语表缺少 ${term}`);
  }
});

test("A-06 compassLogHtml displays local overdue review reminder without trading advice", () => {
  const { ctx, getState } = loadAppHarness();
  const st = getState();
  st.compass.log = RM.compassDecisionLogView({
    horizon: "3 年",
    riskBudget: "单指数不超 10%",
    reviewDate: "2020-01-01",
    savedAt: "2026-12-21",
  });
  const html = ctx.compassLogHtml();
  assert.match(html, /id="cp-log-reminder"[^>]*data-kind="overdue"/);
  assert.match(html, /不构成交易建议/);
  assert.match(ctx.compassLogStatusText(), /复盘已到期/);
});
