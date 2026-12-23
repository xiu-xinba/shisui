"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const RM = require("../src/research-model.js");
const { makeDemoAdapter } = require("./web-adapter-sandbox.js");

/** 合成 review（与 Rust valuation::build_review 输出同形）。 */
function reviewFixture(overrides = {}) {
  return {
    rule_version: "shisui-market-review/1",
    eval_date: "2026-11-18",
    pe: [
      {
        index_code: "000300",
        name: "沪深300",
        status: "available",
        pe: 12.5,
        pct: 0.47,
        band: "历史中段",
        sample: 1180,
        window_start: "2021-11-18",
        window_end: "2026-11-18",
        as_of: "2026-11-17",
        reason: "OK",
        detail: "窗口 2021-11-18…2026-11-18，有效样本 1180。",
      },
    ],
    dividend_spread: {
      status: "available",
      value: 0.5,
      as_of: "2026-11-17",
      history_len: 20,
      pct: null,
      reason: "OK",
      detail: "取最近共同日期 2026-11-17 的股息率 − 国债；历史不足，只给数值。",
    },
    earnings_spread: {
      status: "available",
      value: 7.5,
      as_of: "2026-11-17",
      history_len: 600,
      pct: 0.42,
      reason: "OK",
      detail: "取最近共同日期 2026-11-17 的盈利收益率 − 国债。",
    },
    market: [
      {
        key: "sentiment:temperature",
        label: "市场温度 50.0：情绪与量能常态",
        status: "available",
        value: "50.0",
        as_of: null,
        band: null,
        detail: "温度公式（实验参数）。",
        source: "exp:shisui",
        reason: "OK",
      },
      {
        key: "structure:spread20",
        label: "结构分化：数据不可用",
        status: "missing",
        value: null,
        as_of: null,
        band: null,
        detail: "序列不足。",
        source: "exp:shisui",
        reason: "SPREAD20_UNAVAILABLE",
      },
    ],
    conflicts: [],
    badge: "情绪与量能常态",
    summary: "市场观察：沪深300 PE 分位 47%（历史中段，样本 1180）；……本工具只陈述证据与缺口，不提供任何交易建议。",
    ...overrides,
  };
}

function marketFixture(overrides = {}) {
  return {
    trade_date: "2026-11-18",
    temperature: 50,
    vol_pct: 0.5,
    last_pct: 0.01,
    spread20: 0.01,
    adv: 1500,
    dec: 1500,
    amount_yi: 8000,
    idx_points: Array.from({ length: 80 }, (_, i) => ({
      date: `2026-01-${String(i + 1).padStart(2, "0")}`,
      close: 3000 + i,
    })),
    review: reviewFixture(),
    ...overrides,
  };
}

test("fmtPct keeps the signed percentage display used across pages", () => {
  assert.equal(RM.fmtPct(0.1234), "+12.34%");
  assert.equal(RM.fmtPct(-0.05), "-5.00%");
  assert.equal(RM.fmtPct(0), "+0.00%");
});

test("statusLabel/toneLabel/toneClass map backend enums to display text", () => {
  assert.equal(RM.statusLabel("available"), "可用");
  assert.equal(RM.statusLabel("stale"), "过期");
  assert.equal(RM.statusLabel("insufficient_sample"), "样本不足");
  assert.equal(RM.toneLabel("strong"), "偏强");
  assert.equal(RM.toneLabel("weak"), "偏弱");
  assert.equal(RM.toneLabel("neutral"), "中性");
  assert.equal(RM.toneClass("strong"), "up"); // A股语义：偏强=红
  assert.equal(RM.toneClass("weak"), "down");
  assert.equal(RM.toneClass("neutral"), "hold");
});

/** JS 只展示不复算：researchModel 的徽标/摘要/观察必须原样来自 review。 */
test("researchModel passes review through unchanged and marks missing module", () => {
  const m = marketFixture();
  const model = RM.researchModel(m);
  assert.equal(model.badge, m.review.badge, "徽标必须来自后端");
  assert.equal(model.summary, m.review.summary, "摘要必须来自后端");
  assert.equal(model.peRows, m.review.pe, "PE 行必须来自后端");
  assert.equal(model.ruleVersion, m.review.rule_version);
  assert.deepEqual(model.conflicts, m.review.conflicts);

  // review 缺失 → 明确「模块未运行」，不得自造结论
  const m2 = marketFixture();
  delete m2.review;
  const model2 = RM.researchModel(m2);
  assert.equal(model2.review, null);
  assert.equal(model2.badge, "证据模块未运行");
  assert.ok(model2.summary.includes("价值研判模块未运行"));
  assert.deepEqual(model2.peRows, []);
});

test("peSentence shows band with sample for available and unknown for others", () => {
  const p = reviewFixture().pe[0];
  const s = RM.peSentence(p);
  assert.ok(s.includes("47%"), s);
  assert.ok(s.includes("历史中段"), s);
  assert.ok(s.includes("样本 1180"), s);

  const stale = { ...p, status: "stale", pct: 0.47, band: null, as_of: "2026-11-01" };
  assert.ok(RM.peSentence(stale).includes("不出分档"));
  const insuf = { ...p, status: "insufficient_sample", pct: null, sample: 320 };
  assert.ok(RM.peSentence(insuf).includes("未知"));
});

test("spreadSentence labels common date and no-percentile when history short", () => {
  const ds = reviewFixture().dividend_spread;
  const s = RM.spreadSentence("dividend", ds);
  assert.ok(s.includes("+0.50"), s);
  assert.ok(s.includes("2026-11-17"), "必须标注共同日期");
  assert.ok(s.includes("只给数值不给分位"), "历史不足必须如实说明");

  const missing = { status: "missing", value: null, as_of: null, history_len: 0, pct: null, reason: "NO_COMMON_DATE" };
  assert.ok(RM.spreadSentence("earnings", missing).includes("NO_COMMON_DATE"));
});

test("portfolioStats counts arithmetic and tech coverage without scores", () => {
  const rows = [
    { code: "510300", shares: 100, cost: 3 },
    { code: "510500", shares: 10, cost: 0 },
    { code: "510800", shares: 10, cost: 2 },
  ];
  const signals = [
    { holding: { code: "510300" }, quote: { price: 4 }, tech: { tone: "strong", metrics: { last_close: 99 } } },
    { holding: { code: "510500" }, quote: { price: 2 }, tech: { tone: "weak", metrics: { last_close: 99 } } },
    { holding: { code: "510900" }, quote: { price: null, error: "无报价" }, tech: null, error: "行情失败" },
  ];
  const stats = RM.portfolioStats(rows, signals);
  assert.equal(stats.mv, 420);
  assert.equal(stats.cost, 320);
  assert.equal(stats.pnl, 100);
  assert.equal(stats.pnlCount, 1);
  assert.equal(stats.missingCost, 0, "成本 0 是已知但不可用于收益率，不是缺成本");
  assert.equal(stats.costNotUsable, 1);
  assert.equal(stats.missingPrice, 1);
  assert.equal(stats.pnlPct, 100 / 300);
  // 覆盖率：无评分、无均分
  assert.equal(stats.coverage.observed, 2);
  assert.equal(stats.coverage.strong, 1);
  assert.equal(stats.coverage.weak, 1);
  assert.equal(stats.coverage.neutral, 0);
  assert.ok(!("avg" in stats) && !("scoreN" in stats), "不得再输出评分/均分");
});

test("portfolioStats never uses technical last_close as price", () => {
  const rows = [{ code: "510300", shares: 100, cost: 3 }];
  const signals = [{ holding: { code: "510300" }, quote: { price: null, error: "无报价" }, tech: { tone: "neutral", metrics: { last_close: 5 } } }];
  const stats = RM.portfolioStats(rows, signals);
  assert.equal(stats.mv, 0, "无共享报价时市值不得用技术尾价");
  assert.equal(stats.missingPrice, 1);
  assert.equal(stats.pnl, 0);
});

test("portfolioStats includes negative diluted cost in cost basis and pnl while keeping pnlPct null when pnlCost <= 0", () => {
  const negOnlyRows = [{ code: "510300", shares: 1000, cost: -1.0 }];
  const negOnlySignals = [{ holding: { code: "510300" }, quote: { price: 4.0 }, tech: { tone: "strong" } }];
  const negStats = RM.portfolioStats(negOnlyRows, negOnlySignals);
  assert.equal(negStats.mv, 4000);
  assert.equal(negStats.cost, -1000);
  assert.equal(negStats.costCount, 1);
  assert.equal(negStats.pnlMv, 4000);
  assert.equal(negStats.pnlCost, -1000);
  assert.equal(negStats.pnl, 5000);
  assert.equal(negStats.pnlCount, 1);
  assert.equal(negStats.missingCost, 0);
  assert.equal(negStats.costNotUsable, 0, "有效摊薄负成本不得归入 costNotUsable");
  assert.equal(negStats.pnlPct, null, "负累计成本分母不得反号计算收益率");

  const mixedRows = [
    { code: "510300", shares: 1000, cost: -1.0 },
    { code: "159919", shares: 1000, cost: 3.0 },
  ];
  const mixedSignals = [
    { holding: { code: "510300" }, quote: { price: 4.0 }, tech: { tone: "strong" } },
    { holding: { code: "159919" }, quote: { price: 4.0 }, tech: { tone: "neutral" } },
  ];
  const mixedStats = RM.portfolioStats(mixedRows, mixedSignals);
  assert.equal(mixedStats.mv, 8000);
  assert.equal(mixedStats.cost, 2000);
  assert.equal(mixedStats.costCount, 2);
  assert.equal(mixedStats.pnl, 6000);
  assert.equal(mixedStats.pnlCount, 2);
  assert.equal(mixedStats.costNotUsable, 0);
  assert.ok(Math.abs(mixedStats.pnlPct - 3.0) < 1e-12, "混合正负成本且净成本为正时按净成本计算收益率");

  const zeroVsNegRows = [
    { code: "510300", shares: 100, cost: -1 },
    { code: "510500", shares: 10, cost: 0 },
    { code: "510800", shares: 10, cost: null },
  ];
  const zeroVsNegSignals = [
    { holding: { code: "510300" }, quote: { price: 2 } },
    { holding: { code: "510500" }, quote: { price: 2 } },
    { holding: { code: "510800" }, quote: { price: 2 } },
  ];
  const znStats = RM.portfolioStats(zeroVsNegRows, zeroVsNegSignals);
  assert.equal(znStats.pnlCount, 1);
  assert.equal(znStats.costNotUsable, 1, "仅 cost === 0 归入 costNotUsable");
  assert.equal(znStats.missingCost, 1);
  assert.equal(znStats.cost, -100);
  assert.equal(znStats.pnl, 300);
  assert.equal(znStats.pnlPct, null);
});

/** 最低验收：任何输出都不得出现加减仓/仓位比例。 */
test("no directional verdicts anywhere in the display layer", () => {
  const model = RM.researchModel(marketFixture({
    review: reviewFixture({
      conflicts: ["情绪偏热与 PE 历史低位并存：两者为不同维度的事实，均保留。"],
      badge: "交易偏热",
    }),
  }));
  const texts = [
    model.summary,
    model.badge,
    ...model.marketObs.map((o) => o.label),
    ...model.conflicts,
    RM.reviewSummary(model.review),
    RM.peSentence(model.peRows[0]),
    RM.spreadSentence("dividend", model.spreads.dividend),
    RM.spreadSentence("earnings", model.spreads.earnings),
  ].join("\n");
  assert.ok(!texts.includes("加仓"), "不得出现加仓");
  assert.ok(!texts.includes("减仓"), "不得出现减仓");
  assert.ok(!texts.includes("仓位"), "不得出现仓位建议");
});

test("reviewSummary degrades gracefully when module missing", () => {
  assert.ok(RM.reviewSummary(null).includes("模块未运行"));
  assert.ok(RM.reviewSummary({}).includes("模块未运行"));
  const ok = RM.reviewSummary(reviewFixture());
  assert.ok(ok.includes("市场观察") || ok.length > 0);
});

/* ---------- H3：缺失/过期证据契约（网页端展示映射） ---------- */

test("marketEvidence treats missing flags as unavailable and keeps backend reasons", () => {
  const ev = RM.marketEvidence({
    temperature_missing: true,
    temperature_reason: "PRICE_MISSING+VOLUME_SERIES_EMPTY",
    vol_missing: true,
    vol_reason: "VOLUME_SERIES_EMPTY",
    breadth_missing: true,
    breadth_reason: "BREADTH_UNAVAILABLE",
    price_missing: true,
    pct_missing: true,
    amount_missing: true,
  });
  assert.equal(ev.temperature.unavailable, true);
  assert.equal(ev.temperature.status, "missing");
  assert.equal(ev.temperature.reason, "PRICE_MISSING+VOLUME_SERIES_EMPTY");
  assert.equal(ev.volume.unavailable, true);
  assert.equal(ev.volume.reason, "VOLUME_SERIES_EMPTY");
  assert.equal(ev.breadth.unavailable, true);
  assert.equal(ev.breadth.reason, "BREADTH_UNAVAILABLE");
  assert.equal(ev.hs300Price.unavailable, true);
  assert.equal(ev.hs300Price.reason, "PRICE_MISSING");
  assert.equal(ev.hs300Pct.unavailable, true);
  assert.equal(ev.hs300Pct.reason, "pct_missing");
  assert.equal(ev.amount.unavailable, true);
  assert.equal(ev.amount.reason, "amount_missing");
});

test("marketEvidence treats stale flags as unavailable and keeps stale reasons", () => {
  const ev = RM.marketEvidence({
    temperature_stale: true,
    temperature_reason: "PRICE_STALE+VOLUME_STALE",
    vol_stale: true,
    vol_reason: "VOLUME_STALE",
    breadth_stale: true,
    breadth_reason: "BREADTH_STALE",
    price_stale: true,
    core_quote_stale: true,
  });
  assert.equal(ev.temperature.unavailable, true);
  assert.equal(ev.temperature.status, "stale");
  assert.equal(ev.temperature.reason, "PRICE_STALE+VOLUME_STALE");
  assert.equal(ev.volume.unavailable, true);
  assert.equal(ev.volume.reason, "VOLUME_STALE");
  assert.equal(ev.breadth.unavailable, true);
  assert.equal(ev.breadth.reason, "BREADTH_STALE");
  assert.equal(ev.hs300Price.unavailable, true);
  assert.equal(ev.hs300Price.reason, "PRICE_STALE");
  assert.equal(ev.hs300Pct.unavailable, true);
  assert.equal(ev.hs300Pct.reason, "core_quote_stale");
});

test("marketEvidence keeps available evidence usable without global stale note", () => {
  const ev = RM.marketEvidence({ stale: true });
  for (const key of ["temperature", "volume", "breadth", "hs300Price", "hs300Pct", "amount"]) {
    assert.equal(ev[key].unavailable, false, `${key} 不得被全局 stale 提示拖成不可用`);
    assert.equal(ev[key].reason, "");
  }
});

test("evidenceNote maps backend reason codes and passes unknown codes through", () => {
  assert.equal(
    RM.evidenceNote("TEMPERATURE_INPUT_MISSING"),
    "TEMPERATURE_INPUT_MISSING（温度输入缺失）"
  );
  assert.equal(
    RM.evidenceNote("PRICE_MISSING+VOLUME_STALE"),
    "PRICE_MISSING（价格缺失） + VOLUME_STALE（量能来自旧缓存）"
  );
  assert.equal(RM.evidenceNote(""), "");
  assert.equal(RM.evidenceNote(null), "");
  assert.equal(RM.evidenceNote("UNKNOWN_CODE"), "UNKNOWN_CODE");
});

/* ---------- P1.7b：Pack 状态 / 数据健康展示映射 ---------- */

test("dataModeLabel and originLabel map backend codes without inventing semantics", () => {
  assert.equal(RM.dataModeLabel("online"), "在线");
  assert.equal(RM.dataModeLabel("mixed"), "在线 + 本地");
  assert.equal(RM.dataModeLabel("offline"), "离线（本地数据）");
  assert.equal(RM.dataModeLabel("unavailable"), "不可用");
  assert.equal(RM.dataModeLabel("unknown_mode"), "unknown_mode");
  assert.equal(RM.dataModeLabel(""), "未知");
  assert.equal(RM.originLabel("online"), "在线");
  assert.equal(RM.originLabel("cache"), "缓存");
  assert.equal(RM.originLabel("pack"), "本地 Pack");
  assert.equal(RM.originLabel("sqlite"), "本地库（降级）");
  assert.equal(RM.originLabel("unknown"), "unknown");
});

test("packStatusView distinguishes missing/valid/invalid without fake rows", () => {
  const valid = RM.packStatusView({
    initialized: true,
    current_valid: true,
    pack_id: "pack-1",
    as_of: "2026-12-01",
    created_at: "2026-12-01T16:00:00",
    rows: 4,
    datasets: ["IndexDaily", "Breadth"],
    files: 2,
    gaps: ["EtfDaily：510300 日线为空"],
    error: null,
  });
  assert.equal(valid.valid, true);
  assert.equal(valid.invalid, false);
  assert.equal(valid.headline, "本地 Pack 可用");
  assert.equal(valid.fields.length, 7);
  assert.deepEqual(valid.gaps, ["EtfDaily：510300 日线为空"]);

  const missing = RM.packStatusView({
    initialized: false,
    current_valid: false,
    error: "PACK_NOT_INITIALIZED",
    rows: 0,
    files: 0,
  });
  assert.equal(missing.valid, false);
  assert.equal(missing.missing, true);
  assert.equal(missing.headline, "本地 Pack 未初始化");
  assert.deepEqual(missing.fields, [], "未初始化时不得编造 rows/files");
  assert.equal(missing.error, "PACK_NOT_INITIALIZED");

  const invalid = RM.packStatusView({
    initialized: true,
    current_valid: false,
    error: "PACK_INVALID：校验失败",
  });
  assert.equal(invalid.valid, false);
  assert.equal(invalid.invalid, true);
  assert.equal(invalid.headline, "本地 Pack 校验失败");
  assert.equal(invalid.error, "PACK_INVALID：校验失败");
});

test("packHealthView passes data_mode and per-source origin through", () => {
  const view = RM.packHealthView({
    data_mode: "mixed",
    pack_id: "pack-1",
    pack_as_of: "2026-12-01",
    sources: [
      { key: "hs300", label: "沪深300行情", status: "available", origin: "online", data_date: "2026-12-02", reason: "OK" },
      { key: "breadth", label: "涨跌家数", status: "stale", origin: "cache", data_date: "2026-11-30", reason: "CACHE_FALLBACK" },
    ],
    gaps: ["宽基快照：NO_VALID_DATE"],
  });
  assert.equal(view.modeLabel, "在线 + 本地");
  assert.equal(view.packId, "pack-1");
  assert.equal(view.packAsOf, "2026-12-01");
  assert.deepEqual(view.sources.map((s) => s.originLabel), ["在线", "缓存"]);
  assert.deepEqual(view.gaps, ["宽基快照：NO_VALID_DATE"]);
});

/* ---------- A3：AI 请求体由生产函数构造 ---------- */

/** 合成技术观察信号（与后端 tech 输出同形的最小子集）。 */
function signalFixture(code, overrides = {}) {
  return {
    holding: { code, name: `基金${code}`, cost: 1, shares: 100 },
    tech: {
      name: `基金${code}`,
      tone: "neutral",
      metrics: { last_close: 3.9, ma20: 3.8 },
      observations: [{ tone: "neutral", label: "处于中性区间" }],
    },
    ...overrides,
  };
}

test("buildAiPrompt only includes holdings that still exist in current rows", () => {
  // A3 重放：删 510300 留 510500 后，迟到的 510300 信号不得进入请求。
  const market = marketFixture();
  const stale = signalFixture("510300");
  const noTech = signalFixture("510900");
  noTech.tech = null;
  const signals = [stale, signalFixture("510500"), noTech];
  const rows = [{ code: "510500", name: "基金510500", cost: 2, shares: 2 }];

  const { prompt, payload } = RM.buildAiPrompt(market, signals, rows);

  const sentCodes = payload.holdings.map((h) => String(h.code));
  assert.deepEqual(sentCodes, ["510500"], "已删代码与无 tech 的条目都不得进入 payload");
  assert.equal(payload.holdings[0].metrics.last_close, 3.9);
  assert.ok(prompt.includes("结构化证据 JSON"), "prompt 应包含 JSON 证据段");
  assert.ok(prompt.includes("禁止"), "prompt 应包含行为约束");
  // JSON 段可被解析且与 payload 一致（模拟 IPC 读取实际请求内容的基础）。
  const jsonStart = prompt.indexOf("{");
  const parsed = JSON.parse(prompt.slice(jsonStart));
  assert.deepEqual(parsed, payload);
});

test("buildAiPrompt carries review evidence and marks a missing module honestly", () => {
  const withReview = RM.buildAiPrompt(marketFixture(), [signalFixture("510500")], [
    { code: "510500", name: "乙", cost: 2, shares: 2 },
  ]);
  assert.equal(withReview.payload.market.rule_version, "shisui-market-review/1");
  assert.equal(withReview.payload.market.pe.length, 1);
  assert.ok(withReview.payload.market.observations.length >= 1);

  const noReview = RM.buildAiPrompt({}, [signalFixture("510500")], [
    { code: "510500", name: "乙", cost: 2, shares: 2 },
  ]);
  assert.ok(String(noReview.payload.market.note).includes("模块未运行"));
});

test("buildAiPrompt prompt forbids position advice and directional verdicts", () => {
  const { prompt } = RM.buildAiPrompt(
    marketFixture(),
    [signalFixture("510500")],
    [{ code: "510500", name: "乙", cost: 2, shares: 2 }],
  );
  assert.ok(prompt.includes("加减仓建议、仓位百分比、买卖时点"), "约束必须覆盖三类禁止输出");
  assert.ok(prompt.includes("证据不足"), "证据不足时必须如实说明");
});


test("A3 effectiveSignals only accepts signalsRev === holdingsRev", () => {
  const stale = RM.effectiveSignals([{ holding: { code: "510300" } }], 1, 2);
  assert.equal(stale.stale, true);
  assert.deepEqual(stale.signals, [], "旧版本信号不得进入任何现行结论");
  const fresh = RM.effectiveSignals([{ holding: { code: "510500" } }], 2, 2);
  assert.equal(fresh.stale, false);
  assert.equal(fresh.signals.length, 1);
});

test("A3 replays rev1 success/failure and rev2 edit: no old name or old observation leaves", () => {
  const market = { review: reviewFixture() };
  const rowsRev1 = [
    { code: "510300", name: "沪深300ETF" },
    { code: "510500", name: "中证500ETF-旧名称" },
  ];
  const rowsRev2 = [{ code: "510500", name: "中证500ETF-新名称" }];
  const signalsRev1 = [
    {
      holding: { code: "510300", name: "沪深300ETF" },
      tech: { name: "沪深300ETF", tone: "strong", metrics: { last_close: 4 }, observations: [{ label: "旧观察-300" }] },
    },
    {
      holding: { code: "510500", name: "中证500ETF-旧名称" },
      tech: { name: "中证500ETF-旧名称", tone: "weak", metrics: { last_close: 6 }, observations: [{ label: "旧观察-500" }] },
    },
  ];
  const signalsRev2 = [
    {
      holding: { code: "510500", name: "中证500ETF-新名称" },
      tech: { name: "中证500ETF-新名称", tone: "neutral", metrics: { last_close: 6.2 }, observations: [{ label: "新观察-500" }] },
    },
  ];

  // 旧成功/旧失败都不得进入页面模型或请求体。
  assert.deepEqual(RM.effectiveSignals(signalsRev1, 1, 2).signals, []);
  const blocked = RM.buildAiPrompt(market, signalsRev1, rowsRev2, { signalsRev: 1, holdingsRev: 2 });
  assert.equal(blocked.blocked, true);
  assert.equal(blocked.payload, null, "版本不一致时不得构造 payload");
  assert.equal(blocked.prompt, "");

  // rev2 正常结果：只含当前 510500 与新名称/新观察。
  const fresh = RM.effectiveSignals(signalsRev2, 2, 2);
  assert.equal(fresh.stale, false);
  const built = RM.buildAiPrompt(market, fresh.signals, rowsRev2, { signalsRev: 2, holdingsRev: 2 });
  assert.equal(built.blocked, undefined);
  assert.equal(built.payload.holdings.length, 1);
  assert.equal(built.payload.holdings[0].code, "510500");
  assert.equal(built.payload.holdings[0].name, "中证500ETF-新名称");
  const json = JSON.stringify(built.payload);
  assert.ok(!json.includes("510300"), "不得含已删除代码");
  assert.ok(!json.includes("旧名称"), "不得含旧名称");
  assert.ok(!json.includes("旧观察"), "不得含旧观察");
  assert.ok(json.includes("新观察-500"));
});

/* ---------- 1.4.0c：ETF 罗盘视图 ---------- */

function compassReadinessFixture() {
  const row = (metric, availability, missingReason, licenseStatus = "unverified") => ({
    metric, group: "valuation", source: "csindex", dataset: "IndexPerf", field: "value",
    cadence: "daily", as_of: null, as_of_basis: "runtime", license: "CSIndex 公开页",
    license_status: licenseStatus, availability, pipeline: availability === "available" ? "wired" : "missing",
    missing_reason: missingReason, fallback: "none", sample_window: "—",
    tradable_basis: "index_attribution", detail: "口径说明",
  });
  const etf = (code, name, scale) => ({
    fund_code: code, fund_name: name, index_code: "000300",
    scale_yi: scale, scale_as_of: "2026-09-30", turnover_20d_yi: null,
    management_fee_pct: 0.15, custody_fee_pct: 0.05, tracking_error_annualized: null,
    dividend_note: "分红备注", source_url: "https://example.com", verified_at: "2026-12-03", verified: true,
  });
  return {
    rule_version: "shisui-compass-readiness/1",
    evidence_schema: "shisui-compass-evidence/1",
    evidence_checked_at: "2026-12-03",
    evidence_source: "基金档案",
    evidence_license: "再分发未核对",
    index_code_verification: "CSIndex 核对",
    scale_as_of: "2026-09-30",
    indices: [{
      index_id: "hs300", index_name: "沪深300", index_code: "000300",
      index_quote_symbol: "sh000300", evidence_index_name: "沪深300",
      selection: {
        status: "available", reason: null, representative: etf("510300", "沪深300ETF", 1068.79),
        alternatives: [etf("510310", "沪深300ETF备选", 200.0)],
        ranking_rule: "规模/流动性优先", detail: "按净资产规模选中 510300",
      },
      rows: [
        row("index_pe", "available", null),
        row("index_pb", "missing", "NO_PB_SERIES", "not_applicable"),
        row("index_total_return", "missing", "NO_TOTAL_RETURN_SERIES"),
        row("index_adjusted_price", "not_applicable", "INDEX_PRICE_NO_ADJUSTMENT", "not_applicable"),
      ],
    }],
    unavailable_metrics: [{ metric: "index_weighted_roe", missing_reason: "NO_FUNDAMENTAL_WEIGHTS", detail: "无成份股权重" }],
    gaps: ["000300:index_pb:NO_PB_SERIES"],
    notes: ["不产出结论"],
  };
}

test("compassReadinessView keeps representative rule, missing rows and license flags without filling zeros", () => {
  const view = RM.compassReadinessView(compassReadinessFixture());
  assert.equal(view.indices.length, 1);
  const card = view.indices[0];
  assert.equal(card.selection.representative.code, "510300");
  assert.equal(card.selection.representative.scaleYi, 1068.79);
  assert.ok(Math.abs(card.selection.representative.feePct - 0.2) < 1e-9);
  assert.equal(card.selection.alternatives.length, 1);
  assert.ok(card.selection.rankingRule.includes("规模"));
  assert.equal(card.missingRows.length, 2, "缺失不含 not_applicable");
  assert.equal(card.missingRows[0].label, "指数 PB");
  assert.equal(card.missingRows[0].reasonLabel, "无 PB 序列");
  assert.equal(card.naRows.length, 1, "不适用单独计数");
  assert.equal(card.naRows[0].availability, "not_applicable");
  assert.equal(card.naRows[0].label, "指数复权价");
  assert.equal(card.unverifiedRows.length, 2);
  assert.ok(card.gaps.includes("index_pb:NO_PB_SERIES"));
  assert.ok(card.gaps.includes("index_adjusted_price:INDEX_PRICE_NO_ADJUSTMENT"), "gaps 仍覆盖全部非可用行");
  assert.equal(view.unavailableMetrics[0].label, "指数加权 ROE");
  assert.ok(!JSON.stringify(view).includes("\"scale_yi\":0"), "不得补 0");
});

test("compass state labels carry no action words and state chips stay neutral", () => {
  // 展示文案：不含持有/收紧/确认等动作词；后端预注册 state id 不变（放 title）。
  const expected = {
    deep_undervalued: "深度低估",
    undervalued: "低估",
    fair: "合理",
    overvalued: "高估",
    overvalued_high_volume: "高估·高位放量波动",
    insufficient_data: "证据不足",
    fair_hold: "估值居中",
    overvalued_tighten: "估值偏高",
    undervalued_confirmed: "估值偏低·趋势已确认",
    undervalued_unconfirmed: "估值偏低·趋势未确认",
    // 后端预注册全集：ValuationState / TrendState 的 InsufficientEvidence 序列化为
    // insufficient_evidence，QualityState 的是 evidence_insufficient（真实数据两种都会出现）。
    insufficient_evidence: "证据不足",
    evidence_insufficient: "证据不足",
    uptrend: "上行",
    mixed: "混合",
    downtrend: "下行",
  };
  for (const [id, label] of Object.entries(expected)) {
    const chip = RM.compassStateChip(id);
    assert.equal(chip.label, label, id);
    assert.equal(chip.tone, "chip-dim", `${id} 状态 chip 统一中性`);
    assert.equal(chip.id, id, "原 state id 透出");
    assert.ok(!/持有|收紧|买入|卖出|加仓|减仓/.test(chip.label), `${label} 不含动作词`);
  }
  // 未知/缺失状态同样中性：不自造好坏。
  for (const id of ["", null, undefined, "some_future_state"]) {
    assert.equal(RM.compassStateChip(id).tone, "chip-dim");
  }
  assert.equal(RM.compassStateChip("").label, "未知");
  assert.equal(RM.compassStateChip("some_future_state").label, "some_future_state");
});

test("compassAssessmentView passes through four questions and never claims a conclusion", () => {
  const resp = {
    rule_version: "shisui-compass-analysis/1", index_code: "000300", index_name: "沪深300",
    as_of: "2026-12-04", representative_etf: "510300",
    eval_date: "2026-12-06",
    price_basis: "unadjusted_price_only_no_dividends",
    blockers: ["PRICE_ONLY_UNADJUSTED_NO_DIVIDENDS", "ETF_FEES_MISSING"],
    conclusion_allowed: false, stage_conclusion: null,
    gaps: ["index_pb:NO_PB_SERIES"],
    assessment: {
      valuation: {
        state: "fair_hold", status: "available", as_of: "2026-12-04",
        pe: 13.13, pb: null, dividend_yield: 3, erp: 6.058,
        pe_percentile: { pct: 0.6914, sample: 1212 }, price_percentile: { pct: 0.567, sample: 2500 },
        confirmation: null, confirmation_detail: "趋势确认不适用于当前估值状态。",
        detail: "中间区间", missing: [{ metric: "index_pb", reason: "NO_PB_SERIES" }],
      },
      quality: {
        state: "evidence_insufficient", status: "missing", as_of: "2026-12-04", available: [],
        detail: "质量证据不足", missing: [{ metric: "index_weighted_roe", reason: "NO_FUNDAMENTAL_WEIGHTS" }],
      },
      trend: {
        state: "downtrend", status: "available", as_of: "2026-12-04",
        ma200: { close: 4005.79, ma200: 4566.42, samples: 2500 }, ma200_position: "below",
        macd_weekly: { dif: -178.1, dea: -133.3, hist: -89.6, bars_used: 526 },
        macd_monthly: { dif: 94.0, dea: 174.7, hist: -161.4, bars_used: 124 },
        volume_percentile: { pct: 0.402, sample: 250 }, volume_bucket: "中",
        detail: "只用可用信号", missing: [],
      },
      discipline: {
        status: "missing", as_of: "2026-12-04", horizon: null, risk_budget: null, planned_batches: null,
        triggers: [], counterfactual: null, review_date: null,
        missing_fields: ["horizon", "risk_budget", "planned_batches", "triggers", "counterfactual", "review_date"],
        invalid_fields: [], detail: "纪律字段由用户填写", missing: [],
      },
      product: {
        status: "available", as_of: "2026-12-04", etf_fee: 0.2, etf_scale: 1068.79,
        etf_liquidity: null, etf_premium: null, etf_tracking_error: null,
        detail: "产品证据只展示", missing: [{ metric: "etf_liquidity_20d", reason: "NO_ETF_AMOUNT_HISTORY" }],
      },
      missing: [{ metric: "index_pb", reason: "NO_PB_SERIES" }],
    },
  };
  const view = RM.compassAssessmentView(resp);
  assert.equal(view.conclusionAllowed, false);
  assert.equal(view.stageConclusion, null);
  assert.equal(view.evalDate, "2026-12-06", "评估日独立于 as_of 透出");
  assert.equal(view.valuation.label, "估值居中");
  assert.equal(view.valuation.pePercentile.sample, 1212);
  assert.equal(RM.compassPct01(view.valuation.pePercentile.pct), "69.1%");
  assert.equal(view.valuation.pb, null, "PB 缺失保持 null");
  assert.equal(view.quality.state, "evidence_insufficient");
  assert.equal(view.quality.items.length, 0, "质量证据不足时不编条目");
  assert.equal(view.trend.label, "下行");
  assert.equal(view.trend.macdWeekly.hist, -89.6);
  assert.equal(view.discipline.missingFields.length, 6);
  assert.equal(view.product.etfLiquidity, null);
  assert.equal(view.product.missing[0].reasonLabel, "无 ETF 成交额历史");
  assert.equal(view.blockers[0].label, "仅未复权价格、不含分红");
  assert.equal(view.priceBasis, "unadjusted_price_only_no_dividends");

  assert.equal(RM.compassMetricLabel("index_dy_spread"), "股息率差");
  assert.equal(RM.compassMetricLabel("margin_pct_float"), "两融占流通市值");
  assert.equal(RM.compassMetricLabel("ah_premium"), "AH 股溢价");
  assert.equal(RM.compassMetricLabel("valuation_scissors"), "估值剪刀差");

  const v2 = RM.compassAssessmentView({
    ...resp,
    rule_version: "shisui-compass-analysis/2",
    assessment: {
      ...resp.assessment,
      valuation: { ...resp.assessment.valuation, state: "deep_undervalued", dy_spread: 1.45 },
      quality: {
        ...resp.assessment.quality,
        state: "insufficient_data",
        implied_roe_proxy: { value: 0.14, is_proxy: true, note: "隐含 ROE 代理" },
      },
      trend: {
        ...resp.assessment.trend,
        role_note: "仅作背景观察，不参与估值定档",
        stagnation_warning: "高位放量滞涨提示",
      },
      context: {
        status: "available",
        margin_pct_float: 2.45,
        margin_level: "中性 (2.0%-3.0%)",
        ah_premium: 132.5,
        valuation_scissors: 11.4,
      },
    },
  });
  assert.equal(v2.valuation.dySpread, 1.45);
  assert.equal(v2.valuation.label, "深度低估");
  assert.equal(v2.quality.impliedRoeProxy.value, 0.14);
  assert.equal(v2.trend.roleNote, "仅作背景观察，不参与估值定档");
  assert.equal(v2.trend.stagnationWarning, "高位放量滞涨提示");
  assert.equal(v2.context.marginLevel, "中性 (2.0%-3.0%)");
});

test("compassAssessmentView treats a non-boolean conclusion_allowed as not allowed", () => {
  const view = RM.compassAssessmentView({ conclusion_allowed: "true", assessment: {} });
  assert.equal(view.conclusionAllowed, false);
});

test("compassWalkforwardView distinguishes not_run / invalid / valid and hides raw reports", () => {
  const notRun = RM.compassWalkforwardView({ status: "not_run", error_code: "NO_WALKFORWARD", conclusion_allowed: false, stage_conclusion: null, detail: "尚未运行" });
  assert.equal(notRun.status, "not_run");
  assert.equal(notRun.errorCode, "NO_WALKFORWARD");
  assert.equal(notRun.errorLabel, "未生成 walk-forward 报告");
  const invalid = RM.compassWalkforwardView({ status: "invalid", error_code: "RULE_VERSION_MISMATCH", conclusion_allowed: false, detail: "规则版本不一致" });
  assert.equal(invalid.status, "invalid");
  assert.equal(invalid.errorCode, "RULE_VERSION_MISMATCH");
  assert.equal(invalid.indices.length, 0, "invalid 不带任何指数摘要");
  const valid = RM.compassWalkforwardView({
    status: "valid", rule_version: "shisui-compass-analysis/1", generated_at: "2026-12-04T21:00:00+08:00",
    price_basis: "unadjusted_price_only_no_dividends", conclusion_allowed: false, stage_conclusion: null,
    index_count: 1, indices: [{
      index_code: "000300", index_name: "沪深300", history_source: "csindex", representative_etf: "510300",
      points: 2500, pe_points: 500, input_count: 400, oos_count: 42, priced_oos: 40,
      walkforward_status: "insufficient",
      states: [{ state: "fair_hold", samples: 12, status: "insufficient" }],
      blockers: ["OOS_SAMPLE_INSUFFICIENT"], gaps: ["OOS_SAMPLE_INSUFFICIENT"],
    }],
    global_gaps: ["OOS_SAMPLE_INSUFFICIENT"], notes: [],
  });
  assert.equal(valid.status, "valid");
  assert.equal(valid.indexCount, 1);
  assert.equal(valid.indices[0].states[0].label, "估值居中");
  assert.equal(valid.indices[0].oosCount, 42);
  assert.ok(!JSON.stringify(valid).includes("mean"), "不出现收益均值字段");
});

test("compassDecisionLogView trims user input and never invents defaults", () => {
  const empty = RM.compassDecisionLogView({});
  assert.equal(empty.empty, true);
  assert.equal(empty.plannedBatches, null);
  assert.equal(empty.savedAt, "");
  const filled = RM.compassDecisionLogView({
    horizon: " 3 年 ", risk_budget: " 总仓 20% ", plannedBatches: "4",
    triggers: " 回撤 10% ", counterfactual: " ", reviewDate: "2027-03-31",
  });
  assert.equal(filled.horizon, "3 年");
  assert.equal(filled.riskBudget, "总仓 20%");
  assert.equal(filled.plannedBatches, 4);
  assert.equal(filled.counterfactual, "");
  assert.equal(filled.reviewDate, "2027-03-31");
  assert.equal(filled.empty, false);
  assert.equal(RM.compassDecisionLogView({ plannedBatches: "3.5" }).plannedBatches, null);
  assert.equal(RM.compassDecisionLogView({ plannedBatches: 0 }).plannedBatches, null);
});

test("compassPlannedBatchesIssue blocks non-positive-integers before normalization can drop them", () => {
  const ok = ["", "   ", "4", "04", "2.0", " 6 ", null, undefined];
  for (const v of ok) assert.equal(RM.compassPlannedBatchesIssue(v), "", JSON.stringify(v));
  const bad = ["0", "2.5", "-1", "abc", "1e3", "0x10", "4,5", "NaN", "Infinity", "4."];
  for (const v of bad) {
    assert.equal(RM.compassPlannedBatchesIssue(v), "计划批次需为正整数", JSON.stringify(v));
    // 与规范化一致：凡被拦下的值，规范化都会丢弃（否则就是静默丢弃）。
    assert.equal(RM.compassDecisionLogView({ plannedBatches: v }).plannedBatches, null, JSON.stringify(v));
  }
  // 通过校验且非空的值规范化后必然保留，不会丢。
  for (const v of ok.filter((x) => String(x ?? "").trim() !== "")) {
    assert.ok(RM.compassDecisionLogView({ plannedBatches: v }).plannedBatches > 0, JSON.stringify(v));
  }
});

test("compassLogSnapshot compares a form draft with the saved entry field by field", () => {
  const saved = RM.compassDecisionLogView({ horizon: "3 年", plannedBatches: 4, triggers: "回撤" });
  const sameDraft = { horizon: " 3 年 ", riskBudget: "", plannedBatches: "4", triggers: "回撤", counterfactual: "", reviewDate: "" };
  assert.deepEqual(RM.compassLogSnapshot(sameDraft), RM.compassLogSnapshot(saved), "仅空白差异不算修改");
  const changedDraft = { ...sameDraft, plannedBatches: "5" };
  assert.notDeepEqual(RM.compassLogSnapshot(changedDraft), RM.compassLogSnapshot(saved));
  assert.equal(RM.compassLogSnapshot({ plannedBatches: null }).plannedBatches, "", "未填与 null 等价");
});

/* ---------- 1.4.0.1 回归：演示适配器罗盘参数（indexCode 与 index_code） ---------- */

test("demo get_compass_assessment returns the selected index for all six (camelCase & snake_case)", async () => {
  const demo = makeDemoAdapter();
  const expected = [
    ["000300", "沪深300", "510300"],
    ["000016", "上证50", "510050"],
    ["000905", "中证500", "510500"],
    ["399006", "创业板", "159915"],
    ["000688", "科创50", "588000"],
    ["H30269", "红利低波", "563020"],
  ];
  for (const [code, name, fund] of expected) {
    const byCamel = await demo.invoke("get_compass_assessment", { indexCode: code });
    assert.equal(byCamel.index_code, code, `indexCode=${code}`);
    assert.equal(byCamel.index_name, name, `indexCode=${code}`);
    assert.equal(byCamel.representative_etf, fund, `indexCode=${code}`);
    // serve/旧调用方可能仍传 snake_case：与 commands::dispatch 同口径。
    const bySnake = await demo.invoke("get_compass_assessment", { index_code: code });
    assert.equal(bySnake.index_code, code, `index_code=${code}`);
    assert.equal(bySnake.index_name, name, `index_code=${code}`);
  }
  const names = new Set();
  for (const [code] of expected) {
    names.add((await demo.invoke("get_compass_assessment", { indexCode: code })).index_name);
  }
  assert.equal(names.size, 6, "六个指数不得串成同一个（沪深300）");
});

test("demo get_compass_assessment rejects unknown/empty codes instead of falling back to 000300", async () => {
  const demo = makeDemoAdapter();
  for (const bad of ["999999", "000001", "", "  ", null, undefined]) {
    const args = bad == null ? {} : { indexCode: bad };
    await assert.rejects(
      () => demo.invoke("get_compass_assessment", args),
      (e) => String(e).startsWith("FEATURE_UNKNOWN_INDEX"),
      `code=${JSON.stringify(bad)} 必须报 FEATURE_UNKNOWN_INDEX`,
    );
  }
  await assert.rejects(
    () => demo.invoke("get_compass_assessment", { index_code: "999999" }),
    (e) => String(e).startsWith("FEATURE_UNKNOWN_INDEX"),
  );
  // fixtures 本身也不回退（防止别的调用方绕开适配器拿到沪深300）。
  assert.throws(() => demo.fixtures.buildCompassAssessment("000001"), /FEATURE_UNKNOWN_INDEX/);
  assert.throws(() => demo.fixtures.buildCompassAssessment(""), /FEATURE_UNKNOWN_INDEX/);
});

/* ---------- W2：S2 新原因码标签、来源行说明、评估日显示 ---------- */

test("new compass reason codes get Chinese labels while unknown codes pass through", () => {
  const expected = {
    HISTORICAL_AVAILABILITY_UNVERIFIED: "历史可得性未核验",
    PE_VALUE_CONFLICT: "PE 同日数值冲突",
    PE_LATEST_INVALID: "最新 PE 数值无效",
    PE_STALE: "PE 数据过期",
    NO_COMMON_DATE: "无共同日期",
    FEATURE_BAR_INCOMPLETE: "未完成 bar（周期未收满）",
  };
  for (const [code, label] of Object.entries(expected)) {
    assert.equal(RM.compassReasonLabel(code), label, code);
    assert.notEqual(RM.compassReasonLabel(code), code, `${code} 必须有中文标签`);
  }
  assert.equal(RM.compassReasonLabel("SOME_FUTURE_CODE"), "SOME_FUTURE_CODE", "未知码原样透出");
  assert.equal(RM.compassReasonLabel(" PE_STALE "), "PE 数据过期", "允许两侧空白");
});

test("sourceNote explains KLINE_INCOMPLETE without claiming cache fallback", () => {
  const kline = { key: "kline", reason: "KLINE_INCOMPLETE: target=2026-12-04 latest=2026-12-03 lagging", stale: true, cache_date: "20261205", origin: "cache" };
  const note = RM.sourceNote(kline);
  assert.equal(note, "主源不完整/备源不足（target 2026-12-04 · latest 2026-12-03）");
  assert.ok(!note.includes("回退缓存"), "KLINE_INCOMPLETE 不得标回退缓存");
  assert.ok(note.includes("target 2026-12-04") && note.includes("latest 2026-12-03"), "透出 reason 里的 target/latest");
  // 真实的旧日期缓存回退仍显示「回退缓存（抓取日 …）」。
  assert.equal(RM.sourceNote({ reason: "OK", stale: true, cache_date: "20261205", origin: "cache" }), "回退缓存（抓取日 20261205）");
  assert.equal(RM.sourceNote({ reason: "CACHE_FALLBACK", stale: true, cache_date: "20261205" }), "回退缓存（抓取日 20261205）");
  // 其余分支保持不变。
  assert.equal(RM.sourceNote({ origin: "pack", stale: true, cache_date: "20261205" }), "", "Pack 来源不加缓存文案");
  assert.equal(
    RM.sourceNote({ origin: "sqlite", stale: true, cache_date: "20261205", data_date: "2026-12-11", reason: "SQLITE_FALLBACK" }),
    "本地库降级（截至 2026-12-11）",
    "SQLite 降级必须优先说明本地库而不是当日缓存"
  );
  assert.equal(RM.sourceNote({ origin: "sqlite", stale: true }), "本地库降级");
  assert.equal(RM.sourceNote({ reason: "NO_VALID_DATE" }), "源可用，日期未知");
  assert.equal(RM.sourceNote({ reason: "HTTP_500" }), "失败/无数据：HTTP_500");
  assert.equal(RM.sourceNote({ reason: "OK" }), "本次/当日缓存");
  // 缺少 target/latest 时只给结论，不编造日期。
  assert.equal(RM.sourceNote({ reason: "KLINE_INCOMPLETE" }), "主源不完整/备源不足");
  assert.equal(RM.klineReasonDetail("KLINE_INCOMPLETE: target=2026-12-04 latest=2026-12-03"), "target 2026-12-04 · latest 2026-12-03");
  assert.equal(RM.klineReasonDetail("OK"), "");
});

test("compassEvalSuffix renders eval_date alongside as_of and collapses when identical", () => {
  assert.equal(RM.compassEvalSuffix("2026-12-06", "2026-12-04"), " · 评估日 2026-12-06");
  assert.equal(RM.compassEvalSuffix("2026-12-04", "2026-12-04"), "（评估日同数据日）");
  assert.equal(RM.compassEvalSuffix("", "2026-12-04"), "", "旧响应无 eval_date 时保持原样");
  assert.equal(RM.compassEvalSuffix(null, null), "");
});

/* ---------- W3：研报降级原因 ---------- */

test("reportDegradationNote shows ai_degraded reason but never claims a validation failure", () => {
  const note = RM.reportDegradationNote({
    mode: "ai_degraded",
    degradation_reason: "模型超时，已回退本地研报",
    validation_errors: [],
  });
  assert.equal(note, "降级原因：模型超时，已回退本地研报");
  assert.ok(!/校验失败|校验/.test(note), "降级原因不是阻断错误，不得写成校验失败");
  // 有校验错误时两者独立：降级原因照常显示（校验行由视图另行渲染）。
  assert.equal(RM.reportDegradationNote({ mode: "ai_degraded", degradation_reason: "格式无效", validation_errors: ["包含禁止表述"] }), "降级原因：格式无效");
});

test("reportDegradationNote keeps old bundles and non-degraded modes unchanged", () => {
  assert.equal(RM.reportDegradationNote({ mode: "ai_degraded", validation_errors: [] }), "", "旧 bundle 无字段 → 不显示");
  assert.equal(RM.reportDegradationNote({ mode: "ai_degraded", degradation_reason: "" }), "");
  assert.equal(RM.reportDegradationNote({ mode: "ai_degraded", degradation_reason: "   " }), "");
  assert.equal(RM.reportDegradationNote({ mode: "ai", degradation_reason: "模型失败" }), "", "仅 ai_degraded 显示");
  assert.equal(RM.reportDegradationNote({ mode: "deterministic", degradation_reason: "模型失败" }), "");
  assert.equal(RM.reportDegradationNote({}), "");
  assert.equal(RM.reportDegradationNote(null), "");
});

/* ---------- W4：AI 外发说明 ---------- */

test("aiOutboundNote states the full outbound scope and the local-only report", () => {
  const note = RM.aiOutboundNote();
  for (const phrase of ["持仓代码", "名称", "共享报价", "技术观察", "导入财报", "字段数值", "不含成本", "份额", "报表原文件", "本地确定性研报不联网"]) {
    assert.ok(note.includes(phrase), "缺少：" + phrase);
  }
  assert.ok(!/买入|卖出|加仓|减仓|目标价|仓位比例/.test(note), "外发说明不夹带指令或仓位表述");
  assert.equal(RM.aiOutboundNote(), note, "同一文案供研报工作台与 AI 解读共用");
});

test("compassReasonLabel covers the historical series blocker", () => {
  assert.equal(
    RM.compassReasonLabel("HISTORICAL_SERIES_INCOMPLETE"),
    "历史序列未覆盖评估日",
  );
  // 未知码仍原样透出，不自造语义。
  assert.equal(RM.compassReasonLabel("SOME_UNKNOWN_CODE"), "SOME_UNKNOWN_CODE");
});

test("packHealthView maps db_datasets and compassAssessmentView maps ah_premium_pct", () => {
  const health = RM.packHealthView({
    data_mode: "online",
    pack_id: "pack-20261211",
    pack_as_of: "2026-12-11",
    sources: [],
    gaps: [],
    db_datasets: [
      {
        dataset: "index_daily",
        label: "指数日线",
        active_source: "sqlite_local",
        latest_date: "2026-12-11",
        degraded: true,
        consecutive_failures: 3,
        last_error: "ALL_ONLINE_SOURCES_FAILED",
        circuit_open: true,
      },
    ],
  });
  assert.equal(health.dbDatasets.length, 1);
  assert.equal(health.dbDatasets[0].dataset, "index_daily");
  assert.equal(health.dbDatasets[0].activeSource, "sqlite_local");
  assert.equal(health.dbDatasets[0].latestDate, "2026-12-11");
  assert.equal(health.dbDatasets[0].degraded, true);
  assert.equal(health.dbDatasets[0].consecutiveFailures, 3);
  assert.equal(health.dbDatasets[0].lastError, "ALL_ONLINE_SOURCES_FAILED");
  assert.equal(health.dbDatasets[0].circuitOpen, true);

  const compass = RM.compassAssessmentView({
    index_code: "000300",
    conclusion_allowed: false,
    assessment: {
      context: {
        status: "ready",
        as_of: "2026-12-11",
        ah_premium: 138.2,
        ah_premium_pct: 0.72,
      },
    },
  });
  assert.equal(compass.context.ahPremium, 138.2);
  assert.equal(compass.context.ahPremiumPct, 0.72);
});

// 2026-12-16：浏览模式研报按钮口径纯模型测试。
test("researchActionPolicy blocks only host-file/write research commands outside Tauri", () => {
  const hostCommands = [
    "build_research_snapshot",
    "generate_research_report",
    "save_research_bundle",
    "export_research_bundle",
    "export_evidence_pack",
    "import_research_bundle",
    "parse_financial_text",
    "save_financial_report",
  ];
  for (const runtime of ["serve", "demo"]) {
    for (const cmd of hostCommands) {
      const policy = RM.researchActionPolicy(runtime, cmd);
      assert.equal(policy.blocked, true, `${runtime} ${cmd} should be blocked`);
      assert.equal(policy.desktopOnly, true);
      assert.equal(policy.label, "仅桌面版");
    }
  }
  for (const cmd of hostCommands) {
    const policy = RM.researchActionPolicy("tauri", cmd);
    assert.equal(policy.blocked, false, `tauri ${cmd} must remain usable`);
    assert.equal(policy.desktopOnly, false);
    assert.equal(policy.label, "");
  }
  for (const runtime of ["tauri", "serve", "demo"]) {
    const fetchPolicy = RM.researchActionPolicy(runtime, "fetch_stock_financials");
    assert.equal(fetchPolicy.blocked, false, "online financial fetch is not a host-file/write action");
  }
});

test("SSE50 CSV preview/import are host-write actions: blocked and labelled 仅桌面版 outside Tauri", () => {
  for (const cmd of ["preview_sse50_financials_csv", "import_sse50_financials_csv"]) {
    assert.ok(RM.RESEARCH_DESKTOP_ONLY_COMMANDS.includes(cmd), `${cmd} must be registered in desktop-only policy`);
    for (const runtime of ["serve", "demo"]) {
      const policy = RM.researchActionPolicy(runtime, cmd);
      assert.equal(policy.blocked, true, `${runtime} ${cmd} must be blocked`);
      assert.equal(policy.desktopOnly, true);
      assert.equal(policy.label, "仅桌面版");
    }
    const policy = RM.researchActionPolicy("tauri", cmd);
    assert.equal(policy.blocked, false, `tauri ${cmd} must remain available`);
    assert.equal(policy.desktopOnly, false);
    assert.equal(policy.label, "");
  }
});

test("A-06 compassReviewReminder handles overdue, today, soon, scheduled, none, and invalid dates", () => {
  assert.equal(RM.compassReviewReminder({ reviewDate: "" }, "2026-12-21").kind, "none");
  assert.equal(RM.compassReviewReminder({ reviewDate: "2026-02-31" }, "2026-12-21").kind, "invalid");

  const overdue = RM.compassReviewReminder({ reviewDate: "2026-12-18" }, "2026-12-21");
  assert.equal(overdue.kind, "overdue");
  assert.equal(overdue.due, true);
  assert.equal(overdue.daysDiff, -3);
  assert.match(overdue.label, /已过复盘日 3 天/);

  const today = RM.compassReviewReminder({ reviewDate: "2026-12-21" }, "2026-12-21");
  assert.equal(today.kind, "today");
  assert.equal(today.due, true);
  assert.equal(today.daysDiff, 0);

  const soon = RM.compassReviewReminder({ reviewDate: "2026-12-25" }, "2026-12-21");
  assert.equal(soon.kind, "soon");
  assert.equal(soon.due, false);
  assert.equal(soon.daysDiff, 4);

  const scheduled = RM.compassReviewReminder({ reviewDate: "2027-01-15" }, "2026-12-21");
  assert.equal(scheduled.kind, "scheduled");
  assert.equal(scheduled.due, false);
  assert.equal(scheduled.daysDiff, 25);
});

test("A-14 packHealthView maps raw_archive, conflicts, quality_failures, pit_summary, and etl_status", () => {
  const health = RM.packHealthView({
    data_mode: "online",
    sources: [],
    gaps: [],
    raw_archive: {
      exists: true,
      file_pairs: 12,
      orphan_bins: 1,
      orphan_metas: 0,
      total_bytes: 4096,
      sources_count: 3,
      datasets_count: 4,
      earliest_date: "2026-12-01",
      latest_date: "2026-12-21",
    },
    conflicts: {
      count: 1,
      ledger_error: null,
      recent: [
        {
          recorded_at: "2026-12-21T15:30:00+08:00",
          dataset: "IndexPe",
          symbol: "000300",
          date: "2026-12-21",
          field: "pe",
          reason_code: "MULTI_SOURCE_CONFLICT",
          max_diff: 0.75,
          chosen_source: null,
        },
      ],
    },
    quality_failures: [
      {
        scope: "reconcile",
        target: "conflict_ledger",
        reason_code: "MULTI_SOURCE_CONFLICT",
        detail: "1 条冲突",
      },
    ],
    pit_summary: {
      verified_count: 2,
      partial_count: 4,
      unverified_count: 12,
      entries: [
        {
          dataset: "Announcements",
          label: "公告元数据",
          coverage: "verified",
          published_field: "announcement_at",
          coverage_start: null,
          reason_code: "PIT_OK",
          note: "ok",
        },
      ],
    },
    etl_status: {
      ok: true,
      dry_run: true,
      executed: false,
      eval_date: "2026-12-21",
      target_trade_day: "2026-12-21",
      gate_status: "trading_day",
      generated_at: "2026-12-21T20:00:00+08:00",
      due_count: 4,
      skipped_count: 2,
      failed_count: 0,
    },
  });
  assert.equal(health.rawArchive.filePairs, 12);
  assert.equal(health.rawArchive.orphanBins, 1);
  assert.equal(health.conflicts.count, 1);
  assert.equal(health.conflicts.recent[0].reasonCode, "MULTI_SOURCE_CONFLICT");
  assert.equal(health.qualityFailures.length, 1);
  assert.equal(health.qualityFailures[0].reasonCode, "MULTI_SOURCE_CONFLICT");
  assert.equal(health.pitSummary.verifiedCount, 2);
  assert.equal(health.pitSummary.unverifiedCount, 12);
  assert.equal(health.etlStatus.dryRun, true);
  assert.equal(health.etlStatus.dueCount, 4);
});

test("1.7.0 overseasResearchView preserves dual timezones, unlicensed valuation missing, CNY QDII lag, and zero directive words", async () => {
  const { adapter } = makeDemoAdapter();
  const snap = await adapter.invoke("get_overseas_research", {});
  const view = RM.overseasResearchView(snap);
  assert.equal(view.schema, "shisui-overseas/1");
  assert.equal(view.demo, true);
  assert.equal(view.usTimezone, "America/New_York");
  assert.equal(view.cnTimezone, "Asia/Shanghai");
  assert.equal(view.usCalendar.targetTradeDate, "2026-12-21");
  assert.equal(view.usCalendar.etOffset, "EST");
  assert.equal(view.usCalendar.sessionLabel, "美股已收盘");
  assert.equal(view.treasury.status, "available");
  assert.equal(view.treasury.y10Pct, 4.98);
  assert.equal(view.treasury.tips10Pct, 2.84);
  assert.equal(view.fx.kind, "central_parity");
  assert.equal(view.fx.kindLabel, "CFETS 官方中间价");
  assert.equal(view.indices.length, 2);
  for (const idx of view.indices) {
    assert.equal(idx.valuationStatus, "missing");
    assert.equal(idx.valuationReason, "OVERSEAS_INDEX_VALUATION_UNLICENSED");
  }
  assert.ok(view.qdiiEtfs.every((e) => e.currency === "CNY" && e.premiumStatus === "stale" && e.premiumReason === "NAV_LAGS_CLOSE"));
  assert.ok(view.overlapWarning.includes("重叠"));
  const text = JSON.stringify(snap);
  for (const banned of ["建议买入", "建议卖出", "加仓", "减仓", "目标价", "承诺收益"]) {
    assert.ok(!text.includes(banned), `演示海外快照不得包含禁用词: ${banned}`);
  }
});

test("daily report Markdown renderer formats editorial sections, TOC, KV grid, rich tables, nested lists and escapes XSS", async () => {
  const md = [
    "# 拾穗 · 每日研判 2026-12-22",
    "",
    "> ⚠️ 缓存回退提示 <script>alert(1)</script>",
    "",
    "## 一、市场观察（规则版本 shisui-market-review/1）",
    "",
    "**评估日 2026-12-22 · 徽标：情绪与量能常态**",
    "",
    "| 观察 | 数值 | 状态 | 截至 | 原因码 |",
    "| --- | --- | --- | --- | --- |",
    "| 市场温度 | `52.0` | 可用 | 2026-12-22 | OK |",
    "| 涨跌家数 | — | 过期 | 2026-12-19 | BREADTH_STALE |",
    "",
    "## 二、市场快照",
    "",
    "| 指标 | 数值 |",
    "| --- | --- |",
    "| **温度** | `52.0` <img src=x onerror=alert(2)> |",
    "",
    "- 条目一：**加粗**与`代码`",
    "  - 口径：二级缩进说明",
    "- 条目二",
    "",
    "---",
  ].join("\n");
  const html = RM.renderDailyReportMarkdown(md);
  assert.match(html, /<header class="report-md-hero">[\s\S]*<h1>拾穗 · 每日研判 2026-12-22<\/h1>/);
  assert.match(html, /<blockquote class="report-md-quote warn">⚠️ 缓存回退提示 &lt;script&gt;alert\(1\)&lt;\/script&gt;<\/blockquote>/);
  assert.match(html, /<nav class="report-md-toc"[\s\S]*data-report-sec="report-sec-1">一、市场观察<\/button>[\s\S]*data-report-sec="report-sec-2">二、市场快照<\/button>/);
  assert.match(html, /<p class="report-md-lead"><strong>评估日 2026-12-22 · 徽标：情绪与量能常态<\/strong><\/p>/);
  assert.match(html, /<table class="report-md-table">[\s\S]*report-pill-ok">可用<\/span>[\s\S]*<code class="report-code-tag">OK<\/code>[\s\S]*report-pill-warn">过期<\/span>/);
  assert.match(html, /<dl class="report-md-kv"><div class="report-md-kv-item"><dt><strong>温度<\/strong><\/dt><dd><code>52\.0<\/code> &lt;img src=x onerror=alert\(2\)&gt;<\/dd><\/div><\/dl>/);
  assert.match(html, /<ul class="report-md-list"><li>条目一：<strong>加粗<\/strong>与<code>代码<\/code><ul class="report-md-sublist"><li>口径：二级缩进说明<\/li><\/ul><\/li><li>条目二<\/li><\/ul>/);
  assert.match(html, /<hr class="report-md-hr">/);
  assert.ok(!html.includes("<script>"), "必须转义 script 标签");
  assert.ok(!html.includes("<img "), "必须转义 img 标签");

  assert.equal(RM.dailyReportExportFileName({ date: "2026-12-22" }), "拾穗-每日研判-2026-12-22.md");
  const { adapter } = makeDemoAdapter();
  const list = await adapter.invoke("list_daily_reports", {});
  assert.ok(Array.isArray(list) && list.length >= 2);
  const latest = await adapter.invoke("read_daily_report", {});
  assert.equal(latest.id, list[0].id);
  assert.ok(latest.content.includes("拾穗 · 每日研判"));
  const older = await adapter.invoke("read_daily_report", { id: list[1].id });
  assert.equal(older.id, list[1].id);
});
