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

test("metricKind: empty, boolean and non-finite inputs are missing, not zero", () => {
  assert.equal(LM.metricKind(""), "missing");
  assert.equal(LM.metricKind("   "), "missing");
  assert.equal(LM.metricKind(false), "missing");
  assert.equal(LM.metricKind(true), "missing");
  assert.equal(LM.metricKind(null), "missing");
  assert.equal(LM.metricKind(NaN), "missing");
  assert.equal(LM.metricKind(0), "zero");
  assert.equal(LM.metricKind("0"), "zero");
});

test("metricKind: stale wins over a numeric value", () => {
  assert.equal(LM.metricKind(12.5, { stale: true }), "stale");
  assert.equal(LM.metricNote("stale", { staleAsOf: "2026-12-05" }), "旧缓存 · 截至 2026-12-05");
  assert.equal(LM.metricNote("zero", { zeroNote: "真实零值" }), "真实零值");
});
