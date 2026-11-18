"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const RM = require("../src/research-model.js");

function marketFixture(overrides = {}) {
  return {
    trade_date: "2026-11-18",
    temperature: 50,
    vol_pct: 0.5,
    last_pct: 0.01,
    spread20: 0.01,
    valuations: [
      { name: "沪深300", value: 3900, pct: 0.4, as_of: "2026-11-17" },
      { name: "中证500", value: 5600, pct: 0.4, as_of: "2026-11-17" },
      { name: "创业板50", value: 2100, pct: 0.4, as_of: "2026-11-17" },
    ],
    pe_rows: [
      { name: "沪深300", pe: 12.5, pct: 0.4, as_of: "2026-11-17" },
      { name: "中证500", pe: 24.0, pct: 0.4, as_of: "2026-11-17" },
      { name: "上证50", pe: 10.0, pct: 0.4, as_of: "2026-11-17" },
    ],
    idx_points: Array.from({ length: 80 }, (_, i) => ({ date: `2026-01-${String(i + 1).padStart(2, "0")}`, close: 3000 + i })),
    ...overrides,
  };
}

test("fmtPct keeps the signed percentage display used across pages", () => {
  assert.equal(RM.fmtPct(0.1234), "+12.34%");
  assert.equal(RM.fmtPct(-0.05), "-5.00%");
  assert.equal(RM.fmtPct(0), "+0.00%");
});

test("researchModel marks overheating when two top conditions pass", () => {
  const model = RM.researchModel(marketFixture({
    temperature: 80,
    vol_pct: 0.2,
    last_pct: 0.01,
    pe_rows: [
      { name: "沪深300", pe: 18, pct: 0.8, as_of: "2026-11-17" },
      { name: "中证500", pe: 35, pct: 0.75, as_of: "2026-11-17" },
      { name: "上证50", pe: 12, pct: 0.8, as_of: "2026-11-17" },
    ],
  }));
  assert.deepEqual(model.bottomConds.map((c) => c.ok), [false, false, true, false, null, null, null]);
  assert.equal(model.bOk, 1);
  assert.equal(model.tOk, 2);
  assert.equal(model.badge, "过热预警");
  assert.equal(model.badgeTone, "red");
});

test("researchModel marks cooldown and counts bottom conditions including manual items", () => {
  const model = RM.researchModel(marketFixture({
    temperature: 20,
    vol_pct: 0.2,
    spread20: 0.01,
    pe_rows: [
      { name: "沪深300", pe: 9, pct: 0.2, as_of: "2026-11-17" },
      { name: "中证500", pe: 18, pct: 0.2, as_of: "2026-11-17" },
      { name: "上证50", pe: 8, pct: 0.2, as_of: "2026-11-17" },
    ],
  }));
  assert.equal(model.bOk, 3);
  assert.equal(model.tOk, 0);
  assert.equal(model.badge, "冷却 · 观察区");
  assert.equal(model.badgeTone, "teal");
  assert.equal(model.bottomConds.filter((c) => c.ok === null).length, 3);
});

test("researchModel picks structural market from spread", () => {
  const model = RM.researchModel(marketFixture({ spread20: 0.03 }));
  assert.equal(model.bOk, 1);
  assert.equal(model.tOk, 0);
  assert.equal(model.badge, "结构市 · 核心资产占优");
  assert.equal(model.badgeTone, "blue");
});

test("researchModel falls back to neutral and tolerates missing valuation data", () => {
  const market = marketFixture();
  market.valuations = [];
  delete market.pe_rows;
  const model = RM.researchModel(market);
  assert.equal(model.hsPe, null);
  assert.equal(model.hs300p, null);
  assert.equal(model.topConds[0].ok, null);
  assert.equal(model.bOk, 0);
  assert.equal(model.tOk, 0);
  assert.equal(model.badge, "中性 · 结构市");
  assert.equal(model.badgeTone, "hold");
  // 估值未知时不得断言「整体估值中性」。
  assert.ok(model.verdict.includes("无法确认估值水平"));
  assert.ok(!model.verdict.includes("整体估值中性"));
});

/// A8 反例：无 PE 但点位分位 10%（温度 20、量能 20%）→ 冷却档，
/// 估值条件必须是未知，点位只作参考；结论文案不得断言「估值也处于历史低位」。
test("researchModel keeps valuation unknown when only point percentile exists", () => {
  const market = marketFixture({
    temperature: 20,
    vol_pct: 0.2,
  });
  market.valuations = [{ name: "沪深300", value: 3000, pct: 0.1, as_of: "2026-11-17" }];
  delete market.pe_rows;
  const model = RM.researchModel(market);
  assert.equal(model.bottomConds[0].ok, null);
  assert.ok(model.bottomConds[0].detail.includes("仅参考"));
  assert.equal(model.topConds[0].ok, null);
  assert.equal(model.bOk, 2); // 温度 + 量能
  assert.equal(model.tOk, 0);
  assert.equal(model.badge, "冷却 · 观察区");
  assert.ok(model.verdict.includes("估值数据暂不可用"));
  assert.ok(!model.verdict.includes("估值也处于历史低位"));
});

/// A8：点位分位高（95%）但无 PE 时，不得凭点位判定「顶部估值高位」。
test("researchModel does not derive top valuation from point percentile alone", () => {
  const market = marketFixture({
    temperature: 80,
    vol_pct: 0.2,
  });
  market.valuations = [{ name: "沪深300", value: 5000, pct: 0.95, as_of: "2026-11-17" }];
  delete market.pe_rows;
  const model = RM.researchModel(market);
  assert.equal(model.topConds[0].ok, null);
  assert.ok(model.topConds[0].detail.includes("仅参考"));
  assert.equal(model.tOk, 1); // 只有情绪过热 1 条，不足以触发过热预警
  assert.equal(model.badge, "中性 · 结构市");
});

test("portfolioStats only counts PnL when both price and cost exist", () => {
  const rows = [
    { code: "510300", shares: 100, cost: 3 },
    { code: "510500", shares: 10, cost: 0 },
    { code: "510800", shares: 10, cost: 2 },
  ];
  const signals = [
    { holding: { code: "510300" }, signal: { metrics: { last_close: 4 }, score: 2 } },
    { holding: { code: "510500" }, signal: { metrics: { last_close: 2 }, score: -1 } },
  ];
  const stats = RM.portfolioStats(rows, signals);
  assert.equal(stats.mv, 420);
  assert.equal(stats.cost, 320);
  assert.equal(stats.pnl, 100);
  assert.equal(stats.pnlCount, 1);
  assert.equal(stats.missingCost, 1);
  assert.equal(stats.missingPrice, 1);
  assert.equal(stats.pnlPct, 100 / 300);
  assert.equal(stats.avg, 1);
});

test("positionReference returns every documented branch", () => {
  assert.equal(RM.positionReference(null, 50), "暂无可计算信号，维持现有仓位结构");
  assert.match(RM.positionReference(3, 50), /小幅上调风险仓位/);
  assert.match(RM.positionReference(-3, 50), /小幅下调风险仓位/);
  assert.match(RM.positionReference(0, 50), /维持现有仓位结构/);
  assert.match(RM.positionReference(3, 80), /避免追高/);
  assert.match(RM.positionReference(3, 20), /留足现金/);
});
