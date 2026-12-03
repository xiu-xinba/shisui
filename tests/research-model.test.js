"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const RM = require("../src/research-model.js");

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
