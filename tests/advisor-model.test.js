"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const AM = require("../src/advisor-model.js");

test("splitDailyReportAnchor splits composed deep report and handles legacy facts-only report", () => {
  const meta = {
    engine_id: "opencode",
    style_id: "lidaxiao-value",
    style_name: "李大霄书籍稳健价值风",
    core_date: "2026-12-25",
    generated_at: "2026-12-25T16:10:00Z",
    degraded: false,
    based_on_latest_trading_day: true,
  };
  const composed = [
    `<!-- shisui-report-meta: ${JSON.stringify(meta)} -->`,
    "# 深度研报主线",
    "",
    "估值仍处合理偏低区间。",
    "",
    "<!-- shisui-facts-anchor -->",
    "# 拾穗 · 每日研判 2026-12-25",
    "原始客观底账。",
  ].join("\n");

  const split = AM.splitDailyReportAnchor(composed);
  assert.equal(split.hasAdvisor, true);
  assert.equal(split.meta.style_id, "lidaxiao-value");
  assert.equal(split.meta.based_on_latest_trading_day, true);
  assert.match(split.advisorMd, /深度研报主线/);
  assert.equal(split.factsMd, "# 拾穗 · 每日研判 2026-12-25\n原始客观底账。");

  const legacy = "# 拾穗 · 每日研判 2026-12-20\n旧版纯客观底账";
  const legacySplit = AM.splitDailyReportAnchor(legacy);
  assert.equal(legacySplit.hasAdvisor, false);
  assert.equal(legacySplit.meta, null);
  assert.equal(legacySplit.advisorMd, "");
  assert.equal(legacySplit.factsMd, legacy);
});

test("reduceStreamState tracks stage/delta/done/error and ignores stale run_id", () => {
  let state = AM.createStreamState("run-1");
  state = AM.reduceStreamState(state, { kind: "stage", run_id: "run-1", stage: "fetch_facts", label: "读取底账" });
  assert.equal(state.busy, true);
  assert.equal(state.stageLabel, "读取底账");

  // 迟到的旧 run_id 事件必须被忽略
  state = AM.reduceStreamState(state, { kind: "delta", run_id: "run-old", text: "SHOULD_IGNORE" });
  assert.equal(state.buffer, "");

  state = AM.reduceStreamState(state, { kind: "delta", run_id: "run-1", text: "第一段" });
  state = AM.reduceStreamState(state, { kind: "delta", run_id: "run-1", text: "第二段" });
  assert.equal(state.buffer, "第一段第二段");

  state = AM.reduceStreamState(state, { kind: "done", run_id: "run-1", text: "最终文本", degraded: false });
  assert.equal(state.busy, false);
  assert.equal(state.buffer, "最终文本");
  assert.equal(state.error, "");
});

test("buildAdvisorMessageHtml escapes malicious payloads to prevent XSS", () => {
  const esc = (s) => String(s ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
  const renderMd = (s) => `<p>${esc(s)}</p>`;

  const userHtml = AM.buildAdvisorMessageHtml(
    { role: "user", content: `<img src=x onerror=alert(1)><script>alert(2)</script>`, created_at: "2026-12-25T16:00:00Z" },
    esc,
    renderMd
  );
  assert.doesNotMatch(userHtml, /<script/i);
  assert.doesNotMatch(userHtml, /<img\s/i);
  assert.match(userHtml, /&lt;script&gt;/i);

  const aiHtml = AM.buildAdvisorMessageHtml(
    { role: "assistant", content: `<script>evil()</script> 理性提示`, created_at: "2026-12-25T16:01:00Z" },
    esc,
    renderMd
  );
  assert.doesNotMatch(aiHtml, /<script/i);
});

test("engineBadgeModel distinguishes desktop and serve-web runtime capabilities", () => {
  const opencodeNotInstalled = {
    id: "opencode",
    name: "OpenCode CLI（默认推荐）",
    install_state: "not_installed",
    supports_auto_install: true,
    active: true,
    server_running: false,
  };
  const desktopModel = AM.engineBadgeModel(opencodeNotInstalled, { isDesktop: true });
  assert.equal(desktopModel.canInstall, true);
  assert.equal(desktopModel.desktopOnlyInstallHint, "");

  const serveModel = AM.engineBadgeModel(opencodeNotInstalled, { isDesktop: false });
  assert.equal(serveModel.canInstall, false);
  assert.match(serveModel.desktopOnlyInstallHint, /桌面版/);
});

test("quickAskPrompts uses canonical InvestorProfile.experience field", () => {
  const beginner = AM.quickAskPrompts({ experience: "beginner" }, "2026-12-25");
  const expert = AM.quickAskPrompts({ experience: "experienced" }, "2026-12-25");
  assert.match(beginner[1].prompt, /完全新手能听懂的大白话/);
  assert.doesNotMatch(expert[1].prompt, /完全新手能听懂的大白话/);
});
