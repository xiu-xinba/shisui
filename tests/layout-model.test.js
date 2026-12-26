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

test("pageStatus: demo, loading-with-cache, missing trade_date fallback, and packStatusError", () => {
  const demo = LM.pageStatus({ demo: true, marketError: "ignored" });
  assert.equal(demo.kind, "demo");
  assert.match(demo.reason, /演示数据/);
  assert.equal(demo.primary, null);

  assert.equal(LM.pageStatus({ marketLoading: true, market: { trade_date: "2026-12-08" } }), null);

  const staleNoDate = LM.pageStatus({ market: {}, marketError: "503" });
  assert.equal(staleNoDate.kind, "stale");
  assert.match(staleNoDate.reason, /上次/);

  const packErr = LM.pageStatus({ packStatusError: "corrupt" });
  assert.equal(packErr.kind, "partial");
  assert.deepEqual(packErr.primary, { label: "重试", action: "retry-pack" });
  assert.deepEqual(packErr.secondary, { label: "数据与缓存", action: "open-data" });
  assert.equal(packErr.details, "corrupt");
});

test("metricKind and metricNote: non-finite edge cases and default notes", () => {
  assert.equal(LM.metricKind(Infinity), "missing");
  assert.equal(LM.metricKind(-Infinity), "missing");
  assert.equal(LM.metricKind(undefined), "missing");
  assert.equal(LM.metricKind("-0"), "zero");

  assert.equal(LM.metricNote("stale"), "旧缓存");
  assert.equal(LM.metricNote("missing"), "缺少输入");
  assert.equal(LM.metricNote("missing", { reason: "无财报" }), "无财报");
  assert.equal(LM.metricNote("zero"), "真实零值");
  assert.equal(LM.metricNote("value"), "");
});

test("glossary covers all six PLAN §8 terms with neutral, non-directive definitions", () => {
  const expectedIds = [
    "pe-percentile",
    "erp",
    "ma200",
    "premium-discount",
    "tracking-error",
    "risk-budget",
  ];
  assert.deepEqual(LM.GLOSSARY_ITEMS.map((item) => item.id), expectedIds);
  const forbidden = /买入|卖出|加仓|减仓|清仓|满仓|目标价|稳赚|必涨|保本|推荐购买/;
  for (const item of LM.GLOSSARY_ITEMS) {
    assert.ok(item.short && item.title && item.summary && item.howToRead && item.limits && item.where, item.id);
    const fullText = `${item.title} ${item.summary} ${item.howToRead} ${item.limits} ${item.where}`;
    assert.doesNotMatch(fullText, forbidden, `${item.id} 不得含交易指令或收益承诺`);
  }
  assert.equal(LM.filterGlossary("").length, 6);
  assert.equal(LM.filterGlossary("ERP").length, 1);
  assert.equal(LM.filterGlossary("erp")[0].id, "erp");
  assert.equal(LM.filterGlossary("跟踪误差")[0].id, "tracking-error");
  assert.equal(LM.filterGlossary("不存在的术语").length, 0);
});

test("settings navigation groups are balanced, non-redundant, and cover all seven sections", () => {
  assert.equal(LM.SETTINGS_NAV_GROUPS.length, 3);
  const keys = [];
  for (const group of LM.SETTINGS_NAV_GROUPS) {
    assert.ok(group.items.length >= 2, `设置分组「${group.label}」不应只有 1 项`);
    for (const item of group.items) {
      assert.notEqual(item.label, group.label, `项名「${item.label}」不应与分组名重复`);
      assert.ok(item.desc, `设置项 ${item.key} 必须带简介`);
      assert.equal(item.icon, undefined, `设置项 ${item.key} 不使用图标`);
      keys.push(item.key);
    }
  }
  assert.deepEqual(keys, ["appearance", "tray", "ai", "advisor", "data", "keys", "about"]);
  assert.equal(LM.settingsSectionMeta("advisor").label, "Agent 引擎与画像");
  assert.equal(LM.settingsSectionMeta("about").label, "更新与关于");
  assert.equal(LM.settingsSectionMeta("unknown").key, "appearance");
});
