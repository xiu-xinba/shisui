"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const PLUGIN_DIR = path.join(__dirname, "..", "plugins", "shisui-advisor");
const PLUGIN_FILE = path.join(PLUGIN_DIR, "plugin.js");

const EXPECTED_TOOLS = [
  "shisui_get_full_context",
  "shisui_get_portfolio",
  "shisui_get_market_facts",
  "shisui_get_legacy_signals",
  "shisui_get_history_briefs",
  "shisui_get_investor_profile",
];

test("shisui-advisor plugin exports all 6 read-only tools and reads sanitized context", async () => {
  const mod = require(PLUGIN_FILE);
  assert.equal(typeof mod.createShisuiAdvisorTools, "function");

  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "shisui-plugin-test-"));
  try {
    const ctxPath = path.join(tmp, "context.json");
    fs.writeFileSync(
      ctxPath,
      JSON.stringify({
        objective_facts: {
          portfolio: [{ code: "510300", name: "沪深300ETF", weight_pct: 60.0, pnl_pct: 2.5 }],
          market: { core_date: "2026-12-25", indices: [{ name: "沪深300", pct: 0.45 }] },
          history_briefs: [{ date: "2026-12-24", summary: "中性偏稳" }],
          discipline_commitments: { spare_money: true, no_leverage: true },
        },
        legacy_algo_references: {
          advisory_only: true,
          note: "以下仅为拾穗内置基础公式参考",
          temperature: 54.2,
        },
        user_context: {
          profile: { experience: "beginner", risk_tolerance: "steady", horizon: "long" },
          style: { id: "lidaxiao-value", name: "李大霄书籍稳健价值风" },
        },
      }),
      "utf8"
    );

    const tools = mod.createShisuiAdvisorTools(ctxPath);
    assert.deepEqual(Object.keys(tools).sort(), [...EXPECTED_TOOLS].sort());

    const full = JSON.parse(await tools.shisui_get_full_context.execute({}));
    assert.equal(full.portfolio.portfolio[0].code, "510300");
    assert.equal(full.market.core_date, "2026-12-25");
    assert.equal(full.legacy_signals.advisory_only, true);
    assert.equal(full.investor_profile.style.id, "lidaxiao-value");
    assert.equal(full.history.history_briefs.length, 1);

    const pf = JSON.parse(await tools.shisui_get_portfolio.execute({}));
    assert.equal(pf.portfolio[0].code, "510300");
    assert.equal(pf.portfolio[0].shares, undefined);

    const mk = JSON.parse(await tools.shisui_get_market_facts.execute({}));
    assert.equal(mk.core_date, "2026-12-25");

    const leg = JSON.parse(await tools.shisui_get_legacy_signals.execute({}));
    assert.equal(leg.advisory_only, true);

    const hist = JSON.parse(await tools.shisui_get_history_briefs.execute({}));
    assert.equal(hist.history_briefs.length, 1);
    assert.equal(hist.discipline_commitments.no_leverage, true);

    const prof = JSON.parse(await tools.shisui_get_investor_profile.execute({}));
    assert.equal(prof.style.id, "lidaxiao-value");
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test("shisui-advisor plugin safely fails closed on missing or oversized context without throwing", async () => {
  const mod = require(PLUGIN_FILE);
  const missingTools = mod.createShisuiAdvisorTools("");
  const outMissing = JSON.parse(await missingTools.shisui_get_portfolio.execute({}));
  assert.equal(outMissing.ok, false);
  assert.match(outMissing.error, /上下文/);

  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "shisui-plugin-big-"));
  try {
    const bigPath = path.join(tmp, "big.json");
    fs.writeFileSync(bigPath, "x".repeat(2 * 1024 * 1024 + 32), "utf8");
    const bigTools = mod.createShisuiAdvisorTools(bigPath);
    const outBig = JSON.parse(await bigTools.shisui_get_market_facts.execute({}));
    assert.equal(outBig.ok, false);
    assert.match(outBig.error, /过大|上限/);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test("all 4 built-in advisor style packs and prompt templates enforce core rules", () => {
  const styleIds = ["lidaxiao-value", "beginner-mentor", "balanced-defense", "macro-cycle"];
  for (const id of styleIds) {
    const text = fs.readFileSync(path.join(PLUGIN_DIR, "styles", `${id}.md`), "utf8");
    assert.ok(text.trim().length > 100, `style ${id} must be substantive`);
    assert.match(text, /不构成投资建议/);
    assert.match(text, /盲区/);
  }
  const ldx = fs.readFileSync(path.join(PLUGIN_DIR, "styles", "lidaxiao-value.md"), "utf8");
  assert.match(ldx, /不代表李大霄本人观点/);
  assert.match(ldx, /股债|估值/);

  const daily = fs.readFileSync(path.join(PLUGIN_DIR, "prompts", "daily-report.md"), "utf8");
  for (const section of ["今日核心定调", "联网补充", "持仓实战诊断", "盲区", "观察与纪律核对清单"]) {
    assert.ok(daily.includes(section), `daily-report prompt must require ${section}`);
  }
  assert.match(daily, /禁止编造|严禁编造/);

  const blindspot = fs.readFileSync(path.join(PLUGIN_DIR, "prompts", "blindspot-audit.md"), "utf8");
  assert.ok(blindspot.trim().length > 80);
});

test("standalone shisui-agent package ships all skills and 4 built-in styles", () => {
  const agentDir = path.join(__dirname, "..", "shisui-agent");
  for (const rel of [
    "README.md",
    path.join("skills", "daily-report", "SKILL.md"),
    path.join("skills", "blindspot-audit", "SKILL.md"),
    path.join("skills", "advisor-chat", "SKILL.md"),
    path.join("styles", "lidaxiao-value.md"),
    path.join("styles", "beginner-mentor.md"),
    path.join("styles", "balanced-defense.md"),
    path.join("styles", "macro-cycle.md"),
  ]) {
    const full = path.join(agentDir, rel);
    assert.ok(fs.existsSync(full), `shisui-agent missing ${rel}`);
    const content = fs.readFileSync(full, "utf8");
    assert.ok(content.trim().length > 80, `shisui-agent ${rel} must be substantive`);
  }
  const dailySkill = fs.readFileSync(path.join(agentDir, "skills", "daily-report", "SKILL.md"), "utf8");
  assert.match(dailySkill, /shisui_save_daily_report/);
  assert.match(dailySkill, /不代表李大霄本人观点/);
  assert.match(dailySkill, /今日一页结论/);
  assert.match(dailySkill, /相对上期的边际变化/);
  assert.match(dailySkill, /shisui-advisor/);
});
