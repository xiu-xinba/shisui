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

test("formatInstallProgressModel computes 5-step states, determinate percent and MB/s readout", () => {
  let s = AM.createStreamState("install-opencode");
  s = AM.reduceStreamState(s, {
    kind: "stage",
    run_id: "install-opencode",
    stage: "download",
    label: "正在下载 opencode-windows-x64.zip (v2.6.7)…",
    percent: 42,
    downloaded_bytes: 55 * 1024 * 1024,
    total_bytes: 131 * 1024 * 1024,
    speed_bps: 6.4 * 1024 * 1024,
  });
  const pm = AM.formatInstallProgressModel(s);
  assert.equal(pm.indeterminate, false);
  assert.equal(pm.percent, 42);
  assert.equal(pm.percentText, "42%");
  assert.equal(pm.barWidth, 42);
  assert.equal(pm.detailText, "55.0 MB / 131.0 MB · 6.4 MB/s");
  assert.deepEqual(
    pm.steps.map((x) => x.state),
    ["done", "done", "active", "pending", "pending"]
  );

  const s0 = AM.reduceStreamState(AM.createStreamState("install-opencode"), {
    kind: "stage",
    run_id: "install-opencode",
    stage: "fetch_release",
    label: "正在查询官方发布…",
  });
  const pm0 = AM.formatInstallProgressModel(s0);
  assert.equal(pm0.indeterminate, true);
  assert.equal(pm0.percentText, "进行中…");
  assert.equal(pm0.steps[0].state, "active");
});

test("groupOpenCodeModels and resolveOpenCodeModelSelection handle OpenCode Go, OpenCode API paid vs free, and variants cleanly", () => {
  const models = [
    { id: "opencode-go/subq-savant-1.5", provider_id: "opencode-go", provider_name: "OpenCode Go", model_id: "subq-savant-1.5", name: "SubQ Savant 1.5", variants: ["low", "high", "max"], default_variant: "high", is_free: false, source: "opencode" },
    { id: "opencode/claude-sonnet-4-6", provider_id: "opencode", provider_name: "OpenCode API", model_id: "claude-sonnet-4-6", name: "Claude Sonnet 4.6", variants: ["low", "medium", "high"], default_variant: "medium", is_free: false, source: "opencode" },
    { id: "anthropic/claude-opus-4-6", provider_id: "anthropic", provider_name: "Anthropic", model_id: "claude-opus-4-6", name: "Claude Opus 4.6", variants: ["high"], is_free: false, source: "opencode" },
    { id: "shisui/deepseek-chat", provider_id: "shisui", provider_name: "拾穗接口档案", model_id: "deepseek-chat", name: "deepseek-chat", variants: [], is_free: false, source: "shisui_profile" },
    { id: "opencode/big-pickle", provider_id: "opencode", provider_name: "OpenCode API", model_id: "big-pickle", name: "Big Pickle", variants: [], is_free: true, source: "opencode" },
  ];
  const groups = AM.groupOpenCodeModels(models);
  assert.deepEqual(
    groups.map((g) => g.label),
    ["OpenCode Go", "OpenCode API", "Anthropic", "拾穗接口档案", "OpenCode 免费模型"]
  );
  assert.deepEqual(groups[1].items.map((m) => m.id), ["opencode/claude-sonnet-4-6"]);
  assert.deepEqual(groups[4].items.map((m) => m.id), ["opencode/big-pickle"]);

  // 首次自动导入（autoPickFirst=true）且未选模型时默认优先选首个 OpenCode Go 模型并带出推荐默认思考强度
  const auto = AM.resolveOpenCodeModelSelection(models, "", "", { autoPickFirst: true });
  assert.equal(auto.modelId, "opencode-go/subq-savant-1.5");
  assert.deepEqual(auto.variants, ["low", "high", "max"]);
  assert.equal(auto.defaultVariant, "high");
  assert.equal(auto.effort, "");

  // 显式选择「跟随引擎默认」（autoPickFirst=false）时保留空值不回弹
  const explicitDefault = AM.resolveOpenCodeModelSelection(models, "", "high", { autoPickFirst: false });
  assert.equal(explicitDefault.modelId, "");
  assert.equal(explicitDefault.effort, "");

  // 切换到无档位模型时自动清空不兼容的思考强度
  const switched = AM.resolveOpenCodeModelSelection(models, "opencode/big-pickle", "high");
  assert.equal(switched.modelId, "opencode/big-pickle");
  assert.deepEqual(switched.variants, []);
  assert.equal(switched.effort, "");

  // 有效档位保留并给出中文标签（含模型默认推荐档位展示）
  const valid = AM.resolveOpenCodeModelSelection(models, "opencode-go/subq-savant-1.5", "high");
  assert.equal(valid.effort, "high");
  assert.equal(AM.reasoningEffortLabel("high"), "高 (high)");
  assert.equal(AM.reasoningEffortLabel("xhigh"), "极高 (xhigh)");
  assert.equal(AM.reasoningEffortLabel("", "high"), "模型默认（高 (high)）");
  assert.equal(AM.reasoningEffortLabel(""), "模型默认");
});
